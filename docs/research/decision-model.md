# Decision Model: SemIf, distil labs, and lighter options

_Research note, 2026-11-26. Vocabulary from [GLOSSARY.md](../../GLOSSARY.md). Primary sources only. **[est]** = my arithmetic, not a published number; "unverified" = not confirmed at the source._

## 1. Summary

**SemIf-OpenJev is a method, not a model.** It is a small MIT Python reference: it renders state, question and options into a fixed prompt, runs **one forward pass** of a stock LLM, and takes a softmax over the logits of the letter tokens `A`–`P` ([core.py](https://github.com/TheoLeeCJ/SemIf-OpenJev/blob/main/src/semif_phase1/core.py), [direct.py](https://github.com/TheoLeeCJ/SemIf-OpenJev/blob/main/src/semif_phase1/direct.py)). "Fine-tuning SemIf" therefore means fine-tuning a base model (e.g. Qwen3-0.6B) to answer in that format.

**The light model is weak when frozen.** On SemIf's 3-option benchmark, frozen Qwen3-0.6B scores 0.44 balanced accuracy (chance 0.33) vs 0.81 for Qwen3.5-4B ([RESULTS.md](https://github.com/TheoLeeCJ/SemIf-OpenJev/blob/main/docs/RESULTS.md)). Fine-tuning closes much of the gap, but only on what the training data covers ([Li & Wagle 2026](https://arxiv.org/html/2610.02076)).

**distil labs can't supply the shipped model.** It fine-tunes Qwen3-0.6B from a task description, but self-serve output is a LoRA adapter that **distil labs owns**, licensed for R&D only: no production use, no modification, which includes GGUF conversion ([T&Cs §4.1, §5.5, §5.6](https://www.distillabs.ai/terms-and-conditions)). Use it as an experiment, not as the Decision Model of an MIT/Apache app.

**Recommendation:** rules + Model2Vec on every Episode. Add an on-demand, batched, cached **letter-logit tier via `llama-cpp-2`**: stock Qwen3-0.6B or Qwen3.5-4B for the hackathon, later **our own LoRA on Qwen3-0.6B** trained only on synthetic/public data, so the weights can ship.

## 2. Comparison (state + question + options → probability per option)

| Option | Params | Disk | RAM | Latency / decision on M-series | Accuracy evidence | License | Rust path |
|---|---|---|---|---|---|---|---|
| Model2Vec potion-base-8M + label descriptions | 7.6M, 256-d ([card](https://huggingface.co/minishlab/potion-base-8M)) | 30 MB f32 ([files](https://huggingface.co/minishlab/potion-base-8M/tree/main)) | ~40 MB [est] | µs: 1.13M texts/s on one M3 Pro thread, measured on a different 8M model ([model2vec-rs](https://github.com/MinishLab/model2vec-rs)) | MTEB classification 70.3 vs 69.3 for MiniLM-L6 ([card](https://huggingface.co/minishlab/potion-base-8M), [results](https://github.com/MinishLab/model2vec/blob/main/results/README.md)); no evidence for label-description matching | MIT | model2vec-rs (native) |
| GLiClass modern-base v3.0 | 151M | 606 MB; no ONNX in repo | ~1 GB [est] | No CPU numbers; 54 ex/s on an A6000 | Zero-shot F1 0.558 over 14 datasets; Banking77 0.36 ([card](https://huggingface.co/knowledgator/gliclass-modern-base-v3.0)) | Apache-2.0 | `gliclass-rs` + `ort`, tested on v1/v2 only ([lib.rs](https://lib.rs/crates/gliclass-rs)) |
| GLiClass v4 Edge (Jev-style, calibrated) | 435M (DeBERTa-v3-large) | 647 MB q8 ONNX ([files](https://huggingface.co/knowledgator/gliclass-v4-edge/tree/main/onnx)) | ~1 GB [est] | No CPU numbers; 11 ms on an RTX PRO 6000 | Decision Index skill 47.5, best under 1B ([card](https://huggingface.co/knowledgator/gliclass-v4-edge), [index](https://github.com/apolinario/decision-index)) | Apache-2.0 | `ort` + ONNX; `gliclass-rs` support unverified |
| Fine-tuned encoder (Ettin-32M / ModernBERT-base + head) | 32M / 149M | ~130 / ~600 MB f32 [est] | ≈ disk [est] | None published | BERT trained on synthetic data: 89–92 on AG News vs 95.3 on real data ([Li 2023](https://arxiv.org/html/2310.07849)) | MIT ([Ettin](https://huggingface.co/jhu-clsp/ettin-encoder-32m)) / Apache ([ModernBERT](https://huggingface.co/answerdotai/ModernBERT-base)) | candle (`bert`, `modernbert`) or `ort`; **fixed labels**, so retrain when the user edits Categories |
| SemIf + Qwen3-0.6B, frozen | 0.6B | 397 MB Q4_K_M / 639 MB Q8_0 ([GGUF](https://huggingface.co/unsloth/Qwen3-0.6B-GGUF/tree/main)) | ~0.5–0.7 GB [est] | ~0.1–0.4 s per 200-token prompt on a base M1–M4 [est, §5]; 0.70 s WebGPU on a 3090 ([smoke](https://github.com/TheoLeeCJ/SemIf-OpenJev/blob/main/webgpu-demo/README.md)) | Balanced accuracy 0.44; TypeSafe agreement 0.41 ([RESULTS](https://github.com/TheoLeeCJ/SemIf-OpenJev/blob/main/docs/RESULTS.md)) | Apache-2.0 ([card](https://huggingface.co/Qwen/Qwen3-0.6B)) | `llama-cpp-2` |
| SemIf + Qwen3.5-4B, frozen | 4B (hybrid attention) | 3.0 GB Q4_K_M / 4.6 GB Q8_0 ([GGUF](https://huggingface.co/bartowski/Qwen_Qwen3.5-4B-GGUF/tree/main)) | Peak 2.8 GiB (MLX Q4) to 8.1 GiB (BF16) | ~0.26 s warm, M5, MLX BF16 ([APPLE_SILICON](https://github.com/TheoLeeCJ/SemIf-OpenJev/blob/main/docs/APPLE_SILICON.md)) | Balanced accuracy 0.81; TypeSafe agreement 0.845 vs 0.883 for Jev | Apache-2.0 ([card](https://huggingface.co/Qwen/Qwen3.5-4B)) | `llama-cpp-2` (bundled llama.cpp has `qwen35`) |
| Qwen3-0.6B + LoRA (Li & Wagle; Kev-0.6b) | 0.6B + adapter | ≈ 0.6B row | ≈ 0.6B row | 76 ms on an A5500, FP32 (Li & Wagle); 0.12 s per 5 questions on Apple Silicon ([Kev](https://huggingface.co/jaredpalmer/kev-0.6b)) | Li & Wagle: Banking77 22.2 → 60.5 %, better calibration ([paper](https://arxiv.org/html/2610.02076)). Kev: ≈0.80 accuracy and ≈0.09 ECE in-domain, ≈0.62 on transfer | Li & Wagle: no weights. Kev: Apache-2.0 | Kev needs custom code for its pointer head; a letter-answering LoRA runs in `llama-cpp-2` |
| Jeff-1.1-Qwen-4B ("Releasing the Inner Jev") | 4B + r32 LoRA | ~9 GB bf16 | GPU ≥ 16 GB | 49 ms on an H200; **GPU only** ([repo](https://github.com/j-geuter/Jeff)) | Capability 79.3 vs 80.1 for Jev ([paper](https://arxiv.org/abs/2610.17205)) | **CC BY-NC 4.0** weights, Apache-2.0 code | None |
| distil labs Qwen3-0.6B student | 0.6B + LoRA | Adapter only | ≈ 0.6B row | ≈ 0.6B row | Ranks 5.11 on average among 12 students in the vendor's benchmark ([blog](https://www.distillabs.ai/blog/we-benchmarked-12-small-language-models-across-8-tasks-to-find-the-best-base-model-for-fine-tuning)) | **distil labs owns the weights; R&D only** | Only via LoRA → GGUF, which the licence forbids (§4) |

## 3. SemIf-OpenJev details (commit `23cf1f3`, 2026-09-24)

- **Prompt (`direct-options-v1`):**
  - System: *"Apply the supplied criterion to the supplied evidence. Choose exactly one listed option. Respond with only its uppercase letter, with no explanation or reasoning."*
  - User: JSON `{"evidence": <state>, "criterion": <question>, "options": [{"letter": "A", "description": …}]}`, through the chat template with `enable_thinking=False`.
  - State may be text, an object or an array; 2–16 options per request ([core.py](https://github.com/TheoLeeCJ/SemIf-OpenJev/blob/main/src/semif_phase1/core.py)).
- **Readout:**
  - Full-vocabulary logits at the last position, restricted to the letter token IDs (32, 33, 34… for Qwen, [MLX output](https://github.com/TheoLeeCJ/SemIf-OpenJev/blob/main/docs/media/openjev-mlx-results.jsonl)), then softmax. No tokens are generated.
  - It checks that each letter is exactly one token and doesn't change tokenization ([direct.py](https://github.com/TheoLeeCJ/SemIf-OpenJev/blob/main/src/semif_phase1/direct.py)).
  - The llama.cpp backend also reports `allowed_token_mass`, a free "off-script" signal ([llamacpp_backend.py](https://github.com/TheoLeeCJ/SemIf-OpenJev/blob/main/src/semif_phase1/llamacpp_backend.py)).
- **Calibration:**
  - One temperature `T` per workload; the argmax never changes. On WANLI, ECE fell from 0.208 to 0.069 at T = 2.5 ([CALIBRATION.md](https://github.com/TheoLeeCJ/SemIf-OpenJev/blob/main/docs/CALIBRATION.md)).
  - Raw probabilities are "not calibrated confidence", so Atoshi fits one `T` per decision.
  - Reversing option order flipped 10/36 cases for the 4B model ([RESULTS.md](https://github.com/TheoLeeCJ/SemIf-OpenJev/blob/main/docs/RESULTS.md)): shuffle options in training data.
- **Apple Silicon:**
  - Backends are MLX (accepts **only `qwen3_5` checkpoints**, [mlx_backend.py](https://github.com/TheoLeeCJ/SemIf-OpenJev/blob/main/src/semif_phase1/mlx_backend.py)) and PyTorch MPS. Qwen3-0.6B was only timed in WebGPU.
  - M5 Max, 4B, ~140 tokens: warm decisions take 0.05–0.19 s.
  - Quantization ([results/mlx](https://github.com/TheoLeeCJ/SemIf-OpenJev/blob/main/results/mlx/README.md)): Q8 scores 0.82 authored balanced accuracy at 4.7 GiB peak and changes 6/252 decisions vs BF16; Q4 scores 0.79 at 2.8 GiB and changes 20/252.
- **Prefix reuse:**
  - The state comes first, so one long state is prefilled once and branched across questions. On the M5 Max that gave **7.1×** (serial) and **10.6×** (parallel), changing 3/777 decisions, all 0.5/0.5 ties.
  - Qwen3.5's hybrid memory supports neither sequence copies nor tail removal, so the llama.cpp backend saves and restores the whole sequence state.
  - **Atoshi's shape is the reverse** (fixed question and options, many short Episodes). Put the options first and the Episode last, and reuse the options prefix; this needs re-measuring. Qwen3-0.6B uses plain attention, so cheap `seq_cp`/`seq_rm` works.
- **Fine-tuned weights:** Torch loads any local HF directory; llama.cpp loads any GGUF with a matching tokenizer. The repo has **no LoRA loading**, so merge first, or load the adapter directly in llama.cpp (§5).
- **Licences:** SemIf code MIT. Qwen3-0.6B, Qwen3.5-4B and MiniCPM5-2B Apache-2.0 ([THIRD_PARTY](https://github.com/TheoLeeCJ/SemIf-OpenJev/blob/main/THIRD_PARTY.md), model cards).
- **Topic limit:** 469 Topics is more than 16 options, so Model2Vec shortlists ~8 plus "none of these".

## 4. distil labs, and training without user data

- **Task:**
  - Classification is a `question-answering` task whose answer is one label from a fixed set. Labels and definitions go in `task_description`, plus "Answer with the label only." ([task selection](https://www.distillabs.ai/docs/build/task-selection/)). Scored by exact match ([metrics](https://www.distillabs.ai/docs/reference/metrics/)).
  - A per-row system prompt (`base.variable_system_prompt`) can list lettered options ([system prompts](https://www.distillabs.ai/docs/reference/system-prompts/)). Nothing on logprobs or calibration.
- **Students** ([list](https://www.distillabs.ai/docs/reference/supported-models/)): Qwen3 0.6B / 1.7B / 4B / 8B; Qwen3.5 0.8B–9B; Llama-3.2 1B (default) / 3B; Gemma-3 270m / 1b / 4b; SmolLM2 135M / 1.7B; LFM2 350M–2.6B. No encoders.
- **Inputs:** `config.yaml` + `job_description.json` + optional train/test JSONL. No minimum row count. It can run zero-shot from the description, generating 10k synthetic rows by default; a 100–1,000-row test set is recommended ([dataset](https://www.distillabs.ai/docs/build/dataset/overview/), [synthetic](https://www.distillabs.ai/docs/build/synthetic-data/)).
- **Runs in their cloud.** The task description goes into every teacher prompt; providers are unnamed; on-prem is enterprise-only ([security](https://www.distillabs.ai/security)). Acceptable only because no user data is uploaded.
- **Workflow and time:** the `distil` CLI, ending with `distil slm download`. Training "takes hours"; do a smoke run first ([CLI skill](https://raw.githubusercontent.com/distil-labs/distil-cli-skill/main/skills/distil-cli/operations/train-model.md)). Room for 1–2 iterations in 24h.
- **Export:** a **LoRA adapter only** ("does not include base model weights"). vLLM is the only supported server; "Ollama is not supported"; no GGUF or merged export ([local deployment](https://www.distillabs.ai/docs/deployment/local-deployment/)).
- **Licence (T&Cs 2026-10-27):**
  - Distil Labs is "sole owner of … the Trained Model, including … model weights" (§4.1).
  - Self-serve is an R&D licence: no "use in production" (§5.5), no right to "translate … modify, adapt" (§5.6).
  - The base model's licence also applies (§5.8) ([T&Cs](https://www.distillabs.ai/terms-and-conditions)). Pricing says "non-commercial model license" ([pricing](https://www.distillabs.ai/pricing)).
- **Price:** $50 free credit for 30 days, no card. Training Qwen3-0.6B costs $0.10 per 1M tokens; the gpt-oss-120b teacher costs $1.80 per 1M ([billing](https://www.distillabs.ai/docs/getting-started/billing/)).
- **Plugs into letter-logit readout?** Technically yes: make the labels `A`–`P` with a per-row options prompt, convert the PEFT adapter with llama.cpp's `convert_lora_to_gguf.py`, and load it with `llama_adapter_lora_init`. But conversion is "translate" (§5.6) and shipping is "production" (§5.5). **Use it only to measure how much fine-tuning helps.**
- **Shippable alternatives:**
  - Our own LoRA on Qwen3-0.6B (Apache-2.0) with PEFT or `mlx-lm`. `mlx_lm.fuse` exports GGUF only for Llama/Mistral/Mixtral ([LORA.md](https://github.com/ml-explore/mlx-lm/blob/main/mlx_lm/LORA.md)), so convert with llama.cpp.
  - The Jeff recipe (Apache-2.0 code; r32 LoRA + decision head, [repo](https://github.com/j-geuter/Jeff)). Its DecisionBank data has 28 mixed licences, some research-only ([dataset](https://huggingface.co/datasets/jgeuter/DecisionBank)).
  - Kev-0.6b (Apache-2.0), or a fine-tuned encoder.
  - Training cost: a 0.6B LoRA took 11 min on 4×A100 (Li & Wagle).
- **Training without user data is viable, within limits:**
  - Topic-like, objective tasks lose least on synthetic data; across 10 tasks the average gap to real data is 16.9 F1 ([Li 2023](https://arxiv.org/html/2310.07849)).
  - Fine-tuning "teaches what it covers", including format and length ([Li & Wagle](https://arxiv.org/html/2610.02076)), so generated rows must look exactly like Episode state.
  - The teacher sees only label descriptions and public seeds. Drop sensitive Topics ([browsing-meaning §4](browsing-meaning.md)). Hand-check ~300 public rows per decision for evaluation and for fitting `T`.

| Decision | State (input) | Options | Public seeds for the teacher |
|---|---|---|---|
| Category of an unknown site | `{domain, title, app}` | Our ~12 Categories + Other | [UT1](https://github.com/olbat/ut1-blacklists) domains (CC BY-SA) mapped to Categories; teacher writes realistic titles |
| Content Type fallback | `{domain, path_shape, title}` | 9 Content Types + Unknown | URL rules ([browsing-meaning §3](browsing-meaning.md)) and IAB Form Factor names; teacher writes titles |
| Topic of a page title | `{title, category}` | Model2Vec top 8 + None of these | [Topics taxonomy v2](https://github.com/patcg-individual-drafts/topics/blob/main/taxonomy_v2.md) names; teacher writes titles per topic plus near-miss negatives |

Row shape: `{"state":{"domain":"lobste.rs","title":"Why Rust async is hard"},"question":"Which Category fits this site?","options":[…],"label":"forum"}`, with option order shuffled per row.

## 5. Rust integration

| | llama-cpp-2 0.1.162 | Own C shim over llama.cpp | candle 0.11.1 | mistral.rs |
|---|---|---|---|---|
| Raw last-position logits | `get_logits_ith(i) -> &[f32]` ([docs](https://docs.rs/llama-cpp-2/latest/llama_cpp_2/context/struct.LlamaContext.html)) | `llama_get_logits_ith` ([llama.h](https://github.com/ggml-org/llama.cpp/blob/cd959bae99ff4bed22bef2604f45241c09bbb8c8/include/llama.h)) | `forward` returns the vocab tensor | Unverified |
| Prefix reuse | `kv_cache_seq_cp/rm`, `state_seq_get/set_data_ext` | `llama_memory_seq_rm/cp`, `llama_state_seq_*` | Manual KV cache | Paged attention ([README](https://github.com/EricLBuehler/mistral.rs)) |
| LoRA at runtime | `lora_adapter_set` | `llama_adapter_lora_init`, `llama_set_adapters_lora` | No | LoRA / X-LoRA |
| Qwen3 / Qwen3.5 | Both: bundled llama.cpp (2026-11-04) has `qwen3` and `qwen35` ([arch](https://github.com/ggml-org/llama.cpp/blob/cd959bae99ff4bed22bef2604f45241c09bbb8c8/src/llama-arch.cpp)) | Both | `qwen3`, `quantized_qwen3`; **no Qwen3.5** ([models](https://github.com/huggingface/candle/tree/main/candle-transformers/src/models)) | Both |
| Metal / Linux CPU | `metal` feature / default | CMake `GGML_METAL` | `metal` feature / default | Yes / yes |
| Build and dependencies | Builds llama.cpp with `cmake` + `cc`, no bindgen; runtime deps enumflags2, thiserror, tracing ([Cargo.toml](https://github.com/utilityai/llama-cpp-rs/blob/main/llama-cpp-2/Cargo.toml), [sys](https://github.com/utilityai/llama-cpp-rs/blob/main/llama-cpp-sys-2/Cargo.toml)); "does not follow semver meaningfully" ([README](https://github.com/utilityai/llama-cpp-rs)) | Fewest crates; ~10 hand-written unsafe FFI calls | Pure Rust; large crate graph | Built on candle; server-sized |

- **Pick `llama-cpp-2`**, pinned exactly, with a C shim as fallback. The tokenizer is in the GGUF (`llama_tokenize`), so no `tokenizers` crate.
- **Flow:**
  1. Hand-render ChatML, including Qwen3's empty `<think></think>` block; check it once against the reference template.
  2. Decode the options prefix on sequence 0.
  3. Per Episode, `seq_cp` the prefix and decode only the suffix, with logits for the last token only.
  4. Read the letter IDs and apply `softmax/T`.
- **Binary size:** no source publishes it for static libllama + ggml-metal. Measure.
- **Latency [est]:** llama.cpp prompt processing for 7B Q4_0 runs at 108–118 tok/s on a base M1 and 221 on a base M4 ([#4167](https://github.com/ggml-org/llama.cpp/discussions/4167)). Qwen3-0.6B has ~0.44B non-embedding params ([card](https://huggingface.co/Qwen/Qwen3-0.6B)); at 5–10× faster that gives **~0.1–0.4 s per 200-token prompt** and ~20–150 ms per 40-token cached suffix. A community 0.6B fine-tune reports ~85 ms/case on a base M1 under MLX ([TinyJev](https://huggingface.co/AnkitAI/TinyJev-0.6B), self-reported).
- **KV cache [est]:** 2 × 28 layers × 8 KV heads × 128 dims × 2 bytes ≈ **112 KiB per token**, or 112 MiB at 1k context.

## 6. Recommended tiered design and the 24h cut

| Tier | Runs on | What | Resident RAM | CPU |
|---|---|---|---|---|
| 0 Rules | Every Episode | UT1 domain → Category; URL rules → Content Type; app rules | < 10 MB | µs |
| 1 Model2Vec | Every Episode with a title | Title vs label descriptions → Topic top 8 and Content Type fallback; confidence = top-2 margin, scaled by `T` | ~40 MB | < 1 ms |
| 2 Letter-logit LLM | Queue: unknown domains and low-margin tier-1 results | Decision Model calls, cached **per domain** (Category) and **per title hash** (Topic) | 0 idle; ~0.6 GB for seconds (0.6B Q4_K_M) | Batched when idle or on AC power (e.g. every 15 min); unloaded after 60 s |

**Budget:** under 60 MB resident and under 1 % average CPU; tier 2 peaks at ~0.6 GB, or ~3 GB with the 4B model. Each Lens pins the Decision Model version and can re-run over history; Agents see only Twin and Taste aggregates.

**Build in the 24h:**
- A `DecisionModel` trait, `decide(state, question, options) -> Vec<(id, p)>`, with two implementations: `Embed` (model2vec-rs) and `LetterLogits` (llama-cpp-2, Metal).
- Tiers 0–1 run live; tier 2 handles only unknown-domain Category, batched and cached.
- Choose stock **Qwen3-0.6B Q8_0** or **Qwen3.5-4B Q4_K_M** by config, after a one-hour eval on ~100 hand-labelled public examples.
- Stretch: one distil labs Qwen3-0.6B run on the free credit, only to measure fine-tuning lift. Not shipped.

**Later:**
- Our own Qwen3-0.6B LoRA (§4), shipped as a swappable GGUF adapter.
- Per-decision `T`, with the one-tap check-in as a local recalibration signal.
- Linux CPU benchmarks.
- GLiClass v4 Edge via `ort` as an alternative tier 2.

## 7. Risks and unknowns

- **Untested on our labels.** Every accuracy number here comes from other tasks, so build the eval set first.
- **Frozen 0.6B is weak** (0.44). Without a LoRA, tier 2 may need the 4B model, which is not "very light".
- **Option order and quantization flip close decisions** (Q4 changed 20/252). Calibrate per decision and re-check after changing quantization.
- **Licences:** distil labs output can't ship; DecisionBank is mixed / research-only; Jeff weights are non-commercial. Teacher terms for training on outputs are unchecked; an open-weight teacher avoids the question.
- **Unmeasured:** Apple Silicon latency and RAM for 0.6B are estimates (no published llama.cpp Qwen3-0.6B Apple benchmark found), and so are `llama-cpp-2`'s binary size and build time.
- **The Rust prompt must match the reference chat template**, since SemIf checks tokenization boundaries.
- **Self-reported or summarised numbers:** GLiClass, Kev and TinyJev figures are from model cards, and the distil labs rank is from its own blog. Several card numbers were read through a summarising fetch.
- **The Topics taxonomy is frozen** after the API's retirement ([browsing-meaning §3](browsing-meaning.md)).

## 8. Sources

- **SemIf-OpenJev** at commit `23cf1f3`: https://github.com/TheoLeeCJ/SemIf-OpenJev (README; docs/{METHOD,RESULTS,APPLE_SILICON,MLX,CALIBRATION}.md; results/mlx/README.md; src/semif_phase1/*.py; manifests/models.json)
- **Papers:** Geuter et al. 2026, *Releasing the Inner Jev*, https://arxiv.org/abs/2610.17205 · Li & Wagle 2026, *LLM-as-Jev*, https://arxiv.org/abs/2610.02076 · Li et al. 2023, synthetic data for text classification, https://arxiv.org/abs/2310.07849 · GLiClass, https://arxiv.org/abs/2508.07662
- **distil labs:** https://www.distillabs.ai/docs/ (task-selection, metrics, system-prompts, supported-models, dataset, synthetic-data, local-deployment, billing); [T&Cs](https://www.distillabs.ai/terms-and-conditions); [pricing](https://www.distillabs.ai/pricing); [security](https://www.distillabs.ai/security)
- **Runtimes:** https://github.com/utilityai/llama-cpp-rs · https://github.com/ggml-org/llama.cpp (commit `cd959ba`) · https://github.com/huggingface/candle · https://github.com/EricLBuehler/mistral.rs · https://github.com/MinishLab/model2vec-rs · https://github.com/ml-explore/mlx-lm
- **Model cards:** linked inline in §2.
