"""Check and score what `sensevoice-probe` wrote. Text only. See PROBE.md.

    uv run --offline --with numpy,whisper-normalizer,cn2an,zhconv python -I score_probe.py --meta META.json --pair pair.jsonl
        [--gated gated.jsonl --control control.jsonl] [--json OUT]

META maps "ID" or "offline:ID" to {"ref", "lang", "set", "phrases"}; "phrases" (joined by "|") may be missing.
"""
from __future__ import annotations

import argparse
import importlib.util
import json
import sys
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("latin_repair_score", HERE / "score.py")
score = importlib.util.module_from_spec(spec)
spec.loader.exec_module(score)
R = score.R
MARGIN = 1.2  # Limits::admits: the first pass plus a fifth


def read(path: Path, run: str) -> tuple[dict, dict[str, dict]]:
    rows = [json.loads(line) for line in path.read_text("utf-8").splitlines() if line.strip()]
    if not rows or rows[0].get("run") != run:
        raise SystemExit(f"{path.name}: not a `{run}` file")
    clips = {r["id"]: r for r in rows[1:]}
    if len(clips) != len(rows) - 1:
        raise SystemExit(f"{path.name}: an id appears twice")
    return rows[0], clips


def check_pair(clips: dict[str, dict]) -> list[str]:
    """What must hold whatever the model said. Empty: all good."""
    bad = []
    for i, r in clips.items():
        for n, c in enumerate(r["chunks"]):
            failed = "error" in c
            if c["input"] != "Raw" or c["repeat"] == "Certain":
                bad.append(f"{i} chunk {n}: finalized again or from an unknown text ({c['input']}, repeat {c['repeat']})")
            want = c["first"] if failed else R.repair(c["first"], c["second"])
            if c["repaired"] != want:
                bad.append(f"{i} chunk {n}: " + ("a failed second pass changed the text" if failed else "repair.py disagrees"))
            if [s[0] for s in c["suspects"]] != [s.word for s in R.suspects(c["first"])]:
                bad.append(f"{i} chunk {n}: repair.py finds other suspects")
            if score.frame(c["repaired"]) != score.frame(c["first"]):
                bad.append(f"{i} chunk {n}: something other than a word changed")
        if (r["second"] is None) != any("error" in c for c in r["chunks"]):
            bad.append(f"{i}: second text and errors do not match")
    return bad


def check_gated(clips: dict[str, dict]) -> list[str]:
    bad = []
    for i, r in clips.items():
        for n, p in enumerate(r["passes"]):
            if p["input"] == "Unknown":
                bad.append(f"{i} pass {n}: the text is neither a decode nor an earlier result")
            if p["outcome"] != "Repaired" and p["text"] != p["first"]:
                bad.append(f"{i} pass {n}: {p['outcome']}, but the text changed")
            if (p["second_ms"] is None) != (p["outcome"] in ("NoSuspects", "NoTime")):
                bad.append(f"{i} pass {n}: {p['outcome']}, but second_ms is {p['second_ms']}")
    return bad


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--meta", type=Path, required=True)
    ap.add_argument("--pair", type=Path, required=True)
    ap.add_argument("--gated", type=Path)
    ap.add_argument("--control", type=Path, help="gated run with both limits 0")
    ap.add_argument("--json", type=Path)
    o = ap.parse_args()
    if bool(o.gated) != bool(o.control):
        ap.error("--gated and --control go together")
    sys.stdout.reconfigure(encoding="utf-8")
    import numpy as np

    meta = json.loads(o.meta.read_text("utf-8"))
    p = score.W1.load_score_primitives()
    q = lambda v: "-" if not len(v) else " / ".join(f"{np.percentile(v, x):.0f}" for x in (50, 95, 100))
    info = lambda i: meta.get("offline:" + i) or meta[i]

    def errors(i, text):
        m = info(i)
        talk = "talk" in m["set"]
        ref = p["tokens"](m["ref"], m["lang"], talk)
        return p["dist"](ref, p["tokens"](text, m["lang"], talk)), len(ref)

    def compare(ids, old, new):
        """Error % of both, the paired difference with a 95% bootstrap interval, better / worse / same."""
        a, b = [errors(i, old(i)) for i in ids], [errors(i, new(i)) for i in ids]
        d = np.array([(y[0] - x[0], x[1]) for x, y in zip(a, b)])
        s = d[np.random.default_rng(1).integers(0, len(d), (2000, len(d)))].sum(1)
        lo, hi = np.percentile(100 * s[:, 0] / np.maximum(1, s[:, 1]), [2.5, 97.5])
        c = Counter(np.sign(d[:, 0]).tolist())
        return dict(clips=len(ids), old=round(p["rate"](a), 2), new=round(p["rate"](b), 2), diff_ci95=[round(float(lo), 2), round(float(hi), 2)], better=c[-1], worse=c[1], same=c[0])

    def table(ids, old, new, wanted=None):
        print("| Set | Clips |" + (" Second pass wanted |" if wanted else "") + " First pass % | Result % | Difference, 95% interval | Better / worse / same |")
        print("|---|--:|" + ("--:|" if wanted else "") + "--:|--:|--:|--:|")
        out = {}
        for st in [*dict.fromkeys(info(i)["set"] for i in ids), "all"]:
            k = [i for i in ids if st in ("all", info(i)["set"])]
            r = out[st] = compare(k, old, new)
            if wanted:
                r["wanted"] = sum(map(wanted, k))
            print(f"| {st} | {len(k)} |" + (f" {r['wanted']} |" if wanted else "") + f" {r['old']:.2f} | {r['new']:.2f} | {r['diff_ci95'][0]:+.2f} to {r['diff_ci95'][1]:+.2f} | {r['better']} / {r['worse']} / {r['same']} |")
        return out

    head, pair = read(o.pair, "pair")
    if bad := check_pair(pair):
        raise SystemExit("The pair file is not usable:\n" + "\n".join(bad[:20]))
    ids = list(pair)
    chunks = [c for r in pair.values() for c in r["chunks"]]
    failed = sum("error" in c for c in chunks)
    S = {"pair": {"run": head, "chunks": len(chunks), "failed": failed}}
    print(f"## Accuracy: both passes on every chunk, no time limit\n\n{len(ids)} clips, {len(chunks)} chunks, {failed} failed second passes (first pass kept). repair.py agrees with the app module on all of them.\n")
    S["pair"]["sets"] = table(ids, lambda i: pair[i]["first"], lambda i: pair[i]["repaired"], lambda i: any(c["suspects"] for c in pair[i]["chunks"]))
    terms = [(i, w) for i in ids for w in info(i).get("phrases", "").split("|") if w]
    if terms:
        S["pair"]["terms"] = {"n": len(terms)}
        print(f"\n| Technical terms, of {len(terms)} | First pass | Repaired |\n|---|--:|--:|")
        for tier in score.TIERS:
            n = [sum(score.W1.match_term_tiers(w, pair[i][k])[tier] for i, w in terms) for k in ("first", "repaired")]
            S["pair"]["terms"][tier] = n
            print(f"| {tier} | {n[0]} | {n[1]} |")
    done = [c for c in chunks if "error" not in c]
    if done:
        late = sum(c["second_ms"] > MARGIN * c["first_ms"] for c in done)
        S["pair"]["second_longer_than_estimate"] = [late, len(done)]
        print(f"\nMeasured per chunk, p50 / p95 / max ms: first {q([c['first_ms'] for c in done])}, second {q([c['second_ms'] for c in done])}."
              f"\nThe estimate used for admission (first pass + 20%) was too low for {late} of {len(done)} second passes.")

    if o.gated:
        (hg, gated), (hc, control) = read(o.gated, "gated"), read(o.control, "gated")
        if hc["after_key_ms"] or hc["in_pause_ms"]:
            raise SystemExit("--control must be run with both limits 0")
        if hg["early_preview_cuts"] != hc["early_preview_cuts"]:
            raise SystemExit("--gated and --control come from different builds of the app")
        if gated.keys() != control.keys():
            raise SystemExit("--gated and --control hold different clips")
        if bad := check_gated(gated) + check_gated(control):
            raise SystemExit("The gated files are not usable:\n" + "\n".join(bad[:20]))
        ids = list(gated)
        limit = hg["after_key_ms"]
        print(f"\n## Time limits, measured with a real-time feed: {limit} ms after the key, {hg['in_pause_ms']} ms in a pause\n")
        S["gated"] = {"run": hg, "sets": table(ids, lambda i: control[i]["text"], lambda i: gated[i]["text"])}
        passes = [x for r in gated.values() for x in r["passes"]]
        ran = [x for x in passes if x["second_ms"] is not None]
        phase = lambda x: "after the key" if x["key_to_start_ms"] is not None else "key pressed during it" if x["key_to_end_ms"] is not None else "before the key"
        over = [x["key_to_end_ms"] for x in ran if (x["key_to_end_ms"] or 0) > limit]
        extra = [gated[i]["final_ms"] - control[i]["final_ms"] for i in ids]
        again = [x for x in passes if x["repeat"] == "Certain"]
        maybe = [x for x in passes if x["repeat"] == "Possible"]
        cuts = [sum(r["preview_cuts"] for r in f.values()) for f in (control, gated)]
        S["gated"] |= dict(outcomes=dict(Counter(x["outcome"] for x in passes if x["repeat"] == "No")), preview_cuts=cuts,
                           repeats=dict(certain=len(again), of_changed_text=sum(x["input"] == "AlreadyFinal" for x in again), possible=len(maybe),
                                        outcomes=dict(Counter(x["outcome"] for x in again + maybe)), second_ms=round(sum(x["second_ms"] or 0 for x in again + maybe), 1)),
                           started=dict(Counter(map(phase, ran))), ended_over_limit=len(over),
                           final_ms={n: [round(float(np.percentile([r["final_ms"] for r in f.values()], x)), 1) for x in (50, 95)] for n, f in (("control", control), ("gated", gated))},
                           extra_ms=[round(float(np.percentile(extra, x)), 1) for x in (50, 95, 100)])
        rep = S["gated"]["repeats"]
        print(f"\nOutcomes per finalized chunk, repeats left out: {S['gated']['outcomes']}. Second passes started, repeats included: {S['gated']['started']}.")
        print(f"Chunks finalized again: {rep['certain']} certain ({rep['of_changed_text']} with text already changed), {rep['possible']} possible; {rep['outcomes']}, {rep['second_ms']:.0f} ms of second passes.")
        print(f"Early preview cuts in this app revision: {hg['early_preview_cuts']}. Preview cuts made: control {cuts[0]}, gated {cuts[1]}.")
        print(f"Key to final text, p50 / p95 / max ms: control {q([r['final_ms'] for r in control.values()])}, gated {q([r['final_ms'] for r in gated.values()])}; same clip, gated minus control {q(extra)}.")
        print(f"Second passes that ended more than {limit} ms after the key: {len(over)} of {len(ran)}" + (f", latest {max(over):.0f} ms." if over else ".")
              + "\nThe limit counts from the key and includes the first pass. Admission is an estimate: it is a target, not a cap.")
    if o.json:
        o.json.write_text(json.dumps(S, indent=1, ensure_ascii=False) + "\n", "utf-8", newline="\n")


if __name__ == "__main__":
    main()
