"""Score cloud results against the local models on the clips every engine heard.

    uv run --with numpy,whisper-normalizer,cn2an,zhconv python -I score.py --work BENCH --local DIR --cloud DIR --suite META
"""
import argparse, ast, json, re, unicodedata
from pathlib import Path
import numpy as np, cn2an, zhconv
from whisper_normalizer.english import EnglishTextNormalizer

ap = argparse.ArgumentParser()
for a in ("--work", "--local", "--cloud", "--suite"):
    ap.add_argument(a, type=Path, required=True)
a = ap.parse_args()
# The metric comes from benchmarks/asr/score.py itself, so the numbers cannot drift from RESULTS.md.
src = ast.parse((Path(__file__).parents[1] / "asr" / "score.py").read_text("utf-8"))
ns = dict(np=np, re=re, cn2an=cn2an, zhconv=zhconv, unicodedata=unicodedata, english=EnglishTextNormalizer(), rng=np.random.default_rng(1))
keep = [n for n in src.body if (isinstance(n, ast.FunctionDef) and n.name in ("tokens", "dist", "rate", "boot"))
        or (isinstance(n, ast.Assign) and getattr(n.targets[0], "id", "") == "FILLERS")]
exec(compile(ast.Module(keep, []), "score", "exec"), ns)
tokens, dist, rate, boot = (ns[k] for k in ("tokens", "dist", "rate", "boot"))
load = lambda p: {r["id"]: r for r in map(json.loads, p.read_text("utf-8").splitlines())}
meta = {k[8:]: v for k, v in json.loads((a.work / "meta.json").read_text("utf-8")).items() if k.startswith("offline:")}
E = {"SenseVoice": load(a.local / "offline-sv.jsonl"), "Fun-ASR": load(a.local / "offline-funasr.jsonl"),
     "Parakeet": load(a.local / "offline-parakeet.jsonl")}
E |= {p.stem: load(p) for p in sorted(a.cloud.glob("*.jsonl")) if "-suite" not in p.stem}
cloud = [e for e in E if e not in ("SenseVoice", "Fun-ASR", "Parakeet")]
ids = [i for i in E["SenseVoice"] if all(i in E[c] for c in cloud)]


def pair(r, m):
    talk = "talk" in m["set"]
    ref = tokens(m["ref"], m["lang"], talk)
    return dist(ref, tokens(r["text"], m["lang"], talk)), len(ref)


sq = lambda t: re.sub(r"[^a-z0-9]", "", t.lower())
print("| Set | Clips | " + " | ".join(E) + " |\n|---|--:|" + "--:|" * len(E))
groups = {s: [i for i in ids if meta[i]["set"] == s] for s in dict.fromkeys(meta[i]["set"] for i in ids)}
groups["English"] = [i for i in ids if meta[i]["lang"] == "en"]
groups["Mixed"] = [i for i in ids if "mixed" in meta[i]["set"]]
groups["All"] = ids
for s, k in groups.items():
    cells = []
    for e in E.values():
        p = [pair(e[i], meta[i]) for i in k if i in e]
        lo_hi = "({:.1f}-{:.1f})".format(*boot(p)) if s in ("English", "Mixed", "All") and len(p) == len(k) else ""
        cells.append(f"{rate(p):.1f} {lo_hi}" if len(p) == len(k) else "-")
    print(f"| {s} | {len(k)} | " + " | ".join(cells) + " |")
terms = [(i, w) for i in ids for w in meta[i]["phrases"].split("|") if w]
print(f"| terms of {len(terms)} | | " + " | ".join(str(sum(sq(w) in sq(e[i]["text"]) for i, w in terms if i in e)) for e in E.values()) + " |")
latin = [(i, w) for i in groups["Mixed"] for w in re.findall(r"[a-z][a-z']+", meta[i]["ref"].lower())]
print(f"| English words in mixed, of {len(latin)} | | " + " | ".join(str(sum(w in re.findall(r"[a-z][a-z']+", e[i]["text"].lower()) for i, w in latin if i in e)) for e in E.values()) + " |")
for c in cloud:
    ms = [r["ms"] for r in E[c].values() if not r["waited"] and not r["first"]]
    print(c, "wait ms, n", len(ms), "p50/p95/max", *np.percentile(ms, [50, 95, 100]).round())
    f = a.cloud / f"{c}-suite.jsonl"
    if f.exists():
        sm = {x["id"]: x | {"set": "talk" if x["talk"] else "x"} for x in json.loads(a.suite.read_text("utf-8"))["items"]}
        for r in load(f).values():
            e, n = pair(r, sm[r["id"]])
            print(" ", r["id"], r["sec"], "s", round(r["ms"]), "ms, error", round(100 * e / n, 1))
