//! Optional speech recognition by Qwen 3.1 Message or 4 Streaming at QwenCloud, Singapore. Audio leaves
//! while the user speaks, so little is left to do after the stop. A copy stays in memory until the
//! text is there: whatever goes wrong here, the caller recognises that copy on this PC.
//! Measurements: benchmarks/cloud/README.md.
use super::settings::{flag, Settings};
use crate::{
    providers::diag,
    secrets,
    storage::Storage,
    textproc,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Map, Value};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::async_runtime::JoinHandle;
use tokio::{
    sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender},
    time::timeout,
};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{
        client::IntoClientRequest,
        http::{header::AUTHORIZATION, HeaderValue},
        Error, Message,
    },
};

/// The only address the saved key is ever sent to.
pub(crate) const URL: &str = "wss://ap-southeast-1.maas.qwencloudapi.com/api-ws/v1/inference";
const SCOPE: &str = "recorder/cloud";
/// 100 ms, the size the service was measured with.
const FRAME: usize = 1600;
const OPEN: Duration = Duration::from_secs(6);
/// Measured: 0.44 s typical, 1.0 s at most. Recognising here instead takes under a second more.
const AFTER_STOP: Duration = Duration::from_secs(3);
const MAX_WORDS: usize = 500;

/// Why the last recording fell back, for Settings. Never text or a server message.
static PROBLEM: Mutex<Option<&'static str>> = Mutex::new(None);

#[tauri::command]
pub fn cloud_speech_problem() -> Option<&'static str> {
    *PROBLEM.lock().unwrap_or_else(|e| e.into_inner())
}
fn note(problem: Option<&'static str>) {
    *PROBLEM.lock().unwrap_or_else(|e| e.into_inner()) = problem;
}

/// Whether recording normally does without the local model, so start-up need not load it.
pub fn in_use(db: &Storage) -> bool {
    flag(db, "runtime.nativeEnabled", false)
        && super::eligibility(db).is_ok()
        && Access::read(db).is_some()
}

pub(super) struct Access {
    url: &'static str,
    key: String,
}
impl Access {
    pub fn read(db: &Storage) -> Option<Self> {
        if !flag(db, "cloudSpeech.enabled", false) {
            return None;
        }
        #[cfg(sst_e2e)]
        if crate::e2e::enabled() {
            let (url, key) = crate::e2e::speech();
            return Some(Self { url, key });
        }
        match secrets::speech_key() {
            Some(key) => Some(Self { url: URL, key }),
            None => {
                note(Some("key"));
                None
            }
        }
    }
}

fn run_task(id: &str, s: &Settings, clean: bool) -> Value {
    let mut p = json!({
        "format": "pcm",
        "sample_rate": 16000,
        "intermediate_result_enabled": s.captions,
        // Removes fillers and repeats in the same request.
        "disfluency_removal_enabled": clean,
        // Do not set vad_model to near_meeting_16k: it lost whole sentences.
    });
    if ["zh", "en", "ja", "ko"].contains(&s.engine.language.as_str()) {
        p["language_hints"] = json!([s.engine.language]);
    }
    let words: Map<String, Value> = textproc::parse_vocabulary(&s.vocab)
        .into_iter()
        .map(|v| v.term.trim().to_owned())
        .filter(|w| !w.is_empty())
        .take(MAX_WORDS)
        .map(|w| (w, 4.into()))
        .collect();
    if !words.is_empty() {
        p["vocabulary"] = words.into();
    }
    json!({
        "header": { "action": "run-task", "task_id": id, "streaming": "duplex" },
        "payload": {
            "task_group": "audio", "task": "asr", "function": "recognition",
            "model": s.qwen_model, "parameters": p, "input": {},
        }
    })
}

#[derive(Default)]
struct Transcript {
    done: String,
    current: String,
}
#[derive(Debug, PartialEq)]
enum Step {
    Nothing,
    Started,
    Text,
    Finished,
    Failed(&'static str),
}
impl Transcript {
    fn line(&self) -> String {
        format!("{}{}", self.done, self.current)
    }
    fn apply(&mut self, e: &Value) -> Step {
        match e["header"]["event"].as_str() {
            Some("task-started") => Step::Started,
            Some("task-finished") => Step::Finished,
            Some("task-failed") => {
                let code = e["header"]["error_code"]
                    .as_str()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let has = |words: &[&str]| words.iter().any(|w| code.contains(w));
                Step::Failed(if has(&["arrear", "quota", "balance", "billing"]) {
                    "account"
                } else if has(&["apikey", "accessdenied", "unauthorized"]) {
                    "key"
                } else {
                    "service"
                })
            }
            Some("result-generated") => {
                // `text` is the whole current sentence, with its own punctuation and spacing.
                let s = &e["payload"]["output"]["sentence"];
                let text = s["text"].as_str().unwrap_or("");
                if text.is_empty() || s["heartbeat"] == true {
                    return Step::Nothing;
                }
                if s["sentence_end"] == true {
                    self.done.push_str(text);
                    self.current.clear();
                } else {
                    self.current = text.into();
                }
                Step::Text
            }
            _ => Step::Nothing,
        }
    }
}

/// Runs until the service has answered everything. The sender's end is the user's stop.
async fn recognise(
    access: Access,
    task: Value,
    mut audio: UnboundedReceiver<Vec<i16>>,
    caption: impl Fn(String) + Send,
) -> Result<String, &'static str> {
    let id = task["header"]["task_id"].clone();
    let mut request = access.url.into_client_request().map_err(|_| "network")?;
    let mut key = HeaderValue::from_str(&format!("Bearer {}", access.key)).map_err(|_| "key")?;
    key.set_sensitive(true);
    request.headers_mut().insert(AUTHORIZATION, key);
    let opening = async {
        let (mut ws, _) = connect_async_with_config(request, None, true)
            .await
            .map_err(|e| match e {
                Error::Http(r) if matches!(r.status().as_u16(), 401 | 403) => "key",
                Error::Http(_) => "service",
                _ => "network",
            })?;
        ws.send(Message::Text(task.to_string()))
            .await
            .map_err(|_| "network")?;
        loop {
            match read(ws.next().await)? {
                Some(e) => match Transcript::default().apply(&e) {
                    Step::Started => return Ok(ws),
                    Step::Failed(why) => return Err(why),
                    _ => {}
                },
                None => continue,
            }
        }
    };
    let (mut out, mut answers) = timeout(OPEN, opening).await.map_err(|_| "network")??.split();
    let mut text = Transcript::default();
    let mut buffer: Vec<i16> = Vec::new();
    let mut speaking = true;
    loop {
        tokio::select! {
            block = audio.recv(), if speaking => {
                speaking = block.is_some();
                buffer.extend(block.unwrap_or_default());
                // While the connection opened, audio piled up. It goes out in the same small frames.
                while buffer.len() >= FRAME || (!speaking && !buffer.is_empty()) {
                    let rest = buffer.split_off(buffer.len().min(FRAME));
                    let bytes = buffer.iter().flat_map(|s| s.to_le_bytes()).collect();
                    out.send(Message::Binary(bytes)).await.map_err(|_| "network")?;
                    buffer = rest;
                }
                if !speaking {
                    let end = json!({
                        "header": { "action": "finish-task", "task_id": id, "streaming": "duplex" },
                        "payload": { "input": {} }
                    });
                    out.send(Message::Text(end.to_string())).await.map_err(|_| "network")?;
                }
            }
            answer = answers.next() => {
                let Some(e) = read(answer)? else { continue };
                match text.apply(&e) {
                    Step::Text => {
                        #[cfg(sst_e2e)] crate::e2e::mark("first_caption");
                        caption(text.line());
                    }
                    // An answer that ends before the audio did is not a complete text.
                    Step::Finished if speaking => return Err("service"),
                    Step::Finished => return Ok(text.line()),
                    Step::Failed(why) => return Err(why),
                    _ => {}
                }
            }
        }
    }
}

fn read(m: Option<Result<Message, Error>>) -> Result<Option<Value>, &'static str> {
    match m {
        Some(Ok(Message::Text(t))) => Ok(serde_json::from_str(&t).ok()),
        Some(Ok(Message::Close(_))) | Some(Err(_)) | None => Err("network"),
        Some(Ok(_)) => Ok(None),
    }
}

struct Audio {
    copy: Mutex<Vec<i16>>,
    live: Mutex<Option<UnboundedSender<Vec<i16>>>>,
}

pub(super) struct Cloud {
    audio: Arc<Audio>,
    task: JoinHandle<Result<String, &'static str>>,
}
impl Drop for Cloud {
    /// Esc, a lost microphone or a new recording: the connection closes without a result.
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Cloud {
    /// Connects at once, sends nothing but the options until audio arrives. `failed` runs if the
    /// service is given up while the user still speaks, so the local model can load meanwhile.
    pub fn open(
        access: Access,
        s: &Settings,
        clean: bool,
        caption: impl Fn(String) + Send + 'static,
        failed: impl FnOnce() + Send + 'static,
    ) -> Self {
        let task = run_task(&uuid::Uuid::new_v4().to_string(), s, clean);
        let (tx, rx) = unbounded_channel();
        Self {
            audio: Arc::new(Audio {
                copy: Mutex::default(),
                live: Mutex::new(Some(tx)),
            }),
            task: tauri::async_runtime::spawn(async move {
                let result = recognise(access, task, rx, caption).await;
                if result.is_err() {
                    failed();
                }
                result
            }),
        }
    }

    /// For the capture worker. Never refuses: a dead connection must not end the recording.
    pub fn feed(&self) -> impl Fn(&[i16]) -> Result<bool, String> + Send + 'static {
        let audio = self.audio.clone();
        move |pcm| {
            audio.copy.lock().map_err(|e| e.to_string())?.extend(pcm);
            if let Some(live) = audio.live.lock().map_err(|e| e.to_string())?.as_ref() {
                let _ = live.send(pcm.to_vec());
            }
            Ok(true)
        }
    }

    fn wait(&mut self) -> Result<String, &'static str> {
        drop(self.audio.live.lock().unwrap_or_else(|e| e.into_inner()).take());
        tauri::async_runtime::block_on(async {
            match timeout(AFTER_STOP, &mut self.task).await {
                Ok(Ok(result)) => result,
                Ok(Err(_)) => Err("service"),
                Err(_) => Err("slow"),
            }
        })
    }

    /// The text, or the recorded audio to recognise here. No text counts as a failure too: the
    /// local model decides whether anything was said.
    pub fn finish(mut self) -> Result<String, Vec<i16>> {
        let started = Instant::now();
        let result = self.wait();
        let ms = started.elapsed().as_millis() as u64;
        match result {
            Ok(text) if !text.trim().is_empty() => {
                #[cfg(sst_e2e)]
                crate::e2e::mark("final_ready");
                diag::ok(SCOPE, ms, text.chars().count());
                note(None);
                Ok(text.trim().into())
            }
            other => {
                let why = other.err();
                diag::log(
                    SCOPE,
                    "fallback",
                    &format!("reason={} elapsed={ms}ms", why.unwrap_or("empty")),
                );
                note(why);
                Err(std::mem::take(
                    &mut *self.audio.copy.lock().unwrap_or_else(|e| e.into_inner()),
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use tokio::net::TcpListener;
    use tokio_tungstenite::{
        accept_hdr_async,
        tungstenite::handshake::server::{ErrorResponse, Request, Response},
    };

    #[derive(Clone, Copy, PartialEq)]
    enum Mode {
        Normal,
        BadKey,
        Refused,
        DropsHalfway,
        EndsEarly,
        Silent,
        Empty,
    }
    /// What the service saw: the options, then the number of audio bytes. A closed channel means
    /// the connection ended before `finish-task`.
    type Seen = mpsc::Receiver<(Value, usize)>;

    fn event(name: &str, sentence: Value) -> Message {
        Message::Text(
            json!({"header": {"event": name}, "payload": {"output": {"sentence": sentence}}})
                .to_string(),
        )
    }

    fn serve(mode: Mode) -> (Access, Seen) {
        let (tx, seen) = mpsc::channel();
        let listener =
            tauri::async_runtime::block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        tauri::async_runtime::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let check = |r: &Request, ok: Response| {
                if mode == Mode::BadKey || r.headers()[AUTHORIZATION] != "Bearer test-key" {
                    let mut no = ErrorResponse::new(None);
                    *no.status_mut() = 401.try_into().unwrap();
                    return Err(no);
                }
                Ok(ok)
            };
            let Ok(mut ws) = accept_hdr_async(tcp, check).await else { return };
            let Some(Ok(Message::Text(task))) = ws.next().await else { return };
            let task: Value = serde_json::from_str(&task).unwrap();
            if mode == Mode::Refused {
                let no = json!({"header": {"event": "task-failed", "error_code": "Arrearage"}});
                let _ = ws.send(Message::Text(no.to_string())).await;
                return;
            }
            ws.send(event("task-started", Value::Null)).await.unwrap();
            let mut bytes = 0;
            while let Some(Ok(m)) = ws.next().await {
                match m {
                    Message::Binary(b) => {
                        assert!(b.len() <= FRAME * 2 && b.len() % 2 == 0);
                        bytes += b.len();
                        match mode {
                            Mode::DropsHalfway => return,
                            Mode::EndsEarly => {
                                let _ = ws.send(event("task-finished", Value::Null)).await;
                            }
                            _ => {}
                        }
                    }
                    Message::Text(t) => {
                        assert!(t.contains("finish-task"));
                        let _ = tx.send((task.clone(), bytes));
                        if mode == Mode::Normal {
                            for (text, end) in [("Hel", false), ("Hello. ", true), ("Bye. ", true)] {
                                let s = json!({"text": text, "sentence_end": end});
                                ws.send(event("result-generated", s)).await.unwrap();
                            }
                        }
                        if mode != Mode::Silent {
                            ws.send(event("task-finished", Value::Null)).await.unwrap();
                        }
                    }
                    _ => {}
                }
            }
        });
        let access = Access {
            url: Box::leak(url.into_boxed_str()),
            key: "test-key".into(),
        };
        (access, seen)
    }

    fn settings() -> Settings {
        let db = Storage::new(":memory:".into()).unwrap();
        db.set("localAsr.language", &"en".into()).unwrap();
        Settings::read(&db, false).unwrap()
    }
    const PCM: [i16; 4000] = [7; 4000];

    /// Result, captions, and whether the local model was asked to load.
    fn run(access: Access, clean: bool) -> (Result<String, &'static str>, Vec<String>, bool) {
        let (caption, captions) = mpsc::channel();
        let (failed, failure) = mpsc::channel();
        let mut cloud = Cloud::open(
            access,
            &settings(),
            clean,
            move |line| {
                let _ = caption.send(line);
            },
            move || {
                let _ = failed.send(());
            },
        );
        let feed = cloud.feed();
        for part in PCM.chunks(480) {
            assert_eq!(feed(part), Ok(true));
        }
        std::thread::sleep(Duration::from_millis(150));
        // Still true after the service has gone.
        assert_eq!(feed(&PCM), Ok(true));
        let result = cloud.wait();
        assert_eq!(cloud.audio.copy.lock().unwrap().len(), 8000);
        drop(cloud);
        (result, captions.iter().collect(), failure.recv().is_ok())
    }

    #[test]
    fn model_choice_applies_to_the_next_dictation_and_edit() {
        let db = Storage::new(":memory:".into()).unwrap();
        let task = |edit| run_task("test", &Settings::read(&db, edit).unwrap(), !edit);
        let original = task(false);
        db.set("cloudSpeech.model", &"qwen-4".into()).unwrap();
        for edit in [false, true] {
            let payload = &task(edit)["payload"];
            assert_eq!(payload["model"], "qwen-audio-4-asr-streaming");
            assert_eq!(payload["parameters"]["disfluency_removal_enabled"], !edit);
        }
        assert_eq!(original["payload"]["model"], "qwen-audio-3.1-asr-flash-message");
        for value in ["qwen-3.1", "unknown"] {
            db.set("cloudSpeech.model", &value.into()).unwrap();
            assert_eq!(task(false), original);
        }
    }

    #[test]
    fn sends_everything_and_joins_the_sentences() {
        let (access, seen) = serve(Mode::Normal);
        let (text, captions, failed) = run(access, true);
        assert_eq!(text.unwrap(), "Hello. Bye. ");
        assert_eq!(captions, ["Hel", "Hello. ", "Hello. Bye. "]);
        assert!(!failed);
        let (task, bytes) = seen.recv().unwrap();
        assert_eq!(bytes, 16000);
        let p = &task["payload"]["parameters"];
        assert_eq!(p["disfluency_removal_enabled"], true);
        assert_eq!(p["language_hints"], json!(["en"]));
        assert!(p["vad_model"].is_null());
    }

    #[test]
    fn the_clean_up_can_be_off() {
        let (access, seen) = serve(Mode::Normal);
        assert!(run(access, false).0.is_ok());
        let (task, _) = seen.recv().unwrap();
        assert_eq!(task["payload"]["parameters"]["disfluency_removal_enabled"], false);
    }

    #[test]
    fn every_failure_is_named_and_keeps_the_audio() {
        for (mode, why) in [
            (Mode::BadKey, "key"),
            (Mode::Refused, "account"),
            (Mode::DropsHalfway, "network"),
            (Mode::EndsEarly, "service"),
        ] {
            let (access, _seen) = serve(mode);
            let (text, _, failed) = run(access, true);
            assert_eq!(text, Err(why));
            assert!(failed);
        }
        let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}", gone.local_addr().unwrap());
        drop(gone);
        let access = Access {
            url: Box::leak(url.into_boxed_str()),
            key: "test-key".into(),
        };
        let mut cloud = Cloud::open(access, &settings(), true, |_| {}, || {});
        cloud.feed()(&PCM).unwrap();
        assert!(cloud.wait().is_err());
    }

    #[test]
    fn a_silent_service_is_given_up_after_the_stop() {
        let (access, _seen) = serve(Mode::Silent);
        let started = Instant::now();
        assert_eq!(run(access, true).0, Err("slow"));
        assert!(started.elapsed() < AFTER_STOP + Duration::from_secs(1));
    }

    #[test]
    fn the_text_ends_without_the_space_the_service_adds() {
        let (access, _seen) = serve(Mode::Normal);
        let cloud = Cloud::open(access, &settings(), true, |_| {}, || {});
        cloud.feed()(&PCM).unwrap();
        assert_eq!(cloud.finish().unwrap(), "Hello. Bye.");
    }

    #[test]
    fn no_text_hands_the_audio_to_the_local_model() {
        let (access, _seen) = serve(Mode::Empty);
        let cloud = Cloud::open(access, &settings(), true, |_| {}, || {});
        cloud.feed()(&PCM).unwrap();
        assert_eq!(cloud.finish().unwrap_err(), PCM);
    }

    #[test]
    fn cancelling_closes_the_connection_without_finishing() {
        let (access, seen) = serve(Mode::Normal);
        let cloud = Cloud::open(access, &settings(), true, |_| {}, || {});
        let feed = cloud.feed();
        feed(&PCM).unwrap();
        std::thread::sleep(Duration::from_millis(150));
        drop(cloud);
        // The capture worker may outlive it for a moment.
        assert_eq!(feed(&PCM), Ok(true));
        let end = seen.recv_timeout(Duration::from_secs(3));
        assert_eq!(end, Err(mpsc::RecvTimeoutError::Disconnected));
    }

    #[test]
    fn off_by_default() {
        let db = Storage::new(":memory:".into()).unwrap();
        assert!(Access::read(&db).is_none());
        assert!(URL.starts_with("wss://"));
    }

    /// The real service, at speaking speed. Needs a test key and a public 16 kHz mono clip:
    /// SST_QWEN_KEY_FILE, SST_QWEN_WAV. Costs a fraction of a cent. SST_QWEN_URL selects a fake one.
    #[test]
    #[ignore]
    fn real_service() {
        let var = |k| std::env::var(k).unwrap();
        let key = std::fs::read_to_string(var("SST_QWEN_KEY_FILE")).unwrap();
        let wav = std::fs::read(var("SST_QWEN_WAV")).unwrap();
        let pcm: Vec<i16> = wav[44..]
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();
        let access = Access {
            url: std::env::var("SST_QWEN_URL").map_or(URL, |url| Box::leak(url.into_boxed_str())),
            key: key.trim().into(),
        };
        let started = Instant::now();
        let mut cloud = Cloud::open(
            access,
            &settings(),
            true,
            move |line| println!("{:>6} ms {line}", started.elapsed().as_millis()),
            || {},
        );
        let feed = cloud.feed();
        for (i, part) in pcm.chunks(480).enumerate() {
            let due = Duration::from_millis(30 * (i as u64 + 1));
            std::thread::sleep(due.saturating_sub(started.elapsed()));
            feed(part).unwrap();
        }
        let stop = Instant::now();
        let text = cloud.wait().unwrap();
        println!("wait after stop: {} ms\n{text}", stop.elapsed().as_millis());
    }
}
