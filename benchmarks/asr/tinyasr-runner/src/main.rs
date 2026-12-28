//! TinyASR: its live session (streaming + re-decodes) and its full-context second pass.
//! tinyasr-runner offline|live|memory|lid --manifest m.tsv --out r.jsonl --models DIR [--threads N]
#[path = "../../common/harness.rs"]
mod harness;
use harness::*;
use std::collections::HashMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tinyasr::{Event, Models, Options, Session, Transcription, Word, DEFAULT_BEAM, DEFAULT_CONTEXT_SCORE};

fn join(out: &mut String, words: &[Word]) {
    for w in words {
        if !w.join && !out.is_empty() { out.push(' '); }
        out.push_str(&w.text);
    }
}
#[derive(Default)]
struct Text { done: Vec<Word>, open: Vec<Word> }
impl Text {
    fn apply(&mut self, evs: Vec<Event>) {
        for e in evs {
            match e {
                Event::Commit(w) => { self.done.extend(w); self.open.clear(); }
                Event::Replace(w) => { self.done = w; self.open.clear(); }
                Event::Partial { open, tail } => { self.open = open; self.open.extend(tail); }
                Event::Eou { .. } => {}
            }
        }
    }
    fn show(&self) -> String { let mut s = String::new(); join(&mut s, &self.done); join(&mut s, &self.open); s }
}

fn load(dir: &str, lang: &str, threads: usize) -> Models {
    let file = if lang == "en" { "en-ru-uk.tzf" } else { "zh.tzf" };
    let mut m = Models::load_file(format!("{dir}/{file}"), format!("{dir}/silero_vad.onnx")).expect("model");
    m.set_threads(threads);
    m
}
fn code(it: &Item) -> &str { if it.lang == "en" { "en" } else { "zh" } }

/// Strength of the phrase list; SST_BENCH_PHRASE_SCORE overrides the engine's default.
fn phrase_score() -> f32 {
    std::env::var("SST_BENCH_PHRASE_SCORE").map_or(DEFAULT_CONTEXT_SCORE, |v| v.parse().unwrap())
}

fn second_pass(m: &Models, it: &Item, pcm: &[f32]) -> (String, f64) {
    let t = Instant::now();
    let mut f = Transcription::new(m, code(it), DEFAULT_BEAM).unwrap(); // here 0 means greedy, unlike in the C API
    if !it.phrases.is_empty() {
        f.set_context_phrases(&it.phrases.iter().map(String::as_str).collect::<Vec<_>>(), phrase_score());
    }
    f.push(pcm);
    f.finish();
    let mut s = String::new();
    for words in f { join(&mut s, &words); }
    (s, t.elapsed().as_secs_f64() * 1000.0)
}

fn live(m: &Models, it: &Item, pcm: &[f32]) -> (String, Vec<(f64, String)>, f64) {
    let (tx, rx) = mpsc::channel::<Vec<f32>>();
    let t0 = Instant::now();
    std::thread::scope(|sc| {
        // The session runs on its own thread, as it would in the app; frames queue while it is busy.
        let h = sc.spawn(move || {
            let opt = Options { clock: Some(Box::new(move || t0.elapsed().as_secs_f64())), ..Default::default() };
            let mut s = Session::new(m, code(it), opt).unwrap();
            if !it.phrases.is_empty() {
                s.set_context_phrases(&it.phrases.iter().map(String::as_str).collect::<Vec<_>>(), phrase_score());
            }
            let (mut text, mut partials, mut last) = (Text::default(), Vec::new(), String::new());
            while let Ok(mut x) = rx.recv() {
                while let Ok(more) = rx.try_recv() { x.extend(more); }
                text.apply(s.push(&x));
                let now = text.show();
                if now != last { partials.push((t0.elapsed().as_secs_f64() * 1000.0, now.clone())); last = now; }
            }
            text.apply(s.finish());
            (text.show(), partials)
        });
        let mut fed = 0;
        for frame in pcm.chunks(FRAME) {
            fed += frame.len();
            sleep_until(t0 + Duration::from_secs_f64(fed as f64 / SR as f64));
            tx.send(frame.to_vec()).unwrap();
        }
        let t1 = Instant::now();
        drop(tx);
        let (text, partials) = h.join().unwrap();
        (text, partials, t1.elapsed().as_secs_f64() * 1000.0)
    })
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let find = |k: &str| a.iter().position(|x| x == k).map(|i| a[i + 1].clone());
    let opt = |k: &str| find(k).unwrap_or_else(|| panic!("{k} is required"));
    let threads: usize = find("--threads").map_or(4, |v| v.parse().unwrap());
    let mut out = Out::new(&opt("--out"));
    let items = manifest(&opt("--manifest"));
    let dir = opt("--models");
    let start = mem_json();
    let mut cache: HashMap<String, Models> = HashMap::new();
    match a[1].as_str() {
        mode @ ("offline" | "live") => {
            for it in &items {
                if !cache.contains_key(code(it)) {
                    let m = load(&dir, code(it), threads);
                    second_pass(&m, it, &read_wav(&it.wav));
                    cache.insert(code(it).into(), m);
                }
                let m = &cache[code(it)];
                let pcm = read_wav(&it.wav);
                let c = cpu_ms();
                if mode == "offline" {
                    let (text, ms) = second_pass(m, it, &pcm);
                    out.line(format!("{{\"id\":{},\"sec\":{:.3},\"text\":{},\"ms\":{ms:.1},\"cpu_ms\":{:.1}}}", esc(&it.id), pcm.len() as f64 / SR as f64, esc(&text), cpu_ms() - c));
                } else {
                    let (text, partials, final_ms) = live(m, it, &pcm);
                    let cpu = cpu_ms() - c;
                    let (second, second_ms) = second_pass(m, it, &pcm);
                    let p: Vec<String> = partials.iter().map(|(t, s)| format!("[{t:.1},{}]", esc(s))).collect();
                    out.line(format!("{{\"id\":{},\"sec\":{:.3},\"text\":{},\"final_ms\":{final_ms:.1},\"cpu_ms\":{cpu:.1},\"second\":{},\"second_ms\":{second_ms:.1},\"partials\":[{}],{}}}",
                        esc(&it.id), pcm.len() as f64 / SR as f64, esc(&text), esc(&second), p.join(","), mem_json()));
                    std::thread::sleep(Duration::from_millis(300));
                }
            }
        }
        "lid" => {
            let mut lid = tinyasr::lid::Model::from_file(format!("{dir}/tinylid.bin")).expect("lid");
            lid.set_vad(&std::fs::read(format!("{dir}/silero_vad.onnx")).unwrap()).unwrap();
            lid.set_threads(threads);
            for it in &items {
                let pcm = read_wav(&it.wav);
                for sec in [1.0f64, 2.0, 1e9] {
                    let n = ((sec * SR as f64) as usize).min(pcm.len());
                    let t = Instant::now();
                    let r = lid.detect(&pcm[..n], &["zh", "en"]);
                    let ms = t.elapsed().as_secs_f64() * 1000.0;
                    let (l, p) = r.unwrap_or(("none".into(), 0.0));
                    out.line(format!("{{\"id\":{},\"heard\":{},\"lang\":{},\"p\":{p:.3},\"ms\":{ms:.1}}}", esc(&it.id), if sec > 1e8 { "\"all\"".into() } else { sec.to_string() }, esc(&l)));
                }
            }
        }
        "memory" => {
            let mut step = |name: &str, ms: f64| out.line(format!("{{\"step\":{},\"ms\":{ms:.1},{}}}", esc(name), mem_json()));
            let it = &items[0];
            let pcm = read_wav(&it.wav);
            let t = Instant::now();
            let m = load(&dir, code(it), threads);
            step("loaded", t.elapsed().as_secs_f64() * 1000.0);
            for i in 0..3 { let (_, ms) = second_pass(&m, it, &pcm); step(&format!("decode{i}"), ms); }
            let t = Instant::now();
            let en = load(&dir, if code(it) == "zh" { "en" } else { "zh" }, threads);
            step("second language model loaded too", t.elapsed().as_secs_f64() * 1000.0);
            let lid = tinyasr::lid::Model::from_file(format!("{dir}/tinylid.bin")).expect("lid");
            step("and tinylid", 0.0);
            drop((en, lid, m));
            step("unloaded", 0.0);
            out.line(format!("{{\"step\":\"process start\",{start}}}"));
        }
        m => panic!("unknown mode {m}"),
    }
}
