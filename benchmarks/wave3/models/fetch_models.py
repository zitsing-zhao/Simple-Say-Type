"""Cache-first model inspection, resumable budget-capped download, and SHA-256 verification
for Wave 3 Round 2 model comparison (Simple Say Type Windows, Alpha 2.1 / 093a267).

Safety guarantees:
  - `inspect` checks ONLY known cache locations via file metadata (os.stat); zero hashing,
    zero downloads, zero writes, zero personal data access.
  - Real app data directories (%LOCALAPPDATA%\\com.simplesaytype.app, %LOCALAPPDATA%\\com.sayit.app)
    are strictly read-only cache sources and are NEVER modified.
  - Destinations inside the Git repository are rejected.
  - `fetch` performs network downloads ONLY when `--allow-download` is explicitly passed.
  - Interrupted downloads resume from `<file>.part` via HTTP Range and enforce a persistent
    cumulative byte ledger so retries/resumes cannot exceed the approved 1,500,000,000-byte budget.

Usage:
  python -I fetch_models.py inspect [--work DIR] [--json]
  python -I fetch_models.py fetch --work DIR --models sv,funasr,parakeet [--allow-download] [--source mirror|official]
  python -I fetch_models.py verify --work DIR [--models sv,funasr,parakeet]
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[2]
CATALOG_PATH = HERE / "catalog_pins.json"
LEDGER_FILENAME = ".wave3-download-ledger.json"
CHUNK_BYTES = 1024 * 1024  # 1 MiB streaming buffer
CONTENT_RANGE_RE = re.compile(r"^bytes\s+(\d+)-(\d+)/(\d+)$")


def load_catalog() -> dict[str, Any]:
    return json.loads(CATALOG_PATH.read_text("utf-8"))


def default_work_dir() -> Path:
    temp = os.environ.get("TEMP") or os.environ.get("TMP")
    if temp:
        return Path(temp) / "sst-asr-bench"
    return Path.cwd().parent / "sst-asr-bench"


def protected_app_dirs() -> list[Path]:
    local_app = os.environ.get("LOCALAPPDATA")
    if not local_app:
        return []
    base = Path(local_app)
    return [
        base / "com.simplesaytype.app",
        base / "com.sayit.app",
    ]


def known_readonly_cache_roots(dest_models: Path) -> list[tuple[str, Path]]:
    """Return known read-only cache roots in priority order (metadata/copy only; never modified)."""
    roots: list[tuple[str, Path]] = []
    seen: set[Path] = set()

    def add(label: str, path: Path) -> None:
        resolved = path.resolve()
        if resolved not in seen and resolved != dest_models.resolve():
            seen.add(resolved)
            roots.append((label, path))

    temp = os.environ.get("TEMP") or os.environ.get("TMP")
    if temp:
        add("temp_asr_bench", Path(temp) / "sst-asr-bench" / "models")
    local_app = os.environ.get("LOCALAPPDATA")
    if local_app:
        add("app_simplesaytype_ro", Path(local_app) / "com.simplesaytype.app" / "models")
        add("app_sayit_ro", Path(local_app) / "com.sayit.app" / "models")
    return roots


def is_subpath(child: Path, parent: Path) -> bool:
    try:
        child.resolve().relative_to(parent.resolve())
        return True
    except ValueError:
        return False


def assert_safe_dest(work_dir: Path) -> Path:
    resolved = work_dir.resolve()
    if is_subpath(resolved, REPO_ROOT):
        raise SystemExit(f"Refusing to write inside repository: {resolved}")
    for app_dir in protected_app_dirs():
        if is_subpath(resolved, app_dir) or is_subpath(app_dir, resolved):
            raise SystemExit(f"Refusing to modify real app data directory: {resolved} (protected: {app_dir})")
    return resolved


def select_models(catalog: dict[str, Any], spec: str) -> list[dict[str, Any]]:
    models = catalog["models"]
    if spec.strip().lower() == "all":
        return list(models)
    by_key: dict[str, dict[str, Any]] = {}
    for m in models:
        by_key[m["id"].lower()] = m
        by_key[m["alias"].lower()] = m
    chosen: list[dict[str, Any]] = []
    seen_ids: set[str] = set()
    for raw in spec.split(","):
        key = raw.strip().lower()
        if not key:
            continue
        if key not in by_key:
            raise SystemExit(f"Unknown model {raw!r}; valid: {', '.join(m['alias'] for m in models)}")
        m = by_key[key]
        if m["id"] not in seen_ids:
            seen_ids.add(m["id"])
            chosen.append(m)
    if not chosen:
        raise SystemExit("No models selected")
    return chosen


def stat_size(path: Path) -> int | None:
    try:
        st = path.stat()
        return st.st_size if path.is_file() else None
    except OSError:
        return None


def ledger_path(models_dir: Path) -> Path:
    return models_dir / LEDGER_FILENAME


def load_ledger(models_dir: Path, budget_bytes: int) -> dict[str, Any]:
    lp = ledger_path(models_dir)
    if lp.is_file():
        data = json.loads(lp.read_text("utf-8"))
        data.setdefault("network_bytes_received", 0)
        data.setdefault("per_model_bytes_received", {})
        data.setdefault("budget_bytes", budget_bytes)
        return data
    return {
        "version": 1,
        "budget_bytes": budget_bytes,
        "network_bytes_received": 0,
        "per_model_bytes_received": {},
        "updated_at": None,
    }


def save_ledger(models_dir: Path, ledger: dict[str, Any]) -> None:
    models_dir.mkdir(parents=True, exist_ok=True)
    ledger["updated_at"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    tmp = ledger_path(models_dir).with_suffix(".json.tmp")
    tmp.write_text(json.dumps(ledger, indent=2) + "\n", "utf-8")
    os.replace(tmp, ledger_path(models_dir))


def inspect_model_metadata(model: dict[str, Any], dest_models: Path) -> dict[str, Any]:
    """Metadata-only check (os.stat); zero file content reads, zero hashing, zero network."""
    expected = int(model["size_bytes"])
    dst_file = dest_models / model["id"] / model["file"]
    part_file = dest_models / model["id"] / f"{model['file']}.part"

    dst_size = stat_size(dst_file)
    part_size = stat_size(part_file)
    hits: list[dict[str, Any]] = []

    if dst_size is not None:
        hits.append({
            "location": "work_models",
            "path": str(dst_file),
            "size_bytes": dst_size,
            "size_match": dst_size == expected,
            "readonly": False,
        })

    for label, root in known_readonly_cache_roots(dest_models):
        cand = root / model["id"] / model["file"]
        sz = stat_size(cand)
        if sz is not None:
            hits.append({
                "location": label,
                "path": str(cand),
                "size_bytes": sz,
                "size_match": sz == expected,
                "readonly": True,
            })

    exact_hit = next((h for h in hits if h["size_match"]), None)
    if exact_hit:
        status = "cached_in_work" if exact_hit["location"] == "work_models" else "cached_external_ro"
        remaining = 0
    elif part_size is not None and 0 < part_size <= expected:
        status = "partial"
        remaining = expected - part_size
    elif dst_size is not None and dst_size != expected:
        status = "size_mismatch_in_work"
        remaining = expected
    else:
        status = "missing"
        remaining = expected

    return {
        "id": model["id"],
        "alias": model["alias"],
        "file": model["file"],
        "pinned_size_bytes": expected,
        "pinned_sha256": model["sha256"],
        "optional_download": bool(model["optional_download"]),
        "supported_langs": model["supported_langs"],
        "status": status,
        "part_bytes": part_size or 0,
        "remaining_download_bytes": remaining,
        "cache_hits": hits,
    }


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while True:
            buf = f.read(CHUNK_BYTES)
            if not buf:
                break
            h.update(buf)
    return h.hexdigest()


def verify_exact_file(path: Path, expected_size: int, expected_sha256: str) -> tuple[bool, str]:
    sz = stat_size(path)
    if sz is None:
        return False, "file missing"
    if sz != expected_size:
        return False, f"size mismatch: got {sz}, expected {expected_size}"
    actual = sha256_file(path)
    if actual.lower() != expected_sha256.lower():
        return False, f"sha256 mismatch: got {actual}, expected {expected_sha256}"
    return True, actual


def ordered_urls(model: dict[str, Any], source_pref: str) -> list[tuple[str, str]]:
    sources = list(model["sources"])
    if source_pref == "official":
        sources.sort(key=lambda s: 0 if s["name"] == "HuggingFace" else 1)
    elif source_pref == "mirror":
        sources.sort(key=lambda s: 0 if "Mirror" in s["name"] else 1)
    return [(s["name"], s["url"]) for s in sources]


def part_meta_path(part_path: Path) -> Path:
    return Path(str(part_path) + ".meta.json")


def load_part_meta(part_path: Path) -> dict[str, Any]:
    mp = part_meta_path(part_path)
    if mp.is_file():
        try:
            return json.loads(mp.read_text("utf-8"))
        except Exception:
            return {}
    return {}


def save_part_meta(part_path: Path, meta: dict[str, Any]) -> None:
    part_meta_path(part_path).write_text(json.dumps(meta, indent=2) + "\n", "utf-8")


def strong_etag(headers: Any) -> str | None:
    val = headers.get("ETag")
    if not val:
        return None
    val = val.strip()
    if not val or val.startswith("W/"):
        return None
    return val


def download_resumable(
    model: dict[str, Any],
    dest_models: Path,
    ledger: dict[str, Any],
    budget_bytes: int,
    source_pref: str,
    timeout_s: int,
) -> Path:
    expected_size = int(model["size_bytes"])
    expected_sha = model["sha256"]
    model_dir = dest_models / model["id"]
    model_dir.mkdir(parents=True, exist_ok=True)
    final_path = model_dir / model["file"]
    part_path = model_dir / f"{model['file']}.part"

    existing_part = stat_size(part_path) or 0
    if existing_part > expected_size:
        print(f"[{model['alias']}] removing oversized partial ({existing_part} > {expected_size})", flush=True)
        part_path.unlink(missing_ok=True)
        part_meta_path(part_path).unlink(missing_ok=True)
        existing_part = 0

    if existing_part < expected_size:
        needed = expected_size - existing_part
        used = int(ledger["network_bytes_received"])
        if used + needed > budget_bytes:
            raise SystemExit(
                f"Budget exceeded for {model['id']}: already transferred {used:,} bytes + "
                f"remaining {needed:,} bytes > cap {budget_bytes:,} bytes"
            )

        last_err: str | None = None
        used_source: str = "existing_part"
        for src_name, url in ordered_urls(model, source_pref):
            offset = stat_size(part_path) or 0
            if offset >= expected_size:
                break
            used = int(ledger["network_bytes_received"])
            remaining = expected_size - offset
            if used + remaining > budget_bytes:
                raise SystemExit(
                    f"Budget guard triggered before {src_name}: {used:,} + {remaining:,} > {budget_bytes:,}"
                )

            pmeta = load_part_meta(part_path)
            headers = {
                "User-Agent": "SimpleSayType-Wave3-Bench/1.0",
                "Accept-Encoding": "identity",
            }
            if offset > 0:
                headers["Range"] = f"bytes={offset}-"
                if pmeta.get("url") == url and pmeta.get("etag"):
                    headers["If-Range"] = pmeta["etag"]

            req = urllib.request.Request(url, headers=headers)
            print(
                f"[{model['alias']}] {src_name}: offset={offset:,} / {expected_size:,} "
                f"(remaining={remaining:,}, ledger={used:,}/{budget_bytes:,})",
                flush=True,
            )
            try:
                with urllib.request.urlopen(req, timeout=timeout_s) as resp:
                    status = resp.status
                    etag = strong_etag(resp.headers)
                    cl_raw = resp.headers.get("Content-Length")
                    cl = int(cl_raw) if cl_raw and cl_raw.isdigit() else None

                    if offset > 0 and status == 206:
                        cr = resp.headers.get("Content-Range", "")
                        m = CONTENT_RANGE_RE.match(cr.strip())
                        if not m:
                            raise RuntimeError(f"invalid Content-Range header: {cr!r}")
                        r_start, r_end, r_total = map(int, m.groups())
                        if r_start != offset or r_total != expected_size or r_end != expected_size - 1:
                            raise RuntimeError(
                                f"Content-Range mismatch: got bytes {r_start}-{r_end}/{r_total}, "
                                f"expected bytes {offset}-{expected_size - 1}/{expected_size}"
                            )
                        if cl is not None and cl != remaining:
                            raise RuntimeError(f"Content-Length mismatch on resume: {cl} != {remaining}")
                        open_mode = "ab"
                    elif status == 200:
                        if cl is not None and cl != expected_size:
                            raise RuntimeError(f"Remote Content-Length {cl} != pinned {expected_size}")
                        if offset > 0:
                            if used + expected_size > budget_bytes:
                                raise SystemExit(
                                    f"Server ignored Range (HTTP 200) and restarting from 0 would exceed "
                                    f"budget: {used:,} + {expected_size:,} > {budget_bytes:,}"
                                )
                            print(f"[{model['alias']}] server returned 200; restarting from byte 0 within budget", flush=True)
                            offset = 0
                        open_mode = "wb"
                    else:
                        raise RuntimeError(f"unexpected HTTP status {status}")

                    save_part_meta(
                        part_path,
                        {
                            "model_id": model["id"],
                            "file": model["file"],
                            "url": url,
                            "etag": etag,
                            "expected_size": expected_size,
                            "expected_sha256": expected_sha,
                        },
                    )

                    per_model = ledger["per_model_bytes_received"]
                    written_since_flush = 0
                    with part_path.open(open_mode) as f:
                        try:
                            while True:
                                chunk = resp.read(CHUNK_BYTES)
                                if not chunk:
                                    break
                                n = len(chunk)
                                if offset + n > expected_size:
                                    raise RuntimeError(
                                        f"received more bytes than pinned size ({offset + n} > {expected_size})"
                                    )
                                if ledger["network_bytes_received"] + n > budget_bytes:
                                    f.flush()
                                    save_ledger(dest_models, ledger)
                                    raise SystemExit(
                                        f"Hard budget cap reached ({budget_bytes:,} bytes); aborted cleanly "
                                        f"with {offset:,} bytes saved in {part_path.name}"
                                    )
                                f.write(chunk)
                                offset += n
                                ledger["network_bytes_received"] += n
                                per_model[model["id"]] = int(per_model.get(model["id"], 0)) + n
                                written_since_flush += n
                                if written_since_flush >= 16 * CHUNK_BYTES:
                                    f.flush()
                                    save_ledger(dest_models, ledger)
                                    written_since_flush = 0
                                    pct = 100.0 * offset / expected_size
                                    print(
                                        f"  [{model['alias']}] {offset:,}/{expected_size:,} ({pct:.1f}%) "
                                        f"ledger={ledger['network_bytes_received']:,}/{budget_bytes:,}",
                                        flush=True,
                                    )
                        finally:
                            f.flush()
                            save_ledger(dest_models, ledger)

                    if offset == expected_size:
                        last_err = None
                        used_source = src_name
                        break
                    last_err = f"stream ended early at {offset:,}/{expected_size:,} bytes"
                    print(f"[{model['alias']}] {src_name}: {last_err}; partial preserved for resume", flush=True)
            except KeyboardInterrupt:
                save_ledger(dest_models, ledger)
                raise SystemExit(
                    f"Interrupted; preserved {stat_size(part_path) or 0:,}/{expected_size:,} bytes in {part_path}"
                )
            except (urllib.error.URLError, TimeoutError, OSError, RuntimeError) as exc:
                save_ledger(dest_models, ledger)
                last_err = f"{src_name}: {exc}"
                print(f"[{model['alias']}] {last_err}", flush=True)

        if (stat_size(part_path) or 0) != expected_size:
            raise SystemExit(
                f"Download incomplete for {model['id']} ({stat_size(part_path) or 0:,}/{expected_size:,} bytes). "
                f"Re-run the same command to resume. Last error: {last_err}"
            )

    if existing_part == expected_size:
        used_source = "existing_part"
    print(f"[{model['alias']}] verifying SHA-256 of {part_path.name} ...", flush=True)
    ok, detail = verify_exact_file(part_path, expected_size, expected_sha)
    if not ok:
        part_path.unlink(missing_ok=True)
        part_meta_path(part_path).unlink(missing_ok=True)
        raise SystemExit(f"Verification failed for {model['id']}: {detail} (corrupted partial removed)")

    ledger.setdefault("verified_models", {})
    ledger["verified_models"][model["id"]] = {
        "file": model["file"],
        "size_bytes": expected_size,
        "sha256": detail,
        "source_used": used_source,
    }
    save_ledger(dest_models, ledger)
    os.replace(part_path, final_path)
    part_meta_path(part_path).unlink(missing_ok=True)
    print(f"[{model['alias']}] verified OK -> {final_path}", flush=True)
    return final_path


def cmd_inspect(args: argparse.Namespace, catalog: dict[str, Any]) -> int:
    work_dir = args.work.resolve()
    dest_models = work_dir / "models"
    budget = int(catalog["optional_download_budget_bytes"])
    ledger = load_ledger(dest_models, budget)
    models = select_models(catalog, args.models)
    items = [inspect_model_metadata(m, dest_models) for m in models]

    optional_remaining = sum(it["remaining_download_bytes"] for it in items if it["optional_download"])
    total_remaining = sum(it["remaining_download_bytes"] for it in items)
    used = int(ledger["network_bytes_received"])
    within_budget = (used + total_remaining) <= budget

    report = {
        "catalog_source_commit": catalog["catalog_source_commit"],
        "work_models_dir": str(dest_models),
        "checked_readonly_caches": [
            {"label": lbl, "path": str(p), "exists": p.is_dir()}
            for lbl, p in known_readonly_cache_roots(dest_models)
        ],
        "budget_bytes": budget,
        "expected_optional_download_bytes": int(catalog["expected_optional_download_bytes"]),
        "ledger_network_bytes_received": used,
        "optional_remaining_download_bytes": optional_remaining,
        "total_remaining_download_bytes": total_remaining,
        "within_budget": within_budget,
        "models": items,
    }

    if args.json:
        print(json.dumps(report, indent=2))
        return 0

    print(f"Catalog pin commit: {report['catalog_source_commit']} ({catalog['catalog_source_file']})")
    print(f"Work models dir:    {dest_models}")
    print(
        f"Download budget:    {budget:,} bytes "
        f"(ledger used: {used:,}, remaining needed: {total_remaining:,}, within_budget={within_budget})"
    )
    print()
    print("| Alias | Model ID | Filename | Pinned bytes | Status | Remaining bytes | Cache location |")
    print("|---|---|---|--:|---|--:|---|")
    for it in items:
        loc = it["cache_hits"][0]["location"] if it["cache_hits"] else "-"
        print(
            f"| `{it['alias']}` | `{it['id']}` | `{it['file']}` | {it['pinned_size_bytes']:,} | "
            f"{it['status']} | {it['remaining_download_bytes']:,} | {loc} |"
        )
    return 0


def cmd_fetch(args: argparse.Namespace, catalog: dict[str, Any]) -> int:
    work_dir = assert_safe_dest(args.work)
    dest_models = work_dir / "models"
    approved_cap = int(catalog["optional_download_budget_bytes"])
    budget = int(args.budget_bytes if args.budget_bytes is not None else approved_cap)
    if budget > approved_cap and not args.override_approved_budget:
        raise SystemExit(
            f"Requested --budget-bytes {budget:,} exceeds approved cap {approved_cap:,}; "
            f"pass --override-approved-budget only with explicit user approval."
        )

    models = select_models(catalog, args.models)
    ledger = load_ledger(dest_models, budget)

    for m in models:
        expected_size = int(m["size_bytes"])
        expected_sha = m["sha256"]
        dst_dir = dest_models / m["id"]
        dst_file = dst_dir / m["file"]

        # 1. Check destination cache first
        if stat_size(dst_file) == expected_size:
            print(f"[{m['alias']}] found in work models ({expected_size:,} bytes); verifying SHA-256 ...", flush=True)
            ok, detail = verify_exact_file(dst_file, expected_size, expected_sha)
            if ok:
                ledger.setdefault("verified_models", {})
                ledger["verified_models"].setdefault(m["id"], {
                    "file": m["file"],
                    "size_bytes": expected_size,
                    "sha256": detail,
                    "source_used": "cache:work_models",
                })
                save_ledger(dest_models, ledger)
                print(f"[{m['alias']}] cache verified OK", flush=True)
                continue
            print(f"[{m['alias']}] work cache corrupted ({detail}); removing work copy only", flush=True)
            dst_file.unlink(missing_ok=True)
        elif stat_size(dst_file) is not None:
            print(
                f"[{m['alias']}] work copy size mismatch ({stat_size(dst_file):,} != {expected_size:,}); removing work copy",
                flush=True,
            )
            dst_file.unlink(missing_ok=True)

        # 2. Check read-only known caches (copy into isolated work dir; NEVER modify source)
        copied = False
        for label, root in known_readonly_cache_roots(dest_models):
            cand = root / m["id"] / m["file"]
            if stat_size(cand) != expected_size:
                continue
            print(f"[{m['alias']}] copying from read-only cache ({label}) -> {dst_file}", flush=True)
            dst_dir.mkdir(parents=True, exist_ok=True)
            tmp_copy = dst_dir / f"{m['file']}.copy.tmp"
            shutil.copyfile(cand, tmp_copy)
            ok, detail = verify_exact_file(tmp_copy, expected_size, expected_sha)
            if ok:
                os.replace(tmp_copy, dst_file)
                ledger.setdefault("verified_models", {})
                ledger["verified_models"][m["id"]] = {
                    "file": m["file"],
                    "size_bytes": expected_size,
                    "sha256": detail,
                    "source_used": f"cache:{label}",
                }
                save_ledger(dest_models, ledger)
                print(f"[{m['alias']}] copied and verified OK (0 network bytes)", flush=True)
                copied = True
                break
            tmp_copy.unlink(missing_ok=True)
            print(f"[{m['alias']}] read-only cache copy failed verification ({detail}); leaving source untouched", flush=True)
        if copied:
            continue

        # 3. Network download (gated by --allow-download)
        if not args.allow_download:
            raise SystemExit(
                f"Model {m['id']} ({m['file']}, {expected_size:,} bytes) is not cached locally. "
                f"Re-run with --allow-download during the approved download/timing slot."
            )
        download_resumable(m, dest_models, ledger, budget, args.source, args.timeout)

    print(
        f"All selected models ready in {dest_models} "
        f"(cumulative network ledger: {ledger['network_bytes_received']:,} / {budget:,} bytes)",
        flush=True,
    )
    return 0


def cmd_verify(args: argparse.Namespace, catalog: dict[str, Any]) -> int:
    work_dir = args.work.resolve()
    dest_models = work_dir / "models"
    models = select_models(catalog, args.models)
    failed = 0
    for m in models:
        dst_file = dest_models / m["id"] / m["file"]
        ok, detail = verify_exact_file(dst_file, int(m["size_bytes"]), m["sha256"])
        status = "OK" if ok else "FAIL"
        print(f"[{status}] {m['alias']:8} {m['id']:32} {detail}")
        if not ok:
            failed += 1
    return 1 if failed else 0


def build_parser() -> argparse.ArgumentParser:
    ap = argparse.ArgumentParser(description="Wave 3 cache-first model inspect/fetch/verify tool")
    sub = ap.add_subparsers(dest="cmd", required=True)

    p_ins = sub.add_parser("inspect", help="Read-only metadata check of known cache locations (no hashing, no network)")
    p_ins.add_argument("--work", type=Path, default=default_work_dir())
    p_ins.add_argument("--models", default="all", help="Comma-separated aliases/IDs or 'all'")
    p_ins.add_argument("--json", action="store_true")

    p_fetch = sub.add_parser("fetch", help="Cache-first copy + optional resumable budget-capped download + SHA-256 verify")
    p_fetch.add_argument("--work", type=Path, default=default_work_dir())
    p_fetch.add_argument("--models", default="all", help="Comma-separated aliases/IDs or 'all'")
    p_fetch.add_argument("--allow-download", action="store_true", help="Permit network downloads up to budget")
    p_fetch.add_argument("--source", choices=["official", "mirror"], default="official")
    p_fetch.add_argument("--budget-bytes", type=int, default=None, help="Download cap in bytes (default: catalog 1,500,000,000)")
    p_fetch.add_argument("--override-approved-budget", action="store_true")
    p_fetch.add_argument("--timeout", type=int, default=60, help="Per-read socket timeout in seconds")

    p_ver = sub.add_parser("verify", help="Verify pinned byte size and SHA-256 of files in --work/models")
    p_ver.add_argument("--work", type=Path, default=default_work_dir())
    p_ver.add_argument("--models", default="all")
    return ap


def main(argv: list[str] | None = None) -> int:
    catalog = load_catalog()
    args = build_parser().parse_args(argv)
    if args.cmd == "inspect":
        return cmd_inspect(args, catalog)
    if args.cmd == "fetch":
        return cmd_fetch(args, catalog)
    if args.cmd == "verify":
        return cmd_verify(args, catalog)
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
