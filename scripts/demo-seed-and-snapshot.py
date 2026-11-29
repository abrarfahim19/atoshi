#!/usr/bin/env python3
"""Seed an isolated demo Twin via `atoshi seed-demo` and render offscreen WebKit PNG snapshots for all 4 themes."""

from __future__ import annotations

import argparse
import os
import pathlib
import shutil
import subprocess
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", default=str(ROOT / "target/release/atoshi"))
    ap.add_argument("--out-dir", required=True)
    args = ap.parse_args()

    bin_path = pathlib.Path(args.bin)
    out_dir = pathlib.Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    sandbox = pathlib.Path(tempfile.mkdtemp(prefix="atoshi-ui-demo-"))

    try:
        home_m2v = pathlib.Path.home() / "Library/Application Support/Atoshi/models/potion-base-8M"
        if (home_m2v / "model.safetensors").exists():
            dst = sandbox / "models/potion-base-8M"
            dst.parent.mkdir(parents=True, exist_ok=True)
            os.symlink(home_m2v, dst)

        env = os.environ.copy()
        env["ATOSHI_DATA_DIR"] = str(sandbox)
        env["ATOSHI_BACKEND"] = "auto"

        subprocess.run([str(bin_path), "seed-demo"], env=env, check=True)

        for theme in ["default", "cyberpunk", "nord", "terminal"]:
            subprocess.run([str(bin_path), "theme", theme], env=env, check=True, capture_output=True)
            png = out_dir / f"dashboard-{theme}.png"
            res = subprocess.run([str(bin_path), "snapshot", str(png)], env=env, capture_output=True, text=True)
            print(f"[{theme}] exit={res.returncode} -> {png} ({png.stat().st_size if png.exists() else 0} bytes)")
        return 0
    finally:
        shutil.rmtree(sandbox, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())
