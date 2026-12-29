//! The app's recognizer with a second pass (ITN off) on exactly the final chunks the app decodes. See PROBE.md.
//! sensevoice-probe pair  --manifest m.tsv --out r.jsonl [--language auto] [--fail-second]
//! sensevoice-probe gated --manifest m.tsv --out r.jsonl --after-key-ms N --in-pause-ms N [--language auto] [--fail-second]
//! SST_BENCH_MODELS = models folder
#![allow(dead_code, unused_imports)]
#[path = "../../asr/common/harness.rs"]
mod harness;
mod latin_repair;
mod ledger;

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
        /// Named by the engine's own test helpers.
        #[cfg(test)]
        pub fn model_dir(id: &str) -> std::path::PathBuf { checked_model_dir(id).unwrap() }
    }
    pub mod local_asr { pub struct LocalAsrResult; }
    pub mod local_vad { include!(concat!(env!("OUT_DIR"), "/local_vad.rs")); }
    /// The app's engine module.
    pub mod engine {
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
    /// What the app's `local_stream` sees as the engine: everything from the real one, with two calls observed. The
    /// app's own `EngineDecoder` stays in charge, so whatever its trait has in this revision keeps its real value.
    pub mod gguf_asr {
        pub(crate) use super::engine::*;

        use super::engine;
        use crate::latin_repair::{conditional, repair, suspects, Limits};
        use crate::ledger::{self, Ledger};
        use serde_json::{json, Value};
        use std::cell::{Cell, RefCell};
        use std::sync::Mutex;
        use std::time::{Duration, Instant};
        use transcribe_cpp::CancelToken;

        #[derive(Clone)]
        pub struct Setup {
            pub language: String,
            /// None: `pair`, the second pass always runs and the app gets the first pass back.
            pub limits: Option<Limits>,
            /// Every second pass fails, to see the fallback.
            pub fail: bool,
        }

        struct Session { setup: Setup, ledger: Ledger, log: Vec<Value> }

        // One dictation at a time.
        static SESSION: Mutex<Option<Session>> = Mutex::new(None);
        /// Apart from SESSION, which is held during a second pass.
        static KEY: Mutex<Option<Instant>> = Mutex::new(None);

        pub(crate) fn begin(setup: &Setup) {
            *KEY.lock().unwrap() = None;
            *SESSION.lock().unwrap() = Some(Session { setup: setup.clone(), ledger: Ledger::default(), log: Vec::new() });
        }

        pub(crate) fn press(at: Instant) { *KEY.lock().unwrap() = Some(at); }

        /// The finalized chunks of the session. `text`: the app's result.
        pub(crate) fn end(text: &str) -> Vec<Value> {
            let log = SESSION.lock().unwrap().take().expect("probe: no session").log;
            assert!(text.is_empty() || !log.is_empty(), "the app no longer finalizes chunks through restore_punctuation");
            log
        }

        pub(crate) fn ms(d: Duration) -> f64 { d.as_secs_f64() * 1000.0 }

        fn since_key() -> Option<Duration> { KEY.lock().unwrap().map(|k| k.elapsed()) }

        /// Called by `EngineDecoder::decode`.
        #[allow(clippy::too_many_arguments)]
        pub(crate) fn transcribe_cancellable_with_meta(
            model_id: &str,
            language: &str,
            accelerator: &str,
            gpu_device: &str,
            samples: &[f32],
            sample_rate: usize,
            cancel: Option<&CancelToken>,
        ) -> Result<DecodeOutput, String> {
            let t = Instant::now();
            let out = engine::transcribe_cancellable_with_meta(model_id, language, accelerator, gpu_device, samples, sample_rate, cancel)?;
            let took = t.elapsed();
            if let Some(s) = SESSION.lock().unwrap().as_mut() {
                s.ledger.decoded(ledger::key(samples), &out.text, took);
            }
            Ok(out)
        }

        /// Called by `EngineDecoder::finalize`, where the app would repair: the samples and the text of a final chunk,
        /// in a pause or after the key.
        #[allow(clippy::too_many_arguments)]
        pub(crate) fn restore_punctuation(
            model_id: &str,
            language: &str,
            accelerator: &str,
            gpu_device: &str,
            samples: &[f32],
            sample_rate: usize,
            text: String,
            cancel: Option<&CancelToken>,
        ) -> Result<String, String> {
            let mut guard = SESSION.lock().unwrap();
            let s = guard.as_mut().ok_or("probe: no session")?;
            let id = ledger::key(samples);
            let entry = s.ledger.finalizing(id, &text)?;
            let first = engine::restore_punctuation(model_id, language, accelerator, gpu_device, samples, sample_rate, text, cancel)?;
            let mut row = json!({
                "samples": samples.len(),
                "input": format!("{:?}", entry.input),
                "repeat": format!("{:?}", entry.repeat),
                "first": first,
                "first_ms": ms(entry.first_pass),
            });
            let fail = s.setup.fail;
            let second_pass = || {
                if fail { return Err("--fail-second".to_string()) }
                engine::second_pass(model_id, language, samples, sample_rate)
            };

            let returned = if let Some(limits) = s.setup.limits {
                let (began, took, error) = (Cell::new(None), Cell::new(None), RefCell::new(None));
                let (text, outcome) = conditional(
                    first,
                    || limits.admits(entry.first_pass, since_key()),
                    || false,
                    || {
                        began.set(since_key());
                        let t = Instant::now();
                        let second = second_pass();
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
                text
            } else {
                let t = Instant::now();
                let second = second_pass();
                row["second_ms"] = json!(ms(t.elapsed()));
                row["suspects"] = suspects(&first).iter().map(|s| json!([s.word, format!("{:?}", s.reason)])).collect();
                row["repaired"] = json!(second.as_ref().map_or_else(|_| first.clone(), |s| repair(&first, s)));
                match second {
                    Ok(s) => row["second"] = json!(s),
                    Err(e) => row["error"] = json!(e),
                }
                first
            };
            s.ledger.finalized(id, &returned);
            s.log.push(row);
            Ok(returned)
        }
    }
    pub mod local_stream {
        include!(concat!(env!("OUT_DIR"), "/local_stream.rs"));

        use super::gguf_asr::{begin, end, ms, press, Setup};
        use crate::harness::{self, FRAME};
        use serde_json::{json, Value};

        const MODEL: &str = "sensevoice-small-gguf";

        /// The app shortens previews of SenseVoice early in some revisions. Only for the record: nothing depends on it.
        pub fn has_early_preview_cuts() -> bool {
            include_str!(concat!(env!("OUT_DIR"), "/local_stream.rs")).contains("fn early_preview_cuts(")
        }

        fn decoder(setup: &Setup) -> EngineDecoder {
            EngineDecoder::new(EngineArgs {
                model_id: MODEL.into(), language: setup.language.clone(), accelerator: "cpu".into(), gpu_device: String::new(),
            })
        }

        pub fn load() -> Option<String> {
            gguf_asr::preload(MODEL, "cpu", "").expect("load");
            gguf_asr::current_backend()
        }

        /// The final pass alone over the whole recording, planned by the app. Every chunk gets both passes.
        pub fn pair(pcm: &[f32], setup: &Setup) -> Value {
            begin(setup);
            let mut d = decoder(setup);
            let app_text = Progress::default().finish(&mut d, pcm).expect("decode");
            d.on_session_end();
            let chunks = end(&app_text);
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
            begin(setup);
            let d = decoder(setup);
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
            press(pressed);
            request_finish(&shared, &cancel);
            let (text, stats) = worker.join().unwrap().expect("stream");
            let final_ms = ms(pressed.elapsed());
            let passes = end(&text);
            json!({ "text": text, "final_ms": final_ms, "preview_cuts": stats.preview_cuts, "passes": passes })
        }

        /// The first run pays for page faults.
        pub fn warm_up(pcm: &[f32], setup: &Setup) {
            let setup = Setup { limits: None, fail: false, ..setup.clone() };
            pair(pcm, &setup);
        }

        /// The app's cache and `Progress::decode_final` with a scripted decoder: no model, no VAD.
        #[cfg(test)]
        mod tests {
            use super::*;
            use crate::ledger::{key, Input, Ledger, Repeat};

            #[derive(Default)]
            struct Scripted { ledger: Ledger, seen: Vec<(Input, Repeat)> }

            impl Decoder for Scripted {
                fn decode(&mut self, samples: &[f32], _: Option<&CancelToken>) -> Result<DecodeOutput, String> {
                    let text = format!("raw {}", samples.len());
                    self.ledger.decoded(key(samples), &text, Duration::ZERO);
                    Ok(DecodeOutput { text, ..Default::default() })
                }
                fn finalize(&mut self, samples: &[f32], text: String, _: Option<&CancelToken>) -> Result<String, String> {
                    let e = self.ledger.finalizing(key(samples), &text)?;
                    self.seen.push((e.input, e.repeat));
                    let text = format!("{text} repaired");
                    self.ledger.finalized(key(samples), &text);
                    Ok(text)
                }
            }

            fn finalize_in_turn(region: &[f32], ranges: &[Range<usize>]) -> Vec<(Input, Repeat)> {
                let (mut p, mut d) = (Progress::default(), Scripted::default());
                for r in ranges {
                    p.decode_final(&mut d, 0, region, r.clone(), None).unwrap();
                }
                d.seen
            }

            /// Pause (A), pause again (A and more), then the split gives A back. See PROBE.md.
            #[test]
            fn a_split_can_finalize_repaired_text_again() {
                let region: Vec<f32> = (0..30).map(|x| x as f32).collect();
                let seen = finalize_in_turn(&region, &[0..10, 0..20, 0..10]);
                assert_eq!(seen, [(Input::Raw, Repeat::No), (Input::Raw, Repeat::No), (Input::AlreadyFinal, Repeat::Certain)]);
                assert_eq!(finalize_in_turn(&region, &[0..10, 0..10]).len(), 1, "the app skips an immediate repeat");
            }

            #[test]
            fn two_ranges_with_equal_samples_are_not_called_a_repeat() {
                let seen = finalize_in_turn(&[0.0; 30], &[0..10, 10..20]);
                assert_eq!(seen, [(Input::Raw, Repeat::No), (Input::Raw, Repeat::Possible)]);
            }
        }
    }
}

use harness::*;
use models::{gguf_asr::Setup, local_stream as ls};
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
        "early_preview_cuts": ls::has_early_preview_cuts(),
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
