//! Post-processing transforms: Chinese script conversion, Chinese punctuation normalization,
//! ASR segmentation, Chinese number normalization, user replacements, trailing punctuation
//! stripping, and punctuation-to-space conversion.
//!
//! Ported from `textPostProcess.ts`, `textReplacement.ts`, `textSegmenter.ts`, and `chineseScript.ts`.

use crate::textproc::chinese_script::convert_chinese_script;
use crate::textproc::js::{format_js_number, is_js_whitespace, js_trim, js_truthy, utf16_len};
use crate::textproc::{ChineseScript, ReplacementRule, TextOptions};
use once_cell::sync::OnceCell;
use regex::{Captures, Regex};
use serde_json::Value;

// ── TextOptions::from_stored ──

pub(crate) fn text_options_from_stored(
    post_process: &Value,
    script: &Value,
    replacements: &Value,
) -> TextOptions {
    let mut auto_segment = false;
    let mut normalize_numbers = true;
    let mut strip_trailing_punctuation = false;
    let mut punctuation_to_space = false;

    if let Some(obj) = post_process.as_object() {
        if let Some(v) = obj.get("autoSegment") {
            auto_segment = js_truthy(v);
        }
        if let Some(v) = obj.get("normalizeNumbers") {
            normalize_numbers = js_truthy(v);
        }
        if let Some(v) = obj.get("stripTrailingPunctuation") {
            strip_trailing_punctuation = js_truthy(v);
        }
        if let Some(v) = obj.get("punctuationToSpace") {
            punctuation_to_space = js_truthy(v);
        }
    }

    let script_enum = match script.as_str() {
        Some("traditional") => ChineseScript::Traditional,
        _ => ChineseScript::Simplified,
    };

    let mut rules = Vec::new();
    if let Some(arr) = replacements.as_array() {
        for item in arr {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let enabled = obj.get("enabled").map_or(false, js_truthy);
            let from = obj
                .get("from")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let to = obj
                .get("to")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            rules.push(ReplacementRule { from, to, enabled });
        }
    }

    TextOptions {
        auto_segment,
        normalize_numbers,
        strip_trailing_punctuation,
        punctuation_to_space,
        script: script_enum,
        replacements: rules,
    }
}

// ── User replacements (textReplacement.ts) ──

pub(crate) fn apply_replacements(text: &str, rules: &[ReplacementRule]) -> String {
    let mut result = text.to_string();
    for rule in rules {
        if rule.enabled && !rule.from.is_empty() {
            result = result.replace(&rule.from, &rule.to);
        }
    }
    result
}

pub(crate) fn replace_before_ai(text: &str, rules: &[ReplacementRule]) -> String {
    let mut result = text.to_string();
    for rule in rules {
        if rule.enabled && !rule.from.is_empty() && !rule.to.contains(&rule.from) {
            result = result.replace(&rule.from, &rule.to);
        }
    }
    result
}

// ── Chinese punctuation width normalization ──

#[inline]
fn is_cjk_char(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF)
}

pub(crate) fn normalize_chinese_punctuation(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(text.len());
    let mut prev: Option<char> = None;
    for ch in text.chars() {
        let full = match ch {
            ',' => Some('，'),
            '?' => Some('？'),
            '!' => Some('！'),
            ';' => Some('；'),
            ':' => Some('：'),
            _ => None,
        };
        if let (Some(f), Some(p)) = (full, prev) {
            if is_cjk_char(p) {
                out.push(f);
            } else {
                out.push(ch);
            }
        } else {
            out.push(ch);
        }
        prev = Some(ch);
    }
    out
}

// ── ASR text segmenter (textSegmenter.ts) ──

const TOPIC_SHIFT_PHRASES: &[&str] = &[
    "第一个", "第二个", "第三个", "第四个", "第五个",
    "第一点", "第二点", "第三点",
    "第一,", "第二,", "第三,",
    "第一，", "第二，", "第三，",
    "首先", "其次",
    "另外呢", "另外,", "另外，", "另外就是", "另外我",
    "还有就是", "还有一个", "还有呢",
    "再就是", "再一个",
    "此外",
    "接下来",
    "最后呢", "最后,", "最后，", "最后就是",
    "总之", "总的来说",
];

const FILLER_THEN_SHIFT: &[&str] = &[
    "嗯，所以", "嗯，我觉得", "嗯，我发现",
    "嗯，现在", "嗯，目前", "嗯，如果",
    "嗯，这样", "嗯，还有", "嗯，另外",
    "呃，所以", "呃，我觉得", "呃，然后",
];

fn starts_with_any(text: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|p| text.starts_with(p))
}

pub(crate) fn segment_asr_text(text: &str) -> String {
    if text.is_empty() || utf16_len(text) < 40 {
        return text.to_string();
    }

    let mut segments: Vec<&str> = Vec::new();
    let mut current_start_byte = 0usize;
    let mut current_u16_len = 0usize;

    let mut i = 0usize;
    while i < text.len() {
        let ch = text[i..].chars().next().unwrap();
        let next_byte = i + ch.len_utf8();
        current_u16_len += ch.len_utf16();

        if !matches!(ch, '。' | '？' | '！') {
            i = next_byte;
            continue;
        }

        if next_byte >= text.len() {
            i = next_byte;
            continue;
        }

        let remaining = &text[next_byte..];
        if (current_u16_len >= 20 && starts_with_any(remaining, TOPIC_SHIFT_PHRASES))
            || (current_u16_len >= 60 && starts_with_any(remaining, FILLER_THEN_SHIFT))
            || current_u16_len >= 250
        {
            segments.push(&text[current_start_byte..next_byte]);
            current_start_byte = next_byte;
            current_u16_len = 0;
            i = next_byte;
            continue;
        }

        i = next_byte;
    }

    if current_start_byte < text.len() {
        segments.push(&text[current_start_byte..]);
    }

    segments.join("\n\n")
}

// ── Chinese number normalization (textPostProcess.ts) ──

#[inline]
fn cn_digit(c: char) -> Option<f64> {
    match c {
        '零' | '〇' => Some(0.0),
        '一' | '幺' => Some(1.0),
        '二' | '两' => Some(2.0),
        '三' => Some(3.0),
        '四' => Some(4.0),
        '五' => Some(5.0),
        '六' => Some(6.0),
        '七' => Some(7.0),
        '八' => Some(8.0),
        '九' => Some(9.0),
        _ => None,
    }
}

#[inline]
fn cn_small_unit(c: char) -> Option<f64> {
    match c {
        '十' => Some(10.0),
        '百' => Some(100.0),
        '千' => Some(1000.0),
        _ => None,
    }
}

#[inline]
fn cn_big_unit(c: char) -> Option<f64> {
    match c {
        '万' => Some(10000.0),
        '亿' => Some(100000000.0),
        _ => None,
    }
}

#[inline]
fn is_unit_char(c: char) -> bool {
    matches!(c, '十' | '百' | '千' | '万' | '亿')
}

#[inline]
fn is_digit_char(c: char) -> bool {
    cn_digit(c).is_some()
}

#[inline]
fn is_time_hour_char(c: char) -> bool {
    matches!(
        c,
        '零' | '一' | '二' | '两' | '三' | '四' | '五' | '六' | '七' | '八' | '九' | '十'
    )
}

#[inline]
fn is_digit_no_ten(c: char) -> bool {
    matches!(
        c,
        '零' | '一' | '二' | '两' | '三' | '四' | '五' | '六' | '七' | '八' | '九'
    )
}

fn is_integer_blacklist(s: &str) -> bool {
    matches!(
        s,
        "千万" | "万一" | "万万" | "千千万万" | "亿万" | "万千" | "十万八千"
    )
}

fn parse_chinese_integer(s: &str) -> Option<f64> {
    if s.is_empty() {
        return None;
    }
    let mut total = 0.0_f64;
    let mut section = 0.0_f64;
    let mut number = 0.0_f64;
    let mut last_unit = 0.0_f64;
    let mut saw_zero = false;
    let mut had_any = false;

    for ch in s.chars() {
        if let Some(d) = cn_digit(ch) {
            number = d;
            if ch == '零' || ch == '〇' {
                saw_zero = true;
            }
            had_any = true;
        } else if let Some(unit) = cn_small_unit(ch) {
            if number == 0.0 {
                number = 1.0;
            }
            section += number * unit;
            number = 0.0;
            last_unit = unit;
            had_any = true;
        } else if let Some(unit) = cn_big_unit(ch) {
            section += number;
            total += section * unit;
            section = 0.0;
            number = 0.0;
            last_unit = unit;
            saw_zero = false;
            had_any = true;
        } else {
            return None;
        }
    }

    if !had_any {
        return None;
    }
    if number != 0.0 && last_unit >= 10.0 && !saw_zero {
        section += number * (last_unit / 10.0);
        number = 0.0;
    }
    Some(total + section + number)
}

fn parse_number_expr(s: &str) -> Option<String> {
    let Some(dot_idx) = s.find('点') else {
        let n = parse_chinese_integer(s)?;
        return Some(format_js_number(n));
    };
    let int_part = &s[..dot_idx];
    let dec_part = &s[dot_idx + '点'.len_utf8()..];
    if dec_part.is_empty() {
        return None;
    }
    let int_val = if int_part.is_empty() {
        0.0
    } else {
        parse_chinese_integer(int_part)?
    };
    let mut dec = String::with_capacity(dec_part.len());
    for ch in dec_part.chars() {
        let d = cn_digit(ch)?;
        dec.push((b'0' + (d as u8)) as char);
    }
    Some(format!("{}.{dec}", format_js_number(int_val)))
}

fn valid_hour(s: &str) -> Option<f64> {
    if s.chars().count() > 1 && !s.contains('十') {
        return None;
    }
    let h = parse_chinese_integer(s)?;
    if !(0.0..=24.0).contains(&h) {
        return None;
    }
    Some(h)
}

fn maybe_space(src: &str, offset_byte: usize, replacement: &str) -> String {
    let needs_space = src[..offset_byte]
        .chars()
        .next_back()
        .map_or(false, |c| c.is_ascii_alphabetic());
    if needs_space {
        format!(" {replacement}")
    } else {
        replacement.to_string()
    }
}

struct NumberRegexes {
    percent: Regex,
    fraction: Regex,
    decimal: Regex,
    integer: Regex,
}

static NUMBER_REGEXES: OnceCell<NumberRegexes> = OnceCell::new();

fn number_regexes() -> &'static NumberRegexes {
    NUMBER_REGEXES.get_or_init(|| {
        const NUM_CHARS: &str = "零〇一二两三四五六七八九十百千万亿幺";
        const DIGIT_CHARS: &str = "零〇一二两三四五六七八九幺";
        NumberRegexes {
            percent: Regex::new(&format!("百分之([{NUM_CHARS}点]+)")).unwrap(),
            fraction: Regex::new(&format!("([{NUM_CHARS}]+)分之([{NUM_CHARS}]+)")).unwrap(),
            decimal: Regex::new(&format!("([{NUM_CHARS}]+)((?:点[{DIGIT_CHARS}]+)+)")).unwrap(),
            integer: Regex::new(&format!("[{NUM_CHARS}]+")).unwrap(),
        }
    })
}

const TIME_OF_DAY_PREFIXES: &[&str] = &[
    "凌晨", "清晨", "早晨", "早上", "上午", "中午", "下午", "傍晚", "晚上", "夜里", "半夜",
    "今早", "今晚", "明早", "明晚", "昨晚",
];

/// Pass 2.5a scanner:
/// `([TIME_HOUR]+)点(半|[TIME_MIN]+分(?!之)|[DIGITS_NO_TEN]*十[DIGITS_NO_TEN]*)`
fn replace_time_compound(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut i = 0usize;
    let dot_len = '点'.len_utf8();
    let ban_len = '半'.len_utf8();
    let fen_len = '分'.len_utf8();
    let ten_len = '十'.len_utf8();

    while i < src.len() {
        let ch = src[i..].chars().next().unwrap();
        if !is_time_hour_char(ch) {
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        // Greedy [TIME_HOUR]+
        let hour_start = i;
        let mut p = i;
        while p < src.len() {
            let c = src[p..].chars().next().unwrap();
            if is_time_hour_char(c) {
                p += c.len_utf8();
            } else {
                break;
            }
        }
        let hour_end = p;
        if !src[hour_end..].starts_with('点') {
            out.push_str(&src[hour_start..hour_end]);
            i = hour_end;
            continue;
        }
        let after_dot = hour_end + dot_len;

        // Try the 3 alternatives in exact JS regex order:
        // 1. 半
        let tail_end = if src[after_dot..].starts_with('半') {
            Some(after_dot + ban_len)
        } else {
            // 2. [TIME_MIN]+分(?!之)
            let mut q = after_dot;
            while q < src.len() {
                let c = src[q..].chars().next().unwrap();
                if is_time_hour_char(c) {
                    q += c.len_utf8();
                } else {
                    break;
                }
            }
            let alt2 = if q > after_dot
                && src[q..].starts_with('分')
                && !src[q + fen_len..].starts_with('之')
            {
                Some(q + fen_len)
            } else {
                None
            };

            if alt2.is_some() {
                alt2
            } else {
                // 3. [DIGITS_NO_TEN]*十[DIGITS_NO_TEN]*
                let mut r = after_dot;
                while r < src.len() {
                    let c = src[r..].chars().next().unwrap();
                    if is_digit_no_ten(c) {
                        r += c.len_utf8();
                    } else {
                        break;
                    }
                }
                if src[r..].starts_with('十') {
                    r += ten_len;
                    while r < src.len() {
                        let c = src[r..].chars().next().unwrap();
                        if is_digit_no_ten(c) {
                            r += c.len_utf8();
                        } else {
                            break;
                        }
                    }
                    Some(r)
                } else {
                    None
                }
            }
        };

        let Some(match_end) = tail_end else {
            out.push_str(&src[hour_start..after_dot]);
            i = after_dot;
            continue;
        };

        let full_match = &src[hour_start..match_end];
        let hour_str = &src[hour_start..hour_end];
        let tail = &src[after_dot..match_end];

        let replacement = if let Some(hour) = valid_hour(hour_str) {
            let hour_fmt = format_js_number(hour);
            if tail == "半" {
                Some(format!("{hour_fmt}点半"))
            } else if let Some(min_str) = tail.strip_suffix('分') {
                parse_chinese_integer(min_str)
                    .filter(|&m| (0.0..=59.0).contains(&m))
                    .map(|m| format!("{hour_fmt}点{}分", format_js_number(m)))
            } else {
                parse_chinese_integer(tail)
                    .filter(|&m| (0.0..=59.0).contains(&m))
                    .map(|m| format!("{hour_fmt}点{}", format_js_number(m)))
            }
        } else {
            None
        };

        match replacement {
            Some(rep) => out.push_str(&rep),
            None => out.push_str(full_match),
        }
        i = match_end;
    }

    out
}

/// Pass 2.5b scanner:
/// `([TIME_HOUR]+)点(?![DIGIT_CHARS点])`
fn replace_time_oclock(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut i = 0usize;
    let dot_len = '点'.len_utf8();

    while i < src.len() {
        let ch = src[i..].chars().next().unwrap();
        if !is_time_hour_char(ch) {
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        let hour_start = i;
        let mut p = i;
        while p < src.len() {
            let c = src[p..].chars().next().unwrap();
            if is_time_hour_char(c) {
                p += c.len_utf8();
            } else {
                break;
            }
        }
        let hour_end = p;
        if !src[hour_end..].starts_with('点') {
            out.push_str(&src[hour_start..hour_end]);
            i = hour_end;
            continue;
        }
        let match_end = hour_end + dot_len;
        let next_ch = src[match_end..].chars().next();
        if next_ch.map_or(false, |c| is_digit_char(c) || c == '点') {
            out.push_str(&src[hour_start..match_end]);
            i = match_end;
            continue;
        }

        let hour_str = &src[hour_start..hour_end];
        if let Some(hour) = valid_hour(hour_str) {
            let has_ten = hour_str.contains('十');
            let has_clock = next_ch == Some('钟');
            let prefix = &src[..hour_start];
            let has_time_prefix = TIME_OF_DAY_PREFIXES.iter().any(|p| prefix.ends_with(p));
            if has_ten || has_clock || has_time_prefix {
                let rep = format!("{}点", format_js_number(hour));
                out.push_str(&maybe_space(src, hour_start, &rep));
                i = match_end;
                continue;
            }
        }

        out.push_str(&src[hour_start..match_end]);
        i = match_end;
    }

    out
}

pub(crate) fn convert_chinese_numbers(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let rx = number_regexes();

    // 1. 百分之X → X%
    let s1 = rx
        .percent
        .replace_all(text, |caps: &Captures| {
            let m = caps.get(0).unwrap();
            let expr = caps.get(1).unwrap().as_str();
            match parse_number_expr(expr) {
                Some(val) => maybe_space(text, m.start(), &format!("{val}%")),
                None => m.as_str().to_string(),
            }
        })
        .into_owned();

    // 2. X分之Y → Y/X
    let s2 = rx
        .fraction
        .replace_all(&s1, |caps: &Captures| {
            let m = caps.get(0).unwrap().as_str();
            let a = caps.get(1).unwrap().as_str();
            let b = caps.get(2).unwrap().as_str();
            match (parse_chinese_integer(a), parse_chinese_integer(b)) {
                (Some(av), Some(bv)) => format!("{}/{}", format_js_number(bv), format_js_number(av)),
                _ => m.to_string(),
            }
        })
        .into_owned();

    // 2.5a & 2.5b: time expressions
    let s25a = replace_time_compound(&s2);
    let s25b = replace_time_oclock(&s25a);

    // 3. 小数 / 多段点分数字
    let s3 = rx
        .decimal
        .replace_all(&s25b, |caps: &Captures| {
            let m = caps.get(0).unwrap();
            let intp = caps.get(1).unwrap().as_str();
            let rest = caps.get(2).unwrap().as_str();
            if let Some(after) = s25b[m.end()..].chars().next() {
                if matches!(after, '十' | '百' | '千' | '万' | '亿' | '分' | '时' | '点' | '刻' | '秒') {
                    return m.as_str().to_string();
                }
            }
            let Some(int_val) = parse_chinese_integer(intp) else {
                return m.as_str().to_string();
            };
            let mut out = format_js_number(int_val);
            for g in rest.split('点').filter(|g| !g.is_empty()) {
                out.push('.');
                for ch in g.chars() {
                    if let Some(d) = cn_digit(ch) {
                        out.push((b'0' + (d as u8)) as char);
                    }
                }
            }
            maybe_space(&s25b, m.start(), &out)
        })
        .into_owned();

    // 4. 结构化整数
    rx.integer
        .replace_all(&s3, |caps: &Captures| {
            let m = caps.get(0).unwrap();
            let s = m.as_str();
            if s.chars().count() < 2
                || !s.chars().any(is_unit_char)
                || is_integer_blacklist(s)
            {
                return s.to_string();
            }
            match parse_chinese_integer(s) {
                Some(val) => maybe_space(&s3, m.start(), &format_js_number(val)),
                None => s.to_string(),
            }
        })
        .into_owned()
}

// ── Trailing punctuation stripping & punctuation-to-space ──

#[inline]
fn is_trailing_strip_char(c: char) -> bool {
    is_js_whitespace(c)
        || matches!(
            c,
            '。' | '．'
                | '.'
                | '，'
                | ','
                | '、'
                | '；'
                | ';'
                | '：'
                | ':'
                | '！'
                | '!'
                | '？'
                | '?'
                | '…'
                | '⋯'
                | '～'
                | '~'
                | '—'
                | '－'
        )
}

pub(crate) fn strip_trailing_punctuation(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    text.split('\n')
        .map(|line| line.trim_end_matches(is_trailing_strip_char))
        .collect::<Vec<_>>()
        .join("\n")
}

#[inline]
fn is_punc_to_space_char(c: char) -> bool {
    matches!(
        c,
        '，' | '。'
            | '、'
            | '；'
            | '：'
            | '！'
            | '？'
            | '…'
            | '⋯'
            | '"'
            | '\''
            | '‘'
            | '’'
            | '“'
            | '”'
            | '（'
            | '）'
            | '《'
            | '》'
            | '〈'
            | '〉'
            | '「'
            | '」'
            | '『'
            | '』'
            | '【'
            | '】'
            | '—'
            | '－'
            | '~'
            | '～'
            | '·'
            | '!'
            | '?'
            | ','
            | ';'
            | ':'
            | '`'
            | '('
            | ')'
            | '['
            | ']'
            | '{'
            | '}'
            | '<'
            | '>'
            | '_'
            | '='
            | '+'
            | '|'
            | '\\'
            | '@'
            | '#'
            | '^'
            | '&'
            | '*'
            | '-'
    )
}

pub(crate) fn replace_punctuation_with_space(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }

    // Step 1: replace `(?<!\d)\.(?!\d)` and punctuation chars with `' '`
    let mut step1 = String::with_capacity(text.len());
    let mut iter = text.chars().peekable();
    let mut prev: Option<char> = None;
    while let Some(ch) = iter.next() {
        if ch == '.' {
            let prev_digit = prev.map_or(false, |p| p.is_ascii_digit());
            let next_digit = iter.peek().map_or(false, |&n| n.is_ascii_digit());
            if !prev_digit && !next_digit {
                step1.push(' ');
            } else {
                step1.push('.');
            }
        } else if is_punc_to_space_char(ch) {
            step1.push(' ');
        } else {
            step1.push(ch);
        }
        prev = Some(ch);
    }

    // Step 2: `.replace(/[^\S\n]+/g, ' ')` (any JS whitespace except '\n')
    let mut step2 = String::with_capacity(step1.len());
    let mut in_ws = false;
    for ch in step1.chars() {
        if ch != '\n' && is_js_whitespace(ch) {
            if !in_ws {
                step2.push(' ');
                in_ws = true;
            }
        } else {
            step2.push(ch);
            in_ws = false;
        }
    }

    // Step 3: `.replace(/ *\n */g, '\n')`
    let mut step3 = String::with_capacity(step2.len());
    let bytes = step2.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            while step3.ends_with(' ') {
                step3.pop();
            }
            step3.push('\n');
            i += 1;
            while i < bytes.len() && bytes[i] == b' ' {
                i += 1;
            }
        } else {
            let ch = step2[i..].chars().next().unwrap();
            step3.push(ch);
            i += ch.len_utf8();
        }
    }

    // Step 4: `.trim()` (JS trim)
    js_trim(&step3).to_string()
}

// ── Main entry point: applyTextTransforms ──

pub(crate) fn apply_text_transforms(text: &str, options: &TextOptions, raw_asr: bool) -> String {
    if text.is_empty() {
        return String::new();
    }
    let own_format = raw_asr;
    let mut result = text.to_string();

    if options.script == ChineseScript::Simplified {
        result = convert_chinese_script(&result, ChineseScript::Simplified);
    }
    if own_format {
        result = normalize_chinese_punctuation(&result);
    }
    if options.auto_segment && own_format {
        result = segment_asr_text(&result);
    }
    if options.normalize_numbers && own_format {
        result = convert_chinese_numbers(&result);
    }
    if options.script == ChineseScript::Traditional {
        result = convert_chinese_script(&result, ChineseScript::Traditional);
    }
    result = apply_replacements(&result, &options.replacements);
    if options.strip_trailing_punctuation && own_format {
        result = strip_trailing_punctuation(&result);
    }
    if options.punctuation_to_space && own_format {
        result = replace_punctuation_with_space(&result);
    }
    result
}
