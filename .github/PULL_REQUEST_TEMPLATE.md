## Summary

- What this change adds or fixes:
- Related ADR or track (`sensors-linux`, `adapters/`, `extension/`, `ui/themes/`, `distil/`):

## Atoshi Invariant Checklist

- [ ] `crates/core` stays 100% OS-neutral and opens zero network connections (`invariants.rs` green).
- [ ] Raw `Signal`s stay in memory only — no typed characters, file contents, post bodies, or screenshots are persisted.
- [ ] Every new Sensor or external adapter stops at the source when Atoshi is **Paused** (`atoshi pause` / exit code `2` on `atoshi ingest`).
- [ ] Agent `Ask` / `Read` surfaces only fixed-list labels and rounded totals (never URLs, titles, authors, or Private topics).
- [ ] New dependencies (if any) have a one-line justification and `./scripts/verify.sh` passes with zero warnings.
