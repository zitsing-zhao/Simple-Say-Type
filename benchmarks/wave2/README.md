# Windows Wave 2 Validation Plan (`0.4.0-alpha.2`)

Concise, runnable QA plan and offline synthetic checker for **Balanced Wave 2** (Windows native capture via `native_capture_*` + Rust-to-Rust direct streaming into `local_stream` with no PCM IPC).

> **Scope & constraints:** QA artifacts only. No app/runtime edits, no builds, no downloads, no timing runs, standard library only (`Python 3.9+`). All offline checks use synthetic signals and mock traces (`provenance: "simulated"`). Real microphone / WASAPI hardware validation is tracked separately (`provenance: "real_hardware"`).

---

## 1. B/C Boundary Contract Under Test

| Surface | Owner | Contract to verify |
|---|---|---|
| `native_capture_list_devices`, `native_capture_start`, `native_capture_stop`, `native_capture_ack` | B (`client/src-tauri/src/commands/native_capture.rs` + Windows module) | Reused on Windows with existing `nativeCapture.ts` types/arg names; `native_capture_start` extended with optional `streamSessionId` (`stream_session_id: Option<u64>`). macOS behavior unchanged. |
| `crate::models::local_stream::feed_native(session_id: u64, pcm: &[i16]) -> Result<bool, String>` | C (`client/src-tauri/src/models/local_stream.rs`) | `pub(crate)`. Called by B's worker with mono 16 kHz `i16` frames when `stream_session_id` is `Some`. Returns `Ok(false)` when session is stale/closed; B stops capture safely. |
| Direct-mode Channel protocol | B → C (`nativeCapture.ts`, `audio.ts`, `RecorderOrchestrator.ts`) | **Zero PCM sent to JS.** B emits `{ type: "level", samples, rms, finishedSpeaking }` per emitted block (`samples` = block length, `rms` in `0..1`, `finishedSpeaking` mirrors `trailingQuiet.ts`), plus existing `error` / `lost` / `end`. C ACKs on `level`. |
| Stop & drain ordering | B + C | B drains all buffered PCM + resampler tail into `feed_native` before `native_capture_stop` resolves, returning `NativeCaptureStats` with authoritative `outputSamples`. C awaits `stopCapture()` before `local_stream_finish`. |
| Eligibility & fallback | C (with B error codes) | Browser `getUserMedia` fallback when ineligible or setup fails **before** recording. Never silently switch a selected mic. Never retry after permission denial (`NotAllowedError`). |

---

## 2. High-Risk V3 / Alpha 1 Assumptions & Concrete Test Hooks

Audited against `bd5a55d` (Alpha 1):

| # | Existing V3 / Alpha 1 Assumption | Failure Mode in Wave 2 Direct Mode | Concrete Test Hook |
|---|---|---|---|
| **R1** | `RecorderOrchestrator` counts `audioSentSamples` and marks `firstPcm` / `beginListening('first_pcm')` only in `onPCMFrame` (`RecorderOrchestrator.ts:2177-2196`). | In direct mode no PCM reaches JS: `audioSentSamples` stays `0`, triggering `< 0.5s` discard on every run and stalling ready chime for `LISTENING_START_MAX_WAIT_MS` (1500 ms). | **C Vitest hook:** Mock `native_capture_start` emitting only `{type:'level', samples:480, rms:0.2, finishedSpeaking:false}` (no `ArrayBuffer`); assert `beginListening` fires on first level, `audioSentSamples` tracks `level.samples` / `stats.outputSamples`, and run is not discarded. |
| **R2** | `BufferedProvider` computes `durationSec` from `pcmBuffers` and `LocalProvider.processAudio` falls back to `localTranscribeRaw(pcm)` if `finishStream()` returns `null` (`LocalProvider.ts:111-125`). | `pcmBuffers` is empty in direct mode: `durationSec` becomes `0` (breaking `aiMinDurationSec` policy & history duration), and fallback `localTranscribeRaw(empty)` silently fails or produces empty text. | **C Vitest hook:** Run `LocalProvider` in direct/no-PCM mode; assert `durationSec` uses authoritative `outputSamples / 16000`, `local_stream_feed` is never invoked, and stream failure does not call `localTranscribeRaw` with 0-byte PCM. |
| **R3** | `RecorderOrchestrator` archives `recordedChunks` (`AudioArchiveService`) and checks `recordedChunks.length > 0` in `onError` (`RecorderOrchestrator.ts:1545, 2497`). | If direct mode is used while `historyEnabled && audioRetentionEnabled` is active, no PCM exists in JS to archive. | **C Vitest hook:** Verify eligibility gate disables direct/no-PCM mode when audio retention requires JS PCM (or explicitly documents/handles no-PCM archive behavior without crashing `onDone`/`onError`). |
| **R4** | `nativeCapture.ts` only calls `acknowledge()` on `message instanceof ArrayBuffer` (`nativeCapture.ts:116-120`). | In direct mode no `ArrayBuffer` arrives; `CaptureWatch` fires `WatchEvent::PageGone` at 20 s and kills the mic mid-sentence. | **C Vitest + B Rust hook:** Emit `level` events over >25 s simulated time; assert `native_capture_ack` fires ~1/s and `CaptureWatch` never emits `PageGone`. |
| **R5** | `trailingQuiet.ts` evaluates 320-sample (20 ms) windows (`QUIET_SAMPLES = 3200`, `QUIET_RATIO = 0.1`, `PEAK_DECAY = 0.998`), whereas `native_capture.rs` emits `OUT_CHUNK = 480` (30 ms). | Computing quiet per 480-sample block drifts decay rate and 200 ms boundary (3200 is not divisible by 480), causing premature or missed `CAPTURE_TAIL_MS` skip. | **B Rust unit test + `signals.py` parity check:** Feed `trailing_quiet_probe` in 480-sample chunks; assert Rust `finishedSpeaking` matches `TrailingQuietRef` (320-sample accumulator) at every emitted block. |
| **R6** | `RecorderOrchestrator.startRecordingInner` runs `captureTask` in parallel with `provider.connect()`, then calls `provider.start()` (which opens `local_stream_open` asynchronously) **after** capture is already running (`RecorderOrchestrator.ts:2241-2292`). | Direct mode needs `streamSessionId` **before** `native_capture_start`. Reversing order introduces a new race if Esc/PTT-up arrives between `local_stream_open` and `native_capture_start`. | **C Vitest hook:** Defer `local_stream_open` or `native_capture_start` and trigger Esc / PTT-up mid-setup; assert `local_stream_cancel` is called, no orphaned WASAPI stream remains, and state returns to `idle`. |
| **R7** | `RecorderOrchestrator` silently falls back to `openCapture('')` (system default) when a selected mic throws `NotFoundError`/`OverconstrainedError` (`RecorderOrchestrator.ts:2216-2228`). | Violates Wave 2 rule: *"do not silently change a selected mic or retry after permission denial"*. Also WASAPI endpoint IDs vs Chromium hashed `deviceId`s can collide/mismatch across browser fallback. | **C Vitest hook:** Configure explicit `selectedMic`, reject native start with `NotFoundError` and `NotAllowedError`; assert neither silently opens system default nor retries after `NotAllowedError`. |
| **R8** | `native_capture.rs` gates `close_all_for_page_reload()` and `imp` behind `#[cfg(target_os = "macos")]` (`native_capture.rs:157-160`). | WebView reload on Windows leaks an active WASAPI capture session (standby mic violation). | **B Rust test / code check:** Verify Windows is included in `close_all_for_page_reload()` and `MAX_SESSIONS` eviction, and `feed_native` returning `Ok(false)` exits worker cleanly without deadlocking `native_capture_stop`. |
| **R9** | `MicLevelMonitor` and `computeBarsFromPCM` expect `Int16Array` frames (`RecorderOrchestrator.ts:2185-2195`). | In direct mode only `{ samples, rms, finishedSpeaking }` is available; waveform freezes and `micLevel.hasSilenceEvidence()` returns false on silent mic. | **C Vitest hook:** Feed `level` metadata with `rms = 0` and `rms = 0.2`; assert waveform updates and `MicLevelMonitor` records silence/voice evidence accurately. |

---

## 3. Validation Matrix

| Area | Pass Criteria | Layer & Hook |
|---|---|---|
| **1. First-syllable clipping** | Onset burst at `t = 0` (48 / 44.1 / 96 / 16 kHz) has RMS > 0.10 in first 10 ms (160 samples) after resampler delay skip; `firstPcm` / `beginListening` fires on first `level` event (< `LISTENING_START_MAX_WAIT_MS`). | B Rust `Pipeline` test + `signals.py:check_first_syllable` + C Vitest |
| **2. Aliasing & sample rates** | Rates `{48000, 44100, 96000, 24000, 16000, 8000}` & 1/2/4-ch downmix: 1 kHz passband gain error `< 0.5 dB`; 12 kHz stopband (for rates >= 32 kHz) attenuated `>= 35 dB` (no foldback to 4 kHz). | B Rust `Pipeline` test + `signals.py:check_aliasing_and_gain` |
| **3. Exact stop / drain** | `stats.outputSamples == floor(inputFrames * 16000 / inputRate)` across non-integer durations (e.g. 1.37 s); final 40 ms syllable energy present in `local_stream` buffer; `native_capture_stop` resolves before `local_stream_finish`; `feed_native -> Ok(false)` stops worker cleanly. | B Rust test + C `local_stream` Rust test + `signals.py:check_stop_drain` |
| **4. No PCM IPC in direct path** | Zero `ArrayBuffer` messages on `native_capture_start` Channel; zero `local_stream_feed` IPC calls; every block emits `{type:'level', samples, rms, finishedSpeaking}`; `native_capture_ack` sent on `level` (`< 20 s` gap). | C Vitest trace + `signals.py:check_direct_ipc_trace` |
| **5. Device loss** | `disconnected` / `stalled` invokes `onLost` once and stops recording preserving captured audio; Windows never reopens: any interruption mid-utterance inserts nothing; post-stop `lost` ignored. | B Rust `CaptureWatch` + C Vitest (`captureStartup.test.ts` pattern) |
| **6. Denied access** | WASAPI / OS permission denial surfaces `NotAllowedError`; no retry, no silent switch to browser or another mic, clean return to `idle`. | B Rust error mapping + C Vitest |
| **7. Quiet (`TrailingQuiet`)** | 180 ms silence after speech -> `finishedSpeaking = false`; 220 ms silence -> `true`; constant noise floor -> `false`; `CAPTURE_TAIL_MS` (150 ms) skipped iff `finishedSpeaking == true`. | B Rust unit test + `signals.py:check_trailing_quiet_parity` + C Vitest |
| **8. Fallback & macOS safety** | Ineligible runs (cloud/server/etc.) or pre-recording native setup failure fall back to browser `getUserMedia`; explicit `selectedMic` is never silently changed; macOS `usesNativeCapture` / CoreAudio path untouched. | C Vitest (`IS_MAC = true` and `IS_MAC = false` suites) |
| **9. Cancel, Voice Edit & guards** | Esc cancels in setup, recording, 150 ms tail, and processing (`local_stream_cancel` + capture stopped, no standby mic); password field refused before mic open; Voice Edit preflight & pre-replace selection re-verification intact; tap/hold & deferred PTT-up intact; quota fallback intact. | C Vitest (`RecorderOrchestrator` flow tests) |
| **10. Comparable timings** | Collect `__SST_PROFILE__` (`keyToStart`, `firstPcm`, `providerStart`, `firstCaption`, `stop`, `providerStop`, `asrFinal`, `providerFinal`) + `Capture stop summary` (`openMs`, `firstCallbackMs`, `startupTiming`) + `local/stream` finish log. Compare p50/p95 only within identical fixture set, machine, power state, and provenance. | `signals.py:compare_timings` |

---

## 4. Simulated vs. Real Hardware Provenance Policy

Every QA artifact, trace, or timing summary **must** carry `"provenance": "simulated"` or `"provenance": "real_hardware"`:

- **`simulated`** (offline Python generator, Rust `Pipeline` unit tests, Vitest mock IPC):
  - **Proves:** Resampler math, anti-aliasing, delay compensation, exact drain count, `TrailingQuiet` window parity, zero-PCM-IPC invariant, state-machine races (Esc, Voice Edit, permission denial, device loss, fallback).
  - **Cannot prove:** Real WASAPI shared-mode open latency, first-callback jitter, driver-specific AEC/AGC/mic-array behavior, real Bluetooth HFP sample-rate switches, or end-to-end human speech WER.
- **`real_hardware`** (physical Windows host, real WASAPI device, `__SST_PROFILE__` + `sayit.log`):
  - **Proves:** Real `openMs`, `firstCallbackMs`, `startupLevelsDb` (first-syllable ramp), actual CPU/memory delta vs Wave 1, real USB/BT unplug recovery, real OS privacy toggle (`NotAllowedError`).
  - **Rule:** `signals.py compare-timings` **rejects** comparing `simulated` against `real_hardware` runs.

---

## 5. Runnable Offline Commands (Stdlib Only)

Run from repository root (no builds, no downloads, no mic access):

```powershell
# 1. Run Wave 2 QA unit & contract self-tests
python -I -m unittest discover -s benchmarks/wave2 -p "test_*.py" -v

# 2. Run built-in synthetic signal & trace self-check
python -I benchmarks/wave2/signals.py self-check

# 3. Generate deterministic offline synthetic WAV fixtures into a temp folder
python -I benchmarks/wave2/signals.py generate --out "$env:TEMP\sst-wave2-fixtures"

# 4. Validate a captured direct-mode IPC trace JSON (from Vitest or instrumented harness)
python -I benchmarks/wave2/signals.py check-trace path\to\direct_trace.json
```
