# Atoshi — Plan

Atoshi is an open-source app that turns how you use your computer into meaning, on-device, and keeps that meaning private. It is your own model of you (a second brain / digital twin) that AI Agents can ask about you, only with your permission.

Vocabulary lives in [GLOSSARY.md](GLOSSARY.md). Decisions with lasting weight live in [docs/adr](docs/adr). Research notes live in [docs/research](docs/research).

## Questions it should answer
- What kind of sites and content does my time actually go to? How much is social media?
- What does one hour on X say about me, and how does that picture grow the more I use it?
- What is my taste, judging by what I consume?
- When do I take breaks, and how long do I really focus?

## Pipeline
Sensors (OS + browser extension) → Signals in a short-lived buffer → rules + Decision Model → encrypted local store (Episodes; Signals discarded) → Lenses → Twin (incl. Mirrors) → UI · gated Agent bridge (MCP) · Export

## Principles
- **Local first:** Signals and interpretation never leave the machine.
- **Zero raw retention:** only meaning and Metrics are stored.
- **Zero trust for Agents:** nothing without an explicit, scoped grant; totals only.
- **User owns it:** inspect, export, delete, swap or tune the Decision Model.
- **Ultra light:** Rust (C/C++ where needed), minimal dependencies.
- **AI-native & open:** docs and architecture good enough that Claude, Codex or Antigravity can extend it; themeable like Omarchy.
- **Tasteful:** every surface calm and minimal.
- **Start lean:** few readable rules first; expand later.

## Decided
- **24h hackathon** (hackBerlin): one end-to-end path, clean seams for later.
- **Linux is production, macOS is the demo** ([ADR 0001](docs/adr/0001-sensors-behind-an-os-neutral-signal.md)). Sensors emit one OS-neutral Signal; the rest is shared. Linux target: Hyprland.
- **Focus is browsing.**
- **Representation first:** the Twin is a tree of weighted nodes, each carrying its evidence count and Confidence. The Tree, Agent answers and anything shown later all read from it; no Findings or explanations in v0.
- **Sensors:** OS (app focus, window title, idle, input counts, display awake, clipboard) and one browser extension (MV3, plain JS; Brave first, Firefox later) over native messaging. Atoshi never sees a keystroke, only counts. No typed text, no screenshots. Backfill uses the extension's history API.
- **Budget:** capture ≤ 15 MB RAM, ≤ 0.2 % CPU while active, ≤ 0.2 wakeups/s while idle, no process spawned per Signal. Push-driven Sensors.
- **Labels per page:** Category (UT1 domain list), Content Type (our URL rules), Topic (Topics taxonomy v2, one set everywhere). Editable TSV files; always show Unclassified.
- **Activity** by rules on app + Content Type: Coding, Writing, Reading, Watching, Scrolling (Feed, Short), Messaging, Searching, Break.
- **Lean rules v0:** Break after 3 min without input unless something is playing; merge Episodes under 5 s; split at 5 min.
- **Decision Model** ([ADR 0003](docs/adr/0003-ship-only-weights-we-own.md)): rules → Model2Vec → SemIf-style letter logits via `llama-cpp-2` (on demand, batched, cached). For the demo, stock Qwen3-0.6B or Qwen3.5-4B, chosen by a ~100-example eval. Intent is composed from parts.
- **Lenses v0:** Category share, Attended Time, Content Type, Focus runs & breaks, Checks, X Mirror.
- **X Mirror:** DOM-only content script on x.com. Five facets: Topic, Author affinity, Format, Engagement, Rhythm. Now (28 days) vs Long-term, with drift. Drawn as its own Tree.
- **Privacy:** sensitive Topics are Private by default; Agents get totals only ([ADR 0002](docs/adr/0002-agents-get-totals-only.md)); no productivity score; post text never stored; author handles stay local.
- **Storage:** Episodes with their Metrics, in sealed daily files keyed from the Keychain ([ADR 0004](docs/adr/0004-sealed-daily-files.md)); Lenses add findings and can re-run over history; daily rollups feed the Twin.
- **Export:** a folder with `twin.md` (for a frontier model), `episodes.jsonl` and a field-by-field `README.md`. Domains, X authors and Private time are off by default.
- **UI:** native menu bar (status, Pause, today in one line) and permission prompts; one dashboard window in the system web view with plain HTML/CSS/SVG. A theme is one file of colours and fonts; on Omarchy, follow the system theme; on Linux, Pause is a Waybar module.
- **Tree:** You → Categories → Topics → sites (local only); thickness = Attended Time; **heat = Confidence**, growing with the evidence behind each branch (evidence ÷ (evidence + k)); Content Type filter; Now / Long-term toggle; the X Mirror's Tree beside it.
- **Pause:** one switch (menu bar or hotkey) turns every Sensor off at the source and drops the Episode in progress; blocked apps pause automatically.
- **Clip:** copies kept as meaning only; after the browsing core.
- **Agent access** ([ADR 0005](docs/adr/0005-agents-ask-the-twin-answers.md)): Agents Ask (choose, rank, yes/no) by default; Read needs a stronger Grant (coarse, then detailed summary). Atoshi's own prompt shows the verified program, the purpose, where the answer goes and the exact answer; Once · this session · today · always · deny. Daily question budget, ≤ 16 options, rounded answers, labels and numbers only. Hash-chained Ledger with "what each Agent knows about you". Local MCP clients only in v0.
- **Shape:** one Rust menu-bar app; `atoshi mcp` and `atoshi native-host` relay to it over a local socket.
- **Demo:** Backfill Brave history → browse live (X feed, an article, a Break) → an hour on X → the X Mirror's Tree, its heat showing how sure Atoshi is so far → Claude Code in Terminal.app asks Atoshi, with a permission prompt → Pause.
- **License:** code MIT OR Apache-2.0; data files keep their own licenses.
- **Repo:** `crates/{core, sensors-macos, sensors-linux, atoshi}` · `extension/` (plain JS) · `ui/` (HTML/CSS/SVG, `themes/`) · `data/` (plain TSV) · `docs/`. `core` never depends on an OS crate.
- **AI-native docs:** `AGENTS.md` (with `CLAUDE.md` symlinked to it), one-page `ARCHITECTURE.md`, `GLOSSARY.md`, ADRs. Invariants are tests: `core` makes no network calls, Signals never reach the store, MCP never returns sites, authors or web text, and Pause stops every Sensor.

## 24h build order

The steps, their acceptance criteria and their status live in [prd.json](prd.json). Something is demo-able after P13 (Claude asks Atoshi), P15 (X Mirror) and P17 (full demo). **Cut first → last:** P19 tier-2 model, P17 polish (fall back to bars), Ledger summary. **Never cut:** capture, Episodes, Lenses, MCP + Grant prompt, Pause, X Mirror.

## Before the demo
- Rust is installed (1.100.0).
- Use X in Brave with Atoshi running for about an hour, so the X Mirror has something to show.

## Later
- Commands: zsh hook sending program name, exit code and duration only ([capture §4](docs/research/capture.md))
- Our own Qwen3-0.6B LoRA on synthetic/public data; distil labs run only to measure lift
- Topic & Taste Lens, Feed vs chosen, Triggers
- Firefox; Linux Sensors on Hyprland
- Optional: compare the X Mirror with X's own data archive
- Findings (plain-sentence statements drawn from the Twin) and "That's me / Not really" feedback
- Masks (Work, Public views); Cards for web-only bots; Agents contributing Intent hints
