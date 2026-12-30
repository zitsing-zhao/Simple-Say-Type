//! Native-only owner. Register the returned handle as Tauri managed state
//! before installing shortcuts. Classic never registers one.

pub mod ai;
pub mod cloud;
mod mic;
pub mod overlay_api;
mod session;
mod settings;
mod state;
mod target;
mod text;
mod tone;

use crate::{commands::paste, keyboard};
use overlay_api::{Overlay, OverlayEvent, RunId, Tone, View};
pub use state::Key;
use state::{step, Action, Event, Report, State};
use std::{
    sync::{mpsc, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};

pub fn eligibility(db: &crate::storage::Storage) -> Result<(), &'static str> {
    settings::eligibility(db)
}

#[derive(Clone)]
pub struct RecorderHandle {
    tx: mpsc::Sender<Event>,
    owner: Arc<Mutex<Option<thread::JoinHandle<()>>>>,
}

impl RecorderHandle {
    pub fn key(&self, key: Key) {
        let _ = self.tx.send(Event::Key(key));
    }
    pub fn overlay_event(&self, event: OverlayEvent) {
        let (id, r) = match event {
            OverlayEvent::Copy { run } => (run, Report::Copy),
            OverlayEvent::Close { run } => (run, Report::Close),
            OverlayEvent::AllowDirectInsert { run } => (run, Report::Allow),
            OverlayEvent::Failed { run, .. } => (run, Report::OverlayFailed),
        };
        let _ = self.tx.send(Event::Report(id, r));
    }
    pub fn shutdown(&self) {
        let mut join = self.owner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(owner) = join.take() {
            let _ = self.tx.send(Event::Shutdown);
            let _ = owner.join();
            session::wait_closed();
        }
    }
}

/// For non-hook global shortcut accelerators, which have no key-up callback.
pub fn dispatch_toggle(app: &AppHandle, event: &str) -> bool {
    let Some(h) = app.try_state::<RecorderHandle>() else {
        return false;
    };
    let edit = match event {
        "toggle-hands-free" => false,
        "toggle-edit" => true,
        _ => return false,
    };
    h.key(Key::Down {
        edit,
        vk: 0,
        chord: false,
    });
    true
}

pub fn start(app: AppHandle, overlay: Arc<dyn Overlay>) -> RecorderHandle {
    let (tx, rx) = mpsc::channel();
    let mut owner = Owner {
        app,
        overlay,
        tx: tx.clone(),
        worker: None,
    };
    let join = thread::Builder::new()
        .name("recorder-owner".into())
        .spawn(move || owner.run(rx))
        .expect("recorder owner");
    RecorderHandle {
        tx,
        owner: Arc::new(Mutex::new(Some(join))),
    }
}

struct Owner {
    app: AppHandle,
    overlay: Arc<dyn Overlay>,
    tx: mpsc::Sender<Event>,
    worker: Option<session::Control>,
}
fn escape(mode: &str, id: RunId) {
    let _ = keyboard::set_escape_action_mode(mode, id);
}
fn show(overlay: &dyn Overlay, id: RunId, v: View) {
    let timeout = match v {
        View::Toast { tone: Tone::Info, .. } => Some(Duration::from_millis(1500)),
        View::Toast { .. } => Some(Duration::from_secs(5)),
        _ => None,
    };
    overlay.show(id, v, timeout);
}
impl Owner {
    fn run(&mut self, rx: mpsc::Receiver<Event>) {
        let mut s = State::default();
        let clock = Instant::now();
        let now = || clock.elapsed().as_millis() as u64;
        loop {
            let event = match s.next {
                None => match rx.recv() {
                    Ok(e) => e,
                    Err(_) => break,
                },
                Some(t) if now() >= t => Event::Timer,
                Some(t) => rx
                    .recv_timeout(Duration::from_millis(t.saturating_sub(now())))
                    .unwrap_or(Event::Timer),
            };
            let quit = matches!(event, Event::Shutdown);
            let event = if !quit
                && self
                    .worker
                    .as_ref()
                    .is_some_and(|worker| !worker.lease.live())
            {
                Event::Report(s.id, Report::Failed(state::LOST))
            } else {
                event
            };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                for action in step(&mut s, event, now()) {
                    self.perform(s.id, action);
                }
            }));
            if result.is_err() {
                self.end();
                let _ = step(&mut s, Event::Shutdown, now());
                self.overlay.hide(s.id);
            }
            if quit {
                break;
            }
        }
        self.end();
    }
    fn end(&mut self) {
        self.worker.take();
        escape("off", 0);
        let _ = keyboard::set_card_hotkeys(&[], 0);
    }
    fn perform(&mut self, id: RunId, a: Action) {
        let failed = || {
            let _ = self.tx.send(Event::Report(
                id,
                Report::Failed(state::FAILED),
            ));
        };
        match a {
            Action::End => self.end(),
            Action::Begin(edit) => {
                escape("cancel_recording", id);
                self.worker = session::spawn(self.app.clone(), id, edit, self.tx.clone());
                if self.worker.is_none() {
                    failed();
                }
            }
            Action::Open => {
                if !self.send(session::Command::Open) {
                    failed();
                }
            }
            Action::Stop(tail, modifier) => {
                if !self.send(session::Command::Stop { tail, modifier }) {
                    failed();
                }
            }
            Action::Insert => {
                escape("off", 0);
                if !self.send(session::Command::Insert) {
                    failed();
                }
            }
            Action::Show(v) => show(self.overlay.as_ref(), id, v),
            Action::Hide => self.overlay.hide(id),
            Action::Level(rms) => self.overlay.level(rms),
            Action::Sound => {
                let _ = thread::Builder::new()
                    .name("ready-tone".into())
                    .spawn(tone::ready);
            }
            Action::CardKeys => {
                escape("dismiss_fallback", id);
                let _ = keyboard::set_card_hotkeys(&["copy".into()], id);
            }
            Action::Copy(text) => self.card_task(id, move |_| {
                Report::CardDone(paste::copy_text(text).is_ok())
            }),
            Action::Allow(process) => self.card_task(id, move |app| {
                Report::CardDone(
                    paste::allow_direct_insert(process, &app.state::<crate::storage::Storage>())
                        .is_ok(),
                )
            }),
            Action::Rescue(text) => self.card_task(id, move |_| {
                use windows::{
                    core::HSTRING,
                    Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_YESNO},
                };
                let msg = HSTRING::from(format!("Copy this result to the clipboard?\n\n{text}"));
                let answer =
                    unsafe { MessageBoxW(None, &msg, &HSTRING::from("Simple Say Type"), MB_YESNO) };
                if answer == IDYES {
                    Report::Copy
                } else {
                    Report::Close
                }
            }),
        }
    }
    fn send(&self, c: session::Command) -> bool {
        self.worker.as_ref().is_some_and(|w| w.tx.send(c).is_ok())
    }
    fn card_task(&self, id: RunId, f: impl FnOnce(AppHandle) -> Report + Send + 'static) {
        let app = self.app.clone();
        let tx = self.tx.clone();
        if thread::Builder::new()
            .name("recording-card".into())
            .spawn(move || {
                let report = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(app)))
                    .unwrap_or(Report::CardDone(false));
                let _ = tx.send(Event::Report(id, report));
            })
            .is_err()
        {
            let _ = self.tx.send(Event::Report(id, Report::CardDone(false)));
        }
    }
}
