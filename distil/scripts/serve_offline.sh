#!/usr/bin/env bash
# Turnkey helper to serve Atoshi's offline Decision Model family via llama.cpp:
#   ./distil/scripts/serve_offline.sh                    # Default balanced v2 Qwen3-0.6B Q8_0 (610 MB)
#   ./distil/scripts/serve_offline.sh --tier nano        # Ultra-light SmolLM2-135M Q8_0 (~145 MB)
#   ./distil/scripts/serve_offline.sh --tier fast        # Compact Qwen3-0.6B v2 Q4_K_M (~378 MB)
#   ./distil/scripts/serve_offline.sh --tier smollm1.7b  # Cross-family SmolLM2-1.7B Q4_K_M (~1.0 GB)
#   ./distil/scripts/serve_offline.sh --tier pro         # High-capacity Qwen3-1.7B v2 Q4_K_M (~1.05 GB)
#   ./distil/scripts/serve_offline.sh <path.gguf>        # Any custom local .gguf file
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
WORK="${ATOSHI_DISTIL_WORK:-$ROOT/distil/artifacts}"
PORT="${ATOSHI_LLAMA_PORT:-8080}"

TIER="balanced"
CUSTOM_ARG=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --tier|-t)
      TIER="${2:-balanced}"
      shift 2
      ;;
    *)
      CUSTOM_ARG="$1"
      shift
      ;;
  esac
done

case "$(uname -s)" in
  Darwin) DATA_DIR="${ATOSHI_DATA_DIR:-$HOME/Library/Application Support/Atoshi}" ;;
  *) DATA_DIR="${ATOSHI_DATA_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/atoshi}" ;;
esac
mkdir -p "$WORK" "$DATA_DIR"

FAMILY="qwen3"
if [[ -n "$CUSTOM_ARG" && "$CUSTOM_ARG" == *.gguf ]]; then
  GGUF="$CUSTOM_ARG"
  case "$(basename "$GGUF" | tr '[:upper:]' '[:lower:]')" in
    *smollm*) FAMILY="smollm2" ;;
    *llama*) FAMILY="llama" ;;
    *) FAMILY="qwen3" ;;
  esac
else
  case "$TIER" in
    nano|135m|smollm2)
      FAMILY="smollm2"
      HF_REPO="https://huggingface.co/abrarfahim19/atoshi-decision-v2-smollm2-135m-gguf/resolve/main"
      FILE_NAME="atoshi-decision-v2-smollm2-135m-q8_0.gguf"
      ;;
    fast|q4)
      FAMILY="qwen3"
      HF_REPO="https://huggingface.co/abrarfahim19/atoshi-decision-v2-qwen3-0.6b-gguf/resolve/main"
      FILE_NAME="atoshi-decision-v2-qwen3-0.6b-q4_k_m.gguf"
      ;;
    smollm1.7b|smollm-1.7b)
      FAMILY="smollm2"
      HF_REPO="https://huggingface.co/abrarfahim19/atoshi-decision-v2-smollm2-1.7b-gguf/resolve/main"
      FILE_NAME="atoshi-decision-v2-smollm2-1.7b-q4_k_m.gguf"
      ;;
    pro|1.7b)
      FAMILY="qwen3"
      HF_REPO="https://huggingface.co/abrarfahim19/atoshi-decision-v2-qwen3-1.7b-gguf/resolve/main"
      FILE_NAME="atoshi-decision-v2-qwen3-1.7b-q4_k_m.gguf"
      ;;
    balanced|0.6b|*)
      FAMILY="qwen3"
      if [[ -f "$WORK/atoshi-decision-v2-qwen3-0.6b-q8_0.gguf" ]]; then
        FILE_NAME="atoshi-decision-v2-qwen3-0.6b-q8_0.gguf"
        HF_REPO="https://huggingface.co/abrarfahim19/atoshi-decision-v2-qwen3-0.6b-gguf/resolve/main"
      elif [[ -f "$WORK/atoshi-decision-q8_0.gguf" ]]; then
        FILE_NAME="atoshi-decision-q8_0.gguf"
        HF_REPO="https://huggingface.co/abrarfahim19/atoshi-decision-qwen3-0.6b-gguf/resolve/main"
      else
        FILE_NAME="atoshi-decision-v2-qwen3-0.6b-q8_0.gguf"
        HF_REPO="https://huggingface.co/abrarfahim19/atoshi-decision-v2-qwen3-0.6b-gguf/resolve/main"
      fi
      ;;
  esac
  GGUF="$WORK/$FILE_NAME"
  if [[ ! -f "$GGUF" ]]; then
    echo "Downloading $FILE_NAME from Hugging Face ($HF_REPO)..."
    curl -fL --progress-bar "$HF_REPO/$FILE_NAME" -o "$GGUF"
  fi
fi

if [[ ! -f "$DATA_DIR/calibration.json" && -f "$ROOT/distil/runs/calibration.json" ]]; then
  cp "$ROOT/distil/runs/calibration.json" "$DATA_DIR/calibration.json"
fi

if ! command -v llama-server >/dev/null 2>&1; then
  echo "error: llama-server not found. Install on macOS with: brew install llama.cpp" >&2
  exit 1
fi

FA_ARGS=(-fa)
if llama-server --help 2>&1 | grep -qE 'flash-attn.*(on\|off|\[on)'; then
  FA_ARGS=(--flash-attn on)
fi

TEMPLATE_ARGS=(--jinja)
if [[ "$FAMILY" == "qwen3" ]]; then
  TEMPLATE_ARGS=(--rope-freq-base 1000000 --jinja --chat-template-file "$ROOT/distil/scripts/qwen3_nothink.jinja")
elif [[ "$FAMILY" == "smollm2" ]]; then
  TEMPLATE_ARGS=(--jinja --chat-template-file "$ROOT/distil/scripts/chatml_simple.jinja")
fi

echo "Starting offline Atoshi Decision Model ($TIER · $FAMILY) on http://127.0.0.1:$PORT ..."
echo "Model file: $GGUF"
exec llama-server -m "$GGUF" "${FA_ARGS[@]}" "${TEMPLATE_ARGS[@]}" --host 127.0.0.1 --port "$PORT"
