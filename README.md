# Atoshi

Atoshi watches how you browse, on your own computer, and turns it into meaning: what kinds of sites and content your time goes to, what you are into, and when you focus and take breaks. It builds **your Twin**: your own model of yourself, the kind social platforms keep about you, except that you own it and see it. AI Agents (Claude Code, Codex, Gemini CLI) can **ask** your Twin to choose or rank things for you, only after you allow it in Atoshi's own prompt, and they get totals, never your sites.

Nothing leaves your computer. Raw signals are never stored; what is kept is sealed with a key in your Keychain.

macOS for now; Linux (Hyprland) is the production target ([ADR 0001](docs/adr/0001-sensors-behind-an-os-neutral-signal.md)).

## Install

```sh
curl https://sh.rustup.rs -sSf | sh -s -- -y   # Rust, once
scripts/fetch-model.sh                           # Topic model (30 MB, MIT), once
cargo build --release
```

Then load the browser Sensor in Brave: `brave://extensions` → Developer mode → **Load unpacked** → this repo's `extension/` folder, and tell Brave how to reach Atoshi:

```sh
target/release/atoshi install-native-host hapmamkdmggkhcaengeoigjejnbgbgak
```

## Run

```sh
target/release/atoshi
```

A ◉ appears in the menu bar. macOS asks once for **Accessibility** (window titles); without it Atoshi records app names only. The first time an Agent asks, macOS may ask once to let Atoshi read its key from the Keychain.

| Command | What it does |
|---|---|
| `atoshi` | Runs Atoshi (menu bar: Pause, Open Twin, Quit) |
| `atoshi pause` / `resume` / `status` | Pause turns every Sensor off; bind it to any hotkey |
| `atoshi twin [--long]` | Your Twin as a tree, with Confidence as heat |
| `atoshi twin --x` | Your X Mirror: Topics, Authors, Formats, Engagement, Rhythm |
| `atoshi ledger` | Every answer each Agent received |
| `atoshi export <folder>` | Plain files for a frontier model (`--domains`, `--authors`, `--private` to include more) |
| `atoshi page <file.html>` | The dashboard as a web page |

## Connect an Agent

```sh
claude mcp add atoshi -- "$PWD/target/release/atoshi" mcp
```

Then ask Claude, for example, *"Use Atoshi to pick which of these three articles I'd enjoy."* Atoshi shows who is asking, why, where the answer goes and the exact answer, and you choose: once, this session, today, always, or deny.

## Demo

1. In the extension's popup, **Build my Twin from history** (30 days of Brave history).
2. Browse for a while: an X feed, an article, then step away for 3 minutes (a Break).
3. Spend an hour on x.com, then `atoshi twin --x`: the X Mirror, warmer where Atoshi is surer.
4. In Claude Code, ask Atoshi something; allow it in the prompt.
5. Pause from the menu bar: nothing is recorded until you resume.

## For contributors and AI coding tools

Start with [AGENTS.md](AGENTS.md), [ARCHITECTURE.md](ARCHITECTURE.md), [GLOSSARY.md](GLOSSARY.md) and [prd.json](prd.json). License: MIT OR Apache-2.0; files in `data/` keep their own licenses.
