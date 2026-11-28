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

- **Headline:** Frontier task reasoning (`93.3%`) in **`610 MB`** — 100% offline on Apple Silicon, or switchable to **Google `gemini-decision-1`**.
- **Backed Claims on Slide ([`distil/runs/log.md`](../distil/runs/log.md), [`MODEL_AND_VERIFICATION.md`](MODEL_AND_VERIFICATION.md)):**
  - **Rust Capture Daemon:** `≤ 15 MB` RAM · `≤ 0.2%` CPU · `0` screenshots · `< 1 ms` `Model2Vec` (`30 MB`).
  - **Distil Labs Post-Training (`Qwen3-0.6B`, \$2.08 total spend):**
    - Base `Qwen3-0.6B`: **22.5%** → Naive Rules: **44.2%** → Iter 1 (`1,527` rows): **87.5%** → **Targeted Iter 2 (`2,172` rows): `93.3%` (`112/120`)** — closing **`98.2%`** of the `zai.glm-5.3` frontier teacher (`94.6%`) with **0.0pp `Q8_0` GGUF loss** and calibrated **`ECE = 0.037`** (`T = 1.80`).
    - Why **`131 ms`** wins: Episode classification happens asynchronously on tab switch—trading 130 ms of background time saves 14+ GB of RAM and keeps raw titles local.
- **Live Terminal Action (15s, Wi-Fi OFF optional):**
  ```bash
  target/release/atoshi decide \
    --evidence "[iTerm2 native 'cargo test - 2 failed' 45s keys=38 -> Brave youtube.com/watch 'Fixing Tokio Send lifetime errors' 210s]" \
    --question "What concrete task is the user performing in the final Episode?" \
    "Debugging & Error Triage" "Passive Feed Skimming" "Deep Reading & Study" "API & Docs Lookup"
  ```
  *(Plus show 1-click switch to **Google DeepMind `gemini-decision-1`** via `atoshi backend gemini` — 0 output tokens).*

---

## Slide 3 (1:05 – 1:45) · Application Layer: *"John Doe + Coding Agent = Custom Sensor & UI in 60s"*

- **Headline:** Built AI-native so anyone can extend sensors, themes, and use cases with a single prompt.
- **Live / Split-Screen Action (30s):**
  1. **1-Prompt UI Restyle (Pure HTML/CSS, zero build step):**
     ```bash
     target/release/atoshi theme cyberpunk && target/release/atoshi page /tmp/cyberpunk.html
     ```
  2. **"John Doe" App Sensor ([`adapters/`](../adapters/) + [`atoshi-build-sensor`](../.agents/skills/atoshi-build-sensor/SKILL.md)):**
     - John imports the repo into **Google Antigravity / Claude Code** and asks for an **Obsidian / Spotify / `zsh`** sensor -> pipes privacy-safe JSON to `atoshi ingest`.
  3. **Agent Consent Prompt:** Claude Code queries Atoshi over MCP -> Atoshi's native macOS prompt shows exact sanitized totals (`Once · Session · Today · Always · Deny`).

---

## Slide 4 (1:45 – 2:00) · Ownership, Pause & Call to Contribute

- Click **Pause** (`atoshi pause`) -> every sensor and `atoshi ingest` adapter stops immediately.
- Show `./scripts/verify.sh` all-green output + QR link to GitHub repo & the 4 open PR tracks.
