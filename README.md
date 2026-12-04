# Aura — Assistant Siri AI & Agent autonome pour Omarchy (Hyprland / Wayland)

Assistant vocal et écrit ultra-léger compilé en **Rust natif** pour **Omarchy / Arch Linux (Hyprland)**, inspiré de **Siri / Apple Intelligence** :
- **Sphère Siri 3D réactive à la voix** intégrée directement dans le notch **`omarchy-dynamic-island`** (avec **contour RGB plein écran** *click-through* réactif à la voix et bulle de réponse flottante sous le notch).
- **Texte dicté / écrit sans cadre** apparaissant directement sous la sphère, plus un **onglet dédié `✦ Aura`** dans le notch (réglages, switch `Bulle dessous / Dans le notch`, et pannel sans IA **Apps & Linux**).
- **Mode autonome (GTK4)** conservé automatiquement si `omarchy-dynamic-island` n'est pas installé.

Aura fonctionne en **deux niveaux** :
1. **Niveau 1 — Actions locales instantanées (`< 10 ms`, 0 appel IA, 100 % hors-ligne)** :
   - Audio, micro, luminosité, média MPRIS, heure/date, calculs, batterie/RAM/CPU/disque, IP, uptime, top processus, ping, presse-papiers, corbeille, Wi-Fi/Bluetooth, captures/OCR, rappels, espaces de travail Hyprland.
   - **Lanceur dynamique d'applications** : scanne automatiquement `/usr/share/applications` et `~/.local/share/applications` (*« Ouvre Zen / OBS / btop / Discord / … »*) sans appeler l'IA.
2. **Niveau 2 — Agent autonome Gemini 4 Hydrogen (mode Turbo via clé API)** :
   - Appels directs en streaming SSE via **clé API Gemini** (`gemini-4-hydrogen` par défaut, avec repli automatique anti-503 vers `gemini-3.5-flash-lite` / `gemini-3.8-flash` ou endpoint compatible OpenAI).
   - **Outils d'agent autonomes natifs** (Function Calling) : `run_command` (bash), `read_file`, `write_file`, `edit_file`, `list_dir`, `search_files`, `open_url_or_app`, `web_fetch`.

---

## Installation rapide sur un nouvel ordinateur (1 commande)

### Prérequis
- Arch Linux / **Omarchy** avec **Hyprland** et **PipeWire**
- Toolchain Rust (`cargo` / `rustup`)
- Une **clé API Gemini** (Google AI Studio) pour le niveau 2 IA

### Installer
```bash
git clone https://github.com/THEvenger69/aura.git
cd aura
./install.sh
```

Le script `./install.sh` :
1. Installe les dépendances système manquantes (`gtk4`, `gtk4-layer-shell`, `pipewire`, `wireplumber`, `brightnessctl`, `playerctl`, `ffmpeg`, `cmake`, `base-devel`, `curl`, `python`).
2. Télécharge automatiquement les modèles vocaux locaux dans `~/.local/share/aura/` (**`Sherpa-ONNX`**, **`Silero VAD`**, **`NVIDIA Parakeet TDT 0.6B v3 int8`** pour le STT français/multilingue haute précision, et **`Piper FR siwis-medium`** pour le TTS).
3. Compile le binaire natif (`cargo build --release`) et l'installe dans `~/.local/bin/aura`.
4. Ajoute automatiquement les raccourcis clavier et règles `layer-shell` dans `~/.config/hypr/` (avec sauvegarde préalable).
5. Intègre automatiquement Aura dans `~/.config/omarchy/plugins/omarchy-dynamic-island` (si présent) via `integrations/omarchy-dynamic-island/apply_island_patch.py`.
6. Recharge Hyprland / `omarchy-shell` et démarre le démon `aura`.

### Configurer votre clé API sur le nouvel ordinateur
Choisissez **une** des trois options (aucune clé n'est stockée dans le dépôt) :
```bash
# Option 1 : fichier dédié (recommandé)
mkdir -p ~/.config/aura && echo "VOTRE_CLE_API_GEMINI" > ~/.config/aura/api_key && chmod 600 ~/.config/aura/api_key

# Option 2 : variable d'environnement
export GEMINI_API_KEY="VOTRE_CLE_API_GEMINI"

# Option 3 : dans ~/.config/aura/config.toml ([api] -> api_key = "...")
```

---

## Interface & Raccourcis

| Raccourci | Action |
| :--- | :--- |
| **`« Hey Aura »` / `« Hey ora »` / `« Dis Aura »`** | Déclenchement **mains-libres** par mot-clé (local, activable dans l'onglet `✦ Aura`) |
| `SUPER + Z` | Ouvrir Aura en **mode vocal / hybride** (ou valider immédiatement la phrase en cours) |
| `SUPER + ALT + A` | Ouvrir Aura directement en **mode écrit** |
| `Entrée` | Envoyer la demande |
| `Échap` | Couper la voix / génération (1ᵉʳ appui) ou fermer l'assistant |

Dans l'onglet **`✦ Aura`** du notch :
- Boutons rapides **Parler** / **Écrire**
- Réglages : modèle (`G4 · Hydrogen`, `G4 · Neon`, `G3.5 · Lite`), voix TTS, détection `Hey Aura`, nouveau fil
- Switch d'affichage des réponses : **`Bulle dessous`** ⇄ **`Dans le notch`**
- Pannel sans IA : onglets **`Apps`** et **`Linux & Système`**

---

## Désinstallation

```bash
./uninstall.sh
```

## Licence

[MIT](LICENSE)
