---
name: atoshi-setup-and-verify
description: >
  Use when setting up, running, testing, or verifying Atoshi on macOS or Linux, checking whether
  data collection and privacy invariants work, configuring the Brave extension native host, or
  switching between the offline Distil Labs Qwen3-0.6B GGUF model and Google Gemini Decision 1.
---

# Atoshi Setup & Verification Skill

Follow this runbook whenever a user asks to install, run, or verify Atoshi.

## 1. One-Command Automated Verification (Always Run First)

```bash
./scripts/verify.sh
```

This verifies:
1. Zero-warning Rust compilation across the workspace.
2. All unit, socket data-collection (`external_sensor_ingest_collects_sealed_episodes_and_honors_pause`), and compile-time privacy invariant tests (`crates/core/tests/invariants.rs`).
3. Exact byte-for-byte parity between `SEMIF_SYSTEM_PROMPT` in `crates/core/src/decision.rs` and `distil/dataset/job_description.json`.
4. Isolated `ATOSHI_DATA_DIR` dashboard generation (`cyberpunk` theme) and privacy-scrubbed export.
5. Decision Model accuracy and calibration check (`distil/scripts/score_and_calibrate.py`).

## 2. Running Atoshi on macOS

```bash
# 1. Fetch the 30 MB MIT Model2Vec topic model + 610 MB Qwen3-0.6B Q8_0 GGUF from Hugging Face
./scripts/fetch-model.sh --all

# 2. Build optimized native binary
cargo build --release

# 3. (Optional) Connect Brave browser Sensor
#    In brave://extensions -> Developer Mode -> Load unpacked -> select ./extension
target/release/atoshi install-native-host <extension-id>

# 4. Launch menu-bar app (◉ icon appears in macOS menu bar)
target/release/atoshi
```

> **Safe Agent Testing Rule:** Never touch the user's real `~/Library/Application Support/Atoshi` store during automated tests. Always pass `ATOSHI_DATA_DIR="$(mktemp -d)"` (and `ATOSHI_TEST_DECISION=once` in debug builds if testing MCP consent).

## 3. Switching Decision Model Backends (Offline vs Google Cloud)

- **100% Offline Distil Labs `Qwen3-0.6B` (`610 MB Q8_0`, 93.3% accuracy, 131 ms):**
  ```bash
  ./distil/scripts/serve_offline.sh
  target/release/atoshi backend distil
  target/release/atoshi backend status
  ```
- **Google DeepMind `gemini-decision-1` (Opt-in Cloud, 0 output tokens):**
  ```bash
  export GEMINI_API_KEY="<key>"
  target/release/atoshi backend gemini
  ```
