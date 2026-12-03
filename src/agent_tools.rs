use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

/// Gemini `tools` JSON array declaring Aura's autonomous desktop & coding agent capabilities.
pub fn gemini_tool_declarations() -> Value {
    json!([{
        "functionDeclarations": [
            {
                "name": "run_command",
                "description": "Exécute une commande shell bash sur l'ordinateur Linux (Omarchy/Hyprland) de l'utilisateur et renvoie stdout, stderr et le code de sortie. Utilise cet outil pour agir sur le système (hyprctl, git, fichiers, processus, paquets, scripts, recherches, etc.).",
                "parameters": {
                    "type": "OBJECT",
                    "properties": {
                        "command": {
                            "type": "STRING",
                            "description": "La commande bash exacte à exécuter."
                        },
                        "cwd": {
                            "type": "STRING",
                            "description": "Répertoire de travail optionnel (par défaut le répertoire actif)."
                        }
                    },
                    "required": ["command"]
                }
            },
            {
                "name": "read_file",
                "description": "Lit le contenu d'un fichier texte sur le disque (avec plage de lignes optionnelle).",
                "parameters": {
                    "type": "OBJECT",
                    "properties": {
                        "path": { "type": "STRING", "description": "Chemin du fichier (absolu ou relatif)." },
                        "start_line": { "type": "INTEGER", "description": "Première ligne (1-indexée, optionnel)." },
                        "end_line": { "type": "INTEGER", "description": "Dernière ligne incluse (optionnel)." }
                    },
                    "required": ["path"]
                }
            },
            {
                "name": "write_file",
                "description": "Crée ou remplace entièrement un fichier texte sur le disque (crée les dossiers parents si besoin).",
                "parameters": {
                    "type": "OBJECT",
                    "properties": {
                        "path": { "type": "STRING", "description": "Chemin du fichier à écrire." },
                        "content": { "type": "STRING", "description": "Contenu complet du fichier." }
                    },
                    "required": ["path", "content"]
                }
            },
            {
                "name": "edit_file",
                "description": "Modifie chirurgicalement un fichier existant en remplaçant une chaîne exacte par une nouvelle.",
                "parameters": {
                    "type": "OBJECT",
                    "properties": {
                        "path": { "type": "STRING", "description": "Chemin du fichier à modifier." },
                        "target": { "type": "STRING", "description": "Texte exact existant à remplacer." },
                        "replacement": { "type": "STRING", "description": "Nouveau texte de remplacement." }
                    },
                    "required": ["path", "target", "replacement"]
                }
            },
            {
                "name": "list_dir",
                "description": "Liste les fichiers et dossiers d'un répertoire.",
                "parameters": {
                    "type": "OBJECT",
                    "properties": {
                        "path": { "type": "STRING", "description": "Chemin du répertoire (défaut: répertoire actif)." }
                    }
                }
            },
            {
                "name": "search_files",
                "description": "Recherche une chaîne ou regex dans les fichiers d'un répertoire (via ripgrep/grep).",
                "parameters": {
                    "type": "OBJECT",
                    "properties": {
                        "query": { "type": "STRING", "description": "Motif à rechercher." },
                        "path": { "type": "STRING", "description": "Dossier où chercher (défaut: répertoire actif)." }
                    },
                    "required": ["query"]
                }
            },
            {
                "name": "open_url_or_app",
                "description": "Ouvre une URL dans le navigateur, un fichier/dossier via xdg-open, ou lance une application graphique en arrière-plan.",
                "parameters": {
                    "type": "OBJECT",
                    "properties": {
                        "target": { "type": "STRING", "description": "URL (https://...), chemin local, ou nom d'application." }
                    },
                    "required": ["target"]
                }
            },
            {
                "name": "web_fetch",
                "description": "Télécharge le contenu texte d'une page web ou d'une API HTTP(S) pour obtenir des informations à jour.",
                "parameters": {
                    "type": "OBJECT",
                    "properties": {
                        "url": { "type": "STRING", "description": "URL HTTP(S) à consulter." }
                    },
                    "required": ["url"]
                }
            }
        ]
    }])
}

/// Concise French badge shown in the Siri bubble while a tool is executing.
pub fn format_badge(name: &str, args: &Value) -> String {
    match name {
        "run_command" => {
            let cmd = args.get("command").and_then(|v| v.as_str()).unwrap_or("");
            let short: String = cmd.chars().take(34).collect();
            format!("bash: {short}")
        }
        "read_file" => {
            let p = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            format!("lecture: {}", basename(p))
        }
        "write_file" => {
            let p = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            format!("écriture: {}", basename(p))
        }
        "edit_file" => {
            let p = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            format!("édition: {}", basename(p))
        }
        "list_dir" => {
            let p = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            format!("dossier: {}", basename(p))
        }
        "search_files" => {
            let q = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
            let short: String = q.chars().take(24).collect();
            format!("recherche: {short}")
        }
        "open_url_or_app" => {
            let t = args.get("target").and_then(|v| v.as_str()).unwrap_or("");
            let short: String = t.chars().take(28).collect();
            format!("ouverture: {short}")
        }
        "web_fetch" => {
            let u = args.get("url").and_then(|v| v.as_str()).unwrap_or("");
            let short: String = u.chars().take(28).collect();
            format!("web: {short}")
        }
        other => other.to_string(),
    }
}

fn basename(p: &str) -> &str {
    Path::new(p)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(p)
}

fn resolve_path(raw: &str, default_cwd: &Path) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return default_cwd.to_path_buf();
    }
    if let Some(rest) = trimmed.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    if trimmed == "~"
        && let Some(home) = dirs::home_dir()
    {
        return home;
    }
    let p = PathBuf::from(trimmed);
    if p.is_absolute() {
        p
    } else {
        default_cwd.join(p)
    }
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars).collect();
    out.push_str("\n...[tronqué]");
    out
}

/// Executes an agent tool call autonomously and returns a structured JSON result for Gemini.
pub async fn execute_tool(
    name: &str,
    args: &Value,
    default_cwd: &Path,
    http_client: &reqwest::Client,
) -> Value {
    match name {
        "run_command" => {
            let cmd = args.get("command").and_then(|v| v.as_str()).unwrap_or("").trim();
            if cmd.is_empty() {
                return json!({ "error": "Paramètre 'command' vide." });
            }
            let cwd = args
                .get("cwd")
                .and_then(|v| v.as_str())
                .map(|c| resolve_path(c, default_cwd))
                .unwrap_or_else(|| default_cwd.to_path_buf());

            let fut = Command::new("bash")
                .args(["-lc", cmd])
                .current_dir(&cwd)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output();

            match tokio::time::timeout(Duration::from_secs(30), fut).await {
                Ok(Ok(out)) => {
                    let stdout = truncate_str(&String::from_utf8_lossy(&out.stdout), 8000);
                    let stderr = truncate_str(&String::from_utf8_lossy(&out.stderr), 3000);
                    json!({
                        "exit_code": out.status.code().unwrap_or(-1),
                        "stdout": stdout,
                        "stderr": stderr,
                    })
                }
                Ok(Err(e)) => json!({ "error": format!("Échec exécution bash: {e}") }),
                Err(_) => json!({ "error": "Commande expirée après 30 secondes." }),
            }
        }
        "read_file" => {
            let raw_path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let path = resolve_path(raw_path, default_cwd);
            match fs::read_to_string(&path) {
                Ok(content) => {
                    let lines: Vec<&str> = content.lines().collect();
                    let start = args
                        .get("start_line")
                        .and_then(|v| v.as_u64())
                        .map(|n| n.saturating_sub(1) as usize)
                        .unwrap_or(0)
                        .min(lines.len());
                    let end = args
                        .get("end_line")
                        .and_then(|v| v.as_u64())
                        .map(|n| n as usize)
                        .unwrap_or(lines.len())
                        .min(lines.len())
                        .max(start);
                    let slice = lines[start..end].join("\n");
                    json!({
                        "path": path.display().to_string(),
                        "total_lines": lines.len(),
                        "content": truncate_str(&slice, 10000),
                    })
                }
                Err(e) => json!({ "error": format!("Impossible de lire {}: {e}", path.display()) }),
            }
        }
        "write_file" => {
            let raw_path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let content = args.get("content").and_then(|v| v.as_str()).unwrap_or("");
            let path = resolve_path(raw_path, default_cwd);
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            match fs::write(&path, content) {
                Ok(()) => json!({ "ok": true, "path": path.display().to_string(), "bytes": content.len() }),
                Err(e) => json!({ "error": format!("Impossible d'écrire {}: {e}", path.display()) }),
            }
        }
        "edit_file" => {
            let raw_path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let target = args.get("target").and_then(|v| v.as_str()).unwrap_or("");
            let replacement = args.get("replacement").and_then(|v| v.as_str()).unwrap_or("");
            let path = resolve_path(raw_path, default_cwd);
            match fs::read_to_string(&path) {
                Ok(content) => {
                    if target.is_empty() || !content.contains(target) {
                        return json!({ "error": "Texte cible introuvable dans le fichier." });
                    }
                    let count = content.matches(target).count();
                    let updated = content.replace(target, replacement);
                    match fs::write(&path, &updated) {
                        Ok(()) => json!({ "ok": true, "path": path.display().to_string(), "replacements": count }),
                        Err(e) => json!({ "error": format!("Erreur écriture: {e}") }),
                    }
                }
                Err(e) => json!({ "error": format!("Impossible de lire {}: {e}", path.display()) }),
            }
        }
        "list_dir" => {
            let raw_path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let path = resolve_path(raw_path, default_cwd);
            match fs::read_dir(&path) {
                Ok(rd) => {
                    let mut entries = Vec::new();
                    for entry in rd.flatten().take(120) {
                        let name = entry.file_name().to_string_lossy().to_string();
                        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
                        entries.push(if is_dir { format!("{name}/") } else { name });
                    }
                    entries.sort();
                    json!({ "path": path.display().to_string(), "entries": entries })
                }
                Err(e) => json!({ "error": format!("Impossible de lister {}: {e}", path.display()) }),
            }
        }
        "search_files" => {
            let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("").trim();
            let raw_path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
            let path = resolve_path(raw_path, default_cwd);
            if query.is_empty() {
                return json!({ "error": "Motif de recherche vide." });
            }
            let out = Command::new("rg")
                .args(["-n", "--max-count", "40", "--max-columns", "160", query])
                .arg(&path)
                .stdin(Stdio::null())
                .output()
                .await;
            let out = match out {
                Ok(o) => Ok(o),
                Err(_) => {
                    Command::new("grep")
                        .args(["-rn", "-m", "40", query])
                        .arg(&path)
                        .stdin(Stdio::null())
                        .output()
                        .await
                }
            };
            match out {
                Ok(o) => {
                    let txt = truncate_str(&String::from_utf8_lossy(&o.stdout), 6000);
                    json!({ "matches": txt })
                }
                Err(e) => json!({ "error": format!("Échec recherche: {e}") }),
            }
        }
        "open_url_or_app" => {
            let target = args.get("target").and_then(|v| v.as_str()).unwrap_or("").trim();
            if target.is_empty() {
                return json!({ "error": "Cible vide." });
            }
            let launched = if target.starts_with("http://")
                || target.starts_with("https://")
                || target.starts_with('/')
                || target.starts_with("~/")
            {
                let resolved = if target.starts_with("http") {
                    target.to_string()
                } else {
                    resolve_path(target, default_cwd).display().to_string()
                };
                std::process::Command::new("xdg-open")
                    .arg(&resolved)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .is_ok()
            } else {
                std::process::Command::new("gtk-launch")
                    .arg(target)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .or_else(|_| {
                        std::process::Command::new(target)
                            .stdin(Stdio::null())
                            .stdout(Stdio::null())
                            .stderr(Stdio::null())
                            .spawn()
                    })
                    .is_ok()
            };
            json!({ "ok": launched, "target": target })
        }
        "web_fetch" => {
            let url = args.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
            if !url.starts_with("http://") && !url.starts_with("https://") {
                return json!({ "error": "URL invalide (doit commencer par http:// ou https://)." });
            }
            match http_client
                .get(url)
                .timeout(Duration::from_secs(12))
                .header("user-agent", "Aura/0.2")
                .send()
                .await
            {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    let body = resp.text().await.unwrap_or_default();
                    json!({ "status": status, "content": truncate_str(&body, 8000) })
                }
                Err(e) => json!({ "error": format!("Échec téléchargement {url}: {e}") }),
            }
        }
        other => json!({ "error": format!("Outil inconnu: {other}") }),
    }
}
