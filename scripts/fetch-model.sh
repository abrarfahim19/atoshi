#!/bin/sh
# Downloads Atoshi's local models from Hugging Face (run once; the app itself
# never touches the network):
#   ./scripts/fetch-model.sh             # Tier-1 Model2Vec potion-base-8M (30 MB, MIT)
#   ./scripts/fetch-model.sh --all       # Tier-1 (30 MB) + Tier-2 Qwen3-0.6B Q8_0 GGUF (610 MB) + calibration.json
#   ./scripts/fetch-model.sh --decision  # Tier-2 Qwen3-0.6B Q8_0 GGUF (610 MB) + calibration.json only
set -eu

ROOT="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
case "$(uname)" in
  Darwin) DATA="${ATOSHI_DATA_DIR:-$HOME/Library/Application Support/Atoshi}" ;;
  *) DATA="${ATOSHI_DATA_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/atoshi}" ;;
esac

MODE="${1:---embed}"
HF_DECISION="https://huggingface.co/abrarfahim19/atoshi-decision-qwen3-0.6b-gguf/resolve/main"

if [ "$MODE" = "--embed" ] || [ "$MODE" = "--all" ]; then
  DIR="$DATA/models/potion-base-8M"
  mkdir -p "$DIR"
  for FILE in model.safetensors tokenizer.json config.json; do
    curl -fL --progress-bar "https://huggingface.co/minishlab/potion-base-8M/resolve/main/$FILE" -o "$DIR/$FILE"
  done
  echo "saved Tier-1 topic model (30 MB) to $DIR"
fi

if [ "$MODE" = "--decision" ] || [ "$MODE" = "--all" ]; then
  ART="$ROOT/distil/artifacts"
  mkdir -p "$ART" "$DATA"
  echo "downloading Tier-2 Decision Model Qwen3-0.6B Q8_0 (610 MB) from Hugging Face..."
  curl -fL --progress-bar "$HF_DECISION/atoshi-decision-q8_0.gguf" -o "$ART/atoshi-decision-q8_0.gguf"
  curl -fsSL "$HF_DECISION/calibration.json" -o "$DATA/calibration.json"
  echo "saved GGUF to $ART/atoshi-decision-q8_0.gguf and calibration (T=1.80) to $DATA/calibration.json"
fi
