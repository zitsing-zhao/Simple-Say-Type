# Wave 3 Disjoint Held-Out Evaluation Suite (Frozen Pre-Candidate)

Frozen at commit `093a267` (`0.4.0-alpha.2.1`) **before** any Wave 3 candidate models or repair/streaming changes are evaluated.

## Privacy & Disjointness Policy

- **Zero overlap with tuning data**: Verified `tuning_overlap_count = 0` against all 136 tuning clips in `sst-asr-bench` (`meta.json`), checking both audio stems and reference text SHA-256 hashes. No tuning clips or recombinations are used.
- **Private from tuning agents**: Raw held-out prompts, reference transcripts, target term lists, and WAV files are stored strictly outside Git in a local private vault (verified by SHA-256). Only hash-only metadata ([`freeze_manifest.json`](freeze_manifest.json)), aggregate `093a267` anchor metrics ([`baseline_anchor.json`](baseline_anchor.json)), and the verification/evaluation harness ([`evaluate_heldout.py`](evaluate_heldout.py)) are committed.

## Split Provenance (`44` clips, `436.03` s)

| Bucket | Clips | Audio s | Language | Source Provenance |
|---|--:|--:|---|---|
| `heldout-read-en` | 12 | 129.3 | `en` | Unused FLEURS `en_us` test clips from local archive (`en_us.part.tgz`), disjoint sentence IDs & stems |
| `heldout-read-zh` | 12 | 166.5 | `zh` | Unused FLEURS `cmn_hans_cn` test clips from local archive (`cmn_hans_cn.part.tgz`), disjoint sentence IDs & stems |
| `heldout-code-en` | 6 | 33.2 | `en` | New local Windows SAPI synthetic prompts (`Microsoft Zira Desktop`, rates `0` and `+1`), 18 code terms/acronyms |
| `heldout-code-mixed` | 6 | 42.4 | `mixed` | New local Windows SAPI synthetic prompts (`Microsoft Huihui Desktop`, rates `0` and `+1`), 14 code terms/acronyms |
| `heldout-numdatecurr-en` | 4 | 32.9 | `en` | New local Windows SAPI synthetic prompts (`Microsoft Zira Desktop`, rates `0` and `+1`), numbers/dates/currency/versions |
| `heldout-numdatecurr-zh` | 4 | 31.8 | `zh` | New local Windows SAPI synthetic prompts (`Microsoft Huihui Desktop`, rates `0` and `+1`), numbers/dates/currency/versions |

Frozen bundle hashes (see [`freeze_manifest.json`](freeze_manifest.json)):
- `wav_bundle_sha256`: `2a678ef35ba3fc8d59e7c5b8ca2470389ea22f47ba78372b2d879b5b2a560b31`
- `ref_bundle_sha256`: `fc1d7c0e5a5645b7d1fe016a1746e2709bc08f6451c48a609f6ceed26cd173ba`

## Frozen `093a267` Offline Baseline Anchor (Aggregate Only)

Measured with the isolated `093a267` release `sensevoice-runner` (CPU, 4 threads, `language=auto`, `offline` pass: `22.2 s` wall, `1.2%` preflight CPU, `2.8%` mean / `10.0%` max other CPU, `contaminated=False`).

| Bucket | n | Ref tokens | Error % | CPU ms/s | Decode p50 / p95 ms | Terms (sq / w-ci / exact) |
|---|--:|--:|--:|--:|--:|---|
| `heldout-read-en` | 12 | 272 | 1.84% | 180.4 | 463.0 / 722.4 | — |
| `heldout-read-zh` | 12 | 461 | 4.99% | 141.2 | 498.7 / 679.6 | — |
| `heldout-code-en` | 6 | 73 | 17.81% | 212.1 | 309.1 / 349.7 | 11/18 / 8/18 / 7/18 |
| `heldout-code-mixed` | 6 | 122 | 8.20% | 204.0 | 377.6 / 443.8 | 10/14 / 9/14 / 8/14 |
| `heldout-numdatecurr-en` | 4 | 45 | 15.56% | 202.1 | 451.9 / 469.3 | — |
| `heldout-numdatecurr-zh` | 4 | 126 | 0.00% | 209.7 | 439.8 / 502.4 | — |
| **Overall** | **44** | **1099** | **5.28%** | **173.9** | **436.8 / 703.6** | **21/32 / 17/32 / 15/32** |

Surface preservation (`093a267` offline): terminal punctuation `44/44`, English initial cap `22/22`, Arabic digits `14/14`, currency markers `4/4`.

## Validation Gaps (Explicit)

1. **Synthetic voice diversity**: Only two Windows desktop SAPI voices (`Microsoft Zira Desktop` en-US, `Microsoft Huihui Desktop` zh-CN) are installed on this host. Synthetic code/acronym and number/date/currency buckets therefore lack multi-speaker human accents, background noise, and spontaneous disfluencies.
2. **Spontaneous code-switching**: Unused FLEURS archives provide clean read speech (`en_us`, `cmn_hans_cn`). No new spontaneous human code-switching recordings (e.g. additional ASCEND test rows) were downloaded in Round 1 due to the no-download policy.
3. **Vault locality**: Because raw held-out WAVs and prompts are kept private outside Git, future paired comparisons must run on a host with the matching local vault verified against [`freeze_manifest.json`](freeze_manifest.json).

## Verify & Run Paired Comparison

```powershell
# 1. Verify vault integrity and zero overlap with tuning assets
python -I benchmarks/wave3/heldout/evaluate_heldout.py verify `
    --vault-dir "$env:TEMP\sst-wave3-heldout" `
    --assets "$env:TEMP\sst-asr-bench"

# 2. Run candidate runner on the frozen held-out set (offline or live)
python -I benchmarks/wave3/heldout/evaluate_heldout.py run `
    --vault-dir "$env:TEMP\sst-wave3-heldout" `
    --assets "$env:TEMP\sst-asr-bench" `
    --runner-dir "$env:TEMP\sst-wave3-builds\candidate" `
    --out-dir "$env:TEMP\sst-wave3-heldout\runs\candidate" `
    --mode offline

# 3. Paired comparison against frozen 093a267 baseline
uv run --offline --link-mode=copy --with numpy,whisper-normalizer,cn2an,zhconv python -I `
    benchmarks/wave3/heldout/evaluate_heldout.py compare `
    --vault-dir "$env:TEMP\sst-wave3-heldout" `
    --baseline-run "$env:TEMP\sst-wave3-heldout\runs\093a267" `
    --candidate-run "$env:TEMP\sst-wave3-heldout\runs\candidate" `
    --mode offline

# 4. Unit tests (includes freeze-manifest privacy check)
python -I -m unittest discover -s benchmarks/wave3/heldout -p "test_*.py" -v
```
