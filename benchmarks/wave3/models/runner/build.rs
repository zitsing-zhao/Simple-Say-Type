//! Copies the production GGUF recognizer out of client/src-tauri so the Wave 3 model
//! comparison harness cannot drift from Alpha 2.1 (093a267).
//! Only the Tauri command layer and unit tests are cut; every cut asserts its marker exists.
use std::path::{Path, PathBuf};

fn until<'a>(s: &'a str, marker: &str, file: &str) -> &'a str {
    &s[..s.find(marker).unwrap_or_else(|| {
        panic!("{file}: marker {marker:?} is gone; update benchmarks/wave3/models/runner/build.rs")
    })]
}

fn main() {
    let tauri = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../client/src-tauri")
        .canonicalize()
        .unwrap();
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let read = |rel: &str| {
        let p = tauri.join(rel);
        println!("cargo:rerun-if-changed={}", p.display());
        std::fs::read_to_string(&p).unwrap().replace("\r\n", "\n")
    };
    let save = |name: &str, s: &str| {
        // include! cannot take inner doc comments
        let s: String = s
            .lines()
            .filter(|l| !l.starts_with("//!") && l.trim() != "#[tauri::command]")
            .map(|l| format!("{l}\n"))
            .collect();
        std::fs::write(out.join(name), s).unwrap();
    };
    let tests = "\n#[cfg(test)]\nmod tests {";
    let res = tauri.join("resources/test_zh.wav");
    println!("cargo:rerun-if-changed={}", res.display());
    std::fs::copy(res, out.join("test_zh.wav")).unwrap();

    let c = read("src/defaults.rs");
    let at = c
        .find("pub const LOCAL_ASR_UNLOAD_IDLE_MINUTES")
        .expect("defaults.rs: LOCAL_ASR_UNLOAD_IDLE_MINUTES is gone");
    save("defaults.rs", &c[at..at + c[at..].find(';').unwrap() + 1]);

    let g = read("src/models/gguf_asr.rs");
    save(
        "gguf_asr.rs",
        &until(&g, tests, "gguf_asr.rs").replace(
            "include_bytes!(\"../../resources/test_zh.wav\")",
            "include_bytes!(concat!(env!(\"OUT_DIR\"), \"/test_zh.wav\"))",
        ),
    );
    let v = read("src/models/local_vad.rs");
    save("local_vad.rs", until(&v, tests, "local_vad.rs"));
    let s = read("src/models/local_stream.rs");
    save(
        "local_stream.rs",
        &until(&s, "/// 开一个流式会话，返回会话 id。", "local_stream.rs")
            .replace("use tauri::{AppHandle, Emitter};", "use crate::tauri_stub::AppHandle;"),
    );
    let d = read("src/providers/asr_deepseek.rs");
    let at = d
        .find("pub(crate) fn is_unspaced_script")
        .expect("asr_deepseek.rs: is_unspaced_script is gone");
    save("asr_deepseek.rs", &d[at..at + d[at..].find("\n}\n").unwrap() + 3]);

    // Stage transcribe/ggml runtime DLLs next to model-runner.exe, skipping identical copies.
    let exe_dir = out
        .ancestors()
        .find(|d| d.file_name().is_some_and(|n| n == "build"))
        .and_then(Path::parent)
        .unwrap()
        .to_path_buf();
    for key in ["DEP_TRANSCRIBE_CPP_RUNTIME_DIR", "DEP_TRANSCRIBE_CPP_MODULE_DIR"] {
        for f in std::fs::read_dir(std::env::var(key).expect(key)).unwrap().flatten() {
            if f.path().extension().is_some_and(|x| x == "dll") {
                let dst = exe_dir.join(f.file_name());
                let same_len = dst
                    .metadata()
                    .ok()
                    .zip(f.metadata().ok())
                    .is_some_and(|(a, b)| a.len() == b.len());
                if !same_len {
                    std::fs::copy(f.path(), &dst).unwrap();
                }
            }
        }
    }
}
