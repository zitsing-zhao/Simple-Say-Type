//! Chinese script conversion matching `opencc-js` `t2cn` (`tw` -> `cn`) and `cn2t` (`cn` -> `tw`).
//!
//! Dictionary blobs under `opencc/` are extracted from `opencc-js` v1.4.2 and compressed with raw
//! deflate. Each conversion direction is decompressed and compiled into a flat trie lazily on first
//! use so only the active direction occupies RAM.

use crate::textproc::ChineseScript;
use flate2::read::DeflateDecoder;
use once_cell::sync::OnceCell;
use regex::Regex;
use std::io::Read;

const NORM_DEFLATE: &[u8] = include_bytes!("opencc/norm.deflate");
const TW2S_DEFLATE: &[u8] = include_bytes!("opencc/tw2s.deflate");
const S2TW_DEFLATE: &[u8] = include_bytes!("opencc/s2tw.deflate");

const FLAG_HAS_VAL: u8 = 1 << 0;
const FLAG_IS_SEG: u8 = 1 << 1;

#[derive(Clone, Copy)]
struct TrieNode {
    edge_start: u32,
    edge_count: u16,
    val_len: u8,
    flags: u8,
    val_off: u32,
}

struct CompactTrie {
    edge_chars: Vec<u32>,
    edge_targets: Vec<u32>,
    nodes: Vec<TrieNode>,
    values: String,
}

struct BuildNode {
    edges: Vec<(u32, u32)>,
    val_off: u32,
    val_len: u8,
    flags: u8,
}

impl BuildNode {
    fn new() -> Self {
        Self {
            edges: Vec::new(),
            val_off: 0,
            val_len: 0,
            flags: 0,
        }
    }
}

struct TrieBuilder {
    nodes: Vec<BuildNode>,
    values: String,
}

impl TrieBuilder {
    fn new() -> Self {
        Self {
            nodes: vec![BuildNode::new()],
            values: String::new(),
        }
    }

    fn insert(&mut self, key: &str, val: &str, is_seg: bool) {
        let mut cur = 0usize;
        for ch in key.chars() {
            let cp = ch as u32;
            let next = match self.nodes[cur].edges.binary_search_by_key(&cp, |&(c, _)| c) {
                Ok(idx) => self.nodes[cur].edges[idx].1 as usize,
                Err(idx) => {
                    let id = self.nodes.len() as u32;
                    self.nodes[cur].edges.insert(idx, (cp, id));
                    self.nodes.push(BuildNode::new());
                    id as usize
                }
            };
            cur = next;
        }
        let val_off = self.values.len() as u32;
        self.values.push_str(val);
        let node = &mut self.nodes[cur];
        node.val_off = val_off;
        node.val_len = val.len() as u8;
        node.flags |= FLAG_HAS_VAL;
        if is_seg {
            node.flags |= FLAG_IS_SEG;
        }
    }

    fn load_section(&mut self, section: &str, is_seg: bool) {
        if section.is_empty() {
            return;
        }
        let mut decoded = String::new();
        for line in section.split('\n') {
            let Some((key, enc_val)) = line.split_once('\t') else {
                continue;
            };
            if enc_val.as_bytes().contains(&0x01) {
                decoded.clear();
                let mut key_chars = key.chars();
                for ch in enc_val.chars() {
                    let kc = key_chars.next();
                    if ch == '\x01' {
                        if let Some(c) = kc {
                            decoded.push(c);
                        }
                    } else {
                        decoded.push(ch);
                    }
                }
                self.insert(key, &decoded, is_seg);
            } else {
                self.insert(key, enc_val, is_seg);
            }
        }
    }

    fn finish(mut self) -> CompactTrie {
        let total_edges: usize = self.nodes.iter().map(|n| n.edges.len()).sum();
        let mut edge_chars = Vec::with_capacity(total_edges);
        let mut edge_targets = Vec::with_capacity(total_edges);
        let mut nodes = Vec::with_capacity(self.nodes.len());

        for bn in self.nodes {
            let edge_start = edge_chars.len() as u32;
            let edge_count = bn.edges.len() as u16;
            for (c, t) in bn.edges {
                edge_chars.push(c);
                edge_targets.push(t);
            }
            nodes.push(TrieNode {
                edge_start,
                edge_count,
                val_len: bn.val_len,
                flags: bn.flags,
                val_off: bn.val_off,
            });
        }
        self.values.shrink_to_fit();
        CompactTrie {
            edge_chars,
            edge_targets,
            nodes,
            values: self.values,
        }
    }
}

impl CompactTrie {
    fn heap_bytes(&self) -> usize {
        self.edge_chars.capacity() * std::mem::size_of::<u32>()
            + self.edge_targets.capacity() * std::mem::size_of::<u32>()
            + self.nodes.capacity() * std::mem::size_of::<TrieNode>()
            + self.values.capacity()
    }

    #[inline]
    fn step(&self, node_idx: usize, cp: u32) -> Option<usize> {
        let node = &self.nodes[node_idx];
        let start = node.edge_start as usize;
        let end = start + node.edge_count as usize;
        let slice = &self.edge_chars[start..end];
        slice
            .binary_search(&cp)
            .ok()
            .map(|pos| self.edge_targets[start + pos] as usize)
    }

    #[inline]
    fn node_val(&self, node: &TrieNode) -> &str {
        let start = node.val_off as usize;
        let end = start + node.val_len as usize;
        &self.values[start..end]
    }

    fn match_prefix(&self, s: &str, start_byte: usize, seg_only: bool) -> Option<(usize, &str)> {
        let mut cur = 0usize;
        let mut best_end = 0usize;
        let mut best_val: Option<&str> = None;
        let mut pos = start_byte;

        for ch in s[start_byte..].chars() {
            pos += ch.len_utf8();
            let Some(next) = self.step(cur, ch as u32) else {
                break;
            };
            cur = next;
            let node = &self.nodes[cur];
            let matched = if seg_only {
                (node.flags & FLAG_IS_SEG) != 0
            } else {
                (node.flags & FLAG_HAS_VAL) != 0
            };
            if matched {
                best_end = pos;
                best_val = Some(self.node_val(node));
            }
        }

        if best_end > 0 {
            Some((best_end, best_val.unwrap_or("")))
        } else {
            None
        }
    }

    fn segment<'a>(&self, s: &'a str) -> Vec<&'a str> {
        let mut segments = Vec::new();
        let mut orig_start: Option<usize> = None;
        let mut i = 0usize;
        while i < s.len() {
            if let Some((end, _)) = self.match_prefix(s, i, true) {
                if let Some(os) = orig_start.take() {
                    segments.push(&s[os..i]);
                }
                segments.push(&s[i..end]);
                i = end;
            } else {
                if orig_start.is_none() {
                    orig_start = Some(i);
                }
                i += unmatched_byte_len(s, i);
            }
        }
        if let Some(os) = orig_start {
            segments.push(&s[os..]);
        }
        segments
    }

    fn convert(&self, s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        let mut orig_start: Option<usize> = None;
        let mut i = 0usize;
        while i < s.len() {
            if let Some((end, val)) = self.match_prefix(s, i, false) {
                if let Some(os) = orig_start.take() {
                    out.push_str(&s[os..i]);
                }
                out.push_str(val);
                i = end;
            } else {
                if orig_start.is_none() {
                    orig_start = Some(i);
                }
                i += unmatched_byte_len(s, i);
            }
        }
        if let Some(os) = orig_start {
            out.push_str(&s[os..]);
        }
        out
    }
}

#[inline]
fn ids_arity(ch: char) -> usize {
    match ch as u32 {
        0x2FF0..=0x2FF1 => 2,
        0x2FF2..=0x2FF3 => 3,
        0x2FF4..=0x2FFF => 2,
        _ => 0,
    }
}

/// Mirrors `opencc-js` `getIdeographicDescriptionSequenceEnd(s, i)`.
fn ids_end(s: &str, i: usize, depth: usize) -> Option<usize> {
    if depth >= 128 {
        return None;
    }
    let ch = s[i..].chars().next()?;
    let arity = ids_arity(ch);
    if arity == 0 {
        return None;
    }
    let mut end = i + ch.len_utf8();
    for _ in 0..arity {
        if end >= s.len() {
            return None;
        }
        if let Some(child_end) = ids_end(s, end, depth + 1) {
            end = child_end;
        } else {
            let next_ch = s[end..].chars().next()?;
            end += next_ch.len_utf8();
        }
    }
    Some(end)
}

#[inline]
fn unmatched_byte_len(s: &str, i: usize) -> usize {
    if let Some(end) = ids_end(s, i, 0) {
        if end > i {
            return end - i;
        }
    }
    s[i..].chars().next().map_or(1, char::len_utf8)
}

fn inflate_sections(blob: &[u8]) -> String {
    let mut decoder = DeflateDecoder::new(blob);
    let mut plain = String::new();
    decoder
        .read_to_string(&mut plain)
        .expect("embedded opencc dictionary must be valid deflate UTF-8");
    plain
}

struct Tw2sConverter {
    stage0: CompactTrie, // [TWVariantsRevPhrases, TWVariantsRev]
    stage1: CompactTrie, // [TSPhrases (is_seg=true), TSCharacters]
}

struct S2twConverter {
    stage0: CompactTrie, // [STPhrases + STPhrases_GeneratedFromRegionalPhrases (is_seg=true), STCharacters]
    stage1: CompactTrie, // [TWVariantsPhrases, TWVariants]
}

static NORM: OnceCell<CompactTrie> = OnceCell::new();
static TW2S: OnceCell<Tw2sConverter> = OnceCell::new();
static S2TW: OnceCell<S2twConverter> = OnceCell::new();

fn norm_trie() -> &'static CompactTrie {
    NORM.get_or_init(|| {
        let plain = inflate_sections(NORM_DEFLATE);
        let mut b = TrieBuilder::new();
        b.load_section(&plain, false);
        b.finish()
    })
}

fn tw2s_converter() -> &'static Tw2sConverter {
    TW2S.get_or_init(|| {
        let plain = inflate_sections(TW2S_DEFLATE);
        let mut parts = plain.split('\x00');
        let sec0 = parts.next().unwrap_or("");
        let sec1_seg = parts.next().unwrap_or("");
        let sec1_chr = parts.next().unwrap_or("");

        let mut b0 = TrieBuilder::new();
        b0.load_section(sec0, false);

        // Load TSCharacters first, then TSPhrases so TSPhrases overrides TSCharacters
        // (matching opencc-js loadDictGroup([TSPhrases, TSCharacters])).
        let mut b1 = TrieBuilder::new();
        b1.load_section(sec1_chr, false);
        b1.load_section(sec1_seg, true);

        Tw2sConverter {
            stage0: b0.finish(),
            stage1: b1.finish(),
        }
    })
}

fn s2tw_converter() -> &'static S2twConverter {
    S2TW.get_or_init(|| {
        let plain = inflate_sections(S2TW_DEFLATE);
        let mut parts = plain.split('\x00');
        let sec0_seg = parts.next().unwrap_or("");
        let sec0_chr = parts.next().unwrap_or("");
        let sec1 = parts.next().unwrap_or("");

        // Load STCharacters first, then STPhrases + STPhrases_GeneratedFromRegionalPhrases
        // so phrases override single characters.
        let mut b0 = TrieBuilder::new();
        b0.load_section(sec0_chr, false);
        b0.load_section(sec0_seg, true);

        let mut b1 = TrieBuilder::new();
        b1.load_section(sec1, false);

        S2twConverter {
            stage0: b0.finish(),
            stage1: b1.finish(),
        }
    })
}

static HAN_RE: OnceCell<Regex> = OnceCell::new();

#[inline]
fn is_kana(c: char) -> bool {
    matches!(
        c as u32,
        0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F
    )
}

/// Mirrors `needsScriptConversion` in `chineseScript.ts`.
pub(crate) fn needs_script_conversion(text: &str) -> bool {
    let han = HAN_RE.get_or_init(|| Regex::new(r"\p{Han}").unwrap());
    han.is_match(text) && !text.chars().any(is_kana)
}

/// Mirrors `convertChineseScript` in `chineseScript.ts`.
pub(crate) fn convert_chinese_script(text: &str, script: ChineseScript) -> String {
    if text.is_empty() || !needs_script_conversion(text) {
        return text.to_string();
    }
    let normalized = norm_trie().convert(text);
    match script {
        ChineseScript::Simplified => {
            let conv = tw2s_converter();
            let segments = conv.stage1.segment(&normalized);
            let mut out = String::with_capacity(normalized.len());
            for seg in segments {
                let s0 = conv.stage0.convert(seg);
                let s1 = conv.stage1.convert(&s0);
                out.push_str(&s1);
            }
            out
        }
        ChineseScript::Traditional => {
            let conv = s2tw_converter();
            let segments = conv.stage0.segment(&normalized);
            let mut out = String::with_capacity(normalized.len());
            for seg in segments {
                let s0 = conv.stage0.convert(seg);
                let s1 = conv.stage1.convert(&s0);
                out.push_str(&s1);
            }
            out
        }
    }
}

#[cfg(test)]
pub(crate) fn dict_memory_stats() -> (usize, usize, usize) {
    let norm = NORM.get().map_or(0, CompactTrie::heap_bytes);
    let tw2s = TW2S
        .get()
        .map_or(0, |c| c.stage0.heap_bytes() + c.stage1.heap_bytes());
    let s2tw = S2TW
        .get()
        .map_or(0, |c| c.stage0.heap_bytes() + c.stage1.heap_bytes());
    (norm, tw2s, s2tw)
}
