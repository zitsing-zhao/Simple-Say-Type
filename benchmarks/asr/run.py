"""Run the built benchmark programs one at a time and keep their raw output in WORK/out.

    uv run --with psutil python -I run.py --work DIR [--only offline,phrases,lid,memory,live,threads,ablate,strength] [--match live2-tiny]

Waits for an idle PC before every timed step and records the load it saw. Use it alone: no builds, no other benchmark.
"""
import argparse, json, os, platform, re, shutil, subprocess, time
from pathlib import Path
import psutil

ap = argparse.ArgumentParser()
ap.add_argument("--work", type=Path, required=True)
ap.add_argument("--sv", type=Path, help="sensevoice-runner.exe")
ap.add_argument("--tiny", type=Path, help="tinyasr-runner.exe")
ap.add_argument("--only", default="offline,phrases,lid,memory,live")
ap.add_argument("--match", default="", help="regex: repeat only these steps, e.g. live2-tiny; the new result replaces the old")
a = ap.parse_args()
W = a.work.resolve()
SV = a.sv or W / "sv/release/sensevoice-runner.exe"
TINY = a.tiny or W / "target/release/tinyasr-runner.exe"
OUT = W / "out"
OUT.mkdir(exist_ok=True)
LOG = OUT / "steps.jsonl"


def step(name, engine, mode, manifest, threads=4):
    if not re.search(a.match, name):
        return
    for _ in range(24):
        load = psutil.cpu_percent(5)
        if load < 20:
            break
    env = dict(os.environ, SST_BENCH_MODELS=str(W / "models"))
    if threads != 4:
        env["SAYIT_ASR_THREADS"] = str(threads)  # 4 is what the app picks for SenseVoice
    cmd = [str(SV if engine == "sv" else TINY), mode, "--manifest", str(manifest), "--out", str(OUT / f"{name}.jsonl")]
    if engine == "tiny":
        cmd += ["--models", str(W / "models"), "--threads", str(threads)]
    t = time.time()
    p = subprocess.Popen(cmd, env=env, cwd=OUT, stderr=subprocess.PIPE)
    me, others = psutil.Process(p.pid), []
    psutil.cpu_percent(None)
    while p.poll() is None:
        try:
            mine0, t0 = sum(me.cpu_times()[:2]), time.time()
            time.sleep(2)
            mine = (sum(me.cpu_times()[:2]) - mine0) / (time.time() - t0) / psutil.cpu_count() * 100
            others.append(max(0, psutil.cpu_percent(None) - mine))
        except psutil.NoSuchProcess:
            break
    if p.returncode:
        raise SystemExit(f"{name} failed: {p.stderr.read().decode(errors='replace')[-2000:]}")
    rec = dict(name=name, load_before=load, other_load=round(sum(others) / max(1, len(others)), 1), sec=round(time.time() - t, 1),
               battery=getattr(psutil.sensors_battery(), "power_plugged", None))
    print(rec, flush=True)
    with LOG.open("a") as f:
        f.write(json.dumps(rec) + "\n")


def untimed(name, exe, mode, manifest, *args, **env):
    """Accuracy only, so load on the PC does not matter."""
    if re.search(a.match, name):
        subprocess.run([str(exe), mode, "--manifest", str(manifest), "--out", str(OUT / f"{name}.jsonl"), *args],
                       env=dict(os.environ, SST_BENCH_MODELS=str(W / "models"), **env), cwd=OUT, check=True, stderr=subprocess.DEVNULL)
        print(name, flush=True)


def pick(name, sets, edit=lambda l: l):
    """The offline manifest reduced to these sets."""
    p = W / f"{name}.tsv"
    p.write_text("".join(edit(l) for l in (W / "offline.tsv").read_text("utf-8").splitlines(True) if l.startswith(sets)), "utf-8")
    return p


only = a.only.split(",")
(OUT / "machine.json").write_text(json.dumps(dict(cpu=platform.processor(), os=platform.platform(), logical=psutil.cpu_count(), physical=psutil.cpu_count(False), ram_gb=round(psutil.virtual_memory().total / 2**30, 1))))
if "offline" in only:
    step("offline-sv", "sv", "offline", W / "offline.tsv")
    step("offline-tiny", "tiny", "offline", W / "offline.tsv")
if "threads" in only:
    base = pick("base", "read-")
    for n in (1, 2, 4, 6):
        for e in ("sv", "tiny"):
            step(f"threads{n}-{e}", e, "offline", base, n)
if "phrases" in only:
    step("phrases-tiny", "tiny", "offline", W / "phrases.tsv")
if "lid" in only:
    step("lid", "tiny", "lid", pick("lid", ("read-", "talk-", "tech-")))
if "ablate" in only:
    m = pick("ablate", ("read-", "talk-", "tech-"))
    for name, args in (("base", ()), ("noitn", ("--itn", "off")), ("zh", ("--language", "zh")), ("pad0", ("--pad", "0"))):
        untimed(f"abl-{name}", SV, "ablate", m, *args)
    plain = W / "x64"  # the same program with only the generic CPU kernels
    plain.mkdir(exist_ok=True)
    for f in [SV, *SV.parent.glob("*.dll")]:
        if not f.name.startswith("ggml-cpu-") or f.name == "ggml-cpu-x64.dll":
            shutil.copy2(f, plain)
    untimed("abl-x64", plain / SV.name, "ablate", m)
if "strength" in only:
    absent = "GitHub|pull request|PostgreSQL|Kubernetes|Redis|TypeScript|WebSocket|Docker|nginx|Rust|React|memo|bug|API|JSON"
    decoy = pick("decoy", ("read-", "talk-"), lambda l: l.rstrip("\n") + absent + "\n")
    for q in ("1.5", "3", "5", "8"):
        for name, m in (("phr", W / "phrases.tsv"), ("dec", decoy)):
            untimed(f"{name}-{q}", TINY, "offline", m, "--models", str(W / "models"), SST_BENCH_PHRASE_SCORE=q)
if "memory" in only:
    for k in range(3):
        for e in ("sv", "tiny"):
            step(f"memory{k}-{e}", e, "memory", W / "memory.tsv")
if "live" in only:
    lines = (W / "live.tsv").read_text("utf-8").splitlines(True)
    third = -(-len(lines) // 3)
    for k in range(3):  # alternate engines, so a warm or busy spell does not hit only one
        m = W / f"live{k}.tsv"
        m.write_text("".join(lines[k * third:(k + 1) * third]), "utf-8")
        for e in (("sv", "tiny"), ("tiny", "sv"))[k % 2]:
            step(f"live{k}-{e}", e, "live", m)
