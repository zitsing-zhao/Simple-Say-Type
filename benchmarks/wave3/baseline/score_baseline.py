"""Score a Wave 3 CPU SenseVoice run or perform a paired baseline-vs-candidate comparison.

Reuses token normalization and edit distance from benchmarks/asr/score.py when
whisper-normalizer, cn2an, zhconv, and numpy are available (e.g. via
`uv run --offline --with numpy,whisper-normalizer,cn2an,zhconv`), with a
deterministic stdlib fallback for lightweight unit checks.

Usage (single baseline report):
    uv run --offline --with numpy,whisper-normalizer,cn2an,zhconv python -I \
        benchmarks/wave3/baseline/score_baseline.py \
        --suite-meta "%TEMP%/sst-wave3-baseline/suite/suite_meta.json" \
        --run-dir "%TEMP%/sst-wave3-baseline/run-093a267" \
        --json-out benchmarks/wave3/baseline/summary.json \
        --md-out benchmarks/wave3/baseline/RESULTS.md

Usage (paired comparison on identical inputs):
    uv run --offline --with numpy,whisper-normalizer,cn2an,zhconv python -I \
        benchmarks/wave3/baseline/score_baseline.py \
        --suite-meta "%TEMP%/sst-wave3-baseline/suite/suite_meta.json" \
        --run-dir "%TEMP%/sst-wave3-baseline/run-093a267" \
        --candidate-dir "%TEMP%/sst-wave3-baseline/run-candidate" \
        --json-out "%TEMP%/sst-wave3-baseline/paired.json"
"""
from __future__ import annotations

import argparse
import ast
from collections import defaultdict
import difflib
import json
from pathlib import Path
import re
from statistics import median, quantiles
import unicodedata
from typing import Any

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[2]
ASR_SCORE_PY = REPO_ROOT / "benchmarks" / "asr" / "score.py"


def load_scoring_primitives() -> tuple[Any, Any, str]:
    """Load `tokens` and `dist` from benchmarks/asr/score.py if deps exist, else stdlib fallback."""
    try:
        import cn2an  # type: ignore
        import numpy as np  # type: ignore
        import zhconv  # type: ignore
        from whisper_normalizer.english import EnglishTextNormalizer  # type: ignore

        src = ASR_SCORE_PY.read_text("utf-8")
        tree = ast.parse(src, filename=str(ASR_SCORE_PY))
        selected = []
        for node in tree.body:
            if isinstance(node, ast.Assign):
                names = {t.id for t in node.targets if isinstance(t, ast.Name)}
                if names & {"FILLERS"}:
                    selected.append(node)
            elif isinstance(node, ast.FunctionDef) and node.name in {"tokens", "dist"}:
                selected.append(node)
        mod = ast.Module(body=selected, type_ignores=[])
        ast.fix_missing_locations(mod)
        ns: dict[str, Any] = {
            "re": re,
            "unicodedata": unicodedata,
            "cn2an": cn2an,
            "zhconv": zhconv,
            "english": EnglishTextNormalizer(),
        }
        exec(compile(mod, str(ASR_SCORE_PY), "exec"), ns)
        return ns["tokens"], ns["dist"], "asr_score_py"
    except Exception:
        fillers = set("嗯啊呃额哦噢欸诶唉哎") | {"um", "uh", "hmm", "mm", "eh", "ah", "oh", "er"}

        def fallback_tokens(s: str, lang: str, talk: bool) -> list[str]:
            s = unicodedata.normalize("NFKC", s).lower()
            if lang == "en":
                t = re.findall(r"[a-z0-9']+", s)
            else:
                t = re.findall(r"[a-z]+(?:'[a-z]+)?|[\u4e00-\u9fff]|\d", s)
            return [x for x in t if not (talk and x in fillers)]

        def fallback_dist(a: list[str], b: list[str]) -> int:
            p = list(range(len(b) + 1))
            for i, x in enumerate(a, 1):
                q = [i]
                for j, y in enumerate(b, 1):
                    q.append(min(p[j] + 1, q[-1] + 1, p[j - 1] + (x != y)))
                p = q
            return p[-1]

        return fallback_tokens, fallback_dist, "stdlib_fallback"


def p50_p95(values: list[float]) -> dict[str, Any]:
    if not values:
        return {"n": 0, "p50": None, "p95": None, "max": None}
    if len(values) == 1:
        v = round(float(values[0]), 1)
        return {"n": 1, "p50": v, "p95": v, "max": v}
    return {
        "n": len(values),
        "p50": round(float(median(values)), 1),
        "p95": round(float(quantiles(values, n=20, method="inclusive")[-1]), 1),
        "max": round(float(max(values)), 1),
    }


def lcp_len(a: str, b: str) -> int:
    n = min(len(a), len(b))
    i = 0
    while i < n and a[i] == b[i]:
        i += 1
    return i


def caption_instability(partials: list[list[Any]], final_text: str) -> dict[str, Any]:
    """Compute caption frequency and instability metrics for one live clip."""
    nonblank = [(float(t), str(s)) for t, s in partials if str(s).strip()]
    if not nonblank:
        return {
            "count": 0,
            "intervals_ms": [],
            "transitions": 0,
            "non_monotonic_transitions": 0,
            "retracted_chars": 0,
            "final_len": len(final_text.strip()),
            "final_diff_from_last_partial": bool(final_text.strip()),
        }
    intervals = [nonblank[i][0] - nonblank[i - 1][0] for i in range(1, len(nonblank))]
    non_mono = 0
    retracted = 0
    for i in range(1, len(nonblank)):
        prev = nonblank[i - 1][1].strip()
        curr = nonblank[i][1].strip()
        pref = lcp_len(prev, curr)
        if pref < len(prev):
            non_mono += 1
            retracted += len(prev) - pref
    last_text = nonblank[-1][1].strip()
    return {
        "count": len(nonblank),
        "intervals_ms": intervals,
        "transitions": max(0, len(nonblank) - 1),
        "non_monotonic_transitions": non_mono,
        "retracted_chars": retracted,
        "final_len": len(final_text.strip()),
        "final_diff_from_last_partial": final_text.strip() != last_text,
    }


def match_term_tiers(term: str, text: str) -> dict[str, bool]:
    squash = lambda t: re.sub(r"[^a-z0-9]", "", t.lower())
    word_pat = r"(?<![A-Za-z])" + re.escape(term) + r"(?![A-Za-z])"
    return {
        "squashed": squash(term) in squash(text),
        "word_ci": bool(re.search(word_pat, text, flags=re.IGNORECASE)),
        "exact_case_word": bool(re.search(word_pat, text)),
    }


def _load_jsonl(path: Path) -> list[dict]:
    return [json.loads(line) for line in path.read_text("utf-8").splitlines() if line.strip()]


def score_run(suite_meta: dict, run_dir: Path) -> dict[str, Any]:
    tokens_fn, dist_fn, scorer_backend = load_scoring_primitives()
    items = suite_meta["items"]
    item_by_id = {it["id"]: it for it in items}
    ids = [it["id"] for it in items]

    run_meta = json.loads((run_dir / "run_meta.json").read_text("utf-8")) if (run_dir / "run_meta.json").is_file() else {}
    live_rows = {r["id"]: r for r in _load_jsonl(run_dir / "live.jsonl")} if (run_dir / "live.jsonl").is_file() else {}
    off_rows = {r["id"]: r for r in _load_jsonl(run_dir / "offline.jsonl")} if (run_dir / "offline.jsonl").is_file() else {}
    sw_rows = {
        r["id"]: r
        for r in (_load_jsonl(run_dir / "stream_work_stats.jsonl") if (run_dir / "stream_work_stats.jsonl").is_file() else [])
        if "id" in r
    }
    mem_runs = [
        _load_jsonl(p) for p in sorted(run_dir.glob("memory-*.jsonl"))
    ]

    def clip_err(cid: str, text: str) -> tuple[int, int]:
        it = item_by_id[cid]
        ref_t = tokens_fn(it["ref"], it["lang"], it["talk"])
        hyp_t = tokens_fn(text, it["lang"], it["talk"])
        return dist_fn(ref_t, hyp_t), len(ref_t)

    def summarize_subset(cids: list[str]) -> dict[str, Any]:
        live_sub = [live_rows[cid] for cid in cids if cid in live_rows]
        off_sub = [off_rows[cid] for cid in cids if cid in off_rows]
        total_sec = sum(item_by_id[cid]["sec"] for cid in cids)
        out: dict[str, Any] = {
            "n": len(cids),
            "audio_sec": round(total_sec, 2),
        }

        if live_sub:
            first_feed = []
            first_onset = []
            missing_captions = 0
            all_intervals: list[float] = []
            total_partials = 0
            total_transitions = 0
            total_non_mono = 0
            total_retracted = 0
            total_final_chars = 0
            final_diff_count = 0
            live_errs = []
            nonempty_finals = 0
            exact_vs_off = 0
            compared_vs_off = 0

            for r in live_sub:
                cid = r["id"]
                it = item_by_id[cid]
                nonempty_finals += int(bool(r["text"].strip()))
                live_errs.append(clip_err(cid, r["text"]))
                if cid in off_rows:
                    compared_vs_off += 1
                    exact_vs_off += int(r["text"].strip() == off_rows[cid]["text"].strip())
                nonblank = [(float(t), str(s)) for t, s in r.get("partials", []) if str(s).strip()]
                if nonblank:
                    first_feed.append(nonblank[0][0])
                    first_onset.append(nonblank[0][0] - float(it["onset_ms"]))
                else:
                    missing_captions += 1
                inst = caption_instability(r.get("partials", []), r["text"])
                total_partials += inst["count"]
                all_intervals.extend(inst["intervals_ms"])
                total_transitions += inst["transitions"]
                total_non_mono += inst["non_monotonic_transitions"]
                total_retracted += inst["retracted_chars"]
                total_final_chars += inst["final_len"]
                final_diff_count += int(inst["final_diff_from_last_partial"])

            live_sec = sum(float(r["sec"]) for r in live_sub)
            live_cpu = sum(float(r["cpu_ms"]) for r in live_sub)
            err_num = sum(e for e, _ in live_errs)
            err_den = max(1, sum(n for _, n in live_errs))

            vol: dict[str, Any] = {}
            if "decoded_audio_sec" in live_sub[0]:
                dec_sec = sum(float(r["decoded_audio_sec"]) for r in live_sub)
                fin_sec = sum(float(r.get("finalized_audio_sec", 0.0)) for r in live_sub)
                dec_calls = sum(int(r.get("decode_calls", 0)) for r in live_sub)
                fin_calls = sum(int(r.get("finalize_calls", 0)) for r in live_sub)
                vol = {
                    "decode_attempted_calls": dec_calls,
                    "decode_attempted_audio_sec": round(dec_sec, 2),
                    "decode_audio_amplification_x": round(dec_sec / max(1e-6, live_sec), 2),
                    "finalize_calls_non_inference_sv": fin_calls,
                    "finalize_span_sec_non_inference_sv": round(fin_sec, 2),
                    "preview_cuts": sum(int(r.get("preview_cuts", 0)) for r in live_sub),
                    "consolidations": sum(int(r.get("consolidations", 0)) for r in live_sub),
                    "vad_ms_per_audio_sec": round(sum(float(r.get("vad_ms", 0.0)) for r in live_sub) / max(1e-6, live_sec), 2),
                }
                if "decode_ok_calls" in live_sub[0]:
                    ok_sec = sum(float(r.get("decode_ok_audio_sec", 0.0)) for r in live_sub)
                    err_sec = sum(float(r.get("decode_err_audio_sec", 0.0)) for r in live_sub)
                    vol["decode_ok_calls"] = sum(int(r.get("decode_ok_calls", 0)) for r in live_sub)
                    vol["decode_ok_audio_sec"] = round(ok_sec, 2)
                    vol["decode_ok_amplification_x"] = round(ok_sec / max(1e-6, live_sec), 2)
                    vol["decode_err_calls"] = sum(int(r.get("decode_err_calls", 0)) for r in live_sub)
                    vol["decode_err_audio_sec"] = round(err_sec, 2)

            out["live"] = {
                "n": len(live_sub),
                "nonempty_finals": nonempty_finals,
                "exact_finals_vs_offline": exact_vs_off if compared_vs_off else None,
                "compared_vs_offline": compared_vs_off,
                "error_pct": round(100.0 * err_num / err_den, 2),
                "ref_tokens": err_den,
                "cpu_ms_per_audio_sec": round(live_cpu / max(1e-6, live_sec), 1),
                "first_caption_from_feed_ms": p50_p95(first_feed),
                "first_caption_from_onset_ms": p50_p95(first_onset),
                "missing_captions": missing_captions,
                "finish_ms": p50_p95([float(r["final_ms"]) for r in live_sub]),
                "caption_frequency": {
                    "total_partials": total_partials,
                    "partials_per_audio_sec": round(total_partials / max(1e-6, live_sec), 3),
                    "inter_caption_interval_ms": p50_p95(all_intervals),
                },
                "caption_instability": {
                    "transitions": total_transitions,
                    "non_monotonic_transitions": total_non_mono,
                    "non_monotonic_rate_pct": round(100.0 * total_non_mono / max(1, total_transitions), 1),
                    "retracted_chars": total_retracted,
                    "retracted_chars_per_final_char": round(total_retracted / max(1, total_final_chars), 3),
                    "final_diff_from_last_partial_clips": final_diff_count,
                    "final_diff_from_last_partial_pct": round(100.0 * final_diff_count / len(live_sub), 1),
                },
                "memory_post_clip_mib": {
                    "private_median": round(float(median(r["private_mb"] for r in live_sub)), 1),
                    "private_max": round(float(max(r["private_mb"] for r in live_sub)), 1),
                    "ws_median": round(float(median(r["ws_mb"] for r in live_sub)), 1),
                    "ws_max": round(float(max(r["ws_mb"] for r in live_sub)), 1),
                    "peak_ws_max": round(float(max(r["peak_ws_mb"] for r in live_sub)), 1),
                },
                "decoded_audio_volume": vol,
                "stream_work_stats": (
                    {
                        "n": len([cid for cid in cids if cid in sw_rows]),
                        "input_samples": (in_s := sum(int(sw_rows[cid].get("input_samples", 0)) for cid in cids if cid in sw_rows)),
                        "decoded_samples": (dec_s := sum(int(sw_rows[cid].get("decoded_samples", 0)) for cid in cids if cid in sw_rows)),
                        "decoded_to_input_ratio": round(dec_s / max(1, in_s), 3),
                        "attempted_decodes": sum(int(sw_rows[cid].get("attempted_decodes", sw_rows[cid].get("decodes", 0))) for cid in cids if cid in sw_rows),
                        "attempted_samples": (att_s := sum(int(sw_rows[cid].get("attempted_samples", sw_rows[cid].get("decoded_samples", 0))) for cid in cids if cid in sw_rows)),
                        "attempted_to_input_ratio": round(att_s / max(1, in_s), 3),
                        "aborted_decodes": sum(int(sw_rows[cid].get("aborted_decodes", 0)) for cid in cids if cid in sw_rows),
                        "aborted_samples": sum(int(sw_rows[cid].get("aborted_samples", 0)) for cid in cids if cid in sw_rows),
                        "decodes": sum(int(sw_rows[cid].get("decodes", 0)) for cid in cids if cid in sw_rows),
                        "cache_hits": sum(int(sw_rows[cid].get("cache_hits", 0)) for cid in cids if cid in sw_rows),
                        "cuts": sum(int(sw_rows[cid].get("cuts", 0)) for cid in cids if cid in sw_rows),
                        "consolidations": sum(int(sw_rows[cid].get("consolidations", 0)) for cid in cids if cid in sw_rows),
                    }
                    if any(cid in sw_rows for cid in cids)
                    else None
                ),
            }

        if off_sub:
            off_sec = sum(float(r["sec"]) for r in off_sub)
            off_cpu = sum(float(r["cpu_ms"]) for r in off_sub)
            off_errs = [clip_err(r["id"], r["text"]) for r in off_sub]
            out["offline"] = {
                "n": len(off_sub),
                "error_pct": round(100.0 * sum(e for e, _ in off_errs) / max(1, sum(n for _, n in off_errs)), 2),
                "ref_tokens": sum(n for _, n in off_errs),
                "decode_ms": p50_p95([float(r["ms"]) for r in off_sub]),
                "cpu_ms_per_audio_sec": round(off_cpu / max(1e-6, off_sec), 1),
            }

        return out

    # Technical terms
    term_items = [
        (it["id"], it["bucket"], term)
        for it in items
        for term in it.get("phrases", "").split("|")
        if term
    ]
    tech_terms: dict[str, Any] = {"total_terms": len(term_items)}
    for mode_name, rows_map in (("live", live_rows), ("offline", off_rows)):
        if rows_map and term_items:
            tiers = {"squashed": 0, "word_ci": 0, "exact_case_word": 0}
            for cid, _, term in term_items:
                if cid in rows_map:
                    m = match_term_tiers(term, rows_map[cid]["text"])
                    for k, v in m.items():
                        tiers[k] += int(v)
            tech_terms[mode_name] = tiers

    # Memory trials
    mem_summary: dict[str, Any] = {}
    if mem_runs:
        steps = [r["step"] for r in mem_runs[0]]
        for step in steps:
            matched = [next((r for r in run if r["step"] == step), None) for run in mem_runs]
            matched = [r for r in matched if r is not None]
            if matched:
                mem_summary[step] = {
                    "runs": len(matched),
                    "ms_values": [round(float(r.get("ms", 0.0)), 1) for r in matched] if "ms" in matched[0] else None,
                    "ms_median": round(float(median(r.get("ms", 0.0) for r in matched)), 1) if "ms" in matched[0] else None,
                    "private_mb_median": round(float(median(r["private_mb"] for r in matched)), 1),
                    "ws_mb_median": round(float(median(r["ws_mb"] for r in matched)), 1),
                    "peak_ws_mb_median": round(float(median(r["peak_ws_mb"] for r in matched)), 1),
                }

    bucket_order = list(dict.fromkeys(it["bucket"] for it in items))
    by_bucket = {b: summarize_subset([it["id"] for it in items if it["bucket"] == b]) for b in bucket_order}
    by_stop = {
        sk: summarize_subset([it["id"] for it in items if it["stop_kind"] == sk])
        for sk in ("abrupt", "paused")
    }
    by_lang = {
        lg: summarize_subset([it["id"] for it in items if it["lang"] == lg])
        for lg in ("en", "zh", "mixed")
    }
    by_speech_pattern = {
        "long_paused": summarize_subset([it["id"] for it in items if it["bucket"] in ("long-30-60s-paused", "long-90-120s-paused")]),
        "long_continuous": summarize_subset([it["id"] for it in items if it["bucket"] in ("long-30-60s-continuous", "long-90-120s-continuous")]),
        "normal_paused": summarize_subset([it["id"] for it in items if it["bucket"] == "normal-paused"]),
        "short_normal_abrupt": summarize_subset([it["id"] for it in items if it["bucket"] in ("short-abrupt", "normal-abrupt", "tech-en", "tech-mixed")]),
    }

    return {
        "scorer_backend": scorer_backend,
        "run_meta": run_meta,
        "overall": summarize_subset(ids),
        "by_bucket": by_bucket,
        "by_speech_pattern": by_speech_pattern,
        "by_stop_kind": by_stop,
        "by_language": by_lang,
        "technical_terms": tech_terms,
        "memory_trials": mem_summary,
    }


def paired_compare(suite_meta: dict, base_dir: Path, cand_dir: Path) -> dict[str, Any]:
    """Paired comparison between baseline and candidate runs on identical inputs."""
    tokens_fn, dist_fn, backend = load_scoring_primitives()
    base_summary = score_run(suite_meta, base_dir)
    cand_summary = score_run(suite_meta, cand_dir)

    items = suite_meta["items"]
    item_by_id = {it["id"]: it for it in items}
    ids = [it["id"] for it in items]

    paired: dict[str, Any] = {
        "scorer_backend": backend,
        "baseline_commit": base_summary.get("run_meta", {}).get("build_manifest", {}).get("commit"),
        "candidate_commit": cand_summary.get("run_meta", {}).get("build_manifest", {}).get("commit"),
        "baseline_threads": base_summary.get("run_meta", {}).get("threads"),
        "candidate_threads": cand_summary.get("run_meta", {}).get("threads"),
        "same_suite_wav_bundle": (
            base_summary.get("run_meta", {}).get("suite_wav_bundle_sha256")
            == cand_summary.get("run_meta", {}).get("suite_wav_bundle_sha256")
        ),
        "modes": {},
    }

    for mode in ("live", "offline"):
        bp = base_dir / f"{mode}.jsonl"
        cp = cand_dir / f"{mode}.jsonl"
        if not (bp.is_file() and cp.is_file()):
            continue
        br = {r["id"]: r for r in _load_jsonl(bp)}
        cr = {r["id"]: r for r in _load_jsonl(cp)}
        common = [cid for cid in ids if cid in br and cid in cr]
        exact = sum(br[cid]["text"].strip() == cr[cid]["text"].strip() for cid in common)
        better = worse = same = 0
        e_base = e_cand = ref_tot = 0
        for cid in common:
            it = item_by_id[cid]
            ref_t = tokens_fn(it["ref"], it["lang"], it["talk"])
            eb = dist_fn(ref_t, tokens_fn(br[cid]["text"], it["lang"], it["talk"]))
            ec = dist_fn(ref_t, tokens_fn(cr[cid]["text"], it["lang"], it["talk"]))
            e_base += eb
            e_cand += ec
            ref_tot += len(ref_t)
            if ec < eb:
                better += 1
            elif ec > eb:
                worse += 1
            else:
                same += 1
        paired["modes"][mode] = {
            "n": len(common),
            "exact_final_matches": exact,
            "exact_final_match_pct": round(100.0 * exact / max(1, len(common)), 1),
            "baseline_error_pct": round(100.0 * e_base / max(1, ref_tot), 2),
            "candidate_error_pct": round(100.0 * e_cand / max(1, ref_tot), 2),
            "error_delta_pct": round(100.0 * (e_cand - e_base) / max(1, ref_tot), 2),
            "better_worse_same": [better, worse, same],
        }
        if mode == "live":
            bl = base_summary["overall"]["live"]
            cl = cand_summary["overall"]["live"]
            paired["modes"][mode]["cpu_ms_per_audio_sec_delta"] = round(
                cl["cpu_ms_per_audio_sec"] - bl["cpu_ms_per_audio_sec"], 1
            )
            paired["modes"][mode]["finish_p50_delta_ms"] = round(
                (cl["finish_ms"]["p50"] or 0) - (bl["finish_ms"]["p50"] or 0), 1
            )
            paired["modes"][mode]["finish_p95_delta_ms"] = round(
                (cl["finish_ms"]["p95"] or 0) - (bl["finish_ms"]["p95"] or 0), 1
            )
            paired["modes"][mode]["first_caption_p50_delta_ms"] = round(
                (cl["first_caption_from_onset_ms"]["p50"] or 0) - (bl["first_caption_from_onset_ms"]["p50"] or 0), 1
            )
            if bl.get("decoded_audio_volume") and cl.get("decoded_audio_volume"):
                paired["modes"][mode]["decode_audio_amplification_delta_x"] = round(
                    cl["decoded_audio_volume"]["decode_audio_amplification_x"]
                    - bl["decoded_audio_volume"]["decode_audio_amplification_x"], 2
                )
            if bl.get("stream_work_stats") and cl.get("stream_work_stats"):
                paired["modes"][mode]["decoded_to_input_ratio_baseline"] = bl["stream_work_stats"]["decoded_to_input_ratio"]
                paired["modes"][mode]["decoded_to_input_ratio_candidate"] = cl["stream_work_stats"]["decoded_to_input_ratio"]
                paired["modes"][mode]["decoded_to_input_ratio_delta"] = round(
                    cl["stream_work_stats"]["decoded_to_input_ratio"]
                    - bl["stream_work_stats"]["decoded_to_input_ratio"], 3
                )
            # Keep pause-rich vs continuous long speech separate in paired summary
            pat_cmp = {}
            for pat in ("long_paused", "long_continuous"):
                bp_l = base_summary.get("by_speech_pattern", {}).get(pat, {}).get("live")
                cp_l = cand_summary.get("by_speech_pattern", {}).get(pat, {}).get("live")
                if bp_l and cp_l:
                    entry = {
                        "n": bp_l["n"],
                        "cpu_ms_per_audio_sec_delta": round(cp_l["cpu_ms_per_audio_sec"] - bp_l["cpu_ms_per_audio_sec"], 1),
                        "error_delta_pct": round(cp_l["error_pct"] - bp_l["error_pct"], 2),
                    }
                    if bp_l.get("stream_work_stats") and cp_l.get("stream_work_stats"):
                        entry["decoded_to_input_ratio_baseline"] = bp_l["stream_work_stats"]["decoded_to_input_ratio"]
                        entry["decoded_to_input_ratio_candidate"] = cp_l["stream_work_stats"]["decoded_to_input_ratio"]
                        entry["decoded_to_input_ratio_delta"] = round(
                            cp_l["stream_work_stats"]["decoded_to_input_ratio"]
                            - bp_l["stream_work_stats"]["decoded_to_input_ratio"], 3
                        )
                    pat_cmp[pat] = entry
            if pat_cmp:
                paired["modes"][mode]["by_speech_pattern"] = pat_cmp

    return {
        "paired": paired,
        "baseline": base_summary,
        "candidate": cand_summary,
    }


def render_markdown(summary: dict[str, Any]) -> str:
    rm = summary.get("run_meta", {})
    bm = rm.get("build_manifest", {})
    host = rm.get("host", {})
    ov = summary["overall"]
    lv = ov.get("live", {})
    of = ov.get("offline", {})

    lines = [
        "# Wave 3 CPU SenseVoice Baseline (Commit `093a267`)",
        "",
        "Measured with an isolated release `sensevoice-runner` built directly from pinned commit "
        f"`{bm.get('commit', '093a267')[:7]}` (CPU-only, 4 threads, `language=auto`, SenseVoice Small Q8_0).",
        f"Scorer backend: `{summary['scorer_backend']}`.",
        "",
        "## 1. Host, Build Provenance, and Contamination Checks",
        "",
        f"- **Host**: `{host.get('platform')}`, `{host.get('logical_cpus')}` logical / `{host.get('physical_cpus')}` physical CPUs, `{host.get('ram_gib')}` GiB RAM, AC plugged=`{host.get('power_plugged')}`.",
        f"- **Runner SHA-256**: `{bm.get('binary_and_dll_sha256', {}).get('sensevoice-runner.exe', 'n/a')}` (CountingDecoder instrumented=`{bm.get('instrumented_counting_decoder')}`).",
        f"- **Engine DLL bundle SHA-256**: `{bm.get('dll_bundle_sha256', 'n/a')}`.",
        f"- **Suite audio bundle SHA-256**: `{rm.get('suite_wav_bundle_sha256', 'n/a')}` (`{rm.get('suite_total_clips')}` clips, `{rm.get('suite_total_audio_sec')}` s).",
        "",
        "| Trial | Wall s | Preflight CPU % | Mean other CPU % | p95 other CPU % | Max other CPU % | Samples >=20% | Contaminated |",
        "|---|--:|--:|--:|--:|--:|--:|---|",
    ]
    for t in rm.get("trials", []):
        name = f"{t['mode']}-{t['run_index']}" if "run_index" in t else t["mode"]
        lines.append(
            f"| `{name}` | {t['wall_sec']:.1f} | {t['preflight_cpu_pct']:.1f} | "
            f"{t['mean_other_cpu_pct']:.1f} | {t.get('p95_other_cpu_pct', 0.0):.1f} | "
            f"{t['max_other_cpu_pct']:.1f} | {t.get('samples_ge_20', 0)}/{t.get('samples', 0)} | {t['contaminated']} |"
        )

    lines += [
        "",
        "## 2. Frame Cadence and Scope (Runner vs App)",
        "",
        "| Dimension | Benchmark Runner (`sensevoice-runner`) | App Native Direct Capture (Windows WASAPI) | App Browser Route (`LocalProvider.ts`) |",
        "|---|---|---|---|",
        "| Input frame cadence | 200 ms (`3200` samples @ 16 kHz, real-time `sleep_until`) | 30 ms (`480` samples @ 16 kHz, `feed_native`) | 200 ms (`STREAM_FLUSH_MS = 200`, IPC `local_stream_feed`) |",
        "| Worker stream loop | Production `local_stream::worker_loop_with_stats` | Production `local_stream::worker_loop_with_stats` | Production `local_stream::worker_loop_with_stats` |",
        "| Stop / tail behavior | Immediate `request_finish` after final frame (clip carries 150 ms or 1200 ms tail) | Native capture shutdown + tail policy | Browser capture stop + tail policy |",
        "| Excluded from runner | Hotkey, WASAPI open/gap, IPC/WebView2, overlay paint, AI polish, paste/insert | Included in full app | Included in full app |",
        "",
        "Inside `local_stream.rs` (`093a267`): `MIN_NEW_AUDIO_IDLE=125 ms`, `MIN_NEW_AUDIO=250 ms`, `MIN_INTERVAL=300 ms` "
        "(rest = `max(300 ms, spent / 2)` after decode), `FIRST_PARTIAL_MIN_VOICED_MS=250 ms`, `STREAM_CHUNK_SEC=20 s`, "
        "`TENTATIVE_BUDGET=500 ms` (`SOFT_COMMIT_MIN_SEC=6 s`, `SOFT_COMMIT_MIN_PREFIX_SEC=3 s`).",
        "",
        "## 3. Overall Live vs Offline Summary",
        "",
        "| Metric | Live (real-time 200 ms frames) | Offline (whole-clip `finish()`) |",
        "|---|--:|--:|",
        f"| Clips / Audio s | {lv.get('n')} / {ov.get('audio_sec')} s | {of.get('n')} / {ov.get('audio_sec')} s |",
        f"| Non-empty finals | {lv.get('nonempty_finals')}/{lv.get('n')} | {of.get('n')}/{of.get('n')} |",
        f"| Exact finals (live == offline) | {lv.get('exact_finals_vs_offline')}/{lv.get('compared_vs_offline')} | baseline |",
        f"| Token error % (ref tokens={lv.get('ref_tokens')}) | {lv.get('error_pct')}% | {of.get('error_pct')}% |",
        f"| CPU ms per audio sec | {lv.get('cpu_ms_per_audio_sec')} | {of.get('cpu_ms_per_audio_sec')} |",
        f"| First caption from speech onset p50 / p95 ms | {lv.get('first_caption_from_onset_ms', {}).get('p50')} / {lv.get('first_caption_from_onset_ms', {}).get('p95')} | n/a |",
        f"| First caption from feed start p50 / p95 ms | {lv.get('first_caption_from_feed_ms', {}).get('p50')} / {lv.get('first_caption_from_feed_ms', {}).get('p95')} | n/a |",
        f"| Clips with no caption before stop | {lv.get('missing_captions')} | n/a |",
        f"| Finish (`final_ms`) p50 / p95 ms | {lv.get('finish_ms', {}).get('p50')} / {lv.get('finish_ms', {}).get('p95')} | {of.get('decode_ms', {}).get('p50')} / {of.get('decode_ms', {}).get('p95')} |",
        f"| Caption frequency (partials / audio s) | {lv.get('caption_frequency', {}).get('partials_per_audio_sec')} | n/a |",
        f"| Inter-caption interval p50 / p95 ms | {lv.get('caption_frequency', {}).get('inter_caption_interval_ms', {}).get('p50')} / {lv.get('caption_frequency', {}).get('inter_caption_interval_ms', {}).get('p95')} | n/a |",
        f"| Non-monotonic caption transitions | {lv.get('caption_instability', {}).get('non_monotonic_transitions')}/{lv.get('caption_instability', {}).get('transitions')} ({lv.get('caption_instability', {}).get('non_monotonic_rate_pct')}%) | n/a |",
        f"| Retracted chars / final char | {lv.get('caption_instability', {}).get('retracted_chars_per_final_char')} | n/a |",
        f"| Final differs from last partial | {lv.get('caption_instability', {}).get('final_diff_from_last_partial_clips')}/{lv.get('n')} ({lv.get('caption_instability', {}).get('final_diff_from_last_partial_pct')}%) | n/a |",
        f"| Post-clip memory (median / max private MiB) | {lv.get('memory_post_clip_mib', {}).get('private_median')} / {lv.get('memory_post_clip_mib', {}).get('private_max')} | n/a |",
        f"| Post-clip memory (median / max WS MiB) | {lv.get('memory_post_clip_mib', {}).get('ws_median')} / {lv.get('memory_post_clip_mib', {}).get('ws_max')} | n/a |",
    ]
    vol = lv.get("decoded_audio_volume", {})
    if vol:
        lines += [
            f"| Decode attempted audio volume / amplification | {vol['decode_attempted_audio_sec']} s ({vol['decode_audio_amplification_x']}x) | 1.0x (single pass) |",
            f"| Decode calls attempted (finalize calls non-inference SV) | {vol['decode_attempted_calls']} ({vol['finalize_calls_non_inference_sv']}) | n/a |",
            f"| Stream events (preview cuts / consolidations / VAD ms/s) | {vol['preview_cuts']} / {vol['consolidations']} / {vol['vad_ms_per_audio_sec']} | n/a |",
        ]
    sw = lv.get("stream_work_stats")
    if sw:
        lines += [
            f"| `[stream-work]` successful / attempted ratio | {sw['decoded_to_input_ratio']}x / {sw['attempted_to_input_ratio']}x | n/a |",
            f"| `[stream-work]` decodes (ok/att/aborted) / cache hits / cuts / consolidations | {sw['decodes']}/{sw['attempted_decodes']}/{sw['aborted_decodes']} / {sw['cache_hits']} / {sw['cuts']} / {sw['consolidations']} | n/a |",
        ]

    lines += [
        "",
        "## 4. Per-Bucket Breakdown (Live)",
        "",
        "Buckets `long-30-60s-*` and `long-90-120s-*` are **synthetic compositions** of existing local clips.",
        "",
        "| Bucket | n | Audio s | Err % (Live / Off) | Exact Finals | CPU ms/s | First Cap Onset p50/p95 ms | Finish p50/p95 ms | Partials/s | Non-Mono % | Audio Amp | Priv Med MiB |",
        "|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|",
    ]
    for b, row in summary["by_bucket"].items():
        bl = row.get("live", {})
        bo = row.get("offline", {})
        fc = bl.get("first_caption_from_onset_ms", {})
        fn = bl.get("finish_ms", {})
        bv = bl.get("decoded_audio_volume", {})
        lines.append(
            f"| `{b}` | {row['n']} | {row['audio_sec']:.1f} | "
            f"{bl.get('error_pct')}% / {bo.get('error_pct')}% | "
            f"{bl.get('exact_finals_vs_offline')}/{bl.get('compared_vs_offline')} | "
            f"{bl.get('cpu_ms_per_audio_sec')} | "
            f"{fc.get('p50')} / {fc.get('p95')} | "
            f"{fn.get('p50')} / {fn.get('p95')} | "
            f"{bl.get('caption_frequency', {}).get('partials_per_audio_sec')} | "
            f"{bl.get('caption_instability', {}).get('non_monotonic_rate_pct')}% | "
            f"{bv.get('decode_audio_amplification_x', 'n/a')}x | "
            f"{bl.get('memory_post_clip_mib', {}).get('private_median')} |"
        )

    lines += [
        "",
        "## 5. Stop-Kind and Language Slices (Live)",
        "",
        "| Slice | n | Audio s | Err % (Live / Off) | CPU ms/s | Finish p50 / p95 ms | Audio Amp |",
        "|---|--:|--:|--:|--:|--:|--:|",
    ]
    for label, group in [("stop:abrupt", summary["by_stop_kind"]["abrupt"]),
                         ("stop:paused", summary["by_stop_kind"]["paused"]),
                         ("lang:en", summary["by_language"]["en"]),
                         ("lang:zh", summary["by_language"]["zh"]),
                         ("lang:mixed", summary["by_language"]["mixed"])]:
        gl = group.get("live", {})
        go = group.get("offline", {})
        gf = gl.get("finish_ms", {})
        gv = gl.get("decoded_audio_volume", {})
        lines.append(
            f"| `{label}` | {group['n']} | {group['audio_sec']:.1f} | "
            f"{gl.get('error_pct')}% / {go.get('error_pct')}% | "
            f"{gl.get('cpu_ms_per_audio_sec')} | "
            f"{gf.get('p50')} / {gf.get('p95')} | "
            f"{gv.get('decode_audio_amplification_x', 'n/a')}x |"
        )

    tt = summary.get("technical_terms", {})
    if tt.get("total_terms"):
        lines += [
            "",
            f"## 6. Technical Terms ({tt['total_terms']} terms across 16 synthetic tech clips)",
            "",
            "| Mode | Squashed (`score.py`) | Word CI | Exact Case + Word |",
            "|---|--:|--:|--:|",
        ]
        for mode in ("live", "offline"):
            if mode in tt:
                d = tt[mode]
                lines.append(f"| `{mode}` | {d['squashed']}/{tt['total_terms']} | {d['word_ci']}/{tt['total_terms']} | {d['exact_case_word']}/{tt['total_terms']} |")

    mt = summary.get("memory_trials", {})
    if mt:
        lines += [
            "",
            "## 7. Memory Lifecycle (Median of 3 Fresh Processes on `tech-en/0`)",
            "",
            "| Step | Median ms | Individual ms | Median Private MiB | Median WS MiB | Median Peak WS MiB |",
            "|---|--:|---|--:|--:|--:|",
        ]
        for step in ("process start", "loaded", "decode0", "working set emptied",
                     "idle 5 s after emptying", "first decode after emptying",
                     "unloaded", "reloaded", "first decode after reload"):
            if step in mt:
                m = mt[step]
                ms_med = "n/a" if m["ms_median"] is None or step == "unloaded" else f"{m['ms_median']:.1f}"
                ms_vals = "n/a" if m["ms_values"] is None or step == "unloaded" else str(m["ms_values"])
                lines.append(
                    f"| `{step}` | {ms_med} | {ms_vals} | {m['private_mb_median']:.1f} | "
                    f"{m['ws_mb_median']:.1f} | {m['peak_ws_mb_median']:.1f} |"
                )

    return "\n".join(lines) + "\n"


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--suite-meta", type=Path, required=True)
    ap.add_argument("--run-dir", type=Path, required=True)
    ap.add_argument("--candidate-dir", type=Path, help="Optional candidate run directory for paired comparison")
    ap.add_argument("--json-out", type=Path)
    ap.add_argument("--md-out", type=Path)
    args = ap.parse_args()

    suite_meta = json.loads(args.suite_meta.read_text("utf-8"))
    if args.candidate_dir:
        res = paired_compare(suite_meta, args.run_dir.resolve(), args.candidate_dir.resolve())
        if args.json_out:
            args.json_out.parent.mkdir(parents=True, exist_ok=True)
            args.json_out.write_text(json.dumps(res, indent=2), "utf-8")
        print(json.dumps(res["paired"], indent=2))
    else:
        res = score_run(suite_meta, args.run_dir.resolve())
        if args.json_out:
            args.json_out.parent.mkdir(parents=True, exist_ok=True)
            args.json_out.write_text(json.dumps(res, indent=2), "utf-8")
        md = render_markdown(res)
        if args.md_out:
            args.md_out.parent.mkdir(parents=True, exist_ok=True)
            args.md_out.write_text(md, "utf-8")
        print(md)


if __name__ == "__main__":
    main()
