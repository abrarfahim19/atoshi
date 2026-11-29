# Model Architecture, Post-Training & Verification Guide

This document details **what models Atoshi uses**, **how we post-trained and calibrated our `610 MB` System-One Decision Model on Distil Labs**, **why every resource tradeoff was chosen**, and **how any developer or AI agent can verify data collection and model accuracy end-to-end**.

---

## 1. The Three-Tier Local Model Cascade (+ Optional Google Cloud)

Atoshi processes computer activity through a strict resource funnel so 95%+ of routine events cost `< 1 ms`, while ambiguous multi-Episode sequences get frontier-grade reasoning on-device:

1. **Tier 0 — Deterministic Rules (`data/*.tsv`, `< 0.1 ms`, `0 MB`):**
   - Exact domain/subdomain lookup (`UT1` + curated dev domains in [`data/domains.tsv`](../data/domains.tsv)), URL path patterns ([`data/url_rules.tsv`](../data/url_rules.tsv)), and native bundle IDs ([`data/apps.tsv`](../data/apps.tsv)).
2. **Tier 1 — Static Word-Piece Embeddings (`Model2Vec potion-base-8M`, `< 1 ms`, `30 MB`, MIT):**
   - Pure-Rust cosine classification in [`crates/core/src/embed.rs`](../crates/core/src/embed.rs) across ~350 Topics ([`data/topics.tsv`](../data/topics.tsv)), automatically flagging `Private` topics (health, finance, religion, adult) so they never enter Agent summaries.
3. **Tier 2 — Post-Trained System-One Decision Model (`Qwen3-0.6B Q8_0`, `131 ms`, `610 MB`, 100% Offline):**
   - Triggered on Episode close and Agent `Ask` queries via [`crates/core/src/decision.rs`](../crates/core/src/decision.rs) and [`crates/atoshi/src/backends.rs`](../crates/atoshi/src/backends.rs).
   - Uses **SemIf single-token option scoring**: options are formatted `A`–`P`, `max_tokens` is set to **`1`**, and `llama-server` returns `top_logprobs` over the single generated token. No tokens are wasted generating prose explanations, and option logits are converted into honest probabilities via fitted temperature scaling (`T = 1.80`).
4. **Cloud Opt-In Alternative — Google DeepMind `gemini-decision-1` (`POST /v1beta/decisions`):**
   - Users who prefer zero local model RAM can run `atoshi backend gemini` (`GEMINI_API_KEY`). Raw window titles are stripped before leaving the device, and `gemini-decision-1` returns calibrated `choice` probabilities with **0 output tokens**.

> **Design Principle — *"Time Can Be Traded; Privacy, RAM & Disk Cannot"*:**
> Closing a 3-minute browsing Episode happens asynchronously in a background thread. Taking `131 ms` instead of `1 ms` has zero user-visible latency, while saving 14+ GB of disk/RAM vs larger local LLMs and keeping raw window titles 100% private.

---

## 2. How the `Qwen3-0.6B` Model Was Post-Trained on Distil Labs

### Task Scope (`120` Held-Out Hard-Negative Evaluation Rows)
Built deterministically by [`distil/scripts/build_dataset.py`](../distil/scripts/build_dataset.py) with shuffled option letters (`A`–`I`) so position bias cannot inflate accuracy:
- **Multi-Episode Task Intent (`72` rows, 8 classes):** `Debugging`, `CodeReview`, `DocsLookup`, `DeepReading`, `Writing`, `Research`, `Shopping`, `FeedSkimming`. Packed with domain traps where naive rules fail (e.g., watching a YouTube `Tokio Send` fix right after `cargo test` failed = `Debugging`, not `Entertainment`; inspecting a GitHub PR with `keys=12, scroll=88%` = `CodeReview`, while `keys=240` on an issue = `Writing`).
- **Unknown-Site Category (`24` rows, 9 classes):** Classifying uncatalogued domains (`fly.io/dashboard`, `grafana.internal.corp`, `3blue1brown.com`, `restofworld.org`, `localhost:8080`) across `Work`, `Learning`, `Reference`, `News`, `Social`, `Entertainment`, `Shopping`, `AI`, `Unclassified`.
- **Context-Aware Agent `Ask` (`24` rows, 4 options):** Ranking options over sanitized Twin totals while obeying hard situational constraints (*"6 minutes before standup"*, *"strictly NO computers or engineering"*).

### Iterative Distillation Progression (Teacher: `zai.glm-5.3-low-thinking` @ `94.6%`)

All platform IDs, configs, and raw logs are archived in [`distil/runs/log.md`](../distil/runs/log.md):

1. **Teacher Ceiling (`TE1`, `TE2` on `D0`):** Two independent runs of `zai.glm-5.3-low-thinking` scored `0.925` and `0.967` (`mean = 0.946`, evaluation noise `±0.021`). Naive domain/keyword rules scored **`44.2%` (`53/120`)**; untuned base `Qwen3-0.6B` scored **`22.5%`–`24.2%`**.
2. **Iteration 1 (`D1`: `1,527` validated rows -> `M1` `Qwen3-0.6B` & `M2` `Qwen3.5-0.8B`):**
   - `M1` (`Qwen3-0.6B`, 3 epochs, batch 16, `lr=2e-4`, cosine, 98s) jumped from `24.2%` -> **`87.5%`** (`89.9%` of teacher gap closed), beating `M2` (`Qwen3.5-0.8B`, `85.0%`, 363s) while training **3.7× faster**.
3. **Error Diagnosis on `M1`:**
   - `Task Intent` already hit `91.7%` (`66/72`), but `Unknown-Site Category` lagged at `75.0%` (`18/24`, 9 classes sharing 1 mutator), and `Twin Ask` (`87.5%`) showed a shortcut where break-only training prompts caused the student to pick hobby distractors on direct engineering questions.
4. **Iteration 2 (`D2`: `+645` targeted rows = `2,172` rows -> `M4` `Qwen3-0.6B`, Winner):**
   - Split `Unknown-Site` into hard-negative mutators (`Work` dashboards/stores vs `Shopping`, `AI` platforms vs `Reference`, `News` vs `Reference`, `Social` vs `Entertainment`) and paired direct-technical `Twin Ask` prompts alongside negation prompts.
   - **`M4` (`4a382e9e-6d73-4ea5-a927-b698fd6905b2`) reached `93.3%` (`112/120`)**:
     - `Task Intent`: **`95.8%` (`69/72`)**
     - `Context-Aware Twin Ask`: **`95.8%` (`23/24`)**
     - `Unknown-Site Category`: **`83.3%` (`20/24`)**
     - Per-epoch internal validation (`enable_trainer_internal_eval`): Epoch 0 `25.0%` (`loss 1.924`) → Epoch 1 `91.7%` (`loss 0.157`) → Epoch 2 `90.8%` (`loss 0.093`) → Epoch 3 **`93.3%` (`loss 0.093`)**.
     - Closed **`98.2%`** of the frontier teacher gap (`0.933` vs `0.946` ± `0.021`). Total billed Distil Labs spend across the entire project: **\$2.08**.
5. **Iteration 3 Ablation (`M5`: 2-epoch early stop on `D2`):** Scored `90.0%` (`108/120`), proving the 3rd epoch genuinely improved generalization once `D2` resolved slice under-coverage.
6. **Offline `Q8_0` GGUF Export & Calibration:**
   - Quantized `M4` to `610 MB Q8_0` GGUF (fixing two `transformers 5.x` / `llama.cpp` nuances in [`merge.py`](../distil/scripts/merge.py) and [`qwen3_nothink.jinja`](../distil/scripts/qwen3_nothink.jinja): preserving top-level `rope_theta = 1000000` and prefilling `<think>\n\n</think>\n\n` without Python slice syntax).
   - Verified **100% offline on Apple M4 Metal**: **`112/120` (`93.3%`)** — **0.0 percentage-point quantization loss** vs `bf16` vLLM, **`131 ms`** median latency, and **Expected Calibration Error (`ECE`) improved from `0.053` → `0.037`** via temperature scaling (`T = 1.80` in [`calibration.json`](../distil/runs/calibration.json)).
   - Published on Hugging Face at **[`abrarfahim19/atoshi-decision-qwen3-0.6b-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-qwen3-0.6b-gguf)** (`atoshi-decision-q8_0.gguf`, `lora-adapter/`, `calibration.json`, `qwen3_nothink.jinja`, and full license bundle) so anyone can pull and run offline via `./scripts/fetch-model.sh --all` or `./distil/scripts/serve_offline.sh` with zero Python setup.

---

## 3. How Developers & AI Agents Verify Everything

### Automated End-to-End Check (1 Command)
```bash
./scripts/verify.sh
```

What `./scripts/verify.sh` proves mechanically:
1. **Zero-Warning Build:** `RUSTFLAGS="-D warnings" cargo check --workspace`.
2. **Data Collection & Pause Proof (`external_sensor_ingest_collects_sealed_episodes_and_honors_pause` in [`crates/atoshi/src/server.rs`](../crates/atoshi/src/server.rs)):**
   - Opens a real Unix socket pair, streams an Obsidian focus + 140-keystroke session via the `"sensor"` relay, verifies `accepted: true`, then flips `PAUSED = true` and verifies subsequent frames are rejected (`accepted: false, paused: true`).
   - Flushes `EpisodeBuilder` into an AEAD-sealed `Store`, reads back the decoded `Record` (verifying `keys == 140` and `Intent::Writing`), and inspects raw `.sealed` file bytes on disk to prove **zero cleartext window titles or dropped paused apps exist on disk**.
3. **Compile-Time Privacy Invariants ([`crates/core/tests/invariants.rs`](../crates/core/tests/invariants.rs)):**
   - `core_depends_on_no_os_crate`, `core_opens_no_network_connection`, `the_store_keeps_records_never_signals`, `a_day_file_reveals_no_url_or_title`, `read_answers_carry_no_sites_authors_titles_or_private_time`, `twin_evidence_and_decider_ask_leak_no_sites_or_private_topics`.
4. **System-Prompt Contract Parity:** Verifies `SEMIF_SYSTEM_PROMPT` in Rust matches `distil/dataset/job_description.json` character-for-character and `train.jsonl` ∩ `test.jsonl` = ∅.
5. **Sandbox Dashboard & Export Check:** Renders `atoshi theme cyberpunk` + `atoshi page` + `atoshi export` in a temporary `ATOSHI_DATA_DIR` without touching user data.


---

## 4. v0.2 Multi-Model Scaling Study (`135M` → `1.7B` on `160` 5-Capability Rows)

In v0.2 (`feat/v0.2-twin-intelligence`), we expanded the SemIf contract (`job_description.json` v2) from 3 tasks (`120` test rows) to **5 tasks (`160` shuffled hard-negative test rows)**:
1. `task_intent` (`72` rows, 8-way `A`–`H`)
2. `unknown_site` (`24` rows, 9-way `A`–`I`)
3. `unknown_app` (`16` rows, 9-way `A`–`I` native desktop/CLI auto-labeling)
4. `agent_ask` (`17` strict negation/time-cap constraint rows)
5. `personal_taste` (`31` *"Ask Your Twin"* movie, book, music & builder-archetype inference rows)

Using `zai.glm-5.3-low-thinking` (`96.25%` 2-run teacher ceiling) and two synthetic distillation rounds (`D1_v2` = `2,435` rows → targeted `D2_v2` = **`3,348` validated rows**, `0` malformed), we trained and benchmarked **5 distinct student architectures** across size and family boundaries on Apple M4 Metal:

| Student Model | Params | GGUF Quant & Size | Base (`bf16`) | Tuned (`bf16`) | Apple M4 GGUF Acc | Calibrated `ECE ↓` (`T`) | M4 Median Latency | RSS RAM | Hugging Face Repo |
|---|---:|---|---:|---:|---:|---:|---:|---:|---|
| `SmolLM2-135M-Instruct` | `135M` | `Q8_0` (`138.1 MB`) | 1.3% | 30.6% | 22.5% (`36/160`) | `0.066` (`T=4.00`) | **`40.6 ms`** | `319 MB` | [`v2-smollm2-135m-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-v2-smollm2-135m-gguf) |
| **`Qwen3-0.6B` (Iter 2)** | **`596M`** | **`Q4_K_M` (`378.3 MB`)** | **24.4%** | **90.6%** | **`91.3%` (`146/160`)** | **`0.033` (`T=1.85`)** | **`122.1 ms`** (`84ms` warm) | **`951 MB`** | **[`v2-qwen3-0.6b-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-v2-qwen3-0.6b-gguf)** |
| **`Qwen3-0.6B` (Iter 2)** | **`596M`** | **`Q8_0` (`609.8 MB`)** | **24.4%** | **90.6%** | **`91.9%` (`147/160`)** | **`0.033` (`T=1.85`)** | **`125.8 ms`** | **`1,174 MB`** | **[`v2-qwen3-0.6b-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-v2-qwen3-0.6b-gguf)** |
| `Llama-3.2-1B-Instruct` | `1.23B` | Distil `bf16` vLLM | 20.0% | **88.1%** | — *(Meta gated)* | — | — | — | `62a7a238-a655-488f-94ea-f86e605e719f` |
| `SmolLM2-1.7B-Instruct` | `1.71B` | `Q4_K_M` (`1,005 MB`) | 21.9% | **90.6%** | 70.0% (`112/160`) | `0.076` (`T=1.10`) | `352.6 ms` | `1,580 MB` | [`v2-smollm2-1.7b-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-v2-smollm2-1.7b-gguf) |
| `Qwen3-1.7B` | `1.72B` | `Q4_K_M` (`1,056 MB`) | 71.3% | **90.6%** | **`91.3%` (`146/160`)** | **`0.036` (`T=2.50`)** | `302.8 ms` | `1,621 MB` | [`v2-qwen3-1.7b-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-v2-qwen3-1.7b-gguf) |

### Key Scientific Takeaways

1. **The `0.5B–0.6B` Phase Transition:** At `135M` (`SmolLM2-135M`), 4-way personal-taste prompts reach `54.8%`, yet 8-to-9-way shuffled letter options collapse (`8.3%–20.8%`). Stepping to `Qwen3-0.6B` crosses the multi-hop binding threshold, leaping from `24.4%` base → **`91.9%` (`Q8_0`) / `91.3%` (`Q4_K_M`)** (`100%` on `unknown_app` `16/16` and `100%` on `personal_taste` `31/31`).
2. **Quantization Resilience Across Architectures:** `Qwen3` (`GQA` + `1M` RoPE) preserves **100% of its `bf16` accuracy** in both `Q8_0` (`91.9%`) and `Q4_K_M` (`378 MB`, `91.3%`), whereas `SmolLM2-1.7B` (`MHA`) drops from `90.6%` (`bf16`) to `70.0%` under 4-bit `Q4_K_M`.
3. **Why `Qwen3-0.6B` Beats `1.7B` on the Pareto Frontier:** Targeted data curation (`D2_v2` `3,348` rows) pushed `Qwen3-0.6B` (`147/160`) ahead of `Qwen3-1.7B` (`146/160`) while running **`2.4×` faster** (`125.8 ms` vs `302.8 ms`) in **`378–610 MB`**.
