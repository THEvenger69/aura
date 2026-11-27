use serde_json::Value;
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;
use tokio::process::Command;

#[derive(Debug, Clone)]
pub struct ActiveContext {
    pub cwd: PathBuf,
    pub cwd_short: String,
    pub window_title: String,
    pub rounding: f32,
}

fn hypr_socket_path() -> Option<PathBuf> {
    let sig = env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    let runtime = env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/run/user/1000".to_string());
    let candidate = PathBuf::from(&runtime).join("hypr").join(&sig).join(".socket.sock");
    if candidate.exists() {
        return Some(candidate);
    }
    let tmp_candidate = PathBuf::from("/tmp/hypr").join(&sig).join(".socket.sock");
    tmp_candidate.exists().then_some(tmp_candidate)
}

fn query_hypr_socket(cmd: &str) -> Option<String> {
    let sock = hypr_socket_path()?;
    let mut stream = UnixStream::connect(sock).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(80)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(80)));
    stream.write_all(cmd.as_bytes()).ok()?;
    let mut resp = String::new();
    stream.read_to_string(&mut resp).ok()?;
    Some(resp)
}

/// Resolves the deepest interactive shell/process working directory beneath a terminal/editor PID.
fn resolve_process_cwd(pid: i64) -> Option<PathBuf> {
    if pid <= 1 {
        return None;
    }
    // Check child processes (1-2 levels deep) so terminal emulators (Ghostty/Alacritty/Kitty/Foot)
    // yield the active shell's cwd rather than $HOME.
    let children_path = format!("/proc/{pid}/task/{pid}/children");
    if let Ok(children_raw) = fs::read_to_string(&children_path) {
        for tok in children_raw.split_whitespace().rev() {
            if let Ok(child_pid) = tok.parse::<i64>() {
                let grand_path = format!("/proc/{child_pid}/task/{child_pid}/children");
                if let Ok(grand_raw) = fs::read_to_string(&grand_path) {
                    for gtok in grand_raw.split_whitespace().rev() {
                        if let Ok(gpid) = gtok.parse::<i64>()
                            && let Ok(cwd) = fs::read_link(format!("/proc/{gpid}/cwd"))
                            && cwd.is_dir()
                        {
                            return Some(cwd);
                        }
                    }
                }
                if let Ok(cwd) = fs::read_link(format!("/proc/{child_pid}/cwd"))
                    && cwd.is_dir()
                {
                    return Some(cwd);
                }
            }
        }
    }
    fs::read_link(format!("/proc/{pid}/cwd"))
        .ok()
        .filter(|p| p.is_dir())
}

pub fn shorten_path(path: &PathBuf) -> String {
    if let Some(home) = dirs::home_dir() {
        if path == &home {
            return "~".to_string();
        }
        if let Ok(rel) = path.strip_prefix(&home) {
            let comps: Vec<_> = rel.components().collect();
            if comps.len() <= 2 {
                return format!("~/{}", rel.display());
            }
            if let Some(last) = path.file_name() {
                return format!("…/{}", last.to_string_lossy());
            }
        }
    }
    path.file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string())
}

pub fn query_active_context() -> ActiveContext {
    let default_cwd = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/tmp"));
    let mut cwd = default_cwd;
    let mut window_title = String::new();
    let mut rounding = 12.0_f32;

    if let Some(raw_win) = query_hypr_socket("j/activewindow")
        && let Ok(val) = serde_json::from_str::<Value>(&raw_win)
    {
        if let Some(t) = val.get("title").and_then(|v| v.as_str()) {
            window_title = t.to_string();
        }
        if let Some(pid) = val.get("pid").and_then(|v| v.as_i64())
            && let Some(resolved) = resolve_process_cwd(pid)
        {
            cwd = resolved;
        }
    }

    if let Some(raw_round) = query_hypr_socket("j/getoption decoration:rounding")
        && let Ok(val) = serde_json::from_str::<Value>(&raw_round)
        && let Some(r) = val.get("int").and_then(|v| v.as_i64())
    {
        rounding = (r as f32).clamp(0.0, 32.0);
    }

    let cwd_short = shorten_path(&cwd);
    ActiveContext {
        cwd,
        cwd_short,
        window_title,
        rounding,
    }
}

/// Checks PipeWire source/sink mute state so the user is explicitly warned if mic or speaker is muted.
pub async fn check_audio_mute_warning(check_mic: bool, check_speaker: bool) -> Option<String> {
    let mut mic_muted = false;
    let mut sink_muted = false;

    if check_mic
        && let Ok(out) = Command::new("wpctl")
            .args(["get-volume", "@DEFAULT_AUDIO_SOURCE@"])
            .output()
            .await
    {
        let txt = String::from_utf8_lossy(&out.stdout);
        if txt.contains("MUTED") {
            mic_muted = true;
        }
    }

    if check_speaker
        && let Ok(out) = Command::new("wpctl")
            .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
            .output()
            .await
    {
        let txt = String::from_utf8_lossy(&out.stdout);
        if txt.contains("MUTED") {
            sink_muted = true;
        }
    }

    match (mic_muted, sink_muted) {
        (true, true) => Some("🔇 Micro & son coupés (cliquer pour réactiver)".to_string()),
        (true, false) => Some("🎙️ Micro coupé (cliquer pour réactiver)".to_string()),
        (false, true) => Some("🔈 Haut-parleur muet (cliquer pour réactiver)".to_string()),
        (false, false) => None,
    }
}

pub async fn unmute_default_audio() {
    let _ = Command::new("wpctl")
        .args(["set-mute", "@DEFAULT_AUDIO_SOURCE@", "0"])
        .status()
        .await;
    let _ = Command::new("wpctl")
        .args(["set-mute", "@DEFAULT_AUDIO_SINK@", "0"])
        .status()
        .await;
}
