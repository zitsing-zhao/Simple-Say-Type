"""Deterministic unit tests for Wave 3 held-out freeze verification, privacy, and paired comparison."""
from __future__ import annotations

from hashlib import sha256
import json
from pathlib import Path
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import evaluate_heldout as eh  # noqa: E402


class Wave3HeldoutTests(unittest.TestCase):
    def _make_fake_vault(self, root: Path) -> tuple[Path, Path]:
        vault = root / "vault"
        (vault / "wav").mkdir(parents=True)
        w1 = vault / "wav" / "c1.wav"
        w2 = vault / "wav" / "c2.wav"
        w1.write_bytes(b"RIFF-fake-wav-1")
        w2.write_bytes(b"RIFF-fake-wav-2")
        items = [
            {
                "id": "heldout-code-en/00", "bucket": "heldout-code-en", "lang": "en",
                "source_kind": "sapi_synthetic_local", "source_stem": None,
                "wav_rel": "wav/c1.wav", "sec": 4.2, "ref": "Run cargo test for gRPC.", "terms": ["cargo test", "gRPC"],
            },
            {
                "id": "heldout-numdatecurr-zh/00", "bucket": "heldout-numdatecurr-zh", "lang": "zh",
                "source_kind": "sapi_synthetic_local", "source_stem": None,
                "wav_rel": "wav/c2.wav", "sec": 3.8, "ref": "总价是¥3,500.50。", "terms": [],
            },
        ]
        (vault / "vault_meta.json").write_text(json.dumps({"items": items}), "utf-8")

        wh = [sha256(w1.read_bytes()).hexdigest(), sha256(w2.read_bytes()).hexdigest()]
        rh = [eh.ref_hash(items[0]["ref"]), eh.ref_hash(items[1]["ref"])]
        freeze = {
            "frozen_at_utc": "2026-12-29T00:00:00Z",
            "base_commit": "093a267",
            "wav_bundle_sha256": sha256("".join(wh).encode("utf-8")).hexdigest(),
            "ref_bundle_sha256": sha256("".join(rh).encode("utf-8")).hexdigest(),
            "items": [
                {"id": items[0]["id"], "bucket": items[0]["bucket"], "lang": "en", "wav_sha256": wh[0], "ref_sha256": rh[0]},
                {"id": items[1]["id"], "bucket": items[1]["bucket"], "lang": "zh", "wav_sha256": wh[1], "ref_sha256": rh[1]},
            ],
        }
        freeze_path = root / "freeze_manifest.json"
        freeze_path.write_text(json.dumps(freeze), "utf-8")
        return vault, freeze_path

    def test_verify_tamper_and_disjointness(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            vault, freeze_path = self._make_fake_vault(root)
            res = eh.verify_vault(vault, freeze_path=freeze_path)
            self.assertTrue(res["verified"])
            self.assertEqual(res["total_clips"], 2)

            # Tamper detection on WAV
            (vault / "wav" / "c1.wav").write_bytes(b"RIFF-tampered")
            with self.assertRaises(RuntimeError):
                eh.verify_vault(vault, freeze_path=freeze_path)

            # Restore and check disjointness rejection
            (vault / "wav" / "c1.wav").write_bytes(b"RIFF-fake-wav-1")
            assets = root / "assets"
            assets.mkdir()
            (assets / "meta.json").write_text(
                json.dumps({"offline:tech-en/0": {"ref": "Run cargo test for gRPC."}}), "utf-8"
            )
            with self.assertRaises(RuntimeError):
                eh.verify_vault(vault, freeze_path=freeze_path, assets_dir=assets)

    def test_compare_heldout(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            vault, freeze_path = self._make_fake_vault(root)
            base_run = root / "base"
            cand_run = root / "cand"
            base_run.mkdir()
            cand_run.mkdir()
            base_rows = [
                {"id": "heldout-code-en/00", "sec": 4.2, "text": "Run cargo test for grpc.", "ms": 180.0, "cpu_ms": 600.0},
                {"id": "heldout-numdatecurr-zh/00", "sec": 3.8, "text": "总价是¥3,500.50。", "ms": 170.0, "cpu_ms": 580.0},
            ]
            cand_rows = [
                {"id": "heldout-code-en/00", "sec": 4.2, "text": "Run cargo test for gRPC.", "ms": 185.0, "cpu_ms": 610.0},
                {"id": "heldout-numdatecurr-zh/00", "sec": 3.8, "text": "总价是¥3,500.50。", "ms": 172.0, "cpu_ms": 585.0},
            ]
            (base_run / "offline.jsonl").write_text("\n".join(json.dumps(r) for r in base_rows) + "\n", "utf-8")
            (cand_run / "offline.jsonl").write_text("\n".join(json.dumps(r) for r in cand_rows) + "\n", "utf-8")
            cmp = eh.compare_heldout(vault, base_run, cand_run, mode="offline", freeze_path=freeze_path)
            self.assertEqual(cmp["n"], 2)
            self.assertEqual(cmp["exact_final_matches"], 1)
            self.assertEqual(cmp["candidate"]["overall"]["terms"]["exact_case_word"], 2)
            self.assertEqual(cmp["baseline"]["overall"]["terms"]["exact_case_word"], 1)

    def test_committed_freeze_manifest_privacy(self) -> None:
        manifest_path = HERE / "freeze_manifest.json"
        if not manifest_path.is_file():
            self.skipTest("freeze_manifest.json not yet generated")
        raw = manifest_path.read_text("utf-8")
        data = json.loads(raw)
        self.assertGreaterEqual(len(data["items"]), 30)
        self.assertEqual(data["tuning_overlap_count"], 0)
        self.assertNotIn("C:\\Users", raw)
        self.assertNotIn("AppData", raw)
        for it in data["items"]:
            self.assertNotIn("ref", it)
            self.assertNotIn("terms", it)
            self.assertNotIn("wav", it)
            self.assertEqual(len(it["wav_sha256"]), 64)
            self.assertEqual(len(it["ref_sha256"]), 64)


if __name__ == "__main__":
    unittest.main()
