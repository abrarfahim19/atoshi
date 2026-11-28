# Architecture

One pipeline, one binary. Terms are defined in [GLOSSARY.md](GLOSSARY.md); scope and build order in [plan.md](plan.md).

```
Sensors ─Signals─▶ Episode builder ─▶ labels: rules → Model2Vec → Decision Model
(OS + browser       (in memory)                          │
 extension)                                              ▼
                                   sealed daily files: Episodes + Metrics
                                                         │
                                                         ▼
                                   Lenses ─▶ Twin: a tree of weighted nodes,
                                             each with evidence and Confidence
                                                         │
                            ┌────────────────────────────┼──────────────────┐
                            ▼                            ▼                  ▼
                   Dashboard: Tree +       Agent bridge (MCP): Ask / Read     Export
                   Confidence heat         under Grants, written to Ledger
```

## Crates and folders

| Path | Holds | Depends on |
|---|---|---|
| `crates/core` | Signal, Episode builder, rules, Decision Model trait, Lenses, Twin, store, Grants, Ledger, Ask/Read | `std` and a few pure-Rust crates, nothing OS-specific |
| `crates/sensors-macos` | macOS Sensors: NSWorkspace, Accessibility, input counters, IOKit | core, `objc2-*` |
| `crates/sensors-linux` | Linux Sensors, Hyprland first (stub in v0) | core |
| `crates/atoshi` | the binary: app loop, non-blocking sealer, local socket, Decision Model backends, menu bar, prompts; `mcp`, `ingest` and `native-host` relays | core and this OS's sensors crate |
| `adapters/` | external privacy-safe app & CLI sensors pushing JSON frames via `atoshi ingest` | — |
| `extension/` | browser Sensor (MV3, plain JS), including the x.com adapter | — |
| `ui/` | dashboard HTML/CSS/SVG and themes | — |
| `data/` | label lists and rules as plain text | — |

## Seams

- **Signal** (`core::signal`): the contract between OS-specific Sensors and shared code. Porting to a new OS means writing new Sensors ([ADR 0001](docs/adr/0001-sensors-behind-an-os-neutral-signal.md)).
- **Decision Model**: `decide(state, question, options) → probability per option`, implemented offline by Model2Vec and a post-trained `Qwen3-0.6B` SemIf letter-logit model over local `llama-server` HTTP (plus opt-in redacted Google `gemini-decision-1`) ([ADR 0003](docs/adr/0003-ship-only-weights-we-own.md)).
- **Lens**: reads Episodes and adds versioned findings; re-runnable over history.
- **Store**: sealed daily files, the only place anything persists ([ADR 0004](docs/adr/0004-sealed-daily-files.md)).
- **Local socket**: `atoshi mcp` and `atoshi native-host` are thin relays; all logic stays in the app.

## Processes

- `atoshi`: the menu-bar app. It runs the Sensors, builds Episodes, writes the store, runs Lenses, keeps the Twin, shows prompts and serves the dashboard.
- `atoshi mcp`: launched by an Agent over stdio and relayed to the app. The app identifies the Agent by this relay's parent process ([ADR 0005](docs/adr/0005-agents-ask-the-twin-answers.md)).
- `atoshi native-host`: launched by the browser through native messaging and relays the extension's Signals.
