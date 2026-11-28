# Atoshi — Distil Labs Going Offline Use Case

## 1. Task in One Sentence
Turn on-device browsing/OS Episode sequences and Twin summaries into calibrated single-letter (`A`–`P`) System-One decisions (SemIf-OpenJev style) for fine-grained Task Intent classification, unknown-site Categorization, and context-aware Agent `Ask` ranking.

## 2. Inputs and Outputs
- **Input (`user` message):**
  - `Evidence`: Either a 1–3 Episode sequence (`[App url_shape 'Title' attended_s keys clicks scroll% words -> ...] category=... content_type=...`) or sanitized Twin totals (`{topics: [...], formats: [...], task_intents: [...], median_focus_min: N, checks: N}`).
  - `Criterion`: The concrete decision question (e.g. *"What concrete task is the user performing in the final Episode given this sequence?"* or an external AI Agent's conditional `Ask` question).
  - `Options`: 2 to 9 shuffled uppercase-lettered choices (`A: ...`, `B: ...`).
- **Output (`assistant` message):**
  - Exactly **one uppercase letter** (`A`–`P`), enabling both exact-match SFT on Distil Labs and single-pass next-token `top_logprobs` readout (`softmax(logits['A'..'P'] / T)`) in `llama-server` at ~35 ms on Apple Silicon.

## 3. Costly Mistakes to Avoid
1. **Domain-only blindness:** Labelling a technical lecture on `youtube.com/watch` during a `cargo test` failure + `docs.rs` session as `FeedSkimming` / `Entertainment` instead of `Debugging`.
2. **Ignoring input/scroll metrics:** Treating a 12-second low-scroll glance at an article the same as a 4-minute 85%-scroll `DeepReading` Episode, or missing high-keystroke `Writing`.
3. **Ignoring Agent `Ask` constraints:** Picking a 45-minute hardcore programming lecture when the Criterion explicitly asks for a *"5-minute mental break after 90 minutes of coding"* or *"something outside my primary work bubble"*.
4. **Option-order bias:** Favouring letter `A` regardless of option shuffling.

## 4. Hardware & Dual-Backend Setup
- **Laptop:** Apple Silicon MacBook (arm64, `llama-server` + Metal).
- **Offline Self-Hosted Students (trained in parallel on Distil Labs):**
  1. `Qwen3-0.6B` (`Q8_0` GGUF, ~610 MB, ~35 ms/decision)
  2. `Qwen3.5-0.8B` (`Q8_0` GGUF, ~775 MB)
- **Cloud Opt-In Comparison (Google DeepMind / GCP):**
  - `gemini-decision-1` via `POST /v1beta/decisions` (0 output tokens, native calibrated `choice` probabilities). Users switch live via `atoshi backend distil|gemini|embed|auto` or the macOS menu bar.
