//! Context-aware selection validation, output tidying, and edge preservation.
//! Ported from `client/src/services/contextAware.ts`.

use crate::context::TextContext;
use crate::textproc::js::{
    js_to_lowercase, js_trim, js_trim_end, js_trim_start, slice_utf16_prefix_drop_half,
    slice_utf16_suffix_drop_half, utf16_len, JS_WS_CHARS,
};
use crate::textproc::{ContextOutput, UsableContext};
use once_cell::sync::OnceCell;
use regex::Regex;

const SELECTED_TEXT_LIMIT: usize = 6000;
const OBJECT_CHAR: char = '\u{FFFC}';

const XML_ENTITIES: [(&str, &str); 6] = [
    ("&lt;", "<"),
    ("&gt;", ">"),
    ("&quot;", "\""),
    ("&apos;", "'"),
    ("&#39;", "'"),
    ("&amp;", "&"),
];

struct ContextAwareRegexes {
    bare_strip: Regex,
    edit_verbs: Regex,
    list_marker: Regex,
    context_tag_check: Regex,
    context_tag_strip: Regex,
    code_word: Regex,
    code_fence: Regex,
}

static CA_REGEXES: OnceCell<ContextAwareRegexes> = OnceCell::new();

fn ca_regexes() -> &'static ContextAwareRegexes {
    CA_REGEXES.get_or_init(|| {
        let ws = format!("[{JS_WS_CHARS}]");
        let bare_strip = Regex::new(&format!(r"[{JS_WS_CHARS}\p{{P}}\p{{S}}]+")).unwrap();
        let edit_verbs = Regex::new(
            r"翻译|译成|译为|改成|改得|改写|改短|改长|改一下|润色|精简|简练|简短|缩短|缩写|扩写|写长|总结|概括|归纳|解释|纠错|错别字|检查一下|正式|口语|语气|(?i-u:translate|rewrite|rephrase|shorten|shorter|longer|expand|summari[sz]e|proofread|tighten|simplify|explain|polish|make (?:it|this)|fix (?:it|this|the))",
        )
        .unwrap();
        let list_marker =
            Regex::new(&format!(r"^{ws}*([0-9]+[.、)）]|[-*•]){ws}*")).unwrap();
        let context_tag_check =
            Regex::new(r"</?(?:selected_text|asr_text|text_context)(?-u:\b)").unwrap();
        let context_tag_strip =
            Regex::new(r"</?(?:selected_text|asr_text|text_context)(?-u:\b)[^>]*>\n?").unwrap();
        let code_word = Regex::new(r"代码|(?i-u:markdown|code)").unwrap();
        let code_fence = Regex::new(&format!(
            r"(?s)^{ws}*```[A-Za-z0-9_-]*\n(.*?)\n?```{ws}*$"
        ))
        .unwrap();

        ContextAwareRegexes {
            bare_strip,
            edit_verbs,
            list_marker,
            context_tag_check,
            context_tag_strip,
            code_word,
            code_fence,
        }
    })
}

fn bare_text(text: &str) -> String {
    let lower = js_to_lowercase(text);
    ca_regexes().bare_strip.replace_all(&lower, "").into_owned()
}

fn looks_like_edit_instruction(text: &str) -> bool {
    utf16_len(&bare_text(text)) <= 60 && ca_regexes().edit_verbs.is_match(text)
}

/// Port of `selectionIsUnreadable`.
pub(crate) fn selection_is_unreadable(context: &TextContext) -> bool {
    context.selection_truncated || utf16_len(&context.selected_text) > SELECTED_TEXT_LIMIT
}

/// Port of `usableTextContext`.
pub(crate) fn usable_text_context(context: &TextContext) -> Option<UsableContext> {
    if selection_is_unreadable(context) {
        return None;
    }

    let selected = &context.selected_text;
    let readable = selected.replace(OBJECT_CHAR, "");
    let selected_non_empty = !js_trim(&readable).is_empty();
    let has_objects = selected_non_empty && readable != *selected;

    let source = slice_utf16_prefix_drop_half(&context.source, 64).to_string();
    let before_clean = context.text_before.replace(OBJECT_CHAR, "");
    let text_before = slice_utf16_suffix_drop_half(&before_clean, 500).to_string();
    let selected_text = if selected_non_empty {
        readable
    } else {
        String::new()
    };
    let after_clean = context.text_after.replace(OBJECT_CHAR, "");
    let text_after = slice_utf16_prefix_drop_half(&after_clean, 300).to_string();

    if text_before.is_empty() && selected_text.is_empty() && text_after.is_empty() {
        return None;
    }

    Some(UsableContext {
        context: TextContext {
            source,
            text_before,
            selected_text,
            text_after,
            selection_truncated: false,
        },
        has_objects,
    })
}

/// Port of `tidyContextOutput`.
pub(crate) fn tidy_context_output(output: &str, asr_text: &str, context: &TextContext) -> String {
    let rx = ca_regexes();
    let given = format!(
        "{}\n{}\n{}\n{}",
        context.text_before, context.selected_text, context.text_after, asr_text
    );
    let mut text = output.to_string();

    if !rx.context_tag_check.is_match(&given) {
        text = rx.context_tag_strip.replace_all(&text, "").into_owned();
    }
    if !given.contains("```") && !rx.code_word.is_match(asr_text) {
        if let Some(caps) = rx.code_fence.captures(&text) {
            text = caps.get(1).map_or("", |m| m.as_str()).to_string();
        }
    }
    for (entity, ch) in XML_ENTITIES {
        if !given.contains(entity) {
            text = text.replace(entity, ch);
        }
    }
    if !context.selected_text.is_empty() {
        return text;
    }

    let line = match context.text_before.rfind('\n') {
        Some(idx) => &context.text_before[idx + 1..],
        None => &context.text_before,
    };
    if let Some(marker) = rx.list_marker.captures(line) {
        let full = marker.get(0).unwrap();
        if full.end() == line.len() {
            if let Some(repeated) = rx.list_marker.captures(&text) {
                if repeated.get(1).unwrap().as_str() == marker.get(1).unwrap().as_str() {
                    return text[repeated.get(0).unwrap().end()..].to_string();
                }
            }
            return text;
        }
    }

    let lead = js_trim_start(line);
    if utf16_len(js_trim(lead)) >= 6
        && text.starts_with(lead)
        && !bare_text(asr_text).starts_with(&bare_text(lead))
    {
        return text[lead.len()..].to_string();
    }
    text
}

/// Port of `resolveContextAwareOutput`.
pub(crate) fn resolve_context_output(
    asr_text: &str,
    llm_text: &str,
    ai_applied: bool,
    context: Option<&TextContext>,
) -> ContextOutput {
    let Some(ctx) = context else {
        let raw_asr = llm_text.is_empty() || llm_text == asr_text;
        return ContextOutput {
            base_text: if raw_asr {
                asr_text.to_string()
            } else {
                llm_text.to_string()
            },
            raw_asr,
            selected_edit_applied: true,
        };
    };

    let tidied = tidy_context_output(llm_text, asr_text, ctx);
    if ctx.selected_text.is_empty() {
        let raw_asr = js_trim(&tidied).is_empty() || llm_text == asr_text;
        return ContextOutput {
            base_text: if raw_asr {
                asr_text.to_string()
            } else {
                tidied
            },
            raw_asr,
            selected_edit_applied: true,
        };
    }

    let echoed = bare_text(&tidied) == bare_text(asr_text);
    let applied = ai_applied
        && !js_trim(&tidied).is_empty()
        && !(echoed && looks_like_edit_instruction(asr_text));
    if !applied {
        return ContextOutput {
            base_text: asr_text.to_string(),
            raw_asr: true,
            selected_edit_applied: false,
        };
    }

    ContextOutput {
        base_text: tidied,
        raw_asr: llm_text == asr_text,
        selected_edit_applied: true,
    }
}

/// Port of `keepSelectionEdges`.
pub(crate) fn keep_selection_edges(text: &str, selected_text: &str) -> String {
    let trimmed_text = js_trim(text);
    if trimmed_text.is_empty() || js_trim(selected_text).is_empty() {
        return text.to_string();
    }
    let lead_len = selected_text.len() - js_trim_start(selected_text).len();
    let tail_start = js_trim_end(selected_text).len();
    let lead = &selected_text[..lead_len];
    let tail = &selected_text[tail_start..];
    format!("{lead}{trimmed_text}{tail}")
}
