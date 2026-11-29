#!/bin/sh
# Downloads Atoshi's local models from Hugging Face (run once; the app itself
# never touches the network):
#   ./scripts/fetch-model.sh                  # Tier-1 Model2Vec potion-base-8M (30 MB, MIT)
#   ./scripts/fetch-model.sh --all            # Tier-1 (30 MB) + Tier-2 v0.2 Qwen3-0.6B Q8_0 GGUF (610 MB) + calibration.json
#   ./scripts/fetch-model.sh --decision       # Tier-2 v0.2 Qwen3-0.6B Q8_0 GGUF (610 MB) + calibration.json
#   ./scripts/fetch-model.sh --fast           # Tier-2 v0.2 Qwen3-0.6B Q4_K_M GGUF (378 MB) + calibration.json
#   ./scripts/fetch-model.sh --nano           # Tier-2 v0.2 SmolLM2-135M Q8_0 GGUF (138 MB)
#   ./scripts/fetch-model.sh --pro            # Tier-2 v0.2 Qwen3-1.7B Q4_K_M GGUF (1.05 GB)
set -eu

ROOT="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
case "$(uname)" in
  Darwin) DATA="${ATOSHI_DATA_DIR:-$HOME/Library/Application Support/Atoshi}" ;;
  *) DATA="${ATOSHI_DATA_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/atoshi}" ;;
esac

MODE="${1:---embed}"
HF_V2_06B="https://huggingface.co/abrarfahim19/atoshi-decision-v2-qwen3-0.6b-gguf/resolve/main"
HF_V2_NANO="https://huggingface.co/abrarfahim19/atoshi-decision-v2-smollm2-135m-gguf/resolve/main"
HF_V2_PRO="https://huggingface.co/abrarfahim19/atoshi-decision-v2-qwen3-1.7b-gguf/resolve/main"

if [ "$MODE" = "--embed" ] || [ "$MODE" = "--all" ]; then
  DIR="$DATA/models/potion-base-8M"
  mkdir -p "$DIR"
  for FILE in model.safetensors tokenizer.json config.json; do
    curl -fL --progress-bar "https://huggingface.co/minishlab/potion-base-8M/resolve/main/$FILE" -o "$DIR/$FILE"
  done
  echo "saved Tier-1 topic model (30 MB) to $DIR"
fi

ART="$ROOT/distil/artifacts"
if [ "$MODE" = "--decision" ] || [ "$MODE" = "--all" ]; then
  mkdir -p "$ART" "$DATA"
  echo "downloading Tier-2 v0.2 Decision Model Qwen3-0.6B Q8_0 (610 MB) from Hugging Face..."
  curl -fL --progress-bar "$HF_V2_06B/atoshi-decision-v2-qwen3-0.6b-q8_0.gguf" -o "$ART/atoshi-decision-v2-qwen3-0.6b-q8_0.gguf"
  curl -fsSL "$HF_V2_06B/calibration.json" -o "$DATA/calibration.json"
  echo "saved GGUF to $ART/atoshi-decision-v2-qwen3-0.6b-q8_0.gguf and calibration (T=1.85) to $DATA/calibration.json"
elif [ "$MODE" = "--fast" ]; then
  mkdir -p "$ART" "$DATA"
  echo "downloading Tier-2 v0.2 Decision Model Qwen3-0.6B Q4_K_M (378 MB) from Hugging Face..."
  curl -fL --progress-bar "$HF_V2_06B/atoshi-decision-v2-qwen3-0.6b-q4_k_m.gguf" -o "$ART/atoshi-decision-v2-qwen3-0.6b-q4_k_m.gguf"
  curl -fsSL "$HF_V2_06B/calibration.json" -o "$DATA/calibration.json"
  echo "saved GGUF to $ART/atoshi-decision-v2-qwen3-0.6b-q4_k_m.gguf"
elif [ "$MODE" = "--nano" ]; then
  mkdir -p "$ART" "$DATA"
  echo "downloading Tier-2 Nano SmolLM2-135M Q8_0 (138 MB) from Hugging Face..."
  curl -fL --progress-bar "$HF_V2_NANO/atoshi-decision-v2-smollm2-135m-q8_0.gguf" -o "$ART/atoshi-decision-v2-smollm2-135m-q8_0.gguf"
  echo "saved GGUF to $ART/atoshi-decision-v2-smollm2-135m-q8_0.gguf"
elif [ "$MODE" = "--pro" ]; then
  mkdir -p "$ART" "$DATA"
  echo "downloading Tier-2 Pro Qwen3-1.7B Q4_K_M (1.05 GB) from Hugging Face..."
  curl -fL --progress-bar "$HF_V2_PRO/atoshi-decision-v2-qwen3-1.7b-q4_k_m.gguf" -o "$ART/atoshi-decision-v2-qwen3-1.7b-q4_k_m.gguf"
  echo "saved GGUF to $ART/atoshi-decision-v2-qwen3-1.7b-q4_k_m.gguf"
fi
