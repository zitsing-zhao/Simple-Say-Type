# Probe for validating the repair candidate

Runs the app's own recognizer with the second pass on exactly the chunks the app finalizes. The rules are those frozen
in `718c0f4`; the probe adds files and changes none. **Not compiled or run yet:** it has only been parsed, its
manifest resolved, and the scorer tried on made-up files.

`Cargo.toml` here uses the `build.rs`, harness and locked dependencies of `benchmarks/asr/sensevoice-runner`, so the
recognizer is extracted from `client/src-tauri` of the same checkout. `probe.rs` wraps the app's decoder at `finalize`,
the call that receives the samples and text of a final chunk. There the second pass gets the same slice, loaded
session, language setting and 300 ms tail padding, with ITN off. A chunk whose samples had no first pass is an error.

| Mode | Second pass | Use |
|---|---|---|
| `pair` | On every chunk, no limits, all audio decoded after the end | Accuracy, and first against second pass time. Not a latency test |
| `gated` | `latin_repair::conditional` with the given limits, audio fed in real time | Key to final text, share of passes started |
| `gated`, both limits 0 | Never | Control for the row above |

## Build

Needs Rust, Visual Studio Build Tools and CMake on `PATH`. In a separate worktree, with the build outside it:

```powershell
git worktree add --detach D:\path\probe <commit>; Set-Location D:\path\probe\benchmarks\wave3\repair
git diff --exit-code 718c0f4 -- repair.py latin_repair.rs cases.tsv score.py ../../../client/src-tauri/src   # must be empty
cargo build --release --locked --offline --target-dir D:\path\probe-target
```

Drop `--offline` if crates are missing and downloads are allowed.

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
their difference is about as large as normal variation. The output files hold transcripts: keep them out of Git.

## Output

First line: run settings and backend. Then one line per clip, all times measured in ms.

- `pair`: `first`, `second`, `repaired` (chunks joined by the app's function; `second` is null if a pass failed) and
  `chunks` with both texts, both times, `suspects`, and `error`. The program stops if `first` is not the app's result.
- `gated`: `text` (what the app would return), `final_ms` (key to final text) and `passes`, one per finalized chunk:
  `outcome`, `first_ms`, `second_ms` (null if not started), `key_to_start_ms` and `key_to_end_ms` (null if the key had
  not been pressed yet). A chunk finalized in a pause and then extended appears twice; `text` has only the last.

`score_probe.py` first checks that `repair.py` gives the module's result for every chunk, that failed and skipped passes
left the text alone, and that only words changed. It stops if not.

## Reading it

- **The limit is a target, not a cap.** Admission uses an estimate (first pass + 20%), and a started pass cannot be
  stopped. The scorer reports how often the estimate was too low and how many passes ended past the limit.
- Accuracy comes from `pair`. `gated` shows how much of it survives the limits.
- `pair` plans chunks over the whole recording. Up to 20 s of audio that is what the app does live; beyond that, live
  chunk edges can differ slightly.
- The error rate hides capitals, punctuation and number format. The frame check covers all but capitals.
- Not covered: Esc during a pass, the next dictation right after it, GPU, slow PCs, caption delay during a pause pass.
