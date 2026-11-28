#!/usr/bin/env python3
"""Starter template for custom Atoshi Application Sensors (pure Python stdlib).

Demonstrates how any user ("John Doe") or AI coding agent can connect an app
(e.g., Obsidian, Spotify, Figma, Anki) to Atoshi's local socket via `atoshi ingest`.

Examples:
  python3 adapters/app-sensor-template.py --demo obsidian --dry-run
  python3 adapters/app-sensor-template.py --demo spotify --atoshi-bin target/release/atoshi
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys


DEMO_SIGNALS: dict[str, list[dict]] = {
    "obsidian": [
        {
            "type": "app",
            "app_id": "md.obsidian",
            "app_name": "Obsidian",
            "title": "Vault · System-One Decision Models",
            "keys": 185,
            "clicks": 6,
            "scrolls": 14,
        }
    ],
    "spotify": [
        {
            "type": "app",
            "app_id": "com.spotify.client",
            "app_name": "Spotify",
            "title": "Instrumental Focus · Ambient Synth",
            "keys": 0,
            "clicks": 1,
            "scrolls": 0,
        },
        {"type": "awake", "awake": True},
    ],
    "figma": [
        {
            "type": "app",
            "app_id": "com.figma.Desktop",
            "app_name": "Figma",
            "title": "Atoshi Twin Tree Exploration",
            "keys": 22,
            "clicks": 48,
            "scrolls": 30,
        }
    ],
}


def push_signals(atoshi_bin: str, frames: list[dict], dry_run: bool = False) -> int:
    wire = "\n".join(json.dumps(frame, separators=(",", ":")) for frame in frames) + "\n"
    if dry_run:
        print(wire, end="")
        return 0

    proc = subprocess.run([atoshi_bin, "ingest"], input=wire, text=True, capture_output=True)
    if proc.returncode == 2:
        # Invariant 5: Atoshi is Paused — stop capturing at the source immediately.
        print("Atoshi is Paused; adapter stopped at the source.", file=sys.stderr)
        return 2
    if proc.returncode != 0:
        print(proc.stderr.strip() or "Failed to reach running Atoshi socket.", file=sys.stderr)
        return proc.returncode
    print(proc.stdout.strip())
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description="Emit privacy-safe application Signals to Atoshi.")
    ap.add_argument("--demo", choices=sorted(DEMO_SIGNALS), default="obsidian")
    ap.add_argument("--atoshi-bin", default="target/release/atoshi")
    ap.add_argument("--dry-run", action="store_true", help="print JSON frames without sending")
    args = ap.parse_args()
    return push_signals(args.atoshi_bin, DEMO_SIGNALS[args.demo], dry_run=args.dry_run)


if __name__ == "__main__":
    raise SystemExit(main())
