// Shared by both runners so that audio, pacing, clocks and process counters are identical.
use std::io::Write;

pub const SR: usize = 16_000;
/// The recorder hands the engine 200 ms of audio at a time.
pub const FRAME: usize = SR / 5;

pub struct Item { pub id: String, pub wav: String, pub lang: String, pub phrases: Vec<String> }

/// Tab-separated: id, wav path, language, phrases joined by "|" (may be empty).
pub fn manifest(path: &str) -> Vec<Item> {
    std::fs::read_to_string(path).expect("manifest").lines().filter(|l| !l.is_empty()).map(|l| {
        let f: Vec<&str> = l.split('\t').collect();
        Item {
            id: f[0].into(), wav: f[1].into(), lang: f[2].into(),
            phrases: f.get(3).unwrap_or(&"").split('|').filter(|s| !s.is_empty()).map(Into::into).collect(),
        }
    }).collect()
}

/// 16 kHz mono 16-bit WAV.
pub fn read_wav(path: &str) -> Vec<f32> {
    let b = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    assert_eq!(&b[22..24], &[1, 0], "{path}: not mono");
    assert_eq!(u32::from_le_bytes(b[24..28].try_into().unwrap()), SR as u32, "{path}: not 16 kHz");
    assert_eq!(&b[34..36], &[16, 0], "{path}: not 16-bit");
    let at = b.windows(4).position(|w| w == b"data").expect("no data chunk") + 8;
    b[at..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect()
}

pub fn esc(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""), '\\' => o.push_str("\\\\"), '\n' => o.push_str("\\n"),
            c if (c as u32) < 32 => o.push(' '), c => o.push(c),
        }
    }
    o.push('"');
    o
}

pub struct Out(std::fs::File);
impl Out {
    pub fn new(path: &str) -> Self { Out(std::fs::File::create(path).expect("output")) }
    pub fn line(&mut self, s: String) { writeln!(self.0, "{s}").unwrap(); }
}

#[repr(C)]
#[derive(Default)]
struct Pmc { cb: u32, faults: u32, peak_ws: usize, ws: usize, a: usize, b: usize, c: usize, d: usize, pagefile: usize, peak_pagefile: usize, private: usize }
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> isize;
    fn K32GetProcessMemoryInfo(p: isize, c: *mut Pmc, cb: u32) -> i32;
    fn K32EmptyWorkingSet(p: isize) -> i32;
    fn GetProcessTimes(p: isize, c: *mut u64, e: *mut u64, k: *mut u64, u: *mut u64) -> i32;
}
fn mem() -> Pmc {
    let mut m = Pmc { cb: std::mem::size_of::<Pmc>() as u32, ..Default::default() };
    assert!(unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m, m.cb) } != 0);
    m
}
pub fn mem_json() -> String {
    let m = mem();
    let mb = |v: usize| v as f64 / 1048576.0;
    format!("\"ws_mb\":{:.1},\"private_mb\":{:.1},\"peak_ws_mb\":{:.1}", mb(m.ws), mb(m.private), mb(m.peak_ws))
}
pub fn empty_working_set() { unsafe { K32EmptyWorkingSet(GetCurrentProcess()); } }
/// CPU time of this process on all threads, in ms.
pub fn cpu_ms() -> f64 {
    let (mut c, mut e, mut k, mut u) = (0u64, 0u64, 0u64, 0u64);
    assert!(unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) } != 0);
    (k + u) as f64 / 10_000.0
}
pub fn sleep_until(t: std::time::Instant) {
    let now = std::time::Instant::now();
    if t > now { std::thread::sleep(t - now); }
}
