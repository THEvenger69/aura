use crate::audio_capture::encode_wav_16k_f32;
use crate::config::AuraConfig;
use crate::sherpa::ParakeetRecognizer;
use anyhow::{Context, Result, bail};
use reqwest::multipart;
use serde_json::Value;
use std::env;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::time::sleep;

/// Multi-backend French/Multilingual STT engine:
/// 1. Primary (`"parakeet"`): NVIDIA Parakeet TDT 0.6B v3 (int8) via Sherpa-ONNX C API in-process (~180-350ms, ~4.5% WER, 0 hallucinations)
/// 2. Cloud (`"cloud"`): Groq / OpenAI-compatible Whisper API (`whisper-large-v3-turbo`)
/// 3. Legacy fallback (`"whisper"`): Local `whisper-server`
pub struct SttEngine {
    parakeet: Option<Arc<ParakeetRecognizer>>,
    server_child: Option<Child>,
    http: reqwest::Client,
}

impl SttEngine {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_default();
        Self {
            parakeet: None,
            server_child: None,
            http,
        }
    }

    fn is_whisper_running(&mut self) -> bool {
        if let Some(child) = &mut self.server_child {
            match child.try_wait() {
                Ok(None) => return true,
                _ => {
                    self.server_child = None;
                }
            }
        }
        false
    }

    /// Loads Parakeet TDT 0.6B v3 (int8) on a background blocking thread as soon as the user invokes Aura,
    /// overlapping model warm-up with the user's speech.
    pub async fn warm_up(&mut self, cfg: &AuraConfig) -> Result<()> {
        if cfg.stt.provider == "cloud"
            && env::var(&cfg.stt.cloud_api_key_env)
                .map(|k| !k.trim().is_empty())
                .unwrap_or(false)
        {
            return Ok(());
        }

        if cfg.stt.provider != "whisper" && cfg.stt.parakeet_dir.exists() {
            if self.parakeet.is_none() {
                let dir = cfg.stt.parakeet_dir.clone();
                let threads = cfg.stt.threads;
                let rec = tokio::task::spawn_blocking(move || {
                    ParakeetRecognizer::new(&dir, threads)
                })
                .await
                .context("Tâche de chargement Parakeet interrompue")??;
                self.parakeet = Some(Arc::new(rec));
            }
            return Ok(());
        }

        if self.is_whisper_running() {
            return Ok(());
        }

        let bin = &cfg.stt.whisper_server_bin;
        let model = cfg.effective_stt_model();
        if !bin.exists() || !model.exists() {
            return Ok(());
        }

        let child = Command::new(bin)
            .args([
                "-m",
                &model.to_string_lossy(),
                "-l",
                &cfg.stt.language,
                "-t",
                &cfg.stt.threads.to_string(),
                "--host",
                "127.0.0.1",
                "--port",
                &cfg.stt.server_port.to_string(),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .context("Échec du démarrage de whisper-server")?;

        self.server_child = Some(child);
        Ok(())
    }

    /// Transcribes pre-normalized 16 kHz mono float samples (`[-1.0, 1.0]`).
    pub async fn transcribe_samples(
        &mut self,
        normalized_samples: Vec<f32>,
        cfg: &AuraConfig,
    ) -> Result<String> {
        if normalized_samples.is_empty() {
            return Ok(String::new());
        }

        // 1. Optional Cloud provider (Groq / OpenAI Whisper Turbo)
        if cfg.stt.provider == "cloud"
            && let Ok(api_key) = env::var(&cfg.stt.cloud_api_key_env)
            && !api_key.trim().is_empty()
        {
            let wav_bytes = encode_wav_16k_f32(&normalized_samples);
            if let Ok(text) = self.transcribe_cloud(wav_bytes, cfg, api_key.trim()).await {
                return Ok(clean_hallucinations(&text));
            }
        }

        // 2. Primary Local Engine: NVIDIA Parakeet TDT 0.6B v3 (int8)
        if cfg.stt.provider != "whisper" && cfg.stt.parakeet_dir.exists() {
            if self.parakeet.is_none() {
                self.warm_up(cfg).await?;
            }
            if let Some(ref rec) = self.parakeet {
                let rec_clone = Arc::clone(rec);
                let text = tokio::task::spawn_blocking(move || {
                    rec_clone.transcribe_samples(&normalized_samples)
                })
                .await
                .context("Décodage Parakeet interrompu")??;
                return Ok(clean_hallucinations(&text));
            }
        }

        // 3. Fallback: Local whisper-server
        let wav_bytes = encode_wav_16k_f32(&normalized_samples);
        self.transcribe_whisper_fallback(wav_bytes, cfg).await
    }

    async fn wait_until_ready(&mut self, port: u16) -> Result<()> {
        let addr = format!("127.0.0.1:{port}");
        for _ in 0..40 {
            if TcpStream::connect(&addr).await.is_ok() {
                return Ok(());
            }
            sleep(Duration::from_millis(60)).await;
        }
        bail!("whisper-server n'a pas répondu sur {addr}")
    }

    async fn transcribe_whisper_fallback(
        &mut self,
        wav_bytes: Vec<u8>,
        cfg: &AuraConfig,
    ) -> Result<String> {
        let bin = &cfg.stt.whisper_server_bin;
        let model = cfg.effective_stt_model();
        if !bin.exists() || !model.exists() {
            bail!(
                "Aucun moteur STT local trouvé ({} ou {}).",
                cfg.stt.parakeet_dir.display(),
                model.display()
            );
        }

        if !self.is_whisper_running() {
            self.warm_up(cfg).await?;
        }
        self.wait_until_ready(cfg.stt.server_port).await?;

        let file_part = multipart::Part::bytes(wav_bytes)
            .file_name("utterance.wav")
            .mime_str("audio/wav")?;

        let form = multipart::Form::new()
            .part("file", file_part)
            .text("temperature", "0.0")
            .text("response_format", "json")
            .text("language", cfg.stt.language.clone())
            .text(
                "prompt",
                "Bonjour. Assistant vocal Aura sur Linux, Omarchy, Hyprland, Wayland, Antigravity, Gemini.",
            );

        let url = format!("http://127.0.0.1:{}/inference", cfg.stt.server_port);
        let resp = self
            .http
            .post(&url)
            .multipart(form)
            .send()
            .await
            .context("Requête STT vers whisper-server échouée")?;

        let json: Value = resp.json().await?;
        let raw_text = json
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();

        Ok(clean_hallucinations(raw_text))
    }

    async fn transcribe_cloud(
        &self,
        wav_bytes: Vec<u8>,
        cfg: &AuraConfig,
        api_key: &str,
    ) -> Result<String> {
        let file_part = multipart::Part::bytes(wav_bytes)
            .file_name("utterance.wav")
            .mime_str("audio/wav")?;

        let form = multipart::Form::new()
            .part("file", file_part)
            .text("model", cfg.stt.cloud_model.clone())
            .text("language", cfg.stt.language.clone())
            .text("response_format", "json")
            .text("temperature", "0.0");

        let resp = self
            .http
            .post(&cfg.stt.cloud_url)
            .bearer_auth(api_key)
            .multipart(form)
            .send()
            .await?
            .error_for_status()?;

        let json: Value = resp.json().await?;
        Ok(json
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string())
    }

    pub async fn shutdown(&mut self) {
        self.parakeet = None;
        if let Some(mut child) = self.server_child.take() {
            let _ = child.kill().await;
        }
    }
}

fn clean_hallucinations(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let lower = trimmed.to_lowercase();
    let known_artifacts = [
        "sous-titres réalisés",
        "amara.org",
        "merci d'avoir regardé",
        "abonnez-vous",
        "[blank_audio]",
        "(musique)",
        "[musique]",
        "sous-titrage st'",
        "sous-titrage société radio-canada",
    ];
    for pat in known_artifacts {
        if lower.contains(pat) && lower.len() < 80 {
            return String::new();
        }
    }
    apply_tech_glossary(trimmed)
}

/// Normalizes common French phonetic transcriptions of Linux / Omarchy / AI ecosystem terms.
fn apply_tech_glossary(input: &str) -> String {
    const GLOSSARY: &[(&str, &str)] = &[
        ("iprlant", "Hyprland"),
        ("iprland", "Hyprland"),
        ("hyperland", "Hyprland"),
        ("hyprlande", "Hyprland"),
        ("weland", "Wayland"),
        ("waylande", "Wayland"),
        ("exorgs", "Xorg"),
        ("exorg", "Xorg"),
        ("omarchi", "Omarchy"),
        ("omarshi", "Omarchy"),
        ("omarkie", "Omarchy"),
        ("antigravité", "Antigravity"),
        ("anti-gravité", "Antigravity"),
        ("gémini", "Gemini"),
        ("païpewire", "PipeWire"),
        ("pipe wire", "PipeWire"),
    ];

    let mut result = input.to_string();
    for &(wrong_lower, canonical) in GLOSSARY {
        let mut search_from = 0;
        while let Some(rel_idx) = result[search_from..].to_lowercase().find(wrong_lower) {
            let start = search_from + rel_idx;
            // Verify byte length matches UTF-8 slice length safely
            let matched_char_count = wrong_lower.chars().count();
            let end = result[start..]
                .char_indices()
                .nth(matched_char_count)
                .map(|(i, _)| start + i)
                .unwrap_or(result.len());

            let before_ok = start == 0
                || !result[..start]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric());
            let after_ok = end == result.len()
                || !result[end..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphanumeric());

            if before_ok && after_ok {
                result.replace_range(start..end, canonical);
                search_from = start + canonical.len();
            } else {
                search_from = end;
            }
        }
    }
    result
}
