//! One blocking worker per run. It owns every resource it opens. Dropping its
//! command sender wakes a blocked receive and unwinds the same guards as Esc.
use super::{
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

pub enum Command {
    Stop { tail: bool, modifier: bool },
    Insert,
}

pub struct Control {
    pub tx: mpsc::Sender<Command>,
    cancelled: Arc<AtomicBool>,
}
impl Drop for Control {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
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
        cancelled: Arc::default(),
    };
    let cancelled = control.cancelled.clone();
    thread::Builder::new()
        .name("recording-session".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                record(app, edit, &rx, &cancelled, &out, &NativeRules)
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
    cancelled: &AtomicBool,
    out: &Reporter,
    rules: &impl TextRules,
) -> Result<(), &'static str> {
    let live = || !cancelled.load(Ordering::Acquire);
    let db = app.state::<Storage>();
    let ticket = gguf_asr::supersede_preloads();
    let engine = Engine::read(&db);
    // Speculative only. The stream decoder also preloads on its own thread,
    // accumulating PCM in Shared even if the cache was unloaded during idle.
    let _ = thread::Builder::new()
        .name("recording-preload".into())
        .spawn(move || {
            let _ =
                gguf_asr::preload_if_current(ticket, &engine.id, &engine.accelerator, &engine.gpu);
        });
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
    let lock = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    if !live() {
        return Ok(());
    }
    let caption = out.clone();
    let show = s.captions;
    let e = &s.engine;
    let stream = Stream(
        local_stream::open_recorder(
            e.id.clone(),
            e.language.clone(),
            e.accelerator.clone(),
            e.gpu.clone(),
            move |line| {
                if show {
                    caption.send(Report::Caption(line));
                }
            },
        )
        .map_err(|_| "Speech model unavailable. Check Settings.")?,
    );
    if !live() {
        return Ok(());
    }
    let level = out.clone();
    let info = capture::open_recorder(s.mic.clone(), stream.0, move |event| {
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
    let label = s.mic.as_ref().map(|_| info.name.clone());
    out.send(Report::Opened(info.name));
    let _ = thread::Builder::new()
        .name("recording-mute".into())
        .spawn(move || {
            let state = audio_mute::get_mic_mute_state(label);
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
    let result = tauri::async_runtime::block_on(local_stream::local_stream_finish(stream.0))
        .map_err(|_| "Speech recognition failed. Please try again.")?;
    if !live() {
        return Ok(());
    }
    if result.text.trim().is_empty() {
        return Err("No speech detected");
    }
    let rendered = rules.render(&s, &ctx, &result.text, samples, |request| {
        if !live() {
            return None;
        }
        out.send(Report::Polishing);
        s.profile.call(
            &app,
            cancelled,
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
