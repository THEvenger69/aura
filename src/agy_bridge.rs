use crate::config::AuraConfig;
use anyhow::{Context, Result, bail};
use reqwest::Client;
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;
use tokio::sync::mpsc;

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum AgyStreamEvent {
    ToolActive { badge: String },
    ToolDone,
    TextDelta(String),
    TurnDone,
    Error(String),
}

#[derive(Debug, Clone)]
struct ChatTurn {
    role: &'static str, // "user" | "model"
    text: String,
}

/// Direct streaming API client (Google Gemini API or OpenAI-compatible endpoint) using an API key.
/// Preserves multi-turn conversation history in memory and streams SSE deltas in real time.
pub struct AgyBridge {
    client: Client,
    history: Vec<ChatTurn>,
}

impl AgyBridge {
    pub fn new() -> Self {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(12))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            client,
            history: Vec::new(),
        }
    }

    /// Sends a user prompt via API key and streams back text deltas in real time.
    pub async fn run_turn(
        &mut self,
        user_prompt: &str,
        cfg: &AuraConfig,
        cwd: &Path,
        window_title: &str,
        event_tx: mpsc::UnboundedSender<AgyStreamEvent>,
    ) -> Result<()> {
        let Some(api_key) = cfg.api.resolve_key() else {
            bail!(
                "Clé API manquante : définissez {} ou renseignez api.api_key dans ~/.config/aura/config.toml (ou créez ~/.config/aura/api_key).",
                cfg.api.api_key_env
            );
        };

        let win_ctx = if window_title.is_empty() {
            String::new()
        } else {
            format!(" Fenêtre active : « {} ».", window_title)
        };
        let system_prompt = format!(
            "Tu es Aura, un assistant vocal et écrit fluide sur Linux (Omarchy/Hyprland). \
             Réponds en français de façon claire, naturelle et concise (ta réponse est à la fois affichée dans une bulle et lue à voix haute). \
             Évite le markdown lourd ou les longs blocs inutiles sauf si demandé. Répertoire actif : `{}`.{}",
            cwd.display(),
            win_ctx
        );

        self.history.push(ChatTurn {
            role: "user",
            text: user_prompt.to_string(),
        });
        if self.history.len() > 20 {
            let drain = self.history.len() - 20;
            self.history.drain(0..drain);
        }

        let provider = cfg.api.provider.trim().to_lowercase();
        let full_reply = if provider == "openai" {
            self.stream_openai(&api_key, cfg, &system_prompt, &event_tx).await
        } else {
            self.stream_gemini(&api_key, cfg, &system_prompt, &event_tx).await
        };

        match full_reply {
            Ok(reply_text) => {
                if !reply_text.trim().is_empty() {
                    self.history.push(ChatTurn {
                        role: "model",
                        text: reply_text,
                    });
                }
                let _ = event_tx.send(AgyStreamEvent::TurnDone);
                Ok(())
            }
            Err(err) => {
                // Pop the failed user turn so history stays consistent
                if self.history.last().is_some_and(|t| t.role == "user") {
                    self.history.pop();
                }
                Err(err)
            }
        }
    }

    async fn stream_gemini(
        &self,
        api_key: &str,
        cfg: &AuraConfig,
        system_prompt: &str,
        event_tx: &mpsc::UnboundedSender<AgyStreamEvent>,
    ) -> Result<String> {
        let base = cfg.api.base_url.trim_end_matches('/');
        let primary = cfg.model.trim().trim_start_matches("models/").to_string();

        // Build candidate list: user's chosen model first, then resilient Gemini Flash fallbacks
        // in case of transient Google HTTP 503 ("high demand") spikes.
        let mut candidates = vec![primary.clone()];
        for fb in [
            "gemini-4-hydrogen",
            "gemini-3.5-flash-lite",
            "gemini-3.8-flash",
            "gemini-3.1-flash-lite",
        ] {
            if !candidates.iter().any(|c| c == fb) {
                candidates.push(fb.to_string());
            }
        }

        let contents: Vec<Value> = self
            .history
            .iter()
            .map(|t| {
                json!({
                    "role": t.role,
                    "parts": [{ "text": t.text }]
                })
            })
            .collect();

        let body = json!({
            "system_instruction": {
                "parts": [{ "text": system_prompt }]
            },
            "contents": contents
        });

        let mut last_err = String::new();
        let mut resp_opt = None;

        for (idx, model) in candidates.iter().enumerate() {
            let url = format!("{base}/v1beta/models/{model}:streamGenerateContent?alt=sse");
            let resp = self
                .client
                .post(&url)
                .header("x-goog-api-key", api_key)
                .header("content-type", "application/json")
                .json(&body)
                .send()
                .await
                .context("Impossible de contacter l'API Gemini")?;

            if resp.status().is_success() {
                resp_opt = Some(resp);
                break;
            }

            let status = resp.status();
            let err_body = resp.text().await.unwrap_or_default();
            let detail = serde_json::from_str::<Value>(&err_body)
                .ok()
                .and_then(|v| v.pointer("/error/message").and_then(|m| m.as_str()).map(String::from))
                .unwrap_or_else(|| err_body.chars().take(180).collect());
            last_err = format!("Erreur API Gemini ({status} sur {model}) : {detail}");

            // Only retry/fallback on transient overload (503 Service Unavailable / 429 Too Many Requests / 500)
            let retryable = matches!(status.as_u16(), 429 | 500 | 502 | 503 | 504);
            if !retryable || idx + 1 >= candidates.len() {
                bail!("{last_err}");
            }
            tokio::time::sleep(Duration::from_millis(350)).await;
        }

        let mut resp = match resp_opt {
            Some(r) => r,
            None => bail!("{last_err}"),
        };

        let mut full_text = String::new();
        let mut line_buf = String::new();

        while let Some(chunk) = resp.chunk().await.context("Erreur de lecture du flux SSE Gemini")? {
            let piece = String::from_utf8_lossy(&chunk);
            line_buf.push_str(&piece);

            while let Some(nl) = line_buf.find('\n') {
                let line = line_buf[..nl].trim().to_string();
                line_buf.drain(..=nl);

                let Some(data) = line.strip_prefix("data:") else {
                    continue;
                };
                let json_str = data.trim();
                if json_str.is_empty() || json_str == "[DONE]" {
                    continue;
                }
                let Ok(val) = serde_json::from_str::<Value>(json_str) else {
                    continue;
                };
                if let Some(parts) = val
                    .pointer("/candidates/0/content/parts")
                    .and_then(|p| p.as_array())
                {
                    for part in parts {
                        if let Some(txt) = part.get("text").and_then(|t| t.as_str())
                            && !txt.is_empty()
                        {
                            full_text.push_str(txt);
                            let _ = event_tx.send(AgyStreamEvent::TextDelta(txt.to_string()));
                        }
                    }
                }
            }
        }

        Ok(full_text)
    }

    async fn stream_openai(
        &self,
        api_key: &str,
        cfg: &AuraConfig,
        system_prompt: &str,
        event_tx: &mpsc::UnboundedSender<AgyStreamEvent>,
    ) -> Result<String> {
        let base = cfg.api.base_url.trim_end_matches('/');
        let url = if base.ends_with("/chat/completions") {
            base.to_string()
        } else {
            format!("{base}/v1/chat/completions")
        };

        let mut messages = vec![json!({ "role": "system", "content": system_prompt })];
        for t in &self.history {
            messages.push(json!({
                "role": if t.role == "model" { "assistant" } else { "user" },
                "content": t.text
            }));
        }

        let body = json!({
            "model": cfg.model,
            "messages": messages,
            "stream": true
        });

        let mut resp = self
            .client
            .post(&url)
            .bearer_auth(api_key)
            .header("content-type", "application/json")
            .json(&body)
            .send()
            .await
            .context("Impossible de contacter l'API")?;

        if !resp.status().is_success() {
            let status = resp.status();
            let err_body = resp.text().await.unwrap_or_default();
            bail!("Erreur API ({status}) : {}", err_body.chars().take(180).collect::<String>());
        }

        let mut full_text = String::new();
        let mut line_buf = String::new();

        while let Some(chunk) = resp.chunk().await.context("Erreur de lecture du flux SSE")? {
            let piece = String::from_utf8_lossy(&chunk);
            line_buf.push_str(&piece);

            while let Some(nl) = line_buf.find('\n') {
                let line = line_buf[..nl].trim().to_string();
                line_buf.drain(..=nl);

                let Some(data) = line.strip_prefix("data:") else {
                    continue;
                };
                let json_str = data.trim();
                if json_str.is_empty() || json_str == "[DONE]" {
                    continue;
                }
                let Ok(val) = serde_json::from_str::<Value>(json_str) else {
                    continue;
                };
                if let Some(txt) = val
                    .pointer("/choices/0/delta/content")
                    .and_then(|t| t.as_str())
                    && !txt.is_empty()
                {
                    full_text.push_str(txt);
                    let _ = event_tx.send(AgyStreamEvent::TextDelta(txt.to_string()));
                }
            }
        }

        Ok(full_text)
    }

    /// Clears conversation history (new chat).
    pub async fn reset(&mut self) {
        self.history.clear();
    }
}
