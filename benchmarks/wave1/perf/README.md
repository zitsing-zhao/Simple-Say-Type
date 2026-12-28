# Windows Wave 1 performance

## Measured V3 baseline · 28 December 2026

Before adding the recorder hooks, I ran the existing release SenseVoice runner on the V3 host
(Windows build 26300, Core Ultra 9 185H, 22 logical CPUs, 31.5 GiB, plugged in).
Its four generated Rust source fragments matched the corresponding code at `5bccac6` after
the benchmark's import, resource and attribute substitutions. This was an existing binary,
with no fresh build or binary reproducibility check. CPU only, four threads, language auto,
SenseVoice Small Q8_0.

| Live worker measurement | n | p50 ms | p95 ms |
|---|---:|---:|---:|
| Feed start to first nonblank partial emitted | 16 | 652 | 857 |
| Finish request to worker join | 16 | 218 | 309 |

One process, preload and one untimed offline warm-up on the first clip. All 16 synthetic
technical clips (8 English then 8 mixed, 4.10–5.86 s, 77.84 s total) produced captions and
nonempty finals. Frames were delivered every 200 ms at real-time pace, with the last
fractional frame at file end and immediate finish. No extra app capture tail. Percentiles use
linear interpolation at `(n - 1) × q`. The top two samples determine p95 here. CPU time across
threads was 1,216 ms per audio second. Median post-clip private bytes / working set were
448.0 / 280.4 MiB.

| Separate memory trials, three fresh processes | Median step ms | Median private MiB | Median working set MiB |
|---|---:|---:|---:|
| Preload | 452 | 247.6 | 254.2 |
| First offline decode | 246.6 | 442.9 | 278.4 |
| Unloaded | unmeasured | 2.6 | 3.7 |
| Reload | 453 | 247.7 | 249.1 |
| First offline decode after reload | 257.6 | 442.7 | 271.6 |

The stock memory trial uses the first 5.325 s English clip. It decodes three times, trims
only its own working set, waits five seconds, decodes twice more, unloads, immediately
reloads and decodes once. The unload timing in the runner is a placeholder zero.
Reload took 453, 438 and 625 ms. This exercises the real model cache with a recently read
file. No system cache flush. Cold disk, idle expiry in the app, and reload overlap with
first speech remain untested. Memory is sampled by the runner at step boundaries using
Windows PrivateUsage and WorkingSetSize divided by 2²⁰. These are single-process snapshots.

## Earlier results and gaps

[The earlier study](../../asr/RESULTS.md) reported 724 / 1,492 ms from **speech onset** to
caption and 307 / 726 ms from simulated release to worker finish (45 live clips), plus
440 ms median cached reload (three processes). Its first offline decode left about 249 MiB
private on a different, longer paused clip. The much higher post-decode private bytes here
need a matched-clip investigation. Different fixtures, onset definitions and end padding
prevent inferring a speedup or a regression.

No whole-app timing or memory claims. The prior desktop automation uses foreground windows,
keyboard injection and paste. I left it off. Physical key latency, microphone startup, caption
paint, real polish, target insertion and WebView footprint remain unknown. Mock tests check
the event boundaries only.

## Repeat the synthetic run

Run from the repository root with Python 3.9+ and psutil (tested with 7.2.2), using a trusted
existing [ASR benchmark](../../asr/README.md) work directory. It must contain
`sv/release/sensevoice-runner.exe` and its DLLs, the model under `models/sensevoice-small-gguf`
and the 16 prepared `audio/offline/tech-*.wav` files. For comparisons use the same files,
order, power and machine. Build a candidate runner separately before timing if ASR changes.

```powershell
python -I benchmarks/wave1/perf/baseline.py "$env:TEMP\sst-asr-bench"
```

The script uses a temporary working directory and isolated profile paths. Stock runner output
includes synthetic transcripts temporarily. Only numeric summaries leave that directory.
Keep competing builds and benchmarks stopped. The script requires under 12% CPU for a
three-second preflight, checks for common build and runner processes every second and rejects
trials with estimated other CPU at or above 20% (machine total less runner CPU normalized
across logical CPUs). Sampling can miss short spikes and unrecognized tools. Preflight /
maximum estimated other CPU percentages were 1.3 / 16.4 live and 9.4 / 12.5, 7.4 / 11.0,
5.2 / 6.2 for memory.

For a future isolated desktop test, start with a fresh dedicated profile and no existing app
instance. Sample the launched root and all descendants including WebView2 every 250 ms,
matching creation times to avoid PID reuse. Sum private bytes and working set separately
at each sample, then report medians for ten seconds of settled idle before and after the
same workload, and the maximum simultaneous totals during recording and processing.
Working sets can double-count shared pages. Record missing or inaccessible children as
incomplete samples. Keep external shared services out of the totals.

## Opt-in recorder trace

In the main WebView of an isolated test build with a console, set
`globalThis.__SST_PROFILE__ = true` before starting a run. Use
`delete globalThis.__SST_PROFILE__` or reload to disable for future runs.
Collect only `[sst-profile-ms]` lines. Each finished run emits one JSON object with numeric
timings only. No persistence, network call or runtime log export is added. Existing general
diagnostics are separate. Missing stages stay absent on cancellation, refusal or unavailable
observations. An interrupted page may produce no line.

| Field | Definition in ms |
|---|---|
| Origin | Accepted recorder start in JS, before context lookup. All offsets use the monotonic clock and round to whole ms. |
| `keyToStart` | Optional duration from native PTT event timestamp to origin using wall time, subject to clock changes. No physical switch timing or native timestamp for toggle starts. |
| `firstPcm`, `providerStart` | First nonempty PCM callback, including silence, and call to provider start. PCM can arrive first. |
| `firstCaption` | First nonblank partial accepted while recording, before overlay rendering. |
| `stop`, `providerStop` | Accepted stop request, including deferred releases, then provider stop after capture shutdown. |
| `asrFinal`, `providerFinal` | ASR callback and accepted final callback after optional AI work. Subtract `stop` for user-facing processing latency up to either point. |
| `polish` | Positive provider-reported LLM duration, when present. The callback gap also includes policy and other work. |
| `insertDispatched`, `insertReturned` | Call to the paste service after recorder guards, then return while current. Native target checks may still block insertion. |
| `insertVerified` | Return with native success, no uncertainty and explicit `verify=changed`. A changed fingerprint or length does not prove exact text or expose the time of paint. |

For deterministic mock checks from `client`, run `npm test -- src/services/recorder src/services/transcription/__tests__/localProviderStream.test.ts --silent` and `npx --no-install tsc --noEmit`.

## Idle unload default

The unset default is `0` (the model stays loaded, as in V3). The idle-unload mechanism, saved
preferences and early preload are in place, but moving the default to 10 minutes needs a cold-disk
reload measurement first, which has not been done.

To opt in for a test there is **no supported control in the shipped app**: `main.tsx` renders
`SimpleApp`, which has no idle-unload setting. The 10 / 30 / 60 dropdown exists only in the older
full settings screen (`LocalModeAdvancedSection`), which the app does not render.
