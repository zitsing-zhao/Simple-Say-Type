//! One blocking worker per run. It owns every resource it opens. Dropping its
//! command sender wakes a blocked receive and unwinds the same guards as Esc.
use super::{
    cloud::{self, Cloud},
    mic,
    overlay_api::RunId,
    settings::{flag, Engine, Settings},
    state::{Event, Report, LOST},
    target,
    text::{NativeRules, TextRules},
};
use crate::{
    commands::{
        audio_mute,
        native_capture::{self as capture, CaptureEvent},
    },
    models::{gguf_asr, local_stream},
    storage::Storage,
    textproc::PolishStyle,
};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};

// The difference between elapsed boot time and awake time advances on
// suspend. Check on existing messages and before side effects, never poll.
fn slept_ms() -> u64 {
    use windows::Win32::System::{
        SystemInformation::GetTickCount64, WindowsProgramming::QueryUnbiasedInterruptTime,
    };
    let mut awake = 0;
    unsafe {
        if !QueryUnbiasedInterruptTime(&mut awake).as_bool() {
            return 0;
        }
        GetTickCount64().saturating_sub(awake / 10000)
    }
}

pub(super) struct Lease {
    cancelled: AtomicBool,
    slept: u64,
}
impl Lease {
    pub fn live(&self) -> bool {
        !self.cancelled.load(Ordering::Acquire) && slept_ms().abs_diff(self.slept) < 500
    }
}
pub enum Command {
    Open,
    Stop { tail: bool, modifier: bool },
    Insert,
}

pub struct Control {
    pub tx: mpsc::Sender<Command>,
    pub lease: Arc<Lease>,
}
impl Drop for Control {
    fn drop(&mut self) {
        self.lease.cancelled.store(true, Ordering::Release);
    }
}

// Serializes late opens against replacements and supplies a quit barrier.
// No context read, model inference, AI or paste holds this lock.
static CAPTURE: Mutex<()> = Mutex::new(());
pub fn wait_closed() {
    drop(CAPTURE.lock().unwrap_or_else(|e| e.into_inner()));
}

struct Stream(u64);
impl Drop for Stream {
    fn drop(&mut self) {
        local_stream::local_stream_cancel(self.0);
    }
}
impl Stream {
    fn open(e: &Engine, caption: impl Fn(String) + Send + 'static) -> Result<Self, &'static str> {
        local_stream::open_recorder(
            e.id.clone(),
            e.language.clone(),
            e.accelerator.clone(),
            e.gpu.clone(),
            caption,
        )
        .map(Self)
        .map_err(|_| NO_MODEL)
    }
    fn finish(self) -> Result<String, &'static str> {
        tauri::async_runtime::block_on(local_stream::local_stream_finish(self.0))
            .map(|r| r.text)
            .map_err(|_| "Speech recognition failed. Please try again.")
    }
}
/// What turns this recording into text.
enum Source {
    Local(Stream),
    Cloud(Cloud),
}

const NO_MODEL: &str = "Speech model unavailable. Check Settings.";
fn downloaded(id: &str) -> bool {
    crate::models::registry::list_downloaded_models()
        .iter()
        .any(|m| m.complete && m.id == id)
}

// Speculative only. The stream decoder also preloads on its own thread,
// accumulating PCM in Shared even if the cache was unloaded during idle.
fn preload(ticket: u64, engine: Engine, out: Reporter) {
    let _ = thread::Builder::new()
        .name("recording-preload".into())
        .spawn(move || {
            if crate::models::downloader::is_valid_model_id(&engine.id)
                && std::panic::catch_unwind(|| {
                    gguf_asr::preload_if_current(
                        ticket,
                        &engine.id,
                        &engine.accelerator,
                        &engine.gpu,
                    )
                })
                .is_err()
            {
                out.send(Report::Failed(NO_MODEL));
            }
        });
}

struct Mic(Option<u64>);
impl Mic {
    fn drain(&mut self) -> Option<capture::NativeCaptureStats> {
        capture::stop_recorder(self.0.take()?)
    }
}
impl Drop for Mic {
    fn drop(&mut self) {
        self.drain();
    }
}

#[derive(Clone)]
struct Reporter {
    id: RunId,
    tx: mpsc::Sender<Event>,
}
impl Reporter {
    fn send(&self, r: Report) {
        let _ = self.tx.send(Event::Report(self.id, r));
    }
}

pub fn spawn(
    app: AppHandle,
    id: RunId,
    edit: bool,
    events: mpsc::Sender<Event>,
) -> Option<Control> {
    let out = Reporter { id, tx: events };
    let (tx, rx) = mpsc::channel();
    let control = Control {
        tx,
        lease: Arc::new(Lease {
            cancelled: AtomicBool::new(false),
            slept: slept_ms(),
        }),
    };
    let lease = control.lease.clone();
    thread::Builder::new()
        .name("recording-session".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                record(app, edit, &rx, &lease, &out, &NativeRules)
            }))
            .unwrap_or(Err("Recording failed. Please try again."));
            if let Err(msg) = result {
                out.send(Report::Failed(msg));
            }
        })
        .ok()?;
    Some(control)
}

fn record(
    app: AppHandle,
    edit: bool,
    commands: &mpsc::Receiver<Command>,
    lease: &Arc<Lease>,
    out: &Reporter,
    rules: &impl TextRules,
) -> Result<(), &'static str> {
    let live = || lease.live();
    let db = app.state::<Storage>();
    if !live() {
        return Ok(());
    }
    let ticket = gguf_asr::supersede_preloads();
    let access = cloud::Access::read(&db);
    if access.is_none() {
        preload(ticket, Engine::read(&db), out.clone());
    }
    let mut ctx = target::initial(edit, rules)?;
    if !live() {
        return Ok(());
    }
    let s = Settings::read(&db, edit)?;
    if edit && !s.profile.ready() {
        return Err("Add an API key in Settings to edit text by voice");
    }
    out.send(Report::Options {
        tap: flag(&db, "tapToToggle", true),
        captions: s.captions,
        duration: flag(&db, "overlayShowDuration", true),
        sound: flag(&db, "readySoundEnabled", true),
    });
    let caption = out.clone();
    let show = s.captions;
    let caption = move |line| {
        if show {
            caption.send(Report::Caption(line));
        }
    };
    // After the checks on the target, so nothing connects for a password field. The connection
    // takes about a second; what is said meanwhile waits in memory.
    // Raw means exactly what was said. So does an instruction: "replace um with well".
    let clean = !edit && s.style != PolishStyle::Raw;
    let cloud = access.map(|access| {
        let (engine, out) = (Engine::read(&db), out.clone());
        Cloud::open(access, &s, clean, caption.clone(), move || preload(ticket, engine, out))
    });
    if !matches!(commands.recv(), Ok(Command::Open)) {
        return Ok(());
    }
    if cloud.is_none() && !downloaded(&s.engine.id) {
        return Err(NO_MODEL);
    }
    let lock = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    if !live() {
        return Ok(());
    }
    let (source, feed): (_, capture::Feed) = match cloud {
        Some(cloud) => {
            let feed = Box::new(cloud.feed());
            (Source::Cloud(cloud), feed)
        }
        None => {
            let stream = Stream::open(&s.engine, caption)?;
            let id = stream.0;
            let feed = Box::new(move |pcm: &[i16]| local_stream::feed_native(id, pcm));
            (Source::Local(stream), feed)
        }
    };
    if !live() {
        return Ok(());
    }
    let endpoints = audio_mute::capture_endpoints_with_ids().unwrap_or_default();
    let choice = mic::choose(s.mic.clone(), &endpoints, &mic::last_good(&db));
    let label_known = choice.uid.is_some();
    let level = out.clone();
    let info = capture::open_recorder(choice.uid, feed, move |event| {
        level.send(match event {
            CaptureEvent::Level {
                samples,
                rms,
                quiet,
            } => Report::Level {
                samples,
                rms,
                quiet,
            },
            CaptureEvent::Lost => Report::Lost,
        })
    })
    .map_err(|_| "Microphone unavailable. Check Settings.")?;
    let mut mic = Mic(Some(info.session_id));
    if !live() {
        return Ok(());
    }
    let mute = out.clone();
    let label = label_known.then(|| info.name.clone());
    out.send(Report::Opened(if choice.skipped_virtual {
        format!("Skipped virtual mic, using {}", info.name)
    } else {
        info.name.clone()
    }));
    let _ = thread::Builder::new()
        .name("recording-mute".into())
        .spawn(move || {
            let Ok(state) = std::panic::catch_unwind(|| audio_mute::get_mic_mute_state(label))
            else {
                mute.send(Report::Failed(LOST));
                return;
            };
            if state.matched && state.muted {
                mute.send(Report::Muted);
            }
        });
    let Ok(Command::Stop { tail, modifier }) = commands.recv() else {
        return Ok(());
    };
    let stop = Instant::now();
    if tail
        && !matches!(
            commands.recv_timeout(Duration::from_millis(150)),
            Err(mpsc::RecvTimeoutError::Timeout)
        )
    {
        return Ok(());
    }
    let stats = mic.drain().ok_or(LOST)?;
    drop(lock);
    if !stats.errors.is_empty() || stats.dropped_callbacks != 0 {
        out.send(Report::Lost);
        return Ok(());
    }
    let samples = stats.output_samples;
    out.send(Report::Drained(samples));
    if !live() || samples < 8000 {
        return Ok(());
    }
    // `cleaned`: fillers and repeats are gone already, which is all the light clean-up does.
    let (text, cleaned) = match source {
        Source::Local(stream) => (stream.finish()?, false),
        Source::Cloud(cloud) => match cloud.finish() {
            Ok(text) => (text, clean),
            Err(_) if !live() => return Ok(()),
            Err(_) if !downloaded(&s.engine.id) => {
                return Err("Cloud speech failed. Please try again.")
            }
            Err(pcm) => {
                let stream = Stream::open(&s.engine, |_| {})?;
                let _ = local_stream::feed_native(stream.0, &pcm);
                drop(pcm);
                (stream.finish()?, false)
            }
        },
    };
    if !live() {
        return Ok(());
    }
    if text.trim().is_empty() {
        return Err("No speech detected");
    }
    mic::remember(&db, &info.name, &endpoints);
    let rendered = rules.render(&s, &ctx, &text, samples, |request| {
        if !live() || (cleaned && s.style == PolishStyle::Light) {
            return None;
        }
        out.send(Report::Polishing);
        s.profile.call(
            &app,
            lease,
            request.user_content,
            request.system_prompt,
            ctx.text_context.as_ref().map(|t| t.selected_text.as_str()),
        )
    });
    if !live() {
        return Ok(());
    }
    out.send(Report::Final(rendered.text.clone()));
    if rendered.text.trim().is_empty() {
        return Ok(());
    }
    if !rendered.replace {
        out.send(Report::Held(
            "The edit failed. Your text is unchanged. You said:",
            None,
        ));
        return Ok(());
    }
    let optimistic = match target::check(&mut ctx, rules, stop, modifier) {
        Ok(v) => v,
        Err(hint) => {
            out.send(Report::Held(hint, None));
            return Ok(());
        }
    };
    out.send(Report::Checked);
    // The owner turns Esc off and grants exactly one permit. The receiver
    // and this worker are consumed even on a failed or uncertain injection.
    if matches!(commands.recv(), Ok(Command::Insert)) && live() {
        out.send(target::insert(&ctx, &rendered.text, s.protect, optimistic));
    }
    Ok(())
}
