use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::mpsc;

#[derive(Debug, Clone)]
pub enum AgyStreamEvent {
    ToolActive { badge: String },
    ToolDone,
    TextDelta(String),
    TurnDone,
    Error(String),
}

struct WarmAgyProcess {
    child: Child,
    stdin: ChildStdin,
    stdout_lines: Lines<BufReader<ChildStdout>>,
    model: String,
    workspace_dir: PathBuf,
    turns_sent: usize,
}

/// Persistent warm-session bridge over `agy --input-format stream-json --output-format stream-json`.
/// Preserves multi-turn context, prompt cache, and full Antigravity agent tools (file edit, web search, bash).
pub struct AgyBridge {
    proc: Option<WarmAgyProcess>,
}

impl AgyBridge {
    pub fn new() -> Self {
        Self { proc: None }
    }

    fn resolve_agy_bin() -> PathBuf {
        if let Some(home) = dirs::home_dir() {
            let local_agy = home.join(".local/bin/agy");
            if local_agy.exists() {
                return local_agy;
            }
        }
        PathBuf::from("agy")
    }

    fn is_compatible_and_alive(&mut self, model: &str, cwd: &Path) -> bool {
        if let Some(p) = &mut self.proc {
            if p.model != model || p.workspace_dir != cwd {
                return false;
            }
            if matches!(p.child.try_wait(), Ok(None)) {
                return true;
            }
        }
        false
    }

    /// Pre-warms `agy` right when Aura opens so startup latency overlaps with user speech/typing.
    pub async fn warm_up(&mut self, model: &str, cwd: &Path) -> Result<()> {
        if self.is_compatible_and_alive(model, cwd) {
            return Ok(());
        }
        self.reset().await;

        let agy_bin = Self::resolve_agy_bin();
        let mut cmd = Command::new(&agy_bin);
        cmd.current_dir(cwd)
            .args([
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--model",
                model,
                "--dangerously-skip-permissions",
                "--add-dir",
                &cwd.to_string_lossy(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);

        let mut child = cmd
            .spawn()
            .with_context(|| format!("Impossible de lancer Antigravity CLI ({})", agy_bin.display()))?;

        let stdin = child.stdin.take().context("stdin agy indisponible")?;
        let stdout = child.stdout.take().context("stdout agy indisponible")?;
        let stdout_lines = BufReader::new(stdout).lines();

        self.proc = Some(WarmAgyProcess {
            child,
            stdin,
            stdout_lines,
            model: model.to_string(),
            workspace_dir: cwd.to_path_buf(),
            turns_sent: 0,
        });
        Ok(())
    }

    /// Sends a user prompt to Gemini 4 Hydrogen and streams back tool updates & text deltas in real time.
    pub async fn run_turn(
        &mut self,
        user_prompt: &str,
        model: &str,
        cwd: &Path,
        window_title: &str,
        event_tx: mpsc::UnboundedSender<AgyStreamEvent>,
    ) -> Result<()> {
        self.warm_up(model, cwd).await?;
        let proc = self.proc.as_mut().context("Session agy non initialisée")?;

        let effective_prompt = if proc.turns_sent == 0 {
            let win_ctx = if window_title.is_empty() {
                String::new()
            } else {
                format!(" | Fenêtre active : « {} »", window_title)
            };
            format!(
                "[Contexte Assistant Aura sur Omarchy/Hyprland — Réponds en français de façon claire, naturelle et concise (ta réponse est à la fois affichée et lue à voix haute). Utilise librement tes outils d'agent (édition/lecture de fichiers, commandes shell, recherche web) dès que c'est pertinent. Répertoire actif : `{}`{}]\n\n{}",
                cwd.display(),
                win_ctx,
                user_prompt
            )
        } else {
            user_prompt.to_string()
        };

        let payload = format!(
            "{}\n",
            json!({
                "event": "user",
                "message": { "content": effective_prompt }
            })
        );

        if proc.stdin.write_all(payload.as_bytes()).await.is_err()
            || proc.stdin.flush().await.is_err()
        {
            // Pipe closed unexpectedly: respawn once transparently
            self.reset().await;
            self.warm_up(model, cwd).await?;
            let retry_proc = self.proc.as_mut().context("Échec de relance agy")?;
            retry_proc.stdin.write_all(payload.as_bytes()).await?;
            retry_proc.stdin.flush().await?;
        }

        let proc = self.proc.as_mut().unwrap();
        proc.turns_sent += 1;

        let mut emitted_any_delta = false;

        while let Some(line) = proc.stdout_lines.next_line().await? {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };

            let ev_type = val.get("event").and_then(|v| v.as_str()).unwrap_or("");
            match ev_type {
                "step_update" => {
                    let Some(step) = val.get("step_update") else {
                        continue;
                    };
                    let step_type = step.get("step_type").and_then(|v| v.as_str()).unwrap_or("");
                    let state = step.get("state").and_then(|v| v.as_str()).unwrap_or("");

                    match step_type {
                        "tool" | "subagent" => {
                            if state == "ACTIVE" {
                                let badge = format_tool_badge(step);
                                let _ = event_tx.send(AgyStreamEvent::ToolActive { badge });
                            } else if state == "DONE" {
                                let _ = event_tx.send(AgyStreamEvent::ToolDone);
                            }
                        }
                        "agent_response" => {
                            if let Some(delta) = step.get("text_delta").and_then(|v| v.as_str())
                                && !delta.is_empty()
                            {
                                emitted_any_delta = true;
                                let _ = event_tx.send(AgyStreamEvent::TextDelta(delta.to_string()));
                            }
                        }
                        _ => {}
                    }
                }
                "result" => {
                    if let Some(res) = val.get("result") {
                        let status = res.get("status").and_then(|v| v.as_str()).unwrap_or("SUCCESS");
                        if status != "SUCCESS" {
                            let err_msg = res
                                .get("error")
                                .and_then(|v| v.as_str())
                                .unwrap_or("Erreur lors de l'exécution Antigravity");
                            let _ = event_tx.send(AgyStreamEvent::Error(err_msg.to_string()));
                        } else if !emitted_any_delta
                            && let Some(full_resp) = res.get("response").and_then(|v| v.as_str())
                            && !full_resp.is_empty()
                        {
                            let _ = event_tx.send(AgyStreamEvent::TextDelta(full_resp.to_string()));
                        }
                    }
                    let _ = event_tx.send(AgyStreamEvent::TurnDone);
                    return Ok(());
                }
                _ => {}
            }
        }

        // EOF before `result`
        self.proc = None;
        bail!("Le flux Antigravity s'est interrompu avant la fin de la réponse.")
    }

    /// Cancels an active generation / tool execution immediately (kills warm child).
    pub async fn reset(&mut self) {
        if let Some(mut p) = self.proc.take() {
            let _ = p.child.kill().await;
        }
    }
}

fn format_tool_badge(step: &Value) -> String {
    let tool_name = step
        .get("tool_name")
        .and_then(|v| v.as_str())
        .or_else(|| {
            step.get("tool_info")
                .and_then(|ti| ti.get("name"))
                .and_then(|v| v.as_str())
        })
        .unwrap_or("outil");

    let params = step.get("tool_info").and_then(|ti| ti.get("parameters"));

    let file_hint = params
        .and_then(|p| {
            p.get("Path")
                .or_else(|| p.get("TargetFile"))
                .or_else(|| p.get("file_path"))
        })
        .and_then(|v| v.as_str())
        .and_then(|s| Path::new(s).file_name())
        .map(|f| f.to_string_lossy().to_string());

    match tool_name {
        "read_file" | "view_file" => match file_hint {
            Some(f) => format!("📄 Lecture de {f}…"),
            None => "📄 Lecture de fichier…".to_string(),
        },
        "edit_file" | "replace_file_content" | "multi_replace_file_content" => match file_hint {
            Some(f) => format!("✏️ Modification de {f}…"),
            None => "✏️ Modification de fichier…".to_string(),
        },
        "write_file" | "write_to_file" => match file_hint {
            Some(f) => format!("📝 Création de {f}…"),
            None => "📝 Écriture de fichier…".to_string(),
        },
        "search_web" => {
            let q = params
                .and_then(|p| p.get("query"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if q.is_empty() {
                "🌐 Recherche web en cours…".to_string()
            } else {
                let short_q: String = q.chars().take(34).collect();
                format!("🌐 Recherche web : « {short_q} »…")
            }
        }
        "run_command" => {
            let cmd = params
                .and_then(|p| p.get("CommandLine"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let first_tok = cmd.split_whitespace().next().unwrap_or("shell");
            format!("⚡ Exécution de `{first_tok}`…")
        }
        "grep_search" | "find_by_name" => "🔍 Recherche dans les fichiers…".to_string(),
        other => format!("⚙️ Action agent : {other}…"),
    }
}
