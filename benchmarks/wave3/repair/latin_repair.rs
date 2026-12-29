//! Conditional Latin repair for SenseVoice. Candidate: not part of the app yet, see README.md.
//!
//! The first pass (ITN on) is authoritative. [`suspects`] finds Latin words that look damaged; only then is a second
//! pass (ITN off) worth its time, and [`repair`] may change those words and nothing else. [`conditional`] adds the
//! time limit and the fallback: whatever goes wrong, the first pass is the result.
//!
//! Same rules as `repair.py`. Std only: `rustc --edition 2021 --test latin_repair.rs`.

use std::time::Duration;

const MAX_TOKENS: usize = 400;
const ONSETS: &str = " bl br ch cl cr dr dw fl fr gh gl gn gr kl kn kr ll ph pl pr ps qu rh sc sh sk sl sm sn sp sq st sv sw th tr ts tw vl wh wr ";
/// Changing one of these changes a value or a date.
const VALUES: &str = " zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen \
sixteen seventeen eighteen nineteen twenty thirty forty fifty sixty seventy eighty ninety hundred thousand million \
billion trillion first second third fourth fifth sixth seventh eighth ninth tenth half quarter dozen percent january \
february march april may june july august september october november december monday tuesday wednesday thursday friday \
saturday sunday am pm dollar dollars cent cents euro euros pound pounds yuan rmb yen usd eur gbp cny jpy hkd ";
/// Endings that make another valid word of the same one ("not": can, cannot). The first pass keeps its own form.
const ENDINGS: [&str; 11] = ["s", "es", "d", "ed", "r", "er", "ing", "ly", "n", "en", "not"];

fn listed(list: &str, w: &str) -> bool {
    list.contains(&format!(" {w} "))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind { Latin, Number, Other }

/// `start..end` are byte offsets.
#[derive(Clone, Copy, Debug)]
struct Tok<'a> { start: usize, end: usize, text: &'a str, kind: Kind }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason { Stutter, Shape, Embedded, ShortName }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suspect<'a> { pub start: usize, pub word: &'a str, pub reason: Reason }

fn is_cjk(c: char) -> bool { ('\u{3400}'..='\u{9fff}').contains(&c) }
fn is_latin(c: char) -> bool { c.is_ascii_alphabetic() || ('\u{c0}'..='\u{24f}').contains(&c) }
fn first_char(s: &str) -> char { s.chars().next().unwrap_or(' ') }
fn is_vowel(b: u8) -> bool { b"aeiouy".contains(&b) }

fn tokenize(text: &str) -> Vec<Tok<'_>> {
    let at: Vec<(usize, char)> = text.char_indices().collect();
    let pos = |i: usize| at.get(i).map_or(text.len(), |x| x.0);
    // A run of `part`, continued over a single `joint` when another run follows.
    let run = |mut i: usize, part: fn(char) -> bool, joint: &[char]| loop {
        while i < at.len() && part(at[i].1) { i += 1; }
        if i + 1 < at.len() && joint.contains(&at[i].1) && part(at[i + 1].1) { i += 1; } else { return i }
    };
    let (mut out, mut i) = (Vec::new(), 0);
    while i < at.len() {
        let c = at[i].1;
        let (kind, end) = if is_latin(c) {
            (Kind::Latin, run(i, is_latin, &['\'', '’']))
        } else if c.is_ascii_digit() {
            (Kind::Number, run(i, |c| c.is_ascii_digit(), &['.', ',']))
        } else if c.is_alphanumeric() {
            (Kind::Other, i + 1)
        } else {
            i += 1;
            continue;
        };
        out.push(Tok { start: pos(i), end: pos(end), text: &text[pos(i)..pos(end)], kind });
        i = end;
    }
    out
}

/// Something of 3+ letters said twice, with at most one letter between: emergencyency, parentsent.
fn repeated(w: &[u8]) -> bool {
    (3..=w.len() / 2).any(|n| (0..=w.len() - 2 * n).any(|i| {
        let v = &w[i..i + n];
        &w[i + n..i + 2 * n] == v || (i + 2 * n + 1 == w.len() && &w[i + n + 1..] == v)
    }))
}

/// Ends in the same 2+ letters twice: oathth.
fn echoes(w: &[u8]) -> bool {
    let l = w.len();
    (2..=l / 2).any(|n| w[l - n..] == w[l - 2 * n..l - n])
}

/// Letters English does not put together. Meant for words, not for acronyms.
fn misshapen(word: &str) -> bool {
    let (low, raw) = (word.to_ascii_lowercase(), word.as_bytes());
    let (w, l) = (low.as_bytes(), low.len());
    if l < 2 || !w.iter().all(u8::is_ascii_alphabetic) { return false }
    if !w.iter().any(|b| is_vowel(*b)) { return l >= 3 }
    if !is_vowel(w[0]) && !is_vowel(w[1]) && !listed(ONSETS, &low[..2]) { return true }
    if w[0] == w[1] && w[0] != b'l' { return true }
    if w[l - 1] == w[l - 2] && !b"lsfzeo".contains(&w[l - 1]) && l > 4 { return true }
    // a doubled consonant is followed by a vowel, or by l or r (battle, attract); a capital inside the pair is a seam
    (1..l - 1).any(|i| {
        w[i] == w[i + 1] && !is_vowel(w[i])
            && (raw[i].is_ascii_uppercase() != raw[i + 1].is_ascii_uppercase()
                || w.get(i + 2).is_some_and(|b| !is_vowel(*b) && !b"lrsnmfwh".contains(b)))
    })
}

/// Part of something longer that is not prose: 35mm, v0.4, a.b, a@b, snake_case, x-ray, C:\dir.
fn glued(text: &str, t: &Tok) -> bool {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
    let (mut back, mut fwd) = (text[..t.start].chars().rev(), text[t.end..].chars());
    let (b1, b2, a1, a2) = (back.next(), back.next(), fwd.next(), fwd.next());
    let joint = |c: Option<char>| c.is_some_and(|c| ".-:+&".contains(c));
    b1.is_some_and(|c| "0123456789$€£¥#@_/\\".contains(c))
        || a1.is_some_and(|c| "0123456789@_/\\+".contains(c))
        || (joint(b1) && word(b2))
        || (joint(a1) && word(a2))
}

/// Words of the first pass that look damaged. None: no second pass.
pub fn suspects(text: &str) -> Vec<Suspect<'_>> {
    find_suspects(text, &tokenize(text))
}

fn find_suspects<'a>(text: &'a str, toks: &[Tok<'a>]) -> Vec<Suspect<'a>> {
    let mut out = Vec::new();
    if toks.len() > MAX_TOKENS { return out }
    for (i, t) in toks.iter().enumerate() {
        let (w, l) = (t.text, t.text.len());
        let low = w.to_ascii_lowercase();
        if t.kind != Kind::Latin || !w.bytes().all(|b| b.is_ascii_alphabetic()) || listed(VALUES, &low) || glued(text, t) {
            continue;
        }
        let chinese = i.checked_sub(1).and_then(|p| toks.get(p)).into_iter().chain(toks.get(i + 1)).any(|b| is_cjk(first_char(b.text)));
        let upper = w.bytes().filter(u8::is_ascii_uppercase).count();
        let reason = if upper == l && l >= 2 {
            // An acronym is kept, unless it is so short that a letter may be missing and Chinese surrounds it.
            if l != 2 || !chinese { continue }
            Reason::Embedded
        } else if repeated(low.as_bytes()) {
            Reason::Stutter
        } else if misshapen(w) {
            Reason::Shape
        } else if chinese && upper == 0 {
            Reason::Embedded
        } else if (2..=4).contains(&l) && upper == 1 && w.as_bytes()[0].is_ascii_uppercase() && i > 0
            && !text[toks[i - 1].end..t.start].contains(['.', '!', '?', '。', '！', '？', ':', '：', '\n'])
        {
            Reason::ShortName
        } else {
            continue;
        };
        out.push(Suspect { start: t.start, word: w, reason });
    }
    out
}

fn lev(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let replaced = diagonal + usize::from(x != *y);
            diagonal = row[j + 1];
            row[j + 1] = replaced.min(row[j] + 1).min(diagonal + 1);
        }
    }
    row[b.len()]
}

struct Word { text: String, kind: Kind, spelled: bool }

/// "a p i" is one word.
fn spelled(toks: &[Tok]) -> Vec<Word> {
    let (mut out, mut i) = (Vec::new(), 0);
    while i < toks.len() {
        let n = toks[i..].iter().take_while(|t| t.kind == Kind::Latin && t.text.len() == 1).count();
        let end = i + if n >= 2 { n } else { 1 };
        let text = toks[i..end].iter().map(|t| t.text).collect::<String>().to_lowercase();
        out.push(Word { text, kind: toks[i].kind, spelled: n >= 2 });
        i = end;
    }
    out
}

/// For each word of `a` its counterpart in `b`. Words pair with words, characters with characters.
fn align(a: &[Word], b: &[Word]) -> Vec<Option<usize>> {
    const GAP: usize = 10;
    const NEVER: usize = 1_000_000;
    let sub = |x: &Word, y: &Word| {
        if x.kind != y.kind {
            NEVER
        } else if x.text == y.text {
            0
        } else if x.kind == Kind::Latin {
            4 + 14 * lev(&x.text, &y.text) / x.text.chars().count().max(y.text.chars().count())
        } else {
            15
        }
    };
    let (n, m) = (a.len(), b.len());
    let mut cost = vec![vec![0usize; m + 1]; n + 1];
    for i in 0..=n {
        for j in 0..=m {
            if i + j == 0 { continue }
            let mut best = NEVER;
            if i > 0 && j > 0 { best = best.min(cost[i - 1][j - 1] + sub(&a[i - 1], &b[j - 1])) }
            if i > 0 { best = best.min(cost[i - 1][j] + GAP) }
            if j > 0 { best = best.min(cost[i][j - 1] + GAP) }
            cost[i][j] = best;
        }
    }
    let mut out = vec![None; n];
    let (mut i, mut j) = (n, m);
    while i > 0 && j > 0 {
        if cost[i][j] == cost[i - 1][j - 1] + sub(&a[i - 1], &b[j - 1]) {
            i -= 1;
            j -= 1;
            out[i] = Some(j);
        } else if cost[i][j] == cost[i - 1][j] + GAP {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    out
}

/// Is `y` (second pass) the undamaged form of `x` (first pass, ASCII letters)?
fn better(x: &str, y: &Word, reason: Reason) -> bool {
    let (low, yt) = (x.to_ascii_lowercase(), y.text.as_str());
    let (w, l) = (low.as_str(), x.len());
    if w == yt || listed(VALUES, yt) || !yt.bytes().all(|b| b.is_ascii_alphabetic()) { return false }
    if l >= 2 && x.bytes().all(|b| b.is_ascii_uppercase()) {
        return y.spelled && yt.len() == l + 1 && yt.starts_with(w);
    }
    if y.spelled || yt.len() < 3 || misshapen(yt) || repeated(yt.as_bytes()) { return false }
    if yt.len() < l {
        // something was said twice: take out one run of letters, never the start
        let k = l - yt.len();
        return matches!(reason, Reason::Stutter | Reason::Shape)
            && !echoes(yt.as_bytes())
            && (1..=yt.len()).any(|p| w[..p] == yt[..p] && w[p + k..] == yt[p..]);
    }
    if w.as_bytes()[0] != yt.as_bytes()[0] { return false }
    if let Some(rest) = yt.strip_prefix(w) {
        return w != "a" && w != "i" && (!ENDINGS.contains(&rest) || yt.ends_with("ss")); // cut off
    }
    // the second pass stuttered too; a short capitalised word is a sign of a cut, not of anything else
    if echoes(yt.as_bytes()) || reason == Reason::ShortName { return false }
    let mut rest = yt.bytes();
    if w.bytes().all(|b| rest.any(|c| c == b)) {
        return yt.len() - l <= 2 && l >= 3; // letters lost inside
    }
    reason == Reason::Shape && l >= 4 && 2 * lev(w, yt) <= yt.len()
}

/// `y` with the capitals of `x`.
fn cased(x: &str, y: &str) -> String {
    let upper = |s: &str| s.bytes().filter(u8::is_ascii_uppercase).count();
    if x.len() >= 2 && upper(x) == x.len() { return y.to_ascii_uppercase() }
    if y.len() < x.len() {
        let k = x.len() - y.len();
        let mut best = String::new();
        for p in 1..=y.len() {
            let cut = format!("{}{}", &x[..p], &x[p + k..]);
            if cut.eq_ignore_ascii_case(y) && (best.is_empty() || upper(&cut) > upper(&best)) { best = cut }
        }
        return best;
    }
    let mut left = x.chars().peekable();
    y.chars()
        .map(|c| match left.next_if(|l| l.eq_ignore_ascii_case(&c)) {
            Some(l) if l.is_ascii_uppercase() => c.to_ascii_uppercase(),
            _ => c,
        })
        .collect()
}

/// `first` with its suspect words replaced where `second` supports it. Anything doubtful returns `first`.
pub fn repair(first: &str, second: &str) -> String {
    let (ta, tb) = (tokenize(first), tokenize(second));
    let found = find_suspects(first, &ta);
    if found.is_empty() || tb.is_empty() || tb.len() > MAX_TOKENS { return first.into() }
    let foreign = |ts: &[Tok]| ts.iter().any(|t| t.kind == Kind::Other && !is_cjk(first_char(t.text)));
    if foreign(&tb) && !foreign(&ta) { return first.into() }
    let a: Vec<Word> = ta.iter().map(|t| Word { text: t.text.to_lowercase(), kind: t.kind, spelled: false }).collect();
    let b = spelled(&tb);
    let pair = align(&a, &b);
    let suspect = |t: &Tok| found.iter().find(|s| s.start == t.start);
    let acronym = |t: &Tok| t.text.chars().any(char::is_uppercase) && !t.text.chars().any(char::is_lowercase);
    // The two passes must be about the same words: numbers are written differently, suspects are in question.
    let same: Vec<bool> = (0..a.len())
        .map(|i| pair[i].is_some_and(|j| b[j].text == a[i].text || (b[j].spelled && acronym(&ta[i]))))
        .collect();
    let judged: Vec<bool> = (0..a.len()).filter(|&i| a[i].kind != Kind::Number && suspect(&ta[i]).is_none()).map(|i| same[i]).collect();
    let agreed = judged.iter().filter(|s| **s).count();
    if 10 * agreed < 7 * judged.len() || (judged.is_empty() && a.len() != b.len()) { return first.into() }
    let (mut out, mut at) = (String::with_capacity(first.len() + 16), 0);
    for (i, t) in ta.iter().enumerate() {
        let (Some(s), Some(j)) = (suspect(t), pair[i]) else { continue };
        if !better(t.text, &b[j], s.reason) { continue }
        // A neighbour both passes agree on pins the position (the ends of the text count).
        let left = if i == 0 { j == 0 } else { j > 0 && pair[i - 1] == Some(j - 1) && same[i - 1] };
        let right = if i + 1 == a.len() { j + 1 == b.len() } else { pair[i + 1] == Some(j + 1) && same[i + 1] };
        if !(left || right) { continue }
        out.push_str(&first[at..t.start]);
        out.push_str(&cased(t.text, &b[j].text));
        at = t.end;
    }
    out.push_str(&first[at..]);
    out
}

/// Time limits for the second pass. SenseVoice looks at its cancel token only before it starts, so a pass that has
/// begun runs to its end: the limit has to be kept by not starting. The first pass over the same audio is the estimate.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Most time the second pass may add after the stop key.
    pub after_key: Duration,
    /// Longest pass to start in a pause. If the key comes right after the start, the user waits for all of it.
    pub in_pause: Duration,
}

impl Limits {
    /// `since_key`: time since the stop key, None while still recording.
    pub fn admits(&self, first_pass: Duration, since_key: Option<Duration>) -> bool {
        // decode times spread by about a fifth around their middle
        let expected = first_pass + first_pass / 5;
        match since_key {
            None => expected <= self.in_pause,
            Some(gone) => gone + expected <= self.after_key,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome { NoSuspects, NoTime, Failed, Stale, Unchanged, Repaired }

/// The whole decision for one chunk. Never fails: every way out but `Repaired` returns `first` as it was.
/// `stale` says that nobody wants the result any more (Esc, or a newer session); it is asked before and after the pass.
pub fn conditional<E>(
    first: String,
    admits: impl FnOnce() -> bool,
    stale: impl Fn() -> bool,
    second_pass: impl FnOnce() -> Result<String, E>,
) -> (String, Outcome) {
    if suspects(&first).is_empty() { return (first, Outcome::NoSuspects) }
    if stale() { return (first, Outcome::Stale) }
    if !admits() { return (first, Outcome::NoTime) }
    let Ok(second) = second_pass() else { return (first, Outcome::Failed) };
    if stale() { return (first, Outcome::Stale) }
    let text = repair(&first, &second);
    let outcome = if text == first { Outcome::Unchanged } else { Outcome::Repaired };
    (text, outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// The words that may change, taken out: what is left must stay the same.
    fn frame(text: &str) -> String {
        let (mut out, mut at) = (String::new(), 0);
        for t in tokenize(text).iter().filter(|t| t.kind == Kind::Latin) {
            out += &text[at..t.start];
            out.push('\u{1}');
            at = t.end;
        }
        out + &text[at..]
    }

    fn check(name: &str, first: &str, second: &str, want: &str) {
        let got = repair(first, second);
        assert_eq!(got, want, "{name}");
        assert_eq!(frame(&got), frame(first), "{name}: something other than a word changed");
    }

    #[test]
    fn shared_cases() {
        let mut n = 0;
        for line in include_str!("cases.tsv").lines().filter(|l| !l.starts_with('#')) {
            let c: Vec<&str> = line.split('\t').collect();
            check(c[0], c[1], c[2], c[3]);
            assert_eq!(suspects(c[1]).iter().map(|s| s.word).collect::<Vec<_>>().join(","), c[4], "{}", c[0]);
            n += 1;
        }
        assert!(n > 35);
    }

    /// Pairs and results written by `score.py --pairs FILE`: benchmark transcripts and random damage.
    #[test]
    fn agrees_with_python() {
        let Ok(path) = std::env::var("LATIN_REPAIR_PAIRS") else { return eprintln!("LATIN_REPAIR_PAIRS not set: skipped") };
        let text = std::fs::read_to_string(path).unwrap();
        for (i, line) in text.lines().enumerate() {
            let c: Vec<&str> = line.split('\t').collect();
            check(&format!("pair {i}"), c[0], c[1], c[2]);
        }
        eprintln!("{} pairs agree", text.lines().count());
    }

    const MS: fn(u64) -> Duration = Duration::from_millis;

    #[test]
    fn a_pass_that_would_end_too_late_is_not_started() {
        let l = Limits { after_key: MS(400), in_pause: MS(700) };
        assert!(l.admits(MS(300), Some(MS(0))));
        assert!(!l.admits(MS(300), Some(MS(100))));
        assert!(!l.admits(MS(400), Some(MS(0))));
        assert!(l.admits(MS(500), None));
        assert!(!l.admits(MS(600), None));
    }

    #[test]
    fn the_first_pass_survives_everything() {
        let bad = "这个opport不错。";
        let ran = Cell::new(0);
        let good = || { ran.set(ran.get() + 1); Ok::<_, ()>("这个 opportunity 不错".to_string()) };
        let run = |text: &str, admits, stale| conditional(text.into(), || admits, || stale, good);
        assert_eq!(run("今天开会。", true, false), ("今天开会。".into(), Outcome::NoSuspects));
        assert_eq!(run(bad, false, false), (bad.into(), Outcome::NoTime));
        assert_eq!(run(bad, true, true), (bad.into(), Outcome::Stale));
        assert_eq!(ran.get(), 0, "no second pass in any of these");
        assert_eq!(run(bad, true, false), ("这个opportunity不错。".into(), Outcome::Repaired));
        assert_eq!(conditional(bad.into(), || true, || false, || Err("aborted")), (bad.into(), Outcome::Failed));
        assert_eq!(conditional(bad.into(), || true, || false, || Ok::<_, ()>(String::new())), (bad.into(), Outcome::Unchanged));
        // Esc while the second pass was running
        ran.set(0);
        assert_eq!(conditional(bad.into(), || true, || ran.get() > 0, good), (bad.into(), Outcome::Stale));
    }
}
