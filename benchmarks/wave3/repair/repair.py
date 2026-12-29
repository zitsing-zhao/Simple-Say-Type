"""Conditional Latin repair for SenseVoice: reference implementation (stdlib only).

The first pass (ITN on) is authoritative. `suspects` looks for Latin words that look damaged; only if it finds one is a
second pass (ITN off) worth its time, and `repair` may then change those words and nothing else. Every rule is about
the shape of a word or its context: there is no word from the benchmark in here. `latin_repair.rs` is the same code
for the app; `test_repair.py` holds both to the same cases.
"""
from __future__ import annotations

import re
from typing import NamedTuple

TOKEN = re.compile(r"[A-Za-zÀ-ɏ]+(?:['’][A-Za-zÀ-ɏ]+)*|[0-9]+(?:[.,][0-9]+)*|[^\W_]")
MAX_TOKENS = 400
VOWELS = set("aeiouy")
ONSETS = set(
    "bl br ch cl cr dr dw fl fr gh gl gn gr kl kn kr ll ph pl pr ps qu rh sc sh sk sl sm sn sp sq st sv sw th tr ts tw "
    "vl wh wr".split())
FINAL_DOUBLES = set("lsfzeo")
# Changing one of these changes a value or a date.
VALUES = set(
    "zero one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen "
    "eighteen nineteen twenty thirty forty fifty sixty seventy eighty ninety hundred thousand million billion trillion "
    "first second third fourth fifth sixth seventh eighth ninth tenth half quarter dozen percent "
    "january february march april may june july august september october november december "
    "monday tuesday wednesday thursday friday saturday sunday am pm "
    "dollar dollars cent cents euro euros pound pounds yuan rmb yen usd eur gbp cny jpy hkd".split())
# Endings that make another valid word of the same one ("not": can, cannot). The first pass keeps its own form.
ENDINGS = ("s", "es", "d", "ed", "r", "er", "ing", "ly", "n", "en", "not")


class Tok(NamedTuple):
    start: int
    end: int
    text: str
    kind: str  # "latin", "number" or "other"


class Suspect(NamedTuple):
    start: int
    end: int
    word: str
    reason: str  # "stutter", "shape", "embedded" or "short_name"


def is_cjk(c: str) -> bool:
    return "\u3400" <= c <= "\u9fff"


def tokenize(text: str) -> list[Tok]:
    out = []
    for m in TOKEN.finditer(text):
        t = m.group()
        kind = "number" if t[0] in "0123456789" else "latin" if t[0] < "\u0250" else "other"
        out.append(Tok(m.start(), m.end(), t, kind))
    return out


def repeated(w: str) -> bool:
    """Something of 3+ letters said twice, with at most one letter between: emergencyency, parentsent."""
    for n in range(3, len(w) // 2 + 1):
        for i in range(len(w) - 2 * n + 1):
            v = w[i:i + n]
            if w[i + n:i + 2 * n] == v or (i + 2 * n + 1 == len(w) and w[i + n + 1:] == v):
                return True
    return False


def echoes(w: str) -> bool:
    """Ends in the same 2+ letters twice: oathth."""
    return any(w.endswith(w[-n:] * 2) for n in range(2, len(w) // 2 + 1))


def misshapen(word: str) -> bool:
    """Letters English does not put together. Meant for words, not for acronyms."""
    w = word.lower()
    if len(w) < 2 or not (w.isascii() and w.isalpha()):
        return False
    if not VOWELS & set(w):
        return len(w) >= 3
    if w[0] not in VOWELS and w[1] not in VOWELS and w[:2] not in ONSETS:
        return True
    if w[0] == w[1] and w[:2] != "ll":
        return True
    if w[-1] == w[-2] and w[-1] not in FINAL_DOUBLES and len(w) > 4:
        return True
    # a doubled consonant is followed by a vowel, or by l or r (battle, attract); a capital inside the pair is a seam
    for i in range(1, len(w) - 1):
        if w[i] == w[i + 1] and w[i] not in VOWELS:
            if word[i].isupper() != word[i + 1].isupper():
                return True
            if i + 2 < len(w) and w[i + 2] not in VOWELS | set("lrsnmfwh"):
                return True
    return False


def _glued(text: str, t: Tok) -> bool:
    """Part of something longer that is not prose: 35mm, v0.4, a.b, a@b, snake_case, x-ray, C:\\dir."""
    before, after = text[max(0, t.start - 2):t.start], text[t.end:t.end + 2]
    word = lambda c: c.isascii() and c.isalnum()
    if before and before[-1] in "0123456789$€£¥#@_/\\" or after and after[0] in "0123456789@_/\\":
        return True
    return (len(before) == 2 and before[-1] in ".-:+&" and word(before[0])) or \
           (len(after) == 2 and after[0] in ".-:+&" and word(after[1])) or after[:1] == "+"


def suspects(text: str) -> list[Suspect]:
    toks = tokenize(text)
    out: list[Suspect] = []
    if len(toks) > MAX_TOKENS:
        return out
    for i, t in enumerate(toks):
        w = t.text
        if t.kind != "latin" or not w.isascii() or not w.isalpha() or w.lower() in VALUES or _glued(text, t):
            continue
        beside = [toks[j] for j in (i - 1, i + 1) if 0 <= j < len(toks)]
        chinese = any(is_cjk(b.text[0]) for b in beside)
        if w.isupper() and len(w) >= 2:
            # An acronym is kept, unless it is so short that a letter may be missing and Chinese surrounds it.
            if len(w) == 2 and chinese:
                out.append(Suspect(t.start, t.end, w, "embedded"))
            continue
        if repeated(w.lower()):
            reason = "stutter"
        elif misshapen(w):
            reason = "shape"
        elif chinese and w.islower():
            reason = "embedded"
        elif 2 <= len(w) <= 4 and w[0].isupper() and w[1:].islower() and i and not re.search(r"[.!?。！？:：\n]", text[toks[i - 1].end:t.start]):
            reason = "short_name"
        else:
            continue
        out.append(Suspect(t.start, t.end, w, reason))
    return out


def lev(a: str, b: str) -> int:
    p = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        q = [i]
        for j, y in enumerate(b, 1):
            q.append(min(p[j] + 1, q[-1] + 1, p[j - 1] + (x != y)))
        p = q
    return p[-1]


def spelled(toks: list[Tok]) -> list[tuple[str, str, bool]]:
    """(text, kind, was spelled out): "a p i" is one word."""
    out: list[tuple[str, str, bool]] = []
    i = 0
    while i < len(toks):
        j = i
        while j < len(toks) and toks[j].kind == "latin" and len(toks[j].text) == 1 and toks[j].text.isascii():
            j += 1
        if j - i >= 2:
            out.append(("".join(t.text for t in toks[i:j]).lower(), "latin", True))
            i = j
        else:
            out.append((toks[i].text.lower(), toks[i].kind, False))
            i += 1
    return out


def align(a: list[tuple[str, str]], b: list[tuple[str, str]]) -> list[int | None]:
    """For each word of `a` its counterpart in `b`. Words pair with words, characters with characters."""
    gap, never = 10, 10 ** 6

    def sub(x: tuple[str, str], y: tuple[str, str]) -> int:
        if x == y:
            return 0
        if x[1] != y[1]:
            return never
        return 4 + 14 * lev(x[0], y[0]) // max(len(x[0]), len(y[0])) if x[1] == "latin" else 15

    n, m = len(a), len(b)
    cost = [[0] * (m + 1) for _ in range(n + 1)]
    for i in range(n + 1):
        for j in range(m + 1):
            if i or j:
                cost[i][j] = min(cost[i - 1][j - 1] + sub(a[i - 1], b[j - 1]) if i and j else never,
                                 cost[i - 1][j] + gap if i else never, cost[i][j - 1] + gap if j else never)
    out: list[int | None] = [None] * n
    i, j = n, m
    while i and j:
        if cost[i][j] == cost[i - 1][j - 1] + sub(a[i - 1], b[j - 1]):
            i, j = i - 1, j - 1
            out[i] = j
        elif cost[i][j] == cost[i - 1][j] + gap:
            i -= 1
        else:
            j -= 1
    return out


def subsequence(short: str, long: str) -> bool:
    it = iter(long)
    return all(c in it for c in short)


def better(x: str, y: str, y_spelled: bool, reason: str) -> bool:
    """Is `y` (lower case, second pass) the undamaged form of `x` (first pass)?"""
    w = x.lower()
    if w == y or y in VALUES or not (y.isascii() and y.isalpha()):
        return False
    if x.isupper() and len(x) >= 2:
        return y_spelled and len(y) == len(w) + 1 and y.startswith(w)
    if y_spelled or len(y) < 3 or misshapen(y) or repeated(y):
        return False
    strong = reason in ("stutter", "shape")
    if len(y) < len(w):  # something was said twice: take out one run of letters, never the start
        k = len(w) - len(y)
        return strong and not echoes(y) and any(w[:p] + w[p + k:] == y for p in range(1, len(y) + 1))
    if w[0] != y[0]:
        return False
    if y.startswith(w):  # cut off
        return w not in ("a", "i") and (y[len(w):] not in ENDINGS or y.endswith("ss"))
    if echoes(y):
        return False  # the second pass stuttered too
    if reason == "short_name":  # a short capitalised word is a sign of a cut, not of anything else
        return False
    if subsequence(w, y):  # letters lost inside
        return len(y) - len(w) <= 2 and len(w) >= 3
    return reason == "shape" and len(w) >= 4 and 2 * lev(w, y) <= len(y)


def cased(x: str, y: str) -> str:
    """`y` with the capitals of `x`."""
    if x.isupper() and len(x) >= 2:
        return y.upper()
    if len(y) < len(x):
        k = len(x) - len(y)
        cuts = [x[:p] + x[p + k:] for p in range(1, len(y) + 1) if (x[:p] + x[p + k:]).lower() == y]
        return max(cuts, key=lambda c: sum(map(str.isupper, c)))
    out, i = [], 0
    for c in y:
        if i < len(x) and x[i].lower() == c:
            out.append(c.upper() if x[i].isupper() else c)
            i += 1
        else:
            out.append(c)
    return "".join(out)


def repair(first: str, second: str) -> str:
    """`first` with its suspect words replaced where `second` supports it. Anything doubtful returns `first`."""
    found = {s.start: s for s in suspects(first)}
    if not found:
        return first
    ta, tb = tokenize(first), tokenize(second)
    if not tb or len(tb) > MAX_TOKENS:
        return first
    foreign = lambda ts: any(t.kind == "other" and not is_cjk(t.text[0]) for t in ts)
    if foreign(tb) and not foreign(ta):
        return first
    b = spelled(tb)
    a = [(t.text.lower(), t.kind) for t in ta]
    pair = align(a, [(t, k) for t, k, _ in b])
    # The two passes must be about the same words: numbers are written differently, suspects are in question.
    same = [pair[i] is not None and (b[pair[i]][0] == a[i][0] or (b[pair[i]][2] and ta[i].text.isupper()))
            for i in range(len(ta))]
    judged = [same[i] for i, t in enumerate(ta) if t.kind != "number" and t.start not in found]
    if judged and 10 * sum(judged) < 7 * len(judged) or not judged and len(ta) != len(b):
        return first
    out, at = [], 0
    for i, t in enumerate(ta):
        s, j = found.get(t.start), pair[i]
        if s is None or j is None or not better(t.text, b[j][0], b[j][2], s.reason):
            continue
        # A neighbour both passes agree on pins the position (the ends of the text count).
        left = i == 0 and j == 0 or i > 0 and j > 0 and pair[i - 1] == j - 1 and same[i - 1]
        right = i + 1 == len(ta) and j + 1 == len(b) or i + 1 < len(ta) and pair[i + 1] == j + 1 and same[i + 1]
        if not (left or right):
            continue
        out += [first[at:t.start], cased(t.text, b[j][0])]
        at = t.end
    return "".join(out) + first[at:]
