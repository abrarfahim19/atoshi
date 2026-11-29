# Atoshi

**Private, on-device Digital Twin for the AI Agent era — built in Rust, styled in plain HTML/CSS, and powered by a `610 MB` post-trained System-One Decision Model.**

Atoshi turns how you use your computer into structured meaning on your own machine: where your time goes, what concrete task you are doing (`Debugging`, `CodeReview`, `DeepReading`, `Writing`, `Research`, …), what holds your attention on X, and when you focus or take breaks. External AI Agents (Claude Code, Google Antigravity, Codex) can **Ask** your Twin to choose or rank options for you—only after you approve in Atoshi's native macOS prompt, and **they receive rounded totals and fixed labels only, never your URLs, window titles, or post text**.

---

## Why Atoshi Is Built This Way

### 1. Why Rust (`≤ 15 MB` RAM · `≤ 0.2%` CPU · Mechanical Privacy)
Always-on personal capture cannot run in Electron or Python: garbage-collection pauses drop OS event taps, and bloated runtimes drain laptop battery.
- **Ultra-light native daemon:** Push-driven `NSWorkspace` / Accessibility / `CGEvent` counters use **`≤ 15 MB` RAM** and **`≤ 0.2%` active CPU** with zero screenshots and zero keystroke logging.
- **Compile-time & CI-enforced privacy invariants:** [`crates/core/tests/invariants.rs`](crates/core/tests/invariants.rs) fails the build if `std::net` or any OS crate enters `atoshi-core`, or if raw `Signal`s ever touch [`store.rs`](crates/core/src/store.rs). Every daily file is AEAD-sealed with a key in your macOS Keychain.

### 2. Why `378–610 MB` Local Post-Training (*"Time Can Be Traded; Privacy, RAM & Disk Cannot"*)
Classifying a finished browsing/desktop Episode, auto-labeling an unknown app, or answering an `"Ask Your Twin"` inference happens asynchronously—trading **`84–125 ms`** instead of `1 ms` is invisible to the user, while keeping **100% of window titles on-device** in **`378–610 MB`** instead of a 15 GB local LLM or a cloud prompt.

We post-trained **five student architectures (`135M` → `1.7B`)** on Distil Labs (`3,348` validated synthetic rows, `0` user telemetry) across **160 held-out 5-capability rows** (`Task Intent`, `Unknown Site`, `Unknown Native App`, `Agent Ask`, and `"Ask Your Twin" Personal Taste`) and published the full GGUF family on Hugging Face:

| Model / Tier | Disk Footprint | Base (`bf16`) | Post-Trained (`160` rows) | Calibration (`ECE ↓`) | Median Latency (M4) | Hugging Face / Mode |
|---|---:|---:|---:|---:|---:|---|
| Tier-0 Static TSV + Learned Cache | `< 250 KB` | — | **45.6%** (`73/160` hard-neg) | 0.150 | `< 0.1 ms` | Offline (`data/*.tsv`) |
| Tier-1 `Model2Vec` (`potion-base-8M`) | **`30 MB`** | — | 350-topic embedding | — | **`< 1 ms`** | Offline (MIT) |
| Nano `SmolLM2-135M-Instruct` (`Q8_0`) | **`138 MB`** | 1.3% | **30.6%** (`bf16`) / 22.5% (`Q8_0`) | 0.066 (`T=4.00`) | **`40.6 ms`** | [`v2-smollm2-135m-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-v2-smollm2-135m-gguf) |
| **Fast `Qwen3-0.6B` (`Q4_K_M`, Iter 2)** | **`378 MB`** | 24.4% | **`91.3%` (`146/160`)** | **`0.033` (`T=1.85`)** | **`122.1 ms`** (`84 ms` warm) | **[`v2-qwen3-0.6b-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-v2-qwen3-0.6b-gguf)** |
| **Sweet-Spot `Qwen3-0.6B` (`Q8_0`, Iter 2)** | **`610 MB`** | 24.4% | **`91.9%` (`147/160`)** (`93.3%` v1) | **`0.033` (`T=1.85`)** | **`125.8 ms`** | **[`v2-qwen3-0.6b-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-v2-qwen3-0.6b-gguf)** |
| Cross-Family `Llama-3.2-1B-Instruct` | `1.2B` (`bf16`) | 20.0% | **88.1%** (`ref-free 91.3%`) | — | — | Distil vLLM Verified |
| Cross-Family `SmolLM2-1.7B` (`Q4_K_M`) | `1,005 MB` | 21.9% | **90.6%** (`bf16`) / 70.0% (`Q4_K_M`) | 0.076 (`T=1.10`) | `352.6 ms` | [`v2-smollm2-1.7b-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-v2-smollm2-1.7b-gguf) |
| Pro `Qwen3-1.7B` (`Q4_K_M`) | `1,056 MB` | 71.3% | **`91.3%` (`146/160`)** | **`0.036` (`T=2.50`)** | `302.8 ms` | [`v2-qwen3-1.7b-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-v2-qwen3-1.7b-gguf) |
| Frontier Teacher (`zai.glm-5.3`, 2-run mean) | Cloud Frontier | — | **96.3%** (`154/160`) | — | — | Distillation Teacher |
| **Google DeepMind `gemini-decision-1`** | `0 MB` local | — | Native `choice` API | Native | `0` out tokens | Opt-In (`atoshi backend gemini`) |

> **Empirical Pareto Finding:** Below `0.5B` (`135M`), 9-way shuffled option binding hits an attention bottleneck (`30.6%`). At **`Qwen3-0.6B` (`378–610 MB`)**, accuracy jumps past **`91.9%`** (**`100%` on Unknown Native Apps and `100%` on "Ask Your Twin" Personal Taste**), **outperforming `Qwen3-1.7B` (`91.3%`) at `2.4×` lower latency and ~half the disk** with zero quantization drop.

Full training logs, epoch-by-epoch loss/accuracy curves, and verification steps live in **[docs/MODEL_AND_VERIFICATION.md](docs/MODEL_AND_VERIFICATION.md)** and **[distil/runs/log.md](distil/runs/log.md)**.

### 3. Interactive "Ask Your Twin" UI & 4 Instant CSS Themes (`ui/`)
The dashboard ([`ui/index.html`](ui/index.html)) uses **plain HTML, CSS variables, and inline SVG** with zero React/Vite build steps, featuring:
- **"Ask Your Twin" On-Device Oracle (`atoshi ui` / `atoshi ask`):** Ask *"What is my favorite movie tonight?"*, *"What book should I read next?"*, *"Focus music?"*, or compare custom options—answered locally with calibrated probabilities and an explicit evidence trail.
- **Zero-Manual-Work Classification (`atoshi relabel`):** Automatically filters OS lock-screen noise (`loginwindow` / `ScreenSaver`), covers modern AI/dev tools, and caches SLM-inferred labels for new apps/sites in `learned-labels.tsv`.
- **4 Built-In Themes (`Calm`, `Cyberpunk`, `Nord`, `Terminal`):** Switch live in the UI header or from the CLI:

```sh
target/release/atoshi ui                        # Launch interactive local dashboard (127.0.0.1)
target/release/atoshi ask "What is my favorite movie tonight?"
target/release/atoshi relabel                   # Auto-classify any Unclassified apps/sites
target/release/atoshi theme [default|cyberpunk|nord|terminal]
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

### Optional: Enable the Offline Distil SLM Family (`--tier fast|balanced|nano|pro`) or Google `gemini-decision-1`
Prebuilt calibrated GGUF + LoRA weights are hosted on Hugging Face under **[`abrarfahim19/atoshi-decision-v2-qwen3-0.6b-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-v2-qwen3-0.6b-gguf)** (auto-downloaded if missing, zero Python/PyTorch needed):

```sh
# Option A: 100% Offline Distil Labs SLM (requires `brew install llama.cpp`)
./distil/scripts/serve_offline.sh               # Balanced Qwen3-0.6B Q8_0 (610 MB, 91.9%)
./distil/scripts/serve_offline.sh --tier fast   # Compact Qwen3-0.6B Q4_K_M (378 MB, 91.3%, 84ms warm)
./distil/scripts/serve_offline.sh --tier nano   # Ultra-light SmolLM2-135M Q8_0 (138 MB, 41ms)
./distil/scripts/serve_offline.sh --tier pro    # High-capacity Qwen3-1.7B Q4_K_M (1.05 GB, 91.3%)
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
| `atoshi ui [--port 8787] [--no-open]` | Starts the loopback-authenticated interactive dashboard + `"Ask Your Twin"` Oracle |
| `atoshi ask "<question>" [opt1 opt2 ...]` | Infers movie, book, music, break, or custom choices directly from your Twin |
| `atoshi relabel [--backend auto\|distil\|gemini]` | Retroactively resolves `Unclassified` apps/sites with zero manual tagging |
| `atoshi pause` / `resume` / `status` | Pause stops every Sensor (and external `ingest` adapters) at the source |
| `atoshi ingest [json]` | Push privacy-safe Signals from external app/shell adapters ([`adapters/`](adapters/)) |
| `atoshi theme [list \| default \| cyberpunk \| nord \| terminal \| <file.css>]` | Switch dashboard CSS theme instantly |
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
