# Ship Decision Model weights trained strictly on synthetic data under clear licenses

The Decision Model has three local tiers plus one opt-in cloud backend:

1. **Deterministic TSV rules & heuristics** (`data/*.tsv`, `Intent::heuristic`) — `< 1 µs`, zero model files.
2. **Model2Vec static embeddings** (`potion-base-8M`, `~8 MB` quantized in-process) — `< 1 ms`, zero neural compute.
3. **Offline Distil Labs SLM (`Qwen3-0.6B`, `610 MB Q8_0` GGUF)** — post-trained on 2,172 synthetic SemIf examples (`93.3%` held-out accuracy, `T = 1.80`, `ECE = 0.037`) and served locally over loopback (`llama-server` HTTP, zero C++ FFI in `core`). No user data is ever uploaded to train anything. Published at [`abrarfahim19/atoshi-decision-qwen3-0.6b-gguf`](https://huggingface.co/abrarfahim19/atoshi-decision-qwen3-0.6b-gguf) for non-commercial prototyping and R&D under the Distil Labs R&D Model License (§2.2–2.3), retaining `LICENSE`, `STUDENT_LICENSE` (Apache-2.0), and `TEACHER_LICENSE` (MIT).
4. **Opt-in Google `gemini-decision-1`** (`POST /v1beta/decisions`) — disabled by default (`auto` stays 100% offline); when explicitly selected by the user (`atoshi backend gemini`), window titles and raw hosts are redacted (`redact_titles = true`) before leaving the machine.

Details and empirical verification: [MODEL_AND_VERIFICATION.md](../MODEL_AND_VERIFICATION.md) and [decision-model research](../research/decision-model.md).

## Considered Options

- **Distil Labs post-trained `Qwen3-0.6B` (`Q8_0` GGUF via `llama.cpp`):** Chosen default offline SLM (`93.3%`, `131 ms` median on Apple Silicon, R&D/prototyping distribution permitted with bundled license notices). For commercial production redistribution without R&D restrictions, the exact synthetic dataset in `distil/dataset/` can also fine-tune base Apache-2.0 `Qwen3-0.6B` directly.
- **Jeff 1.1 weights ("Releasing the Inner Jev"):** CC BY-NC 4.0 and GPU-only (`4B`–`8B`).
- **Always-on hosted classifier without redaction:** Rejected because default operation must never send window titles or URLs off the machine.
