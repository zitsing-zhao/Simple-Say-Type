//! CSS-pixel layout. The same renderer feeds the window and the off-screen test.
//! What each state shows: docs/DESIGN_GUIDELINE.md, chapter 7. The web bar must look the same.
use super::canvas::{rect, Canvas, Font, Text};
use super::scene::{design, Button, Scene, BARS};
use crate::recorder::overlay_api::{Listening, Tone, View};
use windows::core::Result;

const TITLE: Font = Font(14., 700);
const BODY: Font = Font(14., 400);

// Dark in both Windows modes. Same values as client/src/overlay/overlay.css;
// client/src/simple/designValues.test.ts compares them.
const BG: u32 = 0x18211d;
const SURFACE: u32 = 0x26322d;
const BORDER: u32 = 0x51645b;
const TEXT: u32 = 0xeef5f1;
const TEXT_MUTED: u32 = 0xadbeb6;
const RECORDING: u32 = 0xff6b78;
const ERROR: u32 = 0xff9b9f;
const WARNING: u32 = 0xf2c46d;
const ACCENT: u32 = 0x8ad6ba;
const ON_ACCENT: u32 = 0x08382a;

const GAP: f32 = 8.;
const WAVE: usize = 10; // bars of 2 px, 2 px apart

/// One thing in the bar, from left to right.
enum Part {
    /// Red while the microphone is on, a gray ring before that.
    Dot(bool),
    Wave,
    /// Text, the room it gets and its color. In more room than it needs it stands at the right.
    Words(Text, f32, u32),
    Working,
    Problem(u32),
}

impl Part {
    fn width(&self) -> f32 {
        match self {
            Part::Dot(_) => 8.,
            Part::Wave => WAVE as f32 * 4. - 2.,
            Part::Words(text, room, _) => text.width.max(*room),
            Part::Working => 14.,
            Part::Problem(_) => 16.,
        }
    }
}

struct Painter<'a> {
    c: &'a Canvas,
    scene: &'a Scene,
    center: f32,
    bottom: f32,
    turn: f32,
}

/// `turn`: where the working ring is, 0 to 1.
pub fn render(c: &Canvas, scene: &Scene, turn: f32) -> Result<()> {
    let Some(view) = &scene.view else { return Ok(()) };
    let (width, height) = design(view);
    let painter = Painter { c, scene, center: width / 2., bottom: height - 16., turn };
    c.frame(|| painter.draw(view))
}

// Cap shaping work independently of transcript length and never split UTF-8.
pub(super) fn head(text: &str) -> &str {
    &text[..text.char_indices().nth(1024).map_or(text.len(), |(i, _)| i)]
}

pub(super) fn tail(text: &str) -> &str {
    &text[text.char_indices().rev().nth(511).map_or(0, |(i, _)| i)..]
}

fn clock(sec: u32) -> String {
    format!("{}:{:02}", sec / 60, sec % 60)
}

impl Painter<'_> {
    fn line(&self, text: &str, font: Font, width: f32) -> Result<Text> {
        self.c.layout(head(text), font, width, 20., Some(1))
    }

    fn words(&self, text: &str, rgb: u32) -> Result<Part> {
        Ok(Part::Words(self.line(text, BODY, self.center * 2. - 72.)?, 0., rgb))
    }

    /// Digits are equally wide, so a running clock does not move the bar.
    fn time(&self, sec: u32) -> Result<Part> {
        Ok(Part::Words(self.line(&clock(sec), BODY, 60.)?, 30., TEXT_MUTED))
    }

    fn panel(&self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        // Keep the entire exterior of the interactive surface alpha-zero.
        if !self.scene.card() {
            for i in 1..=7 {
                let d = i as f32;
                self.c.fill(
                    rect(x - d, y + 3. - d, w + 2. * d, h + 2. * d),
                    r + d,
                    0,
                    0.045 - d * 0.005,
                );
            }
        }
        self.c.fill(rect(x, y, w, h), r, BORDER, 1.);
        self.c.fill(rect(x + 1., y + 1., w - 2., h - 2.), r - 1., BG, 1.);
    }

    fn bar(&self, parts: Vec<Part>) -> Result<()> {
        let inner = parts.iter().map(Part::width).sum::<f32>() + GAP * (parts.len() - 1) as f32;
        let (mut x, y) = (self.center - inner / 2., self.bottom - 18.);
        self.panel(x - 14., y - 18., inner + 28., 36., 18.);
        for part in &parts {
            match part {
                Part::Dot(true) => self.c.fill(rect(x, y - 4., 8., 8.), 4., RECORDING, 1.),
                Part::Dot(false) => self.c.ring((x + 4., y), 3.25, TEXT_MUTED, 1.5),
                Part::Wave => self.wave(x, y),
                Part::Words(text, _, rgb) => {
                    self.c.text(text, x + part.width() - text.width, y - 10., *rgb);
                }
                Part::Working => {
                    self.c.ring((x + 7., y), 5.25, BORDER, 1.53);
                    self.c.quarter((x + 7., y), 5.25, self.turn, TEXT, 1.53)?;
                }
                Part::Problem(rgb) => {
                    self.c.ring((x + 8., y), 6.5, *rgb, 1.75);
                    self.c.line((x + 8., y - 3.2), (x + 8., y + 0.5), *rgb, 1.75);
                    self.c.line((x + 8., y + 3.), (x + 8., y + 3.1), *rgb, 1.75);
                }
            }
            x += part.width() + GAP;
        }
        Ok(())
    }

    fn wave(&self, x: f32, y: f32) {
        for i in 0..WAVE {
            let bars = &self.scene.bars[i * BARS / WAVE..(i + 1) * BARS / WAVE];
            let h = (0.89 * bars.iter().sum::<f32>() / bars.len() as f32).clamp(3., 16.);
            self.c.fill(rect(x + i as f32 * 4., y - h / 2., 2., h), 1., TEXT_MUTED, 1.);
        }
    }

    fn draw(&self, view: &View) -> Result<()> {
        match view {
            View::Waiting { mode, .. } => {
                let mut parts = vec![Part::Dot(false)];
                if let Some(mode) = mode {
                    parts.push(self.words(mode, TEXT)?);
                }
                if self.scene.slow {
                    parts.push(self.words("Starting microphone", TEXT)?);
                } else {
                    parts.extend([Part::Wave, self.time(0)?]);
                }
                self.bar(parts)
            }
            View::Listening(l) => self.listening(l),
            View::Thinking { label } => self.bar(vec![Part::Working, self.words(label, TEXT)?]),
            View::Toast { tone, text } => self.toast(*tone, text),
            View::Card { title, hint, tone, text, allow_app } => {
                self.card(title, hint, *tone, text, allow_app.is_some())
            }
        }
    }

    fn toast(&self, tone: Tone, text: &str) -> Result<()> {
        let words = self.words(text, TEXT)?;
        self.bar(match tone {
            Tone::Info => vec![words],
            Tone::Warn => vec![Part::Problem(WARNING), words],
            Tone::Error => vec![Part::Problem(ERROR), words],
        })
    }

    fn listening(&self, l: &Listening) -> Result<()> {
        if let Some(caption) = l.caption.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            self.caption(caption)?;
        }
        if let Some((Tone::Error, message)) = &l.warning {
            return self.toast(Tone::Error, message);
        }
        let mut parts = vec![Part::Dot(true)];
        if let Some(mode) = &l.mode {
            parts.push(self.words(mode, TEXT)?);
        }
        parts.push(Part::Wave);
        if let Some((_, hint)) = &l.warning {
            parts.push(self.words(hint, WARNING)?);
        } else if let Some(left) = l.remaining_sec {
            parts.push(self.words(&format!("{} left", clock(left)), WARNING)?);
        } else if l.show_duration {
            parts.push(self.time(l.elapsed_sec)?);
        }
        self.bar(parts)
    }

    /// Grows upward to three lines. After that the oldest line leaves.
    fn caption(&self, words: &str) -> Result<()> {
        let text = self.c.layout(tail(words), BODY, 408., 24., None)?;
        let height = text.height.clamp(24., 72.);
        let (x, y) = (self.center - 220., self.bottom - 36. - GAP - height - 20.);
        self.panel(x, y, 440., height + 20., 16.);
        self.c.caption(&text, rect(x + 16., y + 10., 408., height), TEXT);
        Ok(())
    }

    fn card(&self, title: &str, hint: &str, tone: Tone, text: &str, allow: bool) -> Result<()> {
        // The web preview collapses whitespace. Hard paragraph breaks can
        // otherwise suppress DirectWrite's trimming sign on a short final line.
        let preview = head(text).split_whitespace().collect::<Vec<_>>().join(" ");
        let body = self.c.layout(&preview, BODY, 464., 24., Some(4))?;
        let field = body.height.clamp(24., 96.) + 20.;
        let y = self.bottom - 128. - field;
        self.panel(0., y, 520., 128. + field, 16.);
        self.c.text(&self.line(title, TITLE, 488.)?, 16., y + 16., TEXT);
        let ink = if tone == Tone::Info { TEXT_MUTED } else { ERROR };
        self.c.text(&self.line(hint, BODY, 488.)?, 16., y + 36., ink);
        self.c.fill(rect(16., y + 68., 488., field), 10., SURFACE, 1.);
        self.c.text(&body, 28., y + 78., TEXT);
        for (button, left, width) in BUTTONS {
            if button != Button::Allow || allow {
                self.button(button, left, self.bottom - 48., width)?;
            }
        }
        Ok(())
    }

    fn button(&self, button: Button, x: f32, y: f32, width: f32) -> Result<()> {
        let (label, font, ink) = match button {
            Button::Allow => ("Inserted, don’t show again", BODY, TEXT),
            Button::Close => ("Close", BODY, TEXT),
            Button::Copy => ("Copy", TITLE, ON_ACCENT),
        };
        if button == Button::Copy {
            self.c.fill(rect(x, y, width, 32.), 16., ACCENT, 1.);
        } else {
            self.c.fill(rect(x, y, width, 32.), 16., TEXT_MUTED, 1.);
            self.c.fill(rect(x + 1., y + 1., width - 2., 30.), 15., BG, 1.);
        }
        let state = &self.scene.buttons;
        if state.hover == Some(button) {
            let alpha = if state.down == Some(button) { 0.12 } else { 0.08 };
            self.c.fill(rect(x, y, width, 32.), 16., ink, alpha);
        }
        let text = self.line(label, font, width)?;
        self.c.text(&text, x + (width - text.width) / 2., y + 6., ink);
        Ok(())
    }
}

/// Left edge and width.
const BUTTONS: [(Button, f32, f32); 3] =
    [(Button::Allow, 16., 200.), (Button::Close, 360., 68.), (Button::Copy, 436., 68.)];

pub fn hit(scene: &Scene, x: f32, y: f32) -> Option<Button> {
    let Some(view @ View::Card { allow_app, .. }) = &scene.view else { return None };
    let top = design(view).1 - 16. - 48.;
    if !(top..top + 32.).contains(&y) {
        return None;
    }
    BUTTONS.into_iter().find_map(|(button, left, width)| {
        let visible = button != Button::Allow || allow_app.is_some();
        (visible && (left..left + width).contains(&x)).then_some(button)
    })
}
