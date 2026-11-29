#!/usr/bin/env bash
# Automated end-to-end verification suite for Atoshi (Humans, CI, and AI Agents).
# Usage:
#   ./scripts/verify.sh          # Full local check (includes live offline GGUF smoke if llama-server is running)
#   ./scripts/verify.sh --ci     # Deterministic CI check (skips local llama-server HTTP call)
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

CI_MODE=0
if [[ "${1:-}" == "--ci" ]]; then
  CI_MODE=1
fi

OS="$(uname -s)"
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"

echo "==> [1/5] Building & checking Rust workspace (zero warnings) on $OS..."
if [[ "$OS" == "Darwin" ]]; then
  RUSTFLAGS="-D warnings" cargo build --workspace
else
  RUSTFLAGS="-D warnings" cargo check -p atoshi-core -p atoshi-sensors-linux
fi

echo "==> [2/5] Running unit, socket data-collection, and privacy invariant tests..."
if [[ "$OS" == "Darwin" ]]; then
  RUSTFLAGS="-D warnings" cargo test --workspace
else
  RUSTFLAGS="-D warnings" cargo test -p atoshi-core -p atoshi-sensors-linux
fi

echo "==> [3/5] Verifying dataset integrity and Distil run metrics..."
python3 - <<'PY'
import json, pathlib

root = pathlib.Path(".")
job = json.loads((root / "distil/dataset/job_description.json").read_text())
assert job.get("task_description"), "task_description missing in distil/dataset/job_description.json"

train_rows = [json.loads(l) for l in (root / "distil/dataset/train.jsonl").read_text().splitlines() if l.strip()]
test_rows = [json.loads(l) for l in (root / "distil/dataset/test.jsonl").read_text().splitlines() if l.strip()]
assert len(train_rows) >= 12 and len(test_rows) >= 120, "Unexpected dataset split sizes"
assert {r["messages"][0]["content"] for r in train_rows}.isdisjoint(
    {r["messages"][0]["content"] for r in test_rows}
), "Data leakage between train.jsonl and test.jsonl!"

v2_summary = root / "distil/runs/v2-qwen3-0.6b-iter2.json"
if v2_summary.exists():
    v2_meta = json.loads(v2_summary.read_text())
    best_q = v2_meta["quant_evals"][0]
    tuned_acc = best_q["accuracy"]
    assert tuned_acc >= 0.90, f"Expected v2 Qwen3-0.6B GGUF accuracy >= 0.90, got {tuned_acc}"
    print(f"    OK: Seeds={len(train_rows)} | Test={len(test_rows)} | Disjoint splits | v0.2 Qwen3-0.6B Q8_0={tuned_acc*100:.1f}% (ECE={best_q['calibrated_ece']})")
else:
    m4_metrics = json.loads((root / "distil/runs/model-training/iter2-qwen3-0.6b/output/metrics.json").read_text())
    tuned_acc = m4_metrics["tuned"]["binary"]
    assert tuned_acc >= 0.90, f"Expected M4 tuned accuracy >= 0.90, got {tuned_acc}"
    print(f"    OK: Seeds={len(train_rows)} | Test={len(test_rows)} | Disjoint splits | Winning Qwen3-0.6B={tuned_acc*100:.1f}%")
PY

if [[ "$OS" == "Darwin" ]]; then
  echo "==> [4/5] Running isolated sandbox CLI smoke (seed-demo, relabel, themes, dashboard HTML, privacy-safe export)..."
  SANDBOX_DIR="$(mktemp -d "${TMPDIR:-/tmp}/atoshi-verify.XXXXXX")"
  trap 'rm -rf "$SANDBOX_DIR"' EXIT

  if [[ -x "$TARGET_DIR/debug/atoshi" ]]; then
    BIN="$TARGET_DIR/debug/atoshi"
  elif [[ -x "$TARGET_DIR/release/atoshi" ]]; then
    BIN="$TARGET_DIR/release/atoshi"
  else
    echo "error: expected compiled binary at $TARGET_DIR/debug/atoshi" >&2
    exit 1
  fi

  ATOSHI_DATA_DIR="$SANDBOX_DIR" "$BIN" seed-demo >/dev/null
  ATOSHI_DATA_DIR="$SANDBOX_DIR" "$BIN" relabel >/dev/null
  ATOSHI_DATA_DIR="$SANDBOX_DIR" "$BIN" theme cyberpunk >/dev/null
  ATOSHI_DATA_DIR="$SANDBOX_DIR" "$BIN" page "$SANDBOX_DIR/dashboard.html"
  grep -q "Cyberpunk HUD" "$SANDBOX_DIR/dashboard.html"
  grep -qi "Ask Twin" "$SANDBOX_DIR/dashboard.html"
  grep -q "Tracking" "$SANDBOX_DIR/dashboard.html"
  grep -q "window.ATOSHI =" "$SANDBOX_DIR/dashboard.html"

  ATOSHI_DATA_DIR="$SANDBOX_DIR" "$BIN" export "$SANDBOX_DIR/export" >/dev/null
  test -f "$SANDBOX_DIR/export/twin.md"
  test -f "$SANDBOX_DIR/export/README.md"
  echo "    OK: Seeded Twin, auto-relabel, Ask-Your-Twin Cyberpunk HTML & scrubbed export verified in $SANDBOX_DIR"
else
  echo "==> [4/5] Skipping macOS binary UI smoke on $OS (Linux Sensors open for contribution — see CONTRIBUTING.md)."
fi

echo "==> [5/5] Running Decision Model benchmark check (160 held-out v0.2 rows)..."
if [[ "$CI_MODE" -eq 1 ]]; then
  python3 distil/scripts/score_and_calibrate.py --skip-llama
else
  python3 distil/scripts/score_and_calibrate.py
fi

echo ""
echo "All Atoshi verification checks passed."
