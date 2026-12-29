"""Score Wave 3 Round 2 model comparison outputs on identical supported inputs.

Reuses token normalization (`tokens`), Levenshtein edit distance (`dist`), aggregate rate (`rate`),
bootstrap CI (`boot`), and percentiles (`pct`) directly from `benchmarks/asr/score.py` via AST
extraction so metrics remain strictly consistent with `benchmarks/asr/RESULTS.md` and Wave 1.

Usage:
    uv run --offline --with numpy,whisper-normalizer,cn2an,zhconv python -I benchmarks/wave3/models/score.py \
        --work "$env:TEMP\\sst-wave3-models" --fixtures "$env:TEMP\\sst-asr-bench" --write
"""
from __future__ import annotations

import argparse
import ast
import json
import os
import re
import unicodedata
from collections import defaultdict
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[2]
ASR_SCORE_PY = REPO_ROOT / "benchmarks" / "asr" / "score.py"
CATALOG_PATH = HERE / "catalog_pins.json"

PUNCT_RE = re.compile(r"[，。！？、；：,.!?;:]")
TERMINAL_PUNCT_RE = re.compile(r"[。！？.!?][”\"')）\]]*$")


def load_catalog() -> dict[str, Any]:
    return json.loads(CATALOG_PATH.read_text("utf-8"))


def load_score_primitives(seed: int = 1) -> dict[str, Any]:
    import cn2an  # type: ignore
    import numpy as np  # type: ignore
    import zhconv  # type: ignore
    from whisper_normalizer.english import EnglishTextNormalizer  # type: ignore

    src = ASR_SCORE_PY.read_text("utf-8")
    tree = ast.parse(src, filename=str(ASR_SCORE_PY))
    wanted_assigns = {"FILLERS"}
    wanted_funcs = {"tokens", "dist", "rate", "boot", "pct"}
    selected: list[ast.stmt] = []
    for node in tree.body:
        if isinstance(node, ast.Assign):
            names = {t.id for t in node.targets if isinstance(t, ast.Name)}
            if names & wanted_assigns:
                selected.append(node)
        elif isinstance(node, ast.FunctionDef) and node.name in wanted_funcs:
            selected.append(node)
    mod = ast.Module(body=selected, type_ignores=[])
    ast.fix_missing_locations(mod)
    ns: dict[str, Any] = {
        "re": re,
        "unicodedata": unicodedata,
        "np": np,
        "cn2an": cn2an,
        "zhconv": zhconv,
        "english": EnglishTextNormalizer(),
        "rng": np.random.default_rng(seed),
    }
    exec(compile(mod, str(ASR_SCORE_PY), "exec"), ns)
    return ns


def load_jsonl(path: Path) -> list[dict[str, Any]]:
    return [json.loads(line) for line in path.read_text("utf-8").splitlines() if line.strip()]


def load_live_blocks(out_dir: Path, alias: str) -> list[dict[str, Any]]:
    rows: list[dict[str, Any]] = []
    for p in sorted(out_dir.glob(f"live*-{alias}.jsonl")):
        rows.extend(load_jsonl(p))
    return rows


def load_memory_runs(out_dir: Path, alias: str) -> list[list[dict[str, Any]]]:
    return [load_jsonl(p) for p in sorted(out_dir.glob(f"memory*-{alias}.jsonl"))]


def paired_ci(np: Any, pairs_a: list[tuple[int, int]], pairs_b: list[tuple[int, int]], seed: int = 1) -> list[float]:
    rng = np.random.default_rng(seed)
    arr_a = np.array(pairs_a)
    arr_b = np.array(pairs_b)
    idx = rng.integers(0, len(arr_a), (2000, len(arr_a)))
    sa = arr_a[idx].sum(1)
    sb = arr_b[idx].sum(1)
    diff = 100.0 * (sb[:, 0] - sa[:, 0]) / np.maximum(1, sa[:, 1])
    lo, hi = np.percentile(diff, [2.5, 97.5])
    return [round(float(lo), 2), round(float(hi), 2)]


def term_hits(term: str, text: str) -> tuple[bool, bool]:
    squash = lambda t: re.sub(r"[^a-z0-9]", "", t.lower())
    word_pat = r"(?<![A-Za-z])" + re.escape(term) + r"(?![A-Za-z])"
    return (squash(term) in squash(text), bool(re.search(word_pat, text, flags=re.IGNORECASE)))


def score_track_offline(
    aliases: list[str],
    offline: dict[str, dict[str, dict[str, Any]]],
    meta: dict[str, Any],
    prims: dict[str, Any],
    lang_filter: set[str] | None,
) -> dict[str, Any] | None:
    import numpy as np  # type: ignore

    present = [a for a in aliases if a in offline]
    if not present:
        return None
    common_ids = [
        cid for cid in offline[present[0]]
        if all(cid in offline[a] for a in present)
        and f"offline:{cid}" in meta
        and meta[f"offline:{cid}"]["set"] != "bundled"
        and (lang_filter is None or meta[f"offline:{cid}"]["lang"] in lang_filter)
    ]
    if not common_ids:
        return None

    tokens = prims["tokens"]
    dist = prims["dist"]
    rate = prims["rate"]
    boot = prims["boot"]
    pct = prims["pct"]

    def clip_err(cid: str, text: str) -> tuple[int, int]:
        m = meta[f"offline:{cid}"]
        talk = "talk" in m["set"]
        ref = tokens(m["ref"], m["lang"], talk)
        return dist(ref, tokens(text, m["lang"], talk)), len(ref)

    by_set: dict[str, list[str]] = defaultdict(list)
    for cid in common_ids:
        by_set[meta[f"offline:{cid}"]["set"]].append(cid)

    base_alias = present[0]
    per_set: dict[str, Any] = {}
    for st, ids in by_set.items():
        base_pairs = [clip_err(cid, offline[base_alias][cid]["text"]) for cid in ids]
        row: dict[str, Any] = {"clips": len(ids), "ref_tokens": sum(n for _, n in base_pairs), "models": {}}
        for a in present:
            pairs = [clip_err(cid, offline[a][cid]["text"]) for cid in ids]
            lo, hi = boot(pairs)
            entry: dict[str, Any] = {
                "error_pct": round(rate(pairs), 2),
                "ci95": [round(float(lo), 2), round(float(hi), 2)],
            }
            if a != base_alias:
                entry["diff_vs_base_pct"] = round(rate(pairs) - rate(base_pairs), 2)
                entry["diff_ci95"] = paired_ci(np, base_pairs, pairs)
            row["models"][a] = entry
        per_set[st] = row

    overall_base = [clip_err(cid, offline[base_alias][cid]["text"]) for cid in common_ids]
    overall: dict[str, Any] = {"clips": len(common_ids), "ref_tokens": sum(n for _, n in overall_base), "models": {}}
    speed: dict[str, Any] = {}
    surface: dict[str, Any] = {}
    for a in present:
        pairs = [clip_err(cid, offline[a][cid]["text"]) for cid in common_ids]
        lo, hi = boot(pairs)
        ov: dict[str, Any] = {
            "error_pct": round(rate(pairs), 2),
            "ci95": [round(float(lo), 2), round(float(hi), 2)],
        }
        if a != base_alias:
            ov["diff_vs_base_pct"] = round(rate(pairs) - rate(overall_base), 2)
            ov["diff_ci95"] = paired_ci(np, overall_base, pairs)
            ov["better_worse_same_vs_base"] = [
                sum(b[0] < x[0] for x, b in zip(overall_base, pairs)),
                sum(b[0] > x[0] for x, b in zip(overall_base, pairs)),
                sum(b[0] == x[0] for x, b in zip(overall_base, pairs)),
            ]
        overall["models"][a] = ov

        rows = [offline[a][cid] for cid in common_ids]
        tot_sec = sum(r["sec"] for r in rows)
        tot_ms = sum(r["ms"] for r in rows)
        tot_cpu = sum(r["cpu_ms"] for r in rows)
        buckets = {}
        for lo_s, hi_s in ((0, 5), (5, 10), (10, 15), (15, 40)):
            vals = [r["ms"] for r in rows if lo_s <= r["sec"] < hi_s]
            if vals:
                buckets[f"{lo_s}-{hi_s}s"] = {
                    "n": len(vals),
                    "p50_ms": round(pct(vals, 50), 1),
                    "p95_ms": round(pct(vals, 95), 1),
                }
        speed[a] = {
            "backend": rows[0].get("backend", "unknown"),
            "device": rows[0].get("device", ""),
            "audio_sec": round(tot_sec, 2),
            "rtf": round((tot_ms / 1000.0) / max(1e-9, tot_sec), 4),
            "ms_p50": round(pct([r["ms"] for r in rows], 50), 1),
            "ms_p95": round(pct([r["ms"] for r in rows], 95), 1),
            "cpu_ms_per_audio_s": round(tot_cpu / max(1e-9, tot_sec), 1),
            "median_ws_mb": round(float(np.median([r.get("ws_mb", 0.0) for r in rows])), 1),
            "median_private_mb": round(float(np.median([r.get("private_mb", 0.0) for r in rows])), 1),
            "max_peak_ws_mb": round(max((r.get("peak_ws_mb", 0.0) for r in rows), default=0.0), 1),
            "buckets": buckets,
        }

        en_ids = [cid for cid in common_ids if meta[f"offline:{cid}"]["lang"] == "en"]
        surface[a] = {
            "any_punct": sum(bool(PUNCT_RE.search(offline[a][cid]["text"])) for cid in common_ids),
            "terminal_punct": sum(bool(TERMINAL_PUNCT_RE.search(offline[a][cid]["text"].strip())) for cid in common_ids),
            "en_initial_upper": sum(bool(offline[a][cid]["text"].strip()[:1].isupper()) for cid in en_ids),
            "en_clips": len(en_ids),
        }

    # Mixed Latin recall (if mixed sets present)
    mixed_latin: dict[str, Any] = {}
    for st in ("talk-mixed", "tech-mixed"):
        if st not in by_set:
            continue
        rec: dict[str, Any] = {}
        latin_total = 0
        for a in present:
            hits = 0
            tot = 0
            for cid in by_set[st]:
                m = meta[f"offline:{cid}"]
                want = [t for t in tokens(m["ref"], "zh", True) if t.isascii() and t.isalpha()]
                tot += len(want)
                have = list(tokens(offline[a][cid]["text"], "zh", True))
                for w in want:
                    if w in have:
                        have.remove(w)
                        hits += 1
            latin_total = tot
            rec[a] = {"hits": hits, "recall_pct": round(100.0 * hits / max(1, tot), 1)}
        mixed_latin[st] = {"total_latin_words": latin_total, "models": rec}

    # Technical terms
    term_items = [
        (cid, term)
        for cid in common_ids
        for term in meta[f"offline:{cid}"].get("phrases", "").split("|")
        if term
    ]
    tech_terms: dict[str, Any] = {"total": len(term_items), "models": {}}
    if term_items:
        for a in present:
            sq = wd = 0
            for cid, term in term_items:
                h_sq, h_wd = term_hits(term, offline[a][cid]["text"])
                sq += int(h_sq)
                wd += int(h_wd)
            tech_terms["models"][a] = {"squashed": sq, "word_ci": wd}

    return {
        "models": present,
        "base": base_alias,
        "overall": overall,
        "per_set": per_set,
        "mixed_latin": mixed_latin,
        "tech_terms": tech_terms,
        "surface": surface,
        "speed": speed,
    }


def score_track_live(
    aliases: list[str],
    live: dict[str, dict[str, dict[str, Any]]],
    meta: dict[str, Any],
    prims: dict[str, Any],
    lang_filter: set[str] | None,
) -> dict[str, Any] | None:
    import numpy as np  # type: ignore

    present = [a for a in aliases if a in live and live[a]]
    if not present:
        return None

    def meta_for(cid: str) -> dict[str, Any] | None:
        return meta.get(f"live:{cid}") or meta.get(f"offline:{cid}")

    common_ids = [
        cid for cid in live[present[0]]
        if all(cid in live[a] for a in present)
        and meta_for(cid) is not None
        and (lang_filter is None or meta_for(cid)["lang"] in lang_filter)
    ]
    if not common_ids:
        return None

    tokens = prims["tokens"]
    dist = prims["dist"]
    rate = prims["rate"]
    pct = prims["pct"]

    summary: dict[str, Any] = {"models": present, "clips": len(common_ids), "per_model": {}}
    for a in present:
        rows = [live[a][cid] for cid in common_ids]
        prompt = [r for r in rows if not r["id"].startswith("paused/")]
        paused = [r for r in rows if r["id"].startswith("paused/")]
        first_from_onset: list[float] = []
        first_from_start: list[float] = []
        gaps: list[float] = []
        errs: list[tuple[int, int]] = []
        for r in prompt:
            m = meta_for(r["id"])
            assert m is not None
            nonblank = [(t, s) for t, s in r.get("partials", []) if s.strip()]
            if nonblank:
                first_from_start.append(nonblank[0][0])
                first_from_onset.append(nonblank[0][0] - float(m.get("onset_ms", 0.0)))
                ts = [t for t, _ in nonblank]
                if len(ts) >= 2:
                    gaps.extend(float(x) for x in np.diff(ts))
            talk = "talk" in m["set"]
            ref = tokens(m["ref"], m["lang"], talk)
            errs.append((dist(ref, tokens(r["text"], m["lang"], talk)), len(ref)))

        tot_sec = sum(r["sec"] for r in prompt)
        tot_cpu = sum(r["cpu_ms"] for r in prompt)
        summary["per_model"][a] = {
            "prompt_clips": len(prompt),
            "paused_clips": len(paused),
            "no_caption_before_stop": len(prompt) - len(first_from_start),
            "first_caption_from_onset_p50_p95_ms": [round(pct(first_from_onset, 50), 1), round(pct(first_from_onset, 95), 1)] if first_from_onset else None,
            "first_caption_from_start_p50_p95_ms": [round(pct(first_from_start, 50), 1), round(pct(first_from_start, 95), 1)] if first_from_start else None,
            "update_gap_p50_p95_ms": [round(pct(gaps, 50), 1), round(pct(gaps, 95), 1)] if gaps else None,
            "final_ms_p50_p95": [round(pct([r["final_ms"] for r in prompt], 50), 1), round(pct([r["final_ms"] for r in prompt], 95), 1)] if prompt else None,
            "paused_final_ms_p50_p95": [round(pct([r["final_ms"] for r in paused], 50), 1), round(pct([r["final_ms"] for r in paused], 95), 1)] if paused else None,
            "cpu_ms_per_audio_s": round(tot_cpu / max(1e-9, tot_sec), 1),
            "live_error_pct": round(rate(errs), 2),
            "preview_cuts_total": sum(int(r.get("preview_cuts", 0)) for r in prompt),
            "consolidations_total": sum(int(r.get("consolidations", 0)) for r in prompt),
            "max_ws_mb": round(max((r.get("ws_mb", 0.0) for r in rows), default=0.0), 1),
            "max_private_mb": round(max((r.get("private_mb", 0.0) for r in rows), default=0.0), 1),
            "max_peak_ws_mb": round(max((r.get("peak_ws_mb", 0.0) for r in rows), default=0.0), 1),
        }
    return summary


def score_memory(aliases: list[str], out_dir: Path) -> dict[str, Any]:
    import numpy as np  # type: ignore

    steps_order = [
        "process start",
        "loaded",
        "decode0",
        "decode1",
        "decode2",
        "working set emptied",
        "idle 5 s after emptying",
        "first decode after emptying",
        "second decode after emptying",
        "unloaded",
        "reloaded",
        "first decode after reload",
    ]
    out: dict[str, Any] = {}
    for a in aliases:
        runs = load_memory_runs(out_dir, a)
        if not runs:
            continue
        by_step: dict[str, Any] = {}
        for st in steps_order:
            matched = [next((r for r in run if r.get("step") == st), None) for run in runs]
            matched = [m for m in matched if m is not None]
            if not matched:
                continue
            by_step[st] = {
                "runs": len(matched),
                "median_ms": round(float(np.median([m.get("ms", 0.0) for m in matched])), 1),
                "median_ws_mb": round(float(np.median([m.get("ws_mb", 0.0) for m in matched])), 1),
                "median_private_mb": round(float(np.median([m.get("private_mb", 0.0) for m in matched])), 1),
                "median_peak_ws_mb": round(float(np.median([m.get("peak_ws_mb", 0.0) for m in matched])), 1),
            }
        out[a] = {"runs": len(runs), "steps": by_step}
    return out


def render_report(summary: dict[str, Any], names: dict[str, str]) -> str:
    lines: list[str] = [
        "# Wave 3 Round 2 Model Comparison Report",
        "",
    ]
    mach = summary.get("machine", {})
    if mach:
        lines.append(
            f"Machine: `{mach.get('os', '')}`, `{mach.get('cpu', '')}`, "
            f"{mach.get('physical', '?')}P/{mach.get('logical', '?')}L CPUs, {mach.get('ram_gb', '?')} GiB RAM."
        )
    devs = summary.get("devices", {})
    if devs:
        lines.append(
            f"Native engine: `transcribe.cpp {devs.get('native_version', '?')}`, "
            f"`gpu_available={devs.get('gpu_available', False)}`."
        )
    lines.append("")

    def add_offline_section(title: str, track: dict[str, Any] | None) -> None:
        if not track:
            return
        ms = track["models"]
        lines.append(f"## {title}")
        lines.append("")
        lines.append("### Offline Accuracy (token error %, lower is better)")
        lines.append("")
        hdr = "| Set | Clips | Ref tokens | " + " | ".join(names.get(a, a) for a in ms) + " |"
        lines.append(hdr)
        lines.append("|---|--:|--:|" + "--:|" * len(ms))
        for st, row in track["per_set"].items():
            cells = []
            for a in ms:
                e = row["models"][a]
                c = f"{e['error_pct']:.1f} ({e['ci95'][0]:.1f}-{e['ci95'][1]:.1f})"
                if "diff_vs_base_pct" in e:
                    c += f" [{e['diff_vs_base_pct']:+.1f}]"
                cells.append(c)
            lines.append(f"| `{st}` | {row['clips']} | {row['ref_tokens']} | " + " | ".join(cells) + " |")
        ov = track["overall"]
        ov_cells = []
        for a in ms:
            e = ov["models"][a]
            c = f"**{e['error_pct']:.2f}** ({e['ci95'][0]:.2f}-{e['ci95'][1]:.2f})"
            if "diff_vs_base_pct" in e:
                c += f" [{e['diff_vs_base_pct']:+.2f}]"
            ov_cells.append(c)
        lines.append(f"| **Overall** | **{ov['clips']}** | **{ov['ref_tokens']}** | " + " | ".join(ov_cells) + " |")
        lines.append("")

        if track["mixed_latin"]:
            lines.append("### Embedded Latin Recall in Mixed Clips")
            lines.append("")
            lines.append("| Set | Latin words | " + " | ".join(names.get(a, a) for a in ms) + " |")
            lines.append("|---|--:|" + "--:|" * len(ms))
            for st, rec in track["mixed_latin"].items():
                cells = [f"{rec['models'][a]['hits']}/{rec['total_latin_words']} ({rec['models'][a]['recall_pct']:.1f}%)" for a in ms]
                lines.append(f"| `{st}` | {rec['total_latin_words']} | " + " | ".join(cells) + " |")
            lines.append("")

        if track["tech_terms"]["total"] > 0:
            tot = track["tech_terms"]["total"]
            lines.append(f"### Technical Terms ({tot} terms)")
            lines.append("")
            lines.append("| Metric | " + " | ".join(names.get(a, a) for a in ms) + " |")
            lines.append("|---|" + "--:|" * len(ms))
            lines.append("| Squashed CI (`score.py`) | " + " | ".join(f"{track['tech_terms']['models'][a]['squashed']}/{tot}" for a in ms) + " |")
            lines.append("| Word-boundary CI | " + " | ".join(f"{track['tech_terms']['models'][a]['word_ci']}/{tot}" for a in ms) + " |")
            lines.append("")

        lines.append("### Offline Speed, CPU & Memory")
        lines.append("")
        lines.append("| Model | Backend | Audio s | RTF | Decode p50 / p95 ms | CPU ms / audio s | Median WS / Private MiB | Peak WS MiB |")
        lines.append("|---|---|--:|--:|--:|--:|--:|--:|")
        for a in ms:
            sp = track["speed"][a]
            lines.append(
                f"| {names.get(a, a)} | `{sp['backend']}` | {sp['audio_sec']:.1f} | {sp['rtf']:.4f} | "
                f"{sp['ms_p50']:.0f} / {sp['ms_p95']:.0f} | {sp['cpu_ms_per_audio_s']:.0f} | "
                f"{sp['median_ws_mb']:.0f} / {sp['median_private_mb']:.0f} | {sp['max_peak_ws_mb']:.0f} |"
            )
        lines.append("")

    def add_live_section(title: str, live_sum: dict[str, Any] | None) -> None:
        if not live_sum:
            return
        ms = live_sum["models"]
        lines.append(f"### {title} (n={live_sum['clips']} clips)")
        lines.append("")
        lines.append("| Metric | " + " | ".join(names.get(a, a) for a in ms) + " |")
        lines.append("|---|" + "--:|" * len(ms))

        def fmt_pair(v: list[float] | None) -> str:
            return f"{v[0]:.0f} / {v[1]:.0f}" if v else "—"

        rows_spec = [
            ("First caption from speech onset p50 / p95 ms", lambda d: fmt_pair(d["first_caption_from_onset_p50_p95_ms"])),
            ("First caption from feed start p50 / p95 ms", lambda d: fmt_pair(d["first_caption_from_start_p50_p95_ms"])),
            ("Clips with no caption before stop key", lambda d: str(d["no_caption_before_stop"])),
            ("Caption update gap p50 / p95 ms", lambda d: fmt_pair(d["update_gap_p50_p95_ms"])),
            ("Stop key to final text p50 / p95 ms", lambda d: fmt_pair(d["final_ms_p50_p95"])),
            ("Paused (1 s) stop to final p50 / p95 ms", lambda d: fmt_pair(d["paused_final_ms_p50_p95"])),
            ("Preview cuts / consolidations", lambda d: f"{d['preview_cuts_total']} / {d['consolidations_total']}"),
            ("Live CPU ms / audio s", lambda d: f"{d['cpu_ms_per_audio_s']:.0f}"),
            ("Live final error %", lambda d: f"{d['live_error_pct']:.2f}"),
            ("Max WS / Private / Peak WS MiB", lambda d: f"{d['max_ws_mb']:.0f} / {d['max_private_mb']:.0f} / {d['max_peak_ws_mb']:.0f}"),
        ]
        for label, fn in rows_spec:
            lines.append(f"| {label} | " + " | ".join(fn(live_sum["per_model"][a]) for a in ms) + " |")
        lines.append("")

    add_offline_section("Track A: Multilingual (`en / zh / mixed`) — SenseVoice CPU vs Fun-ASR Nano 2512 Q8", summary.get("track_multilingual_offline"))
    add_live_section("Track A Live Streaming (`en / zh / mixed`)", summary.get("track_multilingual_live"))

    add_offline_section("Track B: English-Only (`en`) — SenseVoice CPU vs Fun-ASR Nano 2512 Q8 vs Parakeet Unified EN Q4_K_M", summary.get("track_english_offline"))
    add_live_section("Track B Live Streaming (`en`)", summary.get("track_english_live"))

    mem = summary.get("memory", {})
    if mem:
        lines.append("## Memory & Reload Lifecycle (median of fresh processes, identical English clip)")
        lines.append("")
        key_steps = ["loaded", "decode0", "working set emptied", "first decode after emptying", "unloaded", "reloaded", "first decode after reload"]
        for a, mdata in mem.items():
            lines.append(f"### {names.get(a, a)} (n={mdata['runs']})")
            lines.append("")
            lines.append("| Step | Step ms | WS MiB | Private MiB | Peak WS MiB |")
            lines.append("|---|--:|--:|--:|--:|")
            for st in key_steps:
                if st in mdata["steps"]:
                    r = mdata["steps"][st]
                    lines.append(f"| {st} | {r['median_ms']:.1f} | {r['median_ws_mb']:.1f} | {r['median_private_mb']:.1f} | {r['median_peak_ws_mb']:.1f} |")
            lines.append("")

    return "\n".join(lines).rstrip() + "\n"


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Score Wave 3 Round 2 model comparison outputs")
    ap.add_argument("--work", type=Path, required=True)
    ap.add_argument("--fixtures", type=Path, default=None)
    ap.add_argument("--write", action="store_true", help="Write summary.json and REPORT.md into <work>/out")
    args = ap.parse_args(argv)

    catalog = load_catalog()
    names = {m["alias"]: f"{m['name']} {m['quant']}" for m in catalog["models"]}
    work = args.work.resolve()
    out_dir = work / "out"
    fixtures = (args.fixtures or (work if (work / "meta.json").is_file() else Path(os.environ.get("TEMP", ".")) / "sst-asr-bench")).resolve()
    meta = json.loads((fixtures / "meta.json").read_text("utf-8"))
    prims = load_score_primitives(seed=1)

    aliases = [m["alias"] for m in catalog["models"]]
    offline: dict[str, dict[str, dict[str, Any]]] = {}
    live: dict[str, dict[str, dict[str, Any]]] = {}
    for a in aliases:
        p = out_dir / f"offline-{a}.jsonl"
        if p.is_file():
            offline[a] = {r["id"]: r for r in load_jsonl(p)}
        lrows = load_live_blocks(out_dir, a)
        if lrows:
            live[a] = {r["id"]: r for r in lrows}

    summary: dict[str, Any] = {
        "catalog_source_commit": catalog["catalog_source_commit"],
        "machine": json.loads((out_dir / "machine.json").read_text("utf-8")) if (out_dir / "machine.json").is_file() else {},
        "devices": json.loads((out_dir / "devices.json").read_text("utf-8")) if (out_dir / "devices.json").is_file() else {},
        "track_multilingual_offline": score_track_offline(["sv", "funasr"], offline, meta, prims, None),
        "track_multilingual_live": score_track_live(["sv", "funasr"], live, meta, prims, None),
        "track_english_offline": score_track_offline(["sv", "funasr", "parakeet"], offline, meta, prims, {"en"}),
        "track_english_live": score_track_live(["sv", "funasr", "parakeet"], live, meta, prims, {"en"}),
        "memory": score_memory(aliases, out_dir),
    }

    report = render_report(summary, names)
    print(report)
    if args.write:
        (out_dir / "summary.json").write_text(json.dumps(summary, indent=2, ensure_ascii=False) + "\n", "utf-8")
        (out_dir / "REPORT.md").write_text(report, "utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
