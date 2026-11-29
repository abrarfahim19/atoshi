# atoshi-decision

Entry: B (upload `distil/atoshi-decision`: 12 gold seeds, 120 shuffled hard-negative test rows)   ·   Backend: CLI
Task type: `question-answering` (SemIf single-letter `A`–`P` System-One Decision Model)
Teacher: `zai.glm-5.3-low-thinking` (`llm_num_parallel_requests: 32`)
Student(s): `Qwen3-0.6B` (596M), `Qwen3.5-0.8B`, `Qwen3.5-2B` (`enable_trainer_internal_eval: true`, `logging_steps: 0.05`)
Metric: `binary` (exact match on uppercase option letter), alongside `llm-as-a-judge` (`zai.glm-5.3-low-thinking`)
Budget: up to $50 of $200.00 balance (4–6 iterations)   ·   Actual billed spend: **$2.08** (live balance **$197.92**; dry-run sum $18.67)
Run sizes: smoke 128 rows, first train set 1,500 rows, top-up 600 rows
Scope: `distil/use-case.md` (72 multi-Episode Task Intent rows across 8 classes, 24 Unknown-Site Category rows across 9 classes, 24 conditional Twin Ask rows)

Phase status: 0 done · 1 done · 2 done (job_description v1 frozen) · 3 done · 4 done (**target reached**: `0.933` within `±0.021` noise of `0.946` teacher, **98.2% gap closed**) · 5 done (offline `Q8_0` GGUF served & calibrated)
Root Dataset: `dc526293-ba07-44ec-8dea-de630c498e78`
Test set: `dc526293-ba07-44ec-8dea-de630c498e78` (120 rows: `task_intent` 72, `unknown_category` 24, `twin_ask` 24)
Target: 0.946 (`zai.glm-5.3-low-thinking` mean) · Teacher score: 0.925, 0.967 (ref-free judge: 0.983, 0.992) · Noise: evaluation ±0.021 · Base student: 0.242 (`Qwen3-0.6B`), 0.383 (`Qwen3.5-0.8B`)
Naive Heuristic Baseline: 0.442 (53/120)
Best model: **`4a382e9e-6d73-4ea5-a927-b698fd6905b2`** (`M4` `Qwen3-0.6B` Iteration 2: **`0.933` binary / `112/120`**, `0.933` judge, `0.917` ref-free, **98.2% gap closed**) · Best Dataset: **`ff5e9fab-b6bd-4515-b80d-850a8ea02609`** (`D2`, 2,172 train rows)

## Rules
- 2026-11-28: Follow `distil/hackathon.md` + `distil-cli` rules: `llm_num_parallel_requests: 32`, `zai.glm-5.3-low-thinking` teacher & judge, price every billed job with `--dry-run` first, inspect smoke rows directly (`0` malformed), and enable `enable_trainer_internal_eval: true` + `logging_steps: 0.05` so epoch-by-epoch training loss and validation accuracy are captured in `job.log`.

## Lineage

| # | Entity | Id | Parent | What it is | Dry-Run $ | Status |
|---|---|---|---|---|---|---|
| D0 | Dataset (upload) | `dc526293-ba07-44ec-8dea-de630c498e78` | none | 12 gold seeds + 120 shuffled hard-negative test rows, job_description v1 | 0.00 | JOB_SUCCESS |
| TE1 | TeacherEvaluation | `01403041-4142-492f-bc67-c512a4d71a47` | D0 | `zai.glm-5.3-low-thinking` round 1, run 1 | 0.59 | binary 0.925 (ref-free 0.983) |
| TE2 | TeacherEvaluation | `fc0becfa-7934-462c-8ef2-29184ca340bb` | D0 | `zai.glm-5.3-low-thinking` round 1, run 2 | 0.59 | binary 0.967 (ref-free 0.992) |
| S1 | Dataset (synthgen smoke) | `9910663d-bda7-4194-ae8e-fc78899085a7` | D0 | 128-row smoke: 155/181 accepted (85.6%), 0 malformed, balanced A–H & slices | 0.64 | JOB_SUCCESS |
| D1 | Dataset (synthgen full-1) | `7a6036ad-d066-45fd-b1d9-e8f73fbc6598` | D0 | 1,515 validated synthetic rows (+12 seeds = 1,527 train rows) | 7.39 | JOB_SUCCESS |
| M1 | SLM (`Qwen3-0.6B`) | `ee4eeb6d-37a6-4421-9d14-7b95f87f0663` | D1 | Iteration 1a: `Qwen3-0.6B`, 3 ep, batch 16, lr 2e-4, cosine (98s) | 0.31 | **binary 0.875** (base 0.242) |
| M2 | SLM (`Qwen3.5-0.8B`) | `2ee9fc0d-529a-4218-807f-334cf1def749` | D1 | Iteration 1b: `Qwen3.5-0.8B`, 3 ep, batch 16, lr 2e-4, cosine (363s) | 0.31 | **binary 0.850** (base 0.383) |
| M3 | SLM (`Qwen3.5-2B`) | `e41517a6-6f19-4609-836c-6f5475634ea3` | D1 | Iteration 1c: `Qwen3.5-2B`, 3 ep, batch 16, lr 2e-4, cosine | 0.77 | JOB_RUNNING (side size check) |
| D2 | Dataset (synthgen iter2) | `ff5e9fab-b6bd-4515-b80d-850a8ea02609` | D1 | Iteration 2 targeted top-up: +645 validated rows (`2,172` total, 0 malformed) | 8.02 | JOB_SUCCESS |
| M4 | SLM (`Qwen3-0.6B`) | `4a382e9e-6d73-4ea5-a927-b698fd6905b2` | D2 | **Iteration 2 (Winner)**: `Qwen3-0.6B`, 3 ep on `D2` (`2,172` rows, 142s) | 0.43 | **binary 0.933** (base 0.225) |
| M5 | SLM (`Qwen3-0.6B`) | `41115310-866e-4fb8-908d-6f43cc39ce51` | D2 | Iteration 3 (Ablation): `Qwen3-0.6B`, 2 ep early-stop on `D2` (96s) | 0.29 | **binary 0.900** (base 0.242) |

## Ledger

| Iter | Model | Dataset | Train rows | Base `binary` | Tuned `binary` | Ref-Free Judge | Slice Acc (`Intent` / `Site` / `Ask`) | Peak Internal Eval | Gap Closed | Decision |
|---|---|---|---|---|---|---|---|---|---|---|
| 1a | `M1` (`Qwen3-0.6B`) | `D1` | 1,527 | 0.242 | 0.875 | 0.892 | 91.7% / 75.0% / 87.5% | Ep 2: 0.883 (`eval_loss` 0.179) | 89.9% | Best Iter-1 `<1B` student (beat `0.8B`, 3.7x faster) |
| 1b | `M2` (`Qwen3.5-0.8B`) | `D1` | 1,527 | 0.383 | 0.850 | 0.858 | 88.9% / 75.0% / 83.3% | Ep 1: 0.883 (`eval_loss` 0.177) | 83.0% | Superseded by `M1` (`Qwen3-0.6B`) |
| **2** | **`M4` (`Qwen3-0.6B`, 3ep)** | **`D2`** | **2,172** | **0.225** | **`0.933` (112/120)** | **0.917** | **95.8% / 83.3% / 95.8%** | **Ep 3: `0.933` (`eval_loss` 0.093)** | **98.2%** | **KEEP — Target reached (beat `TE1` 0.925, within `±0.021` of `0.946` teacher)** |
| 3 | `M5` (`Qwen3-0.6B`, 2ep) | `D2` | 2,172 | 0.242 | 0.900 (108/120) | **0.925** | 91.7% / 79.2% / 95.8% | Ep 2: 0.892 (`eval_loss` 0.118) | 93.5% | Ablation: 3rd epoch helped once `D2` fixed coverage (`0.933` vs `0.900`) |

## Log

- **2026-11-28 18:18**: Configured `job_description.json` (v1), `config.yaml` (`Qwen3-0.6B`), `config-0.8b.yaml` (`Qwen3.5-0.8B`), and `config-2b.yaml` (`Qwen3.5-2B`) with `enable_trainer_internal_eval: true`, `logging_steps: 0.05`, `cosine` LR schedule, 2 positive exemplars/call, and LLM validator. Verified naive domain/keyword baseline on 120-row `test.jsonl` = **0.442 (53/120)**.
- **2026-11-28 20:09**: Iteration 1 error analysis (`M1` `Qwen3-0.6B` = `0.875`, `M2` `Qwen3.5-0.8B` = `0.850`) isolated two root causes: (1) `Unknown-Site Category (9-way)` at `75.0%` due to a single shared mutator across 9 classes, and (2) a `Twin Ask` shortcut (`87.5%`) where `D1` only generated break/negation constraints so the student over-selected minority hobby distractors on direct engineering questions.
- **2026-11-28 20:20**: Generated Iteration 2 targeted top-up `D2` (`ff5e9fab-b6bd-4515-b80d-850a8ea02609`, +645 validated rows = `2,172` total, `0` malformed) with split 9-way `Unknown-Site` hard negatives and paired direct-technical vs strict-negation `Twin Ask` look-alikes.
- **2026-11-28 21:08**: **`M4` (`4a382e9e-6d73-4ea5-a927-b698fd6905b2`, `Qwen3-0.6B` 3 epochs on `D2`) hit `0.933` (`93.3%`, `112/120`)** — lifting `Task Intent` to **95.8% (`69/72`)**, `Twin Ask` to **95.8% (`23/24`)**, and `Unknown-Site Category` to **83.3% (`20/24`)**, cutting `eval_loss` from `0.217` to `0.093`, and closing **98.2%** of the gap to the `zai.glm-5.3` frontier teacher (`0.946`). `M5` (2-epoch ablation) scored `0.900`, proving Epoch 3 generalized cleanly once `D2` fixed coverage. Stop condition reached (`0.933` within `±0.021` noise of `0.946` target).
- **2026-11-28 21:11**: Merged `M4` LoRA adapter and quantized to `distil/artifacts/atoshi-decision-q8_0.gguf` (`610 MB`). Verified 100% offline serving on Apple M4 Metal via `llama-server` (`127.0.0.1:8080`): **112/120 (`93.3%`) exact match** (zero quantization loss vs `bf16` vLLM), fitted SemIf calibration temperature **`T = 1.80`** (`ECE` improved from `0.053` -> **`0.037`**), **`131 ms`** median latency. Sent positive `distil feedback` report with two GGUF conversion notes (`transformers 5.x` nested `rope_theta` and `minja` template compatibility).

---

## Phase v0.2 — Multi-Model Scaling, Native-App Auto-Labeling & "Ask Your Twin" (`160` Held-Out Rows)

- **Expanded Scope (`job_description.json` v2, 5 capabilities, `16` gold seeds, `160` shuffled hard-negative test rows):**
  1. `task_intent` (`72` rows, 8-way `A`–`H`)
  2. `unknown_site` (`24` rows, 9-way `A`–`I`)
  3. `unknown_app` (`16` rows, 9-way `A`–`I` native desktop/CLI apps + OS lock-screen filtering)
  4. `agent_ask` (`17` strict situational constraint rows)
  5. `personal_taste` (`31` "Ask Your Twin" movie, book, music, focus & builder-archetype inference rows)
- **Teacher Ceiling (`zai.glm-5.3-low-thinking` on `D0_v2` `5b2f9110-bd21-40db-a8d8-6d9ace187ae9`):**
  - `TE1_v2` (`1653dbb1-f27a-4589-9ef4-e58d8cc31d63`): `binary = 0.96875` (`155/160`), `ref-free = 1.000`
  - `TE2_v2` (`3ca37bf6-ea5f-4faa-8f76-30c8627e761d`): `binary = 0.95625` (`153/160`), `ref-free = 0.99375`
  - **Mean v0.2 Teacher Ceiling = `0.9625` (`96.25%` ± `0.006`)** · Naive Domain/Keyword Rules = **`0.456` (`73/160`, `45.6%`, `ECE=0.150`)**.

### v0.2 Lineage

| # | Entity | Id | Parent | What it is | Dry-Run \$ | Result |
|---|---|---|---|---|---:|---|
| D0_v2 | Dataset | `5b2f9110-bd21-40db-a8d8-6d9ace187ae9` | none | 16 gold seeds + 160 shuffled 5-capability test rows (v2 contract) | 0.00 | JOB_SUCCESS |
| TE1_v2 | TeacherEval | `1653dbb1-f27a-4589-9ef4-e58d8cc31d63` | D0_v2 | `zai.glm-5.3-low-thinking` run 1 | 0.90 | binary `0.9688` (ref-free `1.000`) |
| TE2_v2 | TeacherEval | `3ca37bf6-ea5f-4faa-8f76-30c8627e761d` | D0_v2 | `zai.glm-5.3-low-thinking` run 2 | 0.90 | binary `0.9563` (ref-free `0.9938`) |
| S1_v2 | Dataset | `ca6c889c-f804-4d45-8683-fe0bd8991af2` | D0_v2 | 128-row smoke: 147 accepted, 0 malformed | 0.61 | JOB_SUCCESS |
| D1_v2 | Dataset | `19f0a01f-e95c-407b-b327-8b00aae3cd5f` | D0_v2 | Iteration-1 synthetic train set: `2,435` validated rows (`0` malformed) | 11.33 | JOB_SUCCESS |
| V2_M1 | SLM (`SmolLM2-135M-Instruct`) | `077ba063-e589-40e9-ba98-03a470b363da` | D1_v2 | Nano lower-bound (`135M`), 4 ep, lr `3e-4` | 0.72 | binary `0.3063` (base `0.0125`), `Q8_0` `138 MB` @ `40.6 ms` |
| V2_M2 | SLM (`Qwen3-0.6B`) | `dfb650fd-28a4-422d-8579-4485f9b208fc` | D1_v2 | Sweet-spot Iter 1 (`0.6B`), 3 ep, lr `2e-4` | 0.54 | binary `0.8750` (base `0.2438`), `Q4_K_M` **`90.6%`** (`145/160`) |
| V2_M3 | SLM (`Llama-3.2-1B-Instruct`) | `62a7a238-a655-488f-94ea-f86e605e719f` | D1_v2 | Cross-family Meta Llama (`1.2B`), 3 ep, lr `2e-4` | 0.54 | binary **`0.8813`** (base `0.2000`, ref-free `0.9125`) |
| V2_M4 | SLM (`Qwen3-1.7B`) | `f9577877-ceef-44a8-acd7-36333ceb4f52` | D1_v2 | Pro local (`1.7B`), 3 ep, lr `1.5e-4` | 1.35 | binary **`0.9063`** (base `0.7125`), `Q4_K_M` **`91.3%`** (`146/160`) @ `302.8 ms` |
| D2_v2 | Dataset | `4c29796f-eda1-4195-8bc7-2d3a1570a977` | D1_v2 | Iteration-2 targeted top-up (`+913` multi-class rows = **`3,348` total**, `0` malformed) | 13.27 | JOB_SUCCESS |
| **V2_M5** | **SLM (`Qwen3-0.6B`, Iter 2)** | **`368a3076-e357-4b4a-acda-71896ab2bada`** | **D2_v2** | **Winner (`0.6B` on `3,348` rows, 3 ep, `train_loss=0.0527`)** | **0.74** | **binary `0.9063` (`ref-free 0.9375`), `Q8_0` `91.9%` (`147/160`, `ECE=0.0326`) @ `125.8 ms`** |
| V2_M6 | SLM (`SmolLM2-1.7B-Instruct`) | `899d4946-f08b-4031-b170-7e82897d28d7` | D2_v2 | Cross-family Apache-2.0 `LlamaForCausalLM` (`1.7B`), 3 ep | 1.84 | binary **`0.9063`** (base `0.2188`, ref-free `0.9188`), `Q4_K_M` `70.0%` @ `352.6 ms` |

### Published Hugging Face Model Family (`abrarfahim19/*`)

1. [`abrarfahim19/atoshi-decision-v2-smollm2-135m-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-v2-smollm2-135m-gguf) — `138.1 MB` `Q8_0` (`40.6 ms` M4, `319 MB` RSS; Nano baseline)
2. **[`abrarfahim19/atoshi-decision-v2-qwen3-0.6b-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-v2-qwen3-0.6b-gguf)** — **`378.3 MB` `Q4_K_M` (`91.3%`, `122.1 ms`) & `609.8 MB` `Q8_0` (`91.9%`, `125.8 ms`, `ECE=0.0326`, `100%` on Native Apps & Personal Taste)**
3. [`abrarfahim19/atoshi-decision-v2-smollm2-1.7b-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-v2-smollm2-1.7b-gguf) — `1.0 GB` `Q4_K_M` (`90.6%` `bf16` / `70.0%` 4-bit; cross-family quantization study)
4. [`abrarfahim19/atoshi-decision-v2-qwen3-1.7b-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-v2-qwen3-1.7b-gguf) — `1,056.1 MB` `Q4_K_M` (`91.3%`, `ECE=0.0355`, `302.8 ms`; Pro tier)
5. [`abrarfahim19/atoshi-decision-qwen3-0.6b-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-qwen3-0.6b-gguf) — v0.1 baseline (`93.3%` on 120-row v1 benchmark)
