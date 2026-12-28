# First speech after model unload on Windows

## Measured 28 December 2026

Windows build 26300, Core Ultra 9 185H, 31.5 GiB, SenseVoice Small Q8_0, four CPU
threads, automatic language. Same 77.84 s of synthetic speech as the baseline.
All runs used a recently read model file. These are warm filesystem results.

| Worker, 16 clips each | First caption p50 / p95 ms | Finish p50 / p95 ms | Private after, median MiB |
|---|---:|---:|---:|
| V3 warm | 652 / 864 | 229 / 304 | 447.8 |
| V4 warm | 653 / 860 | 238 / 318 | 447.7 |
| V3 forced unload | 1,097 / 1,280 | 228 / 350 | 442.4 |
| V4 forced unload | 654 / 862 | 227 / 362 | 442.9 |

V3 is `5bccac6`, V4 is `ddb58f7`. All 64 clips produced captions. V4 matched V3's
final exactly on 16/16 warm and 16/16 forced reload clips. Each arm got 19/36 technical
terms. No general accuracy inference or individual warm-to-reload text comparison.

* Forced unload V3 private memory went from 442.5 to 3.5 MiB (medians). Loading
  was observed before frame one on 0/16 clips. Load start and ready p50 were 411
  and 905 ms, p95 609 and 1,054 ms.
* V4 went from 443.5 to 3.3 MiB. Loading was observed before frame one on 16/16.
  Load start and ready p50 were 10 and 443 ms, p95 10 and 462 ms. The V4 median
  caption penalty after a cached reload was about 1 ms relative to warm. Its finish
  p95 was 44 ms higher. With only 16 clips, p95 depends on the slowest two observations.
* Timing started after 21:55 UTC. Warm V3 and V4 preflight / maximum other CPU
  percentages were 7.1 / 11.7 and 10.9 / 18.6. Two full-length V3 reload runs with
  other CPU peaks of 34.5% and 28.2% were discarded. Across the accepted four-clip
  blocks, maximum preflight / other CPU were 8.8 / 13.6 for V3 and 10.9 / 9.3 for V4.

### Real expiry and recommendation

On `bd232d5` the real one-minute timer expired after 60,004 ms. Private memory
went from 442.5 to 2.5 to 444.8 MiB. On the first post-expiry clip, loading was
observed at 10 ms and ready at 434 ms. First caption took 475 ms and finish
223 ms. The final matched the V3 forced reload control (2/3 terms). **n = 1**,
preflight / maximum other CPU 2.8 / 14.6%. This checks recovery with a current ticket,
not the ten-minute setting, simultaneous cancellation or the full application.

Keep the unset default at **0** for now, preserving explicit preferences.
`ddb58f7` set 10 globally and `bd232d5` restored 0. The warm-cache result supports
offering 10 minutes for CPU SenseVoice, but the file was already cached and a genuine
cold read could not be established safely. No flush, reboot or model copy was used.
Before changing the default, repeat after a naturally cold start with evidence of
physical reads, including short utterances, and verify recorder startup, non-streaming
operation, cancellation and app process-tree memory. No real microphone, UI, cloud
polish, insertion, auto backend selection or other model was exercised here.

### Executable SHA-256

The preserved V3 runner had different DLLs, so both versions were rebuilt offline.
These hashes identify the measured outputs. Build paths and linking can change them.

| Build | SHA-256 |
|---|---|
| V3 warm | `a183dad8a1aa9208c5f7dfc9c87ad678928beaeea238c40855b6baf73cd82cbb` |
| V4 warm | `36e1573e80069a1b53df7828a334a4ba27998cea913ef806d6f6c5196b046fdd` |
| V3 probe | `a8e3b539da43f901812ab1646d29f21faf5887cc448c2926d0713209807431ab` |
| V4 probe | `714bb709d9742405523aedef718806f029a43dc0218917be0a0285246b84fa9e` |
| `bd232d5` probe | `a4b904bcbb37885d76ff18cea02ca784c452261a65d2e85264f47bca5f6d6a7f` |
| DLL bytes concatenated in filename order | `f73331e3762c485a64e63df0faf42e4b7202365cc981418803383bf2a5c75e73` |

## Reproduce

From the repository root, use the [baseline assets](README.md) with their original
`meta.json`, Python 3.9+ with psutil, Rust, Visual Studio Build Tools, CMake on PATH
and cached Cargo dependencies. Use a fresh short path under TEMP. No app build required.

```powershell
$assets = "$env:TEMP\sst-asr-bench"
$scratch = Join-Path $env:TEMP ("sst-perf-" + [guid]::NewGuid().ToString("N").Substring(0,8))
python -I benchmarks/wave1/perf/build_probes.py $scratch
python -I -u benchmarks/wave1/perf/compare.py $assets $scratch
```

The builder extracts only the required tracked files at each pinned revision using
`git show`. Each release executable is saved separately. The shared scratch target
only holds intermediate build products. The comparison pairs each executable with
the exact same DLLs from the fresh `ddb58f7-warm` build. Old benchmark binaries,
models and synthetic audio are never written. Each trial gets a disposable directory
including profile paths, temporary transcripts and the copied executable and DLLs.
Only aggregate measurements and build hashes go to stdout.

Run alone on mains. The [baseline CPU gates](README.md) apply. Existing MSBuild workers
must accrue zero CPU throughout preflight and the trial. A new worker or detected
competing build aborts the run. A block rejected for high background CPU gets up to
three retries. These are sampled checks. Pass `--reload-only` after the two paths to
skip the warm comparison.

## What runs

* Each full arm uses all 16 synthetic clips in the same fixed order. The warm arms use
  one process each. Forced reload uses four consecutive blocks of four per version,
  each in a fresh process, so short spikes cost only one block. Compare exact final
  strings *within* warm and *within* reload separately against the respective V3 arm.
  The ordinary release runners preload and perform one offline warm-up, then call
  `ls::live` in a loop. The standalone runners never start the app's idle thread by default.
* The disposable probe variants keep that warm-up and replace only the outer live call.
  Before **each** clip they unload the cache, wait 100 ms for deallocation, then start
  the same real-time feed without an explicit reload. The worker receives its first
  frame at 200 ms. A separate thread samples the existing loading and backend status
  every 10 ms from just before the live call. These timestamps include scheduling delay.
  They indicate when loading and readiness were first observed. The probe CPU counter
  also covers the wait, so it is excluded from comparisons.
* The final check uses `bd232d5` with the production unloader configured for **one minute**
  in the probe process after warm-up. It waits for the actual status transition instead
  of forcing unload, then feeds the first English clip. The ordinary poll interval stays
  at 60 seconds. Production defaults and storage are untouched.
* Captions are the first nonblank partial relative to feed start. Finish is from the
  request immediately after the final frame to worker join. Private memory is sampled
  in MiB before unload, after unload and after worker join, using the same single-process
  counters as the baseline. All clips are shorter than the six-second session shrink
  threshold. Compare exact final strings and the same 36 technical terms as
  `benchmarks/asr/score.py` (lowercase ASCII alphanumeric substring matching).

The V3 worker loads on demand. V4 starts loading on worker entry, before waiting for
audio. The app also calls preload from `LocalProvider.onConnect`, awaited in V3 and
dispatched asynchronously in V4. The runner bypasses both JS paths, creates its
decoder inside the worker thread and stubs caption delivery. An unloaded V3 worker
is a control for lazy loading. V3 desktop startup may pay for the load earlier.
The `bd232d5` probe exercises a current preload ticket. It never races a superseding
request or invokes the Tauri command that invalidates pending preloads.
