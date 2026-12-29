//! Synthetic audio only: no test here opens or lists a real microphone.

use super::*;
use std::collections::VecDeque;

const WAIT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Pcm(Vec<i16>),
    Json(serde_json::Value),
}

#[derive(Clone, Default)]
struct Page(Arc<Mutex<Vec<Msg>>>);

impl Page {
    fn channel(&self) -> Channel<InvokeResponseBody> {
        let log = self.0.clone();
        Channel::new(move |body| {
            log.lock().unwrap().push(match body {
                InvokeResponseBody::Raw(bytes) => {
                    Msg::Pcm(bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect())
                }
                InvokeResponseBody::Json(text) => Msg::Json(serde_json::from_str(&text).unwrap()),
            });
            Ok(())
        })
    }

    fn all(&self) -> Vec<Msg> {
        self.0.lock().unwrap().clone()
    }

    fn pcm(&self) -> Vec<i16> {
        self.all().into_iter().filter_map(|m| if let Msg::Pcm(pcm) = m { Some(pcm) } else { None }).flatten().collect()
    }

    fn json(&self, kind: &str) -> Vec<serde_json::Value> {
        let of_kind = |m| match m {
            Msg::Json(value) if value["type"] == kind => Some(value),
            _ => None,
        };
        self.all().into_iter().filter_map(of_kind).collect()
    }

    fn lost(&self) -> Vec<String> {
        self.json("lost").iter().map(|v| v["reason"].as_str().unwrap().to_string()).collect()
    }
}

/// One scripted microphone. Every open takes the next entry of `script`.
struct Fake {
    script: VecDeque<Result<u32, OpenError>>,
    channels: u16,
    open_delay: Duration,
    state: Arc<Mic>,
    sinks: mpsc::Sender<Sink>,
}

#[derive(Default)]
struct Mic {
    unplugged: AtomicBool,
    opens: AtomicUsize,
    live: AtomicUsize,
}

struct FakeStream(Arc<Mic>);

impl Drop for FakeStream {
    fn drop(&mut self) {
        self.0.live.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Backend for Fake {
    type Stream = FakeStream;

    fn open(&mut self, sink: Sink) -> Result<(Opened, FakeStream), OpenError> {
        thread::sleep(self.open_delay);
        self.state.opens.fetch_add(1, Ordering::SeqCst);
        let rate = self.script.pop_front().unwrap_or(Err(OpenError::Failed("in use".into())))?;
        self.state.live.fetch_add(1, Ordering::SeqCst);
        let _ = self.sinks.send(sink);
        let opened =
            Opened { uid: "{mic}".into(), name: "Mic".into(), is_default: true, rate, channels: self.channels };
        Ok((opened, FakeStream(self.state.clone())))
    }

    fn endpoint_present(&mut self) -> bool {
        !self.state.unplugged.load(Ordering::SeqCst)
    }
}

struct Rig {
    registry: &'static Registry,
    page: Page,
    mic: Arc<Mic>,
    sinks: mpsc::Receiver<Sink>,
    fed: Arc<Mutex<Vec<i16>>>,
    /// Blocks the streaming session still accepts.
    accepts: Arc<AtomicUsize>,
    timing: Timing,
    backend: Option<Fake>,
}

impl Rig {
    fn new(script: impl IntoIterator<Item = Result<u32, OpenError>>) -> Self {
        let mic = Arc::new(Mic::default());
        let (sinks_tx, sinks) = mpsc::channel();
        let backend = Fake {
            script: script.into_iter().collect(),
            channels: 1,
            open_delay: Duration::ZERO,
            state: mic.clone(),
            sinks: sinks_tx,
        };
        let ms = Duration::from_millis;
        // Nothing times out unless a test asks for it.
        let timing = Timing {
            tick: ms(5),
            open: WAIT,
            stop: WAIT,
            last_packet: ms(1),
            first_audio: ms(60_000),
            stall: ms(60_000),
            probe: ms(60_000),
            page_gone: ms(60_000),
            max_silence: ms(60_000),
            linger: ms(60_000),
        };
        Self {
            registry: Box::leak(Box::new(Registry::new())),
            page: Page::default(),
            mic,
            sinks,
            fed: Arc::default(),
            accepts: Arc::new(AtomicUsize::new(usize::MAX)),
            timing,
            backend: Some(backend),
        }
    }

    fn start(&mut self, direct: bool) -> Result<NativeCaptureInfo, String> {
        let (fed, accepts) = (self.fed.clone(), self.accepts.clone());
        let feed: Feed = Box::new(move |pcm| {
            if accepts.load(Ordering::SeqCst) == 0 {
                return Ok(false);
            }
            accepts.fetch_sub(1, Ordering::SeqCst);
            fed.lock().unwrap().extend_from_slice(pcm);
            Ok(true)
        });
        let backend = self.backend.take().unwrap();
        self.registry.start(backend, self.page.channel(), direct.then_some(feed), self.timing.clone())
    }

    fn sink(&self) -> Sink {
        self.sinks.recv_timeout(WAIT).expect("the microphone was not opened")
    }

    fn live(&self) -> usize {
        self.mic.live.load(Ordering::SeqCst)
    }

    fn fed(&self) -> Vec<i16> {
        self.fed.lock().unwrap().clone()
    }
}

fn eventually(what: &str, check: impl Fn() -> bool) {
    let until = Instant::now() + WAIT;
    while !check() {
        assert!(Instant::now() < until, "timed out: {what}");
        thread::sleep(Duration::from_millis(2));
    }
}

fn tone(rate: u32, seconds: f64) -> Vec<f32> {
    let step = 2.0 * std::f64::consts::PI * 440.0 / f64::from(rate);
    (0..(f64::from(rate) * seconds) as usize).map(|i| (0.5 * (i as f64 * step).sin()) as f32).collect()
}

fn level(pcm: &[i16]) -> f64 {
    (pcm.iter().map(|s| (f64::from(*s) / 32768.0).powi(2)).sum::<f64>() / pcm.len().max(1) as f64).sqrt()
}

fn expected(frames: usize, rate: u32) -> usize {
    frames * 16_000 / rate as usize
}

#[test]
fn stop_delivers_every_sample_before_end_at_all_rates() {
    for rate in [8_000, 16_000, 24_000, 44_100, 48_000, 96_000, 192_000] {
        let mut rig = Rig::new([Ok(rate)]);
        let info = rig.start(false).unwrap();
        assert_eq!((info.device_sample_rate, info.uid.as_str()), (rate, "{mic}"));
        let audio = tone(rate, 1.37);
        let sink = rig.sink();
        audio.chunks(rate as usize / 100).for_each(|block| sink.audio(block, 1));

        let stats = rig.registry.stop(info.session_id).unwrap();
        let pcm = rig.page.pcm();
        assert_eq!(pcm.len(), expected(audio.len(), rate), "{rate} Hz");
        assert_eq!(stats.output_samples, pcm.len() as u64);
        assert_eq!((stats.input_frames, stats.dropped_callbacks), (audio.len() as u64, 0));
        assert!(stats.first_callback_ms.is_some());
        assert!(level(&pcm[..160]) > 0.1 && level(&pcm[pcm.len() - 160..]) > 0.1, "{rate} Hz lost an edge");
        assert_eq!(rig.page.all().last(), Some(&Msg::Json(serde_json::json!({ "type": "end" }))));
        assert_eq!(rig.live(), 0);
        assert!(rig.registry.stop(info.session_id).is_none());
    }
}

#[test]
fn direct_mode_sends_levels_and_never_audio_to_the_page() {
    let mut rig = Rig::new([Ok(48_000)]);
    let info = rig.start(true).unwrap();
    let audio = tone(48_000, 1.005);
    let sink = rig.sink();
    audio.chunks(480).for_each(|block| sink.audio(block, 1));

    let stats = rig.registry.stop(info.session_id).unwrap();
    assert!(rig.page.pcm().is_empty());
    let fed = rig.fed();
    assert_eq!(fed.len(), expected(audio.len(), 48_000));
    assert_eq!(stats.output_samples, fed.len() as u64);
    let levels = rig.page.json("level");
    assert_eq!(levels.iter().map(|l| l["samples"].as_u64().unwrap()).sum::<u64>(), stats.output_samples);
    let mut at = 0;
    for message in &levels {
        let samples = message["samples"].as_u64().unwrap() as usize;
        assert!((message["rms"].as_f64().unwrap() - level(&fed[at..at + samples])).abs() < 1e-9);
        assert_eq!(message["finishedSpeaking"], false);
        at += samples;
    }
}

#[test]
fn channels_and_sample_formats_become_mono() {
    let mut rig = Rig::new([Ok(16_000)]);
    let info = rig.start(false).unwrap();
    let sink = rig.sink();
    sink.audio(&[1.0f32, 0.0, 0.5, 0.5], 2);
    sink.audio(&[16_384i16, 16_384, 0, 0], 4);
    sink.audio(&[128u8, 192], 1);
    sink.audio(&[f32::NAN, 2.0], 1);
    rig.registry.stop(info.session_id).unwrap();
    assert_eq!(rig.page.pcm(), [16_383, 16_383, 8_191, 0, 16_383, 0, 32_767]);
}

#[test]
fn a_closed_streaming_session_releases_the_microphone_and_stop_still_returns() {
    let mut rig = Rig::new([Ok(16_000)]);
    let info = rig.start(true).unwrap();
    rig.accepts.store(2, Ordering::SeqCst);
    let sink = rig.sink();
    sink.audio(&tone(16_000, 0.3), 1);

    eventually("microphone released", || rig.live() == 0);
    eventually("page told", || rig.page.lost() == ["stream_closed"]);
    let stats = rig.registry.stop(info.session_id).unwrap();
    assert_eq!(stats.output_samples, 960, "only what the session accepted");
    assert_eq!((rig.fed().len(), rig.page.json("level").len()), (960, 2));
    assert_eq!(rig.mic.opens.load(Ordering::SeqCst), 1);
}

#[test]
fn a_session_that_closes_during_stop_does_not_block_it() {
    let mut rig = Rig::new([Ok(16_000)]);
    let info = rig.start(true).unwrap();
    rig.accepts.store(0, Ordering::SeqCst);
    // Less than a block: only the drain at stop offers it to the session.
    rig.sink().audio(&tone(16_000, 0.01), 1);
    let stats = rig.registry.stop(info.session_id).unwrap();
    assert_eq!((stats.output_samples, stats.errors.len()), (0, 1));
    assert_eq!(rig.live(), 0);
}

#[test]
fn an_unplugged_microphone_keeps_what_was_said_and_is_not_replaced() {
    let mut rig = Rig::new([Ok(48_000), Ok(48_000)]);
    let info = rig.start(false).unwrap();
    let audio = tone(48_000, 0.505);
    let sink = rig.sink();
    sink.audio(&audio, 1);
    rig.mic.unplugged.store(true, Ordering::SeqCst);
    sink.fault(Fault::Ended, "device gone".into());

    eventually("page told", || rig.page.lost() == ["disconnected"]);
    assert_eq!(rig.live(), 0);
    let before_lost: usize = rig.page.pcm().len();
    assert_eq!(before_lost, expected(audio.len(), 48_000));
    let stats = rig.registry.stop(info.session_id).unwrap();
    assert_eq!((stats.output_samples, rig.mic.opens.load(Ordering::SeqCst)), (before_lost as u64, 1));
    assert_eq!(stats.errors, ["microphone lost: disconnected"]);
    assert_eq!(stats.warnings, ["device gone"]);
}

#[test]
fn an_unplug_that_windows_does_not_report_is_noticed_early() {
    let mut rig = Rig::new([Ok(16_000)]);
    rig.timing.probe = Duration::from_millis(20);
    rig.start(false).unwrap();
    rig.mic.unplugged.store(true, Ordering::SeqCst);
    rig.sink().audio(&tone(16_000, 0.03), 1);
    eventually("page told", || rig.page.lost() == ["disconnected"]);
}

#[test]
fn an_ended_stream_is_not_reopened_even_if_the_endpoint_is_still_there() {
    let mut rig = Rig::new([Ok(48_000), Ok(16_000)]);
    let info = rig.start(true).unwrap();
    let sink = rig.sink();
    sink.audio(&tone(48_000, 0.255), 1);
    sink.fault(Fault::Ended, "format changed".into());

    eventually("page told", || rig.page.lost() == ["disconnected"]);
    let stats = rig.registry.stop(info.session_id).unwrap();
    assert_eq!((rig.mic.opens.load(Ordering::SeqCst), rig.live()), (1, 0));
    assert_eq!(stats.errors, ["microphone lost: disconnected"]);
}

#[test]
fn a_harmless_error_is_only_a_warning() {
    let mut rig = Rig::new([Ok(16_000)]);
    let info = rig.start(false).unwrap();
    let sink = rig.sink();
    sink.fault(Fault::Notice, "no realtime priority".into());
    sink.audio(&tone(16_000, 0.1), 1);
    let stats = rig.registry.stop(info.session_id).unwrap();
    assert_eq!((stats.output_samples, stats.errors.len()), (1_600, 0));
    assert_eq!(stats.warnings, ["no realtime priority"]);
    assert_eq!((rig.page.json("warning").len(), rig.page.json("error").len()), (1, 0));
}

#[test]
fn a_discontinuity_on_the_first_packet_is_harmless() {
    // As an Intel microphone array does on every start: flagged at device position 480, then clean.
    let mut rig = Rig::new([Ok(48_000)]);
    let info = rig.start(true).unwrap();
    let sink = rig.sink();
    sink.fault(Fault::Gap, "overrun".into());
    eventually("warning", || rig.page.json("warning").len() == 1);
    for packet in tone(48_000, 0.5).chunks(480) {
        sink.audio(packet, 1);
    }
    let stats = rig.registry.stop(info.session_id).unwrap();
    assert_eq!((stats.errors.len(), stats.warnings.len()), (0, 1), "{:?}", stats.errors);
    assert_eq!((rig.page.json("error").len(), rig.page.lost().len()), (0, 0));
    assert_eq!(stats.output_samples, 8_000);
    assert_eq!(rig.fed().len(), 8_000);
}

#[test]
fn a_discontinuity_is_fatal_even_when_the_stream_goes_on() {
    let mut rig = Rig::new([Ok(16_000)]);
    let info = rig.start(false).unwrap();
    let sink = rig.sink();
    // One packet is enough: only the flag of the very first one means nothing.
    sink.audio(&tone(16_000, 0.01), 1);
    // More messages than the queue holds: the loss must still arrive.
    for _ in 0..40 {
        sink.fault(Fault::Notice, "noise".into());
    }
    sink.fault(Fault::Gap, "overrun".into());
    sink.audio(&tone(16_000, 0.1), 1);
    let stats = rig.registry.stop(info.session_id).unwrap();
    assert_eq!(stats.errors.len(), 1, "{:?}", stats.errors);
    assert_eq!(rig.page.json("error").len(), 1);
}

#[test]
fn a_key_released_while_the_microphone_is_gone_is_not_a_complete_recording() {
    // The stream ended and the key is released before or after the worker noticed.
    let mut rig = Rig::new([Ok(16_000)]);
    let info = rig.start(true).unwrap();
    let sink = rig.sink();
    sink.audio(&tone(16_000, 0.6), 1);
    sink.fault(Fault::Ended, "interrupted".into());
    eventually("stream closed", || rig.live() == 0);
    let stats = rig.registry.stop(info.session_id).unwrap();
    assert!(!stats.errors.is_empty());
}

#[test]
fn a_microphone_that_went_quiet_before_stop_lost_the_end() {
    let mut rig = Rig::new([Ok(16_000)]);
    rig.timing.max_silence = Duration::from_millis(30);
    let info = rig.start(true).unwrap();
    rig.sink().audio(&tone(16_000, 0.6), 1);
    thread::sleep(Duration::from_millis(100));
    let stats = rig.registry.stop(info.session_id).unwrap();
    assert_eq!(stats.errors.len(), 1, "{:?}", stats.errors);
}

#[test]
fn a_hole_between_callbacks_is_fatal_although_the_stream_goes_on() {
    let mut rig = Rig::new([Ok(16_000)]);
    rig.timing.max_silence = Duration::from_millis(100);
    let info = rig.start(true).unwrap();
    let sink = rig.sink();
    sink.audio(&tone(16_000, 0.1), 1);
    thread::sleep(Duration::from_millis(250));
    sink.audio(&tone(16_000, 0.1), 1);
    let stats = rig.registry.stop(info.session_id).unwrap();
    assert_eq!(stats.errors.len(), 1, "{:?}", stats.errors);
    assert_eq!(rig.page.json("error").len(), 1);
}

#[test]
fn a_pause_in_speech_is_not_a_stall() {
    // Speech, a pause longer than the limit, speech: the callbacks never stop, only the level drops.
    let mut rig = Rig::new([Ok(16_000)]);
    rig.timing.max_silence = Timing::default().max_silence;
    rig.timing.stall = Timing::default().stall;
    let info = rig.start(true).unwrap();
    let sink = rig.sink();
    let (speech, silence) = (tone(16_000, 0.01), [0.0f32; 160]);
    for block in 0..100 {
        sink.audio(if (10..90).contains(&block) { &silence[..] } else { &speech[..] }, 1);
        thread::sleep(Duration::from_millis(10));
    }
    let stats = rig.registry.stop(info.session_id).unwrap();
    assert_eq!((stats.errors.len(), stats.warnings.len()), (0, 0), "{:?}", stats.errors);
    assert!(rig.page.lost().is_empty());
    assert_eq!(stats.output_samples, 16_000);
}

#[test]
fn denied_access_is_never_retried() {
    let mut rig = Rig::new([Err(OpenError::Denied("blocked".into())), Ok(16_000)]);
    assert!(rig.start(false).unwrap_err().starts_with("NotAllowedError: "));
    assert_eq!(rig.mic.opens.load(Ordering::SeqCst), 1);
}

#[test]
fn a_device_that_stops_calling_back_is_reported_as_stalled() {
    let mut rig = Rig::new([Ok(16_000), Ok(16_000)]);
    rig.timing.stall = Duration::from_millis(30);
    let info = rig.start(false).unwrap();
    rig.sink().audio(&tone(16_000, 0.03), 1);
    eventually("page told", || rig.page.lost() == ["stalled"]);
    let stats = rig.registry.stop(info.session_id).unwrap();
    assert_eq!(rig.mic.opens.load(Ordering::SeqCst), 1);
    assert_eq!(stats.errors, ["microphone lost: stalled"]);
}

#[test]
fn a_page_that_acknowledges_keeps_the_microphone_and_a_dead_one_loses_it() {
    let mut rig = Rig::new([Ok(16_000)]);
    rig.timing.page_gone = Duration::from_millis(400);
    let info = rig.start(true).unwrap();
    let sink = rig.sink();
    for _ in 0..80 {
        sink.audio(&[0.1f32; 160], 1);
        rig.registry.ack(info.session_id);
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(rig.live(), 1);
    eventually("microphone released", || rig.live() == 0);
    eventually("session removed", || rig.registry.stop(info.session_id).is_none());
}

#[test]
fn a_page_reload_closes_open_and_opening_microphones() {
    let mut rig = Rig::new([Ok(16_000)]);
    let info = rig.start(false).unwrap();
    rig.registry.close_all("test");
    eventually("microphone released", || rig.live() == 0);
    assert!(rig.registry.stop(info.session_id).is_none());

    let mut rig = Rig::new([Ok(16_000)]);
    rig.backend.as_mut().unwrap().open_delay = Duration::from_millis(300);
    let (registry, mic) = (rig.registry, rig.mic.clone());
    let reload = thread::spawn(move || {
        eventually("session registered", || registry.with(|sessions| !sessions.is_empty()));
        registry.close_all("test");
    });
    assert!(rig.start(false).is_err());
    reload.join().unwrap();
    eventually("microphone released", || mic.opens.load(Ordering::SeqCst) == 1 && mic.live.load(Ordering::SeqCst) == 0);
}

#[test]
fn a_microphone_that_opens_too_late_is_closed_again() {
    let mut rig = Rig::new([Ok(16_000)]);
    rig.timing.open = Duration::from_millis(20);
    rig.backend.as_mut().unwrap().open_delay = Duration::from_millis(200);
    assert!(rig.start(false).unwrap_err().contains("in time"));
    eventually("microphone released", || rig.mic.opens.load(Ordering::SeqCst) == 1 && rig.live() == 0);
}

#[test]
fn a_full_queue_drops_and_counts_instead_of_waiting() {
    let ring = Ring::new(8);
    assert!(ring.push(6, (0..6).map(|i| i as f32)));
    assert!(!ring.push(3, [9.0; 3].into_iter()));
    let mut out = Vec::new();
    ring.pop_all(&mut out);
    assert!(ring.push(5, (6..11).map(|i| i as f32)), "wraps around");
    ring.pop_all(&mut out);
    assert_eq!(out, (0..11).map(|i| i as f32).collect::<Vec<_>>());

    // The worker is stuck in the streaming session: the callback must still return.
    let mut rig = Rig::new([Ok(16_000)]);
    let (release, blocked) = mpsc::channel::<()>();
    let feed: Feed = Box::new(move |_| {
        let _ = blocked.recv();
        Ok(true)
    });
    let backend = rig.backend.take().unwrap();
    let info = rig.registry.start(backend, rig.page.channel(), Some(feed), rig.timing.clone()).unwrap();
    let sink = rig.sink();
    sink.audio(&[0.0f32; 480], 1);
    eventually("worker busy", || sink.ring.read.load(Ordering::SeqCst) == 480);
    sink.audio(&vec![0.0f32; RING_SAMPLES], 1);
    sink.audio(&[0.0f32; 480], 1);
    drop(release);
    let stats = rig.registry.stop(info.session_id).unwrap();
    assert_eq!((stats.callbacks, stats.dropped_callbacks), (3, 1));
    assert_eq!(stats.errors.len(), 1, "dropped audio is fatal: {:?}", stats.errors);
    assert_eq!(stats.output_samples, 480 + RING_SAMPLES as u64);
}

/// `finishedSpeaking` after every block, for the same samples cut into blocks of `size`.
fn quiet_marks(audio: &[i16], size: usize) -> Vec<(usize, bool)> {
    let mut quiet = TrailingQuiet::default();
    let mut at = 0;
    audio
        .chunks(size)
        .map(|block| {
            quiet.push(block);
            at += block.len();
            (at, quiet.finished_speaking())
        })
        .collect()
}

#[test]
fn quiet_windows_carry_over_between_blocks() {
    let speech = [5_000i16; 3_200];
    // 180 ms of silence is not enough, 200 ms is, wherever the blocks were cut.
    let clip = |silent: usize| [&speech[..], &vec![0; silent][..]].concat();
    for size in [1, 128, 320, 480, 7_000] {
        assert!(!quiet_marks(&clip(2_880), size).last().unwrap().1, "blocks of {size}");
        assert!(!quiet_marks(&clip(3_199), size).last().unwrap().1, "blocks of {size}");
        assert!(quiet_marks(&clip(3_200), size).last().unwrap().1, "blocks of {size}");
    }
    assert!(!quiet_marks(&[0; 16_000], 480).last().unwrap().1, "nobody spoke");
}

#[test]
fn quiet_on_real_speech_matches_the_page() {
    // The bundled sample clip and the pauses `trailingQuiet.test.ts` expects in it (ms).
    let wav = include_bytes!("../../../resources/test_en.wav");
    let data = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
    let audio: Vec<i16> = wav[data..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    let pauses = [(2_480, 3_500), (5_980, 6_400), (8_160, 8_620), (10_080, 10_840)];
    let marks = quiet_marks(&audio, 480);
    let quiet: Vec<usize> = marks.iter().filter(|(_, quiet)| *quiet).map(|(at, _)| at / 16).collect();
    assert!(quiet.len() > 15, "{}", quiet.len());
    for at in quiet {
        // Up to 10 ms of the block may still be in an unfinished window.
        assert!(pauses.iter().any(|(from, to)| at >= from + 200 && at <= to + 10), "{at} ms");
    }
    // At every point where both block sizes end, they agree.
    let by_window: BTreeMap<usize, bool> = quiet_marks(&audio, 320).into_iter().collect();
    for (at, quiet) in marks.iter().filter(|(at, _)| at % 960 == 0) {
        assert_eq!(by_window[at], *quiet, "{} ms", at / 16);
    }
}

// Integrated: the engine, `feed_native` and the local session's input queue together. Only the
// microphone (synthetic) and the recognizer (absent) are not the real thing.
use crate::models::local_stream::{feed_native, test_session};

/// The same closure `native_capture_start` builds for `streamSessionId`.
fn start_into(rig: &mut Rig, session_id: u64) -> NativeCaptureInfo {
    let feed: Feed = Box::new(move |pcm| feed_native(session_id, pcm));
    let backend = rig.backend.take().unwrap();
    rig.registry.start(backend, rig.page.channel(), Some(feed), rig.timing.clone()).unwrap()
}

#[test]
fn captured_audio_and_its_tail_reach_the_local_session_before_stop_returns() {
    let _turn = test_session::turn();
    let session = test_session::TestSession::open();
    let mut rig = Rig::new([Ok(48_000)]);
    let info = start_into(&mut rig, session.id);
    let audio = tone(48_000, 1.005);
    let sink = rig.sink();
    audio.chunks(480).for_each(|block| sink.audio(block, 1));

    let stats = rig.registry.stop(info.session_id).unwrap();
    let samples = session.samples();
    assert_eq!((samples.len(), stats.output_samples), (expected(audio.len(), 48_000), samples.len() as u64));
    let tail: Vec<i16> = samples[samples.len() - 160..].iter().map(|s| (s * 32_768.0) as i16).collect();
    assert!(level(&tail) > 0.1, "the end was cut");
    assert!(stats.errors.is_empty());
    assert!(rig.page.pcm().is_empty());
    // The shape `nativeCapture.ts` reads.
    let first = &rig.page.json("level")[0];
    let mut keys: Vec<&str> = first.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["finishedSpeaking", "rms", "samples", "type"]);
    let stats = serde_json::to_value(&stats).unwrap();
    for key in ["outputSamples", "droppedCallbacks", "errors", "warnings"] {
        assert!(stats.get(key).is_some(), "{key}");
    }
}

#[test]
fn a_replaced_local_session_gets_nothing_and_the_old_capture_fails() {
    let _turn = test_session::turn();
    let old = test_session::TestSession::open();
    let mut rig = Rig::new([Ok(16_000)]);
    let info = start_into(&mut rig, old.id);
    let sink = rig.sink();
    sink.audio(&tone(16_000, 0.03), 1);
    eventually("first block", || old.samples().len() == 480);

    let new = test_session::TestSession::open();
    sink.audio(&tone(16_000, 0.03), 1);
    eventually("page told", || rig.page.lost() == ["stream_closed"]);
    let stats = rig.registry.stop(info.session_id).unwrap();
    assert_eq!((old.samples().len(), new.samples().len()), (480, 0));
    assert!(!stats.errors.is_empty());
}

#[test]
fn recorder_needs_no_ack_and_survives_page_reload() {
    let mut rig = Rig::new([Ok(16000)]);
    rig.registry = &super::super::wasapi::RECORDER;
    rig.timing.page_gone = Duration::from_millis(10);
    let info = rig.registry.start_recorder(
        rig.backend.take().unwrap(), Box::new(|_| {}), Box::new(|_| Ok(true)), rig.timing.clone(),
    ).unwrap();
    let sink = rig.sink();
    sink.audio(&[0.1f32; 1600], 1);
    eventually("first block", || sink.shared.stats().output_samples > 0);
    super::super::close_all_for_page_reload();
    thread::sleep(Duration::from_millis(60));
    assert_eq!(rig.live(), 1);
    assert!(rig.registry.stop(info.session_id).unwrap().errors.is_empty());
    assert_eq!(rig.live(), 0);
}
