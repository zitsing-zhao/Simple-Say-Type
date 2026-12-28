// Included only in the disposable benchmark runners. No edits to the ASR source.
fn reload_probe(mode: &str, pcm: &[f32]) -> (ls::Live, String) {
    use std::time::{Duration, Instant};
    assert!(gguf_asr::current_backend().is_some());
    let before = mem_json();
    let start = Instant::now();
    if mode == "idle" {
        gguf_asr::spawn_idle_unloader(1);
        while gguf_asr::current_backend().is_some() {
            assert!(start.elapsed().as_secs() < 125, "idle expiry timeout");
            std::thread::sleep(Duration::from_millis(10));
        }
    } else {
        gguf_asr::unload();
    }
    let wait = start.elapsed().as_millis();
    assert!(gguf_asr::current_backend().is_none());
    // The idle thread clears the status just before dropping the cache entry.
    std::thread::sleep(Duration::from_millis(100));
    let empty = mem_json();
    let t = Instant::now();
    let monitor = std::thread::spawn(move || {
        let mut loading = None;
        loop {
            if loading.is_none() && gguf_asr::loading_model().is_some() {
                loading = Some(t.elapsed().as_millis());
            }
            if gguf_asr::current_backend().is_some() {
                return (loading.expect("no load observed"), t.elapsed().as_millis());
            }
            assert!(t.elapsed().as_secs() < 15, "reload timeout");
            std::thread::sleep(Duration::from_millis(10));
        }
    });
    let result = ls::live(pcm);
    let (loading, ready) = monitor.join().unwrap();
    let probe = format!(r#"{{"wait":{wait},"loading":{loading},"ready":{ready},"before":{{{before}}},"empty":{{{empty}}}}}"#);
    (result, probe)
}
