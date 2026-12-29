# Probe for validating the repair candidate

Runs the app's own recognizer with the second pass on exactly the chunks the app finalizes. The rules are those frozen
in `718c0f4`; the probe adds files and changes none. **Not compiled or run yet:** it has only been parsed, its
manifest resolved. An earlier version of the scorer was tried on made-up files; the repeat checks and the Rust tests have
not been run.

`Cargo.toml` here uses the `build.rs`, harness and locked dependencies of `benchmarks/asr/sensevoice-runner`, so the
recognizer is extracted from `client/src-tauri` of the same checkout. The app's own `EngineDecoder` runs unchanged;
`probe.rs` only stands in front of two engine functions it calls. In `restore_punctuation`, called with the samples and
text of a final chunk, the second pass gets the same slice, loaded session, language setting and 300 ms tail padding,
with ITN off. A chunk whose samples had no first pass is an error.

Because the decoder is not wrapped, methods that a later app revision adds to its trait, such as `early_preview_cuts` in
`c849499`, keep the app's value. On `093a267` the method does not exist and nothing refers to it. If either engine
function changes its signature the build fails; if the app stops finalizing through it the run stops with a message.

| Mode | Second pass | Use |
|---|---|---|
| `pair` | On every chunk, no limits, all audio decoded after the end | Accuracy, and first against second pass time. Not a latency test |
| `gated` | `latin_repair::conditional` with the given limits, audio fed in real time | Key to final text, share of passes started |
| `gated`, both limits 0 | Never | Control for the row above |

## Build

Needs Rust, Visual Studio Build Tools and CMake on `PATH`. In a separate worktree, with the build outside it:

```powershell
git worktree add --detach D:\path\probe <commit>; Set-Location D:\path\probe\benchmarks\wave3\repair
git diff --exit-code 718c0f4 -- repair.py latin_repair.rs cases.tsv score.py    # must be empty
git diff --exit-code 093a267 -- ../../../client/src-tauri                       # must be empty
cargo build --release --locked --offline --target-dir D:\path\probe-target
```

Drop `--offline` if crates are missing and downloads are allowed. Before the first run, the tests that need no model:

```powershell
rustc --edition 2021 --test -o D:\path\ledger_test.exe ledger.rs; D:\path\ledger_test.exe
cargo test --release --locked --offline --target-dir D:\path\probe-target
python -I -m unittest discover -s . -p "test_*.py"
```

### Together with the preview change (`c849499` or later)

Use a second worktree and a second target folder, and take only this folder from the probe commit:

```powershell
git worktree add --detach D:\path\probe-combined c849499; Set-Location D:\path\probe-combined
git checkout <probe commit> -- benchmarks/wave3/repair
git diff --exit-code c849499 -- client                                          # must be empty
Set-Location benchmarks\wave3\repair
cargo build --release --locked --offline --target-dir D:\path\probe-combined-target
```

1. The first output line must say `"early_preview_cuts": true` here and `false` for `093a267`. If a later revision
   renames the method it says `false` too: then look at the app source. The value the app uses is right either way.
2. `pair` has no previews, so its texts must be the same in both builds.
3. Run `control` and `gated` again with this build and compare them only with each other. `preview_cuts` should be
   above 0 on clips of 6 s or more with short breaks; if it is 0 everywhere, the combination has not been tested.

## Run

The manifest has one clip per line, tab-separated: id, WAV path (16 kHz, mono, 16-bit), language, phrases joined by
`|` (may be empty). The language column is only for scoring; both passes use `--language`, default `auto` like the app.
`SST_BENCH_MODELS` is the folder that holds `sensevoice-small-gguf`. CPU, 4 threads. Run one program at a time on an
idle PC; `gated` takes as long as the audio.

```powershell
$env:SST_BENCH_MODELS = "D:\path\models"; $exe = "D:\path\probe-target\release\sensevoice-probe.exe"; $out = "D:\path\out"
& $exe pair  --manifest m.tsv --out $out\pair.jsonl
& $exe pair  --manifest m.tsv --out $out\fail.jsonl --fail-second        # every clip must fall back to the first pass
& $exe gated --manifest m.tsv --out $out\control.jsonl --after-key-ms 0 --in-pause-ms 0
& $exe gated --manifest m.tsv --out $out\gated.jsonl --after-key-ms 400 --in-pause-ms 400
uv run --offline --with numpy,whisper-normalizer,cn2an,zhconv python -I score_probe.py --meta meta.json --pair $out\pair.jsonl --gated $out\gated.jsonl --control $out\control.jsonl --json $out\probe.json
```

Score `fail.jsonl` with `--pair` too: "failed" must equal the number of chunks and every clip must be unchanged. The
400 ms are an example; fix the limits before looking at results. Repeat `control` and `gated` in alternating order, since
normal variation can be as large as their difference. The output files hold transcripts: keep them out of Git.

## Output

First line: run settings and backend. Then one line per clip, all times measured in ms.

- `pair`: `first`, `second`, `repaired` (chunks joined by the app's function; `second` is null if a pass failed) and
  `chunks` with both texts, both times, `suspects`, and `error`. The program stops if `first` is not the app's result.
- `gated`: `text` (what the app would return), `final_ms` (key to final text) and `passes`, one per finalized chunk:
  `outcome`, `first_ms`, `second_ms` (null if not started), `key_to_start_ms` and `key_to_end_ms` (null if the key had
  not been pressed yet), and `preview_cuts`. A chunk finalized in a pause and then extended appears as two different
  chunks; `text` has only the last.
- Both: `input` and `repeat` per chunk, see below.

`score_probe.py` first checks that `repair.py` gives the module's result for every chunk, that failed and skipped passes
left the text alone, and that only words changed. It stops if not.

## Chunks finalized twice

`Progress` keeps the finalized text in its cache but remembers only the last finalized range. From reading the code, not
seen in a run, this can finalize a chunk again, with text that is already repaired:

1. Pause: chunk A is finalized, its cache entry now holds the repaired text.
2. Speech resumes; at a short pause the chunk is A plus the new speech, still under 20 s, and that is finalized.
3. Speech resumes before the pause is long enough to end the segment. The segment grows, A plus it exceeds 20 s, and
   the split gives exactly A back. A comes from the cache but is no longer the last finalized range.

Step 2 needs two rounds of the worker within roughly half a second, so it may be rare. `README.md` step 4 ("already runs
it once per chunk") is therefore not always true. Before the app uses the repair, "finalized" has to be kept per cache
entry; the probe only measures.

Every finalization is compared with the recorded decodes of the same samples (`ledger.rs`):

- `input`: `Raw`, exactly what such a decode returned; `AlreadyFinal`, what an earlier finalization returned; `Unknown`,
  neither, and the scorer stops.
- `repeat`: `Certain` if the text is `AlreadyFinal`, or if these samples were finalized as often as they were decoded
  before. `Possible` if they were finalized before but also decoded again: equal samples can be another time range (a
  looped recording, digital silence), and the app does not pass the range on. Otherwise `No`.

`gated` still runs a repeat, because the app would, and the scorer reports repeats and their cost apart. In `pair` a
certain repeat makes the file unusable. The tests in `probe.rs` drive the app's cache through A, A plus more, A, and
through two equal ranges. For a run with a chance of the real sequence, add a clip with about 8 s of speech, 2 s of
silence, 9 s of speech, 0.7 s of silence and 9 s of speech; `repeats` at 0 there does not prove it cannot happen.

## Reading it

- **`after_key` is a budget from the key press, not an allowance for the second pass.** Everything after the key counts:
  the end of a decode that was running, the first pass of the last chunk, earlier chunks. The second pass starts only if
  the time already gone plus its estimate fits.
- **So a small budget does little without a pause before the key.** If the first pass starts at the key, both have to
  fit: about 2.2 times the first pass. On the old decode times that is 1 of 53 passes at 400 ms, 36 at 700 ms and 46 at
  1000 ms (estimate). **The figures in `README.md` (38 of 53 at 400 ms, 52 at 700 ms) left the first pass out** and are
  the most that could start if it had already finished in a pause.
- **It is not a hard bound.** The estimate is the first pass + 20%, and a started pass cannot be stopped. A pass started
  in a pause just before the key is held to `in_pause` only. The scorer reports how often the estimate was too low and
  how many passes ended past the limit.
- Accuracy comes from `pair`. `gated` shows how much of it survives the limits.
- `pair` plans chunks over the whole recording. Up to 20 s of audio that is what the app does live; beyond that, live
  chunk edges can differ slightly.
- The error rate hides capitals, punctuation and number format. The frame check covers all but capitals.
- Not covered: Esc during a pass, the next dictation right after it, GPU, slow PCs, caption delay during a pause pass.
