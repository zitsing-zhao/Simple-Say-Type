# Wave 3 Round 2: Local GGUF Model Comparison Harness

Minimal, reproducible comparison harness for Simple Say Type Windows (`0.4.0-alpha.2.1`, commit `093a267`) comparing the app's production GGUF + streaming backend across:

- **SenseVoice Small Q8_0 (CPU)** — `sensevoice-small-gguf` (`en`, `zh`, `mixed`)
- **Fun-ASR Nano 2512 Q8_0 (CPU)** — `funasr-nano-2512-gguf` (`en`, `zh`, `mixed`)
- **Parakeet Unified EN Q4_K_M (CPU)** — `parakeet-unified-en-0.6b-gguf` (`en` only)

All scripts and runner sources live strictly under `benchmarks/wave3/models`. Held-out accuracy evaluation stays with C; this harness uses only existing public/cached development fixtures (no tuning, no model weights/audio/text corpora in Git, no modifications to real app data).

**Measured Round 2 results (`simulated` provenance):** [RESULTS.md](RESULTS.md) and [summary.json](summary.json).

---

## 1. Pinned Catalog Coordinates (`client/src-tauri/src/models/catalog.rs` @ `093a267`)

Single source of truth: [`catalog_pins.json`](catalog_pins.json).

| Alias | Model ID | Filename | Pinned bytes | SHA-256 | Supported tracks |
|---|---|---|--:|---|---|
| `sv` | `sensevoice-small-gguf` | `SenseVoiceSmall-Q8_0.gguf` | `252,684,608` | `6c759ee4c9748c9b3f7a5a60ca74f0f7e685fb9d45d1378fce7cfd62f59adf29` | Multilingual (`en/zh/mixed`) + English |
| `funasr` | `funasr-nano-2512-gguf` | `Fun-ASR-Nano-2512-Q8_0.gguf` | `891,270,912` | `681caef6df15a2c0e153b40ca7fe4087fdf65751fa5e6fe605d8a75dff969e61` | Multilingual (`en/zh/mixed`) + English |
| `parakeet` | `parakeet-unified-en-0.6b-gguf` | `parakeet-unified-en-0.6b-Q4_K_M.gguf` | `477,274,496` | `a8bf3de2b393bd14ead5a858c3748d5e3b07a20fdeabdd3b498fba4f463fa929` | English only (`en`) |

- **Optional download total (`funasr` + `parakeet`)**: `1,368,545,408` bytes.
- **Approved budget cap**: `1,500,000,000` bytes (`131,454,592` bytes headroom). Enforced by `fetch_models.py` via HTTP Range resume (`.part`) and a persistent cumulative byte ledger (`.wave3-download-ledger.json`).

---

## 2. Host Cache Metadata Snapshot (Metadata-Only Audit, 2026-12-29)

Checked known cache locations via `os.stat` only (zero hashing, zero downloads, zero personal data read):

| Location | Status |
|---|---|
| `%TEMP%\sst-asr-bench\models\sensevoice-small-gguf\SenseVoiceSmall-Q8_0.gguf` | Present, `252,684,608` bytes (exact match) |
| `%LOCALAPPDATA%\com.simplesaytype.app\models\sensevoice-small-gguf\SenseVoiceSmall-Q8_0.gguf` | Present, `252,684,608` bytes (read-only app dir; never modified) |
| `%LOCALAPPDATA%\com.sayit.app\models` | Not found |
| `funasr-nano-2512-gguf` (`Fun-ASR-Nano-2512-Q8_0.gguf`) | Absent in all known caches (`891,270,912` bytes needed in later slot) |
| `parakeet-unified-en-0.6b-gguf` (`parakeet-unified-en-0.6b-Q4_K_M.gguf`) | Absent in all known caches (`477,274,496` bytes needed in later slot) |
| `%TEMP%\sst-asr-bench` fixtures (`offline.tsv`, `live.tsv`, `meta.json`, `audio/`) | Present (FLEURS + ASCEND + synthetic `tech-*` dev fixtures) |

---

## 3. GPU Timing Feasibility (Existing Verified Binaries Only)

**Not feasible without installing an SDK or acquiring external GPU binaries (both prohibited):**

1. `client/src-tauri/Cargo.toml` compiles `transcribe-cpp =0.1.3` on Windows with `default-features = false, features = ["dynamic-backends"]` (CPU-only; no `"vulkan"` or `"cuda"`).
2. Existing verified DLL directories (`%TEMP%\sst-asr-bench\sv\release` and `client/src-tauri/transcribe-libs`) contain only `transcribe.dll`, `ggml.dll`, `ggml-base.dll`, and CPU architecture modules (`ggml-cpu-*.dll`). Neither `ggml-vulkan.dll` nor `ggml-cuda.dll` exists.
3. Neither `VULKAN_SDK` nor `CUDA_PATH` is set in the environment, and the host GPU is an integrated `Intel(R) Arc(TM) Pro Graphics` adapter (no NVIDIA CUDA device).
4. Consequently, all Round 2 timing runs use **CPU (`--accelerator cpu`)**, and `model-runner devices` records the live runtime device probe (`out/devices.json`) to prove the active backend.

---

## 4. Known Behavioral Differences & Limitations

- **Thread count defaults (`gguf_asr.rs::resolve_session_threads`)**: When `SAYIT_ASR_THREADS` is unset (`--threads auto`, app production default), SenseVoice is capped at `4` threads (`SENSEVOICE_MAX_CPU_THREADS`), whereas Fun-ASR Nano and Parakeet use `performance_core_count().clamp(1, 8)` (6 threads on Core Ultra 9 185H). Use `--threads auto` to measure actual app defaults, and optionally `--threads 4` for a matched-thread comparison.
- **Fun-ASR Nano punctuation retry (`gguf_asr.rs::restore_punctuation`)**: Only `arch == "funasr_nano"` performs a second decode pass on tightly VAD-trimmed audio when a final chunk has `>= 12` spoken chars and zero punctuation. Both accuracy and latency naturally reflect this production behavior.
- **SenseVoice-only optimizations**: `300 ms` silence tail padding (`tail_pad_ms`) and post-session CPU session shrinking (`shrink_idle_session` after `>= 6 s` audio) apply only to `arch == "sensevoice"`. Fun-ASR Nano and Parakeet keep their session buffers allocated until unload.
- **Parakeet Unified EN scope**: English-only (`languages = ["en"]`); non-English audio produces empty output. Evaluated strictly on Track B (identical `lang == "en"` offline/live clips) and an English memory clip (`pause3s-en`) shared across all three models.
- **Simulated live pacing**: `model-runner live` feeds 200 ms PCM frames in real time through the app's production `local_stream::worker_loop_with_stats` (measuring `first_partial_ms`, partial cadence, `preview_cuts`, `consolidations`, and stop-to-`final_ms`), without WASAPI capture, overlay paint, or keyboard injection.

---

## 5. Deferred Build, Fetch, Run, and Score Commands (Exclusive Timing Slot Only)

Run **only after the exclusive timing slot is released** (no concurrent builds, downloads, or benchmarks). Keep `$WORK` outside the repository and outside `%LOCALAPPDATA%\com.simplesaytype.app`.

### Step 1: Metadata-only cache check (safe anytime)

```powershell
$WORK = "$env:TEMP\sst-wave3-models"
$FIXTURES = "$env:TEMP\sst-asr-bench"
python -I benchmarks/wave3/models/fetch_models.py inspect --work $WORK
```

### Step 2: Cache-first fetch + resumable budget-capped download + SHA-256 verify

```powershell
# Reuses cached SenseVoice (0 network bytes) and downloads Fun-ASR Nano + Parakeet (1,368,545,408 B <= 1,500,000,000 B cap).
# Prefers official HuggingFace HTTPS with automatic catalog mirror fallback. Re-run to resume cleanly if interrupted.
python -I benchmarks/wave3/models/fetch_models.py fetch --work $WORK --models all --allow-download --source official
python -I benchmarks/wave3/models/fetch_models.py verify --work $WORK --models all
```

### Step 3: Build `model-runner.exe`

```powershell
# Fast path (~15 s): reuse the existing transcribe-cpp C++ build cache in $FIXTURES\sv
# (outputs model-runner.exe alongside sensevoice-runner.exe without overwriting it).
Push-Location benchmarks/wave3/models/runner
$env:CARGO_TARGET_DIR = "$FIXTURES\sv"
cargo build --release --offline
Pop-Location

# Alternative fully isolated target dir (~20 min first CMake build of transcribe-cpp):
# $env:CARGO_TARGET_DIR = "$WORK\target"; cargo build --release
```

### Step 4: Run timed comparison (idle PC, exclusive slot)

```powershell
# Quick smoke check first (16 tech-* clips, ~1-2 min):
uv run --offline --with psutil python -I benchmarks/wave3/models/run.py `
  --work $WORK --fixtures $FIXTURES --runner "$WORK\bin\model-runner.exe" `
  --tag out_smoke --profile smoke --only devices,offline,memory --memory-runs 1 --threads 4

# Primary 4-thread full Round 2 comparison (136 dev offline clips, interleaved live blocks, 3x fresh memory trials):
uv run --offline --with psutil python -I benchmarks/wave3/models/run.py `
  --work $WORK --fixtures $FIXTURES --runner "$WORK\bin\model-runner.exe" `
  --tag out --profile full --threads 4

# Supplementary default-thread (--threads auto) delta for Fun-ASR Nano & Parakeet:
uv run --offline --with psutil python -I benchmarks/wave3/models/run.py `
  --work $WORK --fixtures $FIXTURES --runner "$WORK\bin\model-runner.exe" `
  --tag out_default_threads --profile full --models funasr,parakeet --only devices,offline,memory --memory-runs 3 --threads auto
```

### Step 5: Score accuracy, latency, memory, and first caption / finish

```powershell
uv run --offline --with numpy,whisper-normalizer,cn2an,zhconv python -I benchmarks/wave3/models/score.py `
  --work $WORK --fixtures $FIXTURES --tag out --default-threads-tag out_default_threads `
  --write --write-summary benchmarks/wave3/models/summary.json --write-report benchmarks/wave3/models/RESULTS.md
```

Outputs are written to `$WORK\out\summary.json` and `$WORK\out\REPORT.md` (outside Git).
