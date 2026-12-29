"""Score Wave 3 Round 2 model comparison outputs on identical supported inputs.

Reuses token normalization (`tokens`), Levenshtein edit distance (`dist`), aggregate rate (`rate`),
bootstrap CI (`boot`), and percentiles (`pct`) directly from `benchmarks/asr/score.py` via AST
extraction so metrics remain strictly consistent with `benchmarks/asr/RESULTS.md` and Wave 1.

Honesty & hygiene guarantees:
  - Scores ALL expected manifest clips (never cherry-picks common successes); failed or empty
    transcripts are counted explicitly and penalized as empty hypotheses in error rates.
  - Marks all results with `"provenance": "simulated"` (recorded WAV fixtures & 200 ms simulated
    live pacing; no real microphone/WASAPI).
  - Never writes private user paths or raw transcripts into summary JSON or Markdown reports.

Usage:
    uv run --offline --with numpy,whisper-normalizer,cn2an,zhconv python -I benchmarks/wave3/models/score.py \
        --work "$env:TEMP\\sst-wave3-models" --fixtures "$env:TEMP\\sst-asr-bench" [--tag out] \
        [--default-threads-tag out_default_threads] [--write-summary PATH] [--write-report PATH]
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


def load_tsv_ids(path: Path) -> list[str]:
    if not path.is_file():
        return []
    return [line.split("\t")[0] for line in path.read_text("utf-8").splitlines() if line.strip()]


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


def sanitize_devices(raw: dict[str, Any]) -> dict[str, Any]:
    if not raw:
        return {}
    return {
        "native_version": raw.get("native_version"),
        "gpu_available": bool(raw.get("gpu_available", False)),
        "devices": [
            {
                "kind": d.get("kind"),
                "name": d.get("name"),
                "memory_mb": d.get("memory_mb"),
                "is_gpu": d.get("is_gpu"),
                "integrated": d.get("integrated"),
            }
            for d in raw.get("devices", [])
        ],
    }


def summarize_steps(out_dir: Path) -> dict[str, Any]:
    p = out_dir / "steps.jsonl"
    if not p.is_file():
        return {}
    # Deduplicate by step name keeping the latest completed run for each step.
    latest: dict[str, dict[str, Any]] = {}
    for r in load_jsonl(p):
        latest[r["name"]] = r
    rows = list(latest.values())
    if not rows:
        return {}
    return {
        "steps_completed": len(rows),
        "idle_check_all": all(bool(r.get("idle_check", True)) for r in rows),
        "battery_plugged_all": all(r.get("battery_plugged") is not False for r in rows),
        "load_before_max": round(max(float(r.get("load_before", 0.0)) for r in rows), 1),
        "other_load_mean_max": round(max(float(r.get("other_load_mean", 0.0)) for r in rows), 1),
        "other_load_max_peak": round(max(float(r.get("other_load_max", 0.0)) for r in rows), 1),
        "total_wall_sec": round(sum(float(r.get("sec", 0.0)) for r in rows), 1),
    }


def score_track_offline(
    aliases: list[str],
    offline: dict[str, dict[str, dict[str, Any]]],
    expected_ids: list[str],
    meta: dict[str, Any],
    prims: dict[str, Any],
    lang_filter: set[str] | None,
) -> dict[str, Any] | None:
    import numpy as np  # type: ignore

    present = [a for a in aliases if a in offline]
    if not present:
        return None
    # Use full expected manifest clip list (never cherry-picking common successes).
    if expected_ids:
        target_ids = [
            cid for cid in expected_ids
            if f"offline:{cid}" in meta
            and meta[f"offline:{cid}"]["set"] != "bundled"
            and (lang_filter is None or meta[f"offline:{cid}"]["lang"] in lang_filter)
        ]
    else:
        seen: list[str] = []
        seen_set: set[str] = set()
        for a in present:
            for cid in offline[a]:
                if cid not in seen_set and f"offline:{cid}" in meta and meta[f"offline:{cid}"]["set"] != "bundled":
                    if lang_filter is None or meta[f"offline:{cid}"]["lang"] in lang_filter:
                        seen.append(cid)
                        seen_set.add(cid)
        target_ids = seen
    if not target_ids:
        return None

    tokens = prims["tokens"]
    dist = prims["dist"]
    rate = prims["rate"]
    boot = prims["boot"]
    pct = prims["pct"]

    def get_row(alias: str, cid: str) -> dict[str, Any]:
        return offline[alias].get(cid, {"id": cid, "ok": False, "text": "", "sec": meta[f"offline:{cid}"]["sec"], "ms": 0.0, "cpu_ms": 0.0, "missing": True})

    def row_text(row: dict[str, Any]) -> str:
        return row.get("text", "") if row.get("ok", True) else ""

    def clip_err(cid: str, row: dict[str, Any]) -> tuple[int, int]:
        m = meta[f"offline:{cid}"]
        talk = "talk" in m["set"]
        ref = tokens(m["ref"], m["lang"], talk)
        return dist(ref, tokens(row_text(row), m["lang"], talk)), len(ref)

    by_set: dict[str, list[str]] = defaultdict(list)
    for cid in target_ids:
        by_set[meta[f"offline:{cid}"]["set"]].append(cid)

    base_alias = present[0]
    per_set: dict[str, Any] = {}
    for st, ids in by_set.items():
        base_pairs = [clip_err(cid, get_row(base_alias, cid)) for cid in ids]
        row_out: dict[str, Any] = {"clips": len(ids), "ref_tokens": sum(n for _, n in base_pairs), "models": {}}
        for a in present:
            rows = [get_row(a, cid) for cid in ids]
            pairs = [clip_err(cid, r) for cid, r in zip(ids, rows)]
            lo, hi = boot(pairs)
            entry: dict[str, Any] = {
                "error_pct": round(rate(pairs), 2),
                "ci95": [round(float(lo), 2), round(float(hi), 2)],
                "failed": sum(not r.get("ok", True) for r in rows),
                "empty": sum(r.get("ok", True) and not row_text(r).strip() for r in rows),
            }
            if a != base_alias:
                entry["diff_vs_base_pct"] = round(rate(pairs) - rate(base_pairs), 2)
                entry["diff_ci95"] = paired_ci(np, base_pairs, pairs)
            row_out["models"][a] = entry
        per_set[st] = row_out

    overall_base = [clip_err(cid, get_row(base_alias, cid)) for cid in target_ids]
    overall: dict[str, Any] = {"clips": len(target_ids), "ref_tokens": sum(n for _, n in overall_base), "models": {}}
    speed: dict[str, Any] = {}
    surface: dict[str, Any] = {}
    for a in present:
        rows = [get_row(a, cid) for cid in target_ids]
        pairs = [clip_err(cid, r) for cid, r in zip(target_ids, rows)]
        lo, hi = boot(pairs)
        failed_n = sum(not r.get("ok", True) for r in rows)
        missing_n = sum(bool(r.get("missing")) for r in rows)
        empty_n = sum(r.get("ok", True) and not row_text(r).strip() for r in rows)
        ov: dict[str, Any] = {
            "error_pct": round(rate(pairs), 2),
            "ci95": [round(float(lo), 2), round(float(hi), 2)],
            "completed_clips": len(rows) - missing_n,
            "failed_clips": failed_n,
            "empty_clips": empty_n,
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

        ok_rows = [r for r in rows if not r.get("missing")]
        tot_sec = sum(float(r["sec"]) for r in ok_rows)
        tot_ms = sum(float(r["ms"]) for r in ok_rows)
        tot_cpu = sum(float(r["cpu_ms"]) for r in ok_rows)
        buckets = {}
        for lo_s, hi_s in ((0, 5), (5, 10), (10, 15), (15, 40)):
            vals = [float(r["ms"]) for r in ok_rows if lo_s <= float(r["sec"]) < hi_s]
            if vals:
                buckets[f"{lo_s}-{hi_s}s"] = {
                    "n": len(vals),
                    "p50_ms": round(pct(vals, 50), 1),
                    "p95_ms": round(pct(vals, 95), 1),
                }
        speed[a] = {
            "backend": ok_rows[0].get("backend", "unknown") if ok_rows else "missing",
            "device": ok_rows[0].get("device", "") if ok_rows else "",
            "audio_sec": round(tot_sec, 2),
            "rtf": round((tot_ms / 1000.0) / max(1e-9, tot_sec), 4),
            "ms_p50": round(pct([float(r["ms"]) for r in ok_rows], 50), 1) if ok_rows else 0.0,
            "ms_p95": round(pct([float(r["ms"]) for r in ok_rows], 95), 1) if ok_rows else 0.0,
            "cpu_ms_per_audio_s": round(tot_cpu / max(1e-9, tot_sec), 1),
            "median_private_mb": round(float(np.median([float(r.get("private_mb", 0.0)) for r in ok_rows])), 1) if ok_rows else 0.0,
            "max_private_mb": round(max((float(r.get("private_mb", 0.0)) for r in ok_rows), default=0.0), 1),
            "median_ws_mb": round(float(np.median([float(r.get("ws_mb", 0.0)) for r in ok_rows])), 1) if ok_rows else 0.0,
            "max_peak_ws_mb": round(max((float(r.get("peak_ws_mb", 0.0)) for r in ok_rows), default=0.0), 1),
            "buckets": buckets,
        }

        en_ids = [cid for cid in target_ids if meta[f"offline:{cid}"]["lang"] == "en"]
        surface[a] = {
            "any_punct": sum(bool(PUNCT_RE.search(row_text(get_row(a, cid)))) for cid in target_ids),
            "terminal_punct": sum(bool(TERMINAL_PUNCT_RE.search(row_text(get_row(a, cid)).strip())) for cid in target_ids),
            "en_initial_upper": sum(bool(row_text(get_row(a, cid)).strip()[:1].isupper()) for cid in en_ids),
            "en_clips": len(en_ids),
        }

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
                have = list(tokens(row_text(get_row(a, cid)), "zh", True))
                for w in want:
                    if w in have:
                        have.remove(w)
                        hits += 1
            latin_total = tot
            rec[a] = {"hits": hits, "recall_pct": round(100.0 * hits / max(1, tot), 1)}
        mixed_latin[st] = {"total_latin_words": latin_total, "models": rec}

    term_items = [
        (cid, term)
        for cid in target_ids
        for term in meta[f"offline:{cid}"].get("phrases", "").split("|")
        if term
    ]
    tech_terms: dict[str, Any] = {"total": len(term_items), "models": {}}
    if term_items:
        for a in present:
            sq = wd = 0
            for cid, term in term_items:
                h_sq, h_wd = term_hits(term, row_text(get_row(a, cid)))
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
    expected_ids: list[str],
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

    if expected_ids:
        target_ids = [
            cid for cid in expected_ids
            if meta_for(cid) is not None and (lang_filter is None or meta_for(cid)["lang"] in lang_filter)
        ]
    else:
        seen: list[str] = []
        seen_set: set[str] = set()
        for a in present:
            for cid in live[a]:
                m = meta_for(cid)
                if cid not in seen_set and m is not None and (lang_filter is None or m["lang"] in lang_filter):
                    seen.append(cid)
                    seen_set.add(cid)
        target_ids = seen
    if not target_ids:
        return None

    tokens = prims["tokens"]
    dist = prims["dist"]
    rate = prims["rate"]
    pct = prims["pct"]

    summary: dict[str, Any] = {"models": present, "clips": len(target_ids), "per_model": {}}
    for a in present:
        rows = [
            live[a].get(cid, {"id": cid, "ok": False, "text": "", "sec": meta_for(cid)["sec"], "final_ms": 0.0, "cpu_ms": 0.0, "partials": [], "missing": True})
            for cid in target_ids
        ]
        prompt = [r for r in rows if not r["id"].startswith("paused/")]
        paused = [r for r in rows if r["id"].startswith("paused/")]
        first_from_onset: list[float] = []
        first_from_start: list[float] = []
        gaps: list[float] = []
        errs: list[tuple[int, int]] = []
        for r in prompt:
            m = meta_for(r["id"])
            assert m is not None
            ok = r.get("ok", True)
            text = r.get("text", "") if ok else ""
            if ok:
                nonblank = [(float(t), s) for t, s in r.get("partials", []) if s.strip()]
                if nonblank:
                    first_from_start.append(nonblank[0][0])
                    first_from_onset.append(nonblank[0][0] - float(m.get("onset_ms", 0.0)))
                    ts = [t for t, _ in nonblank]
                    if len(ts) >= 2:
                        gaps.extend(float(x) for x in np.diff(ts))
            talk = "talk" in m["set"]
            ref = tokens(m["ref"], m["lang"], talk)
            errs.append((dist(ref, tokens(text, m["lang"], talk)), len(ref)))

        ok_prompt = [r for r in prompt if r.get("ok", True) and not r.get("missing")]
        ok_paused = [r for r in paused if r.get("ok", True) and not r.get("missing")]
        ok_all = [r for r in rows if not r.get("missing")]
        tot_sec = sum(float(r["sec"]) for r in ok_prompt)
        tot_cpu = sum(float(r["cpu_ms"]) for r in ok_prompt)
        summary["per_model"][a] = {
            "prompt_clips": len(prompt),
            "paused_clips": len(paused),
            "failed_clips": sum(not r.get("ok", True) for r in rows),
            "empty_final_clips": sum(r.get("ok", True) and not r.get("text", "").strip() for r in rows),
            "no_caption_before_stop": len(prompt) - len(first_from_start),
            "first_caption_from_onset_p50_p95_ms": [round(pct(first_from_onset, 50), 1), round(pct(first_from_onset, 95), 1)] if first_from_onset else None,
            "first_caption_from_start_p50_p95_ms": [round(pct(first_from_start, 50), 1), round(pct(first_from_start, 95), 1)] if first_from_start else None,
            "update_gap_p50_p95_ms": [round(pct(gaps, 50), 1), round(pct(gaps, 95), 1)] if gaps else None,
            "final_ms_p50_p95": [round(pct([float(r["final_ms"]) for r in ok_prompt], 50), 1), round(pct([float(r["final_ms"]) for r in ok_prompt], 95), 1)] if ok_prompt else None,
            "paused_final_ms_p50_p95": [round(pct([float(r["final_ms"]) for r in ok_paused], 50), 1), round(pct([float(r["final_ms"]) for r in ok_paused], 95), 1)] if ok_paused else None,
            "cpu_ms_per_audio_s": round(tot_cpu / max(1e-9, tot_sec), 1),
            "live_error_pct": round(rate(errs), 2),
            "preview_cuts_total": sum(int(r.get("preview_cuts", 0)) for r in ok_prompt),
            "consolidations_total": sum(int(r.get("consolidations", 0)) for r in ok_prompt),
            "median_private_mb": round(float(np.median([float(r.get("private_mb", 0.0)) for r in ok_all])), 1) if ok_all else 0.0,
            "max_private_mb": round(max((float(r.get("private_mb", 0.0)) for r in ok_all), default=0.0), 1),
            "max_ws_mb": round(max((float(r.get("ws_mb", 0.0)) for r in ok_all), default=0.0), 1),
            "max_peak_ws_mb": round(max((float(r.get("peak_ws_mb", 0.0)) for r in ok_all), default=0.0), 1),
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
                "median_ms": round(float(np.median([float(m.get("ms", 0.0)) for m in matched])), 1),
                "median_ws_mb": round(float(np.median([float(m.get("ws_mb", 0.0)) for m in matched])), 1),
                "median_private_mb": round(float(np.median([float(m.get("private_mb", 0.0)) for m in matched])), 1),
                "median_peak_ws_mb": round(float(np.median([float(m.get("peak_ws_mb", 0.0)) for m in matched])), 1),
            }
        out[a] = {"runs": len(runs), "steps": by_step}
    return out


def evaluate_out_dir(out_dir: Path, meta: dict[str, Any], catalog: dict[str, Any], prims: dict[str, Any]) -> dict[str, Any]:
    aliases = [m["alias"] for m in catalog["models"]]
    plan = json.loads((out_dir / "run_plan.json").read_text("utf-8")) if (out_dir / "run_plan.json").is_file() else {}
    manifests_dir = out_dir / "manifests"
    expected_off_multi = load_tsv_ids(manifests_dir / "offline_multi.tsv")
    expected_off_en = load_tsv_ids(manifests_dir / "offline_en.tsv")
    expected_live_multi = [cid for p in sorted(manifests_dir.glob("live_multi_*.tsv")) for cid in load_tsv_ids(p)]
    expected_live_en = [cid for p in sorted(manifests_dir.glob("live_en_*.tsv")) for cid in load_tsv_ids(p)]

    offline: dict[str, dict[str, dict[str, Any]]] = {}
    live: dict[str, dict[str, dict[str, Any]]] = {}
    for a in aliases:
        p = out_dir / f"offline-{a}.jsonl"
        if p.is_file():
            offline[a] = {r["id"]: r for r in load_jsonl(p)}
        lrows = load_live_blocks(out_dir, a)
        if lrows:
            live[a] = {r["id"]: r for r in lrows}

    return {
        "provenance": "simulated",
        "catalog_source_commit": catalog["catalog_source_commit"],
        "threads": plan.get("threads", "unknown"),
        "accelerator": plan.get("accelerator", "cpu"),
        "language": plan.get("language", "auto"),
        "profile": plan.get("profile", "unknown"),
        "memory_clip": plan.get("manifests", {}).get("counts", {}).get("memory_clip_id"),
        "machine": json.loads((out_dir / "machine.json").read_text("utf-8")) if (out_dir / "machine.json").is_file() else {},
        "devices": sanitize_devices(json.loads((out_dir / "devices.json").read_text("utf-8"))) if (out_dir / "devices.json").is_file() else {},
        "contention": summarize_steps(out_dir),
        "track_multilingual_offline": score_track_offline(["sv", "funasr"], offline, expected_off_multi, meta, prims, None),
        "track_multilingual_live": score_track_live(["sv", "funasr"], live, expected_live_multi, meta, prims, None),
        "track_english_offline": score_track_offline(["sv", "funasr", "parakeet"], offline, expected_off_en, meta, prims, {"en"}),
        "track_english_live": score_track_live(["sv", "funasr", "parakeet"], live, expected_live_en, meta, prims, {"en"}),
        "memory": score_memory(aliases, out_dir),
    }


def render_report(summary: dict[str, Any], names: dict[str, str]) -> str:
    lines: list[str] = [
        "# Wave 3 Round 2: Alternative Local GGUF Model Comparison (`0.4.0-alpha.2.1` / `093a267`)",
        "",
        f"> **Provenance:** `simulated` -- recorded public/synthetic dev WAV fixtures (`FLEURS` + `ASCEND` + synthetic `tech-*`, not C's held-out set) fed through the app's production GGUF + `local_stream` Rust code (200 ms simulated frame pacing; no live microphone/WASAPI, no UI paint, no paste).",
        "",
    ]
    mach = summary.get("machine", {})
    if mach:
        lines.append(
            f"- **Host:** `{mach.get('os', '')}`, `{mach.get('cpu', '')}`, "
            f"{mach.get('physical', '?')}P/{mach.get('logical', '?')}L CPUs, {mach.get('ram_gb', '?')} GiB RAM"
        )
    devs = summary.get("devices", {})
    if devs:
        lines.append(
            f"- **Verified native backend:** `transcribe.cpp {devs.get('native_version', '?')}`, "
            f"`gpu_available={devs.get('gpu_available', False)}` (CPU-only verified DLLs)"
        )
    lines.append(
        f"- **Primary configuration:** `threads={summary.get('threads')}`, `accelerator={summary.get('accelerator')}`, "
        f"`language={summary.get('language')}`, `profile={summary.get('profile')}`"
    )
    cont = summary.get("contention", {})
    if cont:
        lines.append(
            f"- **Contention gate (`<20%` max other CPU, `<12%` preflight):** "
            f"`steps={cont.get('steps_completed')}`, `idle_check_all={cont.get('idle_check_all')}`, "
            f"`max_preflight_cpu={cont.get('load_before_max')}%`, "
            f"`max_mean_other_cpu={cont.get('other_load_mean_max')}%`, "
            f"`peak_other_cpu={cont.get('other_load_max_peak')}%`, "
            f"`plugged_in_all={cont.get('battery_plugged_all')}`"
        )
    lines.append("")

    def add_offline_section(title: str, track: dict[str, Any] | None) -> None:
        if not track:
            return
        ms = track["models"]
        lines.append(f"## {title}")
        lines.append("")
        lines.append("### Offline Accuracy (token error %, lower is better; 95% bootstrap CI; `[diff]` vs SenseVoice)")
        lines.append("")
        lines.append("| Set | Clips | Ref tokens | " + " | ".join(names.get(a, a) for a in ms) + " |")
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
                c += f" [{e['diff_vs_base_pct']:+.2f}, CI {e['diff_ci95'][0]:+.2f}..{e['diff_ci95'][1]:+.2f}]"
            ov_cells.append(c)
        lines.append(f"| **Overall** | **{ov['clips']}** | **{ov['ref_tokens']}** | " + " | ".join(ov_cells) + " |")
        lines.append("| Failed / Empty transcripts | - | - | " + " | ".join(f"{ov['models'][a]['failed_clips']} / {ov['models'][a]['empty_clips']}" for a in ms) + " |")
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
            lines.append("| Matching tier | " + " | ".join(names.get(a, a) for a in ms) + " |")
            lines.append("|---|" + "--:|" * len(ms))
            lines.append("| Squashed CI (`score.py`) | " + " | ".join(f"{track['tech_terms']['models'][a]['squashed']}/{tot}" for a in ms) + " |")
            lines.append("| Word-boundary CI | " + " | ".join(f"{track['tech_terms']['models'][a]['word_ci']}/{tot}" for a in ms) + " |")
            lines.append("")

        if track["surface"]:
            tot_clips = track["overall"]["clips"]
            lines.append("### Surface Formatting (Punctuation & English Capitalization)")
            lines.append("")
            lines.append("| Surface check | " + " | ".join(names.get(a, a) for a in ms) + " |")
            lines.append("|---|" + "--:|" * len(ms))
            lines.append("| Clips with any punctuation | " + " | ".join(f"{track['surface'][a]['any_punct']}/{tot_clips}" for a in ms) + " |")
            lines.append("| Clips with terminal punctuation | " + " | ".join(f"{track['surface'][a]['terminal_punct']}/{tot_clips}" for a in ms) + " |")
            en_n = track["surface"][ms[0]]["en_clips"]
            if en_n > 0:
                lines.append("| English clips with initial capital | " + " | ".join(f"{track['surface'][a]['en_initial_upper']}/{en_n}" for a in ms) + " |")
            lines.append("")

        lines.append("### Offline Speed, CPU & Private Memory")
        lines.append("")
        lines.append("| Model | Backend | Audio s | RTF | Decode p50 / p95 ms | CPU ms / audio s | Median / Max Private MiB | Median / Peak WS MiB |")
        lines.append("|---|---|--:|--:|--:|--:|--:|--:|")
        for a in ms:
            sp = track["speed"][a]
            lines.append(
                f"| {names.get(a, a)} | `{sp['backend']}` | {sp['audio_sec']:.1f} | {sp['rtf']:.4f} | "
                f"{sp['ms_p50']:.0f} / {sp['ms_p95']:.0f} | {sp['cpu_ms_per_audio_s']:.0f} | "
                f"{sp['median_private_mb']:.0f} / {sp['max_private_mb']:.0f} | {sp['median_ws_mb']:.0f} / {sp['max_peak_ws_mb']:.0f} |"
            )
        lines.append("")

    def add_live_section(title: str, live_sum: dict[str, Any] | None) -> None:
        if not live_sum:
            return
        ms = live_sum["models"]
        lines.append(f"### {title} (`simulated` 200 ms feed, n={live_sum['clips']} clips)")
        lines.append("")
        lines.append("| Metric | " + " | ".join(names.get(a, a) for a in ms) + " |")
        lines.append("|---|" + "--:|" * len(ms))

        def fmt_pair(v: list[float] | None) -> str:
            return f"{v[0]:.0f} / {v[1]:.0f}" if v else "-"

        rows_spec = [
            ("Failed / Empty final transcripts", lambda d: f"{d['failed_clips']} / {d['empty_final_clips']}"),
            ("First caption from speech onset p50 / p95 ms", lambda d: fmt_pair(d["first_caption_from_onset_p50_p95_ms"])),
            ("First caption from feed start p50 / p95 ms", lambda d: fmt_pair(d["first_caption_from_start_p50_p95_ms"])),
            ("Clips with no caption before stop key", lambda d: str(d["no_caption_before_stop"])),
            ("Caption update gap p50 / p95 ms", lambda d: fmt_pair(d["update_gap_p50_p95_ms"])),
            ("Stop key to final text p50 / p95 ms", lambda d: fmt_pair(d["final_ms_p50_p95"])),
            ("Paused (1 s) stop to final p50 / p95 ms", lambda d: fmt_pair(d["paused_final_ms_p50_p95"])),
            ("Preview cuts / consolidations", lambda d: f"{d['preview_cuts_total']} / {d['consolidations_total']}"),
            ("Live CPU ms / audio s", lambda d: f"{d['cpu_ms_per_audio_s']:.0f}"),
            ("Live final error %", lambda d: f"{d['live_error_pct']:.2f}"),
            ("Median / Max Private MiB", lambda d: f"{d['median_private_mb']:.0f} / {d['max_private_mb']:.0f}"),
            ("Max WS / Peak WS MiB", lambda d: f"{d['max_ws_mb']:.0f} / {d['max_peak_ws_mb']:.0f}"),
        ]
        for label, fn in rows_spec:
            lines.append(f"| {label} | " + " | ".join(fn(live_sum["per_model"][a]) for a in ms) + " |")
        lines.append("")

    add_offline_section("Track A: Multilingual (`en / zh / mixed`) -- SenseVoice CPU vs Fun-ASR Nano 2512 Q8", summary.get("track_multilingual_offline"))
    add_live_section("Track A Live Streaming (`en / zh / mixed`)", summary.get("track_multilingual_live"))

    add_offline_section("Track B: English-Only (`en`) -- SenseVoice CPU vs Fun-ASR Nano 2512 Q8 vs Parakeet Unified EN Q4_K_M", summary.get("track_english_offline"))
    add_live_section("Track B Live Streaming (`en`)", summary.get("track_english_live"))

    mem = summary.get("memory", {})
    if mem:
        lines.append(f"## Memory & Reload Lifecycle (median of fresh processes, clip `{summary.get('memory_clip', 'pause3s-en')}`)")
        lines.append("")
        key_steps = ["loaded", "decode0", "working set emptied", "first decode after emptying", "unloaded", "reloaded", "first decode after reload"]
        for a, mdata in mem.items():
            lines.append(f"### {names.get(a, a)} (n={mdata['runs']})")
            lines.append("")
            lines.append("| Step | Step ms | Private MiB | WS MiB | Peak WS MiB |")
            lines.append("|---|--:|--:|--:|--:|")
            for st in key_steps:
                if st in mdata["steps"]:
                    r = mdata["steps"][st]
                    lines.append(f"| {st} | {r['median_ms']:.1f} | {r['median_private_mb']:.1f} | {r['median_ws_mb']:.1f} | {r['median_peak_ws_mb']:.1f} |")
            lines.append("")

    dt = summary.get("default_threads_delta")
    if dt:
        lines.append("## Default App Thread Settings (`--threads auto`) vs Primary 4-Thread Run")
        lines.append("")
        lines.append("App defaults (`gguf_asr.rs::resolve_session_threads`): SenseVoice caps CPU threads at `4`; Fun-ASR Nano and Parakeet use `performance_core_count().clamp(1, 8)` (6 threads on Core Ultra 9 185H).")
        lines.append("")
        lines.append("| Model | Track | 4-thread RTF / p50 ms | Default-thread RTF / p50 ms | 4-thread CPU ms/s | Default-thread CPU ms/s | Error % (4T vs Default) | Median Private MiB (4T vs Default) |")
        lines.append("|---|---|--:|--:|--:|--:|--:|--:|")
        for row in dt:
            lines.append(
                f"| {names.get(row['alias'], row['alias'])} | `{row['track']}` | "
                f"{row['rtf_4t']:.4f} / {row['p50_ms_4t']:.0f} | {row['rtf_default']:.4f} / {row['p50_ms_default']:.0f} | "
                f"{row['cpu_4t']:.0f} | {row['cpu_default']:.0f} | "
                f"{row['err_4t']:.2f} vs {row['err_default']:.2f} | "
                f"{row['priv_4t']:.0f} vs {row['priv_default']:.0f} |"
            )
        lines.append("")

    ledger = summary.get("download_ledger")
    if ledger:
        lines.append("## Verified Model Assets & Network Budget Ledger")
        lines.append("")
        lines.append(
            f"- **Cumulative network bytes:** `{ledger['network_bytes_received']:,} / {ledger['budget_bytes']:,}` bytes "
            f"(headroom `{ledger['budget_bytes'] - ledger['network_bytes_received']:,}` bytes)"
        )
        lines.append("")
        lines.append("| Model ID | File | Size (bytes) | Network bytes | Source | Verified SHA-256 |")
        lines.append("|---|---|--:|--:|---|---|")
        for mid, info in ledger.get("verified_models", {}).items():
            lines.append(
                f"| `{mid}` | `{info['file']}` | {info['size_bytes']:,} | {info['network_bytes_received']:,} | "
                f"`{info['source_used']}` | `{info['sha256']}` |"
            )
        lines.append("")

    lines += [
        "## Unsupported Cases & Caveats",
        "",
        "- **Parakeet Unified EN on `zh` and `mixed` (`read-zh`, `talk-zh`, `talk-mixed`, `tech-mixed`):** Explicitly unsupported (`languages = [\"en\"]`; non-English audio produces empty output). Excluded from Track A and evaluated strictly on Track B (`en` only) and the shared English memory clip.",
        "- **GPU acceleration:** Not feasible with verified Alpha 2.1 Windows binaries (CPU-only `dynamic-backends`, no `ggml-vulkan.dll` / `ggml-cuda.dll`, no `VULKAN_SDK` / `CUDA_PATH`).",
        "- **Simulated streaming:** Live runs feed 200 ms WAV frames into `local_stream::worker_loop_with_stats`; real microphone/WASAPI capture, overlay paint, and keyboard paste latency are out of scope.",
        "- **Development fixtures only:** Measured on cached public/synthetic dev fixtures (`FLEURS` + `ASCEND` + synthetic `tech-*`); held-out accuracy evaluation remains with C.",
        "",
    ]

    return "\n".join(lines).rstrip() + "\n"


def compute_default_threads_delta(primary: dict[str, Any], default_eval: dict[str, Any]) -> list[dict[str, Any]]:
    rows: list[dict[str, Any]] = []
    checks = [
        ("funasr", "multilingual", "track_multilingual_offline"),
        ("parakeet", "english", "track_english_offline"),
    ]
    for alias, label, key in checks:
        t4 = primary.get(key)
        td = default_eval.get(key)
        if not t4 or not td or alias not in t4["speed"] or alias not in td["speed"]:
            continue
        rows.append({
            "alias": alias,
            "track": label,
            "rtf_4t": t4["speed"][alias]["rtf"],
            "rtf_default": td["speed"][alias]["rtf"],
            "p50_ms_4t": t4["speed"][alias]["ms_p50"],
            "p50_ms_default": td["speed"][alias]["ms_p50"],
            "cpu_4t": t4["speed"][alias]["cpu_ms_per_audio_s"],
            "cpu_default": td["speed"][alias]["cpu_ms_per_audio_s"],
            "err_4t": t4["overall"]["models"][alias]["error_pct"],
            "err_default": td["overall"]["models"][alias]["error_pct"],
            "priv_4t": t4["speed"][alias]["median_private_mb"],
            "priv_default": td["speed"][alias]["median_private_mb"],
        })
    return rows


def sanitize_ledger(models_dir: Path) -> dict[str, Any]:
    p = models_dir / ".wave3-download-ledger.json"
    if not p.is_file():
        return {}
    raw = json.loads(p.read_text("utf-8"))
    verified = {}
    for mid, info in raw.get("verified_models", {}).items():
        verified[mid] = {
            "file": info.get("file"),
            "size_bytes": info.get("size_bytes"),
            "sha256": info.get("sha256"),
            "source_used": info.get("source_used"),
            "network_bytes_received": int(raw.get("per_model_bytes_received", {}).get(mid, 0)),
        }
    return {
        "budget_bytes": int(raw.get("budget_bytes", 0)),
        "network_bytes_received": int(raw.get("network_bytes_received", 0)),
        "verified_models": verified,
    }


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Score Wave 3 Round 2 model comparison outputs")
    ap.add_argument("--work", type=Path, required=True)
    ap.add_argument("--fixtures", type=Path, default=None)
    ap.add_argument("--tag", default="out", help="Primary output subdirectory under --work")
    ap.add_argument("--default-threads-tag", default=None, help="Optional --threads auto output subdir under --work")
    ap.add_argument("--write", action="store_true", help="Write summary.json and REPORT.md into <work>/<tag>")
    ap.add_argument("--write-summary", type=Path, default=None, help="Optional path to write sanitized summary JSON")
    ap.add_argument("--write-report", type=Path, default=None, help="Optional path to write sanitized Markdown report")
    args = ap.parse_args(argv)

    catalog = load_catalog()
    names = {m["alias"]: f"{m['name']} {m['quant']}" for m in catalog["models"]}
    work = args.work.resolve()
    out_dir = work / args.tag
    fixtures = (args.fixtures or (work if (work / "meta.json").is_file() else Path(os.environ.get("TEMP", ".")) / "sst-asr-bench")).resolve()
    meta = json.loads((fixtures / "meta.json").read_text("utf-8"))
    prims = load_score_primitives(seed=1)

    summary = evaluate_out_dir(out_dir, meta, catalog, prims)
    ledger = sanitize_ledger(work / "models")
    if ledger:
        summary["download_ledger"] = ledger
    if args.default_threads_tag:
        dt_dir = work / args.default_threads_tag
        if dt_dir.is_dir():
            dt_eval = evaluate_out_dir(dt_dir, meta, catalog, prims)
            summary["default_threads_eval"] = {
                "threads": dt_eval.get("threads"),
                "contention": dt_eval.get("contention"),
                "track_multilingual_offline": dt_eval.get("track_multilingual_offline"),
                "track_english_offline": dt_eval.get("track_english_offline"),
                "memory": dt_eval.get("memory"),
            }
            summary["default_threads_delta"] = compute_default_threads_delta(summary, dt_eval)

    report = render_report(summary, names)
    print(report)
    if args.write:
        (out_dir / "summary.json").write_text(json.dumps(summary, indent=2, ensure_ascii=False) + "\n", "utf-8")
        (out_dir / "REPORT.md").write_text(report, "utf-8")
    if args.write_summary:
        args.write_summary.write_text(json.dumps(summary, indent=2, ensure_ascii=False) + "\n", "utf-8")
    if args.write_report:
        args.write_report.write_text(report, "utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
