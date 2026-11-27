# Aura — Assistant Siri / Apple Intelligence pour Omarchy (Hyprland / Wayland)

Assistant vocal et écrit ultra-léger compilé en **Rust natif** pour **Omarchy / Arch Linux (Hyprland)**, inspiré de **Siri / Apple Intelligence** (pilule en verre dépoli avec orbe liquide et contour RGB réactif à la voix + halo RGB plein écran *click-through*).

Aura fonctionne en **deux niveaux** :
1. **Niveau 1 — Actions locales instantanées (`< 10 ms`, 0 appel IA, 100 % hors-ligne)** : audio, luminosité, média, heure/date, calculs, batterie/RAM/CPU, Wi-Fi/Bluetooth, modes Omarchy, captures/OCR, rappels, espaces de travail Hyprland et lanceur d'applications.
2. **Niveau 2 — Escalade automatique vers Gemini 4 Hydrogen via Antigravity (`agy`)** : uniquement si votre demande ne fait pas partie des fonctionnalités locales (questions ouvertes, code, édition de fichiers, recherche web, commandes complexes).

---

## Installation rapide (1 commande)

### Prérequis
- Arch Linux / **Omarchy** avec **Hyprland** et **PipeWire**
- Toolchain Rust (`cargo`)
- Optionnel (pour le niveau 2 IA) : **Antigravity CLI (`agy`)** authentifié

### Installer sur un nouvel ordinateur
```bash
git clone https://github.com/THEvenger69/aura.git
cd aura
./install.sh
```

Le script `./install.sh` :
1. Installe les dépendances système manquantes (`gtk4`, `gtk4-layer-shell`, `pipewire`, `brightnessctl`, `playerctl`, `ffmpeg`, `cmake`).
2. Télécharge automatiquement les modèles vocaux locaux dans `~/.local/share/aura/` (**`Sherpa-ONNX`**, **`Silero VAD`**, **`NVIDIA Parakeet TDT 0.6B v3 int8`** pour le STT français/multilingue haute précision, et **`Piper FR siwis-medium`** pour le TTS).
3. Compile le binaire natif (`cargo build --release`) et l'installe dans `~/.local/bin/aura`.
4. Ajoute automatiquement les raccourcis clavier et règles `layer-shell` dans `~/.config/hypr/` (avec sauvegarde automatique préalable) et démarre le démon.

---

## Interface & Raccourcis

| Raccourci | Action |
| :--- | :--- |
| **`« Hey Aura »` / `« Dis Aura »`** | Déclenchement **mains-libres** par mot-clé (local, 1 thread CPU, activable dans `⋯`) |
| `SUPER + Z` | Ouvrir Aura en **mode vocal / hybride** (ou valider immédiatement la phrase en cours) |
| `SUPER + ALT + A` | Ouvrir Aura directement en **mode écrit** |
| `Entrée` | Envoyer la demande |
| `Échap` | Couper la voix / génération (1ᵉʳ appui) ou fermer l'assistant |
| `Ctrl + N` | Démarrer un nouveau fil de conversation |

Dans la pilule Siri :
- **`⚡`** : déplie le tiroir des 20 actions locales rapides en 1 clic (0 appel IA).
- **`⋯`** : ouvre le menu discret (répertoire actif, niveau `Gemini 4 Hydrogen Low/Med/High`, activation de la voix, nouveau fil).

---

## Exemples de commandes locales (0 appel IA)

- **Audio & Micro** : *« Monte le son »*, *« Mets le volume à 40 % »*, *« Coupe le son »*, *« Coupe le micro »*
- **Écran** : *« Baisse la luminosité »*, *« Luminosité à 80 % »*
- **Média** : *« Mets sur pause »*, *« Morceau suivant »*, *« Qu'est-ce qui joue ? »*
- **Heure, Date & Calculs** : *« Quelle heure est-il ? »*, *« Quel jour sommes-nous ? »*, *« Combien font 24 fois 15 ? »*, *« 15 % de 240 »*
- **Système & Réseau** : *« Niveau de batterie »*, *« État du système »*, *« Active le Wi-Fi »*, *« Coupe le Bluetooth »*
- **Omarchy & Hyprland** : *« Active le mode nuit »*, *« Mode ne pas déranger »*, *« Change le fond d'écran »*, *« Prends une capture d'écran »*, *« Extrais le texte à l'écran »*, *« Rappelle-moi dans 15 minutes d'appeler Paul »*, *« Passe sur le bureau 3 »*, *« Ouvre le navigateur / un terminal / les fichiers »*, *« Verrouille l'écran »*

---

## Configuration

Fichier généré automatiquement dans `~/.config/aura/config.toml` au premier lancement (aucune donnée privée stockée dans le dépôt) :
- `model` : `"gemini-4-hydrogen-low"` (`medium`, `high`, `xhigh`)
- `warm_ttl_secs` : `1800` (libération complète de la mémoire après inactivité)
- `vad_silence_ms` : `1150`
- `stt.provider` : `"parakeet"` (local hors-ligne) ou `"cloud"` (Groq / OpenAI Whisper via variable d'environnement `GROQ_API_KEY`)
- `tts.enabled` : `true` (`"piper"` local ONNX)

## Désinstallation

```bash
./uninstall.sh
```

## Licence

[MIT](LICENSE)
