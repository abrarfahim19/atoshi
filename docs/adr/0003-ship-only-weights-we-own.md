# Ship only Decision Model weights we may redistribute, trained without user data

The Decision Model has three tiers: rules, Model2Vec, and on demand a SemIf-style letter-logit model run through llama.cpp. Its fine-tuned weights must be ones an open-source app may redistribute and modify, so we train our own LoRA on an Apache-2.0 base (Qwen3-0.6B) using only synthetic and public data. No user data is ever uploaded to train anything. distil labs self-serve output cannot be shipped: distil labs owns the weights, under an R&D-only licence that forbids modification, including GGUF conversion ([T&Cs §4.1, §5.5, §5.6](https://www.distillabs.ai/terms-and-conditions)). We use it only to measure how much fine-tuning helps. Details: [decision-model research](../research/decision-model.md).

## Considered Options

- **distil labs self-serve:** fastest to a tuned model, but not shippable (above).
- **Jeff 1.1 weights ("Releasing the Inner Jev"):** CC BY-NC 4.0 and GPU-only.
- **Hosted Jev:** closed weights, and it would send window titles and URLs off the machine.
