---
name: atoshi-build-sensor
description: >
  Use when a user wants to track a new desktop application, CLI tool, IDE, media player, or
  website in their Atoshi Digital Twin (e.g. "build a sensor for Obsidian / Spotify / VS Code /
  Figma / Linear / Hyprland") without violating Atoshi's privacy invariants.
---

# Build an Atoshi Sensor or Application Adapter

Atoshi separates **capture** from **meaning** behind one OS-neutral contract (`atoshi_core::Signal` in `crates/core/src/signal.rs`).

## Choose the Right Seam

1. **External Application Adapter (`adapters/<app-name>/` -> `atoshi ingest`) — Recommended for apps!**
   - Zero Rust recompilation required; write a lightweight Python, shell, Lua, JS, or AppleScript hook that pipes JSON frames to `atoshi ingest`.
   - Start from `adapters/app-sensor-template.py` or `adapters/zsh-command-sensor.zsh`.
2. **Website Rich Mirror (`extension/<site>.js`) — For web apps inside Brave/Firefox:**
   - Follow `extension/x.js`: read structural DOM metrics in memory, never store raw post/message text on disk, and relay over `chrome.runtime.sendMessage`.
3. **OS-Level Native Sensor (`crates/sensors-macos` or `crates/sensors-linux`) — For window managers:**
   - Implement `atoshi_core::sensor::Sensor` (`name`, `start`, `stop`, `running`) and emit `atoshi_core::Signal`.

## Mandatory Invariants (Never Break These)

1. **Counts & structure only, never content:** Never capture typed characters, file/note bodies, chat messages, lyrics, CLI arguments, env vars, or screenshots. Emit only app identity, high-level context label, `keys`/`clicks`/`scrolls` counts, `words` count, or `awake`/`idle` state.
2. **Pause stops at the source:** Check exit code `2` (or `"paused": true`) from `atoshi ingest` and immediately pause your hook/timer until Atoshi resumes.
3. **Push-driven & ultra-light:** Never poll faster than every few seconds; never spawn heavy subprocesses per keystroke.
4. **Map static labels in TSV:** Add the application's bundle ID or domain to `data/apps.tsv` or `data/domains.tsv` so Tier-0 rules label its `Category` (`Work`, `Learning`, `Entertainment`, etc.) automatically.

## Step-by-Step Build & Verification Workflow

1. Inspect how the target application exposes local state (e.g. AppleScript/JXA, local socket/CLI, plugin hook, or file mtime/word count).
2. Create `adapters/<app>-sensor.py` (or `.zsh` / `.js`) emitting `{"type":"app","app_id":"...","app_name":"...","title":"<sanitized state>","keys":...}` to `atoshi ingest`.
3. Add a matching entry in `data/apps.tsv` if the app is not already listed.
4. Verify dry-run output (`--dry-run`) contains zero private body text, then run `./scripts/verify.sh` to confirm all workspace invariants pass.
