//! Multi-model GGUF benchmark runner using the app's production streaming & GGUF code (see build.rs).
//!
//! Usage:
//!   model-runner devices --out devices.json
//!   model-runner offline|live|memory --model <model_id> --manifest m.tsv --out r.jsonl
//!       [--accelerator cpu|auto|gpu] [--language auto|en|zh] [--gpu-device ID]
//!
//! Environment:
//!   SST_BENCH_MODELS   Directory containing <model_id>/*.gguf (required for offline/live/memory)
//!   SAYIT_ASR_THREADS  Optional thread override (unset = app production default per architecture)
#![allow(dead_code, unused_imports)]
#[path = "../../../../asr/common/harness.rs"]
mod harness;

/// Captures partial captions emitted by the worker thread along with arrival timestamps.
mod tauri_stub {
    use std::sync::{Arc, Mutex};
    use std::time::Instant;
    #[derive(Clone, Default)]
    pub struct AppHandle(pub Arc<Mutex<Vec<(Instant, String)>>>);
    impl AppHandle {
        pub fn emit<T: serde::Serialize>(&self, _event: &str, payload: T) -> Result<(), String> {
            let v = serde_json::to_value(payload).unwrap();
            self.0
                .lock()
                .unwrap()
                .push((Instant::now(), v["text"].as_str().unwrap_or_default().into()));
            Ok(())
        }
    }
}

mod defaults {
    // Isolated benchmark app dir; never touches com.simplesaytype.app or com.sayit.app.
    pub const APP_DIR: &str = "sst-wave3-model-bench";
    include!(concat!(env!("OUT_DIR"), "/defaults.rs"));
}

mod providers {
    pub mod diag {
        pub fn log(_: &str, _: &str, _: &str) {}
    }
    pub mod asr_deepseek {
        include!(concat!(env!("OUT_DIR"), "/asr_deepseek.rs"));
    }
}

mod models {
    pub mod downloader {
        fn valid_id(id: &str) -> bool {
            !id.is_empty()
                && id.len() <= 96
                && !id.starts_with('.')
                && !id.contains("..")
                && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        }

        pub fn checked_model_dir(id: &str) -> Result<std::path::PathBuf, String> {
            if !valid_id(id) {
                return Err(format!("Invalid model id: {id}"));
            }
            let root = std::env::var("SST_BENCH_MODELS").map_err(|e| format!("SST_BENCH_MODELS: {e}"))?;
            Ok(std::path::PathBuf::from(root).join(id))
        }
    }
    pub mod local_asr {
        pub struct LocalAsrResult;
    }
    pub mod gguf_asr {
        include!(concat!(env!("OUT_DIR"), "/gguf_asr.rs"));
    }
    pub mod local_vad {
        include!(concat!(env!("OUT_DIR"), "/local_vad.rs"));
    }
    pub mod local_stream {
        include!(concat!(env!("OUT_DIR"), "/local_stream.rs"));

        use crate::harness::{self, FRAME};

        #[derive(Clone)]
        pub struct RunConfig {
            pub model_id: String,
            pub language: String,
            pub accelerator: String,
            pub gpu_device: String,
        }

        impl RunConfig {
            fn args(&self) -> EngineArgs {
                EngineArgs {
                    model_id: self.model_id.clone(),
                    language: self.language.clone(),
                    accelerator: self.accelerator.clone(),
                    gpu_device: self.gpu_device.clone(),
                }
            }
        }

        pub fn load(cfg: &RunConfig) -> f64 {
            let t = Instant::now();
            gguf_asr::preload(&cfg.model_id, &cfg.accelerator, &cfg.gpu_device)
                .unwrap_or_else(|e| panic!("preload {} failed: {e}", cfg.model_id));
            t.elapsed().as_secs_f64() * 1000.0
        }

        /// Final pass alone (Silero VAD + chunked decode + punctuation retry where enabled).
        pub fn offline(cfg: &RunConfig, pcm: &[f32]) -> Result<(String, f64), String> {
            let mut d = EngineDecoder::new(cfg.args());
            let t = Instant::now();
            let res = Progress::default().finish(&mut d, pcm);
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            d.on_session_end();
            res.map(|text| (text, ms))
        }

        pub struct Live {
            pub text: String,
            pub partials: Vec<(f64, String)>,
            pub final_ms: f64,
            pub first_partial_ms: u128,
            pub ticks: u32,
            pub vad_ms: u128,
            pub preview_cuts: u32,
            pub consolidations: u32,
        }

        /// Real-time 200 ms frame feed followed by stop key (`request_finish`).
        pub fn live(cfg: &RunConfig, pcm: &[f32]) -> Result<Live, String> {
            let app = AppHandle::default();
            let (shared, cancel) = (Arc::new(Shared::new()), CancelToken::new());
            let args = cfg.args();
            let h = {
                let (a, s, c) = (app.clone(), Arc::clone(&shared), cancel.clone());
                std::thread::spawn(move || {
                    worker_loop_with_stats(1, Some(a), s, c, EngineDecoder::new(args))
                })
            };
            let t0 = Instant::now();
            let mut fed = 0;
            for frame in pcm.chunks(FRAME) {
                fed += frame.len();
                harness::sleep_until(t0 + Duration::from_secs_f64(fed as f64 / SR as f64));
                shared.input.lock().unwrap().samples.extend_from_slice(frame);
                shared.wake.notify_all();
            }
            let t1 = Instant::now();
            request_finish(&shared, &cancel);
            let (text, stats) = h
                .join()
                .map_err(|_| "live worker thread panicked".to_string())??;
            let final_ms = t1.elapsed().as_secs_f64() * 1000.0;
            let partials = app
                .0
                .lock()
                .unwrap()
                .iter()
                .map(|(t, s)| ((*t - t0).as_secs_f64() * 1000.0, s.clone()))
                .collect();
            Ok(Live {
                text,
                partials,
                final_ms,
                first_partial_ms: stats.first_partial_ms,
                ticks: stats.ticks,
                vad_ms: stats.vad_ms,
                preview_cuts: stats.preview_cuts,
                consolidations: stats.consolidations,
            })
        }
    }
}

use harness::*;
use models::{gguf_asr, local_stream as ls};

fn opt_val(a: &[String], k: &str) -> Option<String> {
    a.iter().position(|x| x == k).map(|i| {
        a.get(i + 1)
            .cloned()
            .unwrap_or_else(|| panic!("missing value for {k}"))
    })
}

fn req_val(a: &[String], k: &str) -> String {
    opt_val(a, k).unwrap_or_else(|| panic!("{k} is required"))
}

fn bound_meta_json(model_id: &str) -> String {
    let backend = gguf_asr::current_backend().unwrap_or_else(|| "unknown".into());
    let device = gguf_asr::current_device().unwrap_or_default();
    format!(
        "\"model\":{},\"backend\":{},\"device\":{}",
        esc(model_id),
        esc(&backend),
        esc(&device)
    )
}

fn run_devices(out_path: &str) {
    let devices = gguf_asr::describe_devices();
    let gpu_available = devices.iter().any(|d| d.is_gpu);
    let payload = serde_json::json!({
        "native_version": transcribe_cpp::version(),
        "gpu_available": gpu_available,
        "devices": devices,
    });
    std::fs::write(out_path, serde_json::to_string_pretty(&payload).unwrap() + "\n")
        .expect("write devices json");
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 2 {
        panic!("usage: model-runner devices|offline|live|memory --out FILE [--manifest TSV] [--model ID] [--accelerator cpu|auto|gpu] [--language auto|en|zh]");
    }
    let mode = a[1].as_str();
    let out_path = req_val(&a, "--out");
    if mode == "devices" {
        run_devices(&out_path);
        return;
    }

    let cfg = ls::RunConfig {
        model_id: opt_val(&a, "--model").unwrap_or_else(|| "sensevoice-small-gguf".into()),
        language: opt_val(&a, "--language").unwrap_or_else(|| "auto".into()),
        accelerator: opt_val(&a, "--accelerator").unwrap_or_else(|| "cpu".into()),
        gpu_device: opt_val(&a, "--gpu-device").unwrap_or_default(),
    };

    let mut out = Out::new(&out_path);
    let items = manifest(&req_val(&a, "--manifest"));
    assert!(!items.is_empty(), "manifest is empty");

    let start_mem = mem_json();
    let load_ms = ls::load(&cfg);
    let meta = bound_meta_json(&cfg.model_id);

    match mode {
        "offline" => {
            // First untimed decode pays cold page faults, matching sensevoice-runner.
            let _ = ls::offline(&cfg, &read_wav(&items[0].wav));
            for it in &items {
                let pcm = read_wav(&it.wav);
                let c = cpu_ms();
                let t0 = std::time::Instant::now();
                let sec = pcm.len() as f64 / SR as f64;
                match ls::offline(&cfg, &pcm) {
                    Ok((text, ms)) => {
                        let cpu = cpu_ms() - c;
                        out.line(format!(
                            "{{\"id\":{},{meta},\"ok\":true,\"sec\":{sec:.3},\"text\":{},\"ms\":{ms:.1},\"cpu_ms\":{cpu:.1},{}}}",
                            esc(&it.id),
                            esc(&text),
                            mem_json()
                        ));
                    }
                    Err(err) => {
                        let ms = t0.elapsed().as_secs_f64() * 1000.0;
                        let cpu = cpu_ms() - c;
                        out.line(format!(
                            "{{\"id\":{},{meta},\"ok\":false,\"error\":{},\"sec\":{sec:.3},\"text\":\"\",\"ms\":{ms:.1},\"cpu_ms\":{cpu:.1},{}}}",
                            esc(&it.id),
                            esc(&err),
                            mem_json()
                        ));
                    }
                }
            }
        }
        "live" => {
            let _ = ls::offline(&cfg, &read_wav(&items[0].wav));
            for it in &items {
                let pcm = read_wav(&it.wav);
                let c = cpu_ms();
                let sec = pcm.len() as f64 / SR as f64;
                match ls::live(&cfg, &pcm) {
                    Ok(r) => {
                        let cpu = cpu_ms() - c;
                        let p: Vec<String> = r
                            .partials
                            .iter()
                            .map(|(t, s)| format!("[{t:.1},{}]", esc(s)))
                            .collect();
                        out.line(format!(
                            "{{\"id\":{},{meta},\"ok\":true,\"sec\":{sec:.3},\"text\":{},\"final_ms\":{:.1},\"cpu_ms\":{cpu:.1},\"first_partial_ms\":{},\"ticks\":{},\"vad_ms\":{},\"preview_cuts\":{},\"consolidations\":{},\"partials\":[{}],{}}}",
                            esc(&it.id),
                            esc(&r.text),
                            r.final_ms,
                            r.first_partial_ms,
                            r.ticks,
                            r.vad_ms,
                            r.preview_cuts,
                            r.consolidations,
                            p.join(","),
                            mem_json()
                        ));
                    }
                    Err(err) => {
                        let cpu = cpu_ms() - c;
                        out.line(format!(
                            "{{\"id\":{},{meta},\"ok\":false,\"error\":{},\"sec\":{sec:.3},\"text\":\"\",\"final_ms\":0.0,\"cpu_ms\":{cpu:.1},\"first_partial_ms\":0,\"ticks\":0,\"vad_ms\":0,\"preview_cuts\":0,\"consolidations\":0,\"partials\":[],{}}}",
                            esc(&it.id),
                            esc(&err),
                            mem_json()
                        ));
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
        }
        "memory" => {
            let mut step = |name: &str, ms: f64, extra: &str| {
                out.line(format!(
                    "{{\"step\":{},{extra},\"ms\":{ms:.1},{}}}",
                    esc(name),
                    mem_json()
                ));
            };
            step("loaded", load_ms, &meta);
            let pcm = read_wav(&items[0].wav);
            for i in 0..3 {
                let (_, ms) = ls::offline(&cfg, &pcm).unwrap_or_else(|e| panic!("memory decode{i} failed: {e}"));
                step(&format!("decode{i}"), ms, &meta);
            }
            empty_working_set();
            step("working set emptied", 0.0, &meta);
            std::thread::sleep(std::time::Duration::from_secs(5));
            step("idle 5 s after emptying", 0.0, &meta);
            let (_, ms) = ls::offline(&cfg, &pcm).unwrap_or_else(|e| panic!("memory post-empty1 failed: {e}"));
            step("first decode after emptying", ms, &meta);
            let (_, ms) = ls::offline(&cfg, &pcm).unwrap_or_else(|e| panic!("memory post-empty2 failed: {e}"));
            step("second decode after emptying", ms, &meta);
            let t_unload = std::time::Instant::now();
            gguf_asr::unload();
            let unload_ms = t_unload.elapsed().as_secs_f64() * 1000.0;
            step("unloaded", unload_ms, &meta);
            let reload_ms = ls::load(&cfg);
            let meta_after = bound_meta_json(&cfg.model_id);
            step("reloaded", reload_ms, &meta_after);
            let (_, ms) = ls::offline(&cfg, &pcm).unwrap_or_else(|e| panic!("memory post-reload failed: {e}"));
            step("first decode after reload", ms, &meta_after);
            out.line(format!(
                "{{\"step\":\"process start\",{meta},{start_mem}}}"
            ));
        }
        m => panic!("unknown mode {m}"),
    }
}
