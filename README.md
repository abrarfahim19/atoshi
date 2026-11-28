# Atoshi

**Private, on-device Digital Twin for the AI Agent era — built in Rust, styled in plain HTML/CSS, and powered by a `610 MB` post-trained System-One Decision Model.**

Atoshi turns how you use your computer into structured meaning on your own machine: where your time goes, what concrete task you are doing (`Debugging`, `CodeReview`, `DeepReading`, `Writing`, `Research`, …), what holds your attention on X, and when you focus or take breaks. External AI Agents (Claude Code, Google Antigravity, Codex) can **Ask** your Twin to choose or rank options for you—only after you approve in Atoshi's native macOS prompt, and **they receive rounded totals and fixed labels only, never your URLs, window titles, or post text**.

---

## Why Atoshi Is Built This Way

### 1. Why Rust (`≤ 15 MB` RAM · `≤ 0.2%` CPU · Mechanical Privacy)
Always-on personal capture cannot run in Electron or Python: garbage-collection pauses drop OS event taps, and bloated runtimes drain laptop battery.
- **Ultra-light native daemon:** Push-driven `NSWorkspace` / Accessibility / `CGEvent` counters use **`≤ 15 MB` RAM** and **`≤ 0.2%` active CPU** with zero screenshots and zero keystroke logging.
- **Compile-time & CI-enforced privacy invariants:** [`crates/core/tests/invariants.rs`](crates/core/tests/invariants.rs) fails the build if `std::net` or any OS crate enters `atoshi-core`, or if raw `Signal`s ever touch [`store.rs`](crates/core/src/store.rs). Every daily file is AEAD-sealed with a key in your macOS Keychain.

### 2. Why `610 MB` Local Post-Training (*"Time Can Be Traded; Privacy, RAM & Disk Cannot"*)
Classifying a finished browsing Episode or answering an Agent `Ask` happens asynchronously on tab/focus transitions—trading **`131 ms`** instead of `1 ms` is invisible to the user, while keeping **100% of window titles on-device** in **`610 MB`** instead of a 15 GB local LLM or a cloud prompt:

| Model / Tier | Footprint | Held-Out Accuracy (`120` rows) | Calibration (`ECE ↓`) | Median Latency | Mode |
|---|---|---|---|---|---|
| Tier-0 Static TSV Rules (`data/*.tsv`) | `< 200 KB` | **44.2%** (`53/120` on hard negatives) | 0.103 | `< 0.1 ms` | Offline |
| Tier-1 `Model2Vec` (`potion-base-8M`) | **`30 MB`** (MIT) | Fast 350-topic embedding | — | **`< 1 ms`** | Offline |
| Base `Qwen3-0.6B` (Pre-Distillation) | `596M` params | **22.5%** (`27/120`) | — | — | Baseline |
| **Tier-2 Distil Labs `Qwen3-0.6B` (`M4`)** | **`610 MB` (`Q8_0` GGUF)** | **`93.3%` (`112/120`)** | **`0.037` (`T=1.80`)** | **`131 ms`** | **100% Offline (Apple Metal)** |
| Frontier Teacher (`zai.glm-5.3`, 2-run mean) | Cloud Frontier | **94.6%** (`98.2%` gap closed) | — | — | Distillation Teacher |
| **Google DeepMind `gemini-decision-1`** | `0 MB` local | Opt-in calibrated `choice` API | Native | `0` output tokens | Cloud Opt-In (`atoshi backend gemini`) |

Full training logs, epoch-by-epoch loss/accuracy curves, and verification steps live in **[docs/MODEL_AND_VERIFICATION.md](docs/MODEL_AND_VERIFICATION.md)** and **[distil/runs/log.md](distil/runs/log.md)**.

### 3. Why Zero-Framework HTML/CSS/SVG (`ui/`) — *1-Prompt UI Customization*
The dashboard ([`ui/index.html`](ui/index.html)) uses **plain HTML, CSS variables, and inline SVG** with zero React/Vite build steps. Want a Cyberpunk HUD, Nord, or Retro CRT interface? Switch built-in themes instantly or ask any coding agent in one sentence:

```sh
target/release/atoshi theme cyberpunk
target/release/atoshi page /tmp/cyberpunk-twin.html
```

### 4. AI-Native First: Build Custom App Sensors in 60 Seconds
This repo ships with built-in skills in [`.agents/skills/`](.agents/skills/) (and symlinked [`.claude/skills/`](.claude/skills/)). Anyone ("John Doe") can open this repo in **Google Antigravity** or **Claude Code** and say:
> *"Build me an Atoshi sensor for Obsidian (or Spotify / Figma / Neovim) so my Twin tracks my study vs writing sessions."*

External adapters push structured JSON to `atoshi ingest` ([`adapters/`](adapters/)) without recompiling Rust, and automatically stop at the source whenever Atoshi is **Paused**. See **[docs/CUSTOM_USE_CASES.md](docs/CUSTOM_USE_CASES.md)**.

---

## Run on macOS (3 Minutes — Human or AI Agent)

> **Using an AI Agent?** Open this folder in Antigravity or Claude Code and say: *"Use `atoshi-setup-and-verify` to build, verify, and start Atoshi on my Mac."*

```sh
# 1. Install Rust (if needed), fetch the 30 MB MIT topic model (+ optional 610 MB Decision GGUF), and build
curl https://sh.rustup.rs -sSf | sh -s -- -y
./scripts/fetch-model.sh --all
cargo build --release

# 2. Run the automated verification suite (86 tests + privacy invariants + sandbox smoke)
./scripts/verify.sh

# 3. Connect the Brave Browser Sensor
#    Open brave://extensions -> Enable Developer mode -> Load unpacked -> select ./extension
target/release/atoshi install-native-host <your-extension-id>

# 4. Launch Atoshi (◉ appears in your macOS menu bar)
target/release/atoshi
```

### Optional: Enable the `93.3%` Offline Distil SLM or Google `gemini-decision-1`
Prebuilt `Q8_0` GGUF + LoRA weights are hosted on Hugging Face at **[`abrarfahim19/atoshi-decision-qwen3-0.6b-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-qwen3-0.6b-gguf)** (auto-downloaded if missing, zero Python/PyTorch needed):

```sh
# Option A: 100% Offline Distil Labs Qwen3-0.6B Q8_0 (requires `brew install llama.cpp`)
./distil/scripts/serve_offline.sh
target/release/atoshi backend distil

# Option B: Google DeepMind Gemini Decision 1 (0 output tokens, titles redacted before call)
export GEMINI_API_KEY="<your-key>"
target/release/atoshi backend gemini
```

---

## CLI Reference

| Command | What it does |
|---|---|
| `atoshi` | Starts the menu-bar app (Pause, Open Twin, Decision Model switch, Quit) |
| `atoshi pause` / `resume` / `status` | Pause stops every Sensor (and external `ingest` adapters) at the source |
| `atoshi ingest [json]` | Push privacy-safe Signals from external app/shell adapters ([`adapters/`](adapters/)) |
| `atoshi theme [list \| default \| cyberpunk \| <file.css>]` | Switch dashboard CSS theme instantly |
| `atoshi backend [status \| auto \| distil \| gemini \| embed]` | Inspect or switch the active Decision Model backend |
| `atoshi decide --evidence <e> --question <q> <opt1> <opt2>...` | Run a single-pass calibrated System-One decision with probability bars |
| `atoshi twin [--long] [--x]` | Print your Twin or X Mirror tree with Confidence warmth |
| `atoshi ledger` | Inspect the hash-chained audit log of every Agent answer |
| `atoshi page <file.html>` / `atoshi snapshot <out.png>` | Export or offscreen-render the dashboard |
| `atoshi export <folder> [--domains] [--authors] [--private]` | Export sanitized markdown + JSONL for frontier models |

### Connect Claude Code or Any MCP Agent
```sh
claude mcp add atoshi -- "$PWD/target/release/atoshi" mcp
```

---

## Repository Structure & Docs

```text
atoshi/
├── crates/
│   ├── core/            # OS-neutral Signal, EpisodeBuilder, DecisionModel, Twin, Grants, sealed Store
│   ├── sensors-macos/   # macOS push Sensors (NSWorkspace, AXObserver, CGEvent counts, IOKit)
│   ├── sensors-linux/   # Linux / Hyprland Sensor target (open contribution track!)
│   └── atoshi/          # Native binary, Unix socket server, MCP bridge, menu bar, backends
├── adapters/            # Drop-in external app/shell sensors (`zsh`, Obsidian/Spotify/Figma template)
├── extension/           # Plain-JS Manifest V3 browser Sensor + x.com Mirror
├── ui/                  # Zero-build HTML/CSS/SVG dashboard + `themes/{default,cyberpunk}.css`
├── data/                # Editable TSV domain, URL, app, and topic rules
├── distil/              # Distil Labs dataset, post-training logs/curves (93.3%), GGUF merge & calibration
├── scripts/             # `verify.sh` automated verification suite & `fetch-model.sh`
├── .agents/skills/      # AI-native skills (symlinked to `.claude/skills/`)
└── docs/                # ADRs, research, MODEL_AND_VERIFICATION.md, CUSTOM_USE_CASES.md
```

- **Verify everything in one command:** `./scripts/verify.sh`
- **Contribute (Linux Hyprland, App Sensors, Firefox, Lenses):** [CONTRIBUTING.md](CONTRIBUTING.md)
- **Architecture & Glossary:** [ARCHITECTURE.md](ARCHITECTURE.md) · [GLOSSARY.md](GLOSSARY.md) · [AGENTS.md](AGENTS.md)
- **License:** MIT OR Apache-2.0 (`data/` files keep their respective upstream licenses).
