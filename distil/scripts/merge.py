#!/usr/bin/env python3
"""Merge a Distil Labs LoRA adapter into its base model so llama.cpp can convert it to GGUF.

Adapted from distil-labs/hackathon (`examples/tools/merge.py`).
Usage: .venv/bin/python distil/tools/merge.py <downloaded-model-dir> <merged-out-dir>
"""

import json
import shutil
import sys
from pathlib import Path

import torch
from peft import PeftModel
from transformers import AutoConfig, AutoModelForCausalLM, AutoModelForImageTextToText, AutoTokenizer


def main() -> None:
    if len(sys.argv) != 3:
        print("usage: merge.py <downloaded-model-dir> <merged-out-dir>", file=sys.stderr)
        sys.exit(2)

    model_dir, out = Path(sys.argv[1]), Path(sys.argv[2])
    adapter = model_dir / "model-adapter"
    base_name = json.loads((adapter / "adapter_config.json").read_text())["base_model_name_or_path"]
    arch = AutoConfig.from_pretrained(base_name).architectures[0]
    print("base model:", base_name, arch)

    # Qwen3.5 checkpoints use ForConditionalGeneration; load the exact class the platform trained.
    loader = AutoModelForImageTextToText if arch.endswith("ForConditionalGeneration") else AutoModelForCausalLM
    base = loader.from_pretrained(base_name, dtype=torch.bfloat16)
    merged = PeftModel.from_pretrained(base, adapter).merge_and_unload()
    merged.save_pretrained(out, safe_serialization=True)
    # Transformers 5.x nests rope_theta under rope_parameters; keep top-level rope_theta for llama.cpp GGUF converters.
    cfg_path = out / "config.json"
    if cfg_path.exists():
        cfg = json.loads(cfg_path.read_text())
        rope_params = cfg.get("rope_parameters") or {}
        if "rope_theta" not in cfg and "rope_theta" in rope_params:
            cfg["rope_theta"] = rope_params["rope_theta"]
            cfg_path.write_text(json.dumps(cfg, indent=2) + "\n")
    tok_src = adapter if (adapter / "tokenizer_config.json").exists() else base_name
    AutoTokenizer.from_pretrained(tok_src).save_pretrained(out)
    if (adapter / "chat_template.jinja").exists():
        shutil.copy(adapter / "chat_template.jinja", out / "chat_template.jinja")
    print("merged model written to", out)


if __name__ == "__main__":
    main()
