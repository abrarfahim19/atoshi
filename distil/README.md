# Atoshi × Distil Labs (Going Offline) × Google DeepMind (`gemini-decision-1`)

This package contains the complete dataset, synthetic data configurations, training logs, epoch curves, GGUF quantization scripts, and benchmark suite for Atoshi's calibrated System-One Decision Model.

## Post-Training & Offline Benchmark Results (`120`-row [`dataset/test.jsonl`](dataset/test.jsonl))

| Model / Backend | Params / Size | Held-Out Accuracy (`binary`) | Slice Acc (`Intent` / `Site` / `Ask`) | Calibration (`ECE ↓`) | Median Latency | Mode |
|---|---|---|---|---|---|---|
| Base `Qwen3-0.6B` (Pre-Distillation) | 596M (`bf16`) | 27/120 (**22.5%**) | — | — | — | Baseline |
| Naive Domain / Keyword Rules | — | 53/120 (**44.2%**) | — | 0.103 | `< 1 ms` | Offline |
| Iter 1b: Distil `Qwen3.5-0.8B` (`M2` on `D1` 1,527 rows) | 0.8B | 102/120 (**85.0%**) | 88.9% / 75.0% / 83.3% | — | — | Cloud Eval |
| Iter 1a: Distil `Qwen3-0.6B` (`M1` on `D1` 1,527 rows) | 0.6B | 105/120 (**87.5%**) | 91.7% / 75.0% / 87.5% | 0.046 (`T=2.20`) | 137 ms | Offline `Q8_0` |
| Iter 3 (Ablation): Distil `Qwen3-0.6B` 2-ep (`M5` on `D2`) | 0.6B | 108/120 (**90.0%**) | 91.7% / 79.2% / 95.8% | — | — | Cloud Eval |
| **Iter 2 (Winner): Distil `Qwen3-0.6B` (`M4` on `D2` 2,172 rows)** | **596M (`610 MB Q8_0`)** | **112/120 (`93.3%`)** | **95.8% / 83.3% / 95.8%** | **`0.037` (`T=1.80`, raw `0.053`)** | **131 ms** | **100% Offline (Apple M4 Metal)** |
| Frontier Teacher (`zai.glm-5.3-low-thinking`, 2-run mean) | Frontier | **94.6%** (`92.5%`, `96.7%`) | — | — | — | Teacher Ceiling (**98.2% gap closed**) |
| Google DeepMind `gemini-decision-1` (`POST /v1beta/decisions`) | Cloud API | Opt-in cloud backend (`--gemini`) | — | Calibrated `choice` API | `0` output tokens | Cloud Opt-In |

## Clean Package Layout

```text
distil/
├── dataset/     # Root Distil Labs Dataset: job_description.json, config*.yaml, train.jsonl (12 seeds), test.jsonl (120 eval)
├── scripts/     # build_dataset.py, merge.py, serve_offline.sh, score_and_calibrate.py, analyze_run.py, qwen3_nothink.jinja
├── docs/        # use-case.md (task specification, costly mistakes, Apple Silicon budget)
├── runs/        # Complete lineage & ledger (log.md), calibration.json, teacher-metrics.json, and per-run curves/logs
└── artifacts/   # (gitignored) Local merged & Q8_0 GGUF weights (`atoshi-decision-q8_0.gguf`)
```

## Quickstart (Prebuilt Hugging Face Weights: [`abrarfahim19/atoshi-decision-qwen3-0.6b-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-qwen3-0.6b-gguf))

```bash
# 1. Start the offline 610 MB Q8_0 GGUF server (auto-downloads from Hugging Face if missing; or pass a Distil SLM ID to merge from scratch)
./distil/scripts/serve_offline.sh

# 2. Benchmark & fit calibration temperature T across all 120 test rows (add --gemini with GEMINI_API_KEY for cloud comparison)
python3 distil/scripts/score_and_calibrate.py \
  --save-calibration "$HOME/Library/Application Support/Atoshi/calibration.json"

# 3. Re-generate per-epoch loss/accuracy curves & slice reports from saved Distil logs
python3 distil/scripts/analyze_run.py distil/runs/model-training/iter2-qwen3-0.6b/output
```
