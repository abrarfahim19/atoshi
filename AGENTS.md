# Atoshi

Atoshi turns how a person uses their computer into private, on-device meaning (their Twin), and lets AI Agents use it only through Grants. Name things with the terms in [GLOSSARY.md](GLOSSARY.md); when you introduce a new concept, add its term there in the same change.

## Built-In AI Agent Skills (`.agents/skills/` & `.claude/skills/`)

Agents working in this repository (Google Antigravity, Claude Code, Codex, Cursor) have three task-specific skills ready to load:
- [`atoshi-setup-and-verify`](.agents/skills/atoshi-setup-and-verify/SKILL.md): macOS build/install, safe sandbox verification, and switching Offline Distil `Qwen3-0.6B` vs Google `gemini-decision-1`.
- [`atoshi-build-sensor`](.agents/skills/atoshi-build-sensor/SKILL.md): building privacy-safe application adapters (`adapters/`, `atoshi ingest`) or OS sensors (`crates/sensors-*`).
- [`atoshi-customize-ui-and-usecase`](.agents/skills/atoshi-customize-ui-and-usecase/SKILL.md): one-prompt HTML/CSS dashboard themes (`ui/themes/`, `atoshi theme`) and custom Distil Labs Decision Model fine-tuning (`distil/`).

## Automated Verification (Run Before Finishing Any Change)

- Run `./scripts/verify.sh` (or `./scripts/verify.sh --ci` in headless CI). It verifies:
  1. Zero-warning Rust compilation (`RUSTFLAGS="-D warnings" cargo check`).
  2. All unit, socket data-collection (`external_sensor_ingest_collects_sealed_episodes_and_honors_pause`), and privacy invariant tests (`crates/core/tests/invariants.rs`).
  3. Exact byte parity between `SEMIF_SYSTEM_PROMPT` (`crates/core/src/decision.rs`) and `distil/dataset/job_description.json`.
  4. Isolated `ATOSHI_DATA_DIR` dashboard theme rendering (`cyberpunk`) and privacy-scrubbed export.
  5. Decision Model benchmark & calibration (`distil/scripts/score_and_calibrate.py`).

## Where to look

- [ARCHITECTURE.md](ARCHITECTURE.md): the pipeline, the crates and the seams between them.
- [docs/MODEL_AND_VERIFICATION.md](docs/MODEL_AND_VERIFICATION.md): how the `610 MB` `Qwen3-0.6B` Decision Model was post-trained (`93.3%`), calibrated (`T=1.80`, `ECE=0.037`), and verified against Google `gemini-decision-1`.
- [docs/CUSTOM_USE_CASES.md](docs/CUSTOM_USE_CASES.md): how users and agents add custom app sensors, UI themes, and domain models.
- [CONTRIBUTING.md](CONTRIBUTING.md): PR-ready contribution tracks (Linux Hyprland Sensors, Shell/IDE Adapters, Browser Mirrors).
- [prd.json](prd.json) & [plan.md](plan.md): v0 build steps, resource budgets and roadmap.
- [docs/adr/](docs/adr) & [docs/research/](docs/research): architectural decisions and sourced research notes.

## Invariants

Each is a test in `crates/core/tests/invariants.rs` and `crates/atoshi/src`, enforced automatically by `./scripts/verify.sh` and GitHub Actions CI. A red invariant test means the change is wrong, not the test.

1. `core` is OS-neutral: it depends on no OS crate and opens no network connection. OS code lives in `sensors-*` (ADR 0001).
2. Signals live in memory only; the store holds Episodes, Metrics and labels.
3. Input is counted, never recorded: no typed characters, no screen contents.
4. Agents receive totals as fixed-list labels and numbers. Sites, authors, posts and web text stay on the machine (ADR 0002, ADR 0005).
5. Pause switches every Sensor off at the source (including external `atoshi ingest` adapters, which receive exit code `2`).
6. Agent consent is shown only in Atoshi's own prompt (ADR 0005).

## Conventions

- Dependencies stay minimal: reach for `std` first, and give each new crate a one-line reason in its commit. Use `objc2-*` crates with `default-features = false` and only the features you call.
- Labels and rules live in `data/` as plain TSV, so changing a label is a data edit, not a code edit.
- Sensors are push-driven and light: no timer faster than every few seconds, no process spawned per Signal. The budget is in plan.md.
- The extension is plain JS with no build step; load `extension/` unpacked in Brave. External app sensors live in `adapters/` and push JSON frames via `atoshi ingest`.
- To try changes without touching the user's real Twin, run a second instance with `ATOSHI_DATA_DIR=<temp dir>` (its own socket, store and key file). Debug builds accept `ATOSHI_TEST_DECISION=once|session|today|always|deny` in place of the consent prompt.
- To restyle or inspect the dashboard, switch themes with `atoshi theme [default|cyberpunk|<file.css>]` and run `atoshi snapshot out.png` to render it offscreen in WebKit.
