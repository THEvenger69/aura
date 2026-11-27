use crate::local_actions::LocalAction;
use serde::{Deserialize, Serialize};
use std::env;
use std::path::PathBuf;

pub fn socket_path() -> PathBuf {
    let runtime = env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(runtime).join("aura-siri.sock")
}

pub fn ui_state_path() -> PathBuf {
    let runtime = env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(runtime).join("aura-ui-state.json")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum IpcCommand {
    ToggleVoice,
    ToggleText,
    StartVoice,
    StopVoice,
    Cancel,
    Hide,
    Status,
    Quit,
    Submit { text: String },
    Typing,
    Local { action: String },
    CycleModel,
    ToggleTts,
    ToggleWakeWord,
    Unmute,
    NewChat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(i32)]
pub enum VisualMode {
    Listening = 0,
    Thinking = 1,
    ToolRunning = 2,
    Speaking = 3,
}

#[derive(Debug, Clone)]
pub enum UiEvent {
    Show {
        voice_mode: bool,
        cwd_display: String,
        rounding: f32,
        mute_warning: Option<String>,
        model_label: String,
        tts_enabled: bool,
        wake_word_enabled: bool,
    },
    Hide,
    SetMode {
        mode: VisualMode,
        status_text: String,
    },
    AudioLevel(f32),
    PartialTranscript(String),
    TranscriptReady(String),
    ToolActivity {
        active: bool,
        badge: String,
    },
    LocalResult {
        text: String,
    },
    StreamClear,
    StreamDelta(String),
    TurnFinished,
    ErrorBanner(String),
    ModelUpdated(String),
    TtsToggled(bool),
    WakeWordToggled(bool),
    MuteWarning(Option<String>),
}

#[derive(Debug, Clone)]
pub enum UserAction {
    TypingStarted,
    SubmitText(String),
    TriggerLocalAction(LocalAction),
    EscapePressed,
    CycleModel,
    ToggleTts,
    ToggleWakeWord,
    UnmuteAudio,
    NewConversation,
}
