# Atoshi — 2-Minute (120s) Demo & Presentation Blueprint

Every claim in this 2-minute pitch is backed by a live file, automated test, or measured benchmark in this repository.

---

## Slide 1 (0:00 – 0:25) · Open Source: *Trust, Don't Believe — Verify*

- **Headline:** Personal AI shouldn't require uploading your digital life—or blindly trusting a black box.
- **Backed Claims on Slide:**
  - **Mechanical Privacy Invariants (`86/86` automated tests in [`invariants.rs`](../crates/core/tests/invariants.rs) & [`server.rs`](../crates/atoshi/src/server.rs)):**
    - `atoshi-core` fails CI if `std::net` or OS crates are imported.
    - Raw `Signal`s exist in RAM only; AEAD-sealed daily files contain zero cleartext titles/URLs.
    - Clicking **Pause** shuts every Sensor and external adapter off at the source (`exit code 2`).
  - **PR-Ready & AI-Native ([`CONTRIBUTING.md`](../CONTRIBUTING.md), [`.github/workflows/ci.yml`](../.github/workflows/ci.yml), [`.agents/skills/`](../.agents/skills/)):**
    - 4 open contributor tracks ready on GitHub: **Linux Hyprland Sensors**, **IDE/App Adapters**, **Firefox & Site Mirrors**, and **UI Themes/Lenses**.

---

## Slide 2 (0:25 – 1:05) · Local Intelligence: *"Time Can Be Traded; Privacy, RAM & Disk Cannot"*

- **Headline:** Empirical 5-Model Scaling Curve (`135M` → `1.7B`) proves **`Qwen3-0.6B` (`378–610 MB`)** is the local Pareto sweet spot (`91.9%` v2 / `93.3%` v1) — 100% offline on Apple Silicon, or 1-click switchable to **Google `gemini-decision-1`**.
- **Backed Claims on Slide ([`distil/runs/log.md`](../distil/runs/log.md), [`MODEL_AND_VERIFICATION.md`](MODEL_AND_VERIFICATION.md)):**
  - **Rust Capture Daemon:** `≤ 15 MB` RAM · `≤ 0.2%` CPU · `0` screenshots · `< 1 ms` `Model2Vec` (`30 MB`) · **Zero-manual-work auto-labeling** (`atoshi relabel` + `learned-labels.tsv`).
  - **5 Published Hugging Face Models (`abrarfahim19/*`, `3,348` synthetic rows on Distil Labs):**
    - `SmolLM2-135M` (`138 MB`, `41 ms`): `30.6%` *(sub-200M attention cliff on 9-way shuffled options)*
    - **`Qwen3-0.6B Q4_K_M` (`378 MB`, `122 ms` / `84 ms` warm): `91.3%` (`146/160`, `ECE = 0.033`)**
    - **`Qwen3-0.6B Q8_0` (`610 MB`, `126 ms`): `91.9%` (`147/160`, `100%` on Native Apps & Personal Taste!)**
    - `Llama-3.2-1B` (`88.1%`), `SmolLM2-1.7B` (`90.6%` `bf16`), and `Qwen3-1.7B` (`1.06 GB`, `303 ms`, `91.3%`) — proving `0.6B` matches/beats `1.7B` at **`2.4×` faster speed and ~half the disk**!
- **Live Terminal / UI Action (15s, Wi-Fi OFF optional):**
  ```bash
  target/release/atoshi ask "What is my favorite movie tonight?"
  target/release/atoshi decide \
    --evidence "[iTerm2 native 'cargo test - 2 failed' 45s keys=38 -> Brave youtube.com/watch 'Fixing Tokio Send lifetime errors' 210s]" \
    --question "What concrete task is the user performing in the final Episode?" \
    "Debugging & Error Triage" "Passive Feed Skimming" "Deep Reading & Study" "API & Docs Lookup"
  ```
  *(Plus show 1-click switch to **Google DeepMind `gemini-decision-1`** via `atoshi backend gemini` — 0 output tokens).*

---

## Slide 3 (1:05 – 1:45) · Application Layer: *"Ask Your Twin + 1-Click Themes + 60s Custom Sensors"*

- **Headline:** Interactive on-device Twin UI (`Calm · Cyberpunk · Nord · Terminal`) + AI-native extensibility.
- **Live / Split-Screen Action (30s):**
  1. **Interactive `"Ask Your Twin"` Dashboard (`atoshi ui` — Pure HTML/CSS, zero build step):**
     - Type *"What is my favorite movie tonight?"* or *"What book should I read next?"* → instant calibrated ranking (`Arrival · Ex Machina · Blade Runner 2049`) + switch live between `Calm`, `Cyberpunk`, `Nord`, and `Terminal`!
  2. **"John Doe" App Sensor ([`adapters/`](../adapters/) + [`atoshi-build-sensor`](../.agents/skills/atoshi-build-sensor/SKILL.md)):**
     - John imports the repo into **Google Antigravity / Claude Code** and asks for an **Obsidian / Spotify / `zsh`** sensor -> pipes privacy-safe JSON to `atoshi ingest`.
  3. **Agent Consent Prompt:** Claude Code queries Atoshi over MCP -> Atoshi's native macOS prompt shows exact sanitized totals (`Once · Session · Today · Always · Deny`).

---

## Slide 4 (1:45 – 2:00) · Ownership, Pause & Call to Contribute

- Click **Pause** (`atoshi pause`) -> every sensor and `atoshi ingest` adapter stops immediately.
- Show `./scripts/verify.sh` all-green output + QR link to GitHub repo & the 4 open PR tracks.
