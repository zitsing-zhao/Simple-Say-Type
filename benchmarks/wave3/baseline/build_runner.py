"""Build an isolated release sensevoice-runner from a pinned Git commit.

Verifies extracted app source hashes, Cargo depfile provenance, and matching DLLs.
Applies a behavior-preserving CountingDecoder wrapper to the isolated runner's
main.rs so live runs also report decoded audio volume and StreamStats without
touching any app source files.

Usage:
    python -I benchmarks/wave3/baseline/build_runner.py --rev 093a267 --out-dir "%TEMP%/sst-wave3-builds/093a267"
"""
from __future__ import annotations

import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[2]
RUNNER_REL = "benchmarks/asr/sensevoice-runner"
PINNED_FILES = [
    "benchmarks/asr/common/harness.rs",
    f"{RUNNER_REL}/Cargo.lock",
    f"{RUNNER_REL}/Cargo.toml",
    f"{RUNNER_REL}/build.rs",
    f"{RUNNER_REL}/src/main.rs",
    "client/src-tauri/resources/test_zh.wav",
    "client/src-tauri/src/defaults.rs",
    "client/src-tauri/src/models/gguf_asr.rs",
    "client/src-tauri/src/models/local_stream.rs",
    "client/src-tauri/src/models/local_vad.rs",
    "client/src-tauri/src/providers/asr_deepseek.rs",
]

VS_CANDIDATES = [
    Path(r"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools"),
    Path(r"C:\Program Files\Microsoft Visual Studio\2022\Community"),
    Path(r"C:\Program Files\Microsoft Visual Studio\2022\Professional"),
    Path(r"C:\Program Files\Microsoft Visual Studio\2022\Enterprise"),
]

COUNTING_DECODER_SNIPPET = """
        #[derive(Default)]
        pub struct AudioVolume {
            pub decode_calls: std::sync::atomic::AtomicU32,
            pub decoded_samples: std::sync::atomic::AtomicUsize,
            pub decode_ok_calls: std::sync::atomic::AtomicU32,
            pub decode_ok_samples: std::sync::atomic::AtomicUsize,
            pub decode_err_calls: std::sync::atomic::AtomicU32,
            pub decode_err_samples: std::sync::atomic::AtomicUsize,
            pub finalize_calls: std::sync::atomic::AtomicU32,
            pub finalized_samples: std::sync::atomic::AtomicUsize,
        }
        struct CountingDecoder {
            inner: EngineDecoder,
            vol: Arc<AudioVolume>,
        }
        impl Decoder for CountingDecoder {
            fn preload(&mut self) { self.inner.preload(); }
            fn decode(&mut self, samples: &[f32], cancel: Option<&CancelToken>) -> Result<DecodeOutput, String> {
                self.vol.decode_calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                self.vol.decoded_samples.fetch_add(samples.len(), std::sync::atomic::Ordering::Relaxed);
                let res = self.inner.decode(samples, cancel);
                if res.is_ok() {
                    self.vol.decode_ok_calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    self.vol.decode_ok_samples.fetch_add(samples.len(), std::sync::atomic::Ordering::Relaxed);
                } else {
                    self.vol.decode_err_calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    self.vol.decode_err_samples.fetch_add(samples.len(), std::sync::atomic::Ordering::Relaxed);
                }
                res
            }
            fn is_auto_language(&self) -> bool { self.inner.is_auto_language() }
__EARLY_PREVIEW_CUTS_FORWARD__
            fn finalize(&mut self, samples: &[f32], text: String, cancel: Option<&CancelToken>) -> Result<String, String> {
                self.vol.finalize_calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                self.vol.finalized_samples.fetch_add(samples.len(), std::sync::atomic::Ordering::Relaxed);
                self.inner.finalize(samples, text, cancel)
            }
            fn on_session_end(&mut self) { self.inner.on_session_end(); }
        }

        pub struct Live {
            pub text: String,
            pub partials: Vec<(f64, String)>,
            pub final_ms: f64,
            pub ticks: u32,
            pub vad_ms: u128,
            pub preview_cuts: u32,
            pub consolidations: u32,
            pub tick_ms_max: u128,
            pub lag_ms_max: u128,
            pub decode_calls: u32,
            pub decoded_audio_sec: f64,
            pub decode_ok_calls: u32,
            pub decode_ok_audio_sec: f64,
            pub decode_err_calls: u32,
            pub decode_err_audio_sec: f64,
            pub finalize_calls: u32,
            pub finalized_audio_sec: f64,
        }

        /// Real-time feed, then the stop key. Every frame arrives when its last sample has been "spoken".
        pub fn live(pcm: &[f32]) -> Live {
            let app = AppHandle::default();
            let vol = Arc::new(AudioVolume::default());
            let (shared, cancel) = (Arc::new(Shared::new()), CancelToken::new());
            let h = {
                let (a, s, c, v) = (app.clone(), Arc::clone(&shared), cancel.clone(), Arc::clone(&vol));
                std::thread::spawn(move || {
                    worker_loop_with_stats(1, Some(a), s, c, CountingDecoder { inner: EngineDecoder::new(args()), vol: v })
                })
            };
            let frame_len: usize = std::env::var("SST_BENCH_FRAME_MS")
                .ok()
                .and_then(|v| v.parse::<usize>().ok())
                .filter(|&ms| ms > 0)
                .map(|ms| SR * ms / 1000)
                .unwrap_or(FRAME);
            let t0 = Instant::now();
            let mut fed = 0;
            for frame in pcm.chunks(frame_len) {
                fed += frame.len();
                harness::sleep_until(t0 + Duration::from_secs_f64(fed as f64 / SR as f64));
                shared.input.lock().unwrap().samples.extend_from_slice(frame);
                shared.wake.notify_all();
            }
            let t1 = Instant::now();
            request_finish(&shared, &cancel);
            let (text, stats) = h.join().unwrap().expect("stream");
            let final_ms = t1.elapsed().as_secs_f64() * 1000.0;
            let partials = app.0.lock().unwrap().iter().map(|(t, s)| ((*t - t0).as_secs_f64() * 1000.0, s.clone())).collect();
            Live {
                text,
                partials,
                final_ms,
                ticks: stats.ticks,
                vad_ms: stats.vad_ms,
                preview_cuts: stats.preview_cuts,
                consolidations: stats.consolidations,
                tick_ms_max: stats.tick_ms_max,
                lag_ms_max: stats.lag_ms_max,
                decode_calls: vol.decode_calls.load(std::sync::atomic::Ordering::Relaxed),
                decoded_audio_sec: vol.decoded_samples.load(std::sync::atomic::Ordering::Relaxed) as f64 / SR as f64,
                decode_ok_calls: vol.decode_ok_calls.load(std::sync::atomic::Ordering::Relaxed),
                decode_ok_audio_sec: vol.decode_ok_samples.load(std::sync::atomic::Ordering::Relaxed) as f64 / SR as f64,
                decode_err_calls: vol.decode_err_calls.load(std::sync::atomic::Ordering::Relaxed),
                decode_err_audio_sec: vol.decode_err_samples.load(std::sync::atomic::Ordering::Relaxed) as f64 / SR as f64,
                finalize_calls: vol.finalize_calls.load(std::sync::atomic::Ordering::Relaxed),
                finalized_audio_sec: vol.finalized_samples.load(std::sync::atomic::Ordering::Relaxed) as f64 / SR as f64,
            }
        }
"""


def instrument_main_rs(main_rs: Path, has_early_preview_cuts: bool) -> None:
    src = main_rs.read_text("utf-8").replace("\r\n", "\n")
    old_live_block_start = "        pub struct Live { pub text: String, pub partials: Vec<(f64, String)>, pub final_ms: f64, pub decodes: u32 }"
    old_live_block_end = "            Live { text, partials, final_ms, decodes: stats.ticks }\n        }"
    i0 = src.find(old_live_block_start)
    i1 = src.find(old_live_block_end)
    if i0 < 0 or i1 < 0:
        raise RuntimeError("Unexpected sensevoice-runner/src/main.rs layout (Live block)")
    forward_line = (
        "            fn early_preview_cuts(&self) -> bool { self.inner.early_preview_cuts() }"
        if has_early_preview_cuts
        else ""
    )
    snippet = COUNTING_DECODER_SNIPPET.replace("__EARLY_PREVIEW_CUTS_FORWARD__", forward_line).strip("\n")
    src = src[:i0] + snippet + src[i1 + len(old_live_block_end):]

    old_out = (
        '                out.line(format!("{{\\"id\\":{},\\"sec\\":{:.3},\\"text\\":{},\\"final_ms\\":{:.1},\\"cpu_ms\\":{cpu:.1},\\"partials\\":[{}],{}}}",\n'
        '                    esc(&it.id), pcm.len() as f64 / SR as f64, esc(&r.text), r.final_ms, p.join(","), mem_json()));'
    )
    new_out = (
        '                out.line(format!("{{\\"id\\":{},\\"sec\\":{:.3},\\"text\\":{},\\"final_ms\\":{:.1},\\"cpu_ms\\":{cpu:.1},'
        '\\"ticks\\":{},\\"vad_ms\\":{},\\"preview_cuts\\":{},\\"consolidations\\":{},\\"tick_ms_max\\":{},\\"lag_ms_max\\":{},'
        '\\"decode_calls\\":{},\\"decoded_audio_sec\\":{:.3},\\"decode_ok_calls\\":{},\\"decode_ok_audio_sec\\":{:.3},'
        '\\"decode_err_calls\\":{},\\"decode_err_audio_sec\\":{:.3},\\"finalize_calls\\":{},\\"finalized_audio_sec\\":{:.3},'
        '\\"partials\\":[{}],{}}}",\n'
        '                    esc(&it.id), pcm.len() as f64 / SR as f64, esc(&r.text), r.final_ms,\n'
        '                    r.ticks, r.vad_ms, r.preview_cuts, r.consolidations, r.tick_ms_max, r.lag_ms_max,\n'
        '                    r.decode_calls, r.decoded_audio_sec, r.decode_ok_calls, r.decode_ok_audio_sec,\n'
        '                    r.decode_err_calls, r.decode_err_audio_sec, r.finalize_calls, r.finalized_audio_sec,\n'
        '                    p.join(","), mem_json()));'
    )
    if src.count(old_out) != 1:
        raise RuntimeError("Unexpected sensevoice-runner/src/main.rs layout (live output line)")
    src = src.replace(old_out, new_out)
    main_rs.write_text(src, "utf-8")


def find_vs_build_env() -> dict[str, str]:
    env = os.environ.copy()
    if shutil.which("cl") and shutil.which("cmake"):
        return env
    for root in VS_CANDIDATES:
        vcvars = root / "VC" / "Auxiliary" / "Build" / "vcvars64.bat"
        cmake_bin = root / "Common7" / "IDE" / "CommonExtensions" / "Microsoft" / "CMake" / "CMake" / "bin"
        if vcvars.is_file():
            out = subprocess.check_output(
                f'cmd /d /s /c "call "{vcvars}" >nul && set"',
                text=True,
                encoding="mbcs",
                errors="replace",
            )
            merged = {}
            for line in out.splitlines():
                if "=" in line:
                    k, v = line.split("=", 1)
                    merged[k] = v
            if cmake_bin.is_dir():
                path_key = next((k for k in merged if k.lower() == "path"), "PATH")
                merged[path_key] = f"{cmake_bin};{merged.get(path_key, '')}"
            return merged
    raise RuntimeError("Visual Studio Build Tools (vcvars64.bat) not found")


def resolve_commit(rev: str) -> str:
    return subprocess.check_output(["git", "rev-parse", rev], cwd=REPO_ROOT, text=True).strip()


def extract_tree(rev: str, tree_dir: Path, from_worktree: bool) -> dict[str, str]:
    hashes: dict[str, str] = {}
    for rel in PINNED_FILES:
        dest = tree_dir / rel
        dest.parent.mkdir(parents=True, exist_ok=True)
        if from_worktree:
            data = (REPO_ROOT / rel).read_bytes()
        else:
            data = subprocess.check_output(["git", "show", f"{rev}:{rel}"], cwd=REPO_ROOT)
        dest.write_bytes(data)
        hashes[rel] = sha256(data).hexdigest()
    return hashes


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--rev", default="093a267", help="Git commit to extract sources from")
    ap.add_argument("--from-worktree", action="store_true", help="Extract from current working tree instead of git show")
    ap.add_argument("--out-dir", type=Path, required=True, help="Isolated output directory outside the repository")
    ap.add_argument("--jobs", type=int, default=8)
    ap.add_argument("--stock-main", action="store_true", help="Do not apply CountingDecoder instrumentation")
    args = ap.parse_args()

    out_dir = args.out_dir.resolve()
    if REPO_ROOT in [out_dir, *out_dir.parents]:
        raise SystemExit("out-dir must be outside the repository")

    commit = resolve_commit("HEAD" if args.from_worktree else args.rev)
    tree_dir = out_dir / "src"
    target_dir = out_dir / "target"
    bin_dir = out_dir / "bin"
    if tree_dir.exists():
        shutil.rmtree(tree_dir)
    if bin_dir.exists():
        shutil.rmtree(bin_dir)
    tree_dir.mkdir(parents=True, exist_ok=True)
    bin_dir.mkdir(parents=True, exist_ok=True)

    source_hashes = extract_tree(commit, tree_dir, args.from_worktree)
    local_stream_src = (tree_dir / "client/src-tauri/src/models/local_stream.rs").read_text("utf-8")
    has_early_preview_cuts = "fn early_preview_cuts(&self) -> bool" in local_stream_src
    if not args.stock_main:
        instrument_main_rs(tree_dir / RUNNER_REL / "src" / "main.rs", has_early_preview_cuts=has_early_preview_cuts)

    env = find_vs_build_env()
    cmd = [
        "cargo",
        "build",
        "--locked",
        "--offline",
        "--release",
        "-j",
        str(args.jobs),
        "--target-dir",
        str(target_dir),
    ]
    print("Building isolated sensevoice-runner:", " ".join(cmd), flush=True)
    subprocess.run(cmd, cwd=tree_dir / RUNNER_REL, env=env, check=True)

    release_dir = target_dir / "release"
    binary = release_dir / "sensevoice-runner.exe"
    depfile = release_dir / "sensevoice-runner.d"
    if not binary.is_file() or not depfile.is_file():
        raise RuntimeError("Build succeeded but runner binary or depfile is missing")
    dep_text = depfile.read_text("utf-8").replace("/", "\\").lower()
    if str(tree_dir).lower() not in dep_text:
        raise RuntimeError(f"Depfile does not reference isolated source tree {tree_dir}")

    dlls = sorted(release_dir.glob("*.dll"))
    if not dlls:
        raise RuntimeError("No matching engine DLLs found in release directory")

    bin_hashes: dict[str, str] = {}
    for artifact in [binary, *dlls]:
        dest = bin_dir / artifact.name
        shutil.copy2(artifact, dest)
        bin_hashes[artifact.name] = sha256(dest.read_bytes()).hexdigest()

    manifest = {
        "commit": commit,
        "from_worktree": args.from_worktree,
        "instrumented_counting_decoder": not args.stock_main,
        "has_early_preview_cuts": has_early_preview_cuts,
        "forwards_early_preview_cuts": (not args.stock_main) and has_early_preview_cuts,
        "source_sha256": source_hashes,
        "binary_and_dll_sha256": bin_hashes,
        "dll_bundle_sha256": sha256(b"".join((bin_dir / d.name).read_bytes() for d in dlls)).hexdigest(),
    }
    (out_dir / "build_manifest.json").write_text(json.dumps(manifest, indent=2), "utf-8")
    print("Built and verified:", binary.name, bin_hashes["sensevoice-runner.exe"], flush=True)
    print("DLLs:", sorted(d.name for d in dlls), flush=True)


if __name__ == "__main__":
    main()
