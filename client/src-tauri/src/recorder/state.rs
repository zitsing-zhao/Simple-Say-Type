//! Single-writer reducer. All times are milliseconds from the owner's monotonic clock.
use super::overlay_api::{Listening, RunId, Tone, View};

pub const LOST: &str = "Recording interrupted. Nothing was inserted. Please say it again.";
pub const UNCONFIRMED: &str =
    "Check whether the text was inserted. Press Ctrl + C to copy, or Esc to dismiss.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Down { edit: bool, vk: u32, chord: bool },
    Up { edit: bool, vk: u32, held_ms: i64 },
    Interrupted(i64),
    PttDown,
    PttUp,
    Escape(RunId),
    Copy(RunId),
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Opening,
    Waiting,
    Listening,
    Draining,
    Processing,
    Checking,
    Inserting,
    Card,
}

pub enum Event {
    Key(Key),
    Report(RunId, Report),
    Timer,
    Shutdown,
}

pub enum Report {
    Options {
        tap: bool,
        captions: bool,
        duration: bool,
        sound: bool,
    },
    Opened(String),
    Level {
        samples: usize,
        rms: f32,
        quiet: bool,
    },
    Muted,
    Caption(String),
    Lost,
    Failed(&'static str),
    Drained(u64),
    Polishing,
    Final(String),
    Checked,
    Held(&'static str, Option<String>),
    Inserted,
    Copy,
    Allow,
    Close,
    OverlayFailed,
    CardDone(bool),
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Begin(bool),
    Open,
    End,
    Stop(bool, bool),
    Insert,
    Show(View),
    Hide,
    Level(f32),
    Sound,
    CardKeys,
    Copy(String),
    Allow(String),
    Rescue(String),
}

#[derive(Clone, Copy)]
struct Press {
    edit: bool,
    vk: u32,
    chord: bool,
    stop: bool,
}

#[derive(Default)]
pub struct State {
    pub id: RunId,
    phase: Phase,
    pub next: Option<u64>,
    last_toggle: Option<u64>,
    pending: Option<Press>,
    ptt: bool,
    edit: bool,
    pending_stop: bool,
    tap: Option<bool>,
    early_tap: bool,
    sound: bool,
    heard: bool,
    quiet: bool,
    started: u64,
    listening: Listening,
    levels: Levels,
    text: String,
    allow: Option<String>,
    card_busy: bool,
    overlay_failed: bool,
    /// Kept across runs: the microphone is named only when it differs from the last one.
    last_mic: String,
}

#[derive(Default)]
struct Levels {
    voiced: usize,
    silent: usize,
    gap: usize,
    signal: bool,
    speech: bool,
    muted_probe: Option<usize>,
    cancel_at: Option<u64>,
}

impl Levels {
    fn push(&mut self, n: usize, rms: f32, now: u64, screen: &mut Listening) -> bool {
        let old = screen.warning.clone();
        if let Some(zero) = self.muted_probe.take() {
            if rms == 0. {
                if zero + n >= 4800 {
                    self.cancel_at = Some(now + 3000);
                    screen.warning = Some((Tone::Error, "Microphone is muted".into()));
                } else {
                    self.muted_probe = Some(zero + n);
                }
            }
        }
        self.signal |= rms > 0.;
        if rms >= 0.002 {
            self.gap = 0;
            self.voiced += n;
            if self.voiced >= 8000 {
                self.silent = 0;
                self.speech = true;
                self.cancel_at = None;
                if screen.remaining_sec.is_none() {
                    screen.warning = None;
                }
            }
        } else {
            self.silent += n;
            self.gap += n;
            if self.gap >= 4800 {
                self.voiced = 0;
            }
            if self.cancel_at.is_none() && self.silent >= if self.speech { 80000 } else { 32000 } {
                screen.warning = Some((
                    Tone::Warn,
                    if self.signal {
                        "Move closer to the mic"
                    } else {
                        "No sound detected"
                    }
                    .into(),
                ));
            }
        }
        old != screen.warning
    }
}

impl State {
    fn mode(&self) -> Option<String> {
        self.edit.then(|| "Edit selected text".into())
    }
    fn waiting(&self) -> Action {
        Action::Show(View::Waiting {
            mode: self.mode(),
            reserve_caption: self.listening.caption.is_some(),
        })
    }
    fn listening(&self) -> Action {
        Action::Show(View::Listening(self.listening.clone()))
    }
    fn finish(&mut self, msg: &str) -> Vec<Action> {
        *self = Self {
            id: self.id,
            last_toggle: self.last_toggle,
            last_mic: std::mem::take(&mut self.last_mic),
            ..Default::default()
        };
        vec![
            Action::End,
            if msg.is_empty() {
                Action::Hide
            } else {
                Action::Show(View::Toast {
                    tone: if matches!(msg, "Cancelled" | "Copied" | "No speech detected") {
                        Tone::Info
                    } else {
                        Tone::Error
                    },
                    text: msg.into(),
                })
            },
        ]
    }
    fn card(&mut self, hint: &str, allow: Option<String>, now: u64) -> Vec<Action> {
        self.phase = Phase::Card;
        self.allow = allow;
        self.next = Some(now + 10000);
        let mut actions = vec![Action::End, Action::CardKeys];
        if self.overlay_failed {
            actions.push(Action::Rescue(self.text.clone()));
        } else {
            actions.push(Action::Show(View::Card {
                hint: hint.into(),
                text: self.text.clone(),
                allow_app: self.allow.clone(),
            }));
        }
        actions
    }
    fn begin(&mut self, now: u64, press: Option<Press>) -> Vec<Action> {
        let edit = press.is_some_and(|p| p.edit);
        *self = Self {
            id: self.id + 1,
            phase: Phase::Opening,
            edit,
            pending: press,
            ptt: press.is_none(),
            last_toggle: self.last_toggle,
            next: Some(now + 18000),
            last_mic: std::mem::take(&mut self.last_mic),
            ..Default::default()
        };
        self.listening.mode = self.mode();
        self.listening.caption = Some(String::new());
        vec![Action::End, self.waiting(), Action::Begin(edit)]
    }
    fn listen(&mut self, now: u64) -> Vec<Action> {
        self.phase = Phase::Listening;
        self.started = now;
        self.next = Some(now + 1000);
        let mut a = vec![self.listening()];
        if self.sound {
            a.push(Action::Sound);
        }
        a
    }
    fn stop(&mut self, now: u64) -> Vec<Action> {
        match self.phase {
            Phase::Opening => {
                self.pending_stop = true;
                vec![]
            }
            Phase::Waiting | Phase::Listening => {
                self.phase = Phase::Draining;
                self.next = Some(now + 7000);
                vec![
                    Action::Stop(!self.quiet, self.ptt),
                    Action::Show(View::Thinking {
                        label: "Finishing…".into(),
                        ai: false,
                        mode: self.mode(),
                    }),
                ]
            }
            _ => vec![],
        }
    }
    fn key(&mut self, k: Key, now: u64) -> Vec<Action> {
        use Phase::*;
        let idle = matches!(self.phase, Idle | Card);
        let recording = matches!(self.phase, Opening | Waiting | Listening);
        let cooldown = self
            .last_toggle
            .is_some_and(|t| now.saturating_sub(t) < 500);
        match k {
            Key::Escape(id) if id == self.id && !matches!(self.phase, Idle | Inserting) => {
                return self.finish(if idle { "" } else { "Cancelled" })
            }
            Key::Copy(id) if id == self.id => return self.report(Report::Copy, now),
            Key::PttDown if idle && !cooldown => return self.begin(now, None),
            Key::PttUp if self.ptt => return self.stop(now),
            Key::Down { edit, vk, chord } if !cooldown => {
                let press = Press {
                    edit,
                    vk,
                    chord,
                    stop: recording,
                };
                if chord && recording {
                    self.pending = Some(press);
                } else if idle || recording {
                    self.last_toggle = Some(now);
                    if idle {
                        return self.begin(now, Some(press));
                    }
                    self.pending = None;
                    return self.stop(now);
                }
            }
            Key::Up { edit, vk, held_ms } if recording => {
                let Some(p) = self.pending else { return vec![] };
                if p.edit != edit || (!p.chord && p.vk != vk) {
                    return vec![];
                }
                self.pending = None;
                if p.stop {
                    self.last_toggle = Some(now);
                }
                if p.stop || held_ms >= 300 {
                    return self.stop(now);
                }
                self.early_tap = true;
                if self.tap == Some(false) {
                    return self.finish("");
                }
            }
            Key::Interrupted(ms) if recording => {
                if let Some(p) = self.pending.filter(|p| p.chord) {
                    if p.stop {
                        self.pending = None;
                    } else if ms <= 1000 {
                        // Right Alt + Space: the press that follows starts the other action.
                        self.last_toggle = None;
                        return self.finish("");
                    }
                }
            }
            _ => {}
        }
        vec![]
    }
    fn report(&mut self, r: Report, now: u64) -> Vec<Action> {
        use Phase::*;
        use Report::*;
        match (self.phase, r) {
            (Idle, _) => {}
            (Card, Copy) if !self.card_busy => {
                self.card_busy = true;
                return vec![Action::Copy(self.text.clone())];
            }
            (Card, Allow) if !self.card_busy => {
                if let Some(p) = self.allow.clone() {
                    self.card_busy = true;
                    return vec![Action::Allow(p)];
                }
            }
            (Card, Close) => return self.finish(""),
            (Card, CardDone(ok)) => {
                self.card_busy = false;
                if ok {
                    return self.finish("");
                }
                return vec![Action::Show(View::Card {
                    hint: "Could not complete the action. Please try again.".into(),
                    text: self.text.clone(),
                    allow_app: self.allow.clone(),
                })];
            }
            (_, OverlayFailed) if !self.overlay_failed => {
                self.overlay_failed = true;
                if self.phase == Card {
                    return vec![Action::Rescue(self.text.clone())];
                }
            }
            (Card, _) => {}
            (_, Failed(reason)) => {
                return if self.text.is_empty() {
                    self.finish(reason)
                } else {
                    self.card(UNCONFIRMED, None, now)
                }
            }
            (Opening | Waiting | Listening | Draining, Lost) => return self.finish(LOST),
            (
                Opening,
                Options {
                    tap,
                    captions,
                    duration,
                    sound,
                },
            ) => {
                self.tap = Some(tap);
                if self.early_tap && !tap {
                    return self.finish("");
                }
                self.listening.show_duration = duration;
                self.sound = sound;
                if !captions {
                    self.listening.caption = None;
                    return vec![self.waiting(), Action::Open];
                }
                return vec![Action::Open];
            }
            (Opening, Opened(mic)) => {
                if mic != self.last_mic {
                    self.listening.mic_hint = Some(mic.clone());
                    self.last_mic = mic;
                }
                self.phase = Waiting;
                self.next = Some(now + 1500);
                if self.pending_stop {
                    return self.stop(now);
                }
                if self.heard {
                    return self.listen(now);
                }
            }
            (
                Opening | Waiting | Listening,
                Level {
                    samples,
                    rms,
                    quiet,
                },
            ) => {
                self.heard = true;
                self.quiet = quiet;
                let changed = self.levels.push(samples, rms, now, &mut self.listening);
                if let Some(t) = self.levels.cancel_at {
                    self.next = self.next.map(|next| next.min(t));
                }
                if self.phase != Opening {
                    let mut a = if self.phase == Waiting {
                        self.listen(now)
                    } else if changed {
                        vec![self.listening()]
                    } else {
                        vec![]
                    };
                    a.push(Action::Level(rms));
                    return a;
                }
            }
            (Opening | Waiting | Listening, Muted) if !self.levels.speech => {
                self.levels.muted_probe = Some(0)
            }
            (Opening | Waiting | Listening, Caption(s)) if self.listening.caption.is_some() => {
                self.listening.caption = Some(s);
                if self.phase == Listening {
                    return vec![self.listening()];
                }
            }
            (Draining, Drained(samples)) => {
                if samples < 8000 {
                    return self.finish("");
                }
                self.phase = Processing;
                let sec = samples.div_ceil(16000);
                let limit = (15000 + 500 * sec)
                    .clamp(30000, 45000)
                    .max(15000 + 400 * sec)
                    .min(180000);
                self.next = Some(now + limit);
            }
            (Processing, Polishing) => {
                self.next = Some(now + if self.edit { 46000 } else { 3000 });
                return vec![Action::Show(View::Thinking {
                    label: if self.edit {
                        "Editing…"
                    } else {
                        "Polishing…"
                    }
                    .into(),
                    ai: true,
                    mode: self.mode(),
                })];
            }
            (Processing, Final(text)) => {
                if text.trim().is_empty() {
                    return self.finish("No speech detected");
                }
                self.text = text;
                self.phase = Checking;
                self.next = Some(now + 5000);
            }
            (Checking, Checked) => {
                self.phase = Inserting;
                self.next = Some(now + 15000);
                return vec![Action::Insert];
            }
            (Checking | Inserting, Held(hint, allow)) => return self.card(hint, allow, now),
            (Inserting, Inserted) => return self.finish(""),
            _ => {}
        }
        vec![]
    }
}

pub fn step(s: &mut State, event: Event, now: u64) -> Vec<Action> {
    match event {
        Event::Shutdown => s.finish(""),
        Event::Key(k) => s.key(k, now),
        Event::Report(id, r) if id == s.id => s.report(r, now),
        Event::Timer if s.next.is_some_and(|t| now >= t) => match s.phase {
            Phase::Waiting => s.listen(now),
            Phase::Listening => {
                if s.levels.cancel_at.is_some_and(|t| now >= t) {
                    return s.finish("Microphone is muted");
                }
                let sec = (now - s.started) / 1000;
                if sec >= 300 {
                    return s.stop(now);
                }
                if sec >= 3 {
                    s.listening.mic_hint = None;
                }
                s.listening.elapsed_sec = sec as u32;
                s.listening.remaining_sec = (sec >= 240).then_some((300 - sec) as u32);
                if sec >= 240 {
                    s.listening.warning = Some((Tone::Warn, "Max 5 min".into()));
                }
                let next = s.started + (sec + 1) * 1000;
                s.next = Some(next.min(s.levels.cancel_at.unwrap_or(next)));
                vec![s.listening()]
            }
            Phase::Card => {
                s.next = Some(now + 10000);
                vec![Action::CardKeys]
            }
            Phase::Checking | Phase::Inserting => s.card(UNCONFIRMED, None, now),
            _ => s.finish("Recording timed out. Please try again."),
        },
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::super::overlay_api::Overlay;
    use super::*;
    use std::{sync::Mutex, time::Duration};

    const DOWN: Key = Key::Down {
        edit: false,
        vk: 0xa3,
        chord: true,
    };
    fn up(ms: i64) -> Key {
        Key::Up {
            edit: false,
            vk: 0xa3,
            held_ms: ms,
        }
    }
    fn options(tap: bool) -> Report {
        Report::Options {
            tap,
            captions: true,
            duration: true,
            sound: true,
        }
    }
    fn pcm() -> Report {
        Report::Level {
            samples: 480,
            rms: 0.1,
            quiet: false,
        }
    }
    fn report(s: &mut State, r: Report) -> Vec<Action> {
        step(s, Event::Report(s.id, r), 1000)
    }
    fn start() -> State {
        let mut s = State::default();
        step(&mut s, Event::Key(DOWN), 0);
        s
    }
    #[test]
    fn tap_hold_interrupt_and_second_press_during_open() {
        let mut s = start();
        step(&mut s, Event::Key(up(299)), 299);
        report(&mut s, options(false));
        assert_eq!(s.phase, Phase::Idle);
        let mut s = start();
        step(&mut s, Event::Key(up(300)), 300);
        assert!(report(&mut s, Report::Opened("mic".into())).contains(&Action::Stop(true, false)));
        assert!(report(&mut s, Report::Drained(7999)).contains(&Action::End));
        let mut s = start();
        step(&mut s, Event::Key(Key::Interrupted(1000)), 1000);
        assert_eq!(s.phase, Phase::Idle);
        let mut s = start();
        step(&mut s, Event::Key(up(90)), 90);
        step(&mut s, Event::Key(DOWN), 499);
        step(&mut s, Event::Key(up(100)), 599);
        assert!(!s.pending_stop);
        step(&mut s, Event::Key(DOWN), 600);
        step(&mut s, Event::Key(Key::Interrupted(20)), 620);
        step(&mut s, Event::Key(up(60)), 660);
        assert!(!s.pending_stop);
        step(
            &mut s,
            Event::Key(Key::Down {
                edit: true,
                vk: 0x5b,
                chord: true,
            }),
            700,
        );
        assert!(!s.pending_stop);
        step(
            &mut s,
            Event::Key(Key::Up {
                edit: true,
                vk: 0xa2,
                held_ms: 100,
            }),
            800,
        );
        assert!(s.pending_stop);
    }

    #[test]
    fn right_alt_dictates_and_with_space_edits() {
        let alt = |ms| match ms {
            None => Key::Down { edit: false, vk: 0xa5, chord: true },
            Some(held_ms) => Key::Up { edit: false, vk: 0xa5, held_ms },
        };
        let space = |ms| match ms {
            None => Key::Down { edit: true, vk: 0x20, chord: false },
            Some(held_ms) => Key::Up { edit: true, vk: 0x20, held_ms },
        };
        // Held: the dictation gives way to an edit, which ends with the release.
        for alt_first in [false, true] {
            let mut s = State::default();
            let key = |s: &mut State, k, now| step(s, Event::Key(k), now);
            assert!(key(&mut s, alt(None), 0).contains(&Action::Begin(false)));
            assert!(key(&mut s, Key::Interrupted(60), 60).contains(&Action::End));
            assert!(key(&mut s, space(None), 60).contains(&Action::Begin(true)));
            if alt_first {
                key(&mut s, alt(Some(1500)), 1500);
                assert!(!s.pending_stop, "the edit does not belong to Alt");
            }
            key(&mut s, space(Some(1440)), 1500);
            assert!(s.pending_stop && s.edit);
        }
        // Tapped: the second tap stops the edit once and starts nothing.
        let mut s = State::default();
        for (k, now) in [
            (alt(None), 0),
            (Key::Interrupted(60), 60),
            (space(None), 60),
            (space(Some(80)), 140),
            (alt(Some(150)), 150),
        ] {
            step(&mut s, Event::Key(k), now);
        }
        assert!(s.edit && !s.pending_stop);
        report(&mut s, options(true));
        report(&mut s, Report::Opened("mic".into()));
        step(&mut s, Event::Key(alt(None)), 3000);
        step(&mut s, Event::Key(Key::Interrupted(60)), 3060);
        let stop = step(&mut s, Event::Key(space(None)), 3060);
        assert!(stop.iter().any(|a| matches!(a, Action::Stop(..))));
        for k in [space(Some(80)), alt(Some(150))] {
            assert!(step(&mut s, Event::Key(k), 3150).is_empty());
        }
        // Right Alt alone still dictates.
        let mut s = State::default();
        step(&mut s, Event::Key(alt(None)), 0);
        step(&mut s, Event::Key(alt(Some(900))), 900);
        assert!(s.pending_stop && !s.edit);
    }

    #[test]
    fn esc_until_commit_stale_worker_and_one_permit() {
        for before in 0..=7 {
            let mut s = start();
            for event in [
                Event::Report(1, Report::Opened(String::new())),
                Event::Report(1, pcm()),
                Event::Key(up(600)),
                Event::Report(1, Report::Drained(8000)),
                Event::Report(1, Report::Polishing),
                Event::Report(1, Report::Final("result".into())),
                Event::Report(1, Report::Checked),
            ]
            .into_iter()
            .take(before)
            {
                let actions = step(&mut s, event, 1000);
                assert_eq!(
                    actions.contains(&Action::Insert),
                    s.phase == Phase::Inserting
                );
            }
            step(&mut s, Event::Key(Key::Escape(1)), 1100);
            if before == 7 {
                assert_eq!(s.phase, Phase::Inserting);
                assert!(report(&mut s, Report::Checked).is_empty());
                report(&mut s, Report::Inserted);
            }
            assert_eq!(s.phase, Phase::Idle);
            assert_eq!(s.next, None);
            step(&mut s, Event::Key(DOWN), 1300);
            for late in [
                Report::Lost,
                Report::Checked,
                Report::Opened(String::new()),
                Report::Inserted,
            ] {
                assert!(step(&mut s, Event::Report(1, late), 1400).is_empty());
            }
            assert_eq!(s.phase, Phase::Opening);
        }
    }

    #[test]
    fn failed_edit_and_unconfirmed_paste_keep_only_the_current_card() {
        let mut s = State {
            phase: Phase::Processing,
            id: 5,
            ..Default::default()
        };
        report(&mut s, Report::Final("spoken".into()));
        let card = report(&mut s, Report::Held("selection changed", None));
        assert!(card.contains(&Action::End));
        assert!(report(&mut s, Report::Checked).is_empty());
        assert!(report(&mut s, Report::Allow).is_empty());
        assert_eq!(
            report(&mut s, Report::Copy),
            vec![Action::Copy("spoken".into())]
        );
        assert!(report(&mut s, Report::Copy).is_empty());
        report(&mut s, Report::CardDone(true));
        assert_eq!(s.next, None);

        s.phase = Phase::Inserting;
        s.text = "result".into();
        report(&mut s, Report::Held("unconfirmed", Some("editor".into())));
        assert_eq!(
            report(&mut s, Report::Allow),
            vec![Action::Allow("editor".into())]
        );
        step(&mut s, Event::Key(DOWN), 2000);
        assert!(step(&mut s, Event::Report(5, Report::CardDone(true)), 2100).is_empty());
        assert_eq!(s.phase, Phase::Opening);
    }

    #[test]
    fn a_microphone_is_named_only_when_it_changes() {
        let mut s = State::default();
        for (now, name, shown) in [(0, "A", true), (2000, "A", false), (4000, "B", true)] {
            step(&mut s, Event::Key(DOWN), now);
            report(&mut s, Report::Opened(name.into()));
            assert_eq!(s.listening.mic_hint.is_some(), shown);
            let id = s.id;
            step(&mut s, Event::Key(Key::Escape(id)), now + 100);
        }
    }

    #[derive(Default)]
    struct FakeOverlay(Mutex<Vec<View>>);
    impl Overlay for FakeOverlay {
        fn show(&self, _: RunId, v: View, _: Option<Duration>) {
            self.0.lock().unwrap().push(v);
        }
        fn level(&self, _: f32) {}
        fn hide(&self, _: RunId) {}
    }
    #[test]
    fn listening_clock_begins_at_pcm_or_timeout_and_loss_wins_during_drain() {
        let overlay = FakeOverlay::default();
        for first_pcm in [true, false] {
            let mut s = start();
            report(&mut s, options(true));
            report(&mut s, Report::Opened("mic".into()));
            let ready = if first_pcm {
                report(&mut s, pcm())
            } else {
                step(&mut s, Event::Timer, 2500)
            };
            assert!(ready.contains(&Action::Sound));
            assert!(!report(&mut s, pcm()).contains(&Action::Sound));
            let started = s.started;
            step(&mut s, Event::Timer, started + 240000);
            assert_eq!(s.listening.remaining_sec, Some(60));
            step(&mut s, Event::Timer, started + 300000);
            assert_eq!(s.phase, Phase::Draining);
            for action in report(&mut s, Report::Lost) {
                if let Action::Show(v) = action {
                    super::super::show(&overlay, s.id, v);
                }
            }
            assert_eq!(s.phase, Phase::Idle);
            assert!(report(&mut s, Report::Drained(10000)).is_empty());
        }
        let views = overlay.0.lock().unwrap();
        assert_eq!(views.len(), 2);
        assert!(views
            .iter()
            .all(|v| matches!(v,View::Toast{tone:Tone::Error,text} if text==LOST)));
    }
}
