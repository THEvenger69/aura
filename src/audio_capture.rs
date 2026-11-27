use crate::config::AuraConfig;
use crate::ipc::{UiEvent, VisualMode};
use crate::sherpa::SileroVad;
use crate::stt::SttEngine;
use anyhow::{Context, Result};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::{Mutex, mpsc, watch};

pub enum StreamingVoiceOutcome {
    Transcript(String),
    EmptyOrCancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureSignal {
    Running,
    FinishNow,
    Abort,
}

/// First-order 80 Hz Butterworth high-pass filter @ 16 kHz.
/// Eliminates DC offset, 50 Hz mains hum, plosive thumps, and laptop fan rumble.
struct HighPassFilter80Hz {
    prev_x: f32,
    prev_y: f32,
}

impl HighPassFilter80Hz {
    fn new() -> Self {
        Self {
            prev_x: 0.0,
            prev_y: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        // alpha = 1 / (1 + 2*pi*80/16000) ≈ 0.9695
        let y = 0.9695 * (self.prev_y + x - self.prev_x);
        self.prev_x = x;
        self.prev_y = y;
        y
    }
}

/// Normalizes a speech segment to -1.4 dBFS (peak 0.85) with residual DC removal
/// and adds 80ms lead-in + 180ms trailing zero-padding for FastConformer-TDT lookahead.
pub fn normalize_segment_for_asr(raw_segment: &[f32]) -> Vec<f32> {
    if raw_segment.is_empty() {
        return Vec::new();
    }

    let mean: f32 = raw_segment.iter().copied().sum::<f32>() / (raw_segment.len() as f32);
    let mut max_abs = 0.0_f32;
    for &s in raw_segment {
        let centered = (s - mean).abs();
        if centered > max_abs {
            max_abs = centered;
        }
    }

    // Up to +28 dB (25x) boost for quiet internal laptop mics while ignoring dead silence
    let gain = if max_abs > 0.0025 {
        (0.85 / max_abs).clamp(0.85, 25.0)
    } else {
        1.0
    };

    let lead_pad = 1280; // 80 ms @ 16 kHz
    let tail_pad = 2880; // 180 ms @ 16 kHz (flushes FastConformer 8x subsampling window)
    let mut out = Vec::with_capacity(lead_pad + raw_segment.len() + tail_pad);
    out.resize(lead_pad, 0.0);

    for &s in raw_segment {
        let v = ((s - mean) * gain).clamp(-0.98, 0.98);
        out.push(v);
    }

    out.resize(out.len() + tail_pad, 0.0);
    out
}

/// Encodes normalized f32 samples into 16-bit 16kHz mono WAV (used for Cloud/Whisper fallback).
pub fn encode_wav_16k_f32(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let riff_len = 36 + data_len;
    let mut buf = Vec::with_capacity(44 + samples.len() * 2);

    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&riff_len.to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16_u32.to_le_bytes());
    buf.extend_from_slice(&1_u16.to_le_bytes());
    buf.extend_from_slice(&1_u16.to_le_bytes());
    buf.extend_from_slice(&16_000_u32.to_le_bytes());
    buf.extend_from_slice(&32_000_u32.to_le_bytes());
    buf.extend_from_slice(&2_u16.to_le_bytes());
    buf.extend_from_slice(&16_u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_len.to_le_bytes());

    for &f in samples {
        let s = (f.clamp(-1.0, 1.0) * 32767.0) as i16;
        buf.extend_from_slice(&s.to_le_bytes());
    }
    buf
}

/// Captures 16 kHz mono audio from PipeWire, runs neural Silero VAD + 80 Hz high-pass filtering,
/// transcribes intermediate clauses LIVE as you speak, and returns the full joined transcript!
pub async fn capture_and_transcribe_live(
    mut ctl_rx: watch::Receiver<CaptureSignal>,
    ui_tx: mpsc::UnboundedSender<UiEvent>,
    stt: Arc<Mutex<SttEngine>>,
    cfg: AuraConfig,
    auto_vad: bool,
) -> Result<StreamingVoiceOutcome> {
    let mut child = Command::new("pw-record")
        .args([
            "--raw",
            "--format=s16",
            "--rate=16000",
            "--channels=1",
            "-P",
            "{ node.name = aura-voice application.name = aura }",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .context("Impossible de lancer pw-record (PipeWire)")?;

    let mut stdout = child
        .stdout
        .take()
        .context("Flux audio PipeWire indisponible")?;

    // Silero VAD splits natural clauses at 450ms pauses for live partial transcription,
    // while our outer turn timer waits `cfg.vad_silence_ms` (default 1150ms) of continuous silence
    // before submitting the full request to Gemini 4 Hydrogen!
    let mut silero = SileroVad::new(
        &cfg.stt.silero_vad_model,
        cfg.vad_threshold,
        0.45,
        0.16,
    )
    .ok();

    let mut hpf = HighPassFilter80Hz::new();
    let mut live_vad_gain = 2.8_f32;

    let mut chunk_bytes = [0_u8; 1024]; // 512 samples = 32 ms @ 16 kHz
    let mut chunk_f32 = [0.0_f32; 512];
    let mut vad_chunk_f32 = [0.0_f32; 512];
    let mut fallback_all_samples: Vec<f32> = Vec::with_capacity(16_000 * 8);

    let mut any_speech_started = false;
    let mut notified_voice_active = false;
    let mut last_speech_instant = Instant::now();
    let started_at = Instant::now();
    let end_silence_limit = Duration::from_millis(cfg.vad_silence_ms.max(750));
    let no_speech_timeout = Duration::from_secs(11);
    let max_duration = Duration::from_secs(55);

    let mut recognized_parts: Vec<String> = Vec::new();

    loop {
        tokio::select! {
            _ = ctl_rx.changed() => {
                let sig = *ctl_rx.borrow_and_update();
                match sig {
                    CaptureSignal::Abort => {
                        let _ = child.kill().await;
                        let _ = ui_tx.send(UiEvent::AudioLevel(0.0));
                        return Ok(StreamingVoiceOutcome::EmptyOrCancelled);
                    }
                    CaptureSignal::FinishNow => {
                        break;
                    }
                    CaptureSignal::Running => {}
                }
            }
            read_res = stdout.read_exact(&mut chunk_bytes) => {
                if read_res.is_err() {
                    break;
                }

                let mut sum_sq = 0.0_f64;
                let mut chunk_peak = 0.0_f32;

                for (i, pair) in chunk_bytes.chunks_exact(2).enumerate() {
                    let raw = (i16::from_le_bytes([pair[0], pair[1]]) as f32) / 32768.0;
                    let filtered = hpf.process(raw);
                    chunk_f32[i] = filtered;
                    sum_sq += (filtered as f64) * (filtered as f64);
                    let a = filtered.abs();
                    if a > chunk_peak {
                        chunk_peak = a;
                    }
                }

                // Adapt VAD pre-gain smoothly so quiet laptop mics (e.g. 40-50% volume)
                // hit Silero VAD cleanly without clipping loud speakers
                if chunk_peak * live_vad_gain > 0.90 {
                    live_vad_gain = (0.85 / chunk_peak).max(1.0);
                } else if live_vad_gain < 2.8 {
                    live_vad_gain = (live_vad_gain + 0.01).min(2.8);
                }

                let mut boosted_sum_sq = 0.0_f64;
                for i in 0..512 {
                    let v = (chunk_f32[i] * live_vad_gain).clamp(-1.0, 1.0);
                    vad_chunk_f32[i] = v;
                    boosted_sum_sq += (v as f64) * (v as f64);
                }

                let rms = ((sum_sq / 512.0).sqrt()) as f32;
                let boosted_rms = ((boosted_sum_sq / 512.0).sqrt()) as f32;
                // Subtract ambient noise floor so silence stays calm while every spoken syllable surges
                let visual_level = ((boosted_rms - 0.008).max(0.0) * 6.5)
                    .powf(0.62)
                    .clamp(0.0, 1.0);
                let _ = ui_tx.send(UiEvent::AudioLevel(visual_level));

                if let Some(ref mut vad) = silero {
                    let (is_speech_now, has_segment) = vad.accept_waveform(&vad_chunk_f32);
                    if is_speech_now {
                        any_speech_started = true;
                        last_speech_instant = Instant::now();
                        if !notified_voice_active {
                            notified_voice_active = true;
                            let _ = ui_tx.send(UiEvent::SetMode {
                                mode: VisualMode::Listening,
                                status_text: "🎙️ Parole détectée…".to_string(),
                            });
                        }
                    }

                    if has_segment {
                        any_speech_started = true;
                        let segments = vad.pop_all_segments();
                        for seg in segments {
                            let norm = normalize_segment_for_asr(&seg);
                            if let Ok(piece) = stt.lock().await.transcribe_samples(norm, &cfg).await
                                && !piece.trim().is_empty()
                            {
                                recognized_parts.push(piece.trim().to_string());
                                let joined = recognized_parts.join(" ");
                                let _ = ui_tx.send(UiEvent::PartialTranscript(joined));
                            }
                        }
                    }
                } else {
                    // Fallback RMS VAD if silero_vad.onnx is missing
                    fallback_all_samples.extend_from_slice(&chunk_f32);
                    if rms >= cfg.vad_rms_threshold {
                        any_speech_started = true;
                        last_speech_instant = Instant::now();
                    }
                }

                if auto_vad {
                    if any_speech_started && last_speech_instant.elapsed() >= end_silence_limit {
                        break;
                    }
                    if !any_speech_started && started_at.elapsed() >= no_speech_timeout {
                        let _ = child.kill().await;
                        let _ = ui_tx.send(UiEvent::AudioLevel(0.0));
                        return Ok(StreamingVoiceOutcome::EmptyOrCancelled);
                    }
                }

                if started_at.elapsed() >= max_duration {
                    break;
                }
            }
        }
    }

    let _ = child.kill().await;
    let _ = ui_tx.send(UiEvent::AudioLevel(0.0));

    let _ = ui_tx.send(UiEvent::SetMode {
        mode: VisualMode::Thinking,
        status_text: "Finalisation de la transcription…".to_string(),
    });

    // Flush any remaining speech tail held inside Silero VAD
    if let Some(ref mut vad) = silero {
        if vad.flush() {
            for seg in vad.pop_all_segments() {
                let norm = normalize_segment_for_asr(&seg);
                if let Ok(piece) = stt.lock().await.transcribe_samples(norm, &cfg).await
                    && !piece.trim().is_empty()
                {
                    recognized_parts.push(piece.trim().to_string());
                }
            }
        }
    } else if !fallback_all_samples.is_empty() && (any_speech_started || !auto_vad) {
        let norm = normalize_segment_for_asr(&fallback_all_samples);
        if let Ok(piece) = stt.lock().await.transcribe_samples(norm, &cfg).await
            && !piece.trim().is_empty()
        {
            recognized_parts.push(piece.trim().to_string());
        }
    }

    let final_text = recognized_parts.join(" ").trim().to_string();
    if final_text.is_empty() {
        return Ok(StreamingVoiceOutcome::EmptyOrCancelled);
    }

    Ok(StreamingVoiceOutcome::Transcript(final_text))
}
