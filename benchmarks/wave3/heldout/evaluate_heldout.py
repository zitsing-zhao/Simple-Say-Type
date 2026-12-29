"""Verify and evaluate the frozen Wave 3 disjoint held-out suite.

Supports single-run scoring and paired baseline-vs-candidate evaluation on
identical frozen inputs without leaking raw held-out prompts or transcripts
into committed artifacts.

Usage (verify freeze integrity & disjointness):
    python -I benchmarks/wave3/heldout/evaluate_heldout.py verify \
        --vault-dir "%TEMP%/sst-wave3-heldout" \
        --assets "%TEMP%/sst-asr-bench"

Usage (run isolated runner on frozen held-out):
    python -I benchmarks/wave3/heldout/evaluate_heldout.py run \
        --vault-dir "%TEMP%/sst-wave3-heldout" \
        --assets "%TEMP%/sst-asr-bench" \
        --runner-dir "%TEMP%/sst-wave3-builds/093a267" \
        --out-dir "%TEMP%/sst-wave3-heldout/runs/093a267" \
        --mode offline

Usage (paired comparison on frozen held-out):
    uv run --offline --with numpy,whisper-normalizer,cn2an,zhconv python -I \
        benchmarks/wave3/heldout/evaluate_heldout.py compare \
        --vault-dir "%TEMP%/sst-wave3-heldout" \
        --baseline-run "%TEMP%/sst-wave3-heldout/runs/093a267" \
        --candidate-run "%TEMP%/sst-wave3-heldout/runs/candidate" \
        --mode offline
"""
from __future__ import annotations

import argparse
from collections import defaultdict
from hashlib import sha256
import json
from pathlib import Path
import re
import sys
from typing import Any

HERE = Path(__file__).resolve().parent
BASELINE_DIR = HERE.parent / "baseline"
FREEZE_MANIFEST = HERE / "freeze_manifest.json"

sys.path.insert(0, str(BASELINE_DIR))
from score_baseline import load_scoring_primitives, match_term_tiers, p50_p95  # noqa: E402

TERMINAL_PUNCT_RE = re.compile(r"[。！？.!?][”\"')）\]]*$")
CURRENCY_SYM_RE = re.compile(r"[$¥€£]|美元|人民币|欧元|元")


def ref_hash(text: str) -> str:
    return sha256(text.strip().encode("utf-8")).hexdigest()


def verify_vault(vault_dir: Path, freeze_path: Path = FREEZE_MANIFEST, assets_dir: Path | None = None) -> dict[str, Any]:
    """Verify every WAV and reference in vault_dir matches freeze_manifest.json and is disjoint from tuning."""
    freeze = json.loads(freeze_path.read_text("utf-8"))
    vault_meta_path = vault_dir / "vault_meta.json"
    if not vault_meta_path.is_file():
        raise RuntimeError(f"Missing private vault metadata: {vault_meta_path}")
    vault = json.loads(vault_meta_path.read_text("utf-8"))
    vault_items = {it["id"]: it for it in vault["items"]}

    if len(vault_items) != len(freeze["items"]):
        raise RuntimeError(f"Item count mismatch: vault={len(vault_items)} freeze={len(freeze['items'])}")

    wav_hashes = []
    ref_hashes = []
    for f_it in freeze["items"]:
        cid = f_it["id"]
        if cid not in vault_items:
            raise RuntimeError(f"Missing held-out item: {cid}")
        v_it = vault_items[cid]
        wav_path = vault_dir / v_it["wav_rel"]
        if not wav_path.is_file():
            raise RuntimeError(f"Missing WAV for {cid}: {wav_path}")
        actual_wav_h = sha256(wav_path.read_bytes()).hexdigest()
        actual_ref_h = ref_hash(v_it["ref"])
        if actual_wav_h != f_it["wav_sha256"]:
            raise RuntimeError(f"WAV hash mismatch for {cid}")
        if actual_ref_h != f_it["ref_sha256"]:
            raise RuntimeError(f"Reference hash mismatch for {cid}")
        wav_hashes.append(actual_wav_h)
        ref_hashes.append(actual_ref_h)

    if sha256("".join(wav_hashes).encode("utf-8")).hexdigest() != freeze["wav_bundle_sha256"]:
        raise RuntimeError("wav_bundle_sha256 mismatch")
    if sha256("".join(ref_hashes).encode("utf-8")).hexdigest() != freeze["ref_bundle_sha256"]:
        raise RuntimeError("ref_bundle_sha256 mismatch")

    overlap_count = None
    if assets_dir is not None and (assets_dir / "meta.json").is_file():
        tuning_meta = json.loads((assets_dir / "meta.json").read_text("utf-8"))
        tuning_refs = {
            ref_hash(v["ref"])
            for k, v in tuning_meta.items()
            if k.startswith("offline:") and v.get("ref", "").strip()
        }
        tuning_stems = {
            k.split("/", 1)[1]
            for k in tuning_meta
            if k.startswith("offline:") and "/" in k
        }
        ref_overlap = set(ref_hashes) & tuning_refs
        stem_overlap = {
            v_it.get("source_stem")
            for v_it in vault["items"]
            if v_it.get("source_stem")
        } & tuning_stems
        overlap_count = len(ref_overlap) + len(stem_overlap)
        if overlap_count > 0:
            raise RuntimeError(f"Disjointness violated: ref_overlap={len(ref_overlap)} stem_overlap={len(stem_overlap)}")

    return {
        "verified": True,
        "total_clips": len(freeze["items"]),
        "wav_bundle_sha256": freeze["wav_bundle_sha256"],
        "ref_bundle_sha256": freeze["ref_bundle_sha256"],
        "tuning_overlap_count": overlap_count,
    }


def _load_jsonl_map(path: Path) -> dict[str, dict]:
    return {
        r["id"]: r
        for r in (json.loads(line) for line in path.read_text("utf-8").splitlines() if line.strip())
    }


def score_heldout(vault_dir: Path, run_dir: Path, mode: str = "offline", freeze_path: Path = FREEZE_MANIFEST) -> dict[str, Any]:
    verify_vault(vault_dir, freeze_path=freeze_path)
    tokens_fn, dist_fn, backend = load_scoring_primitives()
    vault = json.loads((vault_dir / "vault_meta.json").read_text("utf-8"))
    rows = _load_jsonl_map(run_dir / f"{mode}.jsonl")
    items = vault["items"]

    def summarize(sub: list[dict]) -> dict[str, Any]:
        errs = 0
        refs = 0
        nonempty = 0
        term_total = 0
        term_hits = {"squashed": 0, "word_ci": 0, "exact_case_word": 0}
        digit_ref = digit_kept = 0
        curr_ref = curr_kept = 0
        term_punct = 0
        en_caps = 0
        en_n = 0
        latencies = []
        cpu_total = 0.0
        sec_total = 0.0

        for it in sub:
            cid = it["id"]
            if cid not in rows:
                continue
            r = rows[cid]
            hyp = r["text"].strip()
            nonempty += int(bool(hyp))
            ref_t = tokens_fn(it["ref"], it["lang"], False)
            hyp_t = tokens_fn(hyp, it["lang"], False)
            errs += dist_fn(ref_t, hyp_t)
            refs += len(ref_t)
            sec_total += float(r["sec"])
            cpu_total += float(r["cpu_ms"])
            if mode == "offline" and "ms" in r:
                latencies.append(float(r["ms"]))
            elif mode == "live" and "final_ms" in r:
                latencies.append(float(r["final_ms"]))

            for term in it.get("terms", []):
                term_total += 1
                m = match_term_tiers(term, hyp)
                for k, v in m.items():
                    term_hits[k] += int(v)

            if re.search(r"\d", it["ref"]):
                digit_ref += 1
                digit_kept += int(bool(re.search(r"\d", hyp)))
            if CURRENCY_SYM_RE.search(it["ref"]):
                curr_ref += 1
                curr_kept += int(bool(CURRENCY_SYM_RE.search(hyp)))
            term_punct += int(bool(TERMINAL_PUNCT_RE.search(hyp)))
            if it["lang"] == "en":
                en_n += 1
                en_caps += int(bool(hyp and hyp[0].isupper()))

        return {
            "n": len(sub),
            "audio_sec": round(sec_total, 2),
            "nonempty_finals": nonempty,
            "ref_tokens": refs,
            "error_pct": round(100.0 * errs / max(1, refs), 2),
            "cpu_ms_per_audio_sec": round(cpu_total / max(1e-6, sec_total), 1),
            "latency_ms": p50_p95(latencies),
            "terms": {"total": term_total, **term_hits} if term_total else None,
            "surface": {
                "terminal_punct": f"{term_punct}/{len(sub)}",
                "en_initial_cap": f"{en_caps}/{en_n}" if en_n else None,
                "arabic_digits_preserved": f"{digit_kept}/{digit_ref}" if digit_ref else None,
                "currency_preserved": f"{curr_kept}/{curr_ref}" if curr_ref else None,
            },
        }

    buckets = list(dict.fromkeys(it["bucket"] for it in items))
    return {
        "mode": mode,
        "scorer_backend": backend,
        "overall": summarize(items),
        "by_bucket": {b: summarize([it for it in items if it["bucket"] == b]) for b in buckets},
    }


def compare_heldout(
    vault_dir: Path,
    base_run: Path,
    cand_run: Path,
    mode: str = "offline",
    freeze_path: Path = FREEZE_MANIFEST,
) -> dict[str, Any]:
    base_s = score_heldout(vault_dir, base_run, mode=mode, freeze_path=freeze_path)
    cand_s = score_heldout(vault_dir, cand_run, mode=mode, freeze_path=freeze_path)
    tokens_fn, dist_fn, backend = load_scoring_primitives()
    vault = json.loads((vault_dir / "vault_meta.json").read_text("utf-8"))
    br = _load_jsonl_map(base_run / f"{mode}.jsonl")
    cr = _load_jsonl_map(cand_run / f"{mode}.jsonl")

    exact = better = worse = same = 0
    eb_tot = ec_tot = ref_tot = 0
    pairs_diff: list[tuple[int, int]] = []
    for it in vault["items"]:
        cid = it["id"]
        if cid not in br or cid not in cr:
            continue
        exact += int(br[cid]["text"].strip() == cr[cid]["text"].strip())
        ref_t = tokens_fn(it["ref"], it["lang"], False)
        eb = dist_fn(ref_t, tokens_fn(br[cid]["text"], it["lang"], False))
        ec = dist_fn(ref_t, tokens_fn(cr[cid]["text"], it["lang"], False))
        eb_tot += eb
        ec_tot += ec
        ref_tot += len(ref_t)
        pairs_diff.append((ec - eb, len(ref_t)))
        if ec < eb:
            better += 1
        elif ec > eb:
            worse += 1
        else:
            same += 1

    ci95 = None
    try:
        import numpy as np  # type: ignore
        arr = np.array(pairs_diff)
        rng = np.random.default_rng(1)
        idx = rng.integers(0, len(arr), (2000, len(arr)))
        s = arr[idx].sum(1)
        lo, hi = np.percentile(100.0 * s[:, 0] / np.maximum(1, s[:, 1]), [2.5, 97.5])
        ci95 = [round(float(lo), 2), round(float(hi), 2)]
    except Exception:
        pass

    return {
        "mode": mode,
        "scorer_backend": backend,
        "n": len(pairs_diff),
        "exact_final_matches": exact,
        "baseline_error_pct": round(100.0 * eb_tot / max(1, ref_tot), 2),
        "candidate_error_pct": round(100.0 * ec_tot / max(1, ref_tot), 2),
        "error_delta_pct": round(100.0 * (ec_tot - eb_tot) / max(1, ref_tot), 2),
        "error_delta_ci95_pct": ci95,
        "better_worse_same": [better, worse, same],
        "baseline": base_s,
        "candidate": cand_s,
    }


def main() -> None:
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)

    p_ver = sub.add_parser("verify")
    p_ver.add_argument("--vault-dir", type=Path, required=True)
    p_ver.add_argument("--assets", type=Path)

    p_run = sub.add_parser("run")
    p_run.add_argument("--vault-dir", type=Path, required=True)
    p_run.add_argument("--assets", type=Path, required=True)
    p_run.add_argument("--runner-dir", type=Path, required=True)
    p_run.add_argument("--out-dir", type=Path, required=True)
    p_run.add_argument("--mode", choices=["offline", "live"], default="offline")
    p_run.add_argument("--threads", type=int, default=4)

    p_sc = sub.add_parser("score")
    p_sc.add_argument("--vault-dir", type=Path, required=True)
    p_sc.add_argument("--run-dir", type=Path, required=True)
    p_sc.add_argument("--mode", choices=["offline", "live"], default="offline")
    p_sc.add_argument("--json-out", type=Path)

    p_cmp = sub.add_parser("compare")
    p_cmp.add_argument("--vault-dir", type=Path, required=True)
    p_cmp.add_argument("--baseline-run", type=Path, required=True)
    p_cmp.add_argument("--candidate-run", type=Path, required=True)
    p_cmp.add_argument("--mode", choices=["offline", "live"], default="offline")
    p_cmp.add_argument("--json-out", type=Path)

    args = ap.parse_args()
    if args.cmd == "verify":
        res = verify_vault(args.vault_dir.resolve(), assets_dir=args.assets.resolve() if args.assets else None)
        print(json.dumps(res, indent=2))
    elif args.cmd == "run":
        from run_baseline import run_trial  # noqa: E402
        vault_dir = args.vault_dir.resolve()
        verify_vault(vault_dir, assets_dir=args.assets.resolve())
        out_dir = args.out_dir.resolve()
        out_dir.mkdir(parents=True, exist_ok=True)
        rows, diag = run_trial(
            args.assets.resolve() / "models",
            args.runner_dir.resolve() / "bin",
            args.mode,
            vault_dir / "heldout.tsv",
            threads=args.threads,
        )
        (out_dir / f"{args.mode}.jsonl").write_text(
            "\n".join(json.dumps(r, ensure_ascii=False) for r in rows) + "\n", "utf-8"
        )
        (out_dir / f"{args.mode}_diag.json").write_text(json.dumps(diag, indent=2), "utf-8")
        print(json.dumps(diag, indent=2))
    elif args.cmd == "score":
        res = score_heldout(args.vault_dir.resolve(), args.run_dir.resolve(), mode=args.mode)
        if args.json_out:
            args.json_out.parent.mkdir(parents=True, exist_ok=True)
            args.json_out.write_text(json.dumps(res, indent=2), "utf-8")
        print(json.dumps(res, indent=2))
    elif args.cmd == "compare":
        res = compare_heldout(args.vault_dir.resolve(), args.baseline_run.resolve(), args.candidate_run.resolve(), mode=args.mode)
        if args.json_out:
            args.json_out.parent.mkdir(parents=True, exist_ok=True)
            args.json_out.write_text(json.dumps(res, indent=2), "utf-8")
        print(json.dumps({k: v for k, v in res.items() if k not in ("baseline", "candidate")}, indent=2))


if __name__ == "__main__":
    main()
