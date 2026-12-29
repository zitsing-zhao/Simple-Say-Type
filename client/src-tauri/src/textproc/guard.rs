//! Polish output tidying, coding line-joining, and plausibility guard.
//! Ported from `client/src/services/polish/guard.ts` and `clientAiPolish.ts`.

use crate::textproc::js::{js_to_lowercase, js_trim, JS_WS_CHARS};
use crate::textproc::{VocabularyEntry, VocabularyMatch, WritingContext};
use once_cell::sync::OnceCell;
use regex::Regex;
use std::collections::HashSet;

const XML_ENTITIES: [(&str, &str); 6] = [
    ("&lt;", "<"),
    ("&gt;", ">"),
    ("&quot;", "\""),
    ("&apos;", "'"),
    ("&#39;", "'"),
    ("&amp;", "&"),
];

struct GuardRegexes {
    asr_tag_in_input: Regex,
    assistant_reply: Vec<Regex>,
    line_break_run: Regex,
}

static GUARD_REGEXES: OnceCell<GuardRegexes> = OnceCell::new();

fn guard_regexes() -> &'static GuardRegexes {
    GUARD_REGEXES.get_or_init(|| {
        let ws = format!(r"(?u:[{JS_WS_CHARS}])");
        let asr_tag_in_input = Regex::new(r"(?i-u:</?asr_text\b)").unwrap();
        let assistant_reply = vec![
            Regex::new(r"(?i-u:^(?:as an ai\b|i(?:'m| am) an ai\b|i(?:'m| am) a language model\b))")
                .unwrap(),
            Regex::new(&format!(
                r"(?i-u:^(?:i(?:'m| am) sorry,?{ws}+i{ws}+(?:cannot|can't|am unable)|i apologize,?{ws}+but{ws}+i{ws}+(?:cannot|can't)|i{ws}+(?:cannot|can't){ws}+(?:fulfill|comply|assist|help with|answer|perform|execute)\b))"
            ))
            .unwrap(),
            Regex::new(&format!(
                r"(?i-u:^(?:(?:sure|certainly|of course)[,!.]?{ws}+)?here(?:'s| is){ws}+(?:the|your){ws}+(?:polished|cleaned|revised|edited|updated|corrected|final|python|javascript|code|script|answer|response|summary|version|text)\b)"
            ))
            .unwrap(),
            Regex::new(&format!(
                r"(?i-u:^(?:sure|certainly|of course)[!.]{ws}+i(?:'d| would){ws}+be{ws}+happy{ws}+to\b)"
            ))
            .unwrap(),
            Regex::new(&format!(
                r"(?i-u:^(?:polished|cleaned|revised|edited|corrected){ws}+(?:text|version){ws}*:)"
            ))
            .unwrap(),
            Regex::new(&format!(
                r"^(?:作为{ws}*(?i-u:ai)|作为一个{ws}*(?i-u:ai)|作为人工智能|作为语言模型)"
            ))
            .unwrap(),
            Regex::new(&format!(
                r"^(?:抱歉|对不起|很抱歉)[，,]?{ws}*我(?:无法|不能|没办法)"
            ))
            .unwrap(),
            Regex::new(&format!(
                r"^(?:好的[，,]?{ws}*)?(?:以下是|下面是)(?:整理|修改|润色|校对|修正)(?:后|完成)?的(?:文本|内容|结果)?[:：]?"
            ))
            .unwrap(),
            Regex::new(&format!(
                r"^(?:整理|修改|润色|校对)后的(?:文本|内容|结果){ws}*[:：]"
            ))
            .unwrap(),
        ];
        let line_break_run = Regex::new(r"[ \t]*(?:\r?\n[ \t]*)+").unwrap();
        GuardRegexes {
            asr_tag_in_input,
            assistant_reply,
            line_break_run,
        }
    })
}

/// Port of `tidyPolishOutput`.
pub(crate) fn tidy_polish_output(output: &str, input: &str) -> String {
    let mut text = js_trim(output).to_string();
    if text.is_empty() {
        return String::new();
    }

    let r = guard_regexes();
    if !r.asr_tag_in_input.is_match(input) {
        // `/^<asr_text>\s*([\s\S]*?)\s*<\/asr_text>$/i`
        // Since `text` is already trimmed, checking ASCII case-insensitive prefix/suffix is exact.
        const OPEN: &str = "<asr_text>";
        const CLOSE: &str = "</asr_text>";
        if text.len() >= OPEN.len() + CLOSE.len()
            && text.as_bytes()[..OPEN.len()].eq_ignore_ascii_case(OPEN.as_bytes())
            && text.as_bytes()[text.len() - CLOSE.len()..].eq_ignore_ascii_case(CLOSE.as_bytes())
        {
            text = js_trim(&text[OPEN.len()..text.len() - CLOSE.len()]).to_string();
        }
    }

    for (entity, ch) in XML_ENTITIES {
        if !input.contains(entity) {
            text = text.replace(entity, ch);
        }
    }

    js_trim(&text).to_string()
}

#[inline]
fn is_cjk_or_fullwidth(c: char) -> bool {
    matches!(c as u32, 0x3000..=0x303F | 0x3400..=0x9FFF | 0xFF00..=0xFFEF)
}

/// Port of `joinAddedLines`.
pub(crate) fn join_added_lines(output: &str, input: &str) -> String {
    if input.bytes().any(|b| b == b'\r' || b == b'\n') {
        return output.to_string();
    }

    // Pass 1:
    // `/([\u3000-\u303f\u3400-\u9fff\uff00-\uffef])[ \t]*(?:\r?\n[ \t]*)+(?=[\u3000-\u303f\u3400-\u9fff\uff00-\uffef])/g` -> `$1`
    let bytes = output.as_bytes();
    let len = bytes.len();
    let mut pass1 = String::with_capacity(len);
    let mut i = 0usize;

    while i < len {
        let ch = output[i..].chars().next().unwrap();
        pass1.push(ch);
        i += ch.len_utf8();

        if is_cjk_or_fullwidth(ch) {
            let mut p = i;
            while p < len && (bytes[p] == b' ' || bytes[p] == b'\t') {
                p += 1;
            }
            let mut saw_nl = false;
            loop {
                let nl_start = p;
                if p < len && bytes[p] == b'\r' && p + 1 < len && bytes[p + 1] == b'\n' {
                    p += 2;
                    saw_nl = true;
                } else if p < len && bytes[p] == b'\n' {
                    p += 1;
                    saw_nl = true;
                } else {
                    p = nl_start;
                    break;
                }
                while p < len && (bytes[p] == b' ' || bytes[p] == b'\t') {
                    p += 1;
                }
            }
            if saw_nl && p < len {
                if let Some(next_ch) = output[p..].chars().next() {
                    if is_cjk_or_fullwidth(next_ch) {
                        i = p;
                        continue;
                    }
                }
            }
        }
    }

    // Pass 2: `/[ \t]*(?:\r?\n[ \t]*)+/g` -> `' '`
    guard_regexes()
        .line_break_run
        .replace_all(&pass1, " ")
        .into_owned()
}

/// `tidyPolishOutput`, then `joinAddedLines` for `WritingContext::Coding` (as `clientAiPolish.ts` does).
pub(crate) fn clean_polish_output(output: &str, input: &str, context: WritingContext) -> String {
    let tidied = tidy_polish_output(output, input);
    if context == WritingContext::Coding {
        join_added_lines(&tidied, input)
    } else {
        tidied
    }
}

struct Tokens {
    words: HashSet<String>,
    cjk: HashSet<char>,
    digits: HashSet<String>,
}

fn extract_tokens(text: &str) -> Tokens {
    let mut words = HashSet::new();
    let mut cjk = HashSet::new();
    let mut digits = HashSet::new();

    let lower = js_to_lowercase(text);
    let lb = lower.as_bytes();
    let mut i = 0usize;
    while i < lb.len() {
        if lb[i].is_ascii_lowercase() {
            let start = i;
            while i < lb.len() && lb[i].is_ascii_lowercase() {
                i += 1;
            }
            if i - start >= 2 {
                words.insert(lower[start..i].to_string());
            }
        } else {
            i += 1;
        }
    }

    let tb = text.as_bytes();
    let mut j = 0usize;
    while j < tb.len() {
        if tb[j].is_ascii_digit() {
            let start = j;
            while j < tb.len() && tb[j].is_ascii_digit() {
                j += 1;
            }
            digits.insert(text[start..j].to_string());
        } else {
            j += 1;
        }
    }

    for ch in text.chars() {
        if matches!(ch as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF) {
            cjk.insert(ch);
        }
    }

    Tokens { words, cjk, digits }
}

fn has_token_overlap(
    in_tokens_base: &Tokens,
    out_tokens: &Tokens,
    vocabulary: &[VocabularyEntry],
) -> bool {
    let mut in_words = in_tokens_base.words.clone();
    let mut in_cjk = in_tokens_base.cjk.clone();
    let mut in_digits = in_tokens_base.digits.clone();

    for entry in vocabulary {
        if entry.matching != VocabularyMatch::Context {
            continue;
        }
        let term_tokens = extract_tokens(&entry.term);
        in_words.extend(term_tokens.words);
        in_cjk.extend(term_tokens.cjk);
        in_digits.extend(term_tokens.digits);
    }

    for c in &out_tokens.cjk {
        if in_cjk.contains(c) {
            return true;
        }
    }
    for d in &out_tokens.digits {
        if in_digits.contains(d) {
            return true;
        }
    }
    for w in &out_tokens.words {
        if in_words.contains(w) {
            return true;
        }
        if w.len() >= 4 {
            let stem = &w[..4];
            for iw in &in_words {
                if iw.starts_with(stem) || (iw.len() >= 4 && w.starts_with(&iw[..4])) {
                    return true;
                }
            }
        }
    }
    false
}

/// Port of `checkPolishPlausibility`.
pub(crate) fn check_polish_plausibility(
    input: &str,
    output: &str,
    vocabulary: &[VocabularyEntry],
) -> Result<(), &'static str> {
    let trimmed_in = js_trim(input);
    let trimmed_out = js_trim(output);
    if trimmed_out.is_empty() {
        return Err("empty");
    }
    if trimmed_in.is_empty() {
        return Err("empty");
    }

    if !trimmed_in.contains("```") && trimmed_out.contains("```") {
        return Err("code_fence");
    }

    for pattern in &guard_regexes().assistant_reply {
        if pattern.is_match(trimmed_out) && !pattern.is_match(trimmed_in) {
            return Err("assistant_reply");
        }
    }

    let in_len = trimmed_in.chars().count();
    let out_len = trimmed_out.chars().count();

    let max_allowed = ((in_len as f64 * 2.0).ceil() as usize).max(in_len + 25);
    if out_len > max_allowed {
        return Err("too_long");
    }

    if in_len >= 80 && out_len < ((in_len as f64 * 0.35).floor() as usize) {
        return Err("too_short");
    }
    if in_len >= 40 && out_len < ((in_len as f64 * 0.25).floor() as usize) {
        return Err("too_short");
    }

    let in_tokens = extract_tokens(trimmed_in);
    let out_tokens = extract_tokens(trimmed_out);
    let nontrivial_input = in_tokens.words.len() >= 3 || in_tokens.cjk.len() >= 5;
    let has_output_content =
        !out_tokens.words.is_empty() || !out_tokens.cjk.is_empty() || !out_tokens.digits.is_empty();
    if nontrivial_input
        && has_output_content
        && !has_token_overlap(&in_tokens, &out_tokens, vocabulary)
    {
        return Err("unrelated_answer");
    }

    Ok(())
}
