# Atoshi

Atoshi turns how a person uses their computer into private, on-device meaning (their Twin), and lets AI Agents use it only through Grants. Name things with the terms in [GLOSSARY.md](GLOSSARY.md); when you introduce a new concept, add its term there in the same change.

## Where to look

- [prd.json](prd.json): the build steps in order, each with acceptance criteria and a status. Take the first step that is not done, mark it in_progress, and mark it done only when every acceptance criterion holds.
- [plan.md](plan.md): what v0 is, the decisions behind it and what comes later.
- [ARCHITECTURE.md](ARCHITECTURE.md): the pipeline, the crates and the seams between them.
- [docs/adr/](docs/adr): why things are this way. Read the matching ADR before changing capture, Agent access, storage or the Decision Model, and write a new one when a decision is hard to reverse.
- [docs/research/](docs/research): sourced notes behind the decisions: browsing meaning, Decision Model, X Mirror, capture.

## Invariants

Each is a test in `crates/core/tests/invariants.rs`, or becomes one when its code lands. A red invariant test means the change is wrong, not the test.

1. `core` is OS-neutral: it depends on no OS crate and opens no network connection. OS code lives in `sensors-*` (ADR 0001).
2. Signals live in memory only; the store holds Episodes, Metrics and labels.
3. Input is counted, never recorded: no typed characters, no screen contents.
4. Agents receive totals as fixed-list labels and numbers. Sites, authors, posts and web text stay on the machine (ADR 0002, ADR 0005).
5. Pause switches every Sensor off at the source.
6. Agent consent is shown only in Atoshi's own prompt (ADR 0005).

## Conventions

- Dependencies stay minimal: reach for `std` first, and give each new crate a one-line reason in its commit. Use `objc2-*` crates with `default-features = false` and only the features you call.
- Labels and rules live in `data/` as plain TSV, so changing a label is a data edit, not a code edit.
- Sensors are push-driven and light: no timer faster than every few seconds, no process spawned per Signal. The budget is in plan.md.
- The extension is plain JS with no build step; load `extension/` unpacked in Brave.
- To try changes without touching the user's real Twin, run a second instance with `ATOSHI_DATA_DIR=<temp dir>` (its own socket, store and key file). Debug builds accept `ATOSHI_TEST_DECISION=once|session|today|always|deny` in place of the consent prompt.
- To see the dashboard, `atoshi snapshot out.png` renders it offscreen in the same WebKit view the app uses; then look at the PNG.
