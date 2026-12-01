#!/usr/bin/env bash
# Portable one-command installer for Aura (Omarchy / Arch Linux + Hyprland)
set -euo pipefail

REPO_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="${HOME}/.local/bin"

echo "============================================================"
echo "  Installation d'Aura — Assistant Siri AI pour Hyprland"
echo "============================================================"

# 1. System packages (Arch / Omarchy)
if command -v pacman >/dev/null 2>&1; then
  REQUIRED_PKGS=(gtk4 gtk4-layer-shell pipewire wireplumber brightnessctl playerctl ffmpeg cmake base-devel curl python)
  MISSING_PKGS=()
  for pkg in "${REQUIRED_PKGS[@]}"; do
    if ! pacman -Qi "$pkg" >/dev/null 2>&1; then
      MISSING_PKGS+=("$pkg")
    fi
  done
  if (( ${#MISSING_PKGS[@]} > 0 )); then
    echo "==> Installation des dépendances système manquantes : ${MISSING_PKGS[*]}"
    if command -v omarchy >/dev/null 2>&1; then
      omarchy pkg add "${MISSING_PKGS[@]}"
    else
      sudo pacman -S --needed --noconfirm "${MISSING_PKGS[@]}"
    fi
  else
    echo "==> Dépendances système déjà installées."
  fi
fi

# 2. Rust toolchain check
if ! command -v cargo >/dev/null 2>&1; then
  echo "ERREUR : Rust/Cargo n'est pas installé. Installez-le via 'sudo pacman -S rustup && rustup default stable' puis relancez ./install.sh." >&2
  exit 1
fi

# 3. Local voice engines & ONNX models (Sherpa-ONNX, Silero VAD, Parakeet TDT v3 int8, Piper FR)
echo "==> Préparation des moteurs vocaux locaux (Sherpa-ONNX + Silero VAD + Parakeet v3 + Piper FR)..."
bash "$REPO_DIR/scripts/setup-models.sh"

# 4. Compile & install native Rust binary
echo "==> Compilation optimisée d'Aura (cargo build --release)..."
(cd "$REPO_DIR" && cargo build --release)
mkdir -p "$BIN_DIR"
install -m 755 "$REPO_DIR/target/release/aura" "$BIN_DIR/aura"
echo "    Binaire installé : $BIN_DIR/aura"

# 5. Hyprland integration (Omarchy Lua config)
HYPR_DIR="${HOME}/.config/hypr"
if [[ -f "$HYPR_DIR/bindings.lua" ]]; then
  if ! grep -q "BEGIN aura-assistant" "$HYPR_DIR/bindings.lua"; then
    cp -a "$HYPR_DIR/bindings.lua" "$HYPR_DIR/bindings.lua.bak.$(date +%s)"
    cat >> "$HYPR_DIR/bindings.lua" << 'LUA'

-- BEGIN aura-assistant
o.bind("SUPER + Z", "Assistant vocal Aura", "aura toggle-voice")
o.bind("SUPER + ALT + A", "Assistant écrit Aura", "aura toggle-text")
-- END aura-assistant
LUA
    echo "==> Raccourcis ajoutés dans ~/.config/hypr/bindings.lua (SUPER+Z, SUPER+ALT+A)"
  else
    echo "==> Raccourcis Aura déjà présents dans ~/.config/hypr/bindings.lua"
  fi
fi

if [[ -f "$HYPR_DIR/hyprland.lua" ]]; then
  if ! grep -q "aura-overlay" "$HYPR_DIR/hyprland.lua"; then
    cp -a "$HYPR_DIR/hyprland.lua" "$HYPR_DIR/hyprland.lua.bak.$(date +%s)"
    cat >> "$HYPR_DIR/hyprland.lua" << 'LUA'

-- BEGIN aura-layers
hl.layer_rule({
  match = { namespace = "^aura-overlay$" },
  no_anim = true,
  animation = "none",
})
hl.layer_rule({
  match = { namespace = "^aura-hud$" },
  blur = true,
  ignore_alpha = 0.25,
})
-- END aura-layers
LUA
    echo "==> Règles layer-shell ajoutées dans ~/.config/hypr/hyprland.lua"
  else
    echo "==> Règles layer-shell Aura déjà présentes dans ~/.config/hypr/hyprland.lua"
  fi
elif [[ -f "$HYPR_DIR/hyprland.conf" ]]; then
  echo "==> Hyprland classique détecté. Ajoutez à ~/.config/hypr/hyprland.conf :"
  echo '    bind = SUPER, Z, exec, aura toggle-voice'
  echo '    bind = SUPER ALT, A, exec, aura toggle-text'
  echo '    layerrule = noanim, ^aura-overlay$'
  echo '    layerrule = blur, ^aura-hud$'
fi

# 6. Integrate Aura into omarchy-dynamic-island (if installed)
if [[ -f "$REPO_DIR/integrations/omarchy-dynamic-island/apply_island_patch.py" ]]; then
  python3 "$REPO_DIR/integrations/omarchy-dynamic-island/apply_island_patch.py"
fi

# 7. Reload Hyprland, restart Omarchy shell, and start warm daemon if inside an active Wayland session
if command -v hyprctl >/dev/null 2>&1 && [[ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]]; then
  hyprctl reload >/dev/null 2>&1 || true
  if command -v omarchy-restart-shell >/dev/null 2>&1 && [[ -d "${HOME}/.config/omarchy/plugins/omarchy-dynamic-island" ]]; then
    omarchy-restart-shell >/dev/null 2>&1 || true
  fi
  "$BIN_DIR/aura" quit >/dev/null 2>&1 || true
  sleep 0.3
  nohup "$BIN_DIR/aura" daemon >/dev/null 2>&1 &
  echo "==> Hyprland rechargé, omarchy-shell actualisé et démon Aura démarré."
fi

echo ""
echo "Installation complète terminée !"
echo "  • Voix / dictée : SUPER + Z  (ou dites « Hey Aura » / « Hey ora »)"
echo "  • Saisie écrite : SUPER + ALT + A"
echo "  • Switch réponses : bouton « Îlot / Dessous » dans omarchy-dynamic-island"
echo "  • Pour l'escalade IA, assurez-vous d'être authentifié sur Antigravity CLI ('agy')."
