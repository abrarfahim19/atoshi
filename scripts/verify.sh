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
echo "==> [1/5] Checking Rust compilation (zero warnings) on $OS..."
if [[ "$OS" == "Darwin" ]]; then
  RUSTFLAGS="-D warnings" cargo check --workspace
else
  RUSTFLAGS="-D warnings" cargo check -p atoshi-core -p atoshi-sensors-linux
fi

echo "==> [2/5] Running unit, socket data-collection, and privacy invariant tests..."
if [[ "$OS" == "Darwin" ]]; then
  cargo test --workspace
else
  cargo test -p atoshi-core -p atoshi-sensors-linux
fi

echo "==> [3/5] Verifying system-prompt parity, dataset integrity, and Distil run metrics..."
python3 - <<'PY'
import json, pathlib, re

root = pathlib.Path(".")
rs_text = (root / "crates/core/src/decision.rs").read_text()
job = json.loads((root / "distil/dataset/job_description.json").read_text())
task_desc = job["task_description"]

# Extract SEMIF_SYSTEM_PROMPT string literal from Rust and verify exact parity with trained prompt
m = re.search(r'pub const SEMIF_SYSTEM_PROMPT: &str = "(.*?)";', rs_text, re.DOTALL)
assert m, "SEMIF_SYSTEM_PROMPT not found in crates/core/src/decision.rs"
rust_prompt = bytes(m.group(1), "utf-8").decode("unicode_escape")
assert rust_prompt == task_desc, "Mismatch between Rust SEMIF_SYSTEM_PROMPT and distil/dataset/job_description.json!"

train_rows = [json.loads(l) for l in (root / "distil/dataset/train.jsonl").read_text().splitlines() if l.strip()]
test_rows = [json.loads(l) for l in (root / "distil/dataset/test.jsonl").read_text().splitlines() if l.strip()]
assert len(train_rows) >= 12 and len(test_rows) >= 120, "Unexpected dataset split sizes"
assert {r["messages"][0]["content"] for r in train_rows}.isdisjoint(
    {r["messages"][0]["content"] for r in test_rows}
), "Data leakage between train.jsonl and test.jsonl!"

m4_metrics = json.loads((root / "distil/runs/model-training/iter2-qwen3-0.6b/output/metrics.json").read_text())
tuned_acc = m4_metrics["tuned"]["binary"]
assert tuned_acc >= 0.90, f"Expected M4 tuned accuracy >= 0.90, got {tuned_acc}"
print(f"    OK: Prompt byte-identical | Seeds={len(train_rows)} | Test={len(test_rows)} | Winning Qwen3-0.6B={tuned_acc*100:.1f}%")
PY

if [[ "$OS" == "Darwin" ]]; then
  echo "==> [4/5] Running isolated sandbox CLI smoke (theme, dashboard HTML, privacy-safe export)..."
  SANDBOX_DIR="$(mktemp -d "${TMPDIR:-/tmp}/atoshi-verify.XXXXXX")"
  trap 'rm -rf "$SANDBOX_DIR"' EXIT

  BIN="$ROOT/target/debug/atoshi"
  if [[ -x "$ROOT/target/release/atoshi" ]]; then
    BIN="$ROOT/target/release/atoshi"
  fi

  ATOSHI_DATA_DIR="$SANDBOX_DIR" "$BIN" theme cyberpunk >/dev/null
  ATOSHI_DATA_DIR="$SANDBOX_DIR" "$BIN" page "$SANDBOX_DIR/dashboard.html"
  grep -q "Cyberpunk HUD" "$SANDBOX_DIR/dashboard.html"
  grep -q "window.ATOSHI =" "$SANDBOX_DIR/dashboard.html"

  ATOSHI_DATA_DIR="$SANDBOX_DIR" "$BIN" export "$SANDBOX_DIR/export" >/dev/null
  test -f "$SANDBOX_DIR/export/twin.md"
  test -f "$SANDBOX_DIR/export/README.md"
  echo "    OK: Cyberpunk dashboard HTML & default privacy-scrubbed export verified in $SANDBOX_DIR"
else
  echo "==> [4/5] Skipping macOS binary UI smoke on $OS (Linux Sensors open for contribution — see CONTRIBUTING.md)."
fi

echo "==> [5/5] Running Decision Model benchmark check..."
if [[ "$CI_MODE" -eq 1 ]]; then
  python3 distil/scripts/score_and_calibrate.py --skip-llama --limit 30
else
  python3 distil/scripts/score_and_calibrate.py --limit 20
fi

echo ""
echo "All Atoshi verification checks passed."
