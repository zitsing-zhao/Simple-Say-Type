//! SenseVoice Small through the app's production streaming code (see build.rs).
//! sensevoice-runner offline|live|memory --manifest m.tsv --out r.jsonl   (SST_BENCH_MODELS = models folder)
#![allow(dead_code, unused_imports)]
#[path = "../../common/harness.rs"]
mod harness;

/// Takes the captions the worker would send to the window, with their arrival time.
mod tauri_stub {
    use std::sync::{Arc, Mutex};
    use std::time::Instant;
    #[derive(Clone, Default)]
    pub struct AppHandle(pub Arc<Mutex<Vec<(Instant, String)>>>);
    impl AppHandle {
        pub fn emit<T: serde::Serialize>(&self, _event: &str, payload: T) -> Result<(), String> {
            let v = serde_json::to_value(payload).unwrap();
            self.0.lock().unwrap().push((Instant::now(), v["text"].as_str().unwrap().into()));
            Ok(())
        }
    }
}
mod defaults {
    pub const APP_DIR: &str = "sst-asr-bench";
    include!(concat!(env!("OUT_DIR"), "/defaults.rs"));
}
mod providers {
    pub mod diag { pub fn log(_: &str, _: &str, _: &str) {} }
    pub mod asr_deepseek { include!(concat!(env!("OUT_DIR"), "/asr_deepseek.rs")); }
}
mod models {
    pub mod downloader {
        pub fn checked_model_dir(id: &str) -> Result<std::path::PathBuf, String> {
            Ok(std::path::PathBuf::from(std::env::var("SST_BENCH_MODELS").map_err(|e| e.to_string())?).join(id))
        }
    }
    pub mod local_asr { pub struct LocalAsrResult; }
    pub mod gguf_asr { include!(concat!(env!("OUT_DIR"), "/gguf_asr.rs")); }
    pub mod local_vad { include!(concat!(env!("OUT_DIR"), "/local_vad.rs")); }
    pub mod local_stream {
        include!(concat!(env!("OUT_DIR"), "/local_stream.rs"));

        use crate::harness::{self, FRAME};
        const MODEL: &str = "sensevoice-small-gguf";
        fn args() -> EngineArgs {
            EngineArgs { model_id: MODEL.into(), language: "auto".into(), accelerator: "cpu".into(), gpu_device: String::new() }
        }

        pub fn load() -> u128 {
            let t = Instant::now();
            gguf_asr::preload(MODEL, "cpu", "").expect("load");
            t.elapsed().as_millis()
        }

        /// The final pass alone: everything is decoded after the stop key.
        pub fn offline(pcm: &[f32]) -> (String, f64) {
            let mut d = EngineDecoder::new(args());
            let t = Instant::now();
            let text = Progress::default().finish(&mut d, pcm).expect("decode");
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            d.on_session_end();
            (text, ms)
        }

        pub struct Live { pub text: String, pub partials: Vec<(f64, String)>, pub final_ms: f64, pub decodes: u32 }

        /// Real-time feed, then the stop key. Every frame arrives when its last sample has been "spoken".
        pub fn live(pcm: &[f32]) -> Live {
            let app = AppHandle::default();
            let (shared, cancel) = (Arc::new(Shared::new()), CancelToken::new());
            let h = {
                let (a, s, c) = (app.clone(), Arc::clone(&shared), cancel.clone());
                std::thread::spawn(move || worker_loop_with_stats(1, Some(a), s, c, EngineDecoder::new(args())))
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
            let (text, stats) = h.join().unwrap().expect("stream");
            let final_ms = t1.elapsed().as_secs_f64() * 1000.0;
            let partials = app.0.lock().unwrap().iter().map(|(t, s)| ((*t - t0).as_secs_f64() * 1000.0, s.clone())).collect();
            Live { text, partials, final_ms, decodes: stats.ticks }
        }
    }
}

use harness::*;
use models::{gguf_asr, local_stream as ls};

/// Calls the engine without the app's settings, to find out which of them matters. Whole clip, raw token pieces.
/// ablate ... [--language zh] [--itn off] [--pad MS]
fn ablate(a: &[String], items: &[Item], out: &mut Out) {
    use transcribe_cpp::{Itn, Model, ModelOptions, RunOptions, SessionOptions};
    let opt = |k: &str| a.iter().position(|x| x == k).map(|i| a[i + 1].clone());
    gguf_asr::init_backends();
    let path = models::downloader::checked_model_dir("sensevoice-small-gguf").unwrap().join("SenseVoiceSmall-Q8_0.gguf");
    let model = Model::load_with(path, &ModelOptions::default()).expect("model");
    let mut s = model.session_with(&SessionOptions { n_threads: 4, ..Default::default() }).unwrap();
    let run = RunOptions {
        language: opt("--language").filter(|l| l != "auto"),
        itn: if opt("--itn").as_deref() == Some("off") { Itn::Off } else { Itn::On },
        ..Default::default()
    };
    let pad: usize = opt("--pad").map_or(300, |v| v.parse().unwrap());
    for it in items {
        let mut pcm = read_wav(&it.wav);
        let sec = pcm.len() as f64 / SR as f64;
        pcm.resize(pcm.len() + pad * 16, 0.0);
        let r = s.run(&pcm, &run).expect("run");
        let pieces: Vec<String> = r.tokens.iter().map(|t| esc(&t.text)).collect();
        out.line(format!("{{\"id\":{},\"sec\":{sec:.3},\"text\":{},\"pieces\":[{}]}}", esc(&it.id), esc(r.text.trim()), pieces.join(",")));
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let opt = |k: &str| a.iter().position(|x| x == k).map(|i| a[i + 1].clone()).unwrap_or_else(|| panic!("{k} is required"));
    let mut out = Out::new(&opt("--out"));
    let items = manifest(&opt("--manifest"));
    if a[1] == "ablate" {
        return ablate(&a, &items, &mut out);
    }
    let start = mem_json();
    let load_ms = ls::load();
    match a[1].as_str() {
        "offline" => {
            ls::offline(&read_wav(&items[0].wav)); // first run pays for page faults
            for it in &items {
                let pcm = read_wav(&it.wav);
                let c = cpu_ms();
                let (text, ms) = ls::offline(&pcm);
                out.line(format!("{{\"id\":{},\"sec\":{:.3},\"text\":{},\"ms\":{ms:.1},\"cpu_ms\":{:.1}}}", esc(&it.id), pcm.len() as f64 / SR as f64, esc(&text), cpu_ms() - c));
            }
        }
        "live" => {
            ls::offline(&read_wav(&items[0].wav));
            for it in &items {
                let pcm = read_wav(&it.wav);
                let c = cpu_ms();
                let r = ls::live(&pcm);
                let cpu = cpu_ms() - c;
                let p: Vec<String> = r.partials.iter().map(|(t, s)| format!("[{t:.1},{}]", esc(s))).collect();
                out.line(format!("{{\"id\":{},\"sec\":{:.3},\"text\":{},\"final_ms\":{:.1},\"cpu_ms\":{cpu:.1},\"partials\":[{}],{}}}",
                    esc(&it.id), pcm.len() as f64 / SR as f64, esc(&r.text), r.final_ms, p.join(","), mem_json()));
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
        }
        "memory" => {
            let mut step = |name: &str, ms: f64| out.line(format!("{{\"step\":{},\"ms\":{ms:.1},{}}}", esc(name), mem_json()));
            step("loaded", load_ms as f64);
            let pcm = read_wav(&items[0].wav);
            for i in 0..3 { let (_, ms) = ls::offline(&pcm); step(&format!("decode{i}"), ms); }
            empty_working_set();
            step("working set emptied", 0.0);
            std::thread::sleep(std::time::Duration::from_secs(5));
            step("idle 5 s after emptying", 0.0);
            let (_, ms) = ls::offline(&pcm); step("first decode after emptying", ms);
            let (_, ms) = ls::offline(&pcm); step("second decode after emptying", ms);
            gguf_asr::unload();
            step("unloaded", 0.0);
            let ms = ls::load(); step("reloaded", ms as f64);
            let (_, ms) = ls::offline(&pcm); step("first decode after reload", ms);
            out.line(format!("{{\"step\":\"process start\",{start}}}"));
        }
        m => panic!("unknown mode {m}"),
    }
}
