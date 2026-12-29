//! CSS-pixel layout. The same renderer feeds the window and the off-screen test.
use super::canvas::{rect, Canvas, Font, Text};
use super::scene::{design, Button, Scene, BARS};
use crate::recorder::overlay_api::{Listening, Tone, View};
use windows::core::Result;

const LABEL: Font = Font(12., 600, false);
const BODY: Font = Font(14., 400, false);
const SMALL: Font = Font(12., 400, false);

struct Palette {
    bg: u32,
    text: u32,
    muted: u32,
    dim: u32,
    border: u32,
    surface: u32,
    signal: u32,
    error: u32,
    warning: u32,
    success: u32,
    meter: u32,
}

const LIGHT: Palette = Palette {
    bg: 0xf7f6f2,
    text: 0x171d29,
    muted: 0x505a6b,
    dim: 0x647082,
    border: 0xb7bac2,
    surface: 0xedeef1,
    signal: 0xb82031,
    error: 0xac1c2a,
    warning: 0x855300,
    success: 0x166442,
    meter: 0x526179,
};
const DARK: Palette = Palette {
    bg: 0x191e27,
    text: 0xf2efe9,
    muted: 0xb1b9c9,
    dim: 0x98a6ba,
    border: 0x545d6e,
    surface: 0x232a36,
    signal: 0xfa7580,
    error: 0xff9aa6,
    warning: 0xf5cd79,
    success: 0x8ed3b3,
    meter: 0xb1bfd4,
};

impl Palette {
    fn tone(&self, tone: Tone) -> u32 {
        match tone {
            Tone::Info => self.text,
            Tone::Warn => self.warning,
            Tone::Error => self.error,
        }
    }
}

struct Painter<'a> {
    c: &'a Canvas,
    p: &'a Palette,
    scene: &'a Scene,
    center: f32,
    bottom: f32,
    phase: f32,
}

pub fn render(c: &Canvas, scene: &Scene, dark: bool, phase: f32) -> Result<()> {
    let Some(view) = &scene.view else { return Ok(()) };
    let (width, height) = design(view);
    let painter = Painter {
        c,
        p: if dark { &DARK } else { &LIGHT },
        scene,
        center: width / 2.,
        bottom: height - 16.,
        phase,
    };
    c.frame(|| painter.draw(view))
}

// Cap shaping work independently of transcript length and never split UTF-8.
pub(super) fn head(text: &str) -> &str {
    &text[..text.char_indices().nth(1024).map_or(text.len(), |(i, _)| i)]
}

pub(super) fn tail(text: &str) -> &str {
    &text[text.char_indices().rev().nth(511).map_or(0, |(i, _)| i)..]
}

impl Painter<'_> {
    fn label(&self, text: &str, font: Font, width: f32) -> Result<Text> {
        self.c.layout(head(text), font, width, 18., Some(1))
    }

    fn panel(&self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        // Keep the entire exterior of the interactive surface alpha-zero.
        if !self.scene.card() {
            for i in 1..=7 {
                let d = i as f32;
                self.c.fill(
                    rect(x - d, y + 3. - d, w + 2. * d, h + 2. * d),
                    r + d,
                    0x101722,
                    0.045 - d * 0.005,
                );
            }
        }
        self.c.fill(rect(x, y, w, h), r, self.p.border, 1.);
        self.c.fill(rect(x + 1., y + 1., w - 2., h - 2.), r - 1., self.p.bg, 1.);
    }

    fn pill(&self, inner: f32) -> (f32, f32) {
        let x = self.center - inner / 2.;
        self.panel(x - 11., self.bottom - 36., inner + 22., 36., 8.);
        (x, self.bottom - 18.)
    }

    fn spark(&self, x: f32, y: f32) {
        for (cx, cy, r) in [(x + 5., y + 1., 5.), (x + 10., y - 4., 2.)] {
            self.c.line((cx - r, cy), (cx + r, cy), self.p.muted, 1.5);
            self.c.line((cx, cy - r), (cx, cy + r), self.p.muted, 1.5);
            self.c.fill(rect(cx - r * 0.4, cy - r * 0.4, r * 0.8, r * 0.8), 2., self.p.muted, 1.);
        }
    }

    fn above(&self, mode: Option<&str>, mic: Option<&str>, caption: Option<&str>) -> Result<()> {
        let mut y = self.bottom - 36.;
        if let Some(value) = caption {
            // Fixed three-line viewport even before the first partial. Wrap in
            // DirectWrite and clip the top so the newest baseline stays put.
            y -= 96.;
            let value = tail(value.trim());
            let empty = value.is_empty();
            let text = self.c.layout(if empty { "Listening…" } else { value }, BODY, 410., 24., None)?;
            let x = self.center - 220.;
            self.panel(x, y, 440., 88., 7.);
            self.c.fill(rect(x + 1., y + 5., 3., 78.), 1.5, self.p.signal, 1.);
            if empty {
                self.c.text(&text, self.center - text.width / 2., y + 32., self.p.muted);
            } else {
                self.c.caption(&text, rect(x + 15., y + 8., 410., 72.), self.p.text, self.p.signal);
            }
        }
        for (hint, icon) in [(mic, false), (mode, true)] {
            if let Some(label) = hint.filter(|s| !s.trim().is_empty()) {
                let text = self.label(label, Font(11., 500, false), 406.)?;
                let prefix = if icon { 18. } else { 0. };
                let width = text.width + 20. + prefix;
                let x = self.center - width / 2.;
                y -= 34.;
                self.panel(x, y, width, 26., 5.);
                if icon {
                    self.spark(x + 10., y + 13.);
                }
                self.c.text(&text, x + 10. + prefix, y + 4., self.p.text);
            }
        }
        Ok(())
    }

    fn draw(&self, view: &View) -> Result<()> {
        match view {
            View::Waiting { mode, reserve_caption } => {
                self.above(mode.as_deref(), None, reserve_caption.then_some(""))?;
                let label = self.label("Preparing mic", LABEL, 200.)?;
                let (x, y) = self.pill(label.width + 25.);
                for i in 0..3 {
                    let a = 0.57 + 0.25 * (self.phase * 7.85 - i as f32 * 0.86).sin();
                    self.c.fill(rect(x + i as f32 * 7., y - 1.5, 3., 3.), 1.5, self.p.dim, a);
                }
                self.c.text(&label, x + 25., y - 9., self.p.text);
            }
            View::Listening(l) => {
                self.above(l.mode.as_deref(), l.mic_hint.as_deref(), l.caption.as_deref())?;
                self.listen(l)?;
            }
            View::Thinking { label, ai, mode } => {
                self.above(mode.as_deref(), None, None)?;
                let text = self.label(label, Font(12., 500, false), 262.)?;
                let gap = if *ai { 62. } else { 44. };
                let (x, y) = self.pill(text.width + gap);
                self.c.fill(rect(x, y - 2., 36., 4.), 2., self.p.surface, 1.);
                let offset = 11. * (1. - (self.phase * 3.8).cos());
                self.c.fill(rect(x + offset, y - 2., 14., 4.), 2., self.p.meter, 1.);
                if *ai {
                    self.spark(x + 44., y);
                }
                self.c.text(&text, x + gap, y - 9., self.p.text);
            }
            View::Toast { tone, text } => self.toast(*tone, text)?,
            View::Card { hint, text, allow_app } => self.card(hint, text, allow_app.is_some())?,
        }
        Ok(())
    }

    fn toast(&self, tone: Tone, text: &str) -> Result<()> {
        let label = self.label(text, Font(12., 500, false), 308.)?;
        let icon = tone != Tone::Info;
        let (x, y) = self.pill(label.width + if icon { 20. } else { 0. });
        let color = self.p.tone(tone);
        if icon {
            self.c.fill(rect(x, y - 7., 14., 14.), 7., color, 1.);
            self.c.fill(rect(x + 1.5, y - 5.5, 11., 11.), 5.5, self.p.bg, 1.);
            self.c.line((x + 7., y - 3.5), (x + 7., y + 1.), color, 1.5);
            self.c.fill(rect(x + 6.2, y + 2.2, 1.6, 1.6), 0.8, color, 1.);
        }
        self.c.text(&label, x + if icon { 20. } else { 0. }, y - 9., color);
        Ok(())
    }

    fn listen(&self, l: &Listening) -> Result<()> {
        if let Some((Tone::Error, message)) = &l.warning {
            return self.toast(Tone::Error, message);
        }
        let countdown = l.remaining_sec.is_some();
        let n = match (l.warning.is_some(), countdown) {
            (false, false) => 10,
            (true, true) => 5,
            _ => 6,
        };
        let meter = n as f32 * 4. - 2.;
        let timer = if l.show_duration || countdown {
            let time =
                l.remaining_sec.map_or_else(|| format!("{}s", l.elapsed_sec), |s| format!("{s}s left"));
            let bold = l.remaining_sec.is_some_and(|s| s <= 10);
            Some(self.label(&time, Font(12., if bold { 800 } else { 600 }, true), 108.)?)
        } else {
            None
        };
        let time_width = timer.as_ref().map_or(0., |t| (t.width + 8.).max(37.) + 8.);
        let (message, color, font) = match &l.warning {
            Some((tone, message)) => (message.as_str(), self.p.tone(*tone), SMALL),
            None => ("Listening", self.p.text, LABEL),
        };
        let label = self.label(message, font, 330. - 23. - meter - time_width)?;
        let (mut x, y) = self.pill(23. + label.width + meter + time_width);
        self.c.fill(rect(x, y - 3.5, 7., 7.), 2., self.p.signal, 1.);
        x += 15.;
        if l.warning.is_none() {
            self.c.text(&label, x, y - 9., color);
            x += label.width + 8.;
        }
        for i in 0..n {
            let bars = &self.scene.bars[i * BARS / n..(i + 1) * BARS / n];
            let h = (0.85 * bars.iter().sum::<f32>() / bars.len() as f32).clamp(3., 15.);
            self.c.fill(
                rect(x + i as f32 * 4., y - h / 2., 2., h),
                1.,
                self.p.meter,
                0.34 + (h - 3.) / 12. * 0.62,
            );
        }
        x += meter + 8.;
        if let Some(t) = timer {
            self.c.fill(rect(x, y - 7., 1., 14.), 0., self.p.border, 1.);
            self.c.text(
                &t,
                x + time_width - 8. - t.width,
                y - 9.,
                if countdown { self.p.warning } else { self.p.muted },
            );
            x += time_width;
        }
        if l.warning.is_some() {
            self.c.text(&label, x, y - 9., color);
        }
        Ok(())
    }

    fn card(&self, hint: &str, text: &str, allow: bool) -> Result<()> {
        let hint = self.c.layout(head(hint), SMALL, if allow { 174. } else { 354. }, 16., Some(3))?;
        let header = 18. + hint.height.clamp(16., 48.);
        let lines = if header > 50. { 3 } else { 4 };
        // The web preview collapses whitespace. Hard paragraph breaks can
        // otherwise suppress DirectWrite's trimming sign on a short final line.
        let preview_text = head(text).split_whitespace().collect::<Vec<_>>().join(" ");
        let body = self.c.layout(&preview_text, BODY, 458., 24., Some(lines))?;
        let preview = body.height.clamp(24., lines as f32 * 24.) + 22.;
        let y = self.bottom - 28. - header - 12. - preview;
        self.c.card_top.set(y);
        self.panel(0., y, 520., self.bottom - y, 9.);
        let title = self.label("TRANSCRIPT", Font(11., 600, true), 170.)?;
        self.c.text(&title, 16., y + 13., self.p.text);
        self.c.text(&hint, 16., y + 32., self.p.muted);
        for (button, left, width) in BUTTONS {
            if button == Button::Allow && !allow {
                continue;
            }
            self.button(button, left, y + 14., width)?;
        }
        let top = self.bottom - 14. - preview;
        self.c.fill(rect(16., top, 488., preview), 8., self.p.border, 1.);
        self.c.fill(rect(17., top + 1., 486., preview - 2.), 7., self.p.surface, 1.);
        self.c.text(&body, 29., top + 11., self.p.text);
        Ok(())
    }

    fn button(&self, button: Button, x: f32, y: f32, width: f32) -> Result<()> {
        let state = &self.scene.buttons;
        let hot = state.hover == Some(button);
        let pressed = hot && state.down == Some(button);
        let copied = button == Button::Copy && state.copied;
        let ink = if copied { self.p.success } else { self.p.text };
        let bg = if pressed {
            self.p.border
        } else if hot {
            self.p.bg
        } else {
            self.p.surface
        };
        self.c.fill(rect(x, y, width, 32.), 5., if hot { ink } else { self.p.border }, 1.);
        self.c.fill(rect(x + 1., y + 1., width - 2., 30.), 4., bg, 1.);
        let cy = y + 16. + if pressed { 1. } else { 0. };
        if button == Button::Close {
            self.c.line((x + 11., cy - 5.), (x + 21., cy + 5.), ink, 1.6);
            self.c.line((x + 11., cy + 5.), (x + 21., cy - 5.), ink, 1.6);
            return Ok(());
        }
        let label = if button == Button::Allow {
            "Inserted, don't show again"
        } else if copied {
            "Copied"
        } else {
            "Copy"
        };
        let text = self.label(label, LABEL, width - 10.)?;
        let icon = if button == Button::Copy { 20. } else { 0. };
        let left = x + (width - text.width - icon) / 2.;
        if copied {
            self.c.line((left, cy), (left + 5., cy + 4.), ink, 1.8);
            self.c.line((left + 5., cy + 4.), (left + 13., cy - 5.), ink, 1.8);
        } else if button == Button::Copy {
            for offset in [0., 4.] {
                self.c.fill(rect(left + offset, cy - 7. + offset, 10., 10.), 2., ink, 1.);
                self.c.fill(rect(left + offset + 1.4, cy - 5.6 + offset, 7.2, 7.2), 1., bg, 1.);
            }
        }
        self.c.text(&text, left + icon, cy - 9., ink);
        if hot {
            self.c.line((left + icon, cy + 8.), (left + icon + text.width, cy + 8.), ink, 1.);
        }
        Ok(())
    }
}

const BUTTONS: [(Button, f32, f32); 3] =
    [(Button::Allow, 202., 172.), (Button::Copy, 380., 86.), (Button::Close, 472., 32.)];

pub fn hit(canvas: &Canvas, scene: &Scene, x: f32, y: f32) -> Option<Button> {
    let Some(View::Card { allow_app, .. }) = &scene.view else { return None };
    if !(14.0..46.0).contains(&(y - canvas.card_top.get())) {
        return None;
    }
    BUTTONS.into_iter().find_map(|(button, left, width)| {
        let visible = button != Button::Allow || allow_app.is_some();
        (visible && (left..left + width).contains(&x)).then_some(button)
    })
}
