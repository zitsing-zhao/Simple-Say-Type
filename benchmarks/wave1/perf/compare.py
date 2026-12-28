"""Compare matched release runners. Only the synthetic fixtures are read."""
import hashlib
import json
from pathlib import Path
import re
import runpy
import shutil
from statistics import median, quantiles
import sys
import tempfile

trial = runpy.run_path(str(Path(__file__).with_name("baseline.py")))["trial"]


def measure(assets, runner, libraries, mode, clips):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        # MSVC can relink DLLs between builds. Pin identical native code for all arms.
        for file in [runner, *libraries]:
            shutil.copy2(file, root)
        manifest = root / "clips.tsv"
        manifest.write_text("".join(f"{i}\t{clip}\tauto\n" for i, clip in enumerate(clips)), "utf8")
        raw = trial(assets, mode, manifest, root, root / runner.name)
    if mode != "live":
        if len(raw) != 2 * len(clips):
            raise RuntimeError("missing probe rows")
        raw = [result | probe for probe, result in zip(raw[::2], raw[1::2])]
    if [r["id"] for r in raw] != list(map(str, range(len(clips)))) or not all(r["text"].strip() for r in raw):
        raise RuntimeError("missing finals")
    return raw


def distribution(values):
    if len(values) < 2:
        return values
    return [round(median(values), 2), round(quantiles(values, n=20, method="inclusive")[-1], 2)]


def flat(text):
    return re.sub("[^a-z0-9]", "", text.lower())


def report(rows, reference, terms):
    captions = [next((t for t, s in r["partials"] if s.strip()), None) for r in rows]
    hits = [flat(w) in flat(r["text"]) for r, words in zip(rows, terms) for w in words]
    print("n", len(rows), "exact finals", sum(r["text"] == b["text"] for r, b in zip(rows, reference)),
          "term hits", sum(hits), "/", len(hits))
    print("first / finish ms", distribution([t for t in captions if t is not None]),
          distribution([r["final_ms"] for r in rows]), "missing captions", captions.count(None))
    print("private after MiB", median(r["private_mb"] for r in rows))
    if "loading" in rows[0]:
        print("loading / ready ms", *(distribution([r[k] for r in rows]) for k in ("loading", "ready")),
              "observed before frame one", sum(r["loading"] < 200 for r in rows))
        print("private before / empty MiB", *(median(r[k]["private_mb"] for r in rows) for k in ("before", "empty")))
        if len(rows) == 1:
            print("expiry ms", rows[0]["wait"])


def block(assets, runner, libraries, mode, clips):
    for attempt in range(4):
        try:
            return measure(assets, runner, libraries, mode, clips)
        except SystemExit as error:
            if attempt == 3 or "Busy trial" not in str(error):
                raise
            print("Busy trial discarded, retrying", flush=True)


if __name__ == "__main__":
    assets, builds = map(lambda arg: Path(arg).resolve(), sys.argv[1:3])
    names = [f"tech-{'en' if i < 8 else 'mixed'}/{i}" for i in range(16)]
    clips = [assets / "audio/offline" / (name.replace("/", "_") + ".wav") for name in names]
    meta = json.loads((assets / "meta.json").read_text("utf8"))
    terms = [meta["offline:" + name]["phrases"].split("|") for name in names]
    reference = None
    libraries = sorted((builds / "ddb58f7-warm/bin").glob("*.dll"))
    if not libraries:
        raise RuntimeError("no release DLLs")
    print("DLL set", hashlib.sha256(b"".join(f.read_bytes() for f in libraries)).hexdigest())
    for rev, mode, n in [("5bccac6-warm", "live", 16), ("ddb58f7-warm", "live", 16),
                         ("5bccac6", "reload", 16), ("ddb58f7", "reload", 16),
                         ("bd232d5", "idle", 1)]:
        if mode == "live" and "--reload-only" in sys.argv:
            continue
        runner = builds / rev / "bin/sensevoice-runner.exe"
        print(rev, mode, hashlib.sha256(runner.read_bytes()).hexdigest(), flush=True)
        rows = []
        size = 4 if mode == "reload" else n
        for i in range(0, n, size):
            rows.extend(block(assets, runner, libraries, mode, clips[i:i + size]))
        if rev.startswith("5bccac6"):
            reference = rows
        report(rows, reference, terms)
