"""Default is a read-only fixture and schedule check. Windows automation requires --live."""
import argparse
from collections import Counter, defaultdict
import csv
from dataclasses import dataclass
from hashlib import sha256
import json
from math import ceil
from pathlib import Path
from statistics import median
import tempfile
import wave

BUNDLE = "4afb1f70a17ce8a2264aba9bef8ccecbdec4a070caa3ba8da453e66eab2d3923"
RELIABILITY = ("opening", "second-key", "cancel", "target-changed", "target-closed",
               "gap", "ai-error", "ai-slow", "ai-never", "edit", "edit-keys", "selection-moved", "password")
QWEN = ("qwen", "qwen-refused", "qwen-drop", "qwen-silent", "qwen-cancel", "qwen-edit", "qwen-resources")
EDIT = {"edit", "edit-keys", "qwen-edit", "selection-moved"}
GROUPS = ("fast", "all", "latency", "raw", "smart", "parity", "parity-raw", "parity-light",
          "reliability", "resources", "cloud")
TIMES = ("key_open_ms", "key_packet_ms", "key_caption_ms", "stop_closed_ms", "stop_final_ms",
         "stop_sent_ms", "stop_arrival_ms", "reload_ms")
METRICS = TIMES + ("private_bytes", "ws_bytes", "cpu_ms", "cpu_one_core_pct")
FIELDS = ("case", "mode", "style", "clip", "iteration", "stage", "pid", "ok", "failure",
          "opens", "closes", "sends", "changes", "decoy_changes", "menus", "mock_calls", "chars",
          "text_sha256", "exact", "loaded", "processes", "webviews", "sample_ms") + METRICS


@dataclass(frozen=True)
class Clip:
    name: str
    path: Path
    seconds: float


@dataclass(frozen=True)
class Trial:
    case: str
    mode: str
    style: str
    clip: Clip
    iteration: int

    def row(self, stage="dictation"):
        return dict(case=self.case, mode=self.mode, style=self.style, clip=self.clip.name,
                    iteration=self.iteration, stage=stage, ok=1, failure="")


def suite(directory):
    meta = json.loads((directory / "suite_meta.json").read_text("utf8"))
    clips, hashes = [], []
    for item in meta["items"]:
        path = Path(item["wav"])
        if not path.is_relative_to(directory) or path.resolve() != path:
            raise ValueError("unexpected fixture path")
        digest = sha256(path.read_bytes()).hexdigest()
        if digest != item["wav_sha256"]:
            raise ValueError("fixture changed")
        hashes.append(digest)
        with wave.open(str(path)) as wav:
            if (wav.getframerate(), wav.getnchannels(), wav.getsampwidth()) != (16000, 1, 2):
                raise ValueError("unexpected Wave 3 format")
            clips.append(Clip(item["id"], path, wav.getnframes()/16000))
    if (meta["suite_version"] != "wave3-baseline-v1" or len(clips) != 40
            or sha256("".join(hashes).encode()).hexdigest() != BUNDLE):
        raise ValueError("expected the pinned Wave 3 suite")
    return clips


def plan(scenario, clips):
    pairs = []
    for style in ("raw", "smart"):
        if scenario in ("all", "fast", "latency", style):
            pairs.extend(("latency", style, clips[0], n) for n in range(1, 11))
    for case in RELIABILITY:
        if scenario in ("all", "fast", "reliability", case):
            ai = case.startswith("ai-") or case in EDIT
            pairs.append((case, "smart" if ai else "raw", clips[0], 1))
    if scenario in ("all", "fast", "resources"):
        pairs.append(("resources", "raw", clips[0], 1))
    for style in ("raw", "light"):
        if scenario in ("all", "parity", "parity-" + style):
            pairs.extend(("parity", style, clip, n) for n, clip in enumerate(clips, 1))
    # Not part of "all": a comparison of the two recorders has no use for it.
    for case in QWEN:
        if scenario in ("cloud", case):
            if case == "qwen":
                pairs.extend((case, style, clips[0], n) for style in ("light", "raw", "smart") for n in range(1, 4))
            else:
                pairs.append((case, "light", clips[0], 1))
    modes = ("classic", "native")
    for i, (case, style, clip, n) in enumerate(pairs):
        for mode in (modes[::-1] if i % 2 else modes):
            # Classic records Voice Edit through the browser, which the harness blocks.
            if mode == "classic" and (case in EDIT or case in QWEN):
                continue
            yield Trial(case, mode, style, clip, n)


def fail(row, reason):
    row["ok"] = 0
    row["failure"] = "|".join(filter(None, (row["failure"], reason)))


def measurements(events, key, stop, arrival, hz):
    def first(name):
        return min((e["qpc"] for e in events if e["event"] == name), default=None)

    def ms(a, b):
        return round((b-a)*1000/hz, 3) if a is not None and b is not None else ""

    counts = Counter(e["event"] for e in events)
    return dict(opens=counts["mic_open"], closes=counts["mic_closed"], sends=counts["insertion_sent"],
                key_open_ms=ms(key, first("mic_open")), key_packet_ms=ms(key, first("first_packet")),
                key_caption_ms=ms(key, first("first_caption")), stop_closed_ms=ms(stop, first("mic_closed")),
                stop_final_ms=ms(stop, first("final_ready")), stop_sent_ms=ms(stop, first("insertion_sent")),
                stop_arrival_ms=ms(stop, arrival), reload_ms=ms(key, first("model_loaded")))


def compare(first, second):
    a, b = first[0], second[0]
    equal = bool(a["ok"] and b["ok"] and first[1] == second[1])
    for row in (a, b):
        row["exact"] = int(equal)
        if not equal:
            fail(row, "parity_mismatch" if first[1] != second[1] else "incomplete_pair")


def summary(rows):
    groups = defaultdict(list)
    for row in rows:
        groups[tuple(row[k] for k in ("case", "mode", "style", "stage"))].append(row)
    for group, values in groups.items():
        failures = sum(not r["ok"] for r in values)
        for metric in METRICS:
            data = sorted(r[metric] for r in values if r["ok"] and r.get(metric, "") != "")
            if data:
                yield (*group, metric, len(values), failures, len(data), median(data),
                       data[ceil(.9*len(data))-1], data[-1])
        yield (*group, "runs", len(values), failures, len(values)-failures, "", "", "")


def report(directory, rows):
    for name in ("runs", "summary"):
        file = directory / (name + ".csv")
        tmp = file.with_suffix(".tmp")
        with tmp.open("w", newline="", encoding="utf8") as f:
            if name == "runs":
                writer = csv.DictWriter(f, FIELDS)
                writer.writeheader()
                writer.writerows(rows)
            else:
                writer = csv.writer(f)
                writer.writerow("case mode style stage metric total failed n median p90 max".split())
                writer.writerows(summary(rows))
        tmp.replace(file)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    kind = parser.add_mutually_exclusive_group()
    kind.add_argument("--dry-run", action="store_true")
    kind.add_argument("--live", action="store_true")
    parser.add_argument("--scenario", default="fast", help="one or more, comma separated: "
                        + " ".join(GROUPS + RELIABILITY + QWEN))
    parser.add_argument("--suite", type=Path, default=Path(tempfile.gettempdir()) / "sst-wave3-baseline/suite")
    parser.add_argument("--from-clip", type=int, default=1)
    parser.add_argument("--mode", choices=("classic", "native"), help="only this mode, not for parity")
    parser.add_argument("--exe", type=Path)
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    clips = suite(args.suite.resolve())
    names = args.scenario.split(",")
    if unknown := set(names) - set(GROUPS + RELIABILITY + QWEN):
        parser.error(f"unknown scenario {sorted(unknown)}")
    trials = [trial for name in names for trial in plan(name, clips)]
    # To finish an interrupted parity run.
    trials = [t for t in trials if t.case != "parity" or t.iteration >= args.from_clip]
    if args.mode:
        trials = [t for t in trials if t.mode == args.mode or t.case == "parity"]
    if not args.live:
        print(f"Verified {len(clips)} clips, {sum(c.seconds for c in clips):.2f} s, {BUNDLE}")
        print("Dry run", len(trials), "trials", dict(Counter(t.case for t in trials)))
        return 0
    if not args.exe or not args.out:
        parser.error("--live requires --exe and a new --out directory")
    from live import execute
    return execute(args.exe, args.out, trials)


if __name__ == "__main__":
    raise SystemExit(main())
