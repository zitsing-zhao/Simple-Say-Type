# Conditional Latin repair for SenseVoice (candidate, not in the app)

SenseVoice's number formatting (ITN on, needed for punctuation) damages Latin words: `opport`, `parentsent`,
`TypeSscript`. A second pass with ITN off often has them right. This candidate asks for that pass only when the text
shows damage, then changes only the damaged words. Nothing here is built into or called by the app.

| File | |
|---|---|
| `repair.py` | Reference rules, stdlib only |
| `latin_repair.rs` | The same rules for the app, plus the time limit and fallback (`Limits`, `conditional`). Std only |
| `cases.tsv` | 41 repo-written cases that both must pass, some modelled on damage seen in the benchmark |
| `score.py`, `summary.json` | Text-only scoring of existing transcripts, and its result (totals only, no transcripts) |
| `test_repair.py` | Unit tests, no benchmark data needed |

## Rules

A word is suspect if it is (1) `stutter`: 3+ letters said twice, (2) `shape`: letters English does not combine,
(3) `embedded`: a lower-case word, or a two-letter acronym, next to Chinese, or (4) `short_name`: a capitalised word of
2-4 letters inside a sentence. No suspect, no second pass.

A suspect is replaced only if the second pass has, at the same place, the word with a repeat removed, a cut-off end
added, or up to two lost letters restored; for a misshapen word, also a close spelling. Replacement is one word for one
word, so digits, punctuation, spaces and Chinese cannot change. Never touched: acronyms (except `AP` to a spelled-out
`a p i`), number, date and currency words, anything joined to a digit, currency sign, path, address or version, and
changes that only add an ending (`commit` / `commits`, `can` / `cannot`). The first pass is returned whole if the second
is empty, agrees on less than 70% of the other words, or brings in another script.

## Result on the development clips

**In-sample.** The rules were written while looking at these 136 clips; expect less on new speech.

| | First pass (now) | `score.py` repair | Wave 1 guarded | Candidate |
|---|--:|--:|--:|--:|
| Second pass needed | - | 93 (any Latin) | 93 | **50 (37%)** |
| Error %, all | 8.95 | 8.40 | 8.33 | **8.29** |
| Error %, mixed talk / mixed tech | 11.44 / 9.35 | 9.32 / 7.48 | 9.32 / 6.54 | 9.11 / 7.48 |
| Error %, read English / read Chinese | 9.63 / 5.41 | 9.80 / 5.41 | 9.80 / 5.41 | 9.47 / 5.41 |
| Clips better / worse / same | - | 19 / 6 / 111 | 19 / 4 / 113 | **17 / 1 / 118** |
| Terms of 36, normalized (letters only) | 19 | 25 | 27 | 25 |
| Terms of 36, whole word, any case | 16 | 19 | 22 | 21 |
| Terms of 36, exact case | 12 | 12 | 15 | **16** |

- Need by set: mixed talk 26 of 30, mixed tech 8 of 8, tech English 6 of 8, read English 6 of 30, read Chinese 3 of 30,
  talk English 1 of 15, talk Chinese 0 of 15. **For someone who mixes languages it is nearly every dictation.**
- 23 clips were edited; in 5 the error count stayed the same (one wrong word for another, or a gain the scorer hides).
- The one loss is `memo` to `memory`. A word that is whole but looks cut off cannot be told apart without a dictionary.
  With the reference text as a perfect first pass, this is also the only wrong edit in 136.
- Applied to the app's own VAD-trimmed first pass (`offline-sv`): 53 need it, 17 better, 1 worse, 9.26% to 8.60%. Its
  second pass is from the untrimmed clips, so this is only a stand-in.
- `embedded` carries most of the gain and all of the loss, and is the most frequent trigger. See the trigger table that
  `score.py` prints.

## Time limit and cancellation

**A running SenseVoice pass cannot be stopped.** transcribe-cpp 0.1.3 checks the cancel token once, before the encoder
starts. So a deadline cannot be kept by cancelling, only by not starting:

- Estimate: the first pass over the same chunk, plus a fifth. It includes a model load if there was one, which errs
  towards skipping.
- After the stop key: start only if time since the key plus the estimate fits `after_key`.
- In a pause: start only if the estimate fits `in_pause`. If the key comes right after the start, the user waits for all
  of it, so begin with `in_pause = after_key` and raise it only on measurements.
- Esc or a newer session: checked before the pass and again after it. If one is running it ends by itself; it holds the
  model for at most the admitted time, and the next dictation waits for that.
- Skipped, failed, stale or doubtful: the first pass is the result. The step has no error to return.

Estimate from existing decode times, **not a measurement**, with nothing saved by pauses: 400 ms admits 38 of 53 passes
(12 better, 1 worse), 700 ms admits 52 (17 better, 1 worse).

## Where it would go in the app

Final text only, one chunk at a time, before chunks are joined and before vocabulary, Polish or Voice Edit see it.

1. Copy `latin_repair.rs` and `cases.tsv` to `client/src-tauri/src/models/`, add the module.
2. `gguf_asr.rs`: a `second_pass(model_id, language, samples)` that locks `CACHE`, requires the same loaded model with
   `arch == "sensevoice"` and `supports_itn`, and runs with the same language and tail padding but `Itn::Off`. **Do not
   route it through `with_gpu_fallback` or `ensure_loaded`:** a failed optional pass must not switch the app to the CPU
   or load a model.
3. `local_stream.rs`, `DecodeOutput`: add the decode duration, and give `Decoder::finalize` the whole output. Cached
   chunks then keep their own estimate.
4. `EngineDecoder::finalize`: after `restore_punctuation`, call `latin_repair::conditional`. `Progress::decode_final`
   already runs it once per chunk, in a pause or at the end, and reuses the result at the key. `finalize` must not
   return `ABORTED` because of a repair: `finish` would lose the text.
5. `Shared`: add the time of the stop key, set in `request_finish` before `finishing`.
6. Esc after the key: `local_stream_finish` takes the session out of `ACTIVE`, so the `local_stream_cancel` that
   `LocalProvider.cancel()` sends finds nothing. Keep the finishing session's `Shared` reachable by id, or `stale` can
   never be true at that point.
7. Behind an off-by-default setting. Log the outcome and times, never the words.

Leave captions, `local_asr.rs` (whole recordings and files), other models and cloud providers alone. Open: chunks that
are finalized while the user is still talking are up to 20 s long and will mostly exceed `in_pause`.

## Before it is switched on

- Accuracy on the independent held-out set, unchanged rules: fewer errors on mixed speech, no more on English-only and
  Chinese-only, and no changed digit, date or amount. Both passes must come from the app's own VAD-trimmed chunks.
- Latency on an idle PC: key to final text with and without it, p50 and p95, share of passes admitted, Esc during a
  pass, and the next dictation started right after Esc.
- Not covered by the data: people dictating technical terms (those 16 clips are synthetic speech), spoken currency and
  ISO dates, other Latin-script languages, slow PCs.

## Run

```powershell
python -I -m unittest discover -s benchmarks/wave3/repair -p "test_*.py"
uv run --offline --with numpy,whisper-normalizer,cn2an,zhconv python -I benchmarks/wave3/repair/score.py --work "$env:TEMP\sst-asr-bench" --pairs "$env:TEMP\sst-repair-pairs.tsv"
rustc --edition 2021 --test -o "$env:TEMP\latin_repair_test.exe" benchmarks/wave3/repair/latin_repair.rs
$env:LATIN_REPAIR_PAIRS = "$env:TEMP\sst-repair-pairs.tsv"; & "$env:TEMP\latin_repair_test.exe"
```

`--first` and `--second` name other transcript files in `DIR/out`. The pairs file holds corpus text: keep it out of Git.
