use crate::config::WakeWordConfig;
use crate::sherpa::WakeWordSpotter;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::{mpsc, watch};

/// Background ultra-low-CPU wake-word listener ("Hey Aura" / "Dis Aura").
/// Automatically releases PipeWire whenever `paused_rx` is `true` (active session or TTS playback)
/// and resumes cleanly once Aura returns to idle.
pub fn spawn_wake_word_loop(
    cfg: WakeWordConfig,
    mut paused_rx: watch::Receiver<bool>,
    trigger_tx: mpsc::UnboundedSender<String>,
) {
    tokio::spawn(async move {
        let model_dir = cfg.model_dir.clone();
        let score = cfg.keywords_score;
        let threshold = cfg.keywords_threshold;

        // Load tiny 5MB Zipformer KWS model off the async executor
        let spotter_res = tokio::task::spawn_blocking(move || {
            WakeWordSpotter::new(&model_dir, score, threshold)
        })
        .await;

        let mut spotter = match spotter_res {
            Ok(Ok(s)) => s,
            Ok(Err(e)) => {
                eprintln!("[aura] Détection 'Hey Aura' indisponible : {e}");
                return;
            }
            Err(_) => return,
        };

        loop {
            // Sleep with 0% CPU while paused (Aura is open, speaking, or wake word toggled off)
            while *paused_rx.borrow_and_update() {
                if paused_rx.changed().await.is_err() {
                    return;
                }
            }

            // Brief cooldown after Aura closes / finishes speaking to avoid self-trigger
            tokio::time::sleep(Duration::from_millis(550)).await;
            if *paused_rx.borrow_and_update() {
                continue;
            }

            spotter.reset();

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
            let mut live_gain = 2.6_f32;
            let mut last_sound = Instant::now();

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

                        let mut sum_sq = 0.0_f64;
                        let mut peak = 0.0_f32;
                        for (i, pair) in chunk_bytes.chunks_exact(2).enumerate() {
                            let raw = (i16::from_le_bytes([pair[0], pair[1]]) as f32) / 32768.0;
                            // 80 Hz high-pass filter
                            let y = 0.9695 * (prev_y + raw - prev_x);
                            prev_x = raw;
                            prev_y = y;
                            samples[i] = y;
                            sum_sq += (y as f64) * (y as f64);
                            let a = y.abs();
                            if a > peak {
                                peak = a;
                            }
                        }

                        if peak * live_gain > 0.90 {
                            live_gain = (0.85 / peak).max(1.0);
                        } else if live_gain < 2.6 {
                            live_gain = (live_gain + 0.01).min(2.6);
                        }

                        let rms = ((sum_sq / 512.0).sqrt()) as f32;
                        if rms > 0.0022 {
                            last_sound = Instant::now();
                        }

                        // Energy gate: skip neural KWS inference during dead room silence (<0.3% idle CPU!)
                        if last_sound.elapsed() > Duration::from_millis(1400) {
                            continue;
                        }

                        for s in &mut samples {
                            *s = (*s * live_gain).clamp(-1.0, 1.0);
                        }

                        if let Some(kw) = spotter.feed(&samples) {
                            let _ = child.kill().await;
                            let _ = trigger_tx.send(kw);
                            // Wait briefly for orchestrator to set paused=true
                            tokio::time::sleep(Duration::from_millis(400)).await;
                            break;
                        }
                    }
                }
            }
        }
    });
}
