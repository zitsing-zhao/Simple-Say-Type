//! Native overlay window (Direct2D/DirectWrite in software). Implements `recorder::overlay_api::Overlay`.
//! See docs/WAVE4_ARCHITECTURE.md.
#![allow(dead_code)] // The recorder and overlay land independently.

mod canvas;
mod draw;
#[cfg(test)]
mod evidence;
mod host;
mod scene;

use crate::recorder::overlay_api::{Overlay, OverlayEvent, RunId, View};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::{mpsc, Arc, OnceLock};
use std::time::Duration;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::{CreateEventW, SetEvent};

type Events = Arc<dyn Fn(OverlayEvent) + Send + Sync>;

pub fn create(events: impl Fn(OverlayEvent) + Send + Sync + 'static) -> Arc<dyn Overlay> {
    Arc::new(Proxy { events: Arc::new(events), worker: OnceLock::new() })
}

enum Command {
    Show(RunId, View, Option<Duration>),
    Level(f32),
    Hide(RunId),
    Stop,
}

struct Proxy {
    events: Events,
    worker: OnceLock<Option<Worker>>,
}

struct Worker {
    queue: mpsc::Sender<Command>,
    wake: Arc<OwnedHandle>,
}

impl Worker {
    fn start(events: Events) -> Result<Self, String> {
        let (queue, rx) = mpsc::channel();
        // Auto-reset event. A signal before the window thread starts is retained.
        let wake = unsafe {
            let event = CreateEventW(None, false, false, None).map_err(|e| e.to_string())?;
            Arc::new(OwnedHandle::from_raw_handle(event.0))
        };
        let signal = wake.clone();
        std::thread::Builder::new()
            .name("native-overlay".into())
            .spawn(move || {
                host::run(rx, HANDLE(signal.as_raw_handle()), events);
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { queue, wake })
    }

    /// False when the overlay thread has ended.
    fn post(&self, command: Command) -> bool {
        let sent = self.queue.send(command).is_ok();
        if sent {
            unsafe {
                let _ = SetEvent(HANDLE(self.wake.as_raw_handle()));
            }
        }
        sent
    }
}

impl Overlay for Proxy {
    fn show(&self, run: RunId, view: View, hide_after: Option<Duration>) {
        // Without a window every view is reported, not only the first: a result card that nobody
        // sees must reach the user another way.
        let worker = self.worker.get_or_init(|| Worker::start(self.events.clone()).ok());
        if !worker.as_ref().is_some_and(|w| w.post(Command::Show(run, view, hide_after))) {
            let message = "Overlay thread is not running".to_string();
            report(&self.events, OverlayEvent::Failed { run, message });
        }
    }

    fn level(&self, rms: f32) {
        if let Some(Some(worker)) = self.worker.get() {
            worker.post(Command::Level(rms));
        }
    }

    fn hide(&self, run: RunId) {
        if let Some(Some(worker)) = self.worker.get() {
            worker.post(Command::Hide(run));
        }
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        if let Some(Some(worker)) = self.worker.get() {
            worker.post(Command::Stop);
        }
    }
}

fn report(events: &Events, event: OverlayEvent) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| events(event)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recorder::overlay_api::Tone;

    #[test]
    fn a_dead_overlay_thread_reports_every_view() {
        let (tx, rx) = mpsc::channel();
        let events: Events = Arc::new(move |event| drop(tx.send(event)));
        let wake = unsafe {
            Arc::new(OwnedHandle::from_raw_handle(CreateEventW(None, false, false, None).unwrap().0))
        };
        let worker = Worker { queue: mpsc::channel().0, wake };
        let overlay = Proxy { events, worker: OnceLock::from(Some(worker)) };
        for run in 1..=2 {
            overlay.show(run, View::Toast { tone: Tone::Info, text: String::new() }, None);
            assert!(matches!(rx.try_recv(), Ok(OverlayEvent::Failed { run: r, .. }) if r == run));
        }
    }
}
