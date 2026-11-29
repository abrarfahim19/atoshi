#!/usr/bin/env python3
"""Measure real CPU, RAM, idle wakeups, disk footprint, and latency for Atoshi.

Runs completely isolated via a temporary ATOSHI_DATA_DIR so it never touches
the user's live Twin, Keychain, or real episodes.

Usage:
  python3 scripts/resource-analytics.py
  python3 scripts/resource-analytics.py --no-llama
  python3 scripts/resource-analytics.py --json out.json --markdown out.md
"""

from __future__ import annotations

import argparse
import http.client
import json
import os
import pathlib
import platform
import re
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent


def run_capture(cmd: list[str], env: dict[str, str] | None = None, input_text: str | None = None, timeout: int = 30) -> subprocess.CompletedProcess[str]:
    return subprocess.run(cmd, env=env, input=input_text, text=True, capture_output=True, timeout=timeout)


def dir_bytes(path: pathlib.Path) -> int:
    if not path.exists():
        return 0
    if path.is_file():
        return path.stat().st_size
    total = 0
    for p in path.rglob("*"):
        if p.is_file() and not p.is_symlink():
            try:
                total += p.stat().st_size
            except OSError:
                pass
    return total


def fmt_bytes(n: int | float) -> str:
    val = float(n)
    for unit in ("B", "KB", "MB", "GB"):
        if val < 1024.0 or unit == "GB":
            return f"{val:.1f} {unit}" if unit != "B" else f"{int(val)} B"
        val /= 1024.0
    return f"{val:.1f} GB"


def parse_size_str(raw: str) -> float | None:
    """Parse macOS `top` memory strings like `12M`, `840K`, `642M+`, `1.2G` -> MB."""
    m = re.match(r"^([0-9]+(?:\.[0-9]+)?)([BKMG])", raw.strip())
    if not m:
        return None
    val = float(m.group(1))
    unit = m.group(2)
    scale = {"B": 1 / (1024 * 1024), "K": 1 / 1024, "M": 1.0, "G": 1024.0}[unit]
    return round(val * scale, 2)


def hardware_info() -> dict[str, object]:
    info: dict[str, object] = {
        "os": platform.system(),
        "os_release": platform.release(),
        "arch": platform.machine(),
    }
    if platform.system() == "Darwin":
        for key, sysctl_key in [("cpu", "machdep.cpu.brand_string"), ("ram_bytes", "hw.memsize"), ("cpu_cores", "hw.ncpu")]:
            p = run_capture(["sysctl", "-n", sysctl_key])
            if p.returncode == 0:
                val = p.stdout.strip()
                info[key] = int(val) if val.isdigit() else val
        sw = run_capture(["sw_vers", "-productVersion"])
        if sw.returncode == 0:
            info["macos_version"] = sw.stdout.strip()
    return info


def sample_ps(pid: int) -> dict[str, float | int | str] | None:
    p = run_capture(["ps", "-p", str(pid), "-o", "rss=,vsz=,pcpu=,time="])
    if p.returncode != 0 or not p.stdout.strip():
        return None
    parts = p.stdout.strip().split()
    if len(parts) < 4:
        return None
    rss_kb = int(parts[0])
    vsz_kb = int(parts[1])
    pcpu = float(parts[2])
    cputime = parts[3]

    # Thread count
    threads = 1
    pm = run_capture(["ps", "-M", "-p", str(pid)])
    if pm.returncode == 0:
        threads = max(1, len(pm.stdout.strip().splitlines()) - 1)

    return {
        "rss_mb": round(rss_kb / 1024.0, 2),
        "vsz_mb": round(vsz_kb / 1024.0, 2),
        "cpu_pct": pcpu,
        "cputime": cputime,
        "threads": threads,
    }


def sample_macos_top(pid: int, window_secs: int = 10) -> dict[str, object]:
    """Use macOS `top` in 2-sample logging mode to measure true CPU %, physical footprint, and idle wakeups."""
    if platform.system() != "Darwin":
        return {}
    cmd = ["top", "-l", "2", "-s", str(window_secs), "-pid", str(pid), "-stats", "pid,cpu,mem,rsize,th,idlew,csw"]
    p = run_capture(cmd, timeout=window_secs + 15)
    if p.returncode != 0:
        return {"error": p.stderr.strip()}
    rows = [line.strip() for line in p.stdout.splitlines() if line.strip().startswith(f"{pid} ") or line.strip().startswith(f"{pid}\t")]
    if not rows:
        return {}
    # The second sample reflects activity averaged across `window_secs`.
    fields = rows[-1].split()
    out: dict[str, object] = {"raw_row": rows[-1]}
    if len(fields) >= 6:
        try:
            out["cpu_pct"] = float(fields[1])
        except ValueError:
            pass
        out["footprint_str"] = fields[2]
        out["footprint_mb"] = parse_size_str(fields[2])
        out["rsize_str"] = fields[3]
        out["rsize_mb"] = parse_size_str(fields[3])
        out["threads"] = int(re.sub(r"[^0-9]", "", fields[4]) or 0)
        # idlew in `top` is delta wakeups over the sample interval (or total on sample 1).
        idlew_raw = re.sub(r"[^0-9]", "", fields[5])
        if idlew_raw.isdigit():
            idlew_count = int(idlew_raw)
            out["idle_wakeups_in_window"] = idlew_count
            out["idle_wakeups_per_sec"] = round(idlew_count / max(1, window_secs), 3)
    return out


def time_command(cmd: list[str], env: dict[str, str], input_text: str | None = None) -> dict[str, object]:
    """Measure wall-clock latency (ms) and peak RSS (MB) via `/usr/bin/time -l`."""
    t0 = time.perf_counter()
    if platform.system() == "Darwin" and pathlib.Path("/usr/bin/time").exists():
        p = run_capture(["/usr/bin/time", "-l", *cmd], env=env, input_text=input_text, timeout=30)
    else:
        p = run_capture(cmd, env=env, input_text=input_text, timeout=30)
    elapsed_ms = round((time.perf_counter() - t0) * 1000.0, 2)
    peak_rss_mb = None
    for line in p.stderr.splitlines():
        if "maximum resident set size" in line:
            nums = re.findall(r"\d+", line)
            if nums:
                # macOS reports maximum resident set size in bytes.
                peak_rss_mb = round(int(nums[0]) / (1024 * 1024), 2)
            break
    return {
        "returncode": p.returncode,
        "elapsed_ms": elapsed_ms,
        "peak_rss_mb": peak_rss_mb,
        "stdout_preview": p.stdout.strip()[:120],
    }


def measure_disk() -> dict[str, object]:
    home = pathlib.Path.home()
    model2vec_candidates = [
        home / "Library/Application Support/Atoshi/models/potion-base-8M",
        home / ".local/share/atoshi/models/potion-base-8M",
    ]
    model2vec_dir = next((d for d in model2vec_candidates if d.exists()), None)
    gguf_path = ROOT / "distil/artifacts/atoshi-decision-q8_0.gguf"
    release_bin = ROOT / "target/release/atoshi"
    debug_bin = ROOT / "target/debug/atoshi"

    return {
        "release_binary_bytes": dir_bytes(release_bin),
        "debug_binary_bytes": dir_bytes(debug_bin),
        "source_crates_bytes": dir_bytes(ROOT / "crates"),
        "extension_bytes": dir_bytes(ROOT / "extension"),
        "ui_bytes": dir_bytes(ROOT / "ui"),
        "data_tsv_bytes": dir_bytes(ROOT / "data"),
        "adapters_bytes": dir_bytes(ROOT / "adapters"),
        "model2vec_path": str(model2vec_dir) if model2vec_dir else None,
        "model2vec_bytes": dir_bytes(model2vec_dir) if model2vec_dir else 0,
        "gguf_path": str(gguf_path) if gguf_path.exists() else None,
        "gguf_bytes": dir_bytes(gguf_path),
    }


def measure_atoshi_daemon(bin_path: pathlib.Path, idle_secs: int, model2vec_dir: pathlib.Path | None) -> dict[str, object]:
    sandbox = pathlib.Path(tempfile.mkdtemp(prefix="atoshi-analytics-"))
    try:
        # Symlink existing potion-base-8M if available so Model2Vec RAM/latency is measured accurately too.
        has_model2vec = False
        if model2vec_dir and (model2vec_dir / "model.safetensors").exists():
            dst = sandbox / "models/potion-base-8M"
            dst.parent.mkdir(parents=True, exist_ok=True)
            os.symlink(model2vec_dir, dst)
            has_model2vec = True

        env = os.environ.copy()
        env["ATOSHI_DATA_DIR"] = str(sandbox)
        env["ATOSHI_BACKEND"] = "embed"

        sock = sandbox / "atoshi.sock"
        t0 = time.perf_counter()
        proc = subprocess.Popen(
            [str(bin_path)],
            env=env,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
            text=True,
        )
        try:
            # Wait for socket readiness
            startup_ms = None
            while time.perf_counter() - t0 < 5.0:
                if proc.poll() is not None:
                    err = proc.stderr.read() if proc.stderr else ""
                    return {"error": f"atoshi exited early (code {proc.returncode}): {err.strip()}"}
                if sock.exists():
                    st = run_capture([str(bin_path), "status"], env=env, timeout=3)
                    if st.returncode == 0:
                        startup_ms = round((time.perf_counter() - t0) * 1000.0, 2)
                        break
                time.sleep(0.05)

            if startup_ms is None:
                return {"error": "timed out waiting for atoshi.sock"}

            ps_after_start = sample_ps(proc.pid)

            # Let it settle briefly, then measure idle window via macOS `top`
            time.sleep(1.0)
            top_idle = sample_macos_top(proc.pid, window_secs=idle_secs)
            ps_idle = sample_ps(proc.pid)

            # Active ingestion burst: 15 distinct app/page transitions sent over stdin in one batch + 5 single CLI calls
            batch_frames = []
            apps = [
                ("com.googlecode.iterm2", "iTerm2", "cargo test --workspace", 85, 2, 0),
                ("md.obsidian", "Obsidian", "System Architecture Notes", 140, 4, 8),
                ("com.figma.Desktop", "Figma", "Dashboard Tree Layout", 12, 34, 18),
                ("com.spotify.client", "Spotify", "Deep Focus Synth", 0, 1, 0),
                ("com.microsoft.VSCode", "VS Code", "crates/core/src/decision.rs", 210, 9, 25),
            ]
            for i in range(15):
                app_id, app_name, title, keys, clicks, scrolls = apps[i % len(apps)]
                batch_frames.append(
                    json.dumps(
                        {
                            "type": "app",
                            "app_id": app_id,
                            "app_name": app_name,
                            "title": f"{title} #{i + 1}",
                            "keys": keys,
                            "clicks": clicks,
                            "scrolls": scrolls,
                        }
                    )
                )
            batch_wire = "\n".join(batch_frames) + "\n"
            batch_ingest = time_command([str(bin_path), "ingest"], env=env, input_text=batch_wire)

            single_ingests = []
            for i in range(5):
                frame = json.dumps({"type": "app", "app_id": "shell.zsh", "app_name": "Terminal", "title": f"cargo check #{i}", "keys": 10})
                single_ingests.append(time_command([str(bin_path), "ingest", frame], env=env))
                time.sleep(0.05)

            ps_after_burst = sample_ps(proc.pid)

            # Measure Pause + rejection + Resume
            pause_cmd = time_command([str(bin_path), "pause"], env=env)
            paused_ingest = time_command([str(bin_path), "ingest", '{"type":"app","app":"Secret","title":"Hidden","keys":5}'], env=env)
            resume_cmd = time_command([str(bin_path), "resume"], env=env)

            # Send one more episode & wait briefly, then measure CLI read commands
            time_command([str(bin_path), "ingest", '{"type":"app","app_id":"md.obsidian","app_name":"Obsidian","title":"Final Note","keys":60}'], env=env)
            time.sleep(0.2)

            # Flush cleanly via SIGTERM so Episodes are sealed to disk
            proc.send_signal(signal.SIGTERM)
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()

            # Measure sealed store size & offline CLI commands
            episodes_dir = sandbox / "episodes"
            sealed_bytes = dir_bytes(episodes_dir)
            sealed_files = list(episodes_dir.glob("*.sealed")) if episodes_dir.exists() else []

            twin_cmd = time_command([str(bin_path), "twin"], env=env)
            page_out = sandbox / "dash.html"
            page_cmd = time_command([str(bin_path), "page", str(page_out)], env=env)
            export_dir = sandbox / "export"
            export_cmd = time_command([str(bin_path), "export", str(export_dir)], env=env)

            episode_count = 0
            ep_jsonl = export_dir / "episodes.jsonl"
            if ep_jsonl.exists():
                episode_count = len([l for l in ep_jsonl.read_text().splitlines() if l.strip()])

            decide_embed_cmd = None
            if has_model2vec:
                decide_embed_cmd = time_command(
                    [
                        str(bin_path),
                        "decide",
                        "--backend",
                        "embed",
                        "--evidence",
                        "[iTerm2 native 'cargo test failed' 40s keys=30 -> Brave docs.rs/tokio 55s keys=2] category=Reference content_type=Docs",
                        "--question",
                        "What concrete task is the user performing?",
                        "Debugging & Error Triage",
                        "API & Docs Lookup",
                        "Deep Reading & Study",
                        "Passive Feed Skimming",
                    ],
                    env=env,
                )

            return {
                "binary": str(bin_path),
                "model2vec_loaded": has_model2vec,
                "startup_ms": startup_ms,
                "ps_after_start": ps_after_start,
                "top_idle": top_idle,
                "ps_idle": ps_idle,
                "ps_after_burst": ps_after_burst,
                "batch_ingest_15_frames": batch_ingest,
                "single_ingest_median_ms": round(statistics.median(r["elapsed_ms"] for r in single_ingests), 2),
                "pause_cmd_ms": pause_cmd["elapsed_ms"],
                "paused_ingest_exit_code": paused_ingest["returncode"],
                "paused_ingest_ms": paused_ingest["elapsed_ms"],
                "resume_cmd_ms": resume_cmd["elapsed_ms"],
                "cli_twin": twin_cmd,
                "cli_page": page_cmd,
                "cli_export": export_cmd,
                "cli_decide_embed": decide_embed_cmd,
                "sealed_files_count": len(sealed_files),
                "sealed_episodes_count": episode_count,
                "sealed_bytes": sealed_bytes,
                "bytes_per_sealed_episode": round(sealed_bytes / episode_count, 1) if episode_count else None,
            }
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    proc.kill()
    finally:
        shutil.rmtree(sandbox, ignore_errors=True)


def detect_llama_flash_attn_args(llama_bin: str) -> list[str]:
    p = run_capture([llama_bin, "--help"])
    help_text = p.stdout + "\n" + p.stderr
    if re.search(r"flash-attn.*(on\|off|\[on)", help_text):
        return ["--flash-attn", "on"]
    return ["-fa"]


def measure_llama_server(bin_path: pathlib.Path, gguf_path: pathlib.Path, port: int = 18089, runs: int = 10) -> dict[str, object]:
    llama_bin = shutil.which("llama-server") or ("/opt/homebrew/bin/llama-server" if pathlib.Path("/opt/homebrew/bin/llama-server").exists() else None)
    if not llama_bin:
        return {"skipped": "llama-server not installed"}
    if not gguf_path.exists():
        return {"skipped": f"GGUF not found at {gguf_path}"}

    template = ROOT / "distil/scripts/qwen3_nothink.jinja"
    fa_args = detect_llama_flash_attn_args(llama_bin)
    cmd = [
        llama_bin,
        "-m",
        str(gguf_path),
        *fa_args,
        "--rope-freq-base",
        "1000000",
        "--jinja",
        "--chat-template-file",
        str(template),
        "--host",
        "127.0.0.1",
        "--port",
        str(port),
    ]
    checked_port = int(port)
    if not (1024 <= checked_port <= 65535):
        return {"error": f"Invalid loopback port: {checked_port}"}
    t0 = time.perf_counter()
    proc = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
    try:
        ready_ms = None
        while time.perf_counter() - t0 < 30.0:
            if proc.poll() is not None:
                err = proc.stderr.read() if proc.stderr else ""
                return {"error": f"llama-server exited early ({proc.returncode}): {err[-400:]}"}
            try:
                conn = http.client.HTTPConnection("127.0.0.1", checked_port, timeout=1.0)
                try:
                    conn.request("GET", "/health")
                    if conn.getresponse().status == 200:
                        ready_ms = round((time.perf_counter() - t0) * 1000.0, 2)
                        break
                finally:
                    conn.close()
            except Exception:
                time.sleep(0.1)

        if ready_ms is None:
            return {"error": "llama-server did not become healthy within 30s"}

        ps_idle = sample_ps(proc.pid)
        top_idle = sample_macos_top(proc.pid, window_secs=5)

        env = os.environ.copy()
        env["ATOSHI_LLAMA_URL"] = f"http://127.0.0.1:{port}"
        env["ATOSHI_LLAMA_TEMP"] = "1.80"

        prompt_cmd = [
            str(bin_path),
            "decide",
            "--backend",
            "distil",
            "--evidence",
            "[iTerm2 native 'cargo test --workspace FAILED' 42s keys=18 -> Brave docs.rs/tokio 65s keys=0 scroll=62%] category=Reference content_type=Docs",
            "--question",
            "What concrete task is the user performing in the final Episode given this sequence?",
            "Debugging & Error Triage",
            "PR & Code Review",
            "API & Docs Lookup",
            "Deep Reading & Study",
            "Drafting & Authoring",
            "Topic & Thread Research",
            "Comparative Shopping",
            "Passive Feed Skimming",
        ]

        # 1 warmup call + N measured calls
        warmup = time_command(prompt_cmd, env=env)
        latencies = []
        http_latencies = []
        for _ in range(runs):
            res = time_command(prompt_cmd, env=env)
            if res["returncode"] == 0:
                latencies.append(float(res["elapsed_ms"]))
                m = re.search(r"\((\d+)\s*ms\)", str(res["stdout_preview"]))
                if m:
                    http_latencies.append(float(m.group(1)))

        ps_active = sample_ps(proc.pid)
        top_active = sample_macos_top(proc.pid, window_secs=2)

        return {
            "gguf": str(gguf_path),
            "gguf_mb": round(gguf_path.stat().st_size / (1024 * 1024), 1),
            "cold_start_ms": ready_ms,
            "ps_idle": ps_idle,
            "top_idle": top_idle,
            "ps_after_inference": ps_active,
            "top_after_inference": top_active,
            "warmup_cli_ms": warmup["elapsed_ms"],
            "cli_runs": len(latencies),
            "cli_p50_ms": round(statistics.median(latencies), 1) if latencies else None,
            "cli_p95_ms": round(sorted(latencies)[int(0.95 * (len(latencies) - 1))], 1) if latencies else None,
            "cli_min_ms": round(min(latencies), 1) if latencies else None,
            "cli_max_ms": round(max(latencies), 1) if latencies else None,
            "inference_p50_ms": round(statistics.median(http_latencies), 1) if http_latencies else None,
            "inference_min_ms": round(min(http_latencies), 1) if http_latencies else None,
            "inference_max_ms": round(max(http_latencies), 1) if http_latencies else None,
        }
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()


def render_markdown(data: dict[str, object]) -> str:
    hw = data["hardware"]
    disk = data["disk"]
    daemon = data["atoshi_daemon"]
    llama = data.get("llama_server", {})

    lines = ["# Atoshi Live Resource Analytics", ""]
    ram_gb = round(hw.get("ram_bytes", 0) / (1024 ** 3), 1) if hw.get("ram_bytes") else "?"
    lines.append(f"- **Host:** `{hw.get('cpu', hw.get('arch'))}` · `{ram_gb} GB` RAM · `{hw.get('os')} {hw.get('macos_version', hw.get('os_release', ''))}`")
    lines.append(f"- **Binary tested:** `{daemon.get('binary', 'n/a')}`")
    lines.append("")
    lines.append("## Disk Footprint")
    lines.append("")
    lines.append("| Component | Size |")
    lines.append("|---|---:|")
    lines.append(f"| Release binary (`target/release/atoshi`) | {fmt_bytes(disk['release_binary_bytes'])} |")
    lines.append(f"| Debug binary (`target/debug/atoshi`) | {fmt_bytes(disk['debug_binary_bytes'])} |")
    lines.append(f"| Rust source (`crates/`) | {fmt_bytes(disk['source_crates_bytes'])} |")
    lines.append(f"| Rules & taxonomy (`data/*.tsv`) | {fmt_bytes(disk['data_tsv_bytes'])} |")
    lines.append(f"| Browser extension (`extension/`) | {fmt_bytes(disk['extension_bytes'])} |")
    lines.append(f"| Dashboard UI (`ui/`) | {fmt_bytes(disk['ui_bytes'])} |")
    lines.append(f"| External adapters (`adapters/`) | {fmt_bytes(disk['adapters_bytes'])} |")
    lines.append(f"| Tier-1 Topic embeddings (`potion-base-8M`) | {fmt_bytes(disk['model2vec_bytes']) if disk['model2vec_bytes'] else 'Not installed (~32 MB on disk / ~8 MB i8 RAM)'} |")
    lines.append(f"| Tier-2 Offline Distil SLM (`atoshi-decision-q8_0.gguf`) | {fmt_bytes(disk['gguf_bytes']) if disk['gguf_bytes'] else 'Not downloaded (610 MB optional)'} |")
    lines.append("")

    if "error" not in daemon:
        top_idle = daemon.get("top_idle", {})
        ps_idle = daemon.get("ps_idle", {}) or {}
        ps_burst = daemon.get("ps_after_burst", {}) or {}
        lines.append("## Runtime (`atoshi` Daemon vs `plan.md` Budgets)")
        lines.append("")
        lines.append("| Metric | `plan.md` Budget | Measured (Idle) | Measured (Burst) |")
        lines.append("|---|---:|---:|---:|")
        fp = top_idle.get("footprint_mb")
        fp_str = f"{fp} MB (footprint) / {ps_idle.get('rss_mb')} MB (RSS)" if fp is not None else f"{ps_idle.get('rss_mb')} MB (RSS)"
        lines.append(f"| Memory | ≤ 15 MB | {fp_str} | {ps_burst.get('rss_mb')} MB (RSS) |")
        lines.append(f"| CPU | ≤ 0.2% | {top_idle.get('cpu_pct', ps_idle.get('cpu_pct'))}% | {ps_burst.get('cpu_pct')}% |")
        lines.append(f"| Idle wakeups/s | ≤ 0.2 /s | {top_idle.get('idle_wakeups_per_sec', 'n/a')} /s | — |")
        lines.append(f"| Threads | minimal | {top_idle.get('threads', ps_idle.get('threads'))} | {ps_burst.get('threads')} |")
        lines.append(f"| Cold startup to socket ready | — | {daemon.get('startup_ms')} ms | — |")
        lines.append("")

        if daemon.get("bytes_per_sealed_episode"):
            bpe = float(daemon["bytes_per_sealed_episode"])
            lines.append("## Sealed Storage Growth Projection")
            lines.append(f"- Measured: **{daemon['sealed_bytes']} B** across **{daemon['sealed_episodes_count']}** sealed Episode(s) (**~{bpe:.0f} B / Episode** encrypted with XChaCha20-Poly1305).")
            lines.append(f"- Projected at 250 Episodes/day: **{fmt_bytes(bpe * 250)} / day** · **{fmt_bytes(bpe * 250 * 30)} / month** · **{fmt_bytes(bpe * 250 * 365)} / year**.")
            lines.append("")

    if llama and "skipped" not in llama and "error" not in llama:
        lines.append("## Optional Tier-2 Offline Distil SLM (`llama-server` · `Qwen3-0.6B Q8_0`)")
        lines.append("")
        lines.append("| Metric | Measured |")
        lines.append("|---|---:|")
        lines.append(f"| Model weights on disk | {llama.get('gguf_mb')} MB |")
        lines.append(f"| Cold start to `/health` 200 | {llama.get('cold_start_ms')} ms |")
        l_top = llama.get("top_idle", {})
        l_ps = llama.get("ps_idle", {}) or {}
        l_act = llama.get("ps_after_inference", {}) or {}
        lines.append(f"| Idle memory | {l_top.get('footprint_mb', 'n/a')} MB footprint / {l_ps.get('rss_mb')} MB RSS |")
        lines.append(f"| Post-inference memory | {l_act.get('rss_mb')} MB RSS |")
        lines.append(f"| Idle CPU / wakeups | {l_top.get('cpu_pct', l_ps.get('cpu_pct'))}% CPU · {l_top.get('idle_wakeups_per_sec', 'n/a')} wakeups/s |")
        lines.append(f"| SemIf single-pass decision latency (`p50`) | {llama.get('inference_p50_ms')} ms (CLI end-to-end: {llama.get('cli_p50_ms')} ms) |")
        lines.append(f"| SemIf latency range (`min` – `max`) | {llama.get('inference_min_ms')} – {llama.get('inference_max_ms')} ms |")
        lines.append("")

    return "\n".join(lines)


def main() -> int:
    ap = argparse.ArgumentParser(description="Measure Atoshi resource usage (RAM, CPU, wakeups, disk, latency).")
    ap.add_argument("--bin", default=str(ROOT / "target/release/atoshi"), help="Path to atoshi binary")
    ap.add_argument("--idle-secs", type=int, default=12, help="Idle observation window in seconds (default: 12)")
    ap.add_argument("--no-llama", action="store_true", help="Skip spawning llama-server for Tier-2 measurement")
    ap.add_argument("--llama-runs", type=int, default=10, help="Number of SemIf decisions to time against llama-server")
    ap.add_argument("--json", dest="json_out", help="Write raw metrics JSON to file")
    ap.add_argument("--markdown", dest="md_out", help="Write Markdown summary to file")
    args = ap.parse_args()

    bin_path = pathlib.Path(args.bin)
    if not bin_path.exists():
        print(f"error: binary not found at {bin_path}; run `cargo build --release` first.", file=sys.stderr)
        return 1

    hw = hardware_info()
    disk = measure_disk()
    model2vec_dir = pathlib.Path(disk["model2vec_path"]) if disk["model2vec_path"] else None
    daemon = measure_atoshi_daemon(bin_path, idle_secs=args.idle_secs, model2vec_dir=model2vec_dir)

    llama: dict[str, object] = {"skipped": "disabled via --no-llama"}
    if not args.no_llama:
        llama = measure_llama_server(bin_path, ROOT / "distil/artifacts/atoshi-decision-q8_0.gguf", runs=args.llama_runs)

    report = {
        "hardware": hw,
        "disk": disk,
        "atoshi_daemon": daemon,
        "llama_server": llama,
    }
    md = render_markdown(report)
    if args.json_out:
        pathlib.Path(args.json_out).write_text(json.dumps(report, indent=2) + "\n")
    if args.md_out:
        pathlib.Path(args.md_out).write_text(md + "\n")
    print(md)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
