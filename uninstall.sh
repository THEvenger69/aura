#!/usr/bin/env bash
# Clean uninstaller for Aura
set -euo pipefail

BIN_PATH="${HOME}/.local/bin/aura"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/aura"
CFG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/aura"

if [[ -x "$BIN_PATH" ]]; then
  "$BIN_PATH" quit >/dev/null 2>&1 || true
  rm -f "$BIN_PATH"
  echo "==> Binaire supprimé : $BIN_PATH"
fi

echo "==> Les blocs '-- BEGIN aura-assistant' dans ~/.config/hypr/bindings.lua"
echo "    et '-- BEGIN aura-layers' dans ~/.config/hypr/hyprland.lua peuvent être retirés manuellement si souhaité."
echo "==> Modèles locaux ($DATA_DIR) et configuration ($CFG_DIR) conservés."
echo "    Pour tout effacer : rm -rf \"$DATA_DIR\" \"$CFG_DIR\""
