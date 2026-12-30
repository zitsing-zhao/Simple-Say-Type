# Wave 4 Windows comparison

From the worktree root in PowerShell, with the existing local dependencies, Wave 3 suite and E2E CPU model installed, build and check offline.

```powershell
& D:/Git/bin/bash.exe benchmarks/wave4/e2e/build.sh
$p = 'D:/python-3.13.2/python.exe'
$d = 'benchmarks/wave4/e2e'
$exe = 'target/release/simple-say-type.exe'
& $p -B "$d/test_harness.py"
& $p -B "$d/run.py" --dry-run --scenario all
```

The two Rust tests run inside the capture engine without launching the app. In Git Bash from the worktree root, run

```bash
export PATH="$HOME/.cargo/bin:/c/Program Files (x86)/Microsoft Visual Studio/2022/BuildTools/Common7/IDE/CommonExtensions/Microsoft/CMake/CMake/bin:$PATH"
export CARGO_TARGET_DIR="$(pwd -W)/target" CARGO_BUILD_JOBS=5
export SST_TEST_APP_ID=com.simplesaytype.e2e SST_TEST_AI_URL=http://127.0.0.1:8978
cargo test --manifest-path client/src-tauri/Cargo.toml --locked --offline wav_through_engine
git restore --worktree -- client/src-tauri/gen/schemas
```

## Runs

The standalone idle check is minimized. It supplies a nonexistent WAV path so even an accidental recording request cannot open a device. It creates no target and sends no input. `idle.csv` records this check with the integrated recorder at `16fe5e1`, 30 seconds from launch and 5 seconds after explicit model unload. Both rows require the registered recorder, tray, zero Tauri windows, zero WebView2 descendants and normal exit via the existing quit probe.

```powershell
& $p -B "$d/idle.py" $exe
```

**Reserve the desktop first.** The following commands take focus, send F13/F14 and exercise real clipboard paste with restoration enabled. Close Simple Say Type and SayIt before the run. The harness refuses other instances and non-E2E builds, requires 15 seconds of idle time, and aborts on physical keyboard/mouse input or unexpected target focus loss. It seeds only the E2E profile, starts minimized, checks the actual `runtime_mode` and recorder registration before each trial, and binds its own mock on 127.0.0.1 port 8978. Use a fresh results directory each time.

```powershell
& $p -B "$d/run.py" --live --exe $exe --scenario fast --out target/w4-fast
& $p -B "$d/run.py" --live --exe $exe --scenario parity --out target/w4-parity
```

* `fast` takes an estimated 10 minutes for `latency`, `reliability` and `resources`. `raw` and `smart` each select just one latency style, 10 trials per mode on Wave 3 short-abrupt/en-0.
* `parity` takes an estimated 45–50 minutes for `parity-raw` and `parity-light`. The 40 SHA-256 verified clips from `%TEMP%/sst-wave3-baseline/suite` total 564.41 seconds per pass. Compare complete EDIT strings including whitespace, with no normalization. `all` includes both groups.
* The individual reliability selectors are `opening` (release during an 850 ms open delay), `second-key` (tap, then press again to stop), `cancel` (short release with tap-to-toggle off), `target-changed`, `target-closed`, `gap` (850 ms after packet one), `ai-error` (503), `ai-slow` (4 seconds), `ai-never`, `edit`, `edit-keys` (the same with the real Right Alt + Space, no window menu may open), `selection-moved` and `password`. Other trials hold the key until clip end. Physical Esc, bare Right Ctrl and real shortcut conflicts still need a person.

`--scenario` takes several names separated by commas, for example to finish an interrupted run.

`--scenario cloud` (about 3 minutes, native only) covers cloud speech with a loopback service on port 8979, never the real one or a real key: `qwen` in each style, `qwen-refused` (401), `qwen-drop` (connection lost while speaking), `qwen-silent` (no answer after the stop), `qwen-cancel`, `qwen-edit` (Voice Edit with the real keys, Alt let go first) and `qwen-resources`. Each run starts with the local model unloaded, and the three failures must insert the local model's text.

Results from 2026-12-30 (`results/cloud1.csv`, `results/cloud1-local.csv`, fake service with 0.25 s of delay, so the times show the app's own share only): all 14 cloud and 23 local runs passed. Private memory with cloud speech on was 3.7 MiB idle, 16 MiB recording and 9.7 MiB 25-30 s after a dictation; with the local model 249, 448 and 257 MiB. Stop to text took 0.66-0.72 s after a refused or lost connection and 4.2 s when the service never answered, both with a 0.25 s AI request.

`results/alpha6.csv` (0.4.0-alpha.6, native only) joins several runs, because physical input or another program's window stopped three of them. Its failed rows are those stops; every case also has a passing run.

## Reading the results

Mode order alternates AB/BA per pair. Consecutive trials with the same mode and style can share a warmed process within latency or parity. The app reads `runtime.nativeEnabled` at startup. Both microphone settings are empty. The page uses direct Windows capture with browser fallback blocked. The WAV backend feeds the normal sink at 48 kHz mono float in 10 ms packets, continuing with silence. Smart and Light use a 250 ms local echo of the ASR input, so a canned answer cannot mask transcription differences. Voice Edit returns EDITED for the selected word. This measures neither hardware latency nor real AI quality.

`runs.csv` retains failed attempts, event counts, exact comparisons, text hashes and timings. There are no automatic retries. `summary.csv` includes failure counts and median, nearest-rank p90 and maximum over successful observations. Missing metrics stay blank. A safety abort ends the plan. Inspect any skipped trials before interpreting a partial file.

The Python key timestamp immediately precedes injection. The E2E-only `wave4-timing.jsonl` appends PID, event and QPC ticks only. The first caption and ASR final are decoder results before display or polish. Insertion is stamped before WM_PASTE, EM_REPLACESEL or the Ctrl+V fallback. The target records the first synchronous EN_CHANGE on the same clock, counts subsequent changes and watches a decoy when focus moves. Duplicate detection is bounded by the observation interval, extended for delayed and hanging replies.

Resource rows sum current process-tree private bytes and working set separately. CPU time is user plus kernel over the sample interval, with 100% equal to one logical core. A lost sampled member invalidates that CPU interval. Processes born and gone between snapshots cannot be counted. Loaded idle and post-insert samples end around 30 seconds, with a 2-second recording interval and 5 seconds after explicit unload. Reload runs from the new key to the shared model-ready mark. This bypasses the idle timer and leaves the OS file cache warm.
