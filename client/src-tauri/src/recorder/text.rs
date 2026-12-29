use super::settings::Settings;
use crate::{
    context::{AppContext, TextContext},
    textproc::{self as rules, PolishRequest, PolishStyle, TextOptions},
};

pub(super) const SELECT: &str = "Select some text first, then tap or hold the key and speak";

pub(super) struct ResultText {
    pub text: String,
    pub replace: bool,
}

// The only adapter touching textproc. Tests can pass pure fakes and a local sender.
pub(super) trait TextRules {
    fn selection(&self, ctx: &TextContext) -> Result<TextContext, &'static str>;
    fn render(
        &self,
        settings: &Settings,
        app: &AppContext,
        asr: &str,
        samples: u64,
        send: impl FnOnce(PolishRequest) -> Option<String>,
    ) -> ResultText;
}

pub(super) struct NativeRules;
impl TextRules for NativeRules {
    fn selection(&self, ctx: &TextContext) -> Result<TextContext, &'static str> {
        if ctx.selection_truncated || rules::selection_is_unreadable(ctx) {
            return Err("That selection is too long to edit by voice");
        }
        let usable = rules::usable_text_context(ctx).ok_or(SELECT)?;
        if usable.has_objects {
            return Err("The selection contains a picture or table, so it was left alone");
        }
        let mut text = usable.context;
        if text.selected_text.trim().is_empty() {
            return Err(SELECT);
        }
        text.text_before.clear();
        text.text_after.clear();
        Ok(text)
    }

    fn render(
        &self,
        s: &Settings,
        app: &AppContext,
        asr: &str,
        samples: u64,
        send: impl FnOnce(PolishRequest) -> Option<String>,
    ) -> ResultText {
        let options = TextOptions::from_stored(&s.post, &s.script, &s.replacements);
        let selection = app.text_context.as_ref();
        let (llm, applied) = if let Some(sel) = selection {
            let response = send(PolishRequest {
                user_content: rules::replace_before_ai(asr, &options.replacements),
                system_prompt: rules::voice_edit_prompt().into(),
            })
            .filter(|r| !r.trim().is_empty());
            let applied = response.is_some();
            (
                response.unwrap_or_else(|| sel.selected_text.clone()),
                applied,
            )
        } else {
            let vocab = rules::parse_vocabulary(&s.vocab);
            let context = rules::detect_writing_context(app);
            let prepared = rules::prepare_polish(asr, s.style, context, &vocab);
            let response = prepared
                .request
                .filter(|_| s.style != PolishStyle::Raw && (samples + 8) / 16 >= s.min_ms)
                .and_then(send)
                .map(|r| rules::clean_polish_output(&r, &prepared.text, context))
                .filter(|r| {
                    !r.is_empty() && rules::check_polish(&prepared.text, r, &vocab).is_ok()
                });
            let applied = response.is_some();
            (response.unwrap_or(prepared.text), applied)
        };
        let result = rules::resolve_context_output(asr, &llm, applied, selection);
        let mut text = if selection.is_some() && result.selected_edit_applied && !result.raw_asr {
            result.base_text
        } else {
            rules::apply_text_transforms(&result.base_text, &options, result.raw_asr)
        };
        if let Some(sel) = selection.filter(|_| result.selected_edit_applied) {
            text = rules::keep_selection_edges(&text, &sel.selected_text);
        }
        ResultText {
            text,
            replace: selection.is_none() || result.selected_edit_applied,
        }
    }
}
