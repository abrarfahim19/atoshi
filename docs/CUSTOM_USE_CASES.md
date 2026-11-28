# Creating Custom Use Cases: App Sensors, UI Themes, & Custom Models

Atoshi is designed **AI-native first**: every layer has a clean text or JSON seam so a user—or their coding agent (Google Antigravity, Claude Code, Cursor, Codex)—can customize it in minutes without touching core privacy invariants.

---

## 1. Track Any Application ("John Doe" Sensor Workflow)

Suppose **John Doe** uses **Obsidian**, **Spotify**, **Figma**, **Neovim**, or **Anki** and wants his Digital Twin to understand his workflow inside that app.

### With an AI Coding Agent (60 Seconds)
Open this repo in **Antigravity** or **Claude Code** (which automatically discovers [`.agents/skills/atoshi-build-sensor/SKILL.md`](../.agents/skills/atoshi-build-sensor/SKILL.md)) and prompt:

> *"Build me an Atoshi sensor for Obsidian that checks my active vault note every 15 seconds, sends word-count changes as input activity, never reads my note text, and stops immediately when Atoshi is Paused."*

### Manual / Scripted (`atoshi ingest`)
Any language can push JSON frames into Atoshi's local Unix socket:

```bash
# Test dry-run output from the included Python starter template
python3 adapters/app-sensor-template.py --demo obsidian --dry-run

# Push live into a running Atoshi instance (exits with code 2 if Atoshi is Paused)
target/release/atoshi ingest '{"type":"app","app_id":"md.obsidian","app_name":"Obsidian","title":"Vault · Architecture","keys":140,"clicks":5}'
```

And to categorize a custom app automatically in Tier-0 rules, add one line to [`data/apps.tsv`](../data/apps.tsv):
```tsv
md.obsidian	Work	Writing
```

---

## 2. Create a Custom Dashboard UI (e.g. Cyberpunk HUD) in One Prompt

Because [`ui/index.html`](../ui/index.html) is **pure HTML + CSS variables + inline SVG** (no React, no Webpack, no `node_modules`), restyling the entire dashboard is a single `.css` file.

### Try the Included Cyberpunk Theme Immediately
```bash
target/release/atoshi theme cyberpunk
target/release/atoshi page /tmp/atoshi-cyberpunk.html
open /tmp/atoshi-cyberpunk.html
```

### Generate Any New UI Theme with an Agent
Prompt your coding agent:
> *"Use `atoshi-customize-ui-and-usecase` to create a Solarpunk / Retro Amber CRT dashboard theme in `ui/themes/crt.css`, apply it with `atoshi theme`, and render a preview PNG with `atoshi snapshot`."*

Under the hood, the agent only edits ~25 lines of CSS variables (`--bg`, `--panel`, `--fg`, `--cool`, `--warm`, `--accent`, `--font`) in [`ui/themes/`](../ui/themes/) and verifies visually via `atoshi snapshot /tmp/preview.png`.

---

## 3. Post-Train Atoshi's `610 MB` Decision Model for Your Own Domain

Want your Twin to classify **medical literature review stages**, **quantitative trading research**, **legal case prep**, or **music production sessions** instead of software engineering intents?

1. **Edit Labels without Retraining (Zero Cost):**
   - Update [`data/domains.tsv`](../data/domains.tsv), [`data/url_rules.tsv`](../data/url_rules.tsv), or [`data/topics.tsv`](../data/topics.tsv).
   - Both the offline `Qwen3-0.6B` SemIf model and Google `gemini-decision-1` score **arbitrary option descriptions passed at runtime** (`A`–`P`), so new `atoshi decide` questions work zero-shot immediately!
2. **Fine-Tune Your Own `610 MB` Specialist Model on Distil Labs (~15 Minutes, ~\$2):**
   - Update `task_description` in [`distil/dataset/job_description.json`](../distil/dataset/job_description.json) (and copy it to `SEMIF_SYSTEM_PROMPT` in [`crates/core/src/decision.rs`](../crates/core/src/decision.rs)).
   - Add 12 seed examples in [`distil/scripts/build_dataset.py`](../distil/scripts/build_dataset.py) and generate `train.jsonl` + `test.jsonl`.
   - Run synthetic data generation (`1,500` rows, `32x` parallel) + `Qwen3-0.6B` LoRA training on [Distil Labs](https://distillabs.ai).
   - Merge, quantize to `Q8_0` GGUF, serve locally, and calibrate temperature `T`:
     ```bash
     ./distil/scripts/serve_offline.sh <your-new-slm-id>
     python3 distil/scripts/score_and_calibrate.py \
       --save-calibration "$HOME/Library/Application Support/Atoshi/calibration.json"
     ```
