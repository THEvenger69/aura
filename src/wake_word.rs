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
    /// User said "Hey Aura" / "Dis Aura" alone -> open Aura and listen for command.
    ListenOnly,
    /// User spoke a one-shot command ("Hey Aura, quelle heure est-il ?") -> execute immediately!
    OneShotCommand(String),
}

/// Ultra-low-CPU hands-free wake-word loop powered by Silero VAD (0.3% CPU idle) + warm Parakeet v3.
/// Supports both "Hey Aura" (two-step) and "Hey Aura, <commande>" (Apple-style one-shot!).
pub fn spawn_wake_word_loop(
    cfg: AuraConfig,
    stt: Arc<Mutex<SttEngine>>,
    mut paused_rx: watch::Receiver<bool>,
    trigger_tx: mpsc::UnboundedSender<WakeTrigger>,
) {
    tokio::spawn(async move {
        let mut vad = match SileroVad::new(&cfg.stt.silero_vad_model, 0.42, 0.40, 0.18) {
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
            tokio::time::sleep(Duration::from_millis(600)).await;
            if *paused_rx.borrow_and_update() {
                continue;
            }

            let Ok(mut child) = Command::new("pw-record")
                .args(["--format=s16", "--rate=16000", "--channels=1", "-"])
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
            let mut live_gain = 2.8_f32;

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
                        } else if live_gain < 2.8 {
                            live_gain = (live_gain + 0.01).min(2.8);
                        }

                        for s in &mut samples {
                            *s = (*s * live_gain).clamp(-1.0, 1.0);
                        }

                        let (_is_speech, segment_ready) = vad.accept_waveform(&samples);
                        if !segment_ready {
                            continue;
                        }

                        for seg in vad.pop_all_segments() {
                            // Ignore tiny clicks (<0.25s) or long background chatter (>7.5s)
                            if seg.len() < 4_000 || seg.len() > 16_000 * 8 {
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

/// Checks whether a transcribed utterance starts with a French/English wake call
/// ("Hey Aura", "Hé Aura", "Dis Aura", standalone "Aura", etc.) without false positives
/// on normal French sentences like "Il aura fallu..." or "Aura-t-il le temps ?".
pub fn parse_wake_phrase(raw: &str) -> Option<WakeTrigger> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let lower = trimmed.to_lowercase();
    let lower_clean = lower
        .trim_start_matches(|c: char| matches!(c, '«' | '"' | '\'' | ' ' | '—' | '-'))
        .trim();

    // Multi-word wake prefixes (including Parakeet's natural French phonetic renderings)
    const WAKE_PREFIXES: &[&str] = &[
        "hey aura",
        "hé aura",
        "eh aura",
        "et aura",
        "est aura",
        "hey ora",
        "hé ora",
        "hey laura",
        "dis aura",
        "dit aura",
        "dis-moi aura",
        "dyora",
        "diora",
        "didora",
        "ok aura",
        "okay aura",
        "salut aura",
        "bonjour aura",
    ];

    for prefix in WAKE_PREFIXES {
        if let Some(after) = strip_prefix_at_boundary(lower_clean, prefix) {
            return Some(build_trigger_from_tail(trimmed, lower_clean, after));
        }
    }

    // Standalone "Aura" (or "Aura, <command>" with explicit pause comma/colon/exclamation)
    // Rejects French verb "Aura-t-il..." or "Aura besoin..."
    if let Some(after) = lower_clean.strip_prefix("aura") {
        let trimmed_after = after.trim();
        if trimmed_after.is_empty()
            || trimmed_after
                .chars()
                .all(|c| matches!(c, '.' | '!' | '?' | ',' | ' ' | '»'))
        {
            return Some(WakeTrigger::ListenOnly);
        }
        if let Some(cmd_after_punct) = trimmed_after
            .strip_prefix(',')
            .or_else(|| trimmed_after.strip_prefix(':'))
            .or_else(|| trimmed_after.strip_prefix('!'))
        {
            let rest = cmd_after_punct.trim();
            if rest.chars().count() >= 3 {
                return Some(build_trigger_from_tail(trimmed, lower_clean, rest));
            }
        }
    }

    None
}

fn strip_prefix_at_boundary<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = s.strip_prefix(prefix)?;
    if rest.is_empty() {
        return Some("");
    }
    let first = rest.chars().next()?;
    if first.is_alphanumeric() {
        return None;
    }
    Some(rest)
}

fn build_trigger_from_tail(original: &str, lower_clean: &str, lower_tail: &str) -> WakeTrigger {
    let stripped_lower = lower_tail
        .trim_start_matches(|c: char| matches!(c, ',' | ':' | ';' | '!' | '?' | '.' | ' ' | '-'))
        .trim();

    if stripped_lower.chars().count() < 3 {
        return WakeTrigger::ListenOnly;
    }

    // Preserve original casing from `original` for the command portion
    let lower_orig = original.to_lowercase();
    if let Some(pos) = lower_orig.rfind(stripped_lower)
        && let Some(orig_slice) = original.get(pos..)
    {
        let clean_cmd = orig_slice.trim().trim_end_matches('»').trim();
        if !clean_cmd.is_empty() {
            return WakeTrigger::OneShotCommand(clean_cmd.to_string());
        }
    }
    let _ = lower_clean;
    WakeTrigger::OneShotCommand(stripped_lower.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_wake_calls_and_one_shot_commands() {
        assert_eq!(parse_wake_phrase("Hey Aura"), Some(WakeTrigger::ListenOnly));
        assert_eq!(parse_wake_phrase("Hé Aura !"), Some(WakeTrigger::ListenOnly));
        assert_eq!(parse_wake_phrase("Aura."), Some(WakeTrigger::ListenOnly));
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
            parse_wake_phrase("Aura, ouvre un terminal"),
            Some(WakeTrigger::OneShotCommand("ouvre un terminal".to_string()))
        );
    }

    #[test]
    fn ignores_normal_french_sentences() {
        assert_eq!(parse_wake_phrase("Bonjour, il fait beau aujourd'hui sur Linux."), None);
        assert_eq!(parse_wake_phrase("Il aura fallu beaucoup de temps."), None);
        assert_eq!(parse_wake_phrase("Aura-t-il le temps demain ?"), None);
        assert_eq!(parse_wake_phrase("Aura besoin de plus de RAM."), None);
    }
}
