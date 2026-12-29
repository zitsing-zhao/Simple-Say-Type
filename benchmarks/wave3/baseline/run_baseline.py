"""Timed CPU SenseVoice runner with CPU idle/contamination guards and isolated paths.

Supports running any verified sensevoice-runner build (baseline 093a267 or future
candidates) against the exact same suite manifest for paired comparison.

Usage:
    python -I benchmarks/wave3/baseline/run_baseline.py \
        --assets "%TEMP%/sst-asr-bench" \
        --suite-dir "%TEMP%/sst-wave3-baseline/suite" \
        --runner-dir "%TEMP%/sst-wave3-builds/093a267" \
        --out-dir "%TEMP%/sst-wave3-baseline/run-093a267"
"""
from __future__ import annotations

import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import time

import psutil

COMPETING_PROCS = {
    "cargo", "rustc", "cl", "link", "cmake", "ninja", "esbuild",
    "clang", "clang-cl", "lld-link", "tinyasr-runner", "sensevoice-runner",
}


def msbuild_cpu() -> dict[int, float]:
    times: dict[int, float] = {}
    for p in psutil.process_iter(["name"]):
        if (p.info["name"] or "").lower() == "msbuild.exe":
            try:
                times[p.pid] = sum(p.cpu_times()[:2])
            except psutil.NoSuchProcess:
                pass
    return times


def competing_busy(idle_msbuild: dict[int, float], runner_pid: int | None = None) -> str | None:
    for pid, cpu in msbuild_cpu().items():
        if idle_msbuild.get(pid) != cpu:
            return f"active msbuild.exe (pid={pid})"
    for p in psutil.process_iter(["name", "pid"]):
        if p.info["pid"] == runner_pid:
            continue
        name = (p.info["name"] or "").lower().removesuffix(".exe")
        if name in COMPETING_PROCS:
            return f"competing process {name} (pid={p.info['pid']})"
    return None


def wait_for_idle(max_preflight_cpu: float = 12.0, retries: int = 20) -> tuple[float, dict[int, float]]:
    for _ in range(retries):
        idle_mb = msbuild_cpu()
        load = psutil.cpu_percent(3.0)
        reason = competing_busy(idle_mb)
        if load < max_preflight_cpu and reason is None:
            return load, idle_mb
        print(f"Waiting for idle host (cpu={load:.1f}%, busy={reason})...", flush=True)
        time.sleep(2.0)
    raise SystemExit("No idle window found within preflight retries")


STREAM_WORK_RE = re.compile(r"\[stream-work\]\s+(.*)")
KV_RE = re.compile(r"([a-zA-Z0-9_]+)=([^\s]+)")


def parse_stream_work_stderr(stderr_text: str) -> list[dict]:
    """Parse opt-in SAYIT_STREAM_WORK_STATS=1 stderr lines into dicts."""
    parsed: list[dict] = []
    for line in stderr_text.splitlines():
        m = STREAM_WORK_RE.search(line)
        if not m:
            continue
        rec: dict = {}
        for k, v in KV_RE.findall(m.group(1)):
            try:
                rec[k] = int(v)
            except ValueError:
                try:
                    rec[k] = float(v)
                except ValueError:
                    rec[k] = v
        if rec:
            parsed.append(rec)
    return parsed


def run_trial(
    models_dir: Path,
    runner_bin_dir: Path,
    mode: str,
    manifest: Path,
    threads: int = 4,
    max_preflight_cpu: float = 12.0,
    max_other_cpu: float = 35.0,
    max_sustained_other_cpu: float = 20.0,
    stream_work_stats: bool = False,
    dll_dir: Path | None = None,
    frame_ms: int = 200,
) -> tuple[list[dict], dict]:
    preflight_cpu, idle_mb = wait_for_idle(max_preflight_cpu=max_preflight_cpu)
    runner_exe = runner_bin_dir / "sensevoice-runner.exe"
    dlls = sorted((dll_dir or runner_bin_dir).glob("*.dll"))
    if not runner_exe.is_file() or not dlls:
        raise SystemExit(f"Missing runner binary or DLLs in {runner_bin_dir}")

    with tempfile.TemporaryDirectory(prefix=f"sst-w3-{mode}-") as tmp:
        root = Path(tmp)
        for f in [runner_exe, *dlls]:
            shutil.copy2(f, root / f.name)
        out_file = root / f"{mode}.jsonl"
        stderr_file = root / f"{mode}.stderr.log"
        env = {
            "SST_BENCH_MODELS": str(models_dir),
            "SAYIT_ASR_THREADS": str(threads),
            "LOCALAPPDATA": str(root),
            "APPDATA": str(root),
            "USERPROFILE": str(root),
            "TEMP": str(root),
            "TMP": str(root),
            "SystemRoot": os.environ["SystemRoot"],
            "PATH": str(root) + ";" + os.environ.get("SystemRoot", r"C:\Windows") + r"\System32",
        }
        if stream_work_stats:
            env["SAYIT_STREAM_WORK_STATS"] = "1"
        if frame_ms != 200:
            env["SST_BENCH_FRAME_MS"] = str(frame_ms)
        cmd = [str(root / runner_exe.name), mode, "--manifest", str(manifest), "--out", str(out_file)]
        other_samples: list[float] = []
        total_samples: list[float] = []
        t0 = time.monotonic()
        with stderr_file.open("w", encoding="utf-8") as err_fp:
            with subprocess.Popen(cmd, cwd=root, env=env, stderr=err_fp, text=True) as child:
                proc = psutil.Process(child.pid)
                psutil.cpu_percent()
                while child.poll() is None:
                    reason = competing_busy(idle_mb, child.pid)
                    if reason is not None:
                        child.terminate()
                        raise SystemExit(f"Contaminated trial ({reason}), discarding")
                    try:
                        s0 = time.monotonic()
                        c0 = sum(proc.cpu_times()[:2])
                        sys_cpu = psutil.cpu_percent(1.0)
                        c1 = sum(proc.cpu_times()[:2])
                        dt = max(1e-3, time.monotonic() - s0)
                        runner_pct = 100.0 * (c1 - c0) / dt / max(1, psutil.cpu_count() or 1)
                        other_pct = max(0.0, sys_cpu - runner_pct)
                        total_samples.append(sys_cpu)
                        other_samples.append(other_pct)
                    except psutil.NoSuchProcess:
                        break
                rc = child.wait()
        wall_sec = time.monotonic() - t0
        stderr_text = stderr_file.read_text("utf-8", errors="replace") if stderr_file.is_file() else ""
        if rc != 0:
            raise SystemExit(f"Runner exited with code {rc}: {stderr_text[-800:]}")
        if not out_file.is_file():
            raise SystemExit("Runner produced no output JSONL")
        rows = [json.loads(line) for line in out_file.read_text("utf-8").splitlines() if line.strip()]
        work_stats = parse_stream_work_stderr(stderr_text) if stream_work_stats else []

    max_other = max(other_samples) if other_samples else 0.0
    mean_other = (sum(other_samples) / len(other_samples)) if other_samples else 0.0
    sorted_other = sorted(other_samples)
    p95_other = sorted_other[min(len(sorted_other) - 1, int(0.95 * (len(sorted_other) - 1)))] if sorted_other else 0.0
    samples_ge_20 = sum(1 for x in other_samples if x >= max_sustained_other_cpu)
    max_consec_ge_20 = 0
    cur_consec = 0
    for x in other_samples:
        if x >= max_sustained_other_cpu:
            cur_consec += 1
            max_consec_ge_20 = max(max_consec_ge_20, cur_consec)
        else:
            cur_consec = 0

    contaminated = (
        max_other >= max_other_cpu
        or max_consec_ge_20 >= 3
        or p95_other >= 18.0
        or mean_other >= 12.0
    )
    diag = {
        "mode": mode,
        "wall_sec": round(wall_sec, 2),
        "preflight_cpu_pct": round(preflight_cpu, 1),
        "mean_other_cpu_pct": round(mean_other, 1),
        "p95_other_cpu_pct": round(p95_other, 1),
        "max_other_cpu_pct": round(max_other, 1),
        "samples_ge_20": samples_ge_20,
        "max_consec_ge_20": max_consec_ge_20,
        "samples": len(other_samples),
        "contaminated": contaminated,
        "stream_work_stats_count": len(work_stats),
    }
    if work_stats:
        diag["_stream_work_stats"] = work_stats
    print(
        f"[{mode}] wall={wall_sec:.1f}s preflight={preflight_cpu:.1f}% "
        f"mean_other={mean_other:.1f}% p95_other={p95_other:.1f}% max_other={max_other:.1f}% "
        f"ge20={samples_ge_20} (consec={max_consec_ge_20}) rows={len(rows)}",
        flush=True,
    )
    if diag["contaminated"]:
        raise SystemExit(
            f"Busy trial ({mode}: mean={mean_other:.1f}%, p95={p95_other:.1f}%, "
            f"max={max_other:.1f}%, consec_ge20={max_consec_ge_20}), discard"
        )
    return rows, diag


def host_info() -> dict:
    batt = psutil.sensors_battery()
    return {
        "platform": platform.platform(),
        "machine": platform.machine(),
        "logical_cpus": psutil.cpu_count(logical=True),
        "physical_cpus": psutil.cpu_count(logical=False),
        "ram_gib": round(psutil.virtual_memory().total / (1024 ** 3), 2),
        "power_plugged": batt.power_plugged if batt is not None else None,
    }


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--assets", type=Path, required=True, help="sst-asr-bench root containing models/")
    ap.add_argument("--suite-dir", type=Path, required=True, help="Prepared suite directory")
    ap.add_argument("--runner-dir", type=Path, required=True, help="Isolated build dir containing bin/ and build_manifest.json")
    ap.add_argument("--pin-dlls-from", type=Path, help="Optional bin/ dir to pin identical engine DLLs across paired runs")
    ap.add_argument("--out-dir", type=Path, required=True, help="Fresh output directory outside the repo")
    ap.add_argument("--modes", default="offline,live,memory", help="Comma-separated modes to run")
    ap.add_argument("--memory-runs", type=int, default=3)
    ap.add_argument("--threads", type=int, default=4, help="SAYIT_ASR_THREADS value (e.g. 2, 3, or 4)")
    ap.add_argument("--frame-ms", type=int, default=200, help="Simulated feed frame size in ms (default 200; 30 for simulated native)")
    ap.add_argument("--stream-work-stats", action="store_true", help="Set SAYIT_STREAM_WORK_STATS=1 and capture [stream-work] stderr lines")
    ap.add_argument("--max-preflight-cpu", type=float, default=12.0)
    ap.add_argument("--max-other-cpu", type=float, default=35.0)
    args = ap.parse_args()

    out_dir = args.out_dir.resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    models_dir = args.assets.resolve() / "models"
    suite_dir = args.suite_dir.resolve()
    runner_dir = args.runner_dir.resolve()
    bin_dir = runner_dir / "bin"
    dll_dir = args.pin_dlls_from.resolve() if args.pin_dlls_from else bin_dir
    if (dll_dir / "bin").is_dir() and not list(dll_dir.glob("*.dll")):
        dll_dir = dll_dir / "bin"
    pinned_dlls = sorted(dll_dir.glob("*.dll"))
    dll_bundle_sha256 = sha256(b"".join(d.read_bytes() for d in pinned_dlls)).hexdigest() if pinned_dlls else None

    build_manifest_path = runner_dir / "build_manifest.json"
    build_manifest = json.loads(build_manifest_path.read_text("utf-8")) if build_manifest_path.is_file() else {}
    suite_meta = json.loads((suite_dir / "suite_meta.json").read_text("utf-8"))

    modes = [m.strip() for m in args.modes.split(",") if m.strip()]
    trials_diag: list[dict] = []

    if "offline" in modes:
        rows, diag = run_trial(
            models_dir, bin_dir, "offline", suite_dir / "suite.tsv",
            threads=args.threads, max_preflight_cpu=args.max_preflight_cpu, max_other_cpu=args.max_other_cpu,
            dll_dir=dll_dir,
        )
        (out_dir / "offline.jsonl").write_text("\n".join(json.dumps(r, ensure_ascii=False) for r in rows) + "\n", "utf-8")
        trials_diag.append(diag)

    if "live" in modes:
        rows, diag = run_trial(
            models_dir, bin_dir, "live", suite_dir / "suite.tsv",
            threads=args.threads, max_preflight_cpu=args.max_preflight_cpu, max_other_cpu=args.max_other_cpu,
            stream_work_stats=args.stream_work_stats, dll_dir=dll_dir, frame_ms=args.frame_ms,
        )
        (out_dir / "live.jsonl").write_text("\n".join(json.dumps(r, ensure_ascii=False) for r in rows) + "\n", "utf-8")
        sw = diag.pop("_stream_work_stats", [])
        if sw:
            if len(sw) == len(rows):
                sw = [{"id": r["id"], **s} for r, s in zip(rows, sw)]
            (out_dir / "stream_work_stats.jsonl").write_text(
                "\n".join(json.dumps(s, ensure_ascii=False) for s in sw) + "\n", "utf-8"
            )
        trials_diag.append(diag)

    if "memory" in modes:
        for k in range(args.memory_runs):
            rows, diag = run_trial(
                models_dir, bin_dir, "memory", suite_dir / "memory.tsv",
                threads=args.threads, max_preflight_cpu=args.max_preflight_cpu, max_other_cpu=args.max_other_cpu,
                dll_dir=dll_dir,
            )
            diag["run_index"] = k
            (out_dir / f"memory-{k}.jsonl").write_text("\n".join(json.dumps(r, ensure_ascii=False) for r in rows) + "\n", "utf-8")
            trials_diag.append(diag)

    run_meta = {
        "timestamp_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "host": host_info(),
        "threads": args.threads,
        "frame_ms": args.frame_ms,
        "stream_work_stats": args.stream_work_stats,
        "accelerator": "cpu",
        "language": "auto",
        "suite_version": suite_meta.get("suite_version"),
        "suite_total_clips": suite_meta.get("total_clips"),
        "suite_total_audio_sec": suite_meta.get("total_audio_sec"),
        "suite_wav_bundle_sha256": sha256(
            "".join(it["wav_sha256"] for it in suite_meta["items"]).encode("utf-8")
        ).hexdigest(),
        "build_manifest": build_manifest,
        "runtime_dll_bundle_sha256": dll_bundle_sha256,
        "trials": trials_diag,
    }
    (out_dir / "run_meta.json").write_text(json.dumps(run_meta, indent=2), "utf-8")
    print("Run complete ->", out_dir, flush=True)


if __name__ == "__main__":
    main()
