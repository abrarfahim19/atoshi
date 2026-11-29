---
name: atoshi-customize-ui-and-usecase
description: >
  Use when a user wants to restyle or theme the Atoshi dashboard UI (e.g. "make a cyberpunk UI",
  "create a retro terminal or Nord theme", or add new visual panels in ui/) OR customize Atoshi's
  categories, Task Intents, and post-trained Distil Labs Decision Model for their own workflow.
---

# Customize Atoshi UI Themes & Decision Model Use Cases

## Part A: Customizing the Dashboard UI in Seconds (`ui/`)

Atoshi's dashboard (`ui/index.html`) uses **zero JS frameworks and zero build steps** — just clean HTML, CSS variables, and inline SVG rendered natively in WebKit.

1. **Create a Theme CSS File (`ui/themes/<name>.css`):**
   Copy `ui/themes/default.css` or `ui/themes/cyberpunk.css` and customize:
   - `--bg`, `--panel`, `--fg`, `--muted`, `--line`, `--accent`
   - `--cool` (low-confidence branch colour) and `--warm` (high-confidence branch colour — interpolated in `oklch`)
   - `--font` and `--mono`, plus any custom `.panel`, `h1`, `.bar .fill`, or background-grid CSS rules!
2. **Apply & Preview Visually:**
   ```bash
   # Switch between built-in themes (`default`, `cyberpunk`, `nord`, `terminal`) or a custom CSS file
   target/release/atoshi theme cyberpunk

   # Launch live interactive Twin UI (with 'Ask Your Twin' movie/book/music inference & instant theme switcher)
   target/release/atoshi ui

   # Or seed an isolated demo Twin and render offscreen WebKit PNGs
   ATOSHI_DATA_DIR=/tmp/atoshi-demo target/release/atoshi seed-demo
   ATOSHI_DATA_DIR=/tmp/atoshi-demo target/release/atoshi snapshot /tmp/atoshi-preview.png
   ```

## Part B: Creating a Custom Use Case (Rules -> Distil Labs Fine-Tuning)

1. **Zero-Training Rule Edits (`data/`):**
   - Edit `data/domains.tsv`, `data/apps.tsv`, `data/url_rules.tsv`, or `data/topics.tsv` as plain TSV — no code changes needed for new site categories or private topic flags.
2. **Post-Training a Custom `610 MB` Decision Model (`distil/`):**
   - Update your task rules in `distil/dataset/job_description.json` (and mirror `task_description` into `SEMIF_SYSTEM_PROMPT` in `crates/core/src/decision.rs` — `./scripts/verify.sh` checks exact parity!).
   - Add 10–15 gold seed examples and evaluation rows in `distil/scripts/build_dataset.py`, then run `python3 distil/scripts/build_dataset.py`.
   - Use the `distil` CLI (`distil dataset create`, `generate-synthetic-data-train`, `slm create-from-dataset`) to distil `zai.glm-5.3-low-thinking` into `Qwen3-0.6B`.
   - Serve and calibrate locally in one command:
     ```bash
     ./distil/scripts/serve_offline.sh <your-slm-id>
     python3 distil/scripts/score_and_calibrate.py --save-calibration "$HOME/Library/Application Support/Atoshi/calibration.json"
     ```
