use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::fs;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LocalAction {
    VolumeUp,
    VolumeDown,
    VolumeSet(u32),
    VolumeStatus,
    MuteToggle,
    MuteSet(bool),
    MicMuteToggle,
    MicMuteSet(bool),

    BrightnessUp,
    BrightnessDown,
    BrightnessSet(u32),
    BrightnessStatus,

    MediaPlayPause,
    MediaPlay,
    MediaPause,
    MediaNext,
    MediaPrev,
    MediaNowPlaying,

    TimeNow,
    DateToday,
    Calculate { expr_label: String, result: f64 },

    BatteryStatus,
    MemoryCpuStatus,
    DiskStatus,
    SystemSummary,

    WifiStatus,
    WifiSet(bool),
    BluetoothSet(bool),

    NightlightToggle,
    DoNotDisturbToggle,
    KeepAwakeToggle,
    BarToggle,
    WallpaperNext,
    ThemeCurrent,
    ThemeSwitcher,

    ScreenshotFullscreen,
    ScreenshotRegion,
    OcrScreen,
    ScanQr,

    ReminderSet { minutes: u32, message: String },
    ReminderShow,
    ReminderClear,

    WorkspaceGoto(u32),
    WorkspaceNext,
    WorkspacePrev,
    WindowFullscreen,
    WindowToggleFloat,
    WindowClose,

    LaunchBrowser,
    LaunchZen,
    LaunchFirefox,
    LaunchChromium,
    LaunchTerminal,
    LaunchFiles,
    LaunchCode,
    LaunchObsidian,
    LaunchDiscord,
    LaunchSpotify,
    LaunchSignal,
    LaunchAntigravity,
    LaunchBtop,
    LaunchObs,
    LaunchDeezer,
    LaunchDesktopApp {
        desktop_id: String,
        display_name: String,
    },

    // Basic Linux & System commands (zero AI)
    NetworkIpStatus,
    UptimeStatus,
    TopProcesses,
    PingTest,
    ClipboardShow,
    EmptyTrash,
    OpenFolder(String),
    SystemUpdate,
    SuspendSystem,
    RebootSystem,
    PoweroffSystem,

    LockScreen,
}

#[derive(Debug, Clone)]
pub struct LocalExecOutcome {
    pub display_text: String,
    pub speech_text: Option<String>,
    pub hide_hud_after: bool,
}

impl LocalAction {
    pub fn needs_pre_hide(&self) -> bool {
        matches!(
            self,
            Self::ScreenshotFullscreen
                | Self::ScreenshotRegion
                | Self::OcrScreen
                | Self::ScanQr
                | Self::ThemeSwitcher
                | Self::LockScreen
                | Self::SuspendSystem
                | Self::RebootSystem
                | Self::PoweroffSystem
                | Self::WindowClose
                | Self::WindowFullscreen
        )
    }
}

/// Attempts to match a voice or text prompt to a deterministic local system/Omarchy action.
/// Returns `None` if the request is complex, open-ended, coding-related, or unrecognized,
/// allowing the caller to escalate cleanly to Gemini 4 Hydrogen.
pub fn try_match_intent(raw_prompt: &str) -> Option<LocalAction> {
    let trimmed = raw_prompt.trim();
    if trimmed.is_empty() {
        return None;
    }

    let lower_raw = normalize_spaces(&trimmed.to_lowercase());

    // Reminders can have a longer free-form message ("rappelle-moi dans 15 minutes de ...")
    if let Some(rem) = try_parse_reminder(&lower_raw, trimmed) {
        return Some(rem);
    }

    // Guardrail: never hijack coding, file editing, web search, explanations, or multi-sentence queries!
    if lower_raw.chars().count() > 95 || looks_like_ai_query(&lower_raw) {
        return None;
    }

    let cleaned = strip_polite_affixes(&lower_raw);
    if cleaned.is_empty() {
        return None;
    }

    // 1. Arithmetic calculator ("combien font 24 fois 15", "calcule 140 / 7", "20% de 350")
    if let Some(calc) = try_parse_calculation(&cleaned) {
        return Some(calc);
    }

    // 2. Time & Date
    if matches_any(
        &cleaned,
        &[
            "quelle heure est-il",
            "quelle heure il est",
            "il est quelle heure",
            "donne-moi l'heure",
            "donne l'heure",
            "l'heure",
            "heure actuelle",
        ],
    ) {
        return Some(LocalAction::TimeNow);
    }
    if matches_any(
        &cleaned,
        &[
            "quelle est la date",
            "quel jour sommes-nous",
            "quel jour on est",
            "on est quel jour",
            "date d'aujourd'hui",
            "donne-moi la date",
            "donne la date",
            "la date",
        ],
    ) {
        return Some(LocalAction::DateToday);
    }

    // 3. Audio Volume & Microphone
    if contains_any(&cleaned, &["micro", "microphone"]) {
        if contains_any(&cleaned, &["coupe", "muet", "désactive", "éteins", "mute"]) {
            return Some(LocalAction::MicMuteSet(true));
        }
        if contains_any(&cleaned, &["active", "réactive", "allume", "remets", "unmute"]) {
            return Some(LocalAction::MicMuteSet(false));
        }
    }

    if contains_any(&cleaned, &["volume", "son", "audio", "haut-parleur"]) {
        if contains_any(&cleaned, &["coupe", "muet", "silence", "mute", "désactive"]) {
            return Some(LocalAction::MuteSet(true));
        }
        if contains_any(&cleaned, &["réactive", "remets le son", "active le son", "unmute"]) {
            return Some(LocalAction::MuteSet(false));
        }
        if cleaned.contains("maximum") || contains_word(&cleaned, "max") || contains_word(&cleaned, "fond") {
            return Some(LocalAction::VolumeSet(100));
        }
        if let Some(pct) = extract_french_number(&cleaned)
            && (contains_any(&cleaned, &["à", "pourcent", "%", "mets", "règle", "volume"])
                && !contains_any(&cleaned, &["augmente de", "monte de", "baisse de", "diminue de"]))
            && pct <= 100
        {
            return Some(LocalAction::VolumeSet(pct));
        }
        if contains_any(&cleaned, &["monte", "augmente", "plus fort", "hausse"]) {
            return Some(LocalAction::VolumeUp);
        }
        if contains_any(&cleaned, &["baisse", "diminue", "moins fort", "réduis"]) {
            return Some(LocalAction::VolumeDown);
        }
        if contains_any(&cleaned, &["quel est le volume", "niveau du volume", "niveau sonore"]) {
            return Some(LocalAction::VolumeStatus);
        }
    }
    if matches_any(&cleaned, &["plus fort", "monte d'un cran"]) {
        return Some(LocalAction::VolumeUp);
    }
    if matches_any(&cleaned, &["moins fort", "chut", "silence"]) {
        return Some(LocalAction::MuteToggle);
    }

    // 4. Screen Brightness
    if contains_any(&cleaned, &["luminosité", "éclairage", "rétroéclairage"]) {
        if cleaned.contains("maximum") || contains_word(&cleaned, "max") || contains_word(&cleaned, "fond") {
            return Some(LocalAction::BrightnessSet(100));
        }
        if cleaned.contains("minimum") || contains_word(&cleaned, "min") {
            return Some(LocalAction::BrightnessSet(10));
        }
        if let Some(pct) = extract_french_number(&cleaned)
            && pct <= 100
            && !contains_any(&cleaned, &["augmente de", "baisse de", "diminue de"])
        {
            return Some(LocalAction::BrightnessSet(pct.max(5)));
        }
        if contains_any(&cleaned, &["augmente", "monte", "plus", "hausse"]) {
            return Some(LocalAction::BrightnessUp);
        }
        if contains_any(&cleaned, &["baisse", "diminue", "moins", "réduis"]) {
            return Some(LocalAction::BrightnessDown);
        }
        return Some(LocalAction::BrightnessStatus);
    }

    // 5. Media Playback (MPRIS)
    if matches_any(
        &cleaned,
        &[
            "pause",
            "mets en pause",
            "mets sur pause",
            "arrête la musique",
            "coupe la musique",
            "stoppe la musique",
        ],
    ) {
        return Some(LocalAction::MediaPause);
    }
    if matches_any(
        &cleaned,
        &[
            "lecture",
            "reprends la musique",
            "reprends la lecture",
            "lance la musique",
            "mets la musique",
            "play",
        ],
    ) {
        return Some(LocalAction::MediaPlay);
    }
    if matches_any(
        &cleaned,
        &[
            "musique suivante",
            "morceau suivant",
            "piste suivante",
            "chanson suivante",
            "suivant",
            "passe ce morceau",
        ],
    ) {
        return Some(LocalAction::MediaNext);
    }
    if matches_any(
        &cleaned,
        &[
            "musique précédente",
            "morceau précédent",
            "piste précédente",
            "chanson précédente",
            "précédent",
        ],
    ) {
        return Some(LocalAction::MediaPrev);
    }
    if contains_any(
        &cleaned,
        &[
            "qu'est-ce qui joue",
            "quel est ce morceau",
            "quelle est cette chanson",
            "quelle musique joue",
            "titre en cours",
        ],
    ) {
        return Some(LocalAction::MediaNowPlaying);
    }

    // 6. Battery & System Health
    if contains_any(&cleaned, &["batterie", "autonomie", "charge restante"]) {
        return Some(LocalAction::BatteryStatus);
    }
    if contains_any(
        &cleaned,
        &[
            "mémoire vive",
            "état de la ram",
            "combien de ram",
            "utilisation ram",
            "charge cpu",
            "processeur",
        ],
    ) {
        return Some(LocalAction::MemoryCpuStatus);
    }
    if contains_any(&cleaned, &["espace disque", "place sur le disque", "stockage libre"]) {
        return Some(LocalAction::DiskStatus);
    }
    if matches_any(
        &cleaned,
        &["état du système", "statut du système", "bilan système", "diagnostic système"],
    ) {
        return Some(LocalAction::SystemSummary);
    }

    // 7. Wi-Fi & Bluetooth
    if contains_any(&cleaned, &["wi-fi", "wifi"]) {
        if contains_any(&cleaned, &["coupe", "désactive", "éteins", "off"]) {
            return Some(LocalAction::WifiSet(false));
        }
        if contains_any(&cleaned, &["active", "allume", "remets", "on"]) {
            return Some(LocalAction::WifiSet(true));
        }
        return Some(LocalAction::WifiStatus);
    }
    if contains_any(&cleaned, &["bluetooth"]) {
        if contains_any(&cleaned, &["coupe", "désactive", "éteins", "off"]) {
            return Some(LocalAction::BluetoothSet(false));
        }
        if contains_any(&cleaned, &["active", "allume", "remets", "on"]) {
            return Some(LocalAction::BluetoothSet(true));
        }
    }

    // 8. Omarchy Toggles & Appearance
    if contains_any(&cleaned, &["mode nuit", "lumière nocturne", "nightlight", "filtre bleu"]) {
        return Some(LocalAction::NightlightToggle);
    }
    if contains_any(
        &cleaned,
        &["ne pas déranger", "coupe les notifications", "silence notifications"],
    ) {
        return Some(LocalAction::DoNotDisturbToggle);
    }
    if contains_any(&cleaned, &["reste éveillé", "mode caféine", "empêche la veille"]) {
        return Some(LocalAction::KeepAwakeToggle);
    }
    if contains_any(&cleaned, &["masque la barre", "affiche la barre", "bascule la barre"]) {
        return Some(LocalAction::BarToggle);
    }
    if contains_any(
        &cleaned,
        &[
            "change le fond d'écran",
            "fond d'écran suivant",
            "change de fond d'écran",
            "nouveau fond d'écran",
            "prochain fond d'écran",
        ],
    ) {
        return Some(LocalAction::WallpaperNext);
    }
    if contains_any(
        &cleaned,
        &["quel est le thème", "thème actuel", "thème courant"],
    ) {
        return Some(LocalAction::ThemeCurrent);
    }
    if matches_any(
        &cleaned,
        &["change de thème", "menu des thèmes", "sélecteur de thème", "ouvre les thèmes"],
    ) {
        return Some(LocalAction::ThemeSwitcher);
    }

    // 9. Screenshots & OCR
    if contains_any(&cleaned, &["ocr", "extrais le texte", "copie le texte à l'écran"]) {
        return Some(LocalAction::OcrScreen);
    }
    if contains_any(&cleaned, &["qr code", "scanne le qr"]) {
        return Some(LocalAction::ScanQr);
    }
    if contains_any(&cleaned, &["capture d'écran", "screenshot", "capture l'écran"]) {
        if contains_any(&cleaned, &["zone", "région", "sélection"]) {
            return Some(LocalAction::ScreenshotRegion);
        }
        return Some(LocalAction::ScreenshotFullscreen);
    }

    // 10. Reminders management
    if matches_any(&cleaned, &["affiche mes rappels", "liste mes rappels", "mes rappels"]) {
        return Some(LocalAction::ReminderShow);
    }
    if matches_any(&cleaned, &["supprime mes rappels", "efface les rappels", "vide les rappels"]) {
        return Some(LocalAction::ReminderClear);
    }

    // 11. Hyprland Workspaces & Windows
    if contains_any(&cleaned, &["espace de travail", "bureau", "workspace"]) {
        if contains_any(&cleaned, &["suivant", "prochain", "droite"]) {
            return Some(LocalAction::WorkspaceNext);
        }
        if contains_any(&cleaned, &["précédent", "gauche"]) {
            return Some(LocalAction::WorkspacePrev);
        }
        if let Some(ws) = extract_french_number(&cleaned)
            && (1..=10).contains(&ws)
        {
            return Some(LocalAction::WorkspaceGoto(ws));
        }
    }
    if matches_any(&cleaned, &["plein écran", "mets en plein écran", "mode plein écran"]) {
        return Some(LocalAction::WindowFullscreen);
    }
    if matches_any(&cleaned, &["fenêtre flottante", "bascule flottant"]) {
        return Some(LocalAction::WindowToggleFloat);
    }
    if matches_any(&cleaned, &["ferme la fenêtre", "ferme cette fenêtre"]) {
        return Some(LocalAction::WindowClose);
    }

    // 12. Application Launching
    if starts_with_any(&cleaned, &["ouvre ", "lance ", "démarre "]) {
        let target = cleaned
            .split_once(' ')
            .map(|(_, rest)| rest.trim())
            .unwrap_or("");
        let target = target
            .trim_start_matches("le ")
            .trim_start_matches("la ")
            .trim_start_matches("l'")
            .trim_start_matches("les ")
            .trim_start_matches("un ")
            .trim_start_matches("une ")
            .trim();

        match target {
            "navigateur" | "browser" | "internet" | "web" => {
                return Some(LocalAction::LaunchBrowser);
            }
            "zen" | "zen browser" => return Some(LocalAction::LaunchZen),
            "firefox" => return Some(LocalAction::LaunchFirefox),
            "chromium" | "chrome" => return Some(LocalAction::LaunchChromium),
            "terminal" | "console" | "shell" | "alacritty" | "ghostty" => {
                return Some(LocalAction::LaunchTerminal);
            }
            "fichiers" | "gestionnaire de fichiers" | "nautilus" | "explorateur" => {
                return Some(LocalAction::LaunchFiles);
            }
            "vs code" | "vscode" | "code" => return Some(LocalAction::LaunchCode),
            "obsidian" | "notes" => return Some(LocalAction::LaunchObsidian),
            "discord" => return Some(LocalAction::LaunchDiscord),
            "spotify" => return Some(LocalAction::LaunchSpotify),
            "signal" => return Some(LocalAction::LaunchSignal),
            "antigravity" | "agy" => return Some(LocalAction::LaunchAntigravity),
            "btop" | "htop" | "moniteur système" | "moniteur systeme" => {
                return Some(LocalAction::LaunchBtop);
            }
            "obs" | "obs studio" => return Some(LocalAction::LaunchObs),
            "deezer" => return Some(LocalAction::LaunchDeezer),
            "téléchargements" | "telechargements" | "downloads" => {
                return Some(LocalAction::OpenFolder("Downloads".to_string()));
            }
            "documents" => return Some(LocalAction::OpenFolder("Documents".to_string())),
            "images" | "photos" | "pictures" => {
                return Some(LocalAction::OpenFolder("Pictures".to_string()));
            }
            "bureau" | "desktop" => return Some(LocalAction::OpenFolder("Desktop".to_string())),
            "projets" | "work" => return Some(LocalAction::OpenFolder("Work".to_string())),
            "dossier personnel" | "home" => return Some(LocalAction::OpenFolder(String::new())),
            other if !other.is_empty() => {
                if let Some((desktop_id, display_name)) = find_installed_desktop_app(other) {
                    return Some(LocalAction::LaunchDesktopApp {
                        desktop_id,
                        display_name,
                    });
                }
            }
            _ => {}
        }
    }

    // 13. Basic Linux commands (IP, uptime, top processes, ping, clipboard, trash, updates, power)
    if contains_any(
        &cleaned,
        &[
            "adresse ip",
            "mon ip",
            "ip locale",
            "ip publique",
            "ifconfig",
            "ip addr",
        ],
    ) || cleaned == "ip"
    {
        return Some(LocalAction::NetworkIpStatus);
    }
    if contains_any(
        &cleaned,
        &[
            "uptime",
            "depuis combien de temps",
            "temps d'allumage",
            "version du noyau",
            "version linux",
            "uname",
        ],
    ) {
        return Some(LocalAction::UptimeStatus);
    }
    if contains_any(
        &cleaned,
        &[
            "processus",
            "qu'est-ce qui consomme",
            "qui consomme",
            "top cpu",
            "top ram",
        ],
    ) {
        return Some(LocalAction::TopProcesses);
    }
    if contains_any(&cleaned, &["ping", "teste internet", "test internet", "test connexion", "latence"]) {
        return Some(LocalAction::PingTest);
    }
    if contains_any(&cleaned, &["presse-papiers", "presse papiers", "clipboard", "qu'est-ce que j'ai copié"]) {
        return Some(LocalAction::ClipboardShow);
    }
    if contains_any(&cleaned, &["vide la corbeille", "vider la corbeille", "nettoie la corbeille"]) {
        return Some(LocalAction::EmptyTrash);
    }
    if contains_any(
        &cleaned,
        &[
            "mets à jour le système",
            "mettre à jour le système",
            "mise à jour système",
            "mise à jour linux",
            "mises à jour",
            "pacman -syu",
            "omarchy update",
        ],
    ) {
        return Some(LocalAction::SystemUpdate);
    }
    if matches_any(
        &cleaned,
        &[
            "mets en veille",
            "mets le pc en veille",
            "mets l'ordinateur en veille",
            "veille",
            "suspend",
            "mise en veille",
        ],
    ) {
        return Some(LocalAction::SuspendSystem);
    }
    if matches_any(
        &cleaned,
        &[
            "redémarre le pc",
            "redémarre l'ordinateur",
            "redémarre le système",
            "reboot",
        ],
    ) {
        return Some(LocalAction::RebootSystem);
    }
    if matches_any(
        &cleaned,
        &[
            "éteins le pc",
            "éteins l'ordinateur",
            "arrête le pc",
            "arrête l'ordinateur",
            "poweroff",
            "shutdown",
        ],
    ) {
        return Some(LocalAction::PoweroffSystem);
    }

    // 14. Lock Screen
    if matches_any(
        &cleaned,
        &[
            "verrouille l'écran",
            "verrouille la session",
            "verrouille l'ordinateur",
            "verrouille le pc",
            "lock",
        ],
    ) {
        return Some(LocalAction::LockScreen);
    }

    None
}

pub async fn execute_local_action(action: LocalAction) -> Result<LocalExecOutcome> {
    match action {
        LocalAction::VolumeUp => {
            let _ = Command::new("wpctl")
                .args(["set-mute", "@DEFAULT_AUDIO_SINK@", "0"])
                .status()
                .await;
            let _ = Command::new("wpctl")
                .args(["set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", "15%+"])
                .status()
                .await;
            let vol = read_sink_volume_pct().await.unwrap_or(50);
            let msg = format!("🔊 Volume augmenté à {vol} %.");
            Ok(LocalExecOutcome {
                speech_text: Some(format!("Volume à {vol} pourcent.")),
                display_text: msg,
                hide_hud_after: false,
            })
        }
        LocalAction::VolumeDown => {
            let _ = Command::new("wpctl")
                .args(["set-volume", "@DEFAULT_AUDIO_SINK@", "15%-"])
                .status()
                .await;
            let vol = read_sink_volume_pct().await.unwrap_or(35);
            let msg = format!("🔉 Volume réduit à {vol} %.");
            Ok(LocalExecOutcome {
                speech_text: Some(format!("Volume à {vol} pourcent.")),
                display_text: msg,
                hide_hud_after: false,
            })
        }
        LocalAction::VolumeSet(pct) => {
            let clamped = pct.min(100);
            let _ = Command::new("wpctl")
                .args(["set-mute", "@DEFAULT_AUDIO_SINK@", "0"])
                .status()
                .await;
            let _ = Command::new("wpctl")
                .args([
                    "set-volume",
                    "@DEFAULT_AUDIO_SINK@",
                    &format!("{clamped}%"),
                ])
                .status()
                .await;
            Ok(LocalExecOutcome {
                display_text: format!("🔊 Volume réglé sur {clamped} %."),
                speech_text: Some(format!("Volume réglé sur {clamped} pourcent.")),
                hide_hud_after: false,
            })
        }
        LocalAction::VolumeStatus => {
            let vol = read_sink_volume_pct().await.unwrap_or(0);
            Ok(LocalExecOutcome {
                display_text: format!("🔊 Le volume actuel est à {vol} %."),
                speech_text: Some(format!("Le volume est à {vol} pourcent.")),
                hide_hud_after: false,
            })
        }
        LocalAction::MuteToggle => {
            let _ = Command::new("wpctl")
                .args(["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"])
                .status()
                .await;
            let out = Command::new("wpctl")
                .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
                .output()
                .await?;
            let muted = String::from_utf8_lossy(&out.stdout).contains("MUTED");
            Ok(LocalExecOutcome {
                display_text: if muted {
                    "🔇 Son coupé.".to_string()
                } else {
                    "🔊 Son réactivé.".to_string()
                },
                speech_text: if muted {
                    None
                } else {
                    Some("Son réactivé.".to_string())
                },
                hide_hud_after: false,
            })
        }
        LocalAction::MuteSet(mute) => {
            let _ = Command::new("wpctl")
                .args([
                    "set-mute",
                    "@DEFAULT_AUDIO_SINK@",
                    if mute { "1" } else { "0" },
                ])
                .status()
                .await;
            Ok(LocalExecOutcome {
                display_text: if mute {
                    "🔇 Son coupé.".to_string()
                } else {
                    "🔊 Son réactivé.".to_string()
                },
                speech_text: if mute {
                    None
                } else {
                    Some("Son réactivé.".to_string())
                },
                hide_hud_after: false,
            })
        }
        LocalAction::MicMuteToggle => {
            let _ = Command::new("wpctl")
                .args(["set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"])
                .status()
                .await;
            let out = Command::new("wpctl")
                .args(["get-volume", "@DEFAULT_AUDIO_SOURCE@"])
                .output()
                .await?;
            let muted = String::from_utf8_lossy(&out.stdout).contains("MUTED");
            let msg = if muted {
                "🎙️ Microphone coupé."
            } else {
                "🎙️ Microphone activé."
            };
            Ok(LocalExecOutcome {
                display_text: msg.to_string(),
                speech_text: Some(msg.trim_start_matches("🎙️ ").to_string()),
                hide_hud_after: false,
            })
        }
        LocalAction::MicMuteSet(mute) => {
            let _ = Command::new("wpctl")
                .args([
                    "set-mute",
                    "@DEFAULT_AUDIO_SOURCE@",
                    if mute { "1" } else { "0" },
                ])
                .status()
                .await;
            let msg = if mute {
                "🎙️ Microphone coupé."
            } else {
                "🎙️ Microphone activé."
            };
            Ok(LocalExecOutcome {
                display_text: msg.to_string(),
                speech_text: Some(msg.trim_start_matches("🎙️ ").to_string()),
                hide_hud_after: false,
            })
        }

        LocalAction::BrightnessUp => {
            let _ = Command::new("brightnessctl")
                .args(["set", "+15%"])
                .stdout(Stdio::null())
                .status()
                .await;
            let pct = read_brightness_pct().await.unwrap_or(80);
            Ok(LocalExecOutcome {
                display_text: format!("🔆 Luminosité montée à {pct} %."),
                speech_text: Some(format!("Luminosité à {pct} pourcent.")),
                hide_hud_after: false,
            })
        }
        LocalAction::BrightnessDown => {
            let _ = Command::new("brightnessctl")
                .args(["--min-value=2400", "set", "15%-"])
                .stdout(Stdio::null())
                .status()
                .await;
            let pct = read_brightness_pct().await.unwrap_or(50);
            Ok(LocalExecOutcome {
                display_text: format!("🔅 Luminosité baissée à {pct} %."),
                speech_text: Some(format!("Luminosité à {pct} pourcent.")),
                hide_hud_after: false,
            })
        }
        LocalAction::BrightnessSet(pct) => {
            let clamped = pct.clamp(5, 100);
            let _ = Command::new("brightnessctl")
                .args(["set", &format!("{clamped}%")])
                .stdout(Stdio::null())
                .status()
                .await;
            Ok(LocalExecOutcome {
                display_text: format!("🔆 Luminosité réglée à {clamped} %."),
                speech_text: Some(format!("Luminosité réglée à {clamped} pourcent.")),
                hide_hud_after: false,
            })
        }
        LocalAction::BrightnessStatus => {
            let pct = read_brightness_pct().await.unwrap_or(100);
            Ok(LocalExecOutcome {
                display_text: format!("🔆 Luminosité actuelle : {pct} %."),
                speech_text: Some(format!("La luminosité est à {pct} pourcent.")),
                hide_hud_after: false,
            })
        }

        LocalAction::MediaPlayPause => {
            let _ = Command::new("playerctl").arg("play-pause").status().await;
            Ok(LocalExecOutcome {
                display_text: "⏯️ Lecture / pause média basculée.".to_string(),
                speech_text: None,
                hide_hud_after: false,
            })
        }
        LocalAction::MediaPlay => {
            let _ = Command::new("playerctl").arg("play").status().await;
            Ok(LocalExecOutcome {
                display_text: "▶️ Reprise de la lecture.".to_string(),
                speech_text: None,
                hide_hud_after: false,
            })
        }
        LocalAction::MediaPause => {
            let _ = Command::new("playerctl").arg("pause").status().await;
            Ok(LocalExecOutcome {
                display_text: "⏸️ Lecture mise en pause.".to_string(),
                speech_text: None,
                hide_hud_after: false,
            })
        }
        LocalAction::MediaNext => {
            let _ = Command::new("playerctl").arg("next").status().await;
            tokio::time::sleep(Duration::from_millis(120)).await;
            let track = read_current_track().await;
            let msg = match track {
                Some(t) => format!("⏭️ Piste suivante : {t}"),
                None => "⏭️ Piste suivante.".to_string(),
            };
            Ok(LocalExecOutcome {
                display_text: msg,
                speech_text: Some("Piste suivante.".to_string()),
                hide_hud_after: false,
            })
        }
        LocalAction::MediaPrev => {
            let _ = Command::new("playerctl").arg("previous").status().await;
            Ok(LocalExecOutcome {
                display_text: "⏮️ Piste précédente.".to_string(),
                speech_text: Some("Piste précédente.".to_string()),
                hide_hud_after: false,
            })
        }
        LocalAction::MediaNowPlaying => match read_current_track().await {
            Some(track) => Ok(LocalExecOutcome {
                display_text: format!("🎵 En écoute : {track}"),
                speech_text: Some(format!("Vous écoutez {track}.")),
                hide_hud_after: false,
            }),
            None => Ok(LocalExecOutcome {
                display_text: "🎵 Aucun média en cours de lecture.".to_string(),
                speech_text: Some("Aucun média n'est en cours de lecture.".to_string()),
                hide_hud_after: false,
            }),
        },

        LocalAction::TimeNow => {
            let (h, m, _, _, _, _) = local_datetime_parts();
            let disp = format!("🕒 Il est {h:02}:{m:02}.");
            let spk = if m == 0 {
                format!("Il est {h} heures pile.")
            } else {
                format!("Il est {h} heures {m}.")
            };
            Ok(LocalExecOutcome {
                display_text: disp,
                speech_text: Some(spk),
                hide_hud_after: false,
            })
        }
        LocalAction::DateToday => {
            let (h, m, wday, day, month, year) = local_datetime_parts();
            let disp = format!("📅 Nous sommes le {wday} {day} {month} {year} ({h:02}:{m:02}).");
            let spk = format!("Nous sommes le {wday} {day} {month} {year}.");
            Ok(LocalExecOutcome {
                display_text: disp,
                speech_text: Some(spk),
                hide_hud_after: false,
            })
        }
        LocalAction::Calculate { expr_label, result } => {
            let formatted = if (result.fract()).abs() < 1e-9 {
                format!("{}", result.round() as i64)
            } else {
                format!("{result:.4}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .replace('.', ",")
            };
            Ok(LocalExecOutcome {
                display_text: format!("🧮 {expr_label} = {formatted}"),
                speech_text: Some(format!("Cela fait {formatted}.")),
                hide_hud_after: false,
            })
        }

        LocalAction::BatteryStatus => {
            let (cap, status_fr) = read_battery_info();
            let msg = format!("🔋 Batterie à {cap} % ({status_fr}).");
            Ok(LocalExecOutcome {
                display_text: msg,
                speech_text: Some(format!("La batterie est à {cap} pourcent, {status_fr}.")),
                hide_hud_after: false,
            })
        }
        LocalAction::MemoryCpuStatus => {
            let (used_gb, total_gb, load1) = read_mem_and_load();
            Ok(LocalExecOutcome {
                display_text: format!(
                    "🧠 RAM : {used_gb:.1} / {total_gb:.1} Gio utilisés  ·  Charge CPU (1m) : {load1:.2}"
                ),
                speech_text: Some(format!(
                    "{used_gb:.1} gigaoctets de mémoire utilisés sur {total_gb:.0}, charge processeur {load1:.1}."
                )),
                hide_hud_after: false,
            })
        }
        LocalAction::DiskStatus => {
            let free_disk = read_root_disk_free().await;
            Ok(LocalExecOutcome {
                display_text: format!("💾 Disque principal : {free_disk}"),
                speech_text: Some(format!("Espace disque : {free_disk}.")),
                hide_hud_after: false,
            })
        }
        LocalAction::SystemSummary => {
            let (cap, bat_st) = read_battery_info();
            let (used_gb, total_gb, load1) = read_mem_and_load();
            let vol = read_sink_volume_pct().await.unwrap_or(0);
            let bri = read_brightness_pct().await.unwrap_or(100);
            let disp = format!(
                "⚡ État local instantané\n• Batterie : {cap} % ({bat_st})\n• Mémoire : {used_gb:.1} / {total_gb:.1} Gio  ·  Charge CPU : {load1:.2}\n• Audio : {vol} %  ·  Luminosité : {bri} %"
            );
            Ok(LocalExecOutcome {
                display_text: disp,
                speech_text: Some(format!(
                    "Batterie à {cap} pourcent {bat_st}, {used_gb:.1} gigas de RAM utilisés, charge CPU {load1:.1}."
                )),
                hide_hud_after: false,
            })
        }

        LocalAction::WifiStatus => {
            let out = Command::new("nmcli")
                .args(["-t", "-f", "ACTIVE,SSID", "dev", "wifi"])
                .output()
                .await?;
            let txt = String::from_utf8_lossy(&out.stdout);
            let ssid = txt
                .lines()
                .find_map(|l| l.strip_prefix("yes:").or_else(|| l.strip_prefix("oui:")))
                .filter(|s| !s.is_empty());
            match ssid {
                Some(net) => Ok(LocalExecOutcome {
                    display_text: format!("📶 Connecté au Wi-Fi « {net} »."),
                    speech_text: Some(format!("Connecté au réseau Wi-Fi {net}.")),
                    hide_hud_after: false,
                }),
                None => Ok(LocalExecOutcome {
                    display_text: "📶 Wi-Fi non connecté.".to_string(),
                    speech_text: Some("Le Wi-Fi n'est connecté à aucun réseau.".to_string()),
                    hide_hud_after: false,
                }),
            }
        }
        LocalAction::WifiSet(on) => {
            let _ = Command::new("nmcli")
                .args(["radio", "wifi", if on { "on" } else { "off" }])
                .status()
                .await;
            let msg = if on {
                "📶 Wi-Fi activé."
            } else {
                "📶 Wi-Fi désactivé."
            };
            Ok(LocalExecOutcome {
                display_text: msg.to_string(),
                speech_text: Some(msg.trim_start_matches("📶 ").to_string()),
                hide_hud_after: false,
            })
        }
        LocalAction::BluetoothSet(on) => {
            let _ = Command::new("bluetoothctl")
                .args(["power", if on { "on" } else { "off" }])
                .status()
                .await;
            let msg = if on {
                "🦷 Bluetooth activé."
            } else {
                "🦷 Bluetooth désactivé."
            };
            Ok(LocalExecOutcome {
                display_text: msg.to_string(),
                speech_text: Some(msg.trim_start_matches("🦷 ").to_string()),
                hide_hud_after: false,
            })
        }

        LocalAction::NightlightToggle => {
            spawn_detached("omarchy", &["toggle", "nightlight"]);
            Ok(LocalExecOutcome {
                display_text: "🌙 Lumière nocturne basculée.".to_string(),
                speech_text: Some("Lumière nocturne basculée.".to_string()),
                hide_hud_after: false,
            })
        }
        LocalAction::DoNotDisturbToggle => {
            spawn_detached("omarchy", &["toggle", "notification", "silencing"]);
            Ok(LocalExecOutcome {
                display_text: "🔕 Mode Ne pas déranger basculé.".to_string(),
                speech_text: Some("Mode ne pas déranger basculé.".to_string()),
                hide_hud_after: false,
            })
        }
        LocalAction::KeepAwakeToggle => {
            spawn_detached("omarchy", &["toggle", "idle"]);
            Ok(LocalExecOutcome {
                display_text: "☕ Mode maintien éveillé basculé.".to_string(),
                speech_text: Some("Mode veille basculé.".to_string()),
                hide_hud_after: false,
            })
        }
        LocalAction::BarToggle => {
            spawn_detached("omarchy", &["toggle", "bar"]);
            Ok(LocalExecOutcome {
                display_text: "🪟 Visibilité de la barre Omarchy basculée.".to_string(),
                speech_text: Some("Barre basculée.".to_string()),
                hide_hud_after: false,
            })
        }
        LocalAction::WallpaperNext => {
            spawn_detached("omarchy", &["theme", "bg", "next"]);
            Ok(LocalExecOutcome {
                display_text: "🖼️ Fond d'écran suivant appliqué.".to_string(),
                speech_text: Some("Fond d'écran changé.".to_string()),
                hide_hud_after: false,
            })
        }
        LocalAction::ThemeCurrent => {
            let out = Command::new("omarchy")
                .args(["theme", "current"])
                .output()
                .await?;
            let theme = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let name = if theme.is_empty() {
                "inconnu".to_string()
            } else {
                theme
            };
            Ok(LocalExecOutcome {
                display_text: format!("🎨 Thème Omarchy actif : {name}"),
                speech_text: Some(format!("Le thème actuel est {name}.")),
                hide_hud_after: false,
            })
        }
        LocalAction::ThemeSwitcher => {
            spawn_detached("omarchy", &["theme", "switcher"]);
            Ok(LocalExecOutcome {
                display_text: "🎨 Ouverture du sélecteur de thèmes Omarchy.".to_string(),
                speech_text: None,
                hide_hud_after: true,
            })
        }

        LocalAction::ScreenshotFullscreen => {
            spawn_detached("omarchy", &["capture", "screenshot", "fullscreen", "save"]);
            Ok(LocalExecOutcome {
                display_text: "📸 Capture plein écran enregistrée.".to_string(),
                speech_text: Some("Capture enregistrée.".to_string()),
                hide_hud_after: true,
            })
        }
        LocalAction::ScreenshotRegion => {
            spawn_detached("omarchy", &["capture", "screenshot", "region", "copy"]);
            Ok(LocalExecOutcome {
                display_text: "📸 Sélectionnez la zone à capturer.".to_string(),
                speech_text: None,
                hide_hud_after: true,
            })
        }
        LocalAction::OcrScreen => {
            spawn_detached("omarchy", &["capture", "text"]);
            Ok(LocalExecOutcome {
                display_text: "🔎 Sélectionnez le texte à extraire (OCR).".to_string(),
                speech_text: None,
                hide_hud_after: true,
            })
        }
        LocalAction::ScanQr => {
            spawn_detached("omarchy", &["capture", "qr"]);
            Ok(LocalExecOutcome {
                display_text: "📷 Sélectionnez le QR code à scanner.".to_string(),
                speech_text: None,
                hide_hud_after: true,
            })
        }

        LocalAction::ReminderSet { minutes, message } => {
            let mins_str = minutes.to_string();
            spawn_detached("omarchy", &["reminder", &mins_str, &message]);
            Ok(LocalExecOutcome {
                display_text: format!("⏰ Rappel programmé dans {minutes} min : « {message} »"),
                speech_text: Some(format!(
                    "C'est noté, je vous le rappellerai dans {minutes} minutes."
                )),
                hide_hud_after: false,
            })
        }
        LocalAction::ReminderShow => {
            let out = Command::new("omarchy")
                .args(["reminder", "show"])
                .output()
                .await?;
            let txt = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let disp = if txt.is_empty() {
                "⏰ Aucun rappel actif.".to_string()
            } else {
                format!("⏰ Rappels actifs :\n{txt}")
            };
            Ok(LocalExecOutcome {
                speech_text: Some(if txt.is_empty() {
                    "Vous n'avez aucun rappel actif.".to_string()
                } else {
                    "Voici vos rappels actifs à l'écran.".to_string()
                }),
                display_text: disp,
                hide_hud_after: false,
            })
        }
        LocalAction::ReminderClear => {
            let _ = Command::new("omarchy")
                .args(["reminder", "clear"])
                .status()
                .await;
            Ok(LocalExecOutcome {
                display_text: "⏰ Tous les rappels ont été effacés.".to_string(),
                speech_text: Some("Rappels effacés.".to_string()),
                hide_hud_after: false,
            })
        }

        LocalAction::WorkspaceGoto(ws) => {
            let ws_str = ws.to_string();
            let _ = Command::new("hyprctl")
                .args(["dispatch", "workspace", &ws_str])
                .stdout(Stdio::null())
                .status()
                .await;
            Ok(LocalExecOutcome {
                display_text: format!("🖥️ Passage sur l'espace de travail {ws}."),
                speech_text: None,
                hide_hud_after: true,
            })
        }
        LocalAction::WorkspaceNext => {
            let _ = Command::new("hyprctl")
                .args(["dispatch", "workspace", "e+1"])
                .stdout(Stdio::null())
                .status()
                .await;
            Ok(LocalExecOutcome {
                display_text: "🖥️ Espace de travail suivant.".to_string(),
                speech_text: None,
                hide_hud_after: true,
            })
        }
        LocalAction::WorkspacePrev => {
            let _ = Command::new("hyprctl")
                .args(["dispatch", "workspace", "e-1"])
                .stdout(Stdio::null())
                .status()
                .await;
            Ok(LocalExecOutcome {
                display_text: "🖥️ Espace de travail précédent.".to_string(),
                speech_text: None,
                hide_hud_after: true,
            })
        }
        LocalAction::WindowFullscreen => {
            let _ = Command::new("hyprctl")
                .args(["dispatch", "fullscreen", "0"])
                .stdout(Stdio::null())
                .status()
                .await;
            Ok(LocalExecOutcome {
                display_text: "🔲 Plein écran basculé.".to_string(),
                speech_text: None,
                hide_hud_after: true,
            })
        }
        LocalAction::WindowToggleFloat => {
            let _ = Command::new("hyprctl")
                .args(["dispatch", "togglefloating"])
                .stdout(Stdio::null())
                .status()
                .await;
            Ok(LocalExecOutcome {
                display_text: "🪟 Mode flottant basculé.".to_string(),
                speech_text: None,
                hide_hud_after: true,
            })
        }
        LocalAction::WindowClose => {
            let _ = Command::new("hyprctl")
                .args(["dispatch", "killactive"])
                .stdout(Stdio::null())
                .status()
                .await;
            Ok(LocalExecOutcome {
                display_text: "✖️ Fenêtre active fermée.".to_string(),
                speech_text: None,
                hide_hud_after: true,
            })
        }

        LocalAction::LaunchBrowser => {
            spawn_detached("omarchy", &["launch", "browser"]);
            Ok(launch_outcome("le navigateur"))
        }
        LocalAction::LaunchZen => {
            spawn_detached("gtk-launch", &["zen"]);
            Ok(launch_outcome("Zen Browser"))
        }
        LocalAction::LaunchFirefox => {
            spawn_detached("gtk-launch", &["firefox"]);
            Ok(launch_outcome("Firefox"))
        }
        LocalAction::LaunchChromium => {
            spawn_detached("gtk-launch", &["chromium"]);
            Ok(launch_outcome("Chromium"))
        }
        LocalAction::LaunchTerminal => {
            spawn_detached("omarchy", &["launch", "terminal"]);
            Ok(launch_outcome("un terminal"))
        }
        LocalAction::LaunchFiles => {
            spawn_detached("omarchy", &["launch", "nautilus"]);
            Ok(launch_outcome("le gestionnaire de fichiers"))
        }
        LocalAction::LaunchCode => {
            spawn_detached("gtk-launch", &["com.microsoft.VSCode"]);
            Ok(launch_outcome("VS Code"))
        }
        LocalAction::LaunchObsidian => {
            spawn_detached("gtk-launch", &["obsidian"]);
            Ok(launch_outcome("Obsidian"))
        }
        LocalAction::LaunchDiscord => {
            spawn_detached("gtk-launch", &["Discord"]);
            Ok(launch_outcome("Discord"))
        }
        LocalAction::LaunchSpotify => {
            spawn_detached("omarchy", &["launch", "spotify"]);
            Ok(launch_outcome("Spotify"))
        }
        LocalAction::LaunchSignal => {
            spawn_detached("omarchy", &["launch", "signal"]);
            Ok(launch_outcome("Signal"))
        }
        LocalAction::LaunchAntigravity => {
            spawn_detached("gtk-launch", &["antigravity"]);
            Ok(launch_outcome("Antigravity"))
        }
        LocalAction::LaunchBtop => {
            spawn_detached("gtk-launch", &["btop"]);
            Ok(launch_outcome("btop"))
        }
        LocalAction::LaunchObs => {
            spawn_detached("gtk-launch", &["com.obsproject.Studio"]);
            Ok(launch_outcome("OBS Studio"))
        }
        LocalAction::LaunchDeezer => {
            spawn_detached("gtk-launch", &["Deezer"]);
            Ok(launch_outcome("Deezer"))
        }
        LocalAction::LaunchDesktopApp {
            desktop_id,
            display_name,
        } => {
            spawn_detached("gtk-launch", &[&desktop_id]);
            Ok(launch_outcome(&display_name))
        }

        LocalAction::NetworkIpStatus => {
            let out = Command::new("sh")
                .args([
                    "-c",
                    "ip -4 -o addr show scope global 2>/dev/null | awk '{print $2 \": \" $4}' | head -n 4",
                ])
                .output()
                .await?;
            let lines = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let display = if lines.is_empty() {
                "🌐 Aucune adresse IPv4 active détectée.".to_string()
            } else {
                format!("🌐 Adresses IP actives :\n{lines}")
            };
            Ok(LocalExecOutcome {
                display_text: display,
                speech_text: Some(if lines.is_empty() {
                    "Aucune adresse IP active détectée.".to_string()
                } else {
                    "Voici vos adresses IP locales.".to_string()
                }),
                hide_hud_after: false,
            })
        }
        LocalAction::UptimeStatus => {
            let up = Command::new("uptime").arg("-p").output().await?;
            let kern = Command::new("uname").arg("-r").output().await?;
            let up_s = String::from_utf8_lossy(&up.stdout).trim().to_string();
            let kern_s = String::from_utf8_lossy(&kern.stdout).trim().to_string();
            Ok(LocalExecOutcome {
                display_text: format!("⏱️ {up_s}\n🐧 Noyau Linux {kern_s}"),
                speech_text: Some(format!("Système actif : {up_s}.")),
                hide_hud_after: false,
            })
        }
        LocalAction::TopProcesses => {
            let out = Command::new("sh")
                .args([
                    "-c",
                    "ps -eo comm,%cpu,%mem --sort=-%cpu --no-headers 2>/dev/null | head -n 5 | awk '{printf \"• %-16s CPU %4s%% · RAM %4s%%\\n\", $1, $2, $3}'",
                ])
                .output()
                .await?;
            let body = String::from_utf8_lossy(&out.stdout).trim().to_string();
            Ok(LocalExecOutcome {
                display_text: format!("📊 Top processus (CPU) :\n{body}"),
                speech_text: Some("Voici les cinq processus les plus gourmands.".to_string()),
                hide_hud_after: false,
            })
        }
        LocalAction::PingTest => {
            let out = Command::new("ping")
                .args(["-c", "1", "-W", "2", "1.1.1.1"])
                .output()
                .await?;
            let stdout = String::from_utf8_lossy(&out.stdout);
            if out.status.success() {
                let rtt = stdout
                    .split("time=")
                    .nth(1)
                    .and_then(|s| s.split_whitespace().next())
                    .unwrap_or("ok");
                Ok(LocalExecOutcome {
                    display_text: format!("🟢 Connexion Internet active (ping 1.1.1.1 : {rtt} ms)."),
                    speech_text: Some(format!("Connexion active, latence {rtt} millisecondes.")),
                    hide_hud_after: false,
                })
            } else {
                Ok(LocalExecOutcome {
                    display_text: "🔴 Aucune réponse de 1.1.1.1 (hors ligne ou réseau lent).".to_string(),
                    speech_text: Some("Connexion Internet indisponible.".to_string()),
                    hide_hud_after: false,
                })
            }
        }
        LocalAction::ClipboardShow => {
            let out = Command::new("wl-paste")
                .args(["--no-newline", "--type", "text"])
                .output()
                .await?;
            let txt = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let preview: String = txt.chars().take(240).collect();
            Ok(LocalExecOutcome {
                display_text: if preview.is_empty() {
                    "📋 Le presse-papiers texte est vide.".to_string()
                } else {
                    format!("📋 Presse-papiers :\n{preview}")
                },
                speech_text: None,
                hide_hud_after: false,
            })
        }
        LocalAction::EmptyTrash => {
            let status = Command::new("gio").args(["trash", "--empty"]).status().await;
            let ok = status.map(|s| s.success()).unwrap_or(false);
            Ok(LocalExecOutcome {
                display_text: if ok {
                    "🗑️ Corbeille vidée.".to_string()
                } else {
                    "⚠️ Impossible de vider la corbeille (gio manquant).".to_string()
                },
                speech_text: Some(if ok {
                    "Corbeille vidée.".to_string()
                } else {
                    "Impossible de vider la corbeille.".to_string()
                }),
                hide_hud_after: false,
            })
        }
        LocalAction::OpenFolder(subdir) => {
            let base = dirs::home_dir().unwrap_or_else(|| std::path::PathBuf::from("/tmp"));
            let target = if subdir.is_empty() {
                base
            } else {
                base.join(&subdir)
            };
            let path_str = target.to_string_lossy().to_string();
            spawn_detached("xdg-open", &[&path_str]);
            let label = if subdir.is_empty() { "dossier personnel" } else { &subdir };
            Ok(LocalExecOutcome {
                display_text: format!("📁 Ouverture de {label}."),
                speech_text: Some(format!("J'ouvre {label}.")),
                hide_hud_after: true,
            })
        }
        LocalAction::SystemUpdate => {
            spawn_detached("omarchy", &["launch", "terminal", "-e", "omarchy-update"]);
            Ok(LocalExecOutcome {
                display_text: "⬆️ Mise à jour système lancée dans un terminal.".to_string(),
                speech_text: Some("Je lance la mise à jour du système.".to_string()),
                hide_hud_after: true,
            })
        }
        LocalAction::SuspendSystem => {
            spawn_detached("systemctl", &["suspend"]);
            Ok(LocalExecOutcome {
                display_text: "💤 Mise en veille…".to_string(),
                speech_text: None,
                hide_hud_after: true,
            })
        }
        LocalAction::RebootSystem => {
            spawn_detached("systemctl", &["reboot"]);
            Ok(LocalExecOutcome {
                display_text: "🔄 Redémarrage du système…".to_string(),
                speech_text: None,
                hide_hud_after: true,
            })
        }
        LocalAction::PoweroffSystem => {
            spawn_detached("systemctl", &["poweroff"]);
            Ok(LocalExecOutcome {
                display_text: "⏻ Extinction du système…".to_string(),
                speech_text: None,
                hide_hud_after: true,
            })
        }

        LocalAction::LockScreen => {
            spawn_detached("omarchy", &["system", "lock"]);
            Ok(LocalExecOutcome {
                display_text: "🔒 Écran verrouillé.".to_string(),
                speech_text: None,
                hide_hud_after: true,
            })
        }
    }
}

fn launch_outcome(app_name: &str) -> LocalExecOutcome {
    LocalExecOutcome {
        display_text: format!("🚀 Ouverture de {app_name}."),
        speech_text: Some(format!("J'ouvre {app_name}.")),
        hide_hud_after: true,
    }
}

fn spawn_detached(prog: &str, args: &[&str]) {
    let _ = std::process::Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Scans standard XDG `.desktop` directories to launch any installed application without AI.
pub fn find_installed_desktop_app(query: &str) -> Option<(String, String)> {
    let q = query.trim().to_lowercase();
    if q.len() < 2 {
        return None;
    }

    let mut dirs_to_scan = Vec::new();
    if let Some(data_local) = dirs::data_local_dir() {
        dirs_to_scan.push(data_local.join("applications"));
    }
    dirs_to_scan.push(std::path::PathBuf::from("/usr/share/applications"));

    let mut best: Option<(u8, String, String)> = None; // (score: lower is better, desktop_id, display_name)

    for dir in dirs_to_scan {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };

            let mut in_desktop_entry = false;
            let mut name = String::new();
            let mut generic = String::new();
            let mut no_display = false;
            for line in content.lines() {
                let l = line.trim();
                if l.starts_with('[') {
                    in_desktop_entry = l == "[Desktop Entry]";
                    continue;
                }
                if !in_desktop_entry {
                    continue;
                }
                if let Some(v) = l.strip_prefix("Name=") && name.is_empty() {
                    name = v.trim().to_string();
                } else if let Some(v) = l.strip_prefix("GenericName=") && generic.is_empty() {
                    generic = v.trim().to_string();
                } else if l.eq_ignore_ascii_case("NoDisplay=true") || l.eq_ignore_ascii_case("Hidden=true") {
                    no_display = true;
                }
            }
            if no_display || name.is_empty() {
                continue;
            }

            let name_l = name.to_lowercase();
            let stem_l = stem.to_lowercase();
            let generic_l = generic.to_lowercase();

            let score = if name_l == q || stem_l == q {
                0
            } else if name_l.starts_with(&q) || stem_l.ends_with(&format!(".{q}")) {
                1
            } else if name_l.contains(&q) || stem_l.contains(&q) {
                2
            } else if !generic_l.is_empty() && generic_l.contains(&q) {
                3
            } else {
                continue;
            };

            if best.as_ref().map(|b| score < b.0).unwrap_or(true) {
                best = Some((score, stem.to_string(), name));
                if score == 0 {
                    break;
                }
            }
        }
    }

    best.map(|(_, id, name)| (id, name))
}

async fn read_sink_volume_pct() -> Option<u32> {
    let out = Command::new("wpctl")
        .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
        .output()
        .await
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    // Example: "Volume: 0.35"
    let num_str = s.split_whitespace().nth(1)?;
    let v: f32 = num_str.parse().ok()?;
    Some((v * 100.0).round() as u32)
}

async fn read_brightness_pct() -> Option<u32> {
    let cur_out = Command::new("brightnessctl").arg("get").output().await.ok()?;
    let max_out = Command::new("brightnessctl").arg("max").output().await.ok()?;
    let cur: f64 = String::from_utf8_lossy(&cur_out.stdout).trim().parse().ok()?;
    let max: f64 = String::from_utf8_lossy(&max_out.stdout).trim().parse().ok()?;
    if max <= 0.0 {
        return None;
    }
    Some(((cur / max) * 100.0).round() as u32)
}

async fn read_current_track() -> Option<String> {
    let out = Command::new("playerctl")
        .args(["metadata", "--format", "{{artist}} — {{title}}"])
        .output()
        .await
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().trim_matches('—').trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn read_battery_info() -> (u32, &'static str) {
    if let Ok(entries) = fs::read_dir("/sys/class/power_supply") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str.starts_with("BAT") {
                let base = entry.path();
                if let Ok(cap_raw) = fs::read_to_string(base.join("capacity"))
                    && let Ok(cap) = cap_raw.trim().parse::<u32>()
                {
                    let raw_st = fs::read_to_string(base.join("status")).unwrap_or_default();
                    let st_fr = match raw_st.trim() {
                        "Charging" => "en charge",
                        "Discharging" => "sur batterie",
                        "Full" | "Not charging" => "branchée / pleine",
                        _ => "secteur",
                    };
                    return (cap, st_fr);
                }
            }
        }
    }
    (100, "alimentation secteur")
}

fn read_mem_and_load() -> (f64, f64, f64) {
    let mut mem_total_kb = 0_u64;
    let mut mem_avail_kb = 0_u64;
    if let Ok(meminfo) = fs::read_to_string("/proc/meminfo") {
        for line in meminfo.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                mem_total_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                mem_avail_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
            }
        }
    }
    let total_gb = (mem_total_kb as f64) / 1_048_576.0;
    let used_gb = (mem_total_kb.saturating_sub(mem_avail_kb) as f64) / 1_048_576.0;

    let load1 = fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
        .unwrap_or(0.0);

    (used_gb, total_gb, load1)
}

async fn read_root_disk_free() -> String {
    if let Ok(out) = Command::new("df")
        .args(["-h", "--output=avail,pcent", "/"])
        .output()
        .await
    {
        let txt = String::from_utf8_lossy(&out.stdout);
        if let Some(line) = txt.lines().nth(1) {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                return format!("{} libres ({} occupés)", parts[0], parts[1]);
            }
        }
    }
    "indisponible".to_string()
}

fn local_datetime_parts() -> (u32, u32, &'static str, u32, &'static str, i32) {
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);

        let wdays = [
            "dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi",
        ];
        let months = [
            "janvier",
            "février",
            "mars",
            "avril",
            "mai",
            "juin",
            "juillet",
            "août",
            "septembre",
            "octobre",
            "novembre",
            "décembre",
        ];
        let wday = wdays.get(tm.tm_wday as usize).copied().unwrap_or("jour");
        let month = months.get(tm.tm_mon as usize).copied().unwrap_or("mois");
        (
            tm.tm_hour as u32,
            tm.tm_min as u32,
            wday,
            tm.tm_mday as u32,
            month,
            tm.tm_year + 1900,
        )
    }
}

fn looks_like_ai_query(lower: &str) -> bool {
    const AI_KEYWORDS: &[&str] = &[
        "explique",
        "pourquoi",
        "comment ",
        "écris",
        "rédige",
        "résume",
        "traduis",
        "analyse",
        "compare",
        "corrige",
        "modifie",
        "édite",
        "crée un",
        "crée une",
        "code ",
        "script",
        "programme",
        "fonction",
        "cargo",
        "rust",
        "python",
        "git ",
        "commit",
        "cherche sur",
        "recherche sur",
        "trouve sur",
        "qui est ",
        "qu'est-ce qu'un",
        "qu'est-ce qu'une",
        "raconte",
        "idée",
    ];
    contains_any(lower, AI_KEYWORDS)
}

fn normalize_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_polite_affixes(s: &str) -> String {
    let mut cur = s
        .trim_matches(|c: char| matches!(c, '.' | '?' | '!' | ',' | ';' | ':' | '«' | '»' | '"'))
        .trim();

    let prefixes = [
        "aura ",
        "dis aura ",
        "hé aura ",
        "hey aura ",
        "s'il te plaît ",
        "est-ce que tu peux ",
        "est-ce que tu pourrais ",
        "peux-tu ",
        "pourrais-tu ",
        "tu peux ",
        "veuillez ",
        "merci de ",
    ];
    for p in prefixes {
        if let Some(rest) = cur.strip_prefix(p) {
            cur = rest.trim();
        }
    }

    let suffixes = [" s'il te plaît", " stp", " merci", " maintenant"];
    for suf in suffixes {
        if let Some(rest) = cur.strip_suffix(suf) {
            cur = rest.trim();
        }
    }

    cur.trim_matches(|c: char| matches!(c, '.' | '?' | '!' | ','))
        .trim()
        .to_string()
}

fn try_parse_reminder(lower: &str, original: &str) -> Option<LocalAction> {
    // e.g. "rappelle-moi dans 15 minutes d'appeler Paul" / "mets un minuteur de 10 minutes"
    if !contains_any(lower, &["rappelle-moi", "mets un rappel", "minuteur de", "minuteur dans"]) {
        return None;
    }
    let minutes = extract_duration_minutes(lower)?;
    if minutes == 0 || minutes > 1440 {
        return None;
    }

    // Extract message after "minutes de / d' / pour / :"
    let mut msg = "Rappel Aura".to_string();
    for sep in [" minutes de ", " minutes d'", " minute de ", " minute d'", " minutes pour ", " : "] {
        if let Some(idx) = lower.find(sep) {
            let after_byte = idx + sep.len();
            if after_byte < original.len()
                && let Some(sub) = original.get(after_byte..)
            {
                let clean_m = sub.trim().trim_end_matches('.').trim();
                if !clean_m.is_empty() {
                    msg = clean_m.to_string();
                    break;
                }
            }
        }
    }
    Some(LocalAction::ReminderSet {
        minutes,
        message: msg,
    })
}

fn extract_duration_minutes(lower: &str) -> Option<u32> {
    if lower.contains("une demi-heure") || lower.contains("demi heure") {
        return Some(30);
    }
    if lower.contains("une heure") {
        return Some(60);
    }
    let num = extract_french_number(lower)?;
    if lower.contains("heure") {
        Some(num * 60)
    } else {
        Some(num)
    }
}

fn try_parse_calculation(cleaned: &str) -> Option<LocalAction> {
    let mut expr = cleaned;
    for p in [
        "combien font ",
        "combien fait ",
        "calcule ",
        "calculer ",
        "quel est le résultat de ",
    ] {
        if let Some(rest) = expr.strip_prefix(p) {
            expr = rest.trim();
        }
    }

    // Percentage: "15% de 240" or "15 pourcent de 240"
    let pct_norm = expr.replace("pour cent", "%").replace("pourcent", "%");
    if let Some((left, right)) = pct_norm.split_once("% de ")
        && let (Ok(p), Ok(base)) = (
            left.trim().replace(',', ".").parse::<f64>(),
            right.trim().replace(',', ".").parse::<f64>(),
        )
    {
        return Some(LocalAction::Calculate {
            expr_label: format!("{p}% de {base}"),
            result: (p / 100.0) * base,
        });
    }

    let op_norm = expr
        .replace("multiplié par", "*")
        .replace("fois", "*")
        .replace(" x ", " * ")
        .replace("divisé par", "/")
        .replace("sur", "/")
        .replace("plus", "+")
        .replace("moins", "-")
        .replace(',', ".");

    for (op_char, sym) in [('*', "×"), ('/', "÷"), ('+', "+"), ('-', "−")] {
        if let Some((a_str, b_str)) = op_norm.split_once(op_char) {
            let a_t = a_str.trim();
            let b_t = b_str.trim();
            if let (Ok(a), Ok(b)) = (a_t.parse::<f64>(), b_t.parse::<f64>()) {
                if op_char == '/' && b.abs() < 1e-12 {
                    return None;
                }
                let res = match op_char {
                    '*' => a * b,
                    '/' => a / b,
                    '+' => a + b,
                    '-' => a - b,
                    _ => unreachable!(),
                };
                return Some(LocalAction::Calculate {
                    expr_label: format!("{a_t} {sym} {b_t}"),
                    result: res,
                });
            }
        }
    }
    None
}

pub fn extract_french_number(s: &str) -> Option<u32> {
    // 1. Direct digits ("45%", "dans 15 minutes", "bureau 3")
    let mut digit_buf = String::new();
    for ch in s.chars() {
        if ch.is_ascii_digit() {
            digit_buf.push(ch);
        } else if !digit_buf.is_empty() {
            break;
        }
    }
    if let Ok(n) = digit_buf.parse::<u32>() {
        return Some(n);
    }

    // 2. Common spoken French numbers (longest phrases first!)
    const SPOKEN: &[(&str, u32)] = &[
        ("quatre-vingt-quinze", 95),
        ("quatre-vingt-dix", 90),
        ("quatre-vingt-cinq", 85),
        ("quatre-vingts", 80),
        ("quatre-vingt", 80),
        ("soixante-quinze", 75),
        ("soixante-dix", 70),
        ("soixante-cinq", 65),
        ("soixante", 60),
        ("cinquante-cinq", 55),
        ("cinquante", 50),
        ("quarante-cinq", 45),
        ("quarante", 40),
        ("trente-cinq", 35),
        ("trente", 30),
        ("vingt-cinq", 25),
        ("vingt", 20),
        ("quinze", 15),
        ("quatorze", 14),
        ("treize", 13),
        ("douze", 12),
        ("onze", 11),
        ("cent", 100),
        ("dix", 10),
        ("neuf", 9),
        ("huit", 8),
        ("sept", 7),
        ("six", 6),
        ("cinq", 5),
        ("quatre", 4),
        ("trois", 3),
        ("deux", 2),
        ("zéro", 0),
    ];
    for &(word, val) in SPOKEN {
        if contains_word(s, word) {
            return Some(val);
        }
    }
    if contains_word(s, "un") || contains_word(s, "une") {
        return Some(1);
    }
    None
}

fn contains_word(haystack: &str, word: &str) -> bool {
    let mut from = 0;
    while let Some(pos) = haystack[from..].find(word) {
        let start = from + pos;
        let end = start + word.len();
        let left_ok = start == 0
            || !haystack[..start]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphabetic());
        let right_ok = end == haystack.len()
            || !haystack[end..]
                .chars()
                .next()
                .is_some_and(|c| c.is_alphabetic());
        if left_ok && right_ok {
            return true;
        }
        from = end;
    }
    false
}

fn matches_any(s: &str, candidates: &[&str]) -> bool {
    candidates.contains(&s)
}

fn contains_any(s: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| s.contains(n))
}

fn starts_with_any(s: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|p| s.starts_with(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_local_basic_commands_without_ai() {
        assert_eq!(try_match_intent("Quelle heure est-il ?"), Some(LocalAction::TimeNow));
        assert_eq!(try_match_intent("Quel jour sommes-nous ?"), Some(LocalAction::DateToday));
        assert_eq!(try_match_intent("Monte le son s'il te plaît"), Some(LocalAction::VolumeUp));
        assert_eq!(
            try_match_intent("Mets le volume à cinquante pour cent"),
            Some(LocalAction::VolumeSet(50))
        );
        assert_eq!(try_match_intent("Coupe le micro"), Some(LocalAction::MicMuteSet(true)));
        assert_eq!(
            try_match_intent("Luminosité à 80 %"),
            Some(LocalAction::BrightnessSet(80))
        );
        assert_eq!(try_match_intent("Mets sur pause"), Some(LocalAction::MediaPause));
        assert_eq!(try_match_intent("Morceau suivant"), Some(LocalAction::MediaNext));
        assert_eq!(try_match_intent("Niveau de batterie"), Some(LocalAction::BatteryStatus));
        assert_eq!(try_match_intent("État du système"), Some(LocalAction::SystemSummary));
        assert_eq!(try_match_intent("Active le mode nuit"), Some(LocalAction::NightlightToggle));
        assert_eq!(
            try_match_intent("Change le fond d'écran"),
            Some(LocalAction::WallpaperNext)
        );
        assert_eq!(
            try_match_intent("Prends une capture d'écran"),
            Some(LocalAction::ScreenshotFullscreen)
        );
        assert_eq!(
            try_match_intent("Rappelle-moi dans quinze minutes d'appeler Paul"),
            Some(LocalAction::ReminderSet {
                minutes: 15,
                message: "appeler Paul".to_string()
            })
        );
        assert_eq!(
            try_match_intent("Passe sur le bureau 3"),
            Some(LocalAction::WorkspaceGoto(3))
        );
        assert_eq!(try_match_intent("Ouvre Zen"), Some(LocalAction::LaunchZen));
        assert_eq!(try_match_intent("Ouvre un terminal"), Some(LocalAction::LaunchTerminal));
        assert_eq!(try_match_intent("Ouvre btop"), Some(LocalAction::LaunchBtop));
        assert_eq!(try_match_intent("Ouvre OBS"), Some(LocalAction::LaunchObs));
        assert_eq!(
            try_match_intent("Ouvre les téléchargements"),
            Some(LocalAction::OpenFolder("Downloads".to_string()))
        );
        assert_eq!(
            try_match_intent("Quelle est mon adresse ip ?"),
            Some(LocalAction::NetworkIpStatus)
        );
        assert_eq!(try_match_intent("uptime"), Some(LocalAction::UptimeStatus));
        assert_eq!(
            try_match_intent("Quels sont les processus les plus gourmands ?"),
            Some(LocalAction::TopProcesses)
        );
        assert_eq!(try_match_intent("Ping"), Some(LocalAction::PingTest));
        assert_eq!(
            try_match_intent("Mets le pc en veille"),
            Some(LocalAction::SuspendSystem)
        );
        assert_eq!(
            try_match_intent("Combien font 24 fois 15 ?"),
            Some(LocalAction::Calculate {
                expr_label: "24 × 15".to_string(),
                result: 360.0
            })
        );
    }

    #[test]
    fn escalates_complex_and_coding_queries_to_gemini_4() {
        assert_eq!(
            try_match_intent("Explique-moi comment fonctionne le volume dans PipeWire"),
            None
        );
        assert_eq!(
            try_match_intent("Écris un script Python qui affiche la date et la batterie"),
            None
        );
        assert_eq!(
            try_match_intent("Corrige l'erreur de compilation dans mon fichier Cargo.toml"),
            None
        );
        assert_eq!(
            try_match_intent("Fais une recherche sur internet sur les nouveautés de Wayland"),
            None
        );
        assert_eq!(try_match_intent("Quelle est la capitale du Japon ?"), None);
    }
}
