use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AuraConfig {
    /// Default Gemini API model ID (e.g. gemini-3.5-flash, gemini-3.5-flash-lite, gemini-3.8-flash)
    pub model: String,
    /// UI host mode: "auto" (uses omarchy-dynamic-island if installed), "island", or "standalone"
    pub ui_mode: String,
    /// Direct API key configuration (Gemini Developer API or OpenAI-compatible endpoint)
    pub api: ApiConfig,
    /// Seconds to keep warm models/processes alive before exiting to 0 MB RAM
    pub warm_ttl_secs: u64,
    /// Post-speech silence duration (ms) before finalizing a voice request
    pub vad_silence_ms: u64,
    /// Neural Silero VAD speech probability threshold (0.25 .. 0.65)
    pub vad_threshold: f32,
    /// Fallback RMS threshold if Silero VAD model is absent
    pub vad_rms_threshold: f32,
    pub stt: SttConfig,
    pub tts: TtsConfig,
    pub wake_word: WakeWordConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ApiConfig {
    /// "gemini" (Google Gemini API, default) or "openai" (OpenAI-compatible /v1/chat/completions)
    pub provider: String,
    /// Optional API key stored directly in config.toml (if empty, reads from `api_key_env` or ~/.config/aura/api_key)
    pub api_key: String,
    /// Environment variable name holding the API key (default: GEMINI_API_KEY)
    pub api_key_env: String,
    /// Base URL for the API (default: https://generativelanguage.googleapis.com)
    pub base_url: String,
}

impl Default for ApiConfig {
    fn default() -> Self {
        Self {
            provider: "gemini".to_string(),
            api_key: String::new(),
            api_key_env: "GEMINI_API_KEY".to_string(),
            base_url: "https://generativelanguage.googleapis.com".to_string(),
        }
    }
}

impl ApiConfig {
    /// Resolves the API key from: 1) config.toml `api.api_key`, 2) env var `api.api_key_env`
    /// (or `GOOGLE_API_KEY`), 3) `~/.config/aura/api_key`.
    pub fn resolve_key(&self) -> Option<String> {
        let direct = self.api_key.trim();
        if !direct.is_empty() {
            return Some(direct.to_string());
        }
        if !self.api_key_env.trim().is_empty()
            && let Ok(v) = std::env::var(self.api_key_env.trim())
            && !v.trim().is_empty()
        {
            return Some(v.trim().to_string());
        }
        if let Ok(v) = std::env::var("GOOGLE_API_KEY")
            && !v.trim().is_empty()
        {
            return Some(v.trim().to_string());
        }
        if let Some(cfg_dir) = dirs::config_dir() {
            let key_file = cfg_dir.join("aura/api_key");
            if let Ok(raw) = fs::read_to_string(key_file) {
                let k = raw.trim();
                if !k.is_empty() {
                    return Some(k.to_string());
                }
            }
        }
        None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WakeWordConfig {
    /// Enable hands-free "Hey Aura" / "Dis Aura" wake-word detection
    pub enabled: bool,
    pub model_dir: PathBuf,
    pub keywords_score: f32,
    pub keywords_threshold: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SttConfig {
    /// "parakeet" (NVIDIA Parakeet TDT 0.6B v3 int8 via Sherpa-ONNX, default), "cloud" (Groq/OpenAI), or "whisper"
    pub provider: String,
    pub parakeet_dir: PathBuf,
    pub silero_vad_model: PathBuf,
    pub whisper_server_bin: PathBuf,
    pub model_path: PathBuf,
    pub language: String,
    pub threads: usize,
    pub server_port: u16,
    pub cloud_url: String,
    pub cloud_api_key_env: String,
    pub cloud_model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TtsConfig {
    pub enabled: bool,
    /// "piper" (local neural ONNX) or "espeak" (ultra-minimal fallback)
    pub provider: String,
    pub piper_bin: PathBuf,
    pub voice_model: PathBuf,
    pub length_scale: f32,
}

impl Default for SttConfig {
    fn default() -> Self {
        let data_dir = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("aura");
        let optimal_threads = std::thread::available_parallelism()
            .map(|n| (n.get() / 2).clamp(2, 6))
            .unwrap_or(4);
        Self {
            provider: "parakeet".to_string(),
            parakeet_dir: data_dir.join("models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8"),
            silero_vad_model: data_dir.join("models/silero_vad.onnx"),
            whisper_server_bin: data_dir.join("whisper/bin/whisper-server"),
            model_path: data_dir.join("models/ggml-base-q8_0.bin"),
            language: "fr".to_string(),
            threads: optimal_threads,
            server_port: 39177,
            cloud_url: "https://api.groq.com/openai/v1/audio/transcriptions".to_string(),
            cloud_api_key_env: "GROQ_API_KEY".to_string(),
            cloud_model: "whisper-large-v3-turbo".to_string(),
        }
    }
}

impl Default for TtsConfig {
    fn default() -> Self {
        let data_dir = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("aura");
        Self {
            enabled: true,
            provider: "piper".to_string(),
            piper_bin: data_dir.join("piper/piper/piper"),
            voice_model: data_dir.join("voices/fr_FR-siwis-medium.onnx"),
            length_scale: 0.96,
        }
    }
}

impl Default for WakeWordConfig {
    fn default() -> Self {
        let data_dir = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("aura");
        Self {
            enabled: true,
            model_dir: data_dir.join("models/sherpa-onnx-kws-zipformer-gigaspeech-3.3M-2024-01-01"),
            keywords_score: 1.6,
            keywords_threshold: 0.25,
        }
    }
}

impl Default for AuraConfig {
    fn default() -> Self {
        Self {
            model: "gemini-4-hydrogen".to_string(),
            ui_mode: "auto".to_string(),
            api: ApiConfig::default(),
            warm_ttl_secs: 1800,
            vad_silence_ms: 1150,
            vad_threshold: 0.35,
            vad_rms_threshold: 0.008,
            stt: SttConfig::default(),
            tts: TtsConfig::default(),
            wake_word: WakeWordConfig::default(),
        }
    }
}

impl AuraConfig {
    pub fn config_path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("aura/config.toml")
    }

    pub fn load_or_create() -> Self {
        let path = Self::config_path();
        if let Ok(raw) = fs::read_to_string(&path)
            && let Ok(mut cfg) = toml::from_str::<AuraConfig>(&raw)
        {
            // Seamless auto-upgrade from v0.1 defaults (legacy "local" whisper-base + 650ms VAD + 6 threads)
            let mut upgraded = false;
            if cfg.stt.provider == "local" && cfg.stt.parakeet_dir.exists() {
                cfg.stt.provider = "parakeet".to_string();
                upgraded = true;
            }
            if cfg.vad_silence_ms < 900 {
                cfg.vad_silence_ms = 1150;
                upgraded = true;
            }
            if cfg.stt.threads > 4 {
                cfg.stt.threads = 4;
                upgraded = true;
            }
            if cfg.model.starts_with("gemini-4-hydrogen-") {
                cfg.model = "gemini-4-hydrogen".to_string();
                upgraded = true;
            }
            if upgraded && let Ok(serialized) = toml::to_string_pretty(&cfg) {
                let _ = fs::write(&path, serialized);
            }
            return cfg;
        }
        let cfg = Self::default();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(serialized) = toml::to_string_pretty(&cfg) {
            let _ = fs::write(&path, serialized);
        }
        cfg
    }

    pub fn effective_stt_model(&self) -> PathBuf {
        if self.stt.model_path.exists() {
            return self.stt.model_path.clone();
        }
        if let Some(data_local) = dirs::data_local_dir() {
            let voxtype_small = data_local.join("voxtype/models/ggml-small.bin");
            if voxtype_small.exists() {
                return voxtype_small;
            }
        }
        self.stt.model_path.clone()
    }

    pub fn short_model_label(model: &str) -> String {
        match model {
            "gemini-4-hydrogen" => "G4 · Hydrogen".to_string(),
            "gemini-4-neon" => "G4 · Neon".to_string(),
            "gemini-4-argon" => "G4 · Argon".to_string(),
            "gemini-4-carbon" => "G4 · Carbon".to_string(),
            "gemini-3.5-flash-lite" => "G3.5 · Lite".to_string(),
            "gemini-3.5-flash" => "G3.5 · Flash".to_string(),
            "gemini-3.8-flash" => "G3.8 · Flash".to_string(),
            other => other.to_string(),
        }
    }

    pub fn next_hydrogen_tier(current: &str) -> &'static str {
        match current {
            "gemini-4-hydrogen" => "gemini-4-neon",
            "gemini-4-neon" => "gemini-3.5-flash-lite",
            _ => "gemini-4-hydrogen",
        }
    }

    /// Returns true when Aura should render its dictation/response UI inside omarchy-dynamic-island
    /// (while keeping the fullscreen click-through RGB border active).
    pub fn use_island_ui(&self) -> bool {
        match self.ui_mode.to_lowercase().as_str() {
            "island" => true,
            "standalone" => false,
            _ => dirs::config_dir()
                .map(|c| c.join("omarchy/plugins/omarchy-dynamic-island/Island.qml").exists())
                .unwrap_or(false),
        }
    }
}

/// Follows Omarchy's active theme live from ~/.local/state/omarchy/current/theme/colors.toml
#[derive(Debug, Clone)]
pub struct OmarchyTheme {
    pub background: String,
    pub foreground: String,
    pub accent: String,
}

impl Default for OmarchyTheme {
    fn default() -> Self {
        Self {
            background: "#0c0c10".to_string(),
            foreground: "#ececf1".to_string(),
            accent: "#4B9EFF".to_string(),
        }
    }
}

impl OmarchyTheme {
    pub fn load_current() -> Self {
        let mut theme = Self::default();
        let Some(home) = dirs::home_dir() else {
            return theme;
        };
        let path = home.join(".local/state/omarchy/current/theme/colors.toml");
        let Ok(contents) = fs::read_to_string(path) else {
            return theme;
        };
        for line in contents.lines() {
            let trimmed = line.trim();
            if let Some((k, v)) = trimmed.split_once('=') {
                let key = k.trim();
                let val = v.trim().trim_matches('"').trim_matches('\'');
                if val.starts_with('#') && val.len() == 7 {
                    match key {
                        "background" => theme.background = val.to_string(),
                        "foreground" => theme.foreground = val.to_string(),
                        "accent" => theme.accent = val.to_string(),
                        _ => {}
                    }
                }
            }
        }
        theme
    }
}
