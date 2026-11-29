<div align="center">

# Atoshi

**Your private, on-device Digital Twin for macOS — powered by a post-trained `378 MB` local Decision Model.**

[![Version](https://img.shields.io/badge/release-v0.2.4-461edc)](https://github.com/abrarfahim19/atoshi/releases)
[![RAM](https://img.shields.io/badge/daemon_RAM-%E2%89%A4_15_MB-15803d)](#quickstart-macos)
[![Models](https://img.shields.io/badge/%F0%9F%A4%97_Hugging_Face-5_GGUF_Models-ffb000)](https://huggingface.co/abrarfahim19/atoshi-decision-v2-qwen3-0.6b-gguf)
[![License](https://img.shields.io/badge/license-MIT_%2F_Apache--2.0-blue)](#license)

Atoshi turns how you use your Mac and browser into private, structured meaning—where your attention actually goes, when you hit deep focus vs. drift, and what holds your gaze on X—without recording keystrokes, screenshots, or page text. Chat with your Twin locally, control every tracked class in Settings, and let AI Agents (`Claude Code`, `Antigravity`, `Codex`) query you **only through native macOS consent prompts**.

</div>

<p align="center">
  <img src="docs/assets/dashboard-overview.png" alt="Atoshi macOS Dashboard — Overview, Attention Tree, Ask Twin, X Mirror & Settings" width="960">
</p>

---

## Base Model vs. Our Post-Trained Models

Off-the-shelf small models fail on nuanced personal context (`20%–24%` accuracy on multi-step behavioural sequences and strict negative constraints). Instead of shipping a 15 GB local LLM or sending your window titles to the cloud, we post-trained **five small language models (`135M` → `1.7B`)** on `3,348` synthetic examples (**zero user telemetry**) using single-pass letter-logit readout (`max_tokens = 1`) and temperature calibration:

<p align="center">
  <img src="docs/assets/base-vs-atoshi-models.svg" alt="Untuned Base Model vs. Atoshi Post-Trained SLM Benchmark" width="960">
</p>

### Why `Qwen3-0.6B` (`378–610 MB`) Is the On-Device Sweet Spot

Classifying a finished browsing session happens asynchronously in the background—trading **`84–126 ms`** of invisible compute saves **14+ GB of RAM and disk** while keeping raw titles 100% on your Mac:

<p align="center">
  <img src="docs/assets/pareto-frontier.svg" alt="On-Device Pareto Frontier: Disk Size, Speed & Accuracy on Apple M4 Metal" width="960">
</p>

| Model Tier | Disk Size | Untuned Base | **Atoshi Post-Trained** | Calibration (`ECE ↓`) | M4 Latency | Download (`GGUF` + `LoRA`) |
|---|---:|---:|---:|---:|---:|---|
| **Fast (`Qwen3-0.6B Q4_K_M`) ★** | **`378 MB`** | 24.4% | **`91.3%`** (`146/160`) | **`0.033`** (`T=1.85`) | **`84 ms` warm** (`122 ms` cold) | [Hugging Face](https://huggingface.co/abrarfahim19/atoshi-decision-v2-qwen3-0.6b-gguf) |
| **Balanced (`Qwen3-0.6B Q8_0`) ★** | **`610 MB`** | 24.4% | **`91.9%`** (`147/160` · `93.3%` v1) | **`0.033`** (`T=1.85`) | **`126 ms`** | [Hugging Face](https://huggingface.co/abrarfahim19/atoshi-decision-v2-qwen3-0.6b-gguf) |
| **Pro (`Qwen3-1.7B Q4_K_M`)** | `1.06 GB` | 71.3% | **`91.3%`** (`146/160`) | **`0.036`** (`T=2.50`) | `303 ms` | [Hugging Face](https://huggingface.co/abrarfahim19/atoshi-decision-v2-qwen3-1.7b-gguf) |
| **Cross-Family (`SmolLM2-1.7B`)** | `1.00 GB` | 21.9% | **`90.6%`** (`bf16`) / 70.0% (`Q4`) | `0.076` (`T=1.10`) | `353 ms` | [Hugging Face](https://huggingface.co/abrarfahim19/atoshi-decision-v2-smollm2-1.7b-gguf) |
| **Cross-Family (`Llama-3.2-1B`)** | `1.2B` (`bf16`) | 20.0% | **`88.1%`** (`91.3%` judge) | — | — | Distil Verified |
| **Nano (`SmolLM2-135M Q8_0`)** | **`138 MB`** | 1.3% | **`30.6%`** (`bf16`) / 22.5% (`Q8`) | `0.066` (`T=4.00`) | **`41 ms`** | [Hugging Face](https://huggingface.co/abrarfahim19/atoshi-decision-v2-smollm2-135m-gguf) |

> **Key Takeaway:** Below `0.5B` (`135M`), 9-way shuffled option reasoning hits an attention cliff (`30.6%`). At **`Qwen3-0.6B` (`378–610 MB`)**, post-training crosses the phase transition to **`91.9%`** (**`100%` accuracy on Unknown Native Apps and Personal Taste**)—matching or beating `1.7B` models at **`2.4×` faster speed** with zero quantization drop.

---

## What You Get Out of the Box

- **Ask Twin (Multi-Turn Chat + Live Charts):** Ask *"Where do I usually waste time?"*, *"What type of builder am I?"*, *"When am I most focused?"*, or push back with follow-ups. Every number, donut, rhythm chart, and focus gauge is computed deterministically from your sealed history—100% on-device by default, with optional BYOK support (`Gemini`, `Claude`, `OpenAI`, or any OpenAI-compatible endpoint) in **Settings**.
- **Granular 28-Class Tracking Controls:** Toggle any Category (`Work`, `Social`, `Shopping`, `AI`, …), Task Intent (`Debugging`, `CodeReview`, `DeepReading`, …), or Activity on/off live in **Settings**—or apply one-click presets (`Track all`, `Work & study`, `Privacy strict`).
- **Zero-Manual-Work Auto-Labeling:** OS lock screens (`loginwindow` / `ScreenSaver`) are filtered automatically, 120+ modern dev/AI/media apps are recognized instantly, and any brand-new app or site is classified once by your local model and cached.
- **Consent-Gated MCP Bridge for AI Agents:** Connect Claude Code or any MCP client in one command. Agents receive rounded totals and option rankings only—never your URLs, authors, or page text—and every request is logged to a tamper-evident **Ledger**.
- **Ultra-Light Native macOS Daemon + Instant Themes:** Uses **`≤ 15 MB` RAM** and **`≤ 0.2%` CPU**. Switch between `default`, `cyberpunk`, `nord`, and `terminal` themes—or customize the plain HTML/CSS UI in a single prompt with zero build step.

---

## Quickstart (macOS)

```sh
# 1. Fetch the 30 MB topic model + 610 MB post-trained Qwen3-0.6B GGUF, and build
./scripts/fetch-model.sh --all
cargo build --release

# 2. (Optional) Start the 100% offline Decision Model server (`brew install llama.cpp`)
./distil/scripts/serve_offline.sh --tier fast   # 378 MB Q4_K_M (or omit --tier for 610 MB Q8_0)

# 3. Connect the browser extension (load `./extension` unpacked in Brave/Chrome first)
./target/release/atoshi install-native-host <your-extension-id>

# 4. Launch Atoshi in your macOS menu bar (◉ → Open Twin)
./target/release/atoshi
```

### Connect Claude Code (MCP)
```sh
claude mcp add atoshi -- "$PWD/target/release/atoshi" mcp
```

---

## CLI Cheat Sheet

| Command | Description |
|---|---|
| `atoshi` | Launch the native macOS menu-bar daemon (`◉`) |
| `atoshi ui [--port 8787]` | Open the interactive Overview, Ask Twin & Settings dashboard in your browser |
| `atoshi chat [--long] "<question>"` | Query your Twin from the terminal with deterministic evidence & next moves |
| `atoshi ask "<question>" [opt1 opt2...]` | Rank movies, books, music, or custom choices from your Twin |
| `atoshi settings [status \| enable \| disable \| preset]` | View or toggle tracked Categories, Intents, and Activities |
| `atoshi provider [status \| local \| set \| test \| clear]` | Manage local SLM vs. optional BYOK cloud analyst keys |
| `atoshi relabel` | Automatically classify any `Unclassified` apps/domains in your history |
| `atoshi theme [default \| cyberpunk \| nord \| terminal]` | Switch dashboard themes instantly |
| `atoshi pause` / `resume` / `status` | Pause switches every sensor and external adapter off at the source |
| `atoshi export <folder>` | Export privacy-scrubbed Markdown + JSONL summaries |

---

## Docs & Contributing

- **Training Curves, Calibration & Reproducibility:** [docs/MODEL_AND_VERIFICATION.md](docs/MODEL_AND_VERIFICATION.md) · [distil/runs/log.md](distil/runs/log.md)
- **Custom Sensors & Themes in 60s:** [docs/CUSTOM_USE_CASES.md](docs/CUSTOM_USE_CASES.md) · [CONTRIBUTING.md](CONTRIBUTING.md) · [GLOSSARY.md](GLOSSARY.md)

## License

Dual-licensed under **MIT OR Apache-2.0**.

<p align="center">
  <img src="docs/assets/aikido-security-scan.png" alt="Aikido Security Scan — Atoshi Repository" width="960">
</p>
