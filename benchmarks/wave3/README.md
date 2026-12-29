# Wave 3: SenseVoice streaming and Latin repair

Start here. Some files below were written before later results and are kept unedited.

## Final reports

| Report | Result |
|---|---|
| [`baseline/ROUND2_323AF62_COMPARISON.md`](baseline/ROUND2_323AF62_COMPARISON.md) | Preview scheduling `323af62` against `093a267`, shipped in 0.4.0-alpha.3 |
| [`heldout/REPAIR_EVAL.md`](heldout/REPAIR_EVAL.md) | Latin repair on 44 unseen clips: no error or term gain. **Not in the app** |
| [`models/RESULTS.md`](models/RESULTS.md) | SenseVoice, Fun-ASR Nano and Parakeet, CPU only, on the Alpha 2.1 code (`093a267`) |

`baseline/ROUND2_COMPARISON.md` measures the earlier `d3f3378`. `baseline/RESULTS.md` is the `093a267` baseline.

## Reading the streaming numbers

- CPU time per second of audio fell 17.9% overall and 23.5% pooled over the six long clips (target 30%). p95 from the
  ASR finish request to the final recognition result (not end of speech, not desktop paste) went from 539 to 376 ms.
  First-caption median 554 to 559 ms, essentially unchanged. All 40 finals are unchanged.
- 40 public and synthetic clips, long ones composed, one run each, CPU only, runner only. No desktop app, microphone or
  GPU. The 30 ms feed is simulated, on 2 clips, and one of them finished later (1,050 to 1,130 ms).
- **Decode work is not decode plus finalize.** For SenseVoice `finalize` runs no model, so its audio span is not
  inference. Use decode amplification (8.88x to 6.90x). The "10.05x" and "940 / 78 model calls" rows in `RESULTS.md`
  count those spans.

## Repair (experimental, frozen)

`repair/` holds the rules as frozen in `718c0f4` and the probe from `5ce692f`. Do not tune them on the held-out set.

- "400 ms admits 38 of 53 passes" in `repair/README.md` was an estimate. Measured with a 400 ms budget on the held-out
  code clips: 0 of 24 observations started a second pass (14 had no time, 10 had no suspect word).
- "Not compiled or run yet" in `repair/PROBE.md` is out of date: `REPAIR_EVAL.md` reports the build, tests and runs.
- The held-out audio and transcripts are in a local vault outside Git; only hashes and totals are here.

## Model comparison (no model changed)

`models/RESULTS.md` is a CPU-only baseline on `093a267` (0.4.0-alpha.2.1), so it does not include the Alpha 3 preview
scheduling. It uses development fixtures, not the held-out set, and simulated 200 ms frames. Alpha 3 adds, bundles,
downloads and switches no model.
