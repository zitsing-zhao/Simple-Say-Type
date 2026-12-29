"""Deterministically build the Wave 3 CPU SenseVoice baseline suite from local sst-asr-bench assets.

Uses only existing local assets in %TEMP%/sst-asr-bench (no network downloads, no held-out clips).
All 30-120 s longer speech clips are explicitly labeled as synthetic compositions of existing clips.

Usage:
    python -I benchmarks/wave3/baseline/suite.py --assets "%TEMP%/sst-asr-bench" --out-dir "%TEMP%/sst-wave3-baseline/suite"
"""
from __future__ import annotations

import argparse
from hashlib import sha256
import json
from pathlib import Path
import struct
import wave
import numpy as np

SR = 16000


def read_wav_f32(path: Path) -> np.ndarray:
    b = path.read_bytes()
    at = b.index(b"fmt ") + 8
    tag, ch, rate = struct.unpack("<HHI", b[at:at + 8])
    bits = struct.unpack("<H", b[at + 14:at + 16])[0]
    assert (ch, rate) == (1, SR) and (tag, bits) in ((1, 16), (3, 32)), (path, tag, ch, rate, bits)
    d = b.index(b"data", at) + 8
    n = min(struct.unpack("<I", b[d - 4:d])[0], len(b) - d) // (bits // 8) * (bits // 8)
    x = np.frombuffer(b[d:d + n], "<i2" if tag == 1 else "<f4").astype(np.float32)
    return x / 32768.0 if tag == 1 else x


def write_wav_i16(path: Path, x: np.ndarray) -> str:
    path.parent.mkdir(parents=True, exist_ok=True)
    pcm = (np.clip(x, -1.0, 0.99997) * 32768.0).astype("<i2").tobytes()
    with wave.open(str(path), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(SR)
        w.writeframes(pcm)
    return sha256(path.read_bytes()).hexdigest()


def frames_db(x: np.ndarray, hop: int = 160) -> np.ndarray:
    n = len(x) // hop
    if n == 0:
        return np.array([-120.0], dtype=np.float32)
    return 10.0 * np.log10((x[: n * hop].reshape(n, hop) ** 2).mean(1) + 1e-12)


def speech_span(x: np.ndarray) -> tuple[int, int]:
    db = frames_db(x)
    v = db > max(float(np.percentile(db, 95)) - 35.0, float(np.percentile(db, 5)) + 9.0)
    v = np.convolve(v.astype(np.float32), np.ones(5, dtype=np.float32), "same") >= 3
    idx = np.flatnonzero(v)
    if len(idx) == 0:
        return 0, len(x)
    return int(idx[0]) * 160, min(len(x), (int(idx[-1]) + 1) * 160)


def floor_noise(x: np.ndarray, n: int, rng: np.random.Generator) -> np.ndarray:
    level = 10.0 ** (float(np.percentile(frames_db(x), 5)) / 20.0)
    return rng.normal(0.0, level, n).astype(np.float32)


def offline_wav_path(assets: Path, cid: str) -> Path:
    import re
    fname = re.sub(r"[^\w+-]", "_", cid) + ".wav"
    return assets / "audio" / "offline" / fname


def trim_clip(x: np.ndarray, lead_ms: int, tail_ms: int, rng: np.random.Generator) -> tuple[np.ndarray, float, float]:
    s, e = speech_span(x)
    start = max(0, s - lead_ms * 16)
    need_end = e + tail_ms * 16
    if need_end > len(x):
        pad = floor_noise(x, need_end - len(x), rng)
        y = np.concatenate([x, pad])[start:need_end]
    else:
        y = x[start:need_end]
    on, off = speech_span(y)
    return y, on / 16.0, off / 16.0


def compose_long(
    assets: Path,
    meta: dict,
    cids: list[str],
    target_sec: float,
    gap_ms: int,
    tail_ms: int,
    rng: np.random.Generator,
) -> tuple[np.ndarray, list[str], str, float, float]:
    parts: list[np.ndarray] = []
    used_ids: list[str] = []
    refs: list[str] = []
    total_samples = 0
    lead_samples = 300 * 16
    gap_samples = gap_ms * 16
    tail_samples = tail_ms * 16
    target_samples = int(target_sec * SR)

    for cid in cids:
        x = read_wav_f32(offline_wav_path(assets, cid))
        s, e = speech_span(x)
        seg = x[max(0, s - 80 * 16): min(len(x), e + 80 * 16)]
        if not parts:
            parts.append(floor_noise(x, lead_samples, rng))
            total_samples += lead_samples
        else:
            parts.append(floor_noise(x, gap_samples, rng))
            total_samples += gap_samples
        parts.append(seg)
        total_samples += len(seg)
        used_ids.append(cid)
        refs.append(meta[f"offline:{cid}"]["ref"])
        if total_samples + tail_samples >= target_samples:
            break

    last_x = read_wav_f32(offline_wav_path(assets, used_ids[-1]))
    parts.append(floor_noise(last_x, tail_samples, rng))
    y = np.concatenate(parts)
    on, off = speech_span(y)
    return y, used_ids, " ".join(refs), on / 16.0, off / 16.0


def build_suite(assets: Path, out_dir: Path) -> dict:
    meta = json.loads((assets / "meta.json").read_text("utf-8"))
    rng = np.random.default_rng(20261229)

    def sorted_by_sec(set_name: str) -> list[str]:
        ids = [k.split(":", 1)[1] for k, v in meta.items() if k.startswith("offline:") and v["set"] == set_name]
        return sorted(ids, key=lambda cid: (meta[f"offline:{cid}"]["sec"], cid))

    read_en = sorted_by_sec("read-en")
    read_zh = sorted_by_sec("read-zh")
    talk_mx = sorted_by_sec("talk-mixed")
    tech_en = sorted_by_sec("tech-en")
    tech_mx = sorted_by_sec("tech-mixed")

    items: list[dict] = []
    wav_dir = out_dir / "wav"
    wav_dir.mkdir(parents=True, exist_ok=True)

    def add_item(
        cid: str,
        bucket: str,
        lang: str,
        stop_kind: str,
        synthetic_composition: bool,
        source_ids: list[str],
        ref: str,
        phrases: str,
        x: np.ndarray,
        onset_ms: float,
        offset_ms: float,
        talk: bool,
    ) -> None:
        wav_path = wav_dir / f"{cid.replace('/', '__')}.wav"
        h = write_wav_i16(wav_path, x)
        items.append({
            "id": cid,
            "bucket": bucket,
            "lang": lang,
            "stop_kind": stop_kind,
            "synthetic_composition": synthetic_composition,
            "source_ids": source_ids,
            "talk": talk,
            "ref": ref,
            "phrases": phrases,
            "sec": round(len(x) / SR, 3),
            "onset_ms": round(onset_ms, 1),
            "offset_ms": round(offset_ms, 1),
            "wav": wav_path.as_posix(),
            "wav_sha256": h,
        })

    # 1. Short abrupt (6 clips: 2 en, 2 zh, 2 mixed)
    for lang, pool, talk in (("en", read_en[:2], False), ("zh", read_zh[:2], False), ("mixed", talk_mx[:2], True)):
        for j, src_id in enumerate(pool):
            x = read_wav_f32(offline_wav_path(assets, src_id))
            y, on, off = trim_clip(x, lead_ms=300, tail_ms=150, rng=rng)
            m = meta[f"offline:{src_id}"]
            add_item(f"short-abrupt/{lang}-{j}", "short-abrupt", lang, "abrupt", False, [src_id],
                     m["ref"], m["phrases"], y, on, off, talk)

    # 2. Normal abrupt (6 clips) and matched normal paused-stop (6 clips, +1200 ms trailing silence)
    for lang, pool, talk in (("en", read_en[18:20], False), ("zh", read_zh[18:20], False), ("mixed", talk_mx[18:20], True)):
        for j, src_id in enumerate(pool):
            x = read_wav_f32(offline_wav_path(assets, src_id))
            m = meta[f"offline:{src_id}"]
            y_a, on_a, off_a = trim_clip(x, lead_ms=300, tail_ms=150, rng=rng)
            add_item(f"normal-abrupt/{lang}-{j}", "normal-abrupt", lang, "abrupt", False, [src_id],
                     m["ref"], m["phrases"], y_a, on_a, off_a, talk)
            y_p, on_p, off_p = trim_clip(x, lead_ms=300, tail_ms=1200, rng=rng)
            add_item(f"normal-paused/{lang}-{j}", "normal-paused", lang, "paused", False, [src_id],
                     m["ref"], m["phrases"], y_p, on_p, off_p, talk)

    # 3. Tech (all 16 synthetic SAPI clips, matching Wave 1 perf continuity)
    for bucket, pool in (("tech-en", tech_en), ("tech-mixed", tech_mx)):
        for src_id in sorted(pool, key=lambda s: int(s.split("/")[1])):
            x = read_wav_f32(offline_wav_path(assets, src_id))
            m = meta[f"offline:{src_id}"]
            on, off = speech_span(x)
            add_item(src_id, bucket, m["lang"], "abrupt", False, [src_id],
                     m["ref"], m["phrases"], x, on / 16.0, off / 16.0, False)

    # 4. Representative 30-60 s paused & continuous (synthetic compositions, explicitly labeled)
    for cid, bucket, lang, pool, talk, target, gap_ms, tail_ms, stop_kind in [
        ("long-mid-paused/zh-0", "long-30-60s-paused", "zh", read_zh[2:12], False, 40.0, 2000, 1200, "paused"),
        ("long-mid-paused/mixed-0", "long-30-60s-paused", "mixed", talk_mx[2:14], True, 40.0, 2000, 1200, "paused"),
        ("long-mid-cont/en-0", "long-30-60s-continuous", "en", read_en[2:12], False, 40.0, 200, 150, "abrupt"),
        ("long-mid-cont/zh-0", "long-30-60s-continuous", "zh", read_zh[10:20], False, 40.0, 200, 150, "abrupt"),
        ("long-ext-paused/mixed-0", "long-90-120s-paused", "mixed", talk_mx[4:28], True, 95.0, 2000, 1200, "paused"),
        ("long-ext-cont/zh-0", "long-90-120s-continuous", "zh", read_zh[4:28], False, 95.0, 200, 150, "abrupt"),
    ]:
        y, used_ids, ref, on, off = compose_long(assets, meta, pool, target, gap_ms, tail_ms, rng)
        add_item(cid, bucket, lang, stop_kind, True, used_ids, ref, "", y, on, off, talk)

    # Write manifests (outside repo)
    manifest_path = out_dir / "suite.tsv"
    manifest_path.write_text(
        "".join(f"{it['id']}\t{it['wav']}\tauto\t{it['phrases']}\n" for it in items),
        "utf-8",
    )
    mem_clip = next(it for it in items if it["id"] == "tech-en/0")
    (out_dir / "memory.tsv").write_text(f"{mem_clip['id']}\t{mem_clip['wav']}\tauto\t\n", "utf-8")

    meta_out = {
        "suite_version": "wave3-baseline-v1",
        "total_clips": len(items),
        "total_audio_sec": round(sum(it["sec"] for it in items), 3),
        "items": items,
    }
    (out_dir / "suite_meta.json").write_text(json.dumps(meta_out, ensure_ascii=False, indent=2), "utf-8")
    return meta_out


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--assets", type=Path, required=True, help="Path to sst-asr-bench assets directory")
    ap.add_argument("--out-dir", type=Path, required=True, help="Isolated output directory outside the repository")
    args = ap.parse_args()
    res = build_suite(args.assets.resolve(), args.out_dir.resolve())
    by_bucket: dict[str, list[float]] = {}
    for it in res["items"]:
        by_bucket.setdefault(it["bucket"], []).append(it["sec"])
    print(f"Prepared {res['total_clips']} clips, {res['total_audio_sec']:.1f} s total:")
    for b, secs in by_bucket.items():
        print(f"  {b:24} n={len(secs):2}  sum={sum(secs):6.1f} s  range={min(secs):.1f}-{max(secs):.1f} s")


if __name__ == "__main__":
    main()
