#!/usr/bin/env bash
# Turnkey helper to serve Atoshi's offline 610 MB Qwen3-0.6B Q8_0 Decision Model:
#   ./distil/scripts/serve_offline.sh                # Auto-downloads prebuilt Q8_0 GGUF from Hugging Face if missing (zero Python needed!)
#   ./distil/scripts/serve_offline.sh <path.gguf>    # Serves a custom local .gguf file
#   ./distil/scripts/serve_offline.sh <distil-id>    # Downloads a new Distil Labs SLM ID, merges LoRA, quantizes Q8_0, and serves it
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
WORK="${ATOSHI_DISTIL_WORK:-$ROOT/distil/artifacts}"
PORT="${ATOSHI_LLAMA_PORT:-8080}"
HF_REPO="https://huggingface.co/abrarfahim19/atoshi-decision-qwen3-0.6b-gguf/resolve/main"
DEFAULT_GGUF="$WORK/atoshi-decision-q8_0.gguf"

case "$(uname -s)" in
  Darwin) DATA_DIR="${ATOSHI_DATA_DIR:-$HOME/Library/Application Support/Atoshi}" ;;
  *) DATA_DIR="${ATOSHI_DATA_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/atoshi}" ;;
esac

mkdir -p "$WORK" "$DATA_DIR"
if [[ ! -f "$DATA_DIR/calibration.json" && -f "$ROOT/distil/runs/calibration.json" ]]; then
  cp "$ROOT/distil/runs/calibration.json" "$DATA_DIR/calibration.json"
fi

if [[ $# -lt 1 ]]; then
  if [[ ! -f "$DEFAULT_GGUF" ]]; then
    echo "Downloading prebuilt Atoshi Qwen3-0.6B Q8_0 GGUF (610 MB) from Hugging Face..."
    curl -fL --progress-bar "$HF_REPO/atoshi-decision-q8_0.gguf" -o "$DEFAULT_GGUF"
  fi
  GGUF="$DEFAULT_GGUF"
elif [[ "$1" == *.gguf ]]; then
  GGUF="$1"
else
  SLM_ID="$1"
  DL_DIR="$WORK/$SLM_ID"
  MERGED_DIR="$WORK/${SLM_ID}-merged"
  F16_GGUF="$WORK/${SLM_ID}-f16.gguf"
  GGUF="$WORK/${SLM_ID}-q8_0.gguf"

  if [[ ! -d "$DL_DIR/model-adapter" ]]; then
    distil slm download --destination "$DL_DIR" "$SLM_ID"
    tar -xf "$DL_DIR/model.tar" -C "$DL_DIR"
  fi

  if [[ ! -d "$WORK/llama.cpp-src" ]]; then
    LLAMA_TAG="b$(llama-server --version 2>&1 | awk '/version:/ {print $2; exit}')"
    git clone --depth 1 --branch "$LLAMA_TAG" https://github.com/ggml-org/llama.cpp "$WORK/llama.cpp-src" || \
      git clone --depth 1 https://github.com/ggml-org/llama.cpp "$WORK/llama.cpp-src"
  fi

  VENV_DIR="$ROOT/.venv"
  if [[ ! -d "$VENV_DIR" ]]; then
    VENV_DIR="$WORK/.venv"
  fi
  if [[ ! -d "$VENV_DIR" ]]; then
    python3 -m venv "$VENV_DIR"
    "$VENV_DIR/bin/pip" install torch transformers peft accelerate sentencepiece protobuf safetensors
    "$VENV_DIR/bin/pip" install --no-deps "$WORK/llama.cpp-src/gguf-py"
  fi

  if [[ ! -f "$GGUF" ]]; then
    "$VENV_DIR/bin/python" "$ROOT/distil/scripts/merge.py" "$DL_DIR" "$MERGED_DIR"
    "$VENV_DIR/bin/python" "$WORK/llama.cpp-src/convert_hf_to_gguf.py" "$MERGED_DIR" --outfile "$F16_GGUF" --outtype f16
    llama-quantize "$F16_GGUF" "$GGUF" Q8_0
    rm -rf "$MERGED_DIR" "$F16_GGUF"
  fi
fi

if ! command -v llama-server >/dev/null 2>&1; then
  echo "error: llama-server not found. Install it on macOS with: brew install llama.cpp" >&2
  exit 1
fi

# Newer llama.cpp builds take `--flash-attn on`; older builds (`b5390`) take boolean `-fa`.
FA_ARGS=(-fa)
if llama-server --help 2>&1 | grep -qE 'flash-attn.*(on\|off|\[on)'; then
  FA_ARGS=(--flash-attn on)
fi

echo "Starting offline Distil SLM on http://127.0.0.1:$PORT ..."
echo "Switch Atoshi to use it with: target/release/atoshi backend distil"
exec llama-server -m "$GGUF" "${FA_ARGS[@]}" --rope-freq-base 1000000 --jinja --chat-template-file "$ROOT/distil/scripts/qwen3_nothink.jinja" --host 127.0.0.1 --port "$PORT"
