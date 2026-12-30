//! The only interface between the recorder and the native overlay. Neither side knows the other's
//! internals. Changes go through the supervisor.
#![allow(dead_code)] // Wave 4 modules land separately; remove when both sides are connected.

use std::time::Duration;

/// One recording. Never reused while the process runs; 0 means "no recording".
pub type RunId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Listening {
    /// Label above the pill, for example "Edit selected text". Stays for the whole run.
    pub mode: Option<String>,
    /// Which microphone is in use. The recorder clears it after 3 s.
    pub mic_hint: Option<String>,
    /// `Some("")` reserves the caption area before the first words arrive.
    pub caption: Option<String>,
    pub elapsed_sec: u32,
    /// Seconds left when the time limit is near. Replaces the elapsed time.
    pub remaining_sec: Option<u32>,
    pub show_duration: bool,
    pub warning: Option<(Tone, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum View {
    /// The key was accepted; the microphone is not delivering audio yet.
    Waiting { mode: Option<String>, reserve_caption: bool },
    Listening(Listening),
    /// `label` is shown as is ("Finishing…", "Polishing…", "Editing…").
    Thinking { label: String, ai: bool, mode: Option<String> },
    Toast { tone: Tone, text: String },
    /// Text that was not, or maybe not, inserted. Has Copy and Close buttons, and the
    /// "Inserted, don't show again" button when `allow_app` names the target program.
    Card { hint: String, text: String, allow_app: Option<String> },
}

/// Implemented by the native overlay. Callable from any thread; never blocks on drawing, never
/// takes the focus, never panics into the caller.
pub trait Overlay: Send + Sync {
    /// Replaces whatever is shown. `hide_after` hides this view unless another one replaced it.
    fn show(&self, run: RunId, view: View, hide_after: Option<Duration>);
    /// Loudness of one 30 ms block (RMS, 0..1). Redraws are coalesced to at most 30 per second.
    fn level(&self, rms: f32);
    /// Hides if `run` is still the one on screen.
    fn hide(&self, run: RunId);
}

/// What the overlay reports back. The recorder decides what it means and does the clipboard work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayEvent {
    Copy { run: RunId },
    Close { run: RunId },
    AllowDirectInsert { run: RunId },
    /// Nothing can be drawn. The recording goes on; a card must reach the user another way.
    Failed { run: RunId, message: String },
}
