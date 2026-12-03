mod agent_tools;
mod agy_bridge;
mod audio_capture;
mod config;
mod hud_gtk;
mod hypr_context;
mod ipc;
mod local_actions;
mod overlay_gl;
mod sherpa;
mod stt;
mod tts;
mod wake_word;

use crate::agy_bridge::{AgyBridge, AgyStreamEvent};
use crate::audio_capture::{CaptureSignal, StreamingVoiceOutcome, capture_and_transcribe_live};
use crate::config::AuraConfig;
use crate::hud_gtk::HudController;
use crate::hypr_context::{ActiveContext, check_audio_mute_warning, query_active_context, unmute_default_audio};
use crate::ipc::{IpcCommand, UiEvent, UserAction, VisualMode, socket_path, ui_state_path};
use crate::local_actions::{LocalAction, execute_local_action, try_match_intent};
use crate::overlay_gl::OverlayController;
use crate::stt::SttEngine;
use crate::tts::{SentenceAccumulator, TtsController};

use anyhow::{Context, Result};
use gtk4::glib;
use serde_json::json;
use std::env;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream as StdUnixStream;
use std::process::{Command as StdCommand, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;
use tokio::sync::{Mutex, mpsc, watch};
use tokio::task::JoinHandle;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Hidden,
    IdleShown,
    Listening,
    Working,
}

fn print_usage() {
    println!(
        "Aura — Assistant vocal & écrit Apple Intelligence × Gemini 4 Hydrogen (Omarchy/Hyprland)

Usage:
  aura toggle-voice    Ouvre l'assistant en mode vocal/hybride (ou valide l'écoute en cours)
  aura toggle-text     Ouvre l'assistant directement en saisie écrite (ou ferme si vide)
  aura start-voice     Démarre l'écoute (mode Push-to-Talk)
  aura stop-voice      Termine l'écoute et lance la transcription (mode Push-to-Talk)
  aura cancel          Interrompt la voix/génération ou ferme la carte (Échap)
  aura hide            Ferme immédiatement l'overlay et la carte
  aura status          Affiche l'état courant au format JSON
  aura daemon          Lance le démon léger en arrière-plan
  aura quit            Arrête proprement le démon et libère toute la mémoire"
    );
}

fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let sub = args.first().map(|s| s.as_str()).unwrap_or("toggle-voice");

    match sub {
        "-h" | "--help" | "help" => {
            print_usage();
            Ok(())
        }
        "daemon" => run_daemon(),
        "toggle-voice" => send_client_command(IpcCommand::ToggleVoice, true),
        "toggle-text" => send_client_command(IpcCommand::ToggleText, true),
        "start-voice" => send_client_command(IpcCommand::StartVoice, true),
        "stop-voice" => send_client_command(IpcCommand::StopVoice, false),
        "cancel" => send_client_command(IpcCommand::Cancel, false),
        "hide" => send_client_command(IpcCommand::Hide, false),
        "status" => send_client_command(IpcCommand::Status, false),
        "quit" => send_client_command(IpcCommand::Quit, false),
        "submit" => {
            let text = args[1..].join(" ").trim().to_string();
            if text.is_empty() {
                Ok(())
            } else {
                send_client_command(IpcCommand::Submit { text }, true)
            }
        }
        "typing" => send_client_command(IpcCommand::Typing, false),
        "local" => {
            let action = args.get(1).cloned().unwrap_or_default();
            if action.is_empty() {
                Ok(())
            } else {
                send_client_command(IpcCommand::Local { action }, true)
            }
        }
        "cycle-model" => send_client_command(IpcCommand::CycleModel, false),
        "toggle-tts" => send_client_command(IpcCommand::ToggleTts, false),
        "toggle-wake-word" => send_client_command(IpcCommand::ToggleWakeWord, false),
        "unmute" => send_client_command(IpcCommand::Unmute, false),
        "new-chat" => send_client_command(IpcCommand::NewChat, false),
        other => {
            eprintln!("Commande inconnue : {other}");
            print_usage();
            std::process::exit(1);
        }
    }
}

/// Ultra-fast (< 1ms) IPC client; spawns `aura daemon` on demand if not yet running.
fn send_client_command(cmd: IpcCommand, spawn_if_missing: bool) -> Result<()> {
    let sock = socket_path();
    let mut stream = match StdUnixStream::connect(&sock) {
        Ok(s) => s,
        Err(_) => {
            if !spawn_if_missing {
                if matches!(cmd, IpcCommand::Status) {
                    println!("{}", json!({ "state": "offline" }));
                }
                return Ok(());
            }
            let exe = env::current_exe().context("Impossible de résoudre le binaire aura")?;
            StdCommand::new(exe)
                .arg("daemon")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .context("Échec du lancement automatique de `aura daemon`")?;

            let mut connected = None;
            for _ in 0..80 {
                std::thread::sleep(Duration::from_millis(20));
                if let Ok(s) = StdUnixStream::connect(&sock) {
                    connected = Some(s);
                    break;
                }
            }
            connected.context("Le démon Aura n'a pas ouvert son socket à temps")?
        }
    };

    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let line = format!("{}\n", serde_json::to_string(&cmd)?);
    stream.write_all(line.as_bytes())?;
    stream.shutdown(std::net::Shutdown::Write)?;

    let mut reply = String::new();
    let _ = stream.read_to_string(&mut reply);
    if matches!(cmd, IpcCommand::Status) && !reply.trim().is_empty() {
        println!("{}", reply.trim());
    }
    Ok(())
}

fn ensure_layer_shell_preload() {
    let preload = env::var("LD_PRELOAD").unwrap_or_default();
    let layer_so = "/usr/lib/libgtk4-layer-shell.so";
    if !preload.contains("libgtk4-layer-shell.so") && std::path::Path::new(layer_so).exists() {
        let new_preload = if preload.is_empty() {
            layer_so.to_string()
        } else {
            format!("{layer_so}:{preload}")
        };
        if let Ok(exe) = env::current_exe() {
            let args: Vec<String> = env::args().skip(1).collect();
            use std::os::unix::process::CommandExt;
            let _ = StdCommand::new(exe)
                .args(args)
                .env("LD_PRELOAD", new_preload)
                .env(
                    "GSK_RENDERER",
                    env::var("GSK_RENDERER").unwrap_or_else(|_| "gl".to_string()),
                )
                .exec();
        }
    }
}

fn run_daemon() -> Result<()> {
    // gtk4-layer-shell MUST be loaded before libwayland-client.so / libgtk-4.so in symbol order
    // so GDK4 maps layer surfaces cleanly instead of waiting indefinitely for xdg_surface.configure.
    ensure_layer_shell_preload();

    // Share a single OpenGL/EGL driver across GTK4 widgets and GtkGLArea instead of loading
    // both Mesa Vulkan (ANV) and Mesa OpenGL (Iris), cutting startup latency & VRAM/RSS dramatically.
    if env::var_os("GSK_RENDERER").is_none() {
        unsafe {
            env::set_var("GSK_RENDERER", "gl");
        }
    }
    gtk4::init().context("Impossible d'initialiser GTK4 sur Wayland")?;

    let (ui_tx, mut ui_rx) = mpsc::unbounded_channel::<UiEvent>();
    let (action_tx, action_rx) = mpsc::unbounded_channel::<UserAction>();

    let main_loop = glib::MainLoop::new(None, false);
    let main_loop_quit = main_loop.clone();

    let boot_cfg = AuraConfig::load_or_create();
    let use_island = boot_cfg.use_island_ui();

    let overlay = OverlayController::new();
    let hud = if use_island {
        None
    } else {
        Some(Rc::new(HudController::new(overlay.clone(), action_tx)))
    };
    let mut island_pub = IslandStatePublisher::new(&boot_cfg);
    island_pub.flush_now();

    // Spawn Tokio orchestrator & Unix IPC server in background thread
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("Runtime Tokio");

        rt.block_on(async move {
            orchestrator_main(ui_tx, action_rx).await;
            main_loop_quit.quit();
        });
    });

    // Pump UiEvents onto GTK4 main thread with zero polling overhead
    let hud_events = hud.clone();
    let overlay_events = overlay;
    glib::MainContext::default().spawn_local(async move {
        while let Some(ev) = ui_rx.recv().await {
            island_pub.handle_event(&ev);
            if let Some(ref h) = hud_events {
                h.handle_event(ev);
            } else {
                // Island mode: omarchy-dynamic-island renders the dictation bar & responses,
                // while Aura still drives the fullscreen click-through Apple Intelligence RGB border!
                match ev {
                    UiEvent::Show { voice_mode, rounding, .. } => {
                        let init_mode = if voice_mode {
                            VisualMode::Listening
                        } else {
                            VisualMode::Thinking
                        };
                        overlay_events.show(rounding, init_mode);
                    }
                    UiEvent::Hide => overlay_events.hide(),
                    UiEvent::SetMode { mode, .. } => overlay_events.set_mode(mode),
                    UiEvent::AudioLevel(level) => overlay_events.set_audio_level(level),
                    UiEvent::LocalResult { .. } => overlay_events.set_mode(VisualMode::Speaking),
                    _ => {}
                }
            }
        }
        island_pub.reset_hidden();
    });

    main_loop.run();
    Ok(())
}

/// Publishes live Aura UI state atomically to `$XDG_RUNTIME_DIR/aura-ui-state.json`
/// so `omarchy-dynamic-island` renders the dictation bar, options, and responses in real time.
struct IslandStatePublisher {
    visible: bool,
    voice_mode: bool,
    mode: String,
    is_local: bool,
    status_text: String,
    audio_level: f32,
    cwd: String,
    model_label: String,
    tts_enabled: bool,
    wake_word_enabled: bool,
    mute_warning: String,
    partial_transcript: String,
    transcript: String,
    tool_active: bool,
    tool_badge: String,
    response_text: String,
    error_text: String,
    last_audio_flush: Instant,
}

impl IslandStatePublisher {
    fn new(cfg: &AuraConfig) -> Self {
        Self {
            visible: false,
            voice_mode: false,
            mode: "listening".to_string(),
            is_local: false,
            status_text: String::new(),
            audio_level: 0.0,
            cwd: "~".to_string(),
            model_label: AuraConfig::short_model_label(&cfg.model),
            tts_enabled: cfg.tts.enabled,
            wake_word_enabled: cfg.wake_word.enabled,
            mute_warning: String::new(),
            partial_transcript: String::new(),
            transcript: String::new(),
            tool_active: false,
            tool_badge: String::new(),
            response_text: String::new(),
            error_text: String::new(),
            last_audio_flush: Instant::now(),
        }
    }

    fn mode_str(mode: VisualMode) -> &'static str {
        match mode {
            VisualMode::Listening => "listening",
            VisualMode::Thinking => "thinking",
            VisualMode::ToolRunning => "tool",
            VisualMode::Speaking => "speaking",
        }
    }

    fn reset_hidden(&mut self) {
        self.visible = false;
        self.audio_level = 0.0;
        self.tool_active = false;
        self.tool_badge.clear();
        self.partial_transcript.clear();
        self.flush_now();
    }

    fn handle_event(&mut self, ev: &UiEvent) {
        let mut immediate = true;
        match ev {
            UiEvent::Show {
                voice_mode,
                cwd_display,
                mute_warning,
                model_label,
                tts_enabled,
                wake_word_enabled,
                ..
            } => {
                self.visible = true;
                self.voice_mode = *voice_mode;
                self.mode = if *voice_mode { "listening" } else { "thinking" }.to_string();
                self.is_local = false;
                self.cwd = cwd_display.clone();
                self.model_label = model_label.clone();
                self.tts_enabled = *tts_enabled;
                self.wake_word_enabled = *wake_word_enabled;
                self.mute_warning = mute_warning.clone().unwrap_or_default();
                self.error_text.clear();
            }
            UiEvent::Hide => {
                self.visible = false;
                self.audio_level = 0.0;
                self.tool_active = false;
                self.tool_badge.clear();
                self.partial_transcript.clear();
            }
            UiEvent::SetMode { mode, status_text } => {
                self.mode = Self::mode_str(*mode).to_string();
                self.is_local = status_text.contains("sans IA");
                self.status_text = status_text.clone();
            }
            UiEvent::AudioLevel(level) => {
                self.audio_level = level.clamp(0.0, 1.0);
                immediate = false;
                if self.last_audio_flush.elapsed() >= Duration::from_millis(24) {
                    self.last_audio_flush = Instant::now();
                    self.flush_now();
                }
            }
            UiEvent::PartialTranscript(p) => {
                self.status_text = "Transcription en direct".to_string();
                self.partial_transcript = p.clone();
            }
            UiEvent::TranscriptReady(t) => {
                self.partial_transcript.clear();
                self.transcript = t.clone();
            }
            UiEvent::ToolActivity { active, badge } => {
                self.tool_active = *active;
                self.tool_badge = if *active { badge.clone() } else { String::new() };
            }
            UiEvent::LocalResult { text } => {
                self.tool_active = false;
                self.tool_badge.clear();
                self.mode = "speaking".to_string();
                self.is_local = true;
                self.status_text = "Exécuté localement · sans IA".to_string();
                self.error_text.clear();
                self.response_text = text.clone();
            }
            UiEvent::StreamClear => {
                self.response_text.clear();
                self.error_text.clear();
                self.transcript.clear();
                self.partial_transcript.clear();
                self.tool_active = false;
                self.tool_badge.clear();
                self.is_local = false;
            }
            UiEvent::StreamDelta(delta) => {
                self.response_text.push_str(delta);
                if !self.response_text.trim().is_empty() {
                    self.status_text = "Gemini 4 Hydrogen".to_string();
                    self.is_local = false;
                }
            }
            UiEvent::TurnFinished => {
                self.tool_active = false;
                self.tool_badge.clear();
            }
            UiEvent::ErrorBanner(err) => {
                self.tool_active = false;
                self.tool_badge.clear();
                self.status_text = "Attention".to_string();
                self.error_text = err.clone();
            }
            UiEvent::ModelUpdated(label) => {
                self.model_label = label.clone();
            }
            UiEvent::TtsToggled(enabled) => {
                self.tts_enabled = *enabled;
            }
            UiEvent::WakeWordToggled(enabled) => {
                self.wake_word_enabled = *enabled;
            }
            UiEvent::MuteWarning(warn) => {
                self.mute_warning = warn.clone().unwrap_or_default();
            }
        }
        if immediate {
            self.flush_now();
        }
    }

    fn flush_now(&self) {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let payload = json!({
            "visible": self.visible,
            "voice_mode": self.voice_mode,
            "mode": self.mode,
            "is_local": self.is_local,
            "status_text": self.status_text,
            "audio_level": (self.audio_level * 1000.0).round() / 1000.0,
            "cwd": self.cwd,
            "model_label": self.model_label,
            "tts_enabled": self.tts_enabled,
            "wake_word_enabled": self.wake_word_enabled,
            "mute_warning": self.mute_warning,
            "partial_transcript": self.partial_transcript,
            "transcript": self.transcript,
            "tool_active": self.tool_active,
            "tool_badge": self.tool_badge,
            "response_text": self.response_text.trim_end(),
            "error_text": self.error_text,
            "updated_ms": now_ms,
        });
        let dst = ui_state_path();
        let tmp = dst.with_extension("json.tmp");
        if std::fs::write(&tmp, payload.to_string()).is_ok() {
            let _ = std::fs::rename(&tmp, &dst);
        }
    }
}

use std::rc::Rc;

struct DaemonState {
    cfg: AuraConfig,
    phase: Phase,
    has_turn_content: bool,
    active_ctx: ActiveContext,
    last_activity: Instant,
    capture_ctl: Option<watch::Sender<CaptureSignal>>,
    work_task: Option<JoinHandle<()>>,
    stt: Arc<Mutex<SttEngine>>,
    agy: Arc<Mutex<AgyBridge>>,
    tts: Arc<Mutex<TtsController>>,
    ui_tx: mpsc::UnboundedSender<UiEvent>,
    wake_paused_tx: watch::Sender<bool>,
}

fn sync_wake_word_pause(st: &DaemonState) {
    let should_pause = !st.cfg.wake_word.enabled || st.phase != Phase::Hidden;
    let _ = st.wake_paused_tx.send(should_pause);
}

async fn orchestrator_main(
    ui_tx: mpsc::UnboundedSender<UiEvent>,
    mut action_rx: mpsc::UnboundedReceiver<UserAction>,
) {
    let sock = socket_path();
    let _ = std::fs::remove_file(&sock);
    let listener = match UnixListener::bind(&sock) {
        Ok(l) => l,
        Err(err) => {
            eprintln!("[aura] Impossible de créer {} : {err}", sock.display());
            return;
        }
    };

    let (ipc_tx, mut ipc_rx) = mpsc::unbounded_channel::<(
        IpcCommand,
        Option<tokio::sync::oneshot::Sender<String>>,
    )>();

    // Accept IPC client commands asynchronously
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let tx = ipc_tx.clone();
            tokio::spawn(async move {
                let (rd, mut wr) = stream.into_split();
                let mut lines = BufReader::new(rd).lines();
                if let Ok(Some(line)) = lines.next_line().await
                    && let Ok(cmd) = serde_json::from_str::<IpcCommand>(&line)
                {
                    let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
                    let _ = tx.send((cmd, Some(reply_tx)));
                    if let Ok(resp) = reply_rx.await {
                        let _ = wr.write_all(resp.as_bytes()).await;
                    }
                }
            });
        }
    });

    let cfg = AuraConfig::load_or_create();
    let stt = Arc::new(Mutex::new(SttEngine::new()));
    let agy = Arc::new(Mutex::new(AgyBridge::new()));
    let tts = Arc::new(Mutex::new(TtsController::new(ui_tx.clone())));

    // Background hands-free "Hey Aura" / "Dis Aura" wake-word listener (Silero VAD + warm Parakeet)
    let (wake_paused_tx, wake_paused_rx) = watch::channel(!cfg.wake_word.enabled);
    let (wake_trigger_tx, mut wake_trigger_rx) = mpsc::unbounded_channel::<crate::wake_word::WakeTrigger>();
    crate::wake_word::spawn_wake_word_loop(
        cfg.clone(),
        Arc::clone(&stt),
        wake_paused_rx,
        wake_trigger_tx,
    );

    // Pre-warm Parakeet STT in background on daemon launch so the very first voice turn decodes in <700ms
    {
        let stt_boot = Arc::clone(&stt);
        let cfg_boot = cfg.clone();
        tokio::spawn(async move {
            let _ = stt_boot.lock().await.warm_up(&cfg_boot).await;
        });
    }

    let state = Arc::new(Mutex::new(DaemonState {
        cfg,
        phase: Phase::Hidden,
        has_turn_content: false,
        active_ctx: query_active_context(),
        last_activity: Instant::now(),
        capture_ctl: None,
        work_task: None,
        stt,
        agy,
        tts,
        ui_tx,
        wake_paused_tx,
    }));

    let mut ttl_tick = tokio::time::interval(Duration::from_secs(30));

    loop {
        tokio::select! {
            Some((cmd, reply_tx)) = ipc_rx.recv() => {
                let should_quit = handle_ipc_command(&state, cmd, reply_tx).await;
                if should_quit {
                    break;
                }
            }
            Some(act) = action_rx.recv() => {
                handle_user_action(&state, act).await;
            }
            Some(trigger) = wake_trigger_rx.recv() => {
                let can_trigger = {
                    let st = state.lock().await;
                    st.cfg.wake_word.enabled && st.phase == Phase::Hidden
                };
                if can_trigger {
                    match trigger {
                        crate::wake_word::WakeTrigger::ListenOnly => {
                            start_session(&state, true, true).await;
                        }
                        crate::wake_word::WakeTrigger::OneShotCommand(cmd_text) => {
                            start_session(&state, false, false).await;
                            {
                                let mut st = state.lock().await;
                                st.phase = Phase::Working;
                                st.has_turn_content = true;
                                let _ = st.ui_tx.send(UiEvent::TranscriptReady(cmd_text.clone()));
                            }
                            spawn_agent_turn(Arc::clone(&state), cmd_text).await;
                        }
                    }
                }
            }
            _ = ttl_tick.tick() => {
                if reap_idle_children(&state).await {
                    break;
                }
            }
        }
    }

    let _ = std::fs::remove_file(&sock);
}

async fn handle_ipc_command(
    state: &Arc<Mutex<DaemonState>>,
    cmd: IpcCommand,
    reply_tx: Option<tokio::sync::oneshot::Sender<String>>,
) -> bool {
    let mut should_quit = false;
    let mut reply_json = json!({ "ok": true }).to_string();

    match cmd {
        IpcCommand::Status => {
            let st = state.lock().await;
            let speaking = st.tts.lock().await.is_speaking();
            let phase_name = if speaking {
                "speaking"
            } else {
                match st.phase {
                    Phase::Hidden => "idle",
                    Phase::IdleShown => "ready",
                    Phase::Listening => "listening",
                    Phase::Working => "working",
                }
            };
            reply_json = json!({
                "state": phase_name,
                "model": st.cfg.model,
                "tts_enabled": st.cfg.tts.enabled,
                "wake_word_enabled": st.cfg.wake_word.enabled,
            })
            .to_string();
        }
        IpcCommand::Quit => {
            let mut st = state.lock().await;
            let _ = st.wake_paused_tx.send(true);
            abort_active_operations(&mut st).await;
            st.stt.lock().await.shutdown().await;
            st.agy.lock().await.reset().await;
            let _ = st.ui_tx.send(UiEvent::Hide);
            should_quit = true;
        }
        IpcCommand::Hide => {
            let mut st = state.lock().await;
            abort_active_operations(&mut st).await;
            st.phase = Phase::Hidden;
            st.has_turn_content = false;
            sync_wake_word_pause(&st);
            let _ = st.ui_tx.send(UiEvent::Hide);
        }
        IpcCommand::Cancel => {
            handle_escape(state).await;
        }
        IpcCommand::ToggleVoice => {
            let current_phase = state.lock().await.phase;
            let is_speaking = {
                let st = state.lock().await;
                let res = st.tts.lock().await.is_speaking();
                res
            };
            if current_phase == Phase::Listening {
                // Pressing hotkey again while listening immediately finalizes & transcribes!
                let st = state.lock().await;
                if let Some(ref ctl) = st.capture_ctl {
                    let _ = ctl.send(CaptureSignal::FinishNow);
                }
            } else if current_phase == Phase::Hidden || is_speaking || current_phase == Phase::IdleShown || current_phase == Phase::Working {
                start_session(state, true, true).await;
            }
        }
        IpcCommand::StartVoice => {
            start_session(state, true, false).await;
        }
        IpcCommand::StopVoice => {
            let st = state.lock().await;
            if let Some(ref ctl) = st.capture_ctl {
                let _ = ctl.send(CaptureSignal::FinishNow);
            }
        }
        IpcCommand::ToggleText => {
            let (phase, has_content) = {
                let st = state.lock().await;
                (st.phase, st.has_turn_content)
            };
            if phase == Phase::IdleShown && !has_content {
                let mut st = state.lock().await;
                abort_active_operations(&mut st).await;
                st.phase = Phase::Hidden;
                sync_wake_word_pause(&st);
                let _ = st.ui_tx.send(UiEvent::Hide);
            } else {
                start_session(state, false, false).await;
            }
        }
        IpcCommand::Submit { text } => {
            let trimmed = text.trim().to_string();
            if !trimmed.is_empty() {
                let is_hidden = state.lock().await.phase == Phase::Hidden;
                if is_hidden {
                    start_session(state, false, false).await;
                }
                handle_user_action(state, UserAction::SubmitText(trimmed)).await;
            }
        }
        IpcCommand::Typing => {
            handle_user_action(state, UserAction::TypingStarted).await;
        }
        IpcCommand::Local { action } => {
            if let Some(local_act) = parse_local_action_key(&action) {
                let is_hidden = state.lock().await.phase == Phase::Hidden;
                if is_hidden {
                    start_session(state, false, false).await;
                }
                handle_user_action(state, UserAction::TriggerLocalAction(local_act)).await;
            } else {
                reply_json = json!({ "ok": false, "error": format!("unknown local action: {action}") }).to_string();
            }
        }
        IpcCommand::CycleModel => {
            handle_user_action(state, UserAction::CycleModel).await;
        }
        IpcCommand::ToggleTts => {
            handle_user_action(state, UserAction::ToggleTts).await;
        }
        IpcCommand::ToggleWakeWord => {
            handle_user_action(state, UserAction::ToggleWakeWord).await;
        }
        IpcCommand::Unmute => {
            handle_user_action(state, UserAction::UnmuteAudio).await;
        }
        IpcCommand::NewChat => {
            handle_user_action(state, UserAction::NewConversation).await;
        }
    }

    if let Some(tx) = reply_tx {
        let _ = tx.send(reply_json);
    }
    should_quit
}

fn parse_local_action_key(key: &str) -> Option<LocalAction> {
    let trimmed = key.trim();
    if let Some(app_id) = trimmed.strip_prefix("app:") {
        let id = app_id.trim();
        if !id.is_empty() {
            return Some(LocalAction::LaunchDesktopApp {
                desktop_id: id.to_string(),
                display_name: id.to_string(),
            });
        }
    }
    match trimmed.to_lowercase().as_str() {
        "vol-up" | "volume-up" => Some(LocalAction::VolumeUp),
        "vol-down" | "volume-down" => Some(LocalAction::VolumeDown),
        "mute" => Some(LocalAction::MuteToggle),
        "mic-mute" => Some(LocalAction::MicMuteToggle),
        "bright-up" | "brightness-up" => Some(LocalAction::BrightnessUp),
        "bright-down" | "brightness-down" => Some(LocalAction::BrightnessDown),
        "play-pause" | "media-toggle" => Some(LocalAction::MediaPlayPause),
        "media-next" => Some(LocalAction::MediaNext),
        "media-prev" => Some(LocalAction::MediaPrev),
        "time" => Some(LocalAction::TimeNow),
        "date" => Some(LocalAction::DateToday),
        "battery" => Some(LocalAction::BatteryStatus),
        "disk" => Some(LocalAction::DiskStatus),
        "ram" | "cpu" | "memory" => Some(LocalAction::MemoryCpuStatus),
        "system" => Some(LocalAction::SystemSummary),
        "ip" | "network" => Some(LocalAction::NetworkIpStatus),
        "uptime" => Some(LocalAction::UptimeStatus),
        "top" | "processes" => Some(LocalAction::TopProcesses),
        "ping" => Some(LocalAction::PingTest),
        "clipboard" => Some(LocalAction::ClipboardShow),
        "trash" => Some(LocalAction::EmptyTrash),
        "update" => Some(LocalAction::SystemUpdate),
        "downloads" => Some(LocalAction::OpenFolder("Downloads".to_string())),
        "documents" => Some(LocalAction::OpenFolder("Documents".to_string())),
        "work" => Some(LocalAction::OpenFolder("Work".to_string())),
        "nightlight" => Some(LocalAction::NightlightToggle),
        "dnd" => Some(LocalAction::DoNotDisturbToggle),
        "wallpaper" => Some(LocalAction::WallpaperNext),
        "screenshot" => Some(LocalAction::ScreenshotRegion),
        "screenshot-full" => Some(LocalAction::ScreenshotFullscreen),
        "ocr" => Some(LocalAction::OcrScreen),
        "terminal" => Some(LocalAction::LaunchTerminal),
        "browser" => Some(LocalAction::LaunchBrowser),
        "firefox" => Some(LocalAction::LaunchFirefox),
        "chromium" => Some(LocalAction::LaunchChromium),
        "files" => Some(LocalAction::LaunchFiles),
        "code" | "vscode" => Some(LocalAction::LaunchCode),
        "antigravity" => Some(LocalAction::LaunchAntigravity),
        "discord" => Some(LocalAction::LaunchDiscord),
        "deezer" => Some(LocalAction::LaunchDeezer),
        "spotify" => Some(LocalAction::LaunchSpotify),
        "obsidian" => Some(LocalAction::LaunchObsidian),
        "btop" => Some(LocalAction::LaunchBtop),
        "obs" => Some(LocalAction::LaunchObs),
        "suspend" => Some(LocalAction::SuspendSystem),
        "reboot" => Some(LocalAction::RebootSystem),
        "poweroff" => Some(LocalAction::PoweroffSystem),
        "lock" => Some(LocalAction::LockScreen),
        _ => None,
    }
}

async fn handle_user_action(state: &Arc<Mutex<DaemonState>>, act: UserAction) {
    match act {
        UserAction::TypingStarted => {
            let mut st = state.lock().await;
            st.last_activity = Instant::now();
            if st.phase == Phase::Listening {
                if let Some(ctl) = st.capture_ctl.take() {
                    let _ = ctl.send(CaptureSignal::Abort);
                }
                st.phase = Phase::IdleShown;
                let _ = st.ui_tx.send(UiEvent::SetMode {
                    mode: VisualMode::Thinking,
                    status_text: "Saisie écrite…".to_string(),
                });
            }
        }
        UserAction::SubmitText(prompt) => {
            {
                let mut st = state.lock().await;
                st.last_activity = Instant::now();
                abort_active_operations(&mut st).await;
                st.phase = Phase::Working;
                st.has_turn_content = true;
                let _ = st.ui_tx.send(UiEvent::TranscriptReady(prompt.clone()));
            }
            spawn_agent_turn(Arc::clone(state), prompt).await;
        }
        UserAction::TriggerLocalAction(local_act) => {
            {
                let mut st = state.lock().await;
                st.last_activity = Instant::now();
                abort_active_operations(&mut st).await;
                st.phase = Phase::Working;
                st.has_turn_content = true;
            }
            let state_clone = Arc::clone(state);
            tokio::spawn(async move {
                run_local_action_inner(state_clone, local_act).await;
            });
        }
        UserAction::EscapePressed => {
            handle_escape(state).await;
        }
        UserAction::CycleModel => {
            let mut st = state.lock().await;
            st.last_activity = Instant::now();
            let next = AuraConfig::next_hydrogen_tier(&st.cfg.model).to_string();
            st.cfg.model = next.clone();
            let label = AuraConfig::short_model_label(&next);
            let _ = st.ui_tx.send(UiEvent::ModelUpdated(label));
            // Save preference cleanly
            if let Ok(raw) = toml::to_string_pretty(&st.cfg) {
                let _ = std::fs::write(AuraConfig::config_path(), raw);
            }
        }
        UserAction::ToggleTts => {
            let mut st = state.lock().await;
            st.last_activity = Instant::now();
            st.cfg.tts.enabled = !st.cfg.tts.enabled;
            let enabled = st.cfg.tts.enabled;
            if !enabled {
                st.tts.lock().await.stop_immediately().await;
            }
            let _ = st.ui_tx.send(UiEvent::TtsToggled(enabled));
            if let Ok(raw) = toml::to_string_pretty(&st.cfg) {
                let _ = std::fs::write(AuraConfig::config_path(), raw);
            }
        }
        UserAction::ToggleWakeWord => {
            let mut st = state.lock().await;
            st.last_activity = Instant::now();
            st.cfg.wake_word.enabled = !st.cfg.wake_word.enabled;
            let enabled = st.cfg.wake_word.enabled;
            sync_wake_word_pause(&st);
            let _ = st.ui_tx.send(UiEvent::WakeWordToggled(enabled));
            if let Ok(raw) = toml::to_string_pretty(&st.cfg) {
                let _ = std::fs::write(AuraConfig::config_path(), raw);
            }
        }
        UserAction::UnmuteAudio => {
            unmute_default_audio().await;
            let st = state.lock().await;
            let _ = st.ui_tx.send(UiEvent::MuteWarning(None));
        }
        UserAction::NewConversation => {
            let mut st = state.lock().await;
            st.last_activity = Instant::now();
            abort_active_operations(&mut st).await;
            st.agy.lock().await.reset().await;
            st.has_turn_content = false;
            st.phase = Phase::IdleShown;
            let _ = st.ui_tx.send(UiEvent::StreamClear);
            let _ = st.ui_tx.send(UiEvent::SetMode {
                mode: VisualMode::Thinking,
                status_text: "Nouveau fil prêt".to_string(),
            });
        }
    }
}

async fn handle_escape(state: &Arc<Mutex<DaemonState>>) {
    let mut st = state.lock().await;
    let is_speaking = st.tts.lock().await.is_speaking();

    // Two-stage Escape:
    // - If speaking or actively generating with visible content, 1st Escape silences voice & stops generation
    //   while keeping the response card readable.
    // - Otherwise (listening with no content yet, or already idle), Escape hides Aura immediately.
    if (is_speaking || st.phase == Phase::Working) && st.has_turn_content {
        abort_active_operations(&mut st).await;
        st.agy.lock().await.reset().await;
        st.phase = Phase::IdleShown;
        let _ = st.ui_tx.send(UiEvent::ToolActivity {
            active: false,
            badge: String::new(),
        });
        let _ = st.ui_tx.send(UiEvent::SetMode {
            mode: VisualMode::Thinking,
            status_text: "Interrompu (Échap pour fermer)".to_string(),
        });
        let _ = st.ui_tx.send(UiEvent::TurnFinished);
    } else {
        abort_active_operations(&mut st).await;
        st.phase = Phase::Hidden;
        st.has_turn_content = false;
        sync_wake_word_pause(&st);
        let _ = st.ui_tx.send(UiEvent::Hide);
    }
}

async fn abort_active_operations(st: &mut DaemonState) {
    if let Some(ctl) = st.capture_ctl.take() {
        let _ = ctl.send(CaptureSignal::Abort);
    }
    if let Some(handle) = st.work_task.take() {
        handle.abort();
    }
    st.tts.lock().await.stop_immediately().await;
}

async fn start_session(state: &Arc<Mutex<DaemonState>>, voice_mode: bool, auto_vad: bool) {
    let (cfg, ctx, ui_tx, stt, agy, tts) = {
        let mut st = state.lock().await;
        st.last_activity = Instant::now();
        let was_hidden = st.phase == Phase::Hidden;
        abort_active_operations(&mut st).await;

        if was_hidden {
            st.active_ctx = query_active_context();
            st.has_turn_content = false;
            let _ = st.ui_tx.send(UiEvent::StreamClear);
        }

        st.phase = if voice_mode {
            Phase::Listening
        } else {
            Phase::IdleShown
        };
        sync_wake_word_pause(&st);

        let label = AuraConfig::short_model_label(&st.cfg.model);
        let _ = st.ui_tx.send(UiEvent::Show {
            voice_mode,
            cwd_display: st.active_ctx.cwd_short.clone(),
            rounding: st.active_ctx.rounding,
            mute_warning: None,
            model_label: label,
            tts_enabled: st.cfg.tts.enabled,
            wake_word_enabled: st.cfg.wake_word.enabled,
        });
        let _ = st.ui_tx.send(UiEvent::SetMode {
            mode: if voice_mode {
                VisualMode::Listening
            } else {
                VisualMode::Thinking
            },
            status_text: if voice_mode {
                "Écoute en cours…".to_string()
            } else {
                "Prêt — saisissez votre demande".to_string()
            },
        });

        (
            st.cfg.clone(),
            st.active_ctx.clone(),
            st.ui_tx.clone(),
            Arc::clone(&st.stt),
            Arc::clone(&st.agy),
            Arc::clone(&st.tts),
        )
    };

    // Check PipeWire mute status & pre-warm local TTS/STT only (Gemini 4 is NOT contacted
    // unless the user's request falls outside the built-in local actions panel!).
    {
        let ui_warn = ui_tx.clone();
        let check_spk = cfg.tts.enabled;
        tokio::spawn(async move {
            let warn = check_audio_mute_warning(voice_mode, check_spk).await;
            let _ = ui_warn.send(UiEvent::MuteWarning(warn));
        });
    }
    let _ = agy;
    let _ = ctx;
    if cfg.tts.enabled {
        let tts_warm = Arc::clone(&tts);
        let cfg_tts = cfg.clone();
        tokio::spawn(async move {
            tts_warm.lock().await.warm_up(&cfg_tts);
        });
    }

    if !voice_mode {
        return;
    }

    {
        let stt_warm = Arc::clone(&stt);
        let cfg_warm = cfg.clone();
        tokio::spawn(async move {
            let _ = stt_warm.lock().await.warm_up(&cfg_warm).await;
        });
    }

    let (ctl_tx, ctl_rx) = watch::channel(CaptureSignal::Running);
    let state_cap = Arc::clone(state);

    let handle = tokio::spawn(async move {
        let cap_res = capture_and_transcribe_live(
            ctl_rx,
            ui_tx.clone(),
            Arc::clone(&stt),
            cfg.clone(),
            auto_vad,
        )
        .await;

        match cap_res {
            Ok(StreamingVoiceOutcome::Transcript(transcript)) if !transcript.is_empty() => {
                {
                    let mut st = state_cap.lock().await;
                    st.capture_ctl = None;
                    st.phase = Phase::Working;
                    st.has_turn_content = true;
                    let _ = st.ui_tx.send(UiEvent::TranscriptReady(transcript.clone()));
                }
                run_agent_turn_inner(Arc::clone(&state_cap), transcript).await;
            }
            Ok(_) => {
                let mut st = state_cap.lock().await;
                st.capture_ctl = None;
                if st.phase == Phase::Listening {
                    st.phase = Phase::IdleShown;
                    let _ = st.ui_tx.send(UiEvent::SetMode {
                        mode: VisualMode::Thinking,
                        status_text: "Aucune parole reconnue — parlez ou tapez".to_string(),
                    });
                }
            }
            Err(err) => {
                let mut st = state_cap.lock().await;
                st.capture_ctl = None;
                st.phase = Phase::IdleShown;
                let _ = st.ui_tx.send(UiEvent::ErrorBanner(err.to_string()));
            }
        }
    });

    let mut st = state.lock().await;
    st.capture_ctl = Some(ctl_tx);
    st.work_task = Some(handle);
}

async fn spawn_agent_turn(state: Arc<Mutex<DaemonState>>, prompt: String) {
    let state_clone = Arc::clone(&state);
    let handle = tokio::spawn(async move {
        run_agent_turn_inner(state_clone, prompt).await;
    });
    state.lock().await.work_task = Some(handle);
}

async fn run_local_action_inner(state: Arc<Mutex<DaemonState>>, action: LocalAction) {
    let (cfg, tts, ui_tx) = {
        let st = state.lock().await;
        (
            st.cfg.clone(),
            Arc::clone(&st.tts),
            st.ui_tx.clone(),
        )
    };

    if action.needs_pre_hide() {
        let _ = ui_tx.send(UiEvent::Hide);
        tokio::time::sleep(Duration::from_millis(180)).await;
    }

    match execute_local_action(action).await {
        Ok(outcome) => {
            if outcome.hide_hud_after {
                let mut st = state.lock().await;
                st.phase = Phase::Hidden;
                st.has_turn_content = false;
                st.work_task = None;
                sync_wake_word_pause(&st);
                let _ = ui_tx.send(UiEvent::Hide);
            } else {
                let _ = ui_tx.send(UiEvent::LocalResult {
                    text: outcome.display_text,
                });
                let mut st = state.lock().await;
                st.phase = Phase::IdleShown;
                st.work_task = None;
            }

            if cfg.tts.enabled
                && let Some(spoken) = outcome.speech_text
            {
                tts.lock().await.enqueue(spoken, &cfg);
            }
        }
        Err(err) => {
            let _ = ui_tx.send(UiEvent::ErrorBanner(err.to_string()));
            let mut st = state.lock().await;
            st.phase = Phase::IdleShown;
            st.work_task = None;
        }
    }
}

async fn run_agent_turn_inner(state: Arc<Mutex<DaemonState>>, prompt: String) {
    // 1. FAST-PATH LOCAL ROUTER: Check built-in local features first (0 Gemini 4 calls / 0 tokens!)
    if let Some(local_action) = try_match_intent(&prompt) {
        run_local_action_inner(state, local_action).await;
        return;
    }

    // 2. AI FALLBACK: Reload config.toml fresh so manual api_key/model edits apply immediately
    let (cfg, ctx, agy, tts, ui_tx) = {
        let mut st = state.lock().await;
        let fresh = AuraConfig::load_or_create();
        st.cfg.model = fresh.model;
        st.cfg.api = fresh.api;
        let _ = st.ui_tx.send(UiEvent::StreamClear);
        let _ = st.ui_tx.send(UiEvent::TranscriptReady(prompt.clone()));
        let _ = st.ui_tx.send(UiEvent::SetMode {
            mode: VisualMode::Thinking,
            status_text: "Réflexion…".to_string(),
        });
        (
            st.cfg.clone(),
            st.active_ctx.clone(),
            Arc::clone(&st.agy),
            Arc::clone(&st.tts),
            st.ui_tx.clone(),
        )
    };

    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel::<AgyStreamEvent>();

    let tts_consumer = Arc::clone(&tts);
    let ui_consumer = ui_tx.clone();
    let cfg_consumer = cfg.clone();

    let stream_pump = tokio::spawn(async move {
        let mut accumulator = SentenceAccumulator::new();
        let mut started_speaking_mode = false;

        while let Some(ev) = ev_rx.recv().await {
            match ev {
                AgyStreamEvent::ToolActive { badge } => {
                    let _ = ui_consumer.send(UiEvent::SetMode {
                        mode: VisualMode::ToolRunning,
                        status_text: "Action d'agent en cours…".to_string(),
                    });
                    let _ = ui_consumer.send(UiEvent::ToolActivity {
                        active: true,
                        badge,
                    });
                }
                AgyStreamEvent::ToolDone => {
                    let _ = ui_consumer.send(UiEvent::ToolActivity {
                        active: false,
                        badge: String::new(),
                    });
                    let _ = ui_consumer.send(UiEvent::SetMode {
                        mode: VisualMode::Thinking,
                        status_text: "Synthèse de la réponse…".to_string(),
                    });
                }
                AgyStreamEvent::TextDelta(delta) => {
                    if !started_speaking_mode {
                        started_speaking_mode = true;
                        let _ = ui_consumer.send(UiEvent::SetMode {
                            mode: VisualMode::Speaking,
                            status_text: if cfg_consumer.tts.enabled {
                                "Réponse vocale…".to_string()
                            } else {
                                "Réponse en direct…".to_string()
                            },
                        });
                    }
                    let _ = ui_consumer.send(UiEvent::StreamDelta(delta.clone()));
                    if cfg_consumer.tts.enabled {
                        for sentence in accumulator.push_delta(&delta) {
                            tts_consumer.lock().await.enqueue(sentence, &cfg_consumer);
                        }
                    }
                }
                AgyStreamEvent::TurnDone => {
                    if cfg_consumer.tts.enabled
                        && let Some(rem) = accumulator.flush_remaining()
                    {
                        tts_consumer.lock().await.enqueue(rem, &cfg_consumer);
                    }
                    let _ = ui_consumer.send(UiEvent::TurnFinished);
                    let _ = ui_consumer.send(UiEvent::SetMode {
                        mode: VisualMode::Speaking,
                        status_text: "Prêt".to_string(),
                    });
                }
                AgyStreamEvent::Error(err) => {
                    let _ = ui_consumer.send(UiEvent::ErrorBanner(err));
                }
            }
        }
    });

    let run_res = agy
        .lock()
        .await
        .run_turn(&prompt, &cfg, &ctx.cwd, &ctx.window_title, ev_tx)
        .await;

    let _ = stream_pump.await;

    if let Err(err) = run_res {
        // Reset warm agy on unexpected error so next prompt starts clean
        agy.lock().await.reset().await;
        let _ = ui_tx.send(UiEvent::ErrorBanner(err.to_string()));
    }

    let mut st = state.lock().await;
    st.last_activity = Instant::now();
    if st.phase == Phase::Working {
        st.phase = Phase::IdleShown;
    }
    st.work_task = None;
}

/// Reaps all warm subprocesses AND exits the daemon after `warm_ttl_secs` of idle time,
/// returning system memory footprint to literally 0 MB at rest (auto-respawns in <120ms on hotkey).
async fn reap_idle_children(state: &Arc<Mutex<DaemonState>>) -> bool {
    let st = state.lock().await;
    if st.phase != Phase::Hidden {
        return false;
    }
    if st.tts.lock().await.is_speaking() {
        return false;
    }
    if st.last_activity.elapsed() >= Duration::from_secs(st.cfg.warm_ttl_secs) {
        st.stt.lock().await.shutdown().await;
        st.agy.lock().await.reset().await;
        st.tts.lock().await.stop_immediately().await;
        // Keep the lightweight daemon running when hands-free "Hey Aura" wake word is active
        return !st.cfg.wake_word.enabled;
    }
    false
}
