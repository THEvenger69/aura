use crate::audio_capture::normalize_segment_for_asr;
use crate::config::AuraConfig;
use crate::sherpa::SileroVad;
use crate::stt::SttEngine;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::{Mutex, mpsc, watch};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WakeTrigger {
    /// User said "Hey Aura" / "Hey Ora" / "Dis Aura" alone -> open Aura and listen for command.
    ListenOnly,
    /// User spoke a one-shot command ("Hey Aura, quelle heure est-il ?") -> execute immediately!
    OneShotCommand(String),
}

/// Ultra-low-CPU hands-free wake-word loop powered by Silero VAD (0.3% CPU idle) + warm Parakeet v3.
/// Tuned for French pronunciation of "Hey Aura" ("Hey ora", "Hé ora", "Dis Aura", etc.).
pub fn spawn_wake_word_loop(
    cfg: AuraConfig,
    stt: Arc<Mutex<SttEngine>>,
    mut paused_rx: watch::Receiver<bool>,
    trigger_tx: mpsc::UnboundedSender<WakeTrigger>,
) {
    tokio::spawn(async move {
        // Sensitive Silero VAD (0.28) + short 350ms end-silence so "Hey Ora" triggers crisply even softly
        let mut vad = match SileroVad::new(&cfg.stt.silero_vad_model, 0.28, 0.35, 0.12) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[aura] Détection 'Hey Aura' indisponible (Silero VAD) : {e}");
                return;
            }
        };

        loop {
            // Sleep with 0% CPU while paused (Aura is open, speaking, or wake word disabled)
            while *paused_rx.borrow_and_update() {
                if paused_rx.changed().await.is_err() {
                    return;
                }
            }

            // Brief cooldown after Aura hides or finishes speaking so TTS tail never self-triggers
            tokio::time::sleep(Duration::from_millis(550)).await;
            if *paused_rx.borrow_and_update() {
                continue;
            }

            let Ok(mut child) = Command::new("pw-record")
                .args([
                    "--raw",
                    "--format=s16",
                    "--rate=16000",
                    "--channels=1",
                    "-P",
                    "{ node.name = aura-wake application.name = aura }",
                    "-",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn()
            else {
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            };

            let Some(mut stdout) = child.stdout.take() else {
                let _ = child.kill().await;
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            };

            let mut chunk_bytes = [0_u8; 1024]; // 512 samples = 32 ms @ 16 kHz
            let mut samples = [0.0_f32; 512];
            let mut prev_x = 0.0_f32;
            let mut prev_y = 0.0_f32;
            let mut live_gain = 3.6_f32;

            loop {
                tokio::select! {
                    changed = paused_rx.changed() => {
                        if changed.is_err() {
                            let _ = child.kill().await;
                            return;
                        }
                        if *paused_rx.borrow_and_update() {
                            let _ = child.kill().await;
                            break;
                        }
                    }
                    read_res = stdout.read_exact(&mut chunk_bytes) => {
                        if read_res.is_err() {
                            let _ = child.kill().await;
                            break;
                        }

                        let mut peak = 0.0_f32;
                        for (i, pair) in chunk_bytes.chunks_exact(2).enumerate() {
                            let raw = (i16::from_le_bytes([pair[0], pair[1]]) as f32) / 32768.0;
                            let y = 0.9695 * (prev_y + raw - prev_x);
                            prev_x = raw;
                            prev_y = y;
                            samples[i] = y;
                            let a = y.abs();
                            if a > peak {
                                peak = a;
                            }
                        }

                        if peak * live_gain > 0.90 {
                            live_gain = (0.85 / peak).max(1.0);
                        } else if live_gain < 3.6 {
                            live_gain = (live_gain + 0.015).min(3.6);
                        }

                        for s in &mut samples {
                            *s = (*s * live_gain).clamp(-1.0, 1.0);
                        }

                        let (_is_speech, segment_ready) = vad.accept_waveform(&samples);
                        if !segment_ready {
                            continue;
                        }

                        for seg in vad.pop_all_segments() {
                            // Ignore tiny clicks (<0.20s) or long background chatter (>8s)
                            if seg.len() < 3_200 || seg.len() > 16_000 * 8 {
                                continue;
                            }
                            let norm = normalize_segment_for_asr(&seg);
                            let decoded = match stt.lock().await.transcribe_samples(norm, &cfg).await {
                                Ok(t) => t,
                                Err(_) => continue,
                            };

                            if let Some(trigger) = parse_wake_phrase(&decoded) {
                                let _ = child.kill().await;
                                let _ = trigger_tx.send(trigger);
                                tokio::time::sleep(Duration::from_millis(450)).await;
                                break;
                            }
                        }

                        if *paused_rx.borrow_and_update() {
                            let _ = child.kill().await;
                            break;
                        }
                    }
                }
            }
        }
    });
}

/// Token-based, punctuation-tolerant wake-call detector specifically calibrated for
/// French pronunciation of "Hey Aura" ("hey ora", "hé ora", "e ora", "et aura", "hey, ora", "dis aura").
pub fn parse_wake_phrase(raw: &str) -> Option<WakeTrigger> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Extract normalized alphanumeric word tokens along with their byte end offsets in `trimmed`
    let tokens = extract_word_spans(trimmed);
    if tokens.is_empty() {
        return None;
    }

    let w0 = &tokens[0].norm;

    // 1. Two-word wake calls: e.g. "Hey Aura", "Hey, Ora", "E ora", "É honra", "Et aura", "Dis Aura"
    if tokens.len() >= 2 {
        let w1 = &tokens[1].norm;
        const FIRST_WORDS: &[&str] = &[
            "hey", "he", "eh", "et", "est", "e", "ei", "ai", "ay", "dis", "dit", "ok", "okay",
            "salut", "bonjour", "allô", "allo",
        ];
        const SECOND_WORDS: &[&str] = &[
            "aura", "ora", "hora", "orra", "horra", "honra", "auras", "laura", "nora", "zora",
            "cora", "dora", "aurora", "aurat", "aurah", "orah",
        ];

        if FIRST_WORDS.contains(&w0.as_str()) && SECOND_WORDS.contains(&w1.as_str()) {
            let tail = trimmed.get(tokens[1].end_byte..).unwrap_or("");
            return Some(build_trigger_from_tail(tail));
        }
    }

    // 2. Fused single-word phonetic wake calls ("Eora", "Heyora", "Dyora", "Didora")
    const FUSED_WAKE: &[&str] = &[
        "eora", "eyora", "heyora", "heyaura", "heora", "dyora", "diora", "didora", "ayora",
    ];
    if FUSED_WAKE.contains(&w0.as_str()) {
        let tail = trimmed.get(tokens[0].end_byte..).unwrap_or("");
        return Some(build_trigger_from_tail(tail));
    }

    // 3. Standalone short phonetic hits when Parakeet compresses "Hé ora" -> "Aya" / "Ora" / "Aura"
    const STANDALONE_SHORT: &[&str] = &["aura", "ora", "hora", "honra", "aya"];
    if STANDALONE_SHORT.contains(&w0.as_str()) {
        if tokens.len() == 1 {
            return Some(WakeTrigger::ListenOnly);
        }
        // Allow "Aura, <command>" or "Ora, <command>" ONLY with explicit pause punctuation
        // so normal French grammar ("Aura-t-il...", "Aura besoin...") never false-triggers!
        if matches!(w0.as_str(), "aura" | "ora" | "hora") {
            let after_w0 = trimmed.get(tokens[0].end_byte..).unwrap_or("").trim_start();
            if after_w0.starts_with(',') || after_w0.starts_with(':') || after_w0.starts_with('!') {
                return Some(build_trigger_from_tail(after_w0));
            }
        }
    }

    None
}

struct WordSpan {
    norm: String,
    end_byte: usize,
}

fn extract_word_spans(s: &str) -> Vec<WordSpan> {
    let mut spans = Vec::new();
    let mut cur = String::new();
    let mut cur_end = 0usize;

    for (idx, ch) in s.char_indices() {
        if ch.is_alphanumeric() {
            cur.push(fold_french_char(ch));
            cur_end = idx + ch.len_utf8();
        } else if !cur.is_empty() {
            spans.push(WordSpan {
                norm: std::mem::take(&mut cur),
                end_byte: cur_end,
            });
            if spans.len() >= 4 {
                break;
            }
        }
    }
    if !cur.is_empty() {
        spans.push(WordSpan {
            norm: cur,
            end_byte: cur_end,
        });
    }
    spans
}

fn fold_french_char(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'à' | 'â' | 'ä' => 'a',
        'î' | 'ï' => 'i',
        'ô' | 'ö' => 'o',
        'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        other => other,
    }
}

fn build_trigger_from_tail(tail: &str) -> WakeTrigger {
    let clean = tail
        .trim_start_matches(|c: char| matches!(c, ',' | ':' | ';' | '!' | '?' | '.' | ' ' | '-' | '—'))
        .trim_end_matches('»')
        .trim();

    if clean.chars().count() < 3 {
        WakeTrigger::ListenOnly
    } else {
        WakeTrigger::OneShotCommand(clean.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_hey_ora_and_hey_aura_variants() {
        assert_eq!(parse_wake_phrase("Hey Aura"), Some(WakeTrigger::ListenOnly));
        assert_eq!(parse_wake_phrase("Hey, Aura."), Some(WakeTrigger::ListenOnly));
        assert_eq!(parse_wake_phrase("Hey ora"), Some(WakeTrigger::ListenOnly));
        assert_eq!(parse_wake_phrase("E ora"), Some(WakeTrigger::ListenOnly));
        assert_eq!(parse_wake_phrase("É honra."), Some(WakeTrigger::ListenOnly));
        assert_eq!(parse_wake_phrase("Aya"), Some(WakeTrigger::ListenOnly));
        assert_eq!(parse_wake_phrase("Ora."), Some(WakeTrigger::ListenOnly));
        assert_eq!(parse_wake_phrase("Aura."), Some(WakeTrigger::ListenOnly));
        assert_eq!(parse_wake_phrase("Hey, Laura!"), Some(WakeTrigger::ListenOnly));
        assert_eq!(parse_wake_phrase("Dyora."), Some(WakeTrigger::ListenOnly));
        assert_eq!(
            parse_wake_phrase("Et aura, quelle heure est-il ?"),
            Some(WakeTrigger::OneShotCommand("quelle heure est-il ?".to_string()))
        );
        assert_eq!(
            parse_wake_phrase("Didora, monte le son."),
            Some(WakeTrigger::OneShotCommand("monte le son.".to_string()))
        );
        assert_eq!(
            parse_wake_phrase("Hey, ora, ouvre un terminal"),
            Some(WakeTrigger::OneShotCommand("ouvre un terminal".to_string()))
        );
        assert_eq!(
            parse_wake_phrase("Aura, baisse la luminosité"),
            Some(WakeTrigger::OneShotCommand("baisse la luminosité".to_string()))
        );
    }

    #[test]
    fn ignores_normal_french_sentences() {
        assert_eq!(parse_wake_phrase("Bonjour, il fait beau aujourd'hui sur Linux."), None);
        assert_eq!(parse_wake_phrase("Il aura fallu beaucoup de temps."), None);
        assert_eq!(parse_wake_phrase("Aura-t-il le temps demain ?"), None);
        assert_eq!(parse_wake_phrase("Aura besoin de plus de RAM."), None);
        assert_eq!(parse_wake_phrase("Et alors, comment ça va ?"), None);
        assert_eq!(parse_wake_phrase("Aya est venue hier soir."), None);
    }
}
