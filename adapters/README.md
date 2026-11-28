# Atoshi Application Adapters (`atoshi ingest`)

Any application, editor, shell, or local script can feed privacy-safe `Signal`s into Atoshi **without recompiling Rust** by sending JSON frames to `atoshi ingest`.

## Privacy & Pause Contract

1. **Counts & metadata only:** Never send document bodies, chat messages, source code, command arguments, or keystrokes.
2. **Pause stops at the source:** When the user clicks **Pause** (`atoshi pause`), `atoshi ingest` immediately drops the frame, prints `{"accepted":false,"paused":true,"signals":0}`, and exits with status **`2`** so long-running adapters pause polling/hooks until resumed.

## Supported JSON Schemas

```bash
# 1. Native / desktop application focus + optional title + input counts
atoshi ingest '{"type":"app","app_id":"md.obsidian","app_name":"Obsidian","title":"Distributed Systems Notes","keys":120,"clicks":4,"scrolls":9}'

# 2. Browser or web-view navigation + summary on exit (no page text)
atoshi ingest '{"type":"page","url":"https://docs.rs/tokio","title":"tokio - Rust"}'
atoshi ingest '{"type":"page_summary","url":"https://docs.rs/tokio","words":1450,"max_scroll":0.82,"video_playing":false}'

# 3. Incremental input counts, idle seconds, or media playback keep-awake
atoshi ingest '{"type":"input","keys":35,"clicks":2,"scrolls":0}'
atoshi ingest '{"type":"idle","seconds":195}'
atoshi ingest '{"type":"awake","awake":true}'
```

## Included Starter Adapters

- [`zsh-command-sensor.zsh`](zsh-command-sensor.zsh) — Captures **program name, exit status, and duration only** (never flags, paths, or env vars), turning failed test/build runs into accurate `Debugging` Episode context.
- [`app-sensor-template.py`](app-sensor-template.py) — Zero-dependency Python starter for desktop apps (Obsidian, Spotify, Figma, Anki, VS Code) with `--dry-run` verification.

## Build Your Own in 60 Seconds with an AI Agent

Open this repository in **Google Antigravity** or **Claude Code** and prompt:

> *"Use the `atoshi-build-sensor` skill to build an adapter for `<Your App>` that tracks `<your metric>` while respecting Atoshi's privacy invariants."*
