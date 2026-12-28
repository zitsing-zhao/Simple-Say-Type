"""Score WORK/out and print Markdown tables; also writes WORK/out/summary.json.

    uv run --with numpy,whisper-normalizer,cn2an,zhconv python -I score.py --work DIR
"""
import argparse, difflib, json, re, unicodedata
from collections import defaultdict
from pathlib import Path
import numpy as np, cn2an, zhconv
from whisper_normalizer.english import EnglishTextNormalizer

ap = argparse.ArgumentParser()
ap.add_argument("--work", type=Path, required=True)
W = ap.parse_args().work
OUT = W / "out"
META = json.loads((W / "meta.json").read_text("utf-8"))
english = EnglishTextNormalizer()
FILLERS = set("嗯啊呃额哦噢欸诶唉哎") | {"um", "uh", "hmm", "mm", "eh", "ah", "oh", "er"}
rng = np.random.default_rng(1)


def tokens(s, lang, talk):
    s = unicodedata.normalize("NFKC", s)
    if lang == "en":
        t = english(s).split()
    else:  # Chinese characters one by one, Latin words whole; numbers in Chinese reading on both sides
        s = zhconv.convert(s.lower(), "zh-cn")
        s = re.sub(r"(?<=\d),(?=\d{3})", "", s)
        try:
            s = cn2an.transform(s, "an2cn")
        except Exception:
            pass
        t = re.findall(r"[a-zà-ɏ]+(?:'[a-z]+)?|[\u4e00-\u9fff]|\d", s)
        # spelled-out letters ("i s m") and acronyms ("ISM") are the same thing
        out = []
        for x in t:
            if len(x) == 1 and x.isascii() and x.isalpha() and out and out[-1][1]:
                out[-1][0] += x
            else:
                out.append([x, len(x) == 1 and x.isascii() and x.isalpha()])
        t = [x for x, _ in out]
    return [x for x in t if not (talk and x in FILLERS)]


def dist(a, b):
    p = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        q = [i]
        for j, y in enumerate(b, 1):
            q.append(min(p[j] + 1, q[-1] + 1, p[j - 1] + (x != y)))
        p = q
    return p[-1]


def load(name):
    return [json.loads(l) for l in (OUT / f"{name}.jsonl").read_text("utf-8").splitlines()]


def err(kind, r, key="text"):
    m = META[f"{kind}:{r['id']}"]
    ref = tokens(m["ref"], m["lang"], "talk" in m["set"])
    return dist(ref, tokens(r[key], m["lang"], "talk" in m["set"])), len(ref)


def rate(pairs):
    return 100 * sum(e for e, _ in pairs) / max(1, sum(n for _, n in pairs))


def boot(pairs):
    p = np.array(pairs)
    s = p[rng.integers(0, len(p), (2000, len(p)))].sum(1)
    return np.percentile(100 * s[:, 0] / s[:, 1], [2.5, 97.5])


UNIT = re.compile(r"[A-Za-zÀ-ɏ]+(?:'[A-Za-z]+)?|\d+(?:[.,]\d+)*|[^\sA-Za-zÀ-ɏ0-9]")


def repair(formatted, plain, close=0.0):
    """Keep the formatted (ITN) text; where both passes heard only Latin words but spelled them differently, take the
    plain pass's words. `close`: how alike the two spellings must be (0: any)."""
    a, b = list(UNIT.finditer(formatted)), [m.group() for m in UNIT.finditer(plain)]
    latin = lambda x: x[0].isalpha() and x[0] < "\u0250"
    keep = [m for m in a if latin(m.group()) or m.group()[0].isalnum()]  # skip punctuation when aligning
    out, at = [], 0
    for op, i, j, k, l in difflib.SequenceMatcher(None, [m.group().lower() for m in keep], [x.lower() for x in b], autojunk=False).get_opcodes():
        x, y = [m.group() for m in keep[i:j]], b[k:l]
        if op != "replace" or not all(map(latin, x + y)):
            continue
        if difflib.SequenceMatcher(None, "".join(x).lower(), "".join(y).lower(), autojunk=False).ratio() < close:
            continue
        if x[0][0].isupper():
            y = [y[0][0].upper() + y[0][1:], *y[1:]]
        out += [formatted[at:keep[i].start()], " ".join(y)]
        at = keep[j - 1].end()
    return "".join(out) + formatted[at:]


def pct(v, q):
    return float(np.percentile(v, q))


S = {}
sv, ti = ({r["id"]: r for r in load(f"offline-{e}")} for e in ("sv", "tiny"))
print("### Final text, whole recording (error %, 95% bootstrap interval)\n")
print("| Set | Clips | Ref tokens | SenseVoice | TinyASR second pass | Paired difference (Tiny - SV) |\n|---|--:|--:|--:|--:|--:|")
sets = defaultdict(list)
for i in sv:
    sets[META["offline:" + i]["set"]].append(i)
for s, ids in sets.items():
    if s == "bundled" or s.startswith("cut"):
        continue
    A, B = [err("offline", sv[i]) for i in ids], [err("offline", ti[i]) for i in ids]
    p = np.array([(b[0] - a[0], a[1]) for a, b in zip(A, B)])
    d = p[rng.integers(0, len(p), (2000, len(p)))].sum(1)
    lo, hi = np.percentile(100 * d[:, 0] / d[:, 1], [2.5, 97.5])
    (a0, a1), (b0, b1) = boot(A), boot(B)
    S[s] = dict(n=len(ids), sv=rate(A), tiny=rate(B), diff=[lo, hi])
    print(f"| {s} | {len(ids)} | {sum(n for _, n in A)} | {rate(A):.1f} ({a0:.1f}-{a1:.1f}) | {rate(B):.1f} ({b0:.1f}-{b1:.1f}) | {rate(B) - rate(A):+.1f} ({lo:+.1f} to {hi:+.1f}) |")

print("\n### Latin words inside Chinese sentences\n\n| Set | Latin words | SenseVoice found | TinyASR found |\n|---|--:|--:|--:|")
for s in ("talk-mixed", "tech-mixed"):
    n = a = b = 0
    for i in sets[s]:
        m = META["offline:" + i]
        want = [t for t in tokens(m["ref"], "zh", True) if t.isascii()]
        n += len(want)
        for k, src in ((0, sv), (1, ti)):
            have = tokens(src[i]["text"], "zh", True)
            hit = 0
            for w in want:
                if w in have:
                    have.remove(w); hit += 1
            a, b = (a + hit, b) if k == 0 else (a, b + hit)
    print(f"| {s} | {n} | {100 * a / n:.0f}% | {100 * b / n:.0f}% |")

if (OUT / "phrases-tiny.jsonl").exists():
    bias = {r["id"]: r for r in load("phrases-tiny")}
    n, hits = 0, [0, 0, 0]
    flat = lambda t: re.sub(r"[^a-z0-9]", "", t.lower())
    for i in bias:
        for w in META["offline:" + i]["phrases"].split("|"):
            n += 1
            for k, src in enumerate((sv, ti, bias)):
                hits[k] += flat(w) in flat(src[i]["text"])
    print(f"\n### Technical terms ({len(bias)} synthetic clips, {n} terms)\n\n| | Terms right |\n|---|--:|")
    for k, nm in enumerate(("SenseVoice", "TinyASR", "TinyASR + its phrase list")):
        print(f"| {nm} | {hits[k]}/{n} |")
    S["terms"] = dict(n=n, hits=hits)

print("\n### Decode time, whole recording after the stop key (ms)\n\n| Audio | Clips | SenseVoice p50 / p95 | TinyASR second pass p50 / p95 |\n|---|--:|--:|--:|")
for lo, hi in ((0, 5), (5, 10), (10, 15), (15, 40)):
    ids = [i for i in sv if lo <= sv[i]["sec"] < hi]
    print(f"| {lo}-{hi} s | {len(ids)} | " + " | ".join(f"{pct([e[i]['ms'] for i in ids], 50):.0f} / {pct([e[i]['ms'] for i in ids], 95):.0f}" for e in (sv, ti)) + " |")
tot = sum(r["sec"] for r in sv.values())
S["cpu_per_audio_s"] = [sum(r["cpu_ms"] for r in e.values()) / tot for e in (sv, ti)]
print("\nCPU time per second of audio, one pass: SenseVoice %.0f ms, TinyASR %.0f ms" % tuple(S["cpu_per_audio_s"]))

print("\n### Where the recording is cut, against the end of the last word\n\nClips that lose accuracy compared with the same clip cut at +300 ms, of 24 (12 English, 12 Chinese).\n")
offs = (-300, -200, -150, -100, -50, 0, 50, 100, 150)
print("| Engine | " + " | ".join(f"{o:+d}" for o in offs) + " |\n|---|" + "--:|" * len(offs))
hurt = {}
for nm, e in (("SenseVoice", sv), ("TinyASR", ti)):
    row = []
    for o in offs:
        bad = 0
        for l in ("en", "zh"):
            for i in sets[f"cut{o:+d}-{l}"]:
                full = i.replace(f"cut{o:+d}-", "cut+300-")
                bad += err("offline", e[i])[0] > err("offline", e[full])[0]
        row.append(bad)
    hurt[nm] = dict(zip(offs, row))
    print(f"| {nm} | " + " | ".join(map(str, row)) + " |")
S["cut"] = hurt

print("\n### Tail policies, simulated on 60 read clips (key released d ms from the end of the last word)\n")
print("| Policy | " + " | ".join(f"d={d:+d}" for d in (-300, -200, -100, 0, 300)) + " | Mean wait |\n|---|" + "--:|" * 6)


def adaptive(v, rel, least=60, quiet=80, cap=400):
    """Stop once the last `quiet` ms held no speech, at least `least` and at most `cap` ms after the key."""
    t = least
    while t < cap and "1" in v[max(0, (rel + t - quiet) // 10):(rel + t) // 10]:
        t += 10
    return t


for nm, f in (("fixed 150 ms (now)", lambda v, r: 150), ("fixed 300 ms", lambda v, r: 300), ("60-400 ms, stop after 80 ms quiet", adaptive),
              ("60-400 ms, stop after 160 ms quiet", lambda v, r: adaptive(v, r, quiet=160)),
              ("150-400 ms, stop after 80 ms quiet", lambda v, r: adaptive(v, r, least=150)),
              ("150-400 ms, stop after 160 ms quiet", lambda v, r: adaptive(v, r, least=150, quiet=160))):
    cells, waits = [], []
    for d in (-300, -200, -100, 0, 300):
        lost = []
        for s in ("read-en", "read-zh"):
            for i in sets[s]:
                m = META["offline:" + i]
                rel = int(m["offset_ms"]) + d
                w = f(m["voiced"] + "0" * 60, rel)
                waits.append(w)
                lost.append(d + w < 0)
        cells.append(f"{100 * np.mean(lost):.0f}%")
    print(f"| {nm} | " + " | ".join(cells) + f" | {np.mean(waits):.0f} ms |")
print("\nCells: share of clips still cut before the last word ended.")

live = {e: [r for k in range(3) for r in load(f"live{k}-{e}")] for e in ("sv", "tiny")} if (OUT / "live2-tiny.jsonl").exists() else None
if live:
    print("\n### Real-time feed (200 ms frames, key released 150 ms after the last word)\n")
    print("| | SenseVoice | TinyASR live | TinyASR live + second pass |\n|---|--:|--:|--:|")
    g = {}
    for e in live:
        pr = [r for r in live[e] if r["id"].startswith("prompt/")]
        first, gap = [], []
        for r in pr:
            m = META["live:" + r["id"]]
            if r["partials"]:
                first.append(r["partials"][0][0] - m["onset_ms"])
                ts = [t for t, _ in r["partials"]]
                gap += list(np.diff(ts))
        g[e] = dict(n=len(pr), none=len(pr) - len(first), first=first, gap=gap, final=[r["final_ms"] for r in pr],
                    cpu=sum(r["cpu_ms"] for r in pr) / sum(r["sec"] for r in pr), paused=[r["final_ms"] for r in live[e] if r["id"].startswith("paused/")],
                    ws=max(r["ws_mb"] for r in live[e]), private=max(r["private_mb"] for r in live[e]), errs=pr)
    second = [r["final_ms"] + r["second_ms"] for r in g["tiny"]["errs"]]
    f = lambda v: f"{pct(v, 50):.0f} / {pct(v, 95):.0f}"
    a, b = g["sv"], g["tiny"]
    print(f"| Clips | {a['n']} | {b['n']} | {b['n']} |")
    print(f"| First caption after speech starts, p50 / p95 ms | {f(a['first'])} | {f(b['first'])} | same |")
    print(f"| Clips with no caption before the key | {a['none']} | {b['none']} | same |")
    print(f"| Time between caption changes, p50 / p95 ms | {f(a['gap'])} | {f(b['gap'])} | same |")
    print(f"| Key to final text, p50 / p95 ms | {f(a['final'])} | {f(b['final'])} | {f(second)} |")
    print(f"| Same after a 1 s pause (n={len(a['paused'])}), p50 / p95 ms | {f(a['paused'])} | {f(b['paused'])} | |")
    print(f"| CPU time per second of audio, ms | {a['cpu']:.0f} | {b['cpu']:.0f} | |")
    for s in ("read-en", "read-zh", "talk-mixed"):
        row = [rate([err("live", r, k) for r in g[e]["errs"] if s in r["id"]]) for e, k in (("sv", "text"), ("tiny", "text"), ("tiny", "second"))]
        print(f"| Error %, {s} (n={sum(s in r['id'] for r in a['errs'])}) | " + " | ".join(f"{x:.1f}" for x in row) + " |")
    S["live"] = {e: dict(first=[pct(g[e]["first"], 50), pct(g[e]["first"], 95)], final=[pct(g[e]["final"], 50), pct(g[e]["final"], 95)], cpu=g[e]["cpu"]) for e in g}

if (OUT / "lid.jsonl").exists():
    print("\n### tinylid, Chinese or English (oracle for mixed clips: Chinese)\n\n| Heard | Clips | Read right | Talk right | Mixed as Chinese | p50 / p95 ms |\n|---|--:|--:|--:|--:|--:|")
    by = defaultdict(list)
    for r in load("lid"):
        by[str(r["heard"])].append(r)
    for h, rs in by.items():
        ok = lambda pre: [r["lang"] == ("en" if META["offline:" + r["id"]]["lang"] == "en" else "zh") for r in rs if META["offline:" + r["id"]]["set"] in pre]
        c = [ok(("read-en", "read-zh")), ok(("talk-en", "talk-zh")), ok(("talk-mixed", "tech-mixed"))]
        print(f"| {h if h == 'all' else h + ' s'} | {len(rs)} | " + " | ".join(f"{sum(x)}/{len(x)}" for x in c) + f" | {pct([r['ms'] for r in rs], 50):.0f} / {pct([r['ms'] for r in rs], 95):.0f} |")

for e in ("sv", "tiny"):
    if (OUT / f"memory2-{e}.jsonl").exists():
        runs = [load(f"memory{k}-{e}") for k in range(3)]
        print(f"\n### Memory, {e} (median of 3 fresh processes)\n\n| Step | Working set MB | Private MB | Peak MB | Step ms |\n|---|--:|--:|--:|--:|")
        for rows in zip(*runs):
            med = lambda k: np.median([r.get(k, 0) for r in rows])
            print(f"| {rows[0]['step']} | {med('ws_mb'):.0f} | {med('private_mb'):.0f} | {med('peak_ws_mb'):.0f} | {med('ms'):.0f} |")
if (OUT / "threads1-sv.jsonl").exists():
    print("\n### Threads, 60 read clips (median decode ms / CPU ms per second of audio)\n\n| Threads | SenseVoice | TinyASR |\n|--:|--:|--:|")
    for n in (1, 2, 4, 6):
        c = []
        for e in ("sv", "tiny"):
            r = load(f"threads{n}-{e}")
            c.append(f"{pct([x['ms'] for x in r], 50):.0f} / {sum(x['cpu_ms'] for x in r) / sum(x['sec'] for x in r):.0f}")
        print(f"| {n} | {c[0]} | {c[1]} |")
names = [n for n in ("base", "noitn", "zh", "pad0", "x64") if (OUT / f"abl-{n}.jsonl").exists()]
if names:
    done = [{r["id"]: r for r in load("abl-" + n)} for n in names]
    ids = [i for i in done[0] if all(i in d for d in done) and not i.startswith("bundled")]
    print("\n### What changes SenseVoice's errors (engine called directly, whole clip)\n\n| Set | " + " | ".join(names) + " |\n|---|" + "--:|" * len(names))
    for st in dict.fromkeys(META["offline:" + i]["set"] for i in ids):
        k = [i for i in ids if META["offline:" + i]["set"] == st]
        print(f"| {st} ({len(k)}) | " + " | ".join(f"{rate([err('offline', d[i]) for i in k]):.1f}" for d in done) + " |")
if {"base", "noitn"} <= set(names):
    base, plain_ = done[names.index("base")], done[names.index("noitn")]
    ways = {"now": lambda i: base[i]["text"], "take plain words": lambda i: repair(base[i]["text"], plain_[i]["text"]),
            "only if 50% alike": lambda i: repair(base[i]["text"], plain_[i]["text"], 0.5)}
    print("\n### Repairing Latin words from a second pass without number formatting\n\n| | " + " | ".join(ways) + " | TinyASR second pass |\n|---|" + "--:|" * (len(ways) + 1))
    for st in dict.fromkeys(META["offline:" + i]["set"] for i in ids):
        k = [i for i in ids if META["offline:" + i]["set"] == st]
        print(f"| error %, {st} ({len(k)}) | " + " | ".join(f"{rate([err('offline', dict(id=i, text=f(i))) for i in k]):.1f}" for f in ways.values()) + f" | {rate([err('offline', ti[i]) for i in k]):.1f} |")
    squash = lambda t: re.sub(r"[^a-z0-9]", "", t.lower())
    terms = [(i, w) for i in ids for w in META["offline:" + i]["phrases"].split("|") if w]
    print(f"| technical terms right, of {len(terms)} | " + " | ".join(str(sum(squash(w) in squash(f(i)) for i, w in terms)) for f in ways.values()) + f" | {sum(squash(w) in squash(ti[i]['text']) for i, w in terms)} |")
    a, b = ([err("offline", dict(id=i, text=ways[w](i))) for i in ids] for w in ("now", "take plain words"))
    print(f"\nClips better / worse / same after taking plain words: {sum(y < x for x, y in zip(a, b))} / {sum(y > x for x, y in zip(a, b))} / {sum(y == x for x, y in zip(a, b))}. "
          f"Clips whose text has a Latin word: {sum(bool(re.search('[A-Za-z]', base[i]['text'])) for i in ids)} of {len(ids)}.")
if (OUT / "phr-3.jsonl").exists():
    print("\n### TinyASR phrase-list strength\n\n| Strength | Terms right | Clips changed by a list of absent terms | Absent terms written | Error % on those clips |\n|--:|--:|--:|--:|--:|")
    plain = lambda t: re.sub(r"[^a-z0-9]", "", t.lower())
    decoy = "github pullrequest postgresql kubernetes redis typescript websocket docker nginx".split()
    for q in ("1.5", "3", "5", "8"):
        a, d = {r["id"]: r for r in load("phr-" + q)}, load("dec-" + q)
        ok = sum(plain(w) in plain(r["text"]) for i, r in a.items() for w in META["offline:" + i]["phrases"].split("|"))
        n = sum(len(META["offline:" + i]["phrases"].split("|")) for i in a)
        print(f"| {q} | {ok}/{n} | {sum(r['text'] != ti[r['id']]['text'] for r in d)}/{len(d)} | {sum(w in plain(r['text']) for r in d for w in decoy)} | {rate([err('offline', r) for r in d]):.1f} |")
    print(f"| off | | | | {rate([err('offline', ti[r['id']]) for r in d]):.1f} |")
(OUT / "summary.json").write_text(json.dumps(S, indent=1))
