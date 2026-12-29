//! Helpers that reproduce JavaScript string, whitespace, UTF-16, number, and JSON semantics.

use serde::Serialize;
use serde_json::Value;

/// ECMAScript `WhiteSpace` + `LineTerminator` character set (for inside `[...]` / `[^...]`).
pub(crate) const JS_WS_CHARS: &str =
    r"\t\n\x0B\x0C\r \u{00A0}\u{1680}\u{2000}-\u{200A}\u{2028}\u{2029}\u{202F}\u{205F}\u{3000}\u{FEFF}";

/// Matches JavaScript `\s` and `String.prototype.trim()` whitespace.
/// Note: differs from Rust `char::is_whitespace()` (`U+0085` is NOT JS whitespace; `U+FEFF` IS).
#[inline]
pub(crate) fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{0009}'..='\u{000D}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
            | '\u{FEFF}'
    )
}

#[inline]
pub(crate) fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_whitespace)
}

#[inline]
pub(crate) fn js_trim_start(s: &str) -> &str {
    s.trim_start_matches(is_js_whitespace)
}

#[inline]
pub(crate) fn js_trim_end(s: &str) -> &str {
    s.trim_end_matches(is_js_whitespace)
}

/// JavaScript `String.prototype.toLowerCase()`.
#[inline]
pub(crate) fn js_to_lowercase(s: &str) -> String {
    s.to_lowercase()
}

/// JavaScript `str.length` (UTF-16 code unit count).
#[inline]
pub(crate) fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// Equivalent to `dropHalfCharacters(s.slice(0, max_u16))` on valid UTF-8 strings.
pub(crate) fn slice_utf16_prefix_drop_half(s: &str, max_u16: usize) -> &str {
    let mut used = 0usize;
    let mut byte_end = 0usize;
    for ch in s.chars() {
        let w = ch.len_utf16();
        if used + w > max_u16 {
            break;
        }
        used += w;
        byte_end += ch.len_utf8();
    }
    &s[..byte_end]
}

/// Equivalent to `dropHalfCharacters(s.slice(-max_u16))` on valid UTF-8 strings.
pub(crate) fn slice_utf16_suffix_drop_half(s: &str, max_u16: usize) -> &str {
    let mut used = 0usize;
    let mut byte_start = s.len();
    for ch in s.chars().rev() {
        let w = ch.len_utf16();
        if used + w > max_u16 {
            break;
        }
        used += w;
        byte_start -= ch.len_utf8();
    }
    &s[byte_start..]
}

/// JavaScript `Boolean(value)` truthiness for JSON values.
pub(crate) fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|x| x != 0.0 && !x.is_nan()).unwrap_or(false),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// Equivalent to `JSON.stringify(value).replace(/</g, '\\u003c').replace(/>/g, '\\u003e').replace(/&/g, '\\u0026')`.
pub(crate) fn escape_json_data<T: Serialize>(value: &T) -> String {
    let raw = serde_json::to_string(value).unwrap_or_else(|_| "null".to_string());
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            _ => out.push(ch),
        }
    }
    out
}

/// Equivalent to JS `String(n)` for non-negative integer-valued `f64` produced by `parseChineseInteger`.
pub(crate) fn format_js_number(n: f64) -> String {
    if n.is_nan() {
        return "NaN".to_string();
    }
    if n.is_infinite() {
        return if n.is_sign_negative() {
            "-Infinity".to_string()
        } else {
            "Infinity".to_string()
        };
    }
    if n == 0.0 {
        return "0".to_string();
    }
    let abs = n.abs();
    if abs < 1e21 && n.fract() == 0.0 {
        format!("{n:.0}")
    } else if abs >= 1e21 {
        let s = format!("{n:e}");
        if let Some(pos) = s.find('e') {
            let (mantissa, exp) = s.split_at(pos + 1);
            if exp.starts_with('-') || exp.starts_with('+') {
                s
            } else {
                format!("{mantissa}+{exp}")
            }
        } else {
            s
        }
    } else {
        format!("{n}")
    }
}
