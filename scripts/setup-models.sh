#!/usr/bin/env bash
# Setup lightweight local ONNX TTS (Piper FR) and AVX-512 VNNI STT (whisper.cpp q8_0)
# Assets are stored in ~/.local/share/aura/ (0 MB RAM when Aura is idle).
set -euo pipefail

DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/aura"
PIPER_DIR="$DATA_DIR/piper"
VOICES_DIR="$DATA_DIR/voices"
WHISPER_DIR="$DATA_DIR/whisper"
MODELS_DIR="$DATA_DIR/models"

SHERPA_DIR="$DATA_DIR/sherpa-onnx"
mkdir -p "$PIPER_DIR" "$VOICES_DIR" "$WHISPER_DIR" "$MODELS_DIR" "$SHERPA_DIR"

echo "==> [0/4] Vérification de Sherpa-ONNX, Silero VAD et NVIDIA Parakeet TDT 0.6B v3 (int8)..."
if [[ ! -f "$SHERPA_DIR/lib/libsherpa-onnx-c-api.so" ]]; then
  curl -fL --progress-bar \
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.12.15/sherpa-onnx-v1.12.15-linux-x64-shared.tar.bz2" \
    | tar -xjf - --strip-components=1 -C "$SHERPA_DIR"
fi
if [[ ! -s "$MODELS_DIR/silero_vad.onnx" ]]; then
  curl -fL --progress-bar \
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx" \
    -o "$MODELS_DIR/silero_vad.onnx"
fi
if [[ ! -d "$MODELS_DIR/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8" ]]; then
  curl -fL --progress-bar \
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8.tar.bz2" \
    | tar -xjf - -C "$MODELS_DIR"
fi
if [[ ! -d "$MODELS_DIR/sherpa-onnx-kws-zipformer-gigaspeech-3.3M-2024-01-01" ]]; then
  curl -fL --progress-bar \
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/kws-models/sherpa-onnx-kws-zipformer-gigaspeech-3.3M-2024-01-01.tar.bz2" \
    | tar -xjf - -C "$MODELS_DIR"
fi

echo "==> [1/4] Vérification de Piper TTS (Linux x86_64)..."
if [[ ! -x "$PIPER_DIR/piper/piper" ]]; then
  tmp_tar="$(mktemp /tmp/piper.XXXXXX.tar.gz)"
  curl -fL --progress-bar \
    "https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_linux_x86_64.tar.gz" \
    -o "$tmp_tar"
  tar -xzf "$tmp_tar" -C "$PIPER_DIR"
  rm -f "$tmp_tar"
fi
echo "    Piper prêt : $PIPER_DIR/piper/piper"

echo "==> [2/4] Vérification de la voix française ONNX (fr_FR-siwis-medium)..."
VOICE_ONNX="$VOICES_DIR/fr_FR-siwis-medium.onnx"
VOICE_JSON="$VOICES_DIR/fr_FR-siwis-medium.onnx.json"
if [[ ! -s "$VOICE_ONNX" || ! -s "$VOICE_JSON" ]]; then
  curl -fL --progress-bar \
    "https://huggingface.co/rhasspy/piper-voices/resolve/main/fr/fr_FR/siwis/medium/fr_FR-siwis-medium.onnx" \
    -o "$VOICE_ONNX"
  curl -fsSL \
    "https://huggingface.co/rhasspy/piper-voices/resolve/main/fr/fr_FR/siwis/medium/fr_FR-siwis-medium.onnx.json" \
    -o "$VOICE_JSON"
fi
# Strip multi-codepoint phoneme keys incompatible with C++ piper binary
python3 -c '
import json, sys
p = sys.argv[1]
with open(p, "r", encoding="utf-8") as f: d = json.load(f)
d["phoneme_id_map"] = {k: v for k, v in d.get("phoneme_id_map", {}).items() if len(k) == 1}
with open(p, "w", encoding="utf-8") as f: json.dump(d, f, ensure_ascii=False, indent=2)
' "$VOICE_JSON"
echo "    Voix française prête : $VOICE_ONNX"

echo "==> [3/4] Compilation de whisper-server natif (AVX2 / AVX-512 VNNI)..."
if [[ ! -x "$WHISPER_DIR/bin/whisper-server" ]]; then
  src_dir="$(mktemp -d /tmp/whisper-cpp-src.XXXXXX)"
  git clone --depth 1 https://github.com/ggml-org/whisper.cpp.git "$src_dir"
  cmake -S "$src_dir" -B "$src_dir/build" \
    -DCMAKE_BUILD_TYPE=Release \
    -DGGML_NATIVE=ON \
    -DWHISPER_BUILD_TESTS=OFF \
    -DWHISPER_BUILD_EXAMPLES=ON \
    -DBUILD_SHARED_LIBS=OFF
  cmake --build "$src_dir/build" --target whisper-server whisper-cli -j"$(nproc)"
  mkdir -p "$WHISPER_DIR/bin"
  cp "$src_dir/build/bin/whisper-server" "$WHISPER_DIR/bin/"
  cp "$src_dir/build/bin/whisper-cli" "$WHISPER_DIR/bin/"
  rm -rf "$src_dir"
fi
echo "    whisper-server natif prêt : $WHISPER_DIR/bin/whisper-server"

echo "==> [4/4] Vérification du modèle STT quantifié int8 (ggml-base-q8_0.bin)..."
STT_MODEL="$MODELS_DIR/ggml-base-q8_0.bin"
if [[ ! -s "$STT_MODEL" ]]; then
  curl -fL --progress-bar \
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base-q8_0.bin" \
    -o "$STT_MODEL"
fi
echo "    Modèle STT q8_0 prêt : $STT_MODEL"
echo "==> Installation des moteurs locaux terminée avec succès."
