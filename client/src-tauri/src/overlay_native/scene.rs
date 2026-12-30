use super::{RunId, View};
use crate::recorder::overlay_api::{Listening, Tone};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{POINT, RECT, SIZE};

pub const BARS: usize = 24;
/// Nobody notices a shorter wait. After it the bar says what it waits for.
const SOON: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Copy,
    Close,
    Allow,
}

#[derive(Default)]
pub struct Buttons {
    pub hover: Option<Button>,
    pub down: Option<Button>,
}

pub struct Scene {
    pub run: RunId,
    pub view: Option<View>,
    pub deadline: Option<Instant>,
    pub bars: [f32; BARS],
    pub buttons: Buttons,
    pub changed: bool,
    /// When the microphone counts as slow, while nobody knows yet.
    slow_at: Option<Instant>,
    pub slow: bool,
}

impl Scene {
    pub fn new() -> Self {
        Self {
            run: 0,
            view: None,
            deadline: None,
            bars: [2.; BARS],
            buttons: Buttons::default(),
            changed: false,
            slow_at: None,
            slow: false,
        }
    }

    pub fn show(&mut self, run: RunId, view: View, after: Option<Duration>, now: Instant) {
        if run < self.run {
            return;
        }
        // Replace the deadline even if the new pixels are identical.
        self.deadline = after.and_then(|delay| now.checked_add(delay));
        if run == self.run && self.view.as_ref() == Some(&view) {
            return;
        }
        if run != self.run || self.view.is_none() {
            self.bars.fill(2.);
        }
        // The view changes once more while waiting, when the settings are read.
        let waiting = matches!(view, View::Waiting { .. });
        if !waiting || run != self.run || !matches!(self.view, Some(View::Waiting { .. })) {
            self.slow = false;
            self.slow_at = waiting.then(|| now + SOON);
        }
        self.buttons = Buttons::default();
        self.run = run;
        self.view = Some(view);
        self.changed = true;
    }

    pub fn hide(&mut self, run: RunId) {
        if run == self.run {
            self.view = None;
            self.deadline = None;
            self.slow_at = None;
            self.changed = false;
        }
    }

    /// When `expire` has something to do.
    pub fn next(&self) -> Option<Instant> {
        self.deadline.into_iter().chain(self.slow_at).min()
    }

    pub fn expire(&mut self, now: Instant) {
        if self.slow_at.is_some_and(|at| at <= now) {
            self.slow_at = None;
            self.slow = true;
            self.changed = true;
        }
        if self.deadline.is_some_and(|at| at <= now) {
            self.hide(self.run);
        }
    }

    pub fn level(&mut self, rms: f32) {
        let Some(View::Listening(listening)) = &self.view else { return };
        if matches!(listening.warning, Some((Tone::Error, _))) {
            return;
        }
        let next = (18. * (rms * 12.).tanh()).max(2.);
        if self.bars.iter().all(|h| *h == next) {
            return;
        }
        self.bars.rotate_left(1);
        self.bars[BARS - 1] = next;
        self.changed = true;
    }

    pub fn card(&self) -> bool {
        matches!(self.view, Some(View::Card { .. }))
    }

    pub fn animated(&self) -> bool {
        matches!(self.view, Some(View::Thinking { .. }))
    }
}

pub fn design(view: &View) -> (f32, f32) {
    match view {
        View::Card { .. } => (520., 264.),
        View::Waiting { reserve_caption: true, .. } | View::Listening(Listening { caption: Some(_), .. }) => {
            (480., 200.)
        }
        _ => (480., 64.),
    }
}

pub struct Bounds {
    pub origin: POINT,
    pub size: SIZE,
    pub scale: f32,
}

// The work-area gap depends only on monitor DPI. CSS px also scale with text size.
// On very small work areas shrink the whole layout so the buttons remain reachable.
pub fn place(work: RECT, dpi: f32, text: f32, (w, h): (f32, f32)) -> Bounds {
    let width = (work.right - work.left).max(1);
    let height = (work.bottom - work.top).max(1);
    let margin = ((8. * dpi).round() as i32).min((width.min(height) - 1) / 2);
    let usable_w = width - 2 * margin;
    let usable_h = height - 2 * margin;
    let scale = (dpi * text).min(usable_w as f32 / w).min(usable_h as f32 / h);
    let cx = ((w * scale).ceil() as i32).clamp(1, usable_w);
    let cy = ((h * scale).ceil() as i32).clamp(1, usable_h);
    let x = work.left + (width - cx) / 2;
    let y = (work.bottom - (72. * dpi).round() as i32 - cy).max(work.top + margin);
    Bounds { origin: POINT { x, y }, size: SIZE { cx, cy }, scale }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waiting() -> View {
        View::Waiting { mode: None, reserve_caption: false }
    }

    #[test]
    fn old_runs_cannot_replace_or_hide_even_after_a_hide() {
        let mut scene = Scene::new();
        let now = Instant::now();
        scene.show(2, waiting(), None, now);
        scene.show(1, waiting(), Some(Duration::ZERO), now);
        scene.hide(1);
        assert!(scene.view.is_some() && scene.deadline.is_none());
        scene.hide(2);
        scene.show(1, waiting(), None, now);
        assert!(scene.view.is_none());
    }

    #[test]
    fn identical_replacement_cancels_the_old_timeout() {
        let mut scene = Scene::new();
        let now = Instant::now();
        scene.show(1, waiting(), Some(Duration::from_secs(1)), now);
        scene.show(1, waiting(), None, now);
        scene.expire(now + Duration::from_secs(2));
        assert!(scene.view.is_some());
        scene.show(1, waiting(), Some(Duration::ZERO), now);
        scene.expire(now);
        assert!(scene.view.is_none());
    }

    #[test]
    fn a_slow_microphone_is_named_once_400_ms_after_the_key() {
        let mut scene = Scene::new();
        let now = Instant::now();
        scene.show(1, waiting(), None, now);
        let later = now + Duration::from_millis(300);
        scene.show(1, View::Waiting { mode: None, reserve_caption: true }, None, later);
        assert!(scene.next() == Some(now + SOON));
        scene.expire(later);
        assert!(!scene.slow);
        scene.expire(now + SOON);
        assert!(scene.slow && scene.next().is_none());
        scene.show(1, View::Listening(Listening::default()), None, now + SOON);
        assert!(!scene.slow && scene.next().is_none());
    }

    #[test]
    fn bottom_anchor_on_negative_monitor_and_small_work_area() {
        let work = RECT { left: -1920, top: -50, right: 0, bottom: 990 };
        for size in [(480., 64.), (480., 200.), (520., 264.)] {
            let b = place(work, 1.5, 1.23, size);
            assert_eq!(b.origin.y + b.size.cy, 990 - 108);
            assert!((b.origin.x * 2 + b.size.cx + 1920).abs() <= 1);
        }
        let b = place(RECT { left: 0, top: 0, right: 800, bottom: 400 }, 2., 2.25, (520., 264.));
        assert!(b.origin.x >= 16 && b.origin.y >= 16 && b.size.cx <= 768 && b.size.cy <= 368);
    }
}
