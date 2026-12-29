"""Run Wave 3 Round 2 model comparisons one model at a time on identical supported inputs.

Reuses the idle-check and isolated-environment conventions from benchmarks/asr/run.py and
benchmarks/wave1/perf/baseline.py. Never modifies real app data or the source fixtures directory.

Usage (deferred to exclusive timing slot):
    uv run --with psutil python -I benchmarks/wave3/models/run.py --work "$env:TEMP\\sst-wave3-models" --fixtures "$env:TEMP\\sst-asr-bench"
    uv run --with psutil python -I benchmarks/wave3/models/run.py --work "$env:TEMP\\sst-wave3-models" --fixtures "$env:TEMP\\sst-asr-bench" --profile smoke
"""
from __future__ import annotations

import argparse
import json
import os
import platform
import re
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[2]
CATALOG_PATH = HERE / "catalog_pins.json"

CORE_SETS = ("read-en", "read-zh", "talk-en", "talk-zh", "talk-mixed", "tech-en", "tech-mixed")
DERIVED_SETS = ("quiet-en", "quiet-zh", "babble5dB-en", "babble5dB-zh", "hiss10dB-en", "hiss10dB-zh", "pause3s-en", "pause3s-zh")
SMOKE_SETS = ("tech-en", "tech-mixed")
COMPETING_PROCS = {
    "cargo", "rustc", "cl", "link", "cmake", "ninja", "esbuild",
    "clang", "clang-cl", "lld-link", "tinyasr-runner", "sensevoice-runner", "model-runner",
}


def load_catalog() -> dict[str, Any]:
    return json.loads(CATALOG_PATH.read_text("utf-8"))


def is_subpath(child: Path, parent: Path) -> bool:
    try:
        child.resolve().relative_to(parent.resolve())
        return True
    except ValueError:
        return False


def assert_safe_work(work: Path) -> Path:
    resolved = work.resolve()
    if is_subpath(resolved, REPO_ROOT):
        raise SystemExit(f"Refusing to write benchmark work inside repository: {resolved}")
    local_app = os.environ.get("LOCALAPPDATA")
    if local_app:
        for name in ("com.simplesaytype.app", "com.sayit.app"):
            app_dir = Path(local_app) / name
            if is_subpath(resolved, app_dir) or is_subpath(app_dir, resolved):
                raise SystemExit(f"Refusing to write inside protected app data directory: {app_dir}")
    return resolved


def select_models(catalog: dict[str, Any], spec: str) -> list[dict[str, Any]]:
    models = catalog["models"]
    if spec.strip().lower() == "all":
        return list(models)
    by_key = {}
    for m in models:
        by_key[m["id"].lower()] = m
        by_key[m["alias"].lower()] = m
    out: list[dict[str, Any]] = []
    seen: set[str] = set()
    for raw in spec.split(","):
        k = raw.strip().lower()
        if not k:
            continue
        if k not in by_key:
            raise SystemExit(f"Unknown model {raw!r}; valid: {', '.join(m['alias'] for m in models)}")
        m = by_key[k]
        if m["id"] not in seen:
            seen.add(m["id"])
            out.append(m)
    return out


def default_fixtures_dir(work: Path) -> Path:
    if (work / "offline.tsv").is_file() and (work / "meta.json").is_file():
        return work
    temp = os.environ.get("TEMP") or os.environ.get("TMP")
    if temp:
        cand = Path(temp) / "sst-asr-bench"
        if (cand / "offline.tsv").is_file():
            return cand
    return work


def default_runner_path(work: Path) -> Path:
    candidates = [
        work / "target" / "release" / "model-runner.exe",
        work / "sv" / "release" / "model-runner.exe",
    ]
    temp = os.environ.get("TEMP") or os.environ.get("TMP")
    if temp:
        candidates.append(Path(temp) / "sst-asr-bench" / "sv" / "release" / "model-runner.exe")
    for c in candidates:
        if c.is_file():
            return c
    return candidates[0]


def msbuild_cpu(psutil: Any) -> dict[int, float]:
    times: dict[int, float] = {}
    for p in psutil.process_iter(["name"]):
        if (p.info["name"] or "").lower() == "msbuild.exe":
            try:
                times[p.pid] = sum(p.cpu_times()[:2])
            except psutil.NoSuchProcess:
                pass
    return times


def competing_busy(psutil: Any, idle_msbuild: dict[int, float], runner_pid: int | None = None) -> bool:
    if any(idle_msbuild.get(pid) != cpu for pid, cpu in msbuild_cpu(psutil).items()):
        return True
    for p in psutil.process_iter(["name", "pid"]):
        if p.info["pid"] == runner_pid:
            continue
        nm = (p.info["name"] or "").lower().removesuffix(".exe")
        if nm in COMPETING_PROCS:
            return True
    return False


def wait_for_idle(psutil: Any, max_preflight_cpu: float = 12.0) -> tuple[float, dict[int, float]]:
    for _ in range(24):
        idle_msbuild = msbuild_cpu(psutil)
        load = psutil.cpu_percent(3)
        if load < max_preflight_cpu and not competing_busy(psutil, idle_msbuild):
            return load, idle_msbuild
    raise SystemExit("No idle timing window (<12% CPU with no competing build/benchmark processes)")


def parse_tsv_lines(path: Path) -> list[tuple[str, str, str, str]]:
    rows = []
    for line in path.read_text("utf-8").splitlines():
        if not line.strip():
            continue
        f = line.split("\t")
        rows.append((f[0], f[1], f[2], f[3] if len(f) > 3 else ""))
    return rows


def write_tsv(path: Path, rows: list[tuple[str, str, str, str]]) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("".join(f"{a}\t{b}\t{c}\t{d}\n" for a, b, c, d in rows), "utf-8")
    return path


def build_manifests(fixtures: Path, out_manifests: Path, profile: str, include_derived: bool) -> dict[str, Any]:
    meta = json.loads((fixtures / "meta.json").read_text("utf-8"))
    offline_all = parse_tsv_lines(fixtures / "offline.tsv")
    live_all = parse_tsv_lines(fixtures / "live.tsv") if (fixtures / "live.tsv").is_file() else []

    if profile == "smoke":
        wanted_sets = set(SMOKE_SETS)
    else:
        wanted_sets = set(CORE_SETS) | (set(DERIVED_SETS) if include_derived else set())

    offline_multi = [
        r for r in offline_all
        if meta.get(f"offline:{r[0]}", {}).get("set") in wanted_sets
    ]
    offline_en = [r for r in offline_multi if r[2] == "en"]
    if not offline_multi or not offline_en:
        raise SystemExit(f"No matching clips found in {fixtures / 'offline.tsv'} for profile={profile}")

    # Choose an English clip for memory trials so SenseVoice, Fun-ASR Nano, and Parakeet run
    # on the exact same supported audio. Prefer pause3s-en (analogous to pause3s-zh in asr/prepare.py).
    mem_clip = next(
        (r for r in offline_all if meta.get(f"offline:{r[0]}", {}).get("set") == "pause3s-en"),
        offline_en[0],
    )

    if profile == "smoke":
        live_multi_blocks = [offline_multi]
        live_en_blocks = [offline_en]
    else:
        if not live_all:
            raise SystemExit(f"Missing live fixtures in {fixtures / 'live.tsv'}")
        third = -(-len(live_all) // 3)
        live_multi_blocks = [live_all[k * third:(k + 1) * third] for k in range(3)]
        live_en_blocks = [[r for r in blk if r[2] == "en"] for blk in live_multi_blocks]

    paths: dict[str, Any] = {
        "offline_multi": str(write_tsv(out_manifests / "offline_multi.tsv", offline_multi)),
        "offline_en": str(write_tsv(out_manifests / "offline_en.tsv", offline_en)),
        "memory_en": str(write_tsv(out_manifests / "memory_en.tsv", [mem_clip])),
        "live_multi_blocks": [
            str(write_tsv(out_manifests / f"live_multi_{k}.tsv", blk))
            for k, blk in enumerate(live_multi_blocks) if blk
        ],
        "live_en_blocks": [
            str(write_tsv(out_manifests / f"live_en_{k}.tsv", blk))
            for k, blk in enumerate(live_en_blocks) if blk
        ],
        "counts": {
            "offline_multi": len(offline_multi),
            "offline_en": len(offline_en),
            "live_multi": sum(len(b) for b in live_multi_blocks),
            "live_en": sum(len(b) for b in live_en_blocks),
            "memory_clip_id": mem_clip[0],
            "memory_clip_lang": mem_clip[2],
        },
    }
    return paths


def isolated_env(models_dir: Path, sandbox_dir: Path, threads: str) -> dict[str, str]:
    sandbox_dir.mkdir(parents=True, exist_ok=True)
    env = dict(
        os.environ,
        SST_BENCH_MODELS=str(models_dir),
        LOCALAPPDATA=str(sandbox_dir),
        APPDATA=str(sandbox_dir),
        USERPROFILE=str(sandbox_dir),
        TEMP=str(sandbox_dir),
        TMP=str(sandbox_dir),
    )
    if threads == "auto":
        env.pop("SAYIT_ASR_THREADS", None)
    else:
        env["SAYIT_ASR_THREADS"] = str(int(threads))
    return env


def run_step(
    psutil: Any,
    runner: Path,
    out_dir: Path,
    log_path: Path,
    models_dir: Path,
    sandbox_dir: Path,
    name: str,
    mode: str,
    model_id: str | None,
    manifest: Path | None,
    accelerator: str,
    language: str,
    threads: str,
    max_other_cpu: float,
    idle_check: bool,
    match_re: str,
    dry_run: bool,
) -> None:
    if match_re and not re.search(match_re, name):
        return
    out_file = out_dir / (f"{name}.json" if mode == "devices" else f"{name}.jsonl")
    cmd = [str(runner), mode, "--out", str(out_file)]
    if model_id:
        cmd += ["--model", model_id, "--accelerator", accelerator, "--language", language]
    if manifest:
        cmd += ["--manifest", str(manifest)]

    if dry_run:
        print(f"[dry-run] {name}: {' '.join(cmd)}", flush=True)
        return

    if not runner.is_file():
        raise SystemExit(f"Runner binary not found: {runner}. Build benchmarks/wave3/models/runner first.")

    if mode == "devices":
        subprocess.run(
            cmd,
            env=isolated_env(models_dir, sandbox_dir, threads),
            cwd=out_dir,
            check=True,
        )
        print(f"[devices] wrote {out_file}", flush=True)
        return

    if idle_check:
        load_before, idle_msbuild = wait_for_idle(psutil)
    else:
        load_before, idle_msbuild = psutil.cpu_percent(0.5), {}

    t0 = time.monotonic()
    p = subprocess.Popen(
        cmd,
        env=isolated_env(models_dir, sandbox_dir, threads),
        cwd=out_dir,
        stderr=subprocess.PIPE,
    )
    proc = psutil.Process(p.pid)
    psutil.cpu_percent(None)
    others: list[float] = []
    while p.poll() is None:
        if idle_check and competing_busy(psutil, idle_msbuild, p.pid):
            p.terminate()
            p.wait(timeout=10)
            raise SystemExit(f"{name}: competing build or benchmark detected; aborting timed batch")
        try:
            s0 = time.monotonic()
            c0 = sum(proc.cpu_times()[:2])
            total_cpu = psutil.cpu_percent(1)
            used_cpu = sum(proc.cpu_times()[:2]) - c0
            dt = max(0.05, time.monotonic() - s0)
            mine_pct = 100.0 * used_cpu / dt / max(1, psutil.cpu_count() or 1)
            others.append(max(0.0, total_cpu - mine_pct))
        except psutil.NoSuchProcess:
            break

    p.wait()
    stderr_txt = p.stderr.read().decode("utf-8", errors="replace") if p.stderr else ""
    if p.returncode != 0:
        raise SystemExit(f"{name} failed (exit {p.returncode}):\n{stderr_txt[-2000:]}")

    mean_other = round(sum(others) / max(1, len(others)), 1)
    max_other = round(max(others) if others else 0.0, 1)
    rec = {
        "name": name,
        "mode": mode,
        "model_id": model_id,
        "accelerator": accelerator,
        "threads": threads,
        "load_before": round(load_before, 1),
        "other_load_mean": mean_other,
        "other_load_max": max_other,
        "sec": round(time.monotonic() - t0, 1),
        "idle_check": idle_check,
        "battery_plugged": getattr(psutil.sensors_battery(), "power_plugged", None),
    }
    print(json.dumps(rec), flush=True)
    with log_path.open("a", encoding="utf-8") as f:
        f.write(json.dumps(rec) + "\n")
    if idle_check and max_other >= max_other_cpu:
        raise SystemExit(
            f"{name}: contaminated trial (max_other_cpu={max_other}% >= {max_other_cpu}%); discard and re-run on idle PC"
        )


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Wave 3 Round 2 model comparison runner")
    ap.add_argument("--work", type=Path, required=True, help="Isolated output work directory (outside repo & app data)")
    ap.add_argument("--fixtures", type=Path, default=None, help="Existing prepared ASR fixture directory (default: --work or %%TEMP%%\\sst-asr-bench)")
    ap.add_argument("--models-dir", type=Path, default=None, help="Directory holding <model_id>/*.gguf (default: <work>/models)")
    ap.add_argument("--runner", type=Path, default=None, help="Path to model-runner.exe")
    ap.add_argument("--models", default="sv,funasr,parakeet", help="Comma-separated model aliases/IDs or 'all'")
    ap.add_argument("--only", default="devices,offline,live,memory", help="Comma-separated phases")
    ap.add_argument("--profile", choices=["full", "smoke"], default="full")
    ap.add_argument("--include-derived", action="store_true", help="Include quiet/babble/hiss/pause3s derived sets in offline")
    ap.add_argument("--tag", default="out", help="Output subdirectory under --work (e.g. out, out_smoke, out_default_threads)")
    ap.add_argument("--threads", default="4", help="Integer SAYIT_ASR_THREADS (primary: 4) or 'auto' (app per-arch default)")
    ap.add_argument("--accelerator", choices=["cpu", "auto", "gpu"], default="cpu")
    ap.add_argument("--language", default="auto")
    ap.add_argument("--memory-runs", type=int, default=3)
    ap.add_argument("--max-other-cpu", type=float, default=20.0)
    ap.add_argument("--no-idle-check", action="store_true")
    ap.add_argument("--match", default="", help="Regex filter on step names")
    ap.add_argument("--dry-run", action="store_true", help="Generate manifests and print planned commands without executing")
    args = ap.parse_args(argv)

    catalog = load_catalog()
    work = assert_safe_work(args.work)
    fixtures = (args.fixtures or default_fixtures_dir(work)).resolve()
    models_dir = (args.models_dir or (work / "models")).resolve()
    runner = (args.runner or default_runner_path(work)).resolve()
    chosen = select_models(catalog, args.models)
    only = {s.strip().lower() for s in args.only.split(",") if s.strip()}

    out_dir = work / args.tag
    out_dir.mkdir(parents=True, exist_ok=True)
    manifests = build_manifests(fixtures, out_dir / "manifests", args.profile, args.include_derived)
    sandbox_dir = out_dir / "sandbox_env"
    log_path = out_dir / "steps.jsonl"

    psutil = None
    if not args.dry_run:
        import psutil as _psutil  # type: ignore
        psutil = _psutil
        (out_dir / "machine.json").write_text(
            json.dumps(
                {
                    "cpu": platform.processor(),
                    "os": platform.platform(),
                    "logical": psutil.cpu_count(),
                    "physical": psutil.cpu_count(False),
                    "ram_gb": round(psutil.virtual_memory().total / 2**30, 1),
                },
                indent=2,
            ) + "\n",
            "utf-8",
        )

    plan = {
        "provenance": "simulated",
        "catalog_source_commit": catalog["catalog_source_commit"],
        "tag": args.tag,
        "profile": args.profile,
        "include_derived": args.include_derived,
        "threads": args.threads,
        "accelerator": args.accelerator,
        "language": args.language,
        "max_other_cpu_gate": args.max_other_cpu,
        "idle_check": not args.no_idle_check,
        "models": [m["id"] for m in chosen],
        "manifests": manifests,
    }
    (out_dir / "run_plan.json").write_text(json.dumps(plan, indent=2) + "\n", "utf-8")

    # Pre-check that requested models exist on disk before starting timed runs.
    if not args.dry_run and (only & {"offline", "live", "memory"}):
        missing = [
            f"{m['id']}/{m['file']}"
            for m in chosen
            if not (models_dir / m["id"] / m["file"]).is_file()
        ]
        if missing:
            raise SystemExit(
                "Missing model weights in --models-dir:\n  "
                + "\n  ".join(missing)
                + "\nRun fetch_models.py fetch --work ... --allow-download during the approved slot first."
            )

    idle_check = not args.no_idle_check

    def invoke(name: str, mode: str, model_id: str | None = None, manifest: str | None = None) -> None:
        run_step(
            psutil=psutil,
            runner=runner,
            out_dir=out_dir,
            log_path=log_path,
            models_dir=models_dir,
            sandbox_dir=sandbox_dir,
            name=name,
            mode=mode,
            model_id=model_id,
            manifest=Path(manifest) if manifest else None,
            accelerator=args.accelerator,
            language=args.language,
            threads=args.threads,
            max_other_cpu=args.max_other_cpu,
            idle_check=idle_check,
            match_re=args.match,
            dry_run=args.dry_run,
        )

    if "devices" in only:
        invoke("devices", "devices")

    if "offline" in only:
        for m in chosen:
            en_only = m["supported_langs"] == ["en"]
            mpath = manifests["offline_en"] if en_only else manifests["offline_multi"]
            invoke(f"offline-{m['alias']}", "offline", m["id"], mpath)

    if "memory" in only:
        for k in range(args.memory_runs):
            order = chosen[k % len(chosen):] + chosen[:k % len(chosen)]
            for m in order:
                invoke(f"memory{k}-{m['alias']}", "memory", m["id"], manifests["memory_en"])

    if "live" in only:
        n_blocks = max(len(manifests["live_multi_blocks"]), len(manifests["live_en_blocks"]))
        for k in range(n_blocks):
            order = chosen[k % len(chosen):] + chosen[:k % len(chosen)]
            for m in order:
                en_only = m["supported_langs"] == ["en"]
                blks = manifests["live_en_blocks"] if en_only else manifests["live_multi_blocks"]
                if k < len(blks):
                    invoke(f"live{k}-{m['alias']}", "live", m["id"], blks[k])

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
