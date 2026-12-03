use crate::agent_tools::{execute_tool, format_badge, gemini_tool_declarations};
use crate::config::AuraConfig;
use anyhow::{Context, Result, bail};
use reqwest::Client;
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;
use tokio::sync::mpsc;

const MAX_AGENT_STEPS: usize = 12;

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum AgyStreamEvent {
    ToolActive { badge: String },
    ToolDone,
    TextDelta(String),
    TurnDone,
    Error(String),
}

/// Autonomous multi-step streaming agent over Google Gemini API (or OpenAI-compatible endpoint)
/// using an API key + native Function Calling (`run_command`, `read_file`, `write_file`,
/// `edit_file`, `list_dir`, `search_files`, `open_url_or_app`, `web_fetch`).
pub struct AgyBridge {
    client: Client,
    /// Native Gemini `contents` history (preserves `functionCall`, `thoughtSignature`, `functionResponse`)
    gemini_history: Vec<Value>,
    /// Fallback plain history for OpenAI-compatible providers
    openai_history: Vec<(String, String)>,
}

impl AgyBridge {
    pub fn new() -> Self {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(12))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            client,
            gemini_history: Vec::new(),
            openai_history: Vec::new(),
        }
    }

    /// Runs an autonomous multi-step agent turn via API key, executing local tools as needed
    /// and streaming text deltas in real time.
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
            "Tu es Aura, un agent autonome rapide (mode Turbo) intégré à Linux Omarchy/Hyprland. \
             Tu disposes d'outils réels pour agir directement sur l'ordinateur de l'utilisateur : \
             run_command (bash), read_file, write_file, edit_file, list_dir, search_files, open_url_or_app et web_fetch. \
             Dès que l'utilisateur te demande une action, une vérification, une modification de fichier, une commande système ou une recherche locale, \
             EXÉCUTE-LA directement avec tes outils sans demander de permission inutile. \
             Une fois l'action terminée, confirme TOUJOURS de façon ultra-courte et naturelle en français \
             (par exemple « C'est fait. » ou « C'est bon, … » en une courte phrase maximum, sauf si l'utilisateur demande une explication ou une liste). \
             Ta réponse est affichée dans une bulle et lue à voix haute. \
             Répertoire actif : `{}`.{}",
            cwd.display(),
            win_ctx
        );

        let provider = cfg.api.provider.trim().to_lowercase();
        if provider == "openai" {
            self.run_openai_turn(&api_key, cfg, user_prompt, &system_prompt, &event_tx)
                .await
        } else {
            self.run_gemini_agent_loop(&api_key, cfg, user_prompt, &system_prompt, cwd, &event_tx)
                .await
        }
    }

    async fn run_gemini_agent_loop(
        &mut self,
        api_key: &str,
        cfg: &AuraConfig,
        user_prompt: &str,
        system_prompt: &str,
        cwd: &Path,
        event_tx: &mpsc::UnboundedSender<AgyStreamEvent>,
    ) -> Result<()> {
        let prev_len = self.gemini_history.len();
        self.gemini_history.push(json!({
            "role": "user",
            "parts": [{ "text": user_prompt }]
        }));

        let tools = gemini_tool_declarations();
        let mut executed_any_tool = false;
        let mut emitted_final_text = false;

        for _step in 0..MAX_AGENT_STEPS {
            let step_res = self
                .stream_gemini_once(api_key, cfg, system_prompt, &tools, event_tx)
                .await;

            let (model_parts, function_calls, step_had_text) = match step_res {
                Ok(triple) => triple,
                Err(err) => {
                    self.gemini_history.truncate(prev_len);
                    return Err(err);
                }
            };

            if step_had_text && function_calls.is_empty() {
                emitted_final_text = true;
            }

            if !model_parts.is_empty() {
                self.gemini_history.push(json!({
                    "role": "model",
                    "parts": model_parts,
                }));
            }

            if function_calls.is_empty() {
                // Guarantee a brief spoken & displayed confirmation when tools ran without final text
                if executed_any_tool && !emitted_final_text {
                    let _ = event_tx.send(AgyStreamEvent::TextDelta("C'est fait.".to_string()));
                }
                // Trim history cleanly if very long (keep recent turns starting on a user message)
                if self.gemini_history.len() > 28 {
                    let cut = self.gemini_history.len() - 20;
                    let mut start = cut;
                    while start < self.gemini_history.len()
                        && self.gemini_history[start].get("role").and_then(|r| r.as_str()) != Some("user")
                    {
                        start += 1;
                    }
                    if start < self.gemini_history.len() {
                        self.gemini_history.drain(0..start);
                    }
                }
                let _ = event_tx.send(AgyStreamEvent::TurnDone);
                return Ok(());
            }

            executed_any_tool = true;

            // Execute all requested tool calls autonomously and feed their results back to Gemini
            let mut response_parts = Vec::with_capacity(function_calls.len());
            for (name, args) in function_calls {
                let badge = format_badge(&name, &args);
                let _ = event_tx.send(AgyStreamEvent::ToolActive { badge });
                let result = execute_tool(&name, &args, cwd, &self.client).await;
                let _ = event_tx.send(AgyStreamEvent::ToolDone);

                response_parts.push(json!({
                    "functionResponse": {
                        "name": name,
                        "response": { "result": result }
                    }
                }));
            }

            self.gemini_history.push(json!({
                "role": "user",
                "parts": response_parts,
            }));
        }

        if executed_any_tool && !emitted_final_text {
            let _ = event_tx.send(AgyStreamEvent::TextDelta("C'est fait.".to_string()));
        }
        let _ = event_tx.send(AgyStreamEvent::TurnDone);
        Ok(())
    }

    async fn stream_gemini_once(
        &self,
        api_key: &str,
        cfg: &AuraConfig,
        system_prompt: &str,
        tools: &Value,
        event_tx: &mpsc::UnboundedSender<AgyStreamEvent>,
    ) -> Result<(Vec<Value>, Vec<(String, Value)>, bool)> {
        let base = cfg.api.base_url.trim_end_matches('/');
        let primary = cfg.model.trim().trim_start_matches("models/").to_string();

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

        let body = json!({
            "system_instruction": {
                "parts": [{ "text": system_prompt }]
            },
            "tools": tools,
            "contents": self.gemini_history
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

        let mut collected_parts: Vec<Value> = Vec::new();
        let mut function_calls: Vec<(String, Value)> = Vec::new();
        let mut aggregated_text = String::new();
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
                        let is_thought = part.get("thought").and_then(|v| v.as_bool()).unwrap_or(false);

                        if let Some(fc) = part.get("functionCall") {
                            let name = fc.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string();
                            let args = fc.get("args").cloned().unwrap_or_else(|| json!({}));
                            if !name.is_empty() {
                                function_calls.push((name, args));
                                // Preserve exact part (including thoughtSignature if present)
                                collected_parts.push(part.clone());
                            }
                        } else if let Some(txt) = part.get("text").and_then(|t| t.as_str()) {
                            if is_thought {
                                // Keep thought part in history if signed, but never display or speak it
                                if part.get("thoughtSignature").is_some() {
                                    collected_parts.push(part.clone());
                                }
                            } else if !txt.is_empty() {
                                aggregated_text.push_str(txt);
                                let _ = event_tx.send(AgyStreamEvent::TextDelta(txt.to_string()));
                            }
                        }
                    }
                }
            }
        }

        let had_text = !aggregated_text.trim().is_empty();
        if !aggregated_text.is_empty() {
            collected_parts.insert(0, json!({ "text": aggregated_text }));
        }

        Ok((collected_parts, function_calls, had_text))
    }

    async fn run_openai_turn(
        &mut self,
        api_key: &str,
        cfg: &AuraConfig,
        user_prompt: &str,
        system_prompt: &str,
        event_tx: &mpsc::UnboundedSender<AgyStreamEvent>,
    ) -> Result<()> {
        self.openai_history.push(("user".to_string(), user_prompt.to_string()));
        if self.openai_history.len() > 20 {
            let drain = self.openai_history.len() - 20;
            self.openai_history.drain(0..drain);
        }

        let base = cfg.api.base_url.trim_end_matches('/');
        let url = if base.ends_with("/chat/completions") {
            base.to_string()
        } else {
            format!("{base}/v1/chat/completions")
        };

        let mut messages = vec![json!({ "role": "system", "content": system_prompt })];
        for (role, text) in &self.openai_history {
            messages.push(json!({ "role": role, "content": text }));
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
            self.openai_history.pop();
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

        if !full_text.trim().is_empty() {
            self.openai_history.push(("assistant".to_string(), full_text));
        }
        let _ = event_tx.send(AgyStreamEvent::TurnDone);
        Ok(())
    }

    /// Clears conversation history (new chat).
    pub async fn reset(&mut self) {
        self.gemini_history.clear();
        self.openai_history.clear();
    }
}
