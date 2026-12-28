"""Windows V3 sanity benchmark. Requires the existing ASR benchmark assets and psutil."""
import json
import os
from pathlib import Path
from statistics import median, quantiles
import subprocess
import sys
import tempfile
import time

import psutil


def msbuild_cpu():
    # MSBuild keeps worker processes around after the native build finishes.
    times = {}
    for p in psutil.process_iter(["name"]):
        if (p.info["name"] or "").lower() == "msbuild.exe":
            try:
                times[p.pid] = sum(p.cpu_times()[:2])
            except psutil.NoSuchProcess:
                pass
    return times


def busy(idle_nodes, runner_pid=None):
    if any(idle_nodes.get(pid) != cpu for pid, cpu in msbuild_cpu().items()):
        return True
    builds = {"cargo", "rustc", "cl", "link", "cmake", "ninja", "esbuild",
              "clang", "clang-cl", "lld-link", "tinyasr-runner", "sensevoice-runner"}
    return any(p.info["pid"] != runner_pid and (p.info["name"] or "").lower().removesuffix(".exe") in builds
               for p in psutil.process_iter(["name", "pid"]))


def trial(work, mode, manifest, directory, runner=None):
    for _ in range(20):
        idle_nodes = msbuild_cpu()
        load = psutil.cpu_percent(3)
        if load < 12 and not busy(idle_nodes):
            break
    else:
        raise SystemExit("No idle window")
    output = directory / "raw.jsonl"
    env = dict(SST_BENCH_MODELS=str(work / "models"), SAYIT_ASR_THREADS="4",
               LOCALAPPDATA=str(directory), APPDATA=str(directory), USERPROFILE=str(directory),
               TEMP=str(directory), TMP=str(directory), SystemRoot=os.environ["SystemRoot"])
    args = [runner or work / "sv/release/sensevoice-runner.exe", mode, "--manifest", manifest, "--out", output]
    samples = []
    with subprocess.Popen(args, cwd=directory, env=env, stderr=subprocess.DEVNULL) as child:
        proc = psutil.Process(child.pid)
        psutil.cpu_percent()
        while child.poll() is None:
            if busy(idle_nodes, child.pid):
                child.terminate()
                raise SystemExit("Competing build or benchmark, discard batch")
            try:
                start = time.monotonic()
                cpu = sum(proc.cpu_times()[:2])
                total = psutil.cpu_percent(1)
                used = sum(proc.cpu_times()[:2]) - cpu
                samples.append(max(0, total - 100 * used / (time.monotonic() - start) / psutil.cpu_count()))
            except psutil.NoSuchProcess:
                break
        if child.wait() or not samples:
            raise SystemExit("Runner failed or too few samples")
    print(mode, "pre / max other CPU %", load, round(max(samples), 1), flush=True)
    if max(samples) >= 20:
        raise SystemExit("Busy trial, discard batch")
    return [json.loads(line) for line in output.read_text("utf8").splitlines()]


def report(live, memory):
    if len(live) != 16 or not all(row["text"].strip() for row in live):
        raise SystemExit("Missing finals")
    first = [next((t for t, text in row["partials"] if text.strip()), None) for row in live]
    for metric, values in (("first caption", [t for t in first if t is not None]),
                           ("finish", [row["final_ms"] for row in live])):
        print(metric, "n", len(values))
        if len(values) >= 2:
            print("p50 / p95 ms", median(values), quantiles(values, n=20, method="inclusive")[-1])
    seconds = sum(row["sec"] for row in live)
    print("audio s / CPU ms per s", seconds, sum(row["cpu_ms"] for row in live) / seconds)
    print("median post-live private / WS MiB", *(median(row[k] for row in live) for k in ("private_mb", "ws_mb")))
    print("memory step / individual ms / median private / WS MiB")
    for step in ("loaded", "decode0", "unloaded", "reloaded", "first decode after reload"):
        rows = [next(row for row in run if row["step"] == step) for run in memory]
        times = "unmeasured" if step == "unloaded" else [row["ms"] for row in rows]
        print(step, times, *(median(row[k] for row in rows) for k in ("private_mb", "ws_mb")))


if __name__ == "__main__":
    work = Path(sys.argv[1]).resolve()
    clips = [work / "audio/offline" / f"tech-{'en' if i < 8 else 'mixed'}_{i}.wav" for i in range(16)]
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        manifest = root / "clips.tsv"
        manifest.write_text("".join(f"{i}\t{clip}\tauto\n" for i, clip in enumerate(clips)), "utf8")
        live = trial(work, "live", manifest, root)
        memory = [trial(work, "memory", manifest, root) for _ in range(3)]
    report(live, memory)
