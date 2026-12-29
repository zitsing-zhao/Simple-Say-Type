//! The app's recognizer with a second pass (ITN off) on exactly the final chunks the app decodes. See PROBE.md.
//! sensevoice-probe pair  --manifest m.tsv --out r.jsonl [--language auto] [--fail-second]
//! sensevoice-probe gated --manifest m.tsv --out r.jsonl --after-key-ms N --in-pause-ms N [--language auto] [--fail-second]
//! SST_BENCH_MODELS = models folder
#![allow(dead_code, unused_imports)]
#[path = "../../asr/common/harness.rs"]
mod harness;
mod latin_repair;

mod tauri_stub {
    pub struct AppHandle;
    impl AppHandle {
        pub fn emit<T: serde::Serialize>(&self, _event: &str, _payload: T) -> Result<(), String> { Ok(()) }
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
    pub mod local_vad { include!(concat!(env!("OUT_DIR"), "/local_vad.rs")); }
    pub mod gguf_asr {
        include!(concat!(env!("OUT_DIR"), "/gguf_asr.rs"));

        /// What `run_cached` does for one chunk, with ITN off: same loaded session, language and tail padding.
        /// Never loads a model or changes the backend.
        pub(crate) fn second_pass(model_id: &str, language: &str, samples: &[f32], sample_rate: usize) -> Result<String, String> {
            let mut cache = CACHE.lock().map_err(|e| e.to_string())?;
            let entry = cache.as_mut().ok_or("Model is not loaded")?;
            if entry.model_id != model_id || entry.arch != "sensevoice" || !entry.supports_itn {
                return Err("The loaded model has no second pass".into());
            }
            let input = pad_tail(samples, entry.tail_pad_ms * sample_rate / 1000);
            if entry.max_audio_ms > 0 && input.len() > entry.max_audio_ms as usize / 1000 * sample_rate {
                return Err("The chunk is longer than one pass takes".into());
            }
            let mut opts = run_options(language, &entry.languages, entry.supports_itn, entry.supports_pnc);
            opts.itn = Itn::Off;
            entry.peak_decoded_samples = entry.peak_decoded_samples.max(input.len());
            entry.session.run(&input, &opts).map(|t| t.text.trim().to_string()).map_err(|e| format!("Inference failed: {e}"))
        }
    }
    pub mod local_stream {
        include!(concat!(env!("OUT_DIR"), "/local_stream.rs"));

        use crate::harness::{self, FRAME};
        use crate::latin_repair::{conditional, repair, suspects, Limits};
        use serde_json::{json, Value};
        use std::cell::{Cell, RefCell};
        use std::hash::{Hash, Hasher};

        const MODEL: &str = "sensevoice-small-gguf";

        #[derive(Clone)]
        pub struct Setup {
            pub language: String,
            /// None: `pair`, the second pass always runs and the app gets the first pass back.
            pub limits: Option<Limits>,
            /// Every second pass fails, to see the fallback.
            pub fail: bool,
        }

        fn args(language: &str) -> EngineArgs {
            EngineArgs { model_id: MODEL.into(), language: language.into(), accelerator: "cpu".into(), gpu_device: String::new() }
        }

        pub fn load() -> Option<String> {
            gguf_asr::preload(MODEL, "cpu", "").expect("load");
            gguf_asr::current_backend()
        }

        fn ms(d: Duration) -> f64 { d.as_secs_f64() * 1000.0 }

        fn fingerprint(samples: &[f32]) -> u64 {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            samples.iter().for_each(|s| s.to_bits().hash(&mut h));
            h.finish()
        }

        /// The app's decoder. `finalize` is where the app would repair: it gets the samples and the text of a final
        /// chunk, once, in a pause or after the key.
        struct Probe {
            inner: EngineDecoder,
            setup: Setup,
            /// First passes so far: samples (as a fingerprint and a length) and time.
            passes: Vec<(u64, usize, Duration)>,
            key: Arc<Mutex<Option<Instant>>>,
            log: Arc<Mutex<Vec<Value>>>,
        }

        impl Probe {
            fn new(setup: &Setup) -> Self {
                Probe {
                    inner: EngineDecoder::new(args(&setup.language)),
                    setup: setup.clone(),
                    passes: Vec::new(),
                    key: Arc::default(),
                    log: Arc::default(),
                }
            }

            fn second(&self, samples: &[f32]) -> Result<String, String> {
                if self.setup.fail {
                    return Err("--fail-second".into());
                }
                gguf_asr::second_pass(MODEL, &self.setup.language, samples, SR)
            }
        }

        impl Decoder for Probe {
            fn preload(&mut self) { self.inner.preload() }

            fn decode(&mut self, samples: &[f32], cancel: Option<&CancelToken>) -> Result<DecodeOutput, String> {
                let t = Instant::now();
                let out = self.inner.decode(samples, cancel)?;
                let took = t.elapsed();
                self.passes.push((fingerprint(samples), samples.len(), took));
                Ok(out)
            }

            fn is_auto_language(&self) -> bool { self.inner.is_auto_language() }

            fn finalize(&mut self, samples: &[f32], text: String, cancel: Option<&CancelToken>) -> Result<String, String> {
                let first = self.inner.finalize(samples, text, cancel)?;
                let id = (fingerprint(samples), samples.len());
                // The second pass must hear exactly what the first one did.
                let first_pass = self.passes.iter().rev().find(|p| (p.0, p.1) == id).map(|p| p.2)
                    .ok_or("probe: no first pass over these samples")?;
                let mut row = json!({ "samples": samples.len(), "first": first, "first_ms": ms(first_pass) });

                let Some(limits) = self.setup.limits else {
                    let t = Instant::now();
                    let second = self.second(samples);
                    row["second_ms"] = json!(ms(t.elapsed()));
                    row["suspects"] = suspects(&first).iter().map(|s| json!([s.word, format!("{:?}", s.reason)])).collect();
                    row["repaired"] = json!(second.as_ref().map_or_else(|_| first.clone(), |s| repair(&first, s)));
                    match second {
                        Ok(s) => row["second"] = json!(s),
                        Err(e) => row["error"] = json!(e),
                    }
                    self.log.lock().unwrap().push(row);
                    return Ok(first);
                };

                let since_key = || self.key.lock().unwrap().map(|k| k.elapsed());
                let (began, took, error) = (Cell::new(None), Cell::new(None), RefCell::new(None));
                let (text, outcome) = conditional(
                    first,
                    || limits.admits(first_pass, since_key()),
                    || false,
                    || {
                        began.set(since_key());
                        let t = Instant::now();
                        let second = self.second(samples);
                        took.set(Some(t.elapsed()));
                        second.map_err(|e| { *error.borrow_mut() = Some(e); })
                    },
                );
                let ended = took.get().and_then(|_| since_key());
                row["outcome"] = json!(format!("{outcome:?}"));
                row["text"] = json!(text);
                row["second_ms"] = json!(took.get().map(ms));
                row["error"] = json!(error.into_inner());
                // Null: the key had not been pressed yet.
                row["key_to_start_ms"] = json!(began.get().map(ms));
                row["key_to_end_ms"] = json!(ended.map(ms));
                self.log.lock().unwrap().push(row);
                Ok(text)
            }

            fn on_session_end(&mut self) { self.inner.on_session_end() }
        }

        /// The final pass alone over the whole recording, planned by the app. Every chunk gets both passes.
        pub fn pair(pcm: &[f32], setup: &Setup) -> Value {
            let mut d = Probe::new(setup);
            let app_text = Progress::default().finish(&mut d, pcm).expect("decode");
            d.on_session_end();
            let chunks = std::mem::take(&mut *d.log.lock().unwrap());
            // Joined as the app joins chunks. Null if a chunk has no such text.
            let join = |key: &str| {
                chunks.iter().map(|c| c[key].as_str()).collect::<Option<Vec<_>>>().map(|parts| {
                    let mut text = String::new();
                    parts.iter().for_each(|p| gguf_asr::append_segment_text(&mut text, p));
                    text
                })
            };
            let (first, second, repaired) = (join("first"), join("second"), join("repaired"));
            assert_eq!(first.as_deref(), Some(app_text.as_str()), "the chunks are not the app's result");
            json!({ "first": first, "second": second, "repaired": repaired, "chunks": chunks })
        }

        /// Real-time feed, then the stop key, as `sensevoice-runner live`. The time limits decide about each second pass.
        pub fn gated(pcm: &[f32], setup: &Setup) -> Value {
            let d = Probe::new(setup);
            let (key, log) = (Arc::clone(&d.key), Arc::clone(&d.log));
            let (shared, cancel) = (Arc::new(Shared::new()), CancelToken::new());
            let worker = {
                let (s, c) = (Arc::clone(&shared), cancel.clone());
                std::thread::spawn(move || worker_loop_with_stats(1, None, s, c, d))
            };
            let t0 = Instant::now();
            let mut fed = 0;
            for frame in pcm.chunks(FRAME) {
                fed += frame.len();
                harness::sleep_until(t0 + Duration::from_secs_f64(fed as f64 / SR as f64));
                shared.input.lock().unwrap().samples.extend_from_slice(frame);
                shared.wake.notify_all();
            }
            let pressed = Instant::now();
            *key.lock().unwrap() = Some(pressed);
            request_finish(&shared, &cancel);
            let (text, _) = worker.join().unwrap().expect("stream");
            let final_ms = ms(pressed.elapsed());
            let passes = std::mem::take(&mut *log.lock().unwrap());
            json!({ "text": text, "final_ms": final_ms, "passes": passes })
        }

        /// The first run pays for page faults.
        pub fn warm_up(pcm: &[f32], setup: &Setup) {
            let setup = Setup { limits: None, fail: false, ..setup.clone() };
            pair(pcm, &setup);
        }
    }
}

use harness::*;
use models::local_stream::{self as ls, Setup};
use serde_json::json;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let opt = |k: &str| a.iter().position(|x| x == k).map(|i| a[i + 1].clone());
    let need = |k: &str| opt(k).unwrap_or_else(|| panic!("{k} is required"));
    let millis = |k: &str| std::time::Duration::from_millis(need(k).parse().expect("milliseconds"));
    let limits = match a.get(1).map(String::as_str) {
        Some("pair") => None,
        Some("gated") => Some(latin_repair::Limits { after_key: millis("--after-key-ms"), in_pause: millis("--in-pause-ms") }),
        _ => panic!("first argument: pair or gated"),
    };
    let setup = Setup {
        language: opt("--language").unwrap_or_else(|| "auto".into()),
        limits,
        fail: a.iter().any(|x| x == "--fail-second"),
    };
    let items = manifest(&need("--manifest"));
    let mut out = Out::new(&need("--out"));
    let backend = ls::load();
    out.line(json!({
        "run": a[1], "language": setup.language, "backend": backend, "fail_second": setup.fail,
        "after_key_ms": limits.map(|l| l.after_key.as_millis() as u64), "in_pause_ms": limits.map(|l| l.in_pause.as_millis() as u64),
    }).to_string());
    ls::warm_up(&read_wav(&items[0].wav), &setup);
    for it in &items {
        let pcm = read_wav(&it.wav);
        let mut row = if limits.is_some() { ls::gated(&pcm, &setup) } else { ls::pair(&pcm, &setup) };
        row["id"] = json!(it.id);
        row["sec"] = json!(pcm.len() as f64 / SR as f64);
        out.line(row.to_string());
        if limits.is_some() {
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    }
}
