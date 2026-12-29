"""Score the repair candidate on benchmark transcripts that already exist. Text only: no audio, no model.

    uv run --offline --with numpy,whisper-normalizer,cn2an,zhconv python -I score.py --work DIR [--json OUT] [--pairs FILE]

DIR is laid out like `benchmarks/asr` leaves it: meta.json, out/<first>.jsonl (ITN on), out/<second>.jsonl (ITN off).
--pairs writes transcripts and results for the Rust test (LATIN_REPAIR_PAIRS). It holds corpus text: keep it out of Git.
"""
from __future__ import annotations

import argparse
import importlib.util
import json
import random
import re
import sys
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent


def module(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    m = importlib.util.module_from_spec(spec)
    sys.modules[name] = m
    spec.loader.exec_module(m)
    return m


R = module("latin_repair_candidate", HERE / "repair.py")
W1 = module("wave1_evaluate", HERE.parents[1] / "wave1" / "accuracy" / "evaluate.py")
TIERS = ("squashed", "word_ci", "exact_case_word")
REASONS = ("stutter", "shape", "embedded", "short_name")


def only(reasons):
    """The candidate with some of its triggers switched off."""
    def run(first, second):
        keep = R.suspects
        R.suspects = lambda t: [s for s in keep(t) if s.reason in reasons]
        try:
            return R.repair(first, second)
        finally:
            R.suspects = keep
    return run


def frame(text: str) -> str:
    """Everything but the Latin words: digits, punctuation, spaces and Chinese must survive a repair."""
    out, at = [], 0
    for t in R.tokenize(text):
        if t.kind == "latin":
            out += [text[at:t.start], "\1"]
            at = t.end
    return "".join(out) + text[at:]


def damaged(pairs, n, seed=7):
    """Random damage to words and whole tokens, so the two implementations meet more than tidy text."""
    rng = random.Random(seed)
    out = []
    for _ in range(n):
        a, b = rng.choice(pairs)
        for _ in range(rng.randint(1, 3)):
            p, k = rng.randint(0, len(a)), rng.randint(0, 5)
            a = rng.choice((a[:p] + a[max(0, p - k):], a[:p] + a[p + k:], a[:p] + rng.choice("aZé1.，字 'の") + a[p:]))
        if rng.random() < .5:
            p, k = rng.randint(0, len(b)), rng.randint(0, 9)
            b = b[:p] + b[p + k:]
        out.append((a, b))
    return out


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--work", type=Path, required=True)
    ap.add_argument("--first", default="abl-base")
    ap.add_argument("--second", default="abl-noitn")
    ap.add_argument("--timed", default="offline-sv", help="run with decode times (ms) for the same clips, may be absent")
    ap.add_argument("--json", type=Path)
    ap.add_argument("--pairs", type=Path)
    o = ap.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")

    meta = json.loads((o.work / "meta.json").read_text("utf-8"))
    load = lambda n: W1._load_jsonl_map(o.work / "out" / f"{n}.jsonl")
    A, B = load(o.first), load(o.second)
    timed = load(o.timed) if (o.work / "out" / f"{o.timed}.jsonl").is_file() else {}
    ids = [i for i in A if i in B and not i.startswith("bundled")]
    info = lambda i: meta["offline:" + i]
    p = W1.load_score_primitives()

    def errors(i, text):
        m = info(i)
        talk = "talk" in m["set"]
        ref = p["tokens"](m["ref"], m["lang"], talk)
        return p["dist"](ref, p["tokens"](text, m["lang"], talk)), len(ref)

    ways = {
        "first pass": lambda a, b: a,
        "second pass": lambda a, b: b,
        "score.py repair": p["repair"],
        "wave 1 guarded": W1.guarded_repair,
        "candidate": R.repair,
    }
    text = {w: {i: f(A[i]["text"], B[i]["text"]) for i in ids} for w, f in ways.items()}
    err = {w: {i: errors(i, t[i]) for i in ids} for w, t in text.items()}
    fired = {i for i in ids if R.suspects(A[i]["text"])}
    sets = list(dict.fromkeys(info(i)["set"] for i in ids))
    S = {"clips": len(ids), "sets": {}}

    print("| Set | Clips | Second pass wanted | " + " | ".join(f"{w} %" for w in ways) + " | Better / worse / same |")
    print("|---|--:|--:|" + "--:|" * (len(ways) + 1))
    for st in [*sets, "all"]:
        k = [i for i in ids if st in ("all", info(i)["set"])]
        d = Counter((err["candidate"][i][0] > err["first pass"][i][0]) - (err["candidate"][i][0] < err["first pass"][i][0]) for i in k)
        rates = {w: round(p["rate"]([err[w][i] for i in k]), 2) for w in ways}
        n = sum(i in fired for i in k)
        S["sets"][st] = dict(clips=len(k), wanted=n, error_pct=rates, better=d[-1], worse=d[1], same=d[0])
        print(f"| {st} | {len(k)} | {n} ({100 * n / len(k):.0f}%) | " + " | ".join(f"{r:.2f}" for r in rates.values()) + f" | {d[-1]} / {d[1]} / {d[0]} |")

    edited = [i for i in ids if text["candidate"][i] != A[i]["text"]]
    neutral = sum(err["candidate"][i][0] == err["first pass"][i][0] for i in edited)
    broken = [i for i in ids if frame(text["candidate"][i]) != frame(A[i]["text"])]
    # With a perfect first pass every edit is damage.
    harmed = [i for i in ids if R.repair(info(i)["ref"], B[i]["text"]) != info(i)["ref"]]
    ref_fired = sum(bool(R.suspects(info(i)["ref"])) for i in ids)
    S["safety"] = dict(edited=len(edited), edited_same_error=neutral, frame_changed=len(broken), reference_edited=len(harmed), reference_wanted=ref_fired)
    print(f"\nClips edited {len(edited)}, of which {neutral} with an unchanged error count. Digits, punctuation, spacing or Chinese changed in {len(broken)}.")
    print(f"Reference text as first pass (nothing to repair): second pass wanted in {ref_fired}, edited {len(harmed)}.")

    terms = [(i, w) for i in ids for w in info(i)["phrases"].split("|") if w]
    if terms:
        print(f"\n| Technical terms, of {len(terms)} | " + " | ".join(ways) + " |\n|---|" + "--:|" * len(ways))
        S["terms"] = {"n": len(terms)}
        for tier in TIERS:
            row = {w: sum(W1.match_term_tiers(x, text[w][i])[tier] for i, x in terms) for w in ways}
            S["terms"][tier] = row
            print(f"| {tier} | " + " | ".join(map(str, row.values())) + " |")
        have = lambda w, tier: Counter(x for i, x in terms if W1.match_term_tiers(x, text[w][i])[tier])
        S["terms"]["lost"] = {t: sorted((have("first pass", t) - have("candidate", t)).elements()) for t in TIERS}
        print("Lost against the first pass:", S["terms"]["lost"])

    print("\n| Trigger | Second pass wanted | Error % with only this one | Error % without it | Better / worse without it |\n|---|--:|--:|--:|--:|")
    S["triggers"] = {}
    for r in REASONS:
        n = sum(any(s.reason == r for s in R.suspects(A[i]["text"])) for i in ids)
        one, rest = only({r}), only(set(REASONS) - {r})
        e1 = [errors(i, one(A[i]["text"], B[i]["text"])) for i in ids]
        e2 = [errors(i, rest(A[i]["text"], B[i]["text"])) for i in ids]
        up = sum(x[0] < err["first pass"][i][0] for i, x in zip(ids, e2))
        down = sum(x[0] > err["first pass"][i][0] for i, x in zip(ids, e2))
        S["triggers"][r] = dict(wanted=n, only=round(p["rate"](e1), 2), without=round(p["rate"](e2), 2), better=up, worse=down)
        print(f"| {r} | {n} | {p['rate'](e1):.2f} | {p['rate'](e2):.2f} | {up} / {down} |")

    if all(i in timed and "ms" in timed[i] for i in ids):
        # The app's own first pass (audio trimmed by VAD). There is no matching second pass, so this pair is a stand-in.
        t = {i: R.repair(timed[i]["text"], B[i]["text"]) for i in ids}
        d = Counter((lambda x, y: (x > y) - (x < y))(errors(i, t[i])[0], errors(i, timed[i]["text"])[0]) for i in ids)
        hit = [i for i in ids if R.suspects(timed[i]["text"])]
        ms = sorted(timed[i]["ms"] for i in hit)
        S["app_first_pass"] = dict(wanted=len(hit), better=d[-1], worse=d[1], same=d[0], error_before=round(p["rate"]([errors(i, timed[i]["text"]) for i in ids]), 2), error_after=round(p["rate"]([errors(i, t[i]) for i in ids]), 2))
        print(f"\nApp's first pass with the same second pass: wanted {len(hit)}, {d[-1]} better / {d[1]} worse / {d[0]} same, {S['app_first_pass']['error_before']}% -> {S['app_first_pass']['error_after']}%.")
        print("\nEstimate, not a measurement: a second pass costs what the first did, nothing is saved by a pause.\n\n| Limit after the key | Passes started | Better / worse kept | Longest wait added, estimated ms |\n|--:|--:|--:|--:|")
        S["limit_estimate"] = {"first_pass_ms_p50": ms[len(ms) // 2], "limits": {}}
        for limit in (300, 400, 500, 700, 1000):
            ok = [i for i in hit if 1.2 * timed[i]["ms"] <= limit]
            c = Counter((lambda x, y: (x > y) - (x < y))(errors(i, t[i])[0], errors(i, timed[i]["text"])[0]) for i in ok)
            S["limit_estimate"]["limits"][limit] = dict(started=len(ok), better=c[-1], worse=c[1])
            print(f"| {limit} ms | {len(ok)} of {len(hit)} | {c[-1]} / {c[1]} | {max((timed[i]['ms'] for i in ok), default=0):.0f} |")

    if o.json:
        o.json.write_text(json.dumps(S, indent=1, ensure_ascii=False) + "\n", "utf-8", newline="\n")
    if o.pairs:
        flat = lambda s: re.sub(r"[\t\r\n]", " ", s)
        real = [(flat(A[i]["text"]), flat(B[i]["text"])) for i in A if i in B] + [(flat(info(i)["ref"]), flat(B[i]["text"])) for i in ids]
        rows = [(a, b, R.repair(a, b)) for a, b in real + damaged(real, 3000)]
        o.pairs.write_text("".join("\t".join(r) + "\n" for r in rows), "utf-8", newline="\n")
        print(f"\n{len(rows)} pairs written, {sum(a != c for a, _, c in rows)} of them repaired.")


if __name__ == "__main__":
    main()
