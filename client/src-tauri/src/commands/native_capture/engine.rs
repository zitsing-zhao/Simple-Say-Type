//! The Windows capture session: one worker thread owns the microphone stream from open to close.
//!
//! Device callback (downmix, copy into a ring, never waits) → worker (resample to 16 kHz Int16) →
//! the page, or straight into a local streaming session (`Feed`). Nothing here knows WASAPI: the
//! microphone is a `Backend`, so the tests drive all of it with synthetic audio.

use super::pipeline::Pipeline;
use super::{NativeCaptureInfo, NativeCaptureStats, PAGE_GONE_AFTER, STALL_AFTER};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};
use tauri::ipc::{Channel, InvokeResponseBody};

/// Takes 16 kHz mono samples. `Ok(false)` = the receiver is closed, send nothing more.
pub type Feed = Box<dyn FnMut(&[i16]) -> Result<bool, String> + Send>;

/// More than one recording plus one microphone test means the page forgot to close some.
const MAX_SESSIONS: usize = 4;
const MAX_ERRORS: usize = 20;
/// Mono samples between callback and worker: 11 s at 48 kHz, 2.7 s at 192 kHz.
const RING_SAMPLES: usize = 1 << 19;

fn log(line: &str) {
    // Unit tests must not write into the log of the installed app.
    if cfg!(not(test)) {
        crate::commands::system::write_log_line(&format!("[native-capture] {line}"));
    }
}

#[derive(Clone)]
pub struct Timing {
    /// Longest sleep of the worker. A callback or a request wakes it at once.
    pub tick: Duration,
    pub open: Duration,
    pub stop: Duration,
    /// At stop, how long to wait for the packet that was being recorded when stop was called.
    pub last_packet: Duration,
    /// Bluetooth headsets need seconds to deliver their first audio.
    pub first_audio: Duration,
    pub stall: Duration,
    /// Without audio for this long, check whether the endpoint still exists.
    pub probe: Duration,
    pub page_gone: Duration,
    /// This long without any callback, between two or before stop, means audio is missing.
    /// Quiet input does not count: a working microphone delivers silence too.
    pub max_silence: Duration,
    /// How long a session that lost its microphone waits for the page to stop it.
    pub linger: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        let ms = Duration::from_millis;
        Self {
            tick: ms(50),
            open: ms(10_000),
            stop: ms(5_000),
            last_packet: ms(40),
            first_audio: ms(6_000),
            stall: STALL_AFTER,
            probe: ms(500),
            page_gone: PAGE_GONE_AFTER,
            max_silence: ms(500),
            linger: ms(60_000),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Opened {
    pub uid: String,
    pub name: String,
    pub is_default: bool,
    pub rate: u32,
    pub channels: u16,
}

#[derive(Debug, Clone)]
pub enum OpenError {
    Denied(String),
    Missing(String),
    Failed(String),
}

impl std::fmt::Display for OpenError {
    /// The page tells these apart by the getUserMedia error name in front.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::Denied(message) => write!(f, "NotAllowedError: {message}"),
            OpenError::Missing(message) => write!(f, "NotFoundError: {message}"),
            OpenError::Failed(message) => f.write_str(message),
        }
    }
}

/// Where the audio comes from. Lives on the worker thread.
pub trait Backend: Send + 'static {
    /// Dropping it stops the callbacks before returning.
    type Stream;
    /// Opens and starts the microphone. Called once per session.
    fn open(&mut self, sink: Sink) -> Result<(Opened, Self::Stream), OpenError>;
    fn endpoint_present(&mut self) -> bool;
}

/// Single-producer single-consumer queue of samples. No locks and no allocation in the callback.
struct Ring {
    slots: Box<[AtomicU32]>,
    read: AtomicUsize,
    written: AtomicUsize,
}

impl Ring {
    fn new(capacity: usize) -> Self {
        assert!(capacity.is_power_of_two());
        Self {
            slots: (0..capacity).map(|_| AtomicU32::new(0)).collect(),
            read: AtomicUsize::new(0),
            written: AtomicUsize::new(0),
        }
    }

    /// All `count` samples or, when they do not fit, none.
    fn push(&self, count: usize, samples: impl Iterator<Item = f32>) -> bool {
        let written = self.written.load(Ordering::Relaxed);
        let used = written.wrapping_sub(self.read.load(Ordering::Acquire));
        if count > self.slots.len() - used {
            return false;
        }
        let mask = self.slots.len() - 1;
        for (i, sample) in samples.take(count).enumerate() {
            self.slots[written.wrapping_add(i) & mask].store(sample.to_bits(), Ordering::Relaxed);
        }
        self.written.store(written.wrapping_add(count), Ordering::Release);
        true
    }

    fn pop_all(&self, out: &mut Vec<f32>) {
        let read = self.read.load(Ordering::Relaxed);
        let written = self.written.load(Ordering::Acquire);
        let mask = self.slots.len() - 1;
        let count = written.wrapping_sub(read);
        out.extend((0..count).map(|i| f32::from_bits(self.slots[read.wrapping_add(i) & mask].load(Ordering::Relaxed))));
        self.read.store(written, Ordering::Release);
    }
}

#[derive(Default)]
struct Counters {
    callbacks: AtomicU64,
    dropped: AtomicU64,
    input_frames: AtomicU64,
    /// Samples the page or the streaming session really got.
    output_samples: AtomicU64,
    /// 0 = no callback yet, otherwise milliseconds + 1
    first_callback_ms_plus1: AtomicU64,
    last_callback_ms: AtomicU64,
    /// The device reported a discontinuity that the worker has not passed on yet.
    gap: AtomicBool,
}

/// What a device error means for the recording.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fault {
    /// Harmless: the stream goes on and no audio is missing.
    Notice,
    /// The stream goes on, but audio is missing. Fatal, except before the first audio: there is
    /// nothing recorded yet that could have a hole.
    Gap,
    /// No more audio will come from this stream. Fatal: what is said from here on is lost, and a
    /// reopened stream would leave a hole.
    Ended,
}

/// The callback side of one opened stream.
#[derive(Clone)]
pub struct Sink {
    ring: Arc<Ring>,
    /// The stream ended by itself.
    dead: Arc<AtomicBool>,
    faults: mpsc::SyncSender<String>,
    shared: Arc<Shared>,
    worker: Thread,
}

impl Sink {
    /// Interleaved samples as the device delivers them.
    pub fn audio<T: Copy>(&self, data: &[T], channels: usize)
    where
        f32: cpal::FromSample<T>,
    {
        use cpal::FromSample;
        let channels = channels.max(1);
        let frames = data.len() / channels;
        if frames == 0 {
            return;
        }
        let counters = &self.shared.counters;
        let now = self.shared.now().as_millis() as u64;
        let previous = counters.last_callback_ms.swap(now, Ordering::Relaxed);
        if counters.callbacks.fetch_add(1, Ordering::Relaxed) == 0 {
            counters.first_callback_ms_plus1.store(now + 1, Ordering::Relaxed);
        } else if u128::from(now.saturating_sub(previous)) >= self.shared.max_silence.as_millis() {
            counters.gap.store(true, Ordering::Release);
        }
        counters.input_frames.fetch_add(frames as u64, Ordering::Relaxed);
        let scale = 1.0 / channels as f32;
        let mono = data.chunks_exact(channels).map(|frame| {
            let sample = frame.iter().map(|s| f32::from_sample_(*s)).sum::<f32>() * scale;
            // One broken sample would spoil a whole resampler block.
            if sample.is_finite() { sample } else { 0.0 }
        });
        if !self.ring.push(frames, mono) {
            counters.dropped.fetch_add(1, Ordering::Relaxed);
        }
        self.worker.unpark();
    }

    pub fn fault(&self, fault: Fault, message: String) {
        let _ = self.faults.try_send(message);
        match fault {
            // Windows leaves the discontinuity flag undefined on the first packet, and cpal reports a
            // packet's flag before its audio. cpal skips it only at device position 0; some
            // microphone arrays start at 480.
            Fault::Gap if self.shared.counters.callbacks.load(Ordering::Relaxed) == 0 => {}
            // A flag, not the message: the queue may be full.
            Fault::Gap => self.shared.counters.gap.store(true, Ordering::Release),
            Fault::Ended => self.dead.store(true, Ordering::Release),
            Fault::Notice => {}
        }
        self.worker.unpark();
    }
}

const RUN: u8 = 0;
/// Deliver everything recorded so far, then end.
const STOP: u8 = 1;
/// Release the microphone; nobody wants the rest.
const DISCARD: u8 = 2;

pub struct Shared {
    mode: AtomicU8,
    opened_at: Instant,
    max_silence: Duration,
    last_ack_ms: AtomicU64,
    counters: Counters,
    /// Audio was lost: the result must not be used as if it were complete.
    errors: Mutex<Vec<String>>,
    /// Worth a log line, nothing is missing.
    warnings: Mutex<Vec<String>>,
}

impl Shared {
    fn now(&self) -> Duration {
        self.opened_at.elapsed()
    }

    fn mode(&self) -> u8 {
        self.mode.load(Ordering::Acquire)
    }

    /// Sleeps, but not past a request.
    fn pause(&self, duration: Duration) {
        let until = Instant::now() + duration;
        while self.mode() == RUN {
            let Some(left) = until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) else { return };
            thread::park_timeout(left);
        }
    }

    fn note_error(&self, message: &str) {
        Self::note(&self.errors, message);
    }

    fn note(list: &Mutex<Vec<String>>, message: &str) {
        let mut list = list.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if list.len() < MAX_ERRORS {
            list.push(message.to_string());
        }
    }

    fn stats(&self) -> NativeCaptureStats {
        let first = self.counters.first_callback_ms_plus1.load(Ordering::Relaxed);
        NativeCaptureStats {
            callbacks: self.counters.callbacks.load(Ordering::Relaxed),
            dropped_callbacks: self.counters.dropped.load(Ordering::Relaxed),
            input_frames: self.counters.input_frames.load(Ordering::Relaxed),
            output_samples: self.counters.output_samples.load(Ordering::Relaxed),
            first_callback_ms: first.checked_sub(1),
            errors: self.errors.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone(),
            warnings: self.warnings.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone(),
        }
    }
}

/// Rust port of `trailingQuiet.ts`. Its windows do not line up with the blocks sent here (320 and
/// 480 samples), so an unfinished window carries over to the next block.
#[derive(Default)]
struct TrailingQuiet {
    peak: f64,
    quiet: u32,
    sum: f64,
    count: u32,
}

impl TrailingQuiet {
    const WINDOW_SAMPLES: u32 = 320;
    const QUIET_SAMPLES: u32 = 3200;
    const QUIET_RATIO: f64 = 0.1;
    const PEAK_DECAY: f64 = 0.998;

    fn push(&mut self, pcm: &[i16]) {
        for sample in pcm {
            self.sum += f64::from(*sample).powi(2);
            self.count += 1;
            if self.count < Self::WINDOW_SAMPLES {
                continue;
            }
            let rms = (self.sum / f64::from(Self::WINDOW_SAMPLES)).sqrt();
            self.sum = 0.0;
            self.count = 0;
            self.peak = (self.peak * Self::PEAK_DECAY).max(rms);
            self.quiet = if rms < self.peak * Self::QUIET_RATIO { self.quiet + Self::WINDOW_SAMPLES } else { 0 };
        }
    }

    fn finished_speaking(&self) -> bool {
        self.quiet >= Self::QUIET_SAMPLES
    }
}

/// Everything that leaves the worker.
pub(crate) enum CaptureEvent {
    Level { samples: usize, rms: f32, quiet: bool },
    Lost,
}

type Listener = Box<dyn Fn(CaptureEvent) + Send>;

enum Destination {
    Page(Channel<InvokeResponseBody>),
    Recorder(Listener),
}

struct Output {
    channel: Destination,
    feed: Option<Feed>,
    quiet: TrailingQuiet,
    /// The streaming session takes no more audio.
    refused: bool,
    drop_reported: bool,
    shared: Arc<Shared>,
}

impl Output {
    fn json(&self, value: serde_json::Value) {
        match &self.channel {
            Destination::Page(channel) => { let _ = channel.send(InvokeResponseBody::Json(value.to_string())); }
            Destination::Recorder(listener) if matches!(value["type"].as_str(), Some("error" | "lost")) => listener(CaptureEvent::Lost),
            _ => {}
        }
    }

    fn error(&self, message: &str) {
        if matches!(self.channel, Destination::Page(_)) { log(&format!("stream error: {message}")); }
        self.shared.note_error(message);
        self.json(serde_json::json!({ "type": "error", "message": message }));
    }

    fn warning(&self, message: &str) {
        if matches!(self.channel, Destination::Page(_)) { log(&format!("stream warning: {message}")); }
        Shared::note(&self.shared.warnings, message);
        self.json(serde_json::json!({ "type": "warning", "message": message }));
    }

    /// Loss the callback side noticed since the last look.
    fn report_loss(&mut self) {
        let counters = &self.shared.counters;
        let gap = counters.gap.swap(false, Ordering::AcqRel);
        let dropped = !self.drop_reported && counters.dropped.load(Ordering::Relaxed) > 0;
        if gap {
            self.error("the microphone skipped audio; part of the recording is missing");
        }
        if dropped {
            self.drop_reported = true;
            self.error("audio was dropped; part of the recording is missing");
        }
    }

    fn lost(&self, reason: &str) {
        log(&format!("microphone lost: {reason}"));
        self.json(serde_json::json!({ "type": "lost", "reason": reason }));
    }

    fn block(&mut self, pcm: &[i16]) {
        if self.refused {
            return;
        }
        if let Some(feed) = self.feed.as_mut() {
            let refusal = match feed(pcm) {
                Ok(true) => None,
                Ok(false) => Some("the local streaming session is closed".to_string()),
                Err(e) => Some(format!("the local streaming session failed: {e}")),
            };
            if let Some(message) = refusal {
                self.refused = true;
                self.error(&message);
                return;
            }
            self.quiet.push(pcm);
            let sum: f64 = pcm.iter().map(|s| (f64::from(*s) / 32768.0).powi(2)).sum();
            let rms = (sum / pcm.len().max(1) as f64).sqrt();
            let quiet = self.quiet.finished_speaking();
            match &self.channel {
                Destination::Page(_) => self.json(serde_json::json!({
                    "type": "level", "samples": pcm.len(), "rms": rms, "finishedSpeaking": quiet,
                })),
                Destination::Recorder(listener) => listener(CaptureEvent::Level { samples: pcm.len(), rms: rms as f32, quiet }),
            }
        } else if let Destination::Page(channel) = &self.channel {
            let bytes = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
            let _ = channel.send(InvokeResponseBody::Raw(bytes));
        }
        self.shared.counters.output_samples.fetch_add(pcm.len() as u64, Ordering::Relaxed);
    }
}

/// The opened stream with its queue and resampler.
struct Segment<S> {
    stream: Option<S>,
    ring: Arc<Ring>,
    dead: Arc<AtomicBool>,
    faults: mpsc::Receiver<String>,
    pipeline: Pipeline,
    scratch: Vec<f32>,
}

impl<S> Segment<S> {
    fn open<B: Backend<Stream = S>>(backend: &mut B, shared: &Arc<Shared>) -> Result<(Opened, Self), OpenError> {
        let ring = Arc::new(Ring::new(RING_SAMPLES));
        let dead = Arc::new(AtomicBool::new(false));
        let (fault_tx, faults) = mpsc::sync_channel(16);
        let sink = Sink {
            ring: ring.clone(),
            dead: dead.clone(),
            faults: fault_tx,
            shared: shared.clone(),
            worker: thread::current(),
        };
        let (opened, stream) = backend.open(sink)?;
        let pipeline = Pipeline::new(opened.rate)
            .map_err(|e| OpenError::Failed(format!("microphone {}: failed to create resampler: {e}", opened.name)))?;
        Ok((opened, Self { stream: Some(stream), ring, dead, faults, pipeline, scratch: Vec::new() }))
    }

    /// Passes on what the callback queued. True if there was audio.
    fn pump(&mut self, out: &mut Output) -> bool {
        self.scratch.clear();
        self.ring.pop_all(&mut self.scratch);
        self.pipeline.push(&self.scratch, &mut |pcm| out.block(pcm));
        for message in self.faults.try_iter() {
            out.warning(&message);
        }
        out.report_loss();
        !self.scratch.is_empty()
    }

    fn dead(&self) -> bool {
        self.dead.load(Ordering::Acquire)
    }

    /// Closes the microphone and delivers everything it recorded, resampler tail included.
    fn finish(mut self, out: &mut Output, last_packet: Duration) {
        let shared = out.shared.clone();
        let callbacks = &shared.counters.callbacks;
        let (before, until) = (callbacks.load(Ordering::Relaxed), Instant::now() + last_packet);
        while !out.refused && !self.dead() && callbacks.load(Ordering::Relaxed) == before && Instant::now() < until {
            thread::park_timeout(Duration::from_millis(2));
        }
        // No callback runs after this line.
        self.stream = None;
        self.pump(out);
        self.pipeline.finish(&mut |pcm| out.block(pcm));
    }
}

fn run<B: Backend>(
    mut backend: B,
    out: &mut Output,
    timing: &Timing,
    ready: mpsc::SyncSender<Result<Opened, OpenError>>,
) {
    let shared = out.shared.clone();
    let mut segment = match Segment::open(&mut backend, &shared) {
        Ok((opened, segment)) => {
            // Nobody waits any more when opening took too long.
            if ready.send(Ok(opened)).is_err() {
                return;
            }
            Some(segment)
        }
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    let mut first_audio: Option<Duration> = None;
    let mut stall_at = shared.now() + timing.first_audio;
    let mut probe_at = Duration::MAX;
    let mut linger_until = Duration::MAX;

    loop {
        match shared.mode() {
            DISCARD => return,
            STOP => {
                if let Some(segment) = segment.take() {
                    let callbacks = &shared.counters.callbacks;
                    let last = Duration::from_millis(shared.counters.last_callback_ms.load(Ordering::Relaxed));
                    let silent = callbacks.load(Ordering::Relaxed) > 0
                        && shared.now().saturating_sub(last) >= timing.max_silence;
                    let dead = segment.dead.clone();
                    segment.finish(out, timing.last_packet);
                    if silent || dead.load(Ordering::Acquire) {
                        out.error("the microphone was interrupted before the recording ended");
                    }
                }
                break;
            }
            _ => {}
        }
        let Some(current) = segment.as_mut() else {
            if shared.now() >= linger_until {
                break;
            }
            shared.pause(timing.tick);
            continue;
        };

        let got_audio = current.pump(out);
        let now = shared.now();
        if got_audio {
            first_audio.get_or_insert(now);
            stall_at = now + timing.stall;
            probe_at = now + timing.probe;
        }
        if out.refused {
            segment = None;
            out.lost("stream_closed");
            linger_until = now + timing.linger;
            continue;
        }
        let last_ack = Duration::from_millis(shared.last_ack_ms.load(Ordering::Relaxed));
        if matches!(out.channel, Destination::Page(_)) && first_audio.is_some_and(|first| now >= first.max(last_ack) + timing.page_gone) {
            log("the page stopped responding, closing the microphone");
            return;
        }
        let stalled = now >= stall_at;
        let mut failed = current.dead() || stalled;
        if !failed && now >= probe_at {
            probe_at = Duration::MAX;
            failed = !backend.endpoint_present();
        }
        if !failed {
            // Not `pause`: a callback has to end this sleep.
            thread::park_timeout(timing.tick);
            continue;
        }

        // Never reopened: whatever happened here, part of the recording is missing.
        if let Some(segment) = segment.take() {
            segment.finish(out, Duration::ZERO);
        }
        if shared.mode() != RUN {
            out.error("the microphone was interrupted; the end of the recording is missing");
        } else {
            let reason = if out.refused {
                "stream_closed"
            } else if stalled && backend.endpoint_present() {
                "stalled"
            } else {
                "disconnected"
            };
            shared.note_error(&format!("microphone lost: {reason}"));
            out.lost(reason);
            linger_until = shared.now() + timing.linger;
        }
    }
    out.json(serde_json::json!({ "type": "end" }));
}

struct Session {
    shared: Arc<Shared>,
    worker: Thread,
    done: mpsc::Receiver<()>,
    stop_timeout: Duration,
}

impl Session {
    fn request(&self, mode: u8) {
        self.shared.mode.fetch_max(mode, Ordering::AcqRel);
        self.worker.unpark();
    }
}

pub struct Registry {
    sessions: Mutex<BTreeMap<u64, Session>>,
    next_id: AtomicU64,
}

impl Registry {
    pub const fn new() -> Self {
        Self { sessions: Mutex::new(BTreeMap::new()), next_id: AtomicU64::new(1) }
    }

    fn with<T>(&self, f: impl FnOnce(&mut BTreeMap<u64, Session>) -> T) -> T {
        f(&mut self.sessions.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
    }

    pub fn start<B: Backend>(
        &'static self,
        backend: B,
        channel: Channel<InvokeResponseBody>,
        feed: Option<Feed>,
        timing: Timing,
    ) -> Result<NativeCaptureInfo, String> {
        self.open(backend, Destination::Page(channel), feed, timing)
    }

    pub fn start_recorder<B: Backend>(
        &'static self, backend: B, listener: Listener, feed: Feed, timing: Timing,
    ) -> Result<NativeCaptureInfo, String> {
        self.open(backend, Destination::Recorder(listener), Some(feed), timing)
    }

    fn open<B: Backend>(
        &'static self, backend: B, channel: Destination, feed: Option<Feed>, timing: Timing,
    ) -> Result<NativeCaptureInfo, String> {
        let direct = feed.is_some();
        let page = matches!(channel, Destination::Page(_));
        let shared = Arc::new(Shared {
            mode: AtomicU8::new(RUN),
            opened_at: Instant::now(),
            max_silence: timing.max_silence,
            last_ack_ms: AtomicU64::new(0),
            counters: Counters::default(),
            errors: Mutex::new(Vec::new()),
            warnings: Mutex::new(Vec::new()),
        });
        let mut out = Output { channel, feed, quiet: TrailingQuiet::default(), refused: false, drop_reported: false, shared: shared.clone() };
        let (ready_tx, ready) = mpsc::sync_channel(1);
        let (done_tx, done) = mpsc::sync_channel(1);
        let session_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (open_timeout, stop_timeout) = (timing.open, timing.stop);

        // Registered before the microphone opens, so that a page reload can close it at any time.
        self.with(|sessions| {
            while sessions.len() >= MAX_SESSIONS {
                let Some((id, session)) = sessions.pop_first() else { break };
                log(&format!("closing stale session {id}"));
                session.request(DISCARD);
            }
            let worker = thread::Builder::new()
                .name("sst-native-capture".into())
                .spawn(move || {
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        run(backend, &mut out, &timing, ready_tx);
                    })).is_err() {
                        out.shared.note_error("capture_panic");
                        out.lost("capture_panic");
                    }
                    let _ = done_tx.send(());
                    // Ended without `stop`: nobody else removes it.
                    self.with(|sessions| sessions.remove(&session_id));
                })
                .map_err(|e| format!("failed to spawn capture worker: {e}"))?;
            let worker = worker.thread().clone();
            sessions.insert(session_id, Session { shared: shared.clone(), worker, done, stop_timeout });
            Ok::<_, String>(())
        })?;

        let opened = match ready.recv_timeout(open_timeout) {
            Ok(Ok(opened)) => opened,
            Ok(Err(e)) => return Err(e.to_string()),
            Err(e) => {
                if let Some(session) = self.with(|sessions| sessions.remove(&session_id)) {
                    session.request(DISCARD);
                }
                return Err(match e {
                    mpsc::RecvTimeoutError::Timeout => "the microphone did not open in time".into(),
                    mpsc::RecvTimeoutError::Disconnected => "the capture worker failed".into(),
                });
            }
        };
        if shared.mode() != RUN {
            return Err("capture was closed while the microphone was opening".into());
        }
        let open_ms = shared.now().as_millis() as u64;
        log(&format!(
            "session {session_id} started (WASAPI) device={:?} default={} rate={} channels={} direct={direct} open_ms={open_ms}",
            if page { &opened.name } else { "native" }, opened.is_default, opened.rate, opened.channels
        ));
        Ok(NativeCaptureInfo {
            session_id,
            uid: opened.uid,
            name: opened.name,
            is_default: opened.is_default,
            device_sample_rate: opened.rate,
            device_channels: opened.channels,
            open_ms,
        })
    }

    /// Returns after everything recorded has been delivered. `None` = no such session (any more).
    pub fn stop(&self, session_id: u64) -> Option<NativeCaptureStats> {
        let session = self.with(|sessions| sessions.remove(&session_id))?;
        session.request(STOP);
        if session.done.recv_timeout(session.stop_timeout).is_err() {
            session.request(DISCARD);
            session.shared.note_error("the capture worker did not finish; the end of the recording may be missing");
        }
        let stats = session.shared.stats();
        log(&format!(
            "session {session_id} stopped callbacks={} dropped={} input_frames={} output_samples={} first_callback_ms={:?} errors={} warnings={}",
            stats.callbacks,
            stats.dropped_callbacks,
            stats.input_frames,
            stats.output_samples,
            stats.first_callback_ms,
            stats.errors.len(),
            stats.warnings.len()
        ));
        Some(stats)
    }

    pub fn ack(&self, session_id: u64) {
        self.with(|sessions| {
            if let Some(session) = sessions.get(&session_id) {
                session.shared.last_ack_ms.store(session.shared.now().as_millis() as u64, Ordering::Relaxed);
            }
        });
    }

    /// Does not wait: called on the main thread.
    pub fn close_all(&self, why: &str) {
        for (id, session) in self.with(std::mem::take) {
            log(&format!("closing session {id}: {why}"));
            session.request(DISCARD);
        }
    }
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
