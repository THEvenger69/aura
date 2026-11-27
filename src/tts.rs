use crate::config::AuraConfig;
use crate::ipc::UiEvent;
use serde_json::json;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, mpsc};

/// Incrementally buffers streaming LLM tokens, strips Markdown/code noise for natural speech,
/// and yields clean French sentences as soon as punctuation arrives.
pub struct SentenceAccumulator {
    raw_buf: String,
    in_code_fence: bool,
    announced_code_block: bool,
}

impl SentenceAccumulator {
    pub fn new() -> Self {
        Self {
            raw_buf: String::new(),
            in_code_fence: false,
            announced_code_block: false,
        }
    }

    pub fn reset(&mut self) {
        self.raw_buf.clear();
        self.in_code_fence = false;
        self.announced_code_block = false;
    }

    pub fn push_delta(&mut self, delta: &str) -> Vec<String> {
        self.raw_buf.push_str(delta);
        let mut ready = Vec::new();

        // Process fenced code blocks so Aura never reads raw source code line by line
        while let Some(fence_pos) = self.raw_buf.find("```") {
            if !self.in_code_fence {
                let before = self.raw_buf[..fence_pos].to_string();
                self.raw_buf = self.raw_buf[fence_pos + 3..].to_string();
                self.in_code_fence = true;

                let cleaned = sanitize_markdown_for_speech(&before);
                if !cleaned.is_empty() {
                    ready.push(cleaned);
                }
                if !self.announced_code_block {
                    ready.push("Voici l'extrait à l'écran.".to_string());
                    self.announced_code_block = true;
                }
            } else {
                // Inside code block: discard everything up to closing fence
                self.raw_buf = self.raw_buf[fence_pos + 3..].to_string();
                self.in_code_fence = false;
            }
        }

        if self.in_code_fence {
            // Keep at most last 4 chars in case "```" is split across two deltas
            if self.raw_buf.len() > 8 {
                let keep_from = self.raw_buf.floor_char_boundary(self.raw_buf.len() - 4);
                self.raw_buf = self.raw_buf[keep_from..].to_string();
            }
            return ready;
        }

        // Extract complete sentences once minimum natural length (>= 22 chars) is reached
        while let Some(split_idx) = find_sentence_boundary(&self.raw_buf) {
            let candidate = self.raw_buf[..split_idx].to_string();
            self.raw_buf = self.raw_buf[split_idx..].trim_start_matches(' ').to_string();
            let cleaned = sanitize_markdown_for_speech(&candidate);
            if !cleaned.is_empty() {
                ready.push(cleaned);
            }
        }

        ready
    }

    pub fn flush_remaining(&mut self) -> Option<String> {
        if self.in_code_fence {
            self.reset();
            return None;
        }
        let leftover = std::mem::take(&mut self.raw_buf);
        self.reset();
        let cleaned = sanitize_markdown_for_speech(&leftover);
        (!cleaned.is_empty()).then_some(cleaned)
    }
}

fn find_sentence_boundary(buf: &str) -> Option<usize> {
    let mut char_count = 0usize;
    let bytes = buf.as_bytes();
    for (idx, ch) in buf.char_indices() {
        char_count += 1;
        if ch == '\n' && char_count >= 10 {
            return Some(idx + 1);
        }
        if matches!(ch, '.' | '!' | '?' | ';' | ':') && char_count >= 22 {
            let next_idx = idx + ch.len_utf8();
            if next_idx < bytes.len() && matches!(bytes[next_idx], b' ' | b'\n' | b'\r') {
                return Some(next_idx + 1);
            }
        }
    }
    None
}

pub fn sanitize_markdown_for_speech(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            // Convert Markdown links [label](url) -> label
            '[' => {
                let mut label = String::new();
                let mut closed = false;
                for c in chars.by_ref() {
                    if c == ']' {
                        closed = true;
                        break;
                    }
                    label.push(c);
                }
                if closed && chars.peek() == Some(&'(') {
                    let _ = chars.next();
                    for c in chars.by_ref() {
                        if c == ')' {
                            break;
                        }
                    }
                }
                out.push_str(&label);
            }
            '*' | '`' | '#' | '_' | '~' => {}
            '-' if out.ends_with('\n') || out.is_empty() => {
                out.push(' ');
            }
            _ => out.push(ch),
        }
    }

    // Remove raw URLs / file:// URIs so TTS doesn't spell slashes
    let filtered_words: Vec<&str> = out
        .split_whitespace()
        .filter(|w| {
            !w.starts_with("http://")
                && !w.starts_with("https://")
                && !w.starts_with("file://")
        })
        .collect();

    filtered_words.join(" ").trim().to_string()
}

/// Sentence-by-sentence streaming TTS worker with < 10ms interruption (`stop_immediately`)
/// and live voice RMS feedback to animate the Apple Intelligence screen border while speaking.
pub struct TtsController {
    sentence_tx: Option<mpsc::UnboundedSender<String>>,
    active_piper: Arc<Mutex<Option<Child>>>,
    active_player: Arc<Mutex<Option<Child>>>,
    speaking_flag: Arc<AtomicBool>,
    ui_tx: mpsc::UnboundedSender<UiEvent>,
}

impl TtsController {
    pub fn new(ui_tx: mpsc::UnboundedSender<UiEvent>) -> Self {
        Self {
            sentence_tx: None,
            active_piper: Arc::new(Mutex::new(None)),
            active_player: Arc::new(Mutex::new(None)),
            speaking_flag: Arc::new(AtomicBool::new(false)),
            ui_tx,
        }
    }

    pub fn is_speaking(&self) -> bool {
        self.speaking_flag.load(Ordering::Relaxed)
    }

    /// Pre-loads the warm Piper ONNX process so synthesis starts in ~350ms instead of >2s cold load.
    pub fn warm_up(&mut self, cfg: &AuraConfig) {
        if !cfg.tts.enabled {
            return;
        }
        self.ensure_worker(cfg);
    }

    pub fn ensure_worker(&mut self, cfg: &AuraConfig) {
        if self.sentence_tx.is_some() {
            return;
        }
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        let active_piper = Arc::clone(&self.active_piper);
        let active_player = Arc::clone(&self.active_player);
        let speaking_flag = Arc::clone(&self.speaking_flag);
        let ui_tx = self.ui_tx.clone();
        let tts_cfg = cfg.tts.clone();

        tokio::spawn(async move {
            let use_piper = tts_cfg.provider == "piper"
                && tts_cfg.piper_bin.exists()
                && tts_cfg.voice_model.exists();

            let mut warm_pipes = if use_piper {
                spawn_warm_piper(
                    &tts_cfg.piper_bin,
                    &tts_cfg.voice_model,
                    tts_cfg.length_scale,
                    &active_piper,
                )
                .await
                .ok()
            } else {
                None
            };

            while let Some(sentence) = rx.recv().await {
                if sentence.trim().is_empty() {
                    continue;
                }
                speaking_flag.store(true, Ordering::Relaxed);

                if use_piper && warm_pipes.is_none() {
                    warm_pipes = spawn_warm_piper(
                        &tts_cfg.piper_bin,
                        &tts_cfg.voice_model,
                        tts_cfg.length_scale,
                        &active_piper,
                    )
                    .await
                    .ok();
                }

                if let Some((ref mut p_in, ref mut p_out)) = warm_pipes {
                    if play_via_warm_piper(&sentence, p_in, p_out, &active_player, &ui_tx)
                        .await
                        .is_err()
                    {
                        warm_pipes = None;
                    }
                } else {
                    let _ = play_espeak_fallback(&sentence, &active_player, &ui_tx).await;
                }

                if rx.is_empty() {
                    speaking_flag.store(false, Ordering::Relaxed);
                    let _ = ui_tx.send(UiEvent::AudioLevel(0.0));
                }
            }
            speaking_flag.store(false, Ordering::Relaxed);
        });

        self.sentence_tx = Some(tx);
    }

    pub fn enqueue(&mut self, sentence: String, cfg: &AuraConfig) {
        if !cfg.tts.enabled || sentence.trim().is_empty() {
            return;
        }
        self.ensure_worker(cfg);
        if let Some(tx) = &self.sentence_tx {
            let _ = tx.send(sentence);
        }
    }

    /// Cuts PipeWire audio and drops all queued sentences in < 10ms (Escape or Barge-in).
    pub async fn stop_immediately(&mut self) {
        self.sentence_tx = None;
        if let Some(mut player) = self.active_player.lock().await.take() {
            let _ = player.kill().await;
        }
        if let Some(mut piper) = self.active_piper.lock().await.take() {
            let _ = piper.kill().await;
        }
        self.speaking_flag.store(false, Ordering::Relaxed);
        let _ = self.ui_tx.send(UiEvent::AudioLevel(0.0));
    }
}

async fn spawn_warm_piper(
    piper_bin: &PathBuf,
    voice_model: &PathBuf,
    length_scale: f32,
    active_piper: &Arc<Mutex<Option<Child>>>,
) -> anyhow::Result<(tokio::process::ChildStdin, tokio::process::ChildStdout)> {
    let mut piper = Command::new(piper_bin)
        .args([
            "--model",
            &voice_model.to_string_lossy(),
            "--json-input",
            "--output-raw",
            "--length_scale",
            &format!("{length_scale:.2}"),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;

    let p_in = piper
        .stdin
        .take()
        .ok_or_else(|| anyhow::anyhow!("stdin Piper indisponible"))?;
    let p_out = piper
        .stdout
        .take()
        .ok_or_else(|| anyhow::anyhow!("stdout Piper indisponible"))?;

    *active_piper.lock().await = Some(piper);
    Ok((p_in, p_out))
}

async fn play_via_warm_piper(
    sentence: &str,
    p_in: &mut tokio::process::ChildStdin,
    p_out: &mut tokio::process::ChildStdout,
    active_player: &Arc<Mutex<Option<Child>>>,
    ui_tx: &mpsc::UnboundedSender<UiEvent>,
) -> anyhow::Result<()> {
    let line = format!("{}\n", json!({ "text": sentence }));
    p_in.write_all(line.as_bytes()).await?;
    p_in.flush().await?;

    let mut pw = Command::new("pw-play")
        .args(["--raw", "--format=s16", "--rate=22050", "--channels=1", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;

    let mut pw_in = pw
        .stdin
        .take()
        .ok_or_else(|| anyhow::anyhow!("Pas d'entrée PipeWire"))?;

    *active_player.lock().await = Some(pw);

    let mut pcm_chunk = [0_u8; 2048];
    let mut got_first_chunk = false;

    loop {
        let wait_dur = if got_first_chunk {
            std::time::Duration::from_millis(160)
        } else {
            std::time::Duration::from_secs(8)
        };

        let read_res = tokio::time::timeout(wait_dur, p_out.read(&mut pcm_chunk)).await;
        let n = match read_res {
            Ok(Ok(0)) => anyhow::bail!("Piper fermé"),
            Ok(Ok(bytes)) => bytes,
            Ok(Err(e)) => return Err(e.into()),
            Err(_) => {
                // End of current sentence's PCM stream
                break;
            }
        };
        got_first_chunk = true;

        let mut sum_sq = 0.0_f64;
        let samples = n / 2;
        if samples > 0 {
            for pair in pcm_chunk[..samples * 2].chunks_exact(2) {
                let s = i16::from_le_bytes([pair[0], pair[1]]);
                let norm = (s as f64) / 32768.0;
                sum_sq += norm * norm;
            }
            let rms = ((sum_sq / samples as f64).sqrt()) as f32;
            let level = (rms * 5.2).sqrt().clamp(0.0, 1.0);
            let _ = ui_tx.send(UiEvent::AudioLevel(level));
        }

        if pw_in.write_all(&pcm_chunk[..n]).await.is_err() {
            break;
        }
    }

    drop(pw_in);
    let mut child_opt = active_player.lock().await.take();
    if let Some(ref mut child) = child_opt {
        let _ = child.wait().await;
    }
    let _ = ui_tx.send(UiEvent::AudioLevel(0.0));
    Ok(())
}

async fn play_espeak_fallback(
    sentence: &str,
    active_player: &Arc<Mutex<Option<Child>>>,
    ui_tx: &mpsc::UnboundedSender<UiEvent>,
) -> anyhow::Result<()> {
    let mut espeak = Command::new("espeak-ng")
        .args(["-v", "fr", "-s", "168", "--stdout", sentence])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;

    let mut wav_data = Vec::new();
    if let Some(mut out) = espeak.stdout.take() {
        out.read_to_end(&mut wav_data).await?;
    }
    let _ = espeak.wait().await;

    let mut pw = Command::new("pw-play")
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;

    let pw_stdin = pw.stdin.take();
    *active_player.lock().await = Some(pw);

    if let Some(mut stdin) = pw_stdin {
        let _ = ui_tx.send(UiEvent::AudioLevel(0.45));
        let _ = stdin.write_all(&wav_data).await;
        drop(stdin);
    }

    let maybe_child = active_player.lock().await.take();
    if let Some(mut child) = maybe_child {
        let _ = child.wait().await;
    }
    let _ = ui_tx.send(UiEvent::AudioLevel(0.0));
    Ok(())
}
