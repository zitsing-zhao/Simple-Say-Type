use super::{
    state::{Report, UNCONFIRMED},
    text::{TextRules, SELECT},
};
use crate::{
    commands::paste,
    context::{self, AppContext, ContextDetector},
    inject,
};
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

const MOVED: &str = "The selection moved, so nothing was replaced. Press Ctrl + C to copy.";
const NO_WINDOW: &str = "No active window. Please try again.";
const FOCUS: &str =
    "You moved to another window or field, so nothing was typed. Press Ctrl + C to copy.";
const FALLBACK: &str =
    "This app won't accept text directly. Press Ctrl + C to copy, or Esc to dismiss.";

fn read(edit: bool) -> Result<AppContext, &'static str> {
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("recording-context".into())
        .spawn(move || {
            let _ = tx.send(ContextDetector::new().capture_recording("recording", edit));
        })
        .map_err(|_| FOCUS)?;
    rx.recv_timeout(Duration::from_millis(1500))
        .map_err(|_| if edit { SELECT } else { FOCUS })
}

pub(super) fn initial(edit: bool, rules: &impl TextRules) -> Result<AppContext, &'static str> {
    let mut ctx = match read(edit) {
        Ok(ctx) => ctx,
        // A busy program must not cost a dictation. `check` looks again before anything is typed,
        // and refuses a password field or another window then.
        Err(_) if !edit => foreground().ok_or(NO_WINDOW)?,
        Err(e) => return Err(e),
    };
    if edit
        && !ctx.is_password
        && ctx
            .text_context
            .as_ref()
            .is_none_or(|t| t.selected_text.is_empty())
    {
        thread::sleep(Duration::from_millis(300));
        let retry = read(true)?;
        if retry.hwnd != ctx.hwnd {
            return Err(SELECT);
        }
        ctx = retry;
    }
    if ctx.is_password {
        return Err("Password fields are skipped");
    }
    if ctx.hwnd.is_empty() || ctx.hwnd == "0" {
        return Err(NO_WINDOW);
    }
    ctx.text_context = if edit {
        Some(rules.selection(ctx.text_context.as_ref().ok_or(SELECT)?)?)
    } else {
        None
    };
    Ok(ctx)
}

/// Only what Windows answers without asking the program itself.
fn foreground() -> Option<AppContext> {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let hwnd = unsafe { GetForegroundWindow() };
    let mut pid = 0;
    let tid = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (tid != 0).then(|| AppContext {
        hwnd: (hwnd.0 as isize).to_string(),
        pid,
        tid,
        ..Default::default()
    })
}

fn held() -> bool {
    [0x10, 0x11, 0x12, 0x5B, 0x5C]
        .iter()
        .any(|vk| unsafe { GetAsyncKeyState(*vk) < 0 })
}

fn same_selection(ctx: &AppContext, now: &AppContext, rules: &impl TextRules) -> bool {
    let Some(old) = ctx.text_context.as_ref() else {
        return false;
    };
    now.hwnd == ctx.hwnd
        && now.pid == ctx.pid
        && now.focus_hwnd == ctx.focus_hwnd
        && (ctx.element_id.is_empty() || ctx.element_id == now.element_id)
        && !now.is_password
        && now
            .text_context_diag
            .as_ref()
            .is_none_or(|d| d.result != "empty")
        && now
            .text_context
            .as_ref()
            .and_then(|t| rules.selection(t).ok())
            .is_some_and(|t| t.selected_text == old.selected_text)
}

/// Re-probe a missing editability signal only within the original window.
/// Wait *before* the final selection read so holding Ctrl cannot age that read.
pub(super) fn check(
    ctx: &mut AppContext,
    rules: &impl TextRules,
    stop: Instant,
    modifier: bool,
) -> Result<bool, &'static str> {
    let mut gate = inject::editability_gate(ctx);
    if !gate.is_editable() && matches!(gate.as_str(), "no_signal" | "uia_non_text_control") {
        let fresh = read(false)?;
        if fresh.hwnd != ctx.hwnd || fresh.pid != ctx.pid || fresh.is_password {
            return Err(FOCUS);
        }
        if inject::editability_gate(&fresh).is_editable() && fresh.pid != std::process::id() {
            gate = inject::editability_gate(&fresh);
            if ctx.text_context.is_none() {
                *ctx = fresh;
            }
        }
    }
    let optimistic =
        !gate.is_editable() && gate.as_str() == "no_signal" && ctx.pid != std::process::id();
    if !gate.is_editable() && !optimistic {
        return Err(FALLBACK);
    }
    if modifier {
        thread::sleep(Duration::from_millis(200).saturating_sub(stop.elapsed()));
    }
    let start = Instant::now();
    while held() {
        if start.elapsed() >= Duration::from_secs(1) {
            return Err(FALLBACK);
        }
        thread::sleep(Duration::from_millis(10));
    }
    if context::check_target(&context::ExpectedTarget {
        hwnd: ctx.hwnd.parse().map_err(|_| FOCUS)?,
        element_id: ctx.element_id.clone(),
        control_type: ctx.control_type.clone(),
        window_class: ctx.window_class.clone(),
    })
    .is_some()
    {
        return Err(FOCUS);
    }
    if ctx.text_context.is_some() && !same_selection(ctx, &read(true).map_err(|_| MOVED)?, rules) {
        return Err(MOVED);
    }
    Ok(optimistic)
}

pub(super) fn insert(ctx: &AppContext, text: &str, restore: bool, optimistic: bool) -> Report {
    if held() {
        return Report::Held(FALLBACK, None);
    }
    let start = Instant::now();
    let Some(r) = paste::paste_recording(text, ctx, restore) else {
        return Report::Held(FOCUS, None);
    };
    if !r.ok || r.uncertain {
        Report::Held(UNCONFIRMED, None)
    } else if optimistic {
        Report::Held("May already be inserted", Some(ctx.process_name.clone()))
    } else if r.strategy.as_deref() == Some("send_input")
        && start.elapsed() >= Duration::from_millis(1200)
    {
        Report::Held(UNCONFIRMED, None)
    } else {
        Report::Inserted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        context::TextContext,
        recorder::{settings::Settings, text::ResultText},
        textproc::PolishRequest,
    };
    struct Fake;
    impl TextRules for Fake {
        fn selection(&self, t: &TextContext) -> Result<TextContext, &'static str> {
            if t.selection_truncated {
                Err(SELECT)
            } else {
                Ok(t.clone())
            }
        }
        fn render(
            &self,
            _: &Settings,
            _: &AppContext,
            _: &str,
            _: u64,
            _: impl FnOnce(PolishRequest) -> Option<String>,
        ) -> ResultText {
            unreachable!()
        }
    }
    #[test]
    fn same_window_alone_never_confirms_an_edit() {
        let ctx = AppContext {
            hwnd: "12".into(),
            text_context: Some(TextContext {
                selected_text: "old".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut now = ctx.clone();
        assert!(same_selection(&ctx, &now, &Fake));
        now.text_context.as_mut().unwrap().selection_truncated = true;
        assert!(!same_selection(&ctx, &now, &Fake));
        now = ctx.clone();
        now.text_context.as_mut().unwrap().selected_text = "new".into();
        assert!(!same_selection(&ctx, &now, &Fake));
        now.text_context = None;
        assert!(!same_selection(&ctx, &now, &Fake));
    }
}
