# Contributing to Atoshi

Atoshi is built **open-source and AI-native**: privacy claims are enforced mechanically by tests, seams between OS capture and `atoshi-core` are tiny, and built-in skills in [`.agents/skills/`](.agents/skills/) help both humans and AI coding agents ship clean Pull Requests fast.

## Before Submitting a PR

Run the one-command verification suite:

```bash
./scripts/verify.sh
```

Every PR must keep all **6 Atoshi Invariants** green (checked automatically by [`.github/workflows/ci.yml`](.github/workflows/ci.yml)):
1. `crates/core` has **zero** OS-specific dependencies and opens **zero** network connections.
2. Raw `Signal`s stay in RAM only; [`store.rs`](crates/core/src/store.rs) stores sealed `Episode`s, `Metrics`, and labels.
3. Input is counted (`keys`, `clicks`, `scrolls`), never recorded.
4. Agents receive fixed-list labels and rounded totals only.
5. **Pause** stops every Sensor and external adapter at the source.
6. Agent consent appears only in Atoshi's native prompt.

---

## Open Contribution Tracks (Ready for PRs!)

### Track 1 — Linux & Hyprland Native Sensors (`crates/sensors-linux`)
- **Goal:** Bring Atoshi's native daemon to Linux (Hyprland / Wayland first, matching [ADR 0001](docs/adr/0001-sensors-behind-an-os-neutral-signal.md) and [`docs/research/capture.md`](docs/research/capture.md) §2).
- **Where:** [`crates/sensors-linux/src/lib.rs`](crates/sensors-linux/src/lib.rs) + Linux `app()` entrypoint in [`crates/atoshi/src/main.rs`](crates/atoshi/src/main.rs) + Waybar Pause module.
- **Signals to emit:** Hyprland IPC socket (`activewindowv2` → `AppFocus` / `WindowTitle`), `ext-idle-notify-v1` (`Idle`), and permissioned input counters—all implementing `atoshi_core::sensor::Sensor`.

### Track 2 — Application & IDE Sensor Adapters (`adapters/`)
- **Goal:** Expand plug-and-play application sensors that feed `atoshi ingest` without recording private content.
- **High-impact adapters wanted:**
  - **VS Code / Cursor / Neovim plugin:** Emit test/debugger state & active language (`Work` · `Coding` / `Debugging`) with zero code snippets.
  - **Obsidian / Zotero / Anki study adapter:** Distinguish active note synthesis (`Writing`) vs spaced-repetition / paper study (`DeepReading`).
  - **Spotify / Apple Music / mpv audio adapter:** Correlate instrumental vs spoken audio against `Focus runs`.
- **How to start:** Copy [`adapters/app-sensor-template.py`](adapters/app-sensor-template.py) or ask your agent to use [`.agents/skills/atoshi-build-sensor/SKILL.md`](.agents/skills/atoshi-build-sensor/SKILL.md).

### Track 3 — Browser Extension Port & Rich Site Mirrors (`extension/`)
- **Goal:** Port [`extension/`](extension/) to Firefox WebExtensions MV3 and build opt-in structural Mirrors (like [`extension/x.js`](extension/x.js)) for **YouTube**, **Hacker News**, or **GitHub** without storing page/comment text.

### Track 4 — Dashboard Themes & Lenses (`ui/themes/`, `crates/core/src/twin.rs`)
- **Goal:** Contribute community CSS themes (Omarchy, Solarized, Gruvbox, E-Ink) under [`ui/themes/`](ui/themes/) or new re-runnable Lenses over sealed Episode history.
