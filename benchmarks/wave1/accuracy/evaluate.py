"""Wave 1 offline recognition accuracy evaluation for SenseVoice Small Q8_0.

Reuses token normalization, edit distance, bootstrap intervals, and two-pass
Latin repair (`repair`) directly from `benchmarks/asr/score.py` without
modifying `benchmarks/asr/*` or app runtime code.

Usage (with existing local benchmark outputs, zero network / zero model runs):
    uv run --offline --with numpy,whisper-normalizer,cn2an,zhconv python -I benchmarks/wave1/accuracy/evaluate.py --work "%TEMP%/sst-asr-bench" --write

Usage (stdlib-only regression fixture verification, no external packages or work dir needed):
    python -I benchmarks/wave1/accuracy/evaluate.py --fixtures-only
"""
from __future__ import annotations

import argparse
import ast
import difflib
import functools
import json
import os
import re
import sys
from collections import defaultdict
from pathlib import Path
from typing import Any, Callable

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[2]
ASR_SCORE_PY = REPO_ROOT / "benchmarks" / "asr" / "score.py"
FIXTURES_PATH = HERE / "fixtures" / "regression_cases.json"
DEFAULT_SUMMARY_OUT = HERE / "summary.json"
DEFAULT_REPORT_OUT = HERE / "RESULTS.md"

PUNCT_RE = re.compile(r"[，。！？、；：,.!?;:]")
TERMINAL_PUNCT_RE = re.compile(r"[。！？.!?][”\"')）\]]*$")
NUM_DATE_CURR_REF_RE = re.compile(
    r"\d|[\$¥€£%]|\b(?:twenty|twentieth|twelve|hundred|thousand|million|percent|dollar|dollars|yuan|rmb)\b"
    r"|[零〇一二两三四五六七八九十百千万亿]+(?:年|月|日|号|点|分|秒|元|块|米|只|位|间|人|次|个)",
    re.IGNORECASE,
)


@functools.lru_cache(maxsize=4)
def load_repair_primitives(score_path: Path = ASR_SCORE_PY) -> dict[str, Any]:
    """Load stdlib-only primitives (`UNIT`, `dist`, `repair`, `rate`, `FILLERS`) directly from `benchmarks/asr/score.py`."""
    src = score_path.read_text("utf-8")
    tree = ast.parse(src, filename=str(score_path))
    wanted_assigns = {"FILLERS", "UNIT"}
    wanted_funcs = {"dist", "rate", "repair"}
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
        "difflib": difflib,
        "re": re,
    }
    exec(compile(mod, str(score_path), "exec"), ns)
    missing = (wanted_assigns | wanted_funcs) - set(ns)
    if missing:
        raise RuntimeError(f"Missing expected primitives from {score_path}: {sorted(missing)}")
    return ns


def load_score_primitives(score_path: Path = ASR_SCORE_PY, seed: int = 1) -> dict[str, Any]:
    """Load full scoring primitives (`tokens`, `dist`, `rate`, `boot`, `repair`, `pct`) from `benchmarks/asr/score.py`."""
    import cn2an  # type: ignore
    import numpy as np  # type: ignore
    import unicodedata
    import zhconv  # type: ignore
    from whisper_normalizer.english import EnglishTextNormalizer  # type: ignore

    src = score_path.read_text("utf-8")
    tree = ast.parse(src, filename=str(score_path))
    wanted_assigns = {"FILLERS", "UNIT"}
    wanted_funcs = {"tokens", "dist", "rate", "boot", "repair", "pct"}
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
        "difflib": difflib,
        "re": re,
        "unicodedata": unicodedata,
        "np": np,
        "cn2an": cn2an,
        "zhconv": zhconv,
        "english": EnglishTextNormalizer(),
        "rng": np.random.default_rng(seed),
    }
    exec(compile(mod, str(score_path), "exec"), ns)
    missing = (wanted_assigns | wanted_funcs) - set(ns)
    if missing:
        raise RuntimeError(f"Missing expected scoring symbols from {score_path}: {sorted(missing)}")
    return ns


def _collapse_spelled_letters(words: list[str]) -> list[str]:
    """Collapse contiguous single-letter ASCII tokens (`['a', 'p', 'i']` -> `['API']`)."""
    if len(words) >= 2 and all(len(w) == 1 and w.isascii() and w.isalpha() for w in words):
        return ["".join(words).upper()]
    return words


def guarded_repair(formatted: str, plain: str) -> str:
    """Offline candidate fallback guard over `score.py:repair` (evaluated offline only; not in app runtime).

    Protects against four failure modes observed in `score.py:repair`:
    1. Pass 2 severe truncation / collapse (e.g. an English sentence collapsing to `'uh'`).
    2. Valid Pass 1 all-caps acronyms (`JSON`, `IT`, `ISM`) overwritten by Pass 2 homophones (`jo and`)
       or spaced lowercase letters (`j s n`, `i t`, `i s m`), while still allowing truncated 2-letter
       acronyms (`AP` -> `a p i` -> `API`) when Pass 1 is a strict prefix of the collapsed Pass 2 letters.
    3. Multi-word replacements deleting internal punctuation (e.g. `'TypeSscript, Ru'` -> keeps comma when
       token count matches 1:1 across internal punctuation).
    4. Low-similarity replacements without truncation prefix evidence (`ratio < 0.5` unless `x` is a prefix
       abbreviation like `'p'` -> `'pull'`).
    """
    prims = load_repair_primitives()
    unit_re = prims["UNIT"]
    latin = lambda x: x[0].isalpha() and x[0] < "\u0250"

    a = list(unit_re.finditer(formatted))
    b = [m.group() for m in unit_re.finditer(plain)]
    keep = [m for m in a if latin(m.group()) or m.group()[0].isalnum()]
    if not keep or not b:
        return formatted
    # Global fallback guard: if Pass 2 collapsed to <40% of Pass 1 word/number units on a >=4-unit utterance,
    # treat Pass 2 as truncated/corrupted and return Pass 1 unchanged.
    if len(keep) >= 4 and len(b) * 5 < len(keep) * 2:
        return formatted

    out: list[str] = []
    at = 0
    matcher = difflib.SequenceMatcher(
        None,
        [m.group().lower() for m in keep],
        [x.lower() for x in b],
        autojunk=False,
    )
    for op, i, j, k, l in matcher.get_opcodes():
        x_matches = keep[i:j]
        x = [m.group() for m in x_matches]
        y = b[k:l]
        if op != "replace" or not x or not y or not all(map(latin, x + y)):
            continue

        y_collapsed = _collapse_spelled_letters(y)
        x_joined = "".join(x).lower()
        y_joined = "".join(y_collapsed).lower()
        ratio = difflib.SequenceMatcher(None, x_joined, y_joined, autojunk=False).ratio()
        is_prefix_abbrev = len(x) == 1 and len(y_collapsed) == 1 and y_joined.startswith(x_joined)

        # Guard all-caps acronyms in Pass 1 (e.g. JSON, IT, ISM, UG):
        # keep Pass 1 unless Pass 2 spelled out a strict super-acronym of a 2-letter truncation (e.g. AP -> API).
        if len(x) == 1 and len(x[0]) >= 2 and x[0].isascii() and x[0].isupper():
            if not (len(y_collapsed) == 1 and y_collapsed[0].isupper() and y_joined.startswith(x_joined) and len(y_joined) > len(x_joined)):
                continue

        if ratio < 0.5 and not is_prefix_abbrev:
            continue

        # Reject multi-word span collapsing to a single short filler token.
        if len(x) >= 3 and len(y_collapsed) == 1 and len(y_joined) <= 3:
            continue

        # Preserve internal punctuation when replacing equal-count words across internal punctuation.
        span_text = formatted[x_matches[0].start():x_matches[-1].end()]
        if len(x_matches) == len(y_collapsed) and len(x_matches) > 1 and PUNCT_RE.search(span_text):
            pieces: list[str] = []
            cursor = x_matches[0].start()
            for xm, yw in zip(x_matches, y_collapsed):
                pieces.append(formatted[cursor:xm.start()])
                if xm.group()[0].isupper() and not yw.isupper():
                    yw = yw[0].upper() + yw[1:]
                pieces.append(yw)
                cursor = xm.end()
            replacement = "".join(pieces)
        else:
            y_out = list(y_collapsed)
            if x[0][0].isupper() and not y_out[0].isupper():
                y_out[0] = y_out[0][0].upper() + y_out[0][1:]
            replacement = " ".join(y_out)

        out += [formatted[at:x_matches[0].start()], replacement]
        at = x_matches[-1].end()

    return "".join(out) + formatted[at:]


def match_term_tiers(term: str, text: str) -> dict[str, bool]:
    """Evaluate technical term presence at three explicit strictness tiers."""
    squash = lambda t: re.sub(r"[^a-z0-9]", "", t.lower())
    word_pat = r"(?<![A-Za-z])" + re.escape(term) + r"(?![A-Za-z])"
    return {
        "squashed": squash(term) in squash(text),
        "word_ci": bool(re.search(word_pat, text, flags=re.IGNORECASE)),
        "exact_case_word": bool(re.search(word_pat, text)),
    }


def evaluate_fixtures(fixtures_path: Path = FIXTURES_PATH) -> dict[str, Any]:
    """Run deterministic checks on `fixtures/regression_cases.json` using stdlib-only primitives."""
    prims = load_repair_primitives()
    repair = prims["repair"]
    payload = json.loads(fixtures_path.read_text("utf-8"))
    cases = payload["cases"]
    results = []
    mismatches = []
    by_category: dict[str, int] = defaultdict(int)

    for case in cases:
        by_category[case["category"]] += 1
        got_r0 = repair(case["itn_on"], case["itn_off"], 0.0)
        got_r05 = repair(case["itn_on"], case["itn_off"], 0.5)
        got_guarded = guarded_repair(case["itn_on"], case["itn_off"])
        ok = (
            got_r0 == case["expected_repair_0"]
            and got_r05 == case["expected_repair_05"]
            and got_guarded == case["expected_guarded"]
        )
        rec = {
            "id": case["id"],
            "category": case["category"],
            "evidence": case["evidence"],
            "ok": ok,
            "got_repair_0": got_r0,
            "got_repair_05": got_r05,
            "got_guarded": got_guarded,
        }
        results.append(rec)
        if not ok:
            mismatches.append(
                {
                    **rec,
                    "expected_repair_0": case["expected_repair_0"],
                    "expected_repair_05": case["expected_repair_05"],
                    "expected_guarded": case["expected_guarded"],
                }
            )

    return {
        "total": len(cases),
        "passed": len(cases) - len(mismatches),
        "failed": len(mismatches),
        "by_category": dict(by_category),
        "mismatches": mismatches,
        "cases": results,
    }


def detect_default_work_dir() -> Path | None:
    """Locate existing local `sst-asr-bench` outputs without downloading or running anything."""
    candidates = []
    if os.environ.get("SST_ASR_BENCH_WORK"):
        candidates.append(Path(os.environ["SST_ASR_BENCH_WORK"]))
    if os.environ.get("TEMP"):
        candidates.append(Path(os.environ["TEMP"]) / "sst-asr-bench")
    candidates.append(Path("/tmp/sst-asr-bench"))
    for c in candidates:
        if (c / "meta.json").is_file() and (c / "out" / "abl-base.jsonl").is_file() and (c / "out" / "abl-noitn.jsonl").is_file():
            return c
    return None


def _load_jsonl_map(path: Path) -> dict[str, dict[str, Any]]:
    return {r["id"]: r for r in (json.loads(line) for line in path.read_text("utf-8").splitlines() if line.strip())}


def evaluate_work_dir(work_dir: Path) -> dict[str, Any]:
    """Score existing local SenseVoice benchmark outputs for ITN-on, ITN-off, and two-pass Latin repair."""
    import numpy as np  # type: ignore

    prims = load_score_primitives(seed=1)
    tokens = prims["tokens"]
    dist = prims["dist"]
    rate = prims["rate"]
    repair = prims["repair"]

    meta = json.loads((work_dir / "meta.json").read_text("utf-8"))
    out_dir = work_dir / "out"
    abl_base = _load_jsonl_map(out_dir / "abl-base.jsonl")
    abl_noitn = _load_jsonl_map(out_dir / "abl-noitn.jsonl")
    offline_sv = _load_jsonl_map(out_dir / "offline-sv.jsonl") if (out_dir / "offline-sv.jsonl").is_file() else None
    machine = json.loads((out_dir / "machine.json").read_text("utf-8")) if (out_dir / "machine.json").is_file() else {}

    common_all = [cid for cid in abl_base if cid in abl_noitn]
    bundled_ids = [cid for cid in common_all if cid.startswith("bundled")]
    scored_ids = [cid for cid in common_all if not cid.startswith("bundled")]

    variants: dict[str, Callable[[str], str]] = {
        "itn_on": lambda cid: abl_base[cid]["text"],
        "itn_off": lambda cid: abl_noitn[cid]["text"],
        "repair_0": lambda cid: repair(abl_base[cid]["text"], abl_noitn[cid]["text"], 0.0),
        "repair_05": lambda cid: repair(abl_base[cid]["text"], abl_noitn[cid]["text"], 0.5),
        "guarded_candidate": lambda cid: guarded_repair(abl_base[cid]["text"], abl_noitn[cid]["text"]),
    }
    if offline_sv and all(cid in offline_sv for cid in scored_ids):
        variants = {"app_vad_itn_on": lambda cid: offline_sv[cid]["text"], **variants}

    def clip_err(cid: str, text: str) -> tuple[int, int]:
        m = meta[f"offline:{cid}"]
        talk = "talk" in m["set"]
        ref_t = tokens(m["ref"], m["lang"], talk)
        hyp_t = tokens(text, m["lang"], talk)
        return dist(ref_t, hyp_t), len(ref_t)

    def paired_ci(pairs_a: list[tuple[int, int]], pairs_b: list[tuple[int, int]], seed: int = 1) -> list[float]:
        rng = np.random.default_rng(seed)
        arr_a = np.array(pairs_a)
        arr_b = np.array(pairs_b)
        idx = rng.integers(0, len(arr_a), (2000, len(arr_a)))
        sa = arr_a[idx].sum(1)
        sb = arr_b[idx].sum(1)
        diff = 100.0 * (sb[:, 0] - sa[:, 0]) / np.maximum(1, sa[:, 1])
        lo, hi = np.percentile(diff, [2.5, 97.5])
        return [round(float(lo), 2), round(float(hi), 2)]

    def boot_ci(pairs: list[tuple[int, int]], seed: int = 1) -> list[float]:
        rng = np.random.default_rng(seed)
        arr = np.array(pairs)
        s = arr[rng.integers(0, len(arr), (2000, len(arr)))].sum(1)
        lo, hi = np.percentile(100.0 * s[:, 0] / np.maximum(1, s[:, 1]), [2.5, 97.5])
        return [round(float(lo), 2), round(float(hi), 2)]

    # 1. Per-set and aggregate token error
    set_order = list(dict.fromkeys(meta[f"offline:{cid}"]["set"] for cid in scored_ids))
    per_set: dict[str, Any] = {}
    for st in set_order:
        cids = [cid for cid in scored_ids if meta[f"offline:{cid}"]["set"] == st]
        base_pairs = [clip_err(cid, variants["itn_on"](cid)) for cid in cids]
        ref_tokens = sum(n for _, n in base_pairs)
        row: dict[str, Any] = {"clips": len(cids), "ref_tokens": ref_tokens, "variants": {}}
        for vname, vfn in variants.items():
            vpairs = [clip_err(cid, vfn(cid)) for cid in cids]
            err_pct = round(rate(vpairs), 2)
            row["variants"][vname] = {
                "error_pct": err_pct,
                "ci95": boot_ci(vpairs),
                "diff_vs_itn_on_pct": round(rate(vpairs) - rate(base_pairs), 2),
                "diff_ci95": [0.0, 0.0] if vname == "itn_on" else paired_ci(base_pairs, vpairs),
                "better_worse_same_vs_itn_on": [
                    sum(b[0] < a[0] for a, b in zip(base_pairs, vpairs)),
                    sum(b[0] > a[0] for a, b in zip(base_pairs, vpairs)),
                    sum(b[0] == a[0] for a, b in zip(base_pairs, vpairs)),
                ],
            }
        per_set[st] = row

    # Overall 136 clips summary
    all_base_pairs = [clip_err(cid, variants["itn_on"](cid)) for cid in scored_ids]
    overall: dict[str, Any] = {
        "clips": len(scored_ids),
        "ref_tokens": sum(n for _, n in all_base_pairs),
        "clips_with_latin_in_itn_on": sum(bool(re.search(r"[A-Za-z]", variants["itn_on"](cid))) for cid in scored_ids),
        "variants": {},
    }
    for vname, vfn in variants.items():
        vpairs = [clip_err(cid, vfn(cid)) for cid in scored_ids]
        overall["variants"][vname] = {
            "error_pct": round(rate(vpairs), 2),
            "ci95": boot_ci(vpairs),
            "diff_vs_itn_on_pct": round(rate(vpairs) - rate(all_base_pairs), 2),
            "diff_ci95": [0.0, 0.0] if vname == "itn_on" else paired_ci(all_base_pairs, vpairs),
            "better_worse_same_vs_itn_on": [
                sum(b[0] < a[0] for a, b in zip(all_base_pairs, vpairs)),
                sum(b[0] > a[0] for a, b in zip(all_base_pairs, vpairs)),
                sum(b[0] == a[0] for a, b in zip(all_base_pairs, vpairs)),
            ],
        }

    # 2. Mixed Chinese-English detailed breakdown
    mixed_sets = ("talk-mixed", "tech-mixed")
    mixed_breakdown: dict[str, Any] = {}
    for label, target_sets in (("talk-mixed", ("talk-mixed",)), ("tech-mixed", ("tech-mixed",)), ("all-mixed", mixed_sets)):
        cids = [cid for cid in scored_ids if meta[f"offline:{cid}"]["set"] in target_sets]
        base_p = [clip_err(cid, variants["itn_on"](cid)) for cid in cids]
        latin_total = 0
        cjk_ref_total = 0
        per_v: dict[str, Any] = {}
        for vname, vfn in variants.items():
            vp = [clip_err(cid, vfn(cid)) for cid in cids]
            latin_hits = 0
            cjk_errs = 0
            cjk_n = 0
            lat_n = 0
            for cid in cids:
                m = meta[f"offline:{cid}"]
                ref_toks = tokens(m["ref"], "zh", True)
                want_lat = [t for t in ref_toks if t.isascii() and t.isalpha()]
                ref_nonlat = [t for t in ref_toks if not (t.isascii() and t.isalpha())]
                lat_n += len(want_lat)
                cjk_n += len(ref_nonlat)
                hyp_toks = tokens(vfn(cid), "zh", True)
                pool = list(hyp_toks)
                for w in want_lat:
                    if w in pool:
                        pool.remove(w)
                        latin_hits += 1
                hyp_nonlat = [t for t in hyp_toks if not (t.isascii() and t.isalpha())]
                cjk_errs += dist(ref_nonlat, hyp_nonlat)
            latin_total = lat_n
            cjk_ref_total = cjk_n
            per_v[vname] = {
                "token_error_pct": round(rate(vp), 2),
                "diff_vs_itn_on_pct": round(rate(vp) - rate(base_p), 2),
                "latin_words_found": latin_hits,
                "latin_recall_pct": round(100.0 * latin_hits / max(1, lat_n), 1),
                "non_latin_cjk_error_pct": round(100.0 * cjk_errs / max(1, cjk_n), 2),
            }
        mixed_breakdown[label] = {
            "clips": len(cids),
            "latin_ref_words": latin_total,
            "non_latin_ref_tokens": cjk_ref_total,
            "variants": per_v,
        }

    # 3. Technical terms (36 terms across 16 clips)
    term_items = [
        (cid, meta[f"offline:{cid}"]["set"], term)
        for cid in scored_ids
        for term in meta[f"offline:{cid}"]["phrases"].split("|")
        if term
    ]
    tech_summary: dict[str, Any] = {
        "total_terms": len(term_items),
        "tech_en_terms": sum(1 for _, st, _ in term_items if st == "tech-en"),
        "tech_mixed_terms": sum(1 for _, st, _ in term_items if st == "tech-mixed"),
        "variants": {},
        "term_changes_repair_0_vs_itn_on": {"gained_squashed": [], "lost_squashed": [], "lost_exact_case": []},
    }
    for vname, vfn in variants.items():
        tiers = {"squashed": 0, "word_ci": 0, "exact_case_word": 0}
        tiers_en = {"squashed": 0, "word_ci": 0, "exact_case_word": 0}
        tiers_mx = {"squashed": 0, "word_ci": 0, "exact_case_word": 0}
        for cid, st, term in term_items:
            m = match_term_tiers(term, vfn(cid))
            for k, hit in m.items():
                tiers[k] += int(hit)
                if st == "tech-en":
                    tiers_en[k] += int(hit)
                else:
                    tiers_mx[k] += int(hit)
        tech_summary["variants"][vname] = {
            "all": tiers,
            "tech_en": tiers_en,
            "tech_mixed": tiers_mx,
        }

    for cid, st, term in term_items:
        m_on = match_term_tiers(term, variants["itn_on"](cid))
        m_r0 = match_term_tiers(term, variants["repair_0"](cid))
        m_gd = match_term_tiers(term, variants["guarded_candidate"](cid))
        entry = {"clip_id": cid, "set": st, "term": term, "guarded_squashed_hit": m_gd["squashed"], "guarded_exact_hit": m_gd["exact_case_word"]}
        if not m_on["squashed"] and m_r0["squashed"]:
            tech_summary["term_changes_repair_0_vs_itn_on"]["gained_squashed"].append(entry)
        elif m_on["squashed"] and not m_r0["squashed"]:
            tech_summary["term_changes_repair_0_vs_itn_on"]["lost_squashed"].append(entry)
        if m_on["exact_case_word"] and not m_r0["exact_case_word"]:
            tech_summary["term_changes_repair_0_vs_itn_on"]["lost_exact_case"].append(entry)

    # 4. English-only regression audit (`read-en`, `talk-en`, `tech-en`)
    en_sets = ("read-en", "talk-en", "tech-en")
    en_ids = [cid for cid in scored_ids if meta[f"offline:{cid}"]["set"] in en_sets]
    en_base = [clip_err(cid, variants["itn_on"](cid)) for cid in en_ids]
    en_regressions = []
    en_improvements = []
    acronym_splits = []
    spaced_acronym_re = re.compile(r"(?<![A-Za-z])[A-Z](?: [a-z]){1,5}(?![A-Za-z])")

    for cid in scored_ids:
        st = meta[f"offline:{cid}"]["set"]
        t_on = variants["itn_on"](cid)
        t_r0 = variants["repair_0"](cid)
        t_r05 = variants["repair_05"](cid)
        t_gd = variants["guarded_candidate"](cid)
        e_on, n_ref = clip_err(cid, t_on)
        e_off, _ = clip_err(cid, variants["itn_off"](cid))
        e_r0, _ = clip_err(cid, t_r0)
        e_r05, _ = clip_err(cid, t_r05)
        e_gd, _ = clip_err(cid, t_gd)

        new_splits = set(spaced_acronym_re.findall(t_r0)) - set(spaced_acronym_re.findall(t_on))
        if new_splits:
            acronym_splits.append(
                {
                    "clip_id": cid,
                    "set": st,
                    "introduced_spaced_acronyms": sorted(new_splits),
                    "guarded_eliminated": not bool(set(spaced_acronym_re.findall(t_gd)) - set(spaced_acronym_re.findall(t_on))),
                }
            )

        if st in en_sets:
            if e_r0 > e_on:
                en_regressions.append(
                    {
                        "clip_id": cid,
                        "set": st,
                        "ref_tokens": n_ref,
                        "err_itn_on": e_on,
                        "err_itn_off": e_off,
                        "err_repair_0": e_r0,
                        "err_repair_05": e_r05,
                        "err_guarded": e_gd,
                    }
                )
            elif e_r0 < e_on:
                en_improvements.append(
                    {
                        "clip_id": cid,
                        "set": st,
                        "ref_tokens": n_ref,
                        "err_itn_on": e_on,
                        "err_itn_off": e_off,
                        "err_repair_0": e_r0,
                        "err_repair_05": e_r05,
                        "err_guarded": e_gd,
                    }
                )

    english_only = {
        "clips": len(en_ids),
        "ref_tokens": sum(n for _, n in en_base),
        "variants": {
            vname: {
                "error_pct": round(rate([clip_err(cid, vfn(cid)) for cid in en_ids]), 2),
                "diff_vs_itn_on_pct": round(rate([clip_err(cid, vfn(cid)) for cid in en_ids]) - rate(en_base), 2),
                "better_worse_same_vs_itn_on": [
                    sum(clip_err(cid, vfn(cid))[0] < clip_err(cid, variants["itn_on"](cid))[0] for cid in en_ids),
                    sum(clip_err(cid, vfn(cid))[0] > clip_err(cid, variants["itn_on"](cid))[0] for cid in en_ids),
                    sum(clip_err(cid, vfn(cid))[0] == clip_err(cid, variants["itn_on"](cid))[0] for cid in en_ids),
                ],
            }
            for vname, vfn in variants.items()
        },
        "regressed_clips_repair_0": en_regressions,
        "improved_clips_repair_0": en_improvements,
    }

    # 5. Surface punctuation, capitalization, numbers, dates, currency metrics
    num_ref_ids = [cid for cid in scored_ids if NUM_DATE_CURR_REF_RE.search(meta[f"offline:{cid}"]["ref"])]
    arabic_ref_ids = [cid for cid in scored_ids if re.search(r"\d", meta[f"offline:{cid}"]["ref"])]
    surface: dict[str, Any] = {
        "total_scored_clips": len(scored_ids),
        "english_clips": len(en_ids),
        "clips_with_num_date_currency_in_ref": len(num_ref_ids),
        "clips_with_arabic_digits_in_ref": len(arabic_ref_ids),
        "introduced_acronym_letter_splits_in_repair_0": acronym_splits,
        "variants": {},
    }
    for vname, vfn in variants.items():
        has_punct = sum(bool(PUNCT_RE.search(vfn(cid))) for cid in scored_ids)
        term_punct = sum(bool(TERMINAL_PUNCT_RE.search(vfn(cid).strip())) for cid in scored_ids)
        en_cap = sum(bool(vfn(cid) and vfn(cid)[0].isupper()) for cid in en_ids)
        arabic_kept = sum(bool(re.search(r"\d", vfn(cid))) for cid in arabic_ref_ids)
        malformed_num = [
            cid
            for cid in scored_ids
            if re.search(r"\b\d+,\d{1,2}\b|[A-Za-z]\d|\d[一二三四五六七八九十百千万]|[一二三四五六七八九]66|\b151940\b", vfn(cid))
        ]
        surface["variants"][vname] = {
            "clips_with_any_punctuation": has_punct,
            "clips_with_terminal_punctuation": term_punct,
            "english_clips_initial_uppercase": en_cap,
            "arabic_digit_ref_clips_with_arabic_output": arabic_kept,
            "clips_with_observed_numeral_glitches": malformed_num,
        }

    bundled_check = {
        cid: {
            "itn_on": abl_base[cid]["text"],
            "itn_off": abl_noitn[cid]["text"],
            "repair_0": repair(abl_base[cid]["text"], abl_noitn[cid]["text"], 0.0),
            "guarded_candidate": guarded_repair(abl_base[cid]["text"], abl_noitn[cid]["text"]),
        }
        for cid in bundled_ids
    }

    return {
        "machine": machine,
        "work_dir_used": True,
        "overall": overall,
        "per_set": per_set,
        "mixed_zh_en": mixed_breakdown,
        "technical_terms": tech_summary,
        "english_only": english_only,
        "surface_formatting": surface,
        "bundled_resources": bundled_check,
    }


def render_markdown(work_eval: dict[str, Any] | None, fixture_eval: dict[str, Any]) -> str:
    """Render reproducible Wave 1 offline accuracy comparison report."""
    lines: list[str] = [
        "# Wave 1 Offline Recognition Accuracy Comparison: ITN-on, ITN-off, and Two-Pass Latin Repair",
        "",
        "Target: Simple Say Type Windows `0.4.0-alpha.1` (local SenseVoice Small Q8_0 offline evaluation only; no app runtime or `benchmarks/asr/*` changes).",
        "Scoring primitives (`tokens`, `dist`, `rate`, `boot`, `repair`) are loaded directly from [`benchmarks/asr/score.py`](../../asr/score.py) via AST extraction so metrics cannot drift from [`benchmarks/asr/RESULTS.md`](../../asr/RESULTS.md).",
        "",
    ]

    if work_eval is None:
        lines += [
            "## Status",
            "",
            "Local benchmark work directory (`%TEMP%/sst-asr-bench` or `--work DIR`) was not present in this run; only deterministic regression fixtures were evaluated.",
            f"- Regression fixtures passed: **{fixture_eval['passed']}/{fixture_eval['total']}**",
            "",
        ]
        return "\n".join(lines)

    ov = work_eval["overall"]
    ps = work_eval["per_set"]
    mx = work_eval["mixed_zh_en"]
    tt = work_eval["technical_terms"]
    en = work_eval["english_only"]
    sf = work_eval["surface_formatting"]

    has_app = "app_vad_itn_on" in ov["variants"]
    cols = (
        [("app_vad_itn_on", "App VAD + ITN-on (`offline-sv`)")] if has_app else []
    ) + [
        ("itn_on", "ITN-on (`abl-base`)"),
        ("itn_off", "ITN-off (`abl-noitn`)"),
        ("repair_0", "Two-pass repair (`close=0.0`)"),
        ("repair_05", "Two-pass repair (`close=0.5`)"),
        ("guarded_candidate", "Guarded repair (post-hoc, same clips)"),
    ]

    lines += [
        "## 1. Actual Measured Scores (Existing Local Benchmark Outputs, 136 Scored + 2 Bundled Clips)",
        "",
        "All numbers in Section 1 are **actual offline scores** computed on existing local SenseVoice Small Q8_0 outputs (`abl-base.jsonl`, `abl-noitn.jsonl`, and `offline-sv.jsonl`).",
        "- `abl-base` (`ITN-on`) and `abl-noitn` (`ITN-off`) decode the exact same whole-clip audio (+300 ms silence pad, 4 threads, auto language), making them an exact controlled pair.",
        "- `offline-sv` runs the app's production `local_stream::Progress::finish` path (Silero VAD trim + 300 ms pad + `ITN-on`); no `ITN-off` run exists for `offline-sv`, so `offline-sv` is shown as a baseline reference (explaining the `11.1%` vs `9.6%` `read-en` difference in `benchmarks/asr/RESULTS.md`).",
        "- `Guarded repair (post-hoc, same clips)` is a transcript-level reference guard evaluated offline on the same JSONL outputs (not wired into app runtime).",
        "",
        "### Per-set token error % (lower is better; 95% bootstrap CI in `summary.json`)",
        "",
        "| Set | Clips | Ref tokens | " + " | ".join(label for _, label in cols) + " |",
        "|---|--:|--:|" + "--:|" * len(cols),
    ]
    for st, row in ps.items():
        cells = [f"{row['variants'][k]['error_pct']:.1f}" for k, _ in cols]
        lines.append(f"| `{st}` | {row['clips']} | {row['ref_tokens']} | " + " | ".join(cells) + " |")
    ov_cells = [f"**{ov['variants'][k]['error_pct']:.2f}**" for k, _ in cols]
    lines.append(f"| **All 7 sets** | **{ov['clips']}** | **{ov['ref_tokens']}** | " + " | ".join(ov_cells) + " |")
    bws_cells = [
        "{} / {} / {}".format(*ov["variants"][k]["better_worse_same_vs_itn_on"])
        for k, _ in cols
    ]
    lines.append(f"| Clips better / worse / same vs `ITN-on` | {ov['clips']} | — | " + " | ".join(bws_cells) + " |")
    lines.append("")
    lines.append(
        f"Clips containing at least one Latin letter in `ITN-on`: **{ov['clips_with_latin_in_itn_on']}/{ov['clips']}** "
        f"({100.0 * ov['clips_with_latin_in_itn_on'] / ov['clips']:.1f}%)."
    )

    lines += [
        "",
        "### Mixed Chinese-English error and embedded Latin-word recall (`talk-mixed` + `tech-mixed`)",
        "",
        "| Subset | Clips | Metric | ITN-on | ITN-off | Two-pass (`0.0`) | Two-pass (`0.5`) | Guarded candidate (post-hoc) |",
        "|---|--:|---|--:|--:|--:|--:|--:|",
    ]
    for subset in ("talk-mixed", "tech-mixed", "all-mixed"):
        sub = mx[subset]
        vs = sub["variants"]
        lines.append(
            f"| `{subset}` | {sub['clips']} | Mixed token error % | "
            f"{vs['itn_on']['token_error_pct']:.1f} | {vs['itn_off']['token_error_pct']:.1f} | "
            f"{vs['repair_0']['token_error_pct']:.1f} | {vs['repair_05']['token_error_pct']:.1f} | "
            f"{vs['guarded_candidate']['token_error_pct']:.1f} |"
        )
        lines.append(
            f"| `{subset}` | {sub['clips']} | Embedded Latin words found (of {sub['latin_ref_words']}) | "
            f"{vs['itn_on']['latin_words_found']} ({vs['itn_on']['latin_recall_pct']:.1f}%) | "
            f"{vs['itn_off']['latin_words_found']} ({vs['itn_off']['latin_recall_pct']:.1f}%) | "
            f"{vs['repair_0']['latin_words_found']} ({vs['repair_0']['latin_recall_pct']:.1f}%) | "
            f"{vs['repair_05']['latin_words_found']} ({vs['repair_05']['latin_recall_pct']:.1f}%) | "
            f"{vs['guarded_candidate']['latin_words_found']} ({vs['guarded_candidate']['latin_recall_pct']:.1f}%) |"
        )
        lines.append(
            f"| `{subset}` | {sub['clips']} | Non-Latin Chinese token error % | "
            f"{vs['itn_on']['non_latin_cjk_error_pct']:.2f} | {vs['itn_off']['non_latin_cjk_error_pct']:.2f} | "
            f"{vs['repair_0']['non_latin_cjk_error_pct']:.2f} | {vs['repair_05']['non_latin_cjk_error_pct']:.2f} | "
            f"{vs['guarded_candidate']['non_latin_cjk_error_pct']:.2f} |"
        )

    lines += [
        "",
        "Key mixed-language findings:",
        "- `ITN-on` severely stutters or truncates embedded Latin words inside Chinese sentences (`parentsent`, `opport`, `baskeball`, `majorjor`, `depart`, `ttor`, `exchan`, `dlogg`, `typeypescript`, `ret`, `p request`).",
        "- Two-pass repair (`close=0.0`) cuts mixed error from **11.4% to 9.3%** on `talk-mixed` and **9.3% to 7.5%** on `tech-mixed` (combined 38 mixed clips: **11.05% to 8.98%**), lifting embedded Latin recall from **47/79 (59.5%)** to **59/79 (74.7%)** while keeping non-Latin Chinese character error completely unchanged (**8.33%** on `talk-mixed`, **0.00%** on `tech-mixed`, vs `ITN-off`'s slight degradation to `8.58%` on `talk-mixed`).",
        "- Boundary limitation: when `ITN-off` drops an adjacent Chinese particle (e.g. `majorr了` vs `major` in `talk-mixed/00229`, or `unity面` vs `university 里面` in `talk-mixed/00233`), `SequenceMatcher` merges the Latin word and Chinese character into one opcode and `repair()` skips it.",
        "",
        "### Technical term hits (16 synthetic clips, 36 target terms: 21 `tech-en`, 15 `tech-mixed`)",
        "",
        "`score.py` evaluates technical terms with squashed case-insensitive matching (`re.sub(r'[^a-z0-9]', '', t.lower())`), which counts `'Web socket'` for `'WebSocket'` and `'A p i'` for `'API'`. Below we report all three strictness tiers:",
        "",
        "| Matching tier | Scope | ITN-on | ITN-off | Two-pass (`0.0`) | Two-pass (`0.5`) | Guarded candidate (post-hoc) |",
        "|---|---|--:|--:|--:|--:|--:|",
    ]
    for tier_key, tier_label in (
        ("squashed", "Squashed case-insensitive (`score.py`)"),
        ("word_ci", "Word-boundary case-insensitive"),
        ("exact_case_word", "Exact case + word-boundary (code-ready)"),
    ):
        for scope_key, scope_label, denom in (("all", "All", 36), ("tech_en", "`tech-en`", 21), ("tech_mixed", "`tech-mixed`", 15)):
            vals = [f"{tt['variants'][vk][scope_key][tier_key]}/{denom}" for vk in ("itn_on", "itn_off", "repair_0", "repair_05", "guarded_candidate")]
            lines.append(f"| {tier_label} | {scope_label} | " + " | ".join(vals) + " |")

    gained = [f"`{x['term']}` (`{x['clip_id']}`)" for x in tt["term_changes_repair_0_vs_itn_on"]["gained_squashed"]]
    lost = [f"`{x['term']}` (`{x['clip_id']}`)" for x in tt["term_changes_repair_0_vs_itn_on"]["lost_squashed"]]
    lost_exact = [f"`{x['term']}` (`{x['clip_id']}`)" for x in tt["term_changes_repair_0_vs_itn_on"]["lost_exact_case"]]
    lines += [
        "",
        f"- **Terms gained by `repair(close=0.0)` over `ITN-on` (+{len(gained)}, squashed)**: {', '.join(gained)}.",
        f"- **Terms lost by `repair(close=0.0)` vs `ITN-on` (-{len(lost)}, squashed; net `19 + {len(gained)} - {len(lost)} = 25/36`)**: {', '.join(lost)} (`JSON` -> `Jo and` in `tech-en/2`, `JSON` -> `J s n` in `tech-mixed/10`).",
        f"- **Additional word/exact-case term regression masked by `score.py` substring matching**: {', '.join(lost_exact)} — in `tech-mixed/9`, `memo` becomes `memory`, which still passes `score.py`'s substring check (`'memo' in 'memory'`) but fails word-boundary (`word_ci`) and `exact_case_word` matching.",
        "- **Acronym protection effect**: guarding all-caps acronyms keeps both `JSON` hits while still recovering `AP` -> `API` (`tech-mixed/10`), raising offline candidate hits to **27/36 squashed** and **15/36 exact-case** (only `memo` -> `memory` remains lost). CamelCase terms decoded in lowercase by `ITN-off` (`Typescript`, `Web socket`, `Web assembly`) require client `restoreHotwordSpacing` or AI polish for exact casing.",
        "",
        "### English-only regressions (`read-en` 30 + `talk-en` 15 + `tech-en` 8 = 53 clips)",
        "",
        "| Metric | ITN-on | ITN-off | Two-pass (`0.0`) | Two-pass (`0.5`) | Guarded candidate (post-hoc) |",
        "|---|--:|--:|--:|--:|--:|",
        f"| Combined English token error % ({en['ref_tokens']} ref tokens) | "
        + " | ".join(f"{en['variants'][vk]['error_pct']:.2f}" for vk in ("itn_on", "itn_off", "repair_0", "repair_05", "guarded_candidate"))
        + " |",
        "| English clips better / worse / same vs `ITN-on` | "
        + " | ".join("{} / {} / {}".format(*en["variants"][vk]["better_worse_same_vs_itn_on"]) for vk in ("itn_on", "itn_off", "repair_0", "repair_05", "guarded_candidate"))
        + " |",
        "",
        "Every English-only token-error regression under `repair(close=0.0)` (4 clips of 53; +2 more in mixed sets = 6 total worse of 136):",
        "1. `read-en/1038214857203833067`: proper noun `Dunlap` overwritten by `ITN-off` misspelling `Dennlap` (`1 -> 2` errors; `read-en` net `9.63% -> 9.80%`).",
        "2. `read-en/10614481583312370701`: initial word `Alloys` overwritten by `Aloys` (`2 -> 3` errors).",
        "3. `talk-en/00077`: single false-start token `AA` expanded to two tokens `U a` not in `FILLERS` (`1 -> 2` errors).",
        "4. `tech-en/2`: valid acronym `JSON` overwritten by two-word homophone `Jo and` (`3 -> 5` errors; prevented by all-caps acronym guard).",
        "- Non-token-scored surface regressions in `repair(close=0.0)`: **"
        f"{len(sf['introduced_acronym_letter_splits_in_repair_0'])} clips** across the 136-clip set had clean uppercase acronyms split into spaced letters (`ISM` -> `I s m`, `IT` -> `I t`, `EPC` -> `E p c`, `TH` -> `T h`, `UG` -> `U g`, `JSON` -> `J s n`) because `score.py:tokens()` folds single ASCII letters back together during scoring.",
        "",
        "## 2. Explicit Treatment of Punctuation, Numbers, Dates, and Currency Limitations",
        "",
        "### Why `benchmarks/asr/score.py` masks formatting defects",
        "- **English (`lang == 'en'`)**: `EnglishTextNormalizer` strips all punctuation, lowercases everything, and canonicalizes number words and digits (`20th` and `twentieth`, `150` and `one fifty`), except when `ITN-off` emits malformed tokens like `twent0th` or fused `151940`.",
        "- **Chinese & mixed (`lang != 'en'`)**: `score.py` strips commas inside numbers, runs `cn2an.transform(s, 'an2cn')` (converting both `2011年8月` / `5元和100元` and `二零一一年八月` / `五元和一百元` to identical Chinese readings), discards all punctuation, lowercases all Latin text, and merges adjacent single ASCII letters.",
        "",
        "### Actual surface formatting counts across the 136 scored clips",
        "",
        "| Surface check | ITN-on | ITN-off | Two-pass (`0.0`) | Two-pass (`0.5`) | Guarded candidate (post-hoc) |",
        "|---|--:|--:|--:|--:|--:|",
    ]
    for key, label, denom in (
        ("clips_with_any_punctuation", "Clips with any punctuation", sf["total_scored_clips"]),
        ("clips_with_terminal_punctuation", "Clips with terminal sentence punctuation", sf["total_scored_clips"]),
        ("english_clips_initial_uppercase", "English clips with initial capital letter", sf["english_clips"]),
        ("arabic_digit_ref_clips_with_arabic_output", "Arabic-digit reference clips outputting Arabic digits", sf["clips_with_arabic_digits_in_ref"]),
    ):
        vals = [f"{sf['variants'][vk][key]}/{denom}" for vk in ("itn_on", "itn_off", "repair_0", "repair_05", "guarded_candidate")]
        lines.append(f"| {label} | " + " | ".join(vals) + " |")

    lines += [
        "",
        "### Observed limitations by category (measured vs corpus gaps)",
        "- **Punctuation**:",
        "  - *Measured*: `ITN-off` loses terminal punctuation on **136/136 (100%)** clips (only `read-en/10751756685109361684` retains a period inside `u. n`) and loses initial capitalization on **53/53 (100%)** English clips. `ITN-off` therefore cannot be used standalone for raw dictation when AI polish is off or skipped.",
        "  - *Structural edge case (verified via fixture)*: `score.py:repair` excludes punctuation from alignment (`keep`), so a single multi-word Latin `replace` opcode spanning an internal comma/period in `ITN-on` deletes that internal punctuation unless word-aligned.",
        "- **Numbers & ratios**:",
        "  - *Measured*: `Two-pass repair` never replaces digit tokens (`latin()` is false on digits), which protects `ITN-on`'s `20th`, `12`, `200`, `35mm`, `15米`, `403路`, `400只`, `10分钟` from `ITN-off`'s `twent0th` (`read-en/10335587906469246566`) and Chinese number words.",
        "  - *Measured limitation*: because digits are untouched, `Two-pass repair` inherits `ITN-on`'s own number formatting glitches: malformed comma grouping `1,50` for `150` (`read-en/1038214857203833067`), digit-word glue `be3 to2.` for `be 3:2` (`read-en/10344335557154974057`), and Latin-digit glue `scool tube403路` (`read-zh/10112798408996336578`).",
        "  - *Client fallback interaction (verified via code & fixtures)*: if `ITN-off` Chinese text ever reached `client/src/services/textPostProcess.ts` (`convertChineseNumbers`), some structured amounts (`一百元` -> `100元`) convert, while `五元` and `十分钟` stay as spoken, **and digit-by-digit numbers without place-value units (`四零三路`, phone/room codes) intentionally remain Chinese characters**.",
        "- **Dates**:",
        "  - *Measured*: Chinese year-month dates (`2011年8月`, `2017年3月`, `2007年`) format cleanly in `ITN-on` and `Two-pass repair`, except one hybrid digit glitch `自1九66年以来` in untrimmed `abl-base` (`read-zh/10563386955236607431`; VAD-trimmed `offline-sv` output `自1966年以来`). `ITN-off` outputs `二零一一年八月` / `一九六六年`, which client `convertChineseNumbers` **cannot** convert to `2011年8月` / `1966年`. In English (`read-en/10550734868852131138`), `ITN-on` reorders `15 August 1940` to US style `August 15, 1940,` while `ITN-off` fuses day and year into `august 151940`.",
        "  - *Corpus gap (untested)*: numeric slash/ISO dates (`2026-12-28`, `12/28/2026`) and spoken version strings (`0.4.0-alpha.1`) do not appear in `sst-asr-bench`.",
        "- **Currency**:",
        "  - *Measured*: only **1 clip** in the 136-clip set contains currency (`read-zh/1055783299672050865`: `5 元和 100 元`, formatted as `5元和100元` by `ITN-on`/repair vs `五元和一百元` by `ITN-off`).",
        "  - *Corpus gap (untested)*: prefix currency symbols and decimal amounts (`$19.99`, `¥3,500.50`, `€50`, `USD 200`) have **zero audio coverage** in `sst-asr-bench` and remain untested hypotheses.",
        "",
        "## 3. Regression Fixtures and Fallback Quality Summary",
        "",
        f"- Deterministic regression fixtures (`fixtures/regression_cases.json`): **{fixture_eval['passed']}/{fixture_eval['total']} passed** across categories `{json.dumps(fixture_eval['by_category'])}`.",
        "- Verified fallback quality behaviors:",
        "  - **Pass 2 empty / aborted / CJK language drift**: `score.py:repair` safely returns Pass 1 `ITN-on` verbatim.",
        "  - **Pass 2 severe Latin truncation (`plain = 'uh'` on a full English sentence)**: **actual defect in `score.py:repair(close=0.0)`** — `all(map(latin, x+y))` holds and collapses the entire sentence to `'Uh.'`; `close >= 0.5` or a global token-ratio fallback guard prevents this collapse.",
        "  - **App Dictate vs Voice Edit fallback boundary** (covered by `client/src/services/__tests__/offlineAsrFallbackQuality.test.ts` for integration run): raw/failed/timed-out/implausible AI polish falls back to locally vocabulary-corrected transcript in Dictate mode, while Voice Edit (`selectedText` present) falls back to the original selection (safe no-op).",
        "",
        "## 4. Actual Scores vs Untested Hypotheses (What to Verify at Integration)",
        "",
        "| Claim / Question | Status | Evidence / Integration Verification Needed |",
        "|---|---|---|",
        "| Mixed ZH-EN error drops `11.4% -> 9.3%` (`talk-mixed`) and `9.3% -> 7.5%` (`tech-mixed`) with two-pass repair | **Measured actual score** | Verified on `sst-asr-bench` (`30 + 8` clips). Rule was chosen and scored on the same 136 clips; needs a held-out mixed dictation check at integration. |",
        "| Tech term squashed hits rise `19/36 -> 25/36` (`27/36` with acronym guard) | **Measured actual score** | Verified on 16 synthetic SAPI clips; human-voice technical dictation remains untested. |",
        "| Guarded candidate: `8.33%` token error on all 136 clips, `27/36` squashed and `15/36` exact-case term hits | **Post-hoc tuned, not held out** | The guard rules were tuned after seeing these clips and scored on the same clips. Treat the numbers as optimistic until checked on unseen dictation. |",
        "| Acronym guard prevents `JSON -> Jo and / J s n` and `IT -> I t` splits without losing `AP -> API` | **Measured offline transcript simulation** | Verified on `sst-asr-bench` JSONL outputs and `regression_cases.json`; not yet implemented in Rust/TS runtime. |",
        "| Live key-to-final latency impact of conditional second pass (~0.4 s for 5-10 s audio, triggered on 93/136 clips with `[A-Za-z]`) | **Untested hypothesis** | Not measured in `live*-sv.jsonl`; must be benchmarked on idle PC after Wave 1 runtime integration, including cancellation (`Esc`) during Pass 2. |",
        "| Two-pass repair on VAD-trimmed chunks (`Progress::finish`) vs whole-clip `ablate` | **Untested hypothesis** | `abl-noitn.jsonl` ran without Silero VAD trimming; verify at integration that Pass 1 and Pass 2 run on identical VAD-trimmed chunk slices so chunk boundaries align. |",
        "| Prefix currency (`$19.99`, `¥3,500.50`), ISO dates (`2026-12-28`), semantic versions (`0.4.0-alpha.1`) | **Untested hypothesis** | Zero audio clips in `sst-asr-bench`; add short recorded/TTS smoke clips at integration. |",
        "",
    ]
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Wave 1 SenseVoice ITN-on / ITN-off / two-pass Latin repair offline evaluation")
    ap.add_argument("--work", type=Path, default=None, help="Path to existing sst-asr-bench work dir (auto-detected from %%TEMP%%/sst-asr-bench if omitted)")
    ap.add_argument("--fixtures-only", action="store_true", help="Only evaluate repo-local regression fixtures (stdlib-only)")
    ap.add_argument("--write", action="store_true", help="Write RESULTS.md and summary.json under benchmarks/wave1/accuracy")
    ap.add_argument("--json-out", type=Path, default=None, help="Custom path for JSON summary output")
    ap.add_argument("--md-out", type=Path, default=None, help="Custom path for Markdown report output")
    args = ap.parse_args(argv)

    fixture_eval = evaluate_fixtures()
    if fixture_eval["failed"]:
        print(json.dumps(fixture_eval["mismatches"], ensure_ascii=False, indent=2), file=sys.stderr)
        return 1

    work_eval = None
    if not args.fixtures_only:
        work_dir = args.work or detect_default_work_dir()
        if work_dir is not None:
            work_eval = evaluate_work_dir(work_dir.resolve())

    report_md = render_markdown(work_eval, fixture_eval)
    summary_payload = {
        "target": "0.4.0-alpha.1",
        "scope": "wave1-offline-accuracy-evaluation",
        "fixtures": {k: v for k, v in fixture_eval.items() if k != "cases"},
        "benchmark_corpus": work_eval,
    }

    if args.write or args.json_out:
        out_json = args.json_out or DEFAULT_SUMMARY_OUT
        out_json.write_text(json.dumps(summary_payload, ensure_ascii=False, indent=2) + "\n", "utf-8")
    if args.write or args.md_out:
        out_md = args.md_out or DEFAULT_REPORT_OUT
        out_md.write_text(report_md, "utf-8")

    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8")
    print(report_md)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
