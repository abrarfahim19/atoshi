#!/usr/bin/env python3
"""Extracts training curves (loss, eval_loss, lr, epoch), per-slice accuracy,
and confusion matrices from Distil Labs SLM outputs (`job.log`, `metrics.json`, `predictions.jsonl`).
"""

from __future__ import annotations

import argparse
import ast
import collections
import csv
import json
import os
import re
from pathlib import Path

REPO_ROOT = os.path.realpath(Path(__file__).resolve().parents[2])


def resolve_safe_run_dir(raw_dir: str) -> Path:
    """Confines model output directories to inside the repository workspace."""
    if ".." in Path(raw_dir).parts:
        raise ValueError(f"Parent-directory traversal is not allowed: {raw_dir!r}")
    resolved = os.path.realpath(raw_dir)
    if os.path.commonpath([REPO_ROOT, resolved]) != REPO_ROOT:
        raise ValueError(f"Output directory must reside within repository root ({REPO_ROOT}): {raw_dir!r}")
    target = Path(resolved)
    if not target.is_dir():
        raise ValueError(f"Model output directory does not exist: {raw_dir!r}")
    return target


def parse_training_log(log_text: str) -> tuple[list[dict], list[dict]]:
    train_by_ep: dict[float, dict] = {}
    eval_by_ep: dict[float, dict] = {}
    for line in log_text.splitlines():
        for match in re.finditer(r"\{[^{}]*'epoch'[^{}]*\}", line):
            try:
                rec = ast.literal_eval(match.group(0))
            except Exception:
                continue
            if not isinstance(rec, dict):
                continue
            ep_raw = rec.get("epoch")
            # Prefer full-precision numeric log lines over rounded string summary lines
            if not isinstance(ep_raw, (int, float)):
                continue
            key = round(float(ep_raw), 5)
            if "loss" in rec and isinstance(rec["loss"], (int, float)):
                train_by_ep[key] = rec
            elif "eval_loss" in rec and isinstance(rec["eval_loss"], (int, float)):
                eval_by_ep[key] = rec
    train_steps = [train_by_ep[k] for k in sorted(train_by_ep)]
    eval_steps = [eval_by_ep[k] for k in sorted(eval_by_ep)]
    return train_steps, eval_steps


def classify_slice(user_text: str) -> str:
    low = user_text.lower()
    if "concrete task" in low or "performing in the final episode" in low:
        return "Task Intent (8-way)"
    if "which site category" in low:
        return "Unknown-Site Category (9-way)"
    return "Context-Aware Twin Ask (4-way)"


def option_map(user_text: str) -> dict[str, str]:
    mapping: dict[str, str] = {}
    in_opts = False
    for line in user_text.splitlines():
        if line.strip() == "Options:":
            in_opts = True
            continue
        if in_opts and len(line) >= 3 and line[1] == ":":
            mapping[line[0]] = line[2:].strip().split(":")[0].strip()
    return mapping


def analyze_model_dir(out_dir: Path, teacher_binary: float) -> str:
    metrics_path = out_dir / "metrics.json"
    preds_path = out_dir / "predictions.jsonl"
    log_path = out_dir / "job.log"

    metrics = json.loads(metrics_path.read_text()) if metrics_path.exists() else {}
    log_text = log_path.read_text() if log_path.exists() else ""
    train_steps, eval_steps = parse_training_log(log_text)

    if train_steps or eval_steps:
        csv_path = out_dir / "training_curve.csv"
        with csv_path.open("w", newline="", encoding="utf-8") as f:
            w = csv.writer(f)
            w.writerow([
                "kind",
                "epoch",
                "loss_or_eval_loss",
                "eval_binary",
                "token_accuracy",
                "entropy",
                "learning_rate",
                "grad_norm",
            ])
            for s in train_steps:
                w.writerow([
                    "train",
                    s.get("epoch"),
                    s.get("loss"),
                    "",
                    s.get("mean_token_accuracy", ""),
                    s.get("entropy", ""),
                    s.get("learning_rate", ""),
                    s.get("grad_norm", ""),
                ])
            for s in eval_steps:
                w.writerow([
                    "eval",
                    s.get("epoch"),
                    s.get("eval_loss"),
                    s.get("eval_binary", ""),
                    s.get("eval_mean_token_accuracy", ""),
                    s.get("eval_entropy", ""),
                    "",
                    "",
                ])

    base_bin = (metrics.get("base") or {}).get("binary")
    tuned_bin = (metrics.get("tuned") or {}).get("binary")
    tuned_judge = (metrics.get("tuned") or {}).get("llm-as-a-judge")
    tuned_rf = (metrics.get("tuned") or {}).get("llm-as-a-judge-reference-free")
    closed = (
        (tuned_bin - base_bin) / (teacher_binary - base_bin)
        if (base_bin is not None and tuned_bin is not None and teacher_binary > base_bin)
        else None
    )

    md = [f"## Training & Evaluation Report: `{out_dir.parent.name}`\n"]
    md.append("| Metric | Base Student | Tuned Student | Teacher (`zai.glm-5.3`) | Gap Closed |")
    md.append("|---|---|---|---|---|")
    md.append(
        f"| `binary` (Exact Match) | {base_bin if base_bin is not None else '—'} | "
        f"**{tuned_bin if tuned_bin is not None else '—'}** | {teacher_binary:.3f} | "
        f"{f'{closed * 100:.1f}%' if closed is not None else '—'} |"
    )
    md.append(f"| `llm-as-a-judge` | {(metrics.get('base') or {}).get('llm-as-a-judge', '—')} | {tuned_judge if tuned_judge is not None else '—'} | — | — |")
    md.append(f"| `llm-as-a-judge-ref-free` | {(metrics.get('base') or {}).get('llm-as-a-judge-reference-free', '—')} | {tuned_rf if tuned_rf is not None else '—'} | — | — |\n")

    if eval_steps:
        md.append("### Per-Epoch Validation Metrics (`enable_trainer_internal_eval`)")
        md.append("| Epoch | Eval Binary Acc | Eval Loss | Eval Token Acc | Eval Entropy | Runtime (s) |")
        md.append("|---|---|---|---|---|---|")
        for e in eval_steps:
            md.append(
                f"| {e.get('epoch', '—')} | **{e.get('eval_binary', '—')}** | "
                f"{e.get('eval_loss', '—')} | {e.get('eval_mean_token_accuracy', '—')} | "
                f"{e.get('eval_entropy', '—')} | {e.get('eval_runtime', '—')} |"
            )
        md.append("")

    if train_steps:
        md.append("### Training Step Loss & Accuracy Trajectory")
        md.append("| Epoch | Train Loss | Mean Token Acc | Entropy | Learning Rate | Grad Norm |")
        md.append("|---|---|---|---|---|---|")
        for s in train_steps:
            md.append(
                f"| {s.get('epoch', '—')} | {s.get('loss', '—')} | "
                f"{s.get('mean_token_accuracy', '—')} | {s.get('entropy', '—')} | "
                f"{s.get('learning_rate', '—')} | {s.get('grad_norm', '—')} |"
            )
        md.append("")

    if preds_path.exists():
        rows = [json.loads(l) for l in preds_path.read_text().splitlines() if l.strip()]
        by_slice: dict[str, list[int]] = collections.defaultdict(list)
        intent_conf: dict[tuple[str, str], int] = collections.Counter()
        misses = []
        for idx, r in enumerate(rows):
            user = r["prompt"][-1]["content"]
            gold = r["completion"]["content"].strip()
            pred = r["prediction"]["content"].strip()
            hit = int(gold == pred)
            sl = classify_slice(user)
            by_slice[sl].append(hit)
            if sl == "Task Intent (8-way)":
                omap = option_map(user)
                g_name = omap.get(gold, gold)
                p_name = omap.get(pred, pred)
                intent_conf[(g_name, p_name)] += 1
            if not hit:
                misses.append((idx, sl, gold, pred, user.splitlines()[0][:110]))

        md.append("### Accuracy by Decision Slice")
        md.append("| Slice | Correct / Total | Accuracy |")
        md.append("|---|---|---|")
        for sl, hits in sorted(by_slice.items()):
            md.append(f"| {sl} | {sum(hits)}/{len(hits)} | **{sum(hits) / len(hits) * 100:.1f}%** |")
        md.append("")

        if misses:
            md.append(f"### Remaining Errors ({len(misses)} / {len(rows)})")
            for idx, sl, gold, pred, ev in misses[:10]:
                md.append(f"- Row {idx} ({sl}): gold `{gold}` vs pred `{pred}` — `{ev}`")
            md.append("")

    report = "\n".join(md)
    (out_dir / "training_report.md").write_text(report + "\n", encoding="utf-8")
    return report


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("output_dirs", nargs="+", help="model-training/<run>/output directories")
    ap.add_argument("--teacher-binary", type=float, default=0.946)
    args = ap.parse_args()

    for d in args.output_dirs:
        print(analyze_model_dir(resolve_safe_run_dir(d), args.teacher_binary))


if __name__ == "__main__":
    main()
