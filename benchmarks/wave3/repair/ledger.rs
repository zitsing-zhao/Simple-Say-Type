//! Which decode a finalized chunk came from, and whether the chunk was finalized before. Std only.
//!
//! The app does not tell its decoder the time range, only the samples. Equal samples do not prove an equal range (the
//! same recording twice, digital silence), so a repeat is `Certain` only when it cannot be another range.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Duration;

/// Content of a chunk: fingerprint and number of samples.
pub type Key = (u64, usize);

pub fn key(samples: &[f32]) -> Key {
    let mut h = DefaultHasher::new();
    samples.iter().for_each(|s| s.to_bits().hash(&mut h));
    (h.finish(), samples.len())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// Exactly what a decode of these samples returned.
    Raw,
    /// What an earlier finalization of these samples returned: the app's cache holds the changed text.
    AlreadyFinal,
    /// Neither. The probe does not understand the app any more.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat { No, Possible, Certain }

#[derive(Clone, Copy, Debug)]
pub struct Entry { pub first_pass: Duration, pub input: Input, pub repeat: Repeat }

struct Decode { key: Key, raw: String, took: Duration }

/// One dictation.
#[derive(Default)]
pub struct Ledger { decodes: Vec<Decode>, finals: Vec<(Key, String)> }

impl Ledger {
    pub fn decoded(&mut self, key: Key, raw: &str, took: Duration) {
        self.decodes.push(Decode { key, raw: raw.into(), took });
    }

    /// To be called with the text before anything changes it. Error: these samples were never decoded.
    pub fn finalizing(&self, key: Key, text: &str) -> Result<Entry, String> {
        let same: Vec<&Decode> = self.decodes.iter().filter(|d| d.key == key).collect();
        let last = same.last().ok_or("probe: no first pass over these samples")?;
        let before: Vec<&str> = self.finals.iter().filter(|f| f.0 == key).map(|f| f.1.as_str()).collect();
        let raw = same.iter().rev().find(|d| d.raw == text);
        let input = if raw.is_some() {
            Input::Raw
        } else if before.contains(&text) {
            Input::AlreadyFinal
        } else {
            Input::Unknown
        };
        // The app decodes every range once before it finalizes it. As many finalizations as decodes: one range is back.
        let repeat = if input == Input::AlreadyFinal || before.len() >= same.len() {
            Repeat::Certain
        } else if before.is_empty() {
            Repeat::No
        } else {
            Repeat::Possible
        };
        Ok(Entry { first_pass: raw.unwrap_or(last).took, input, repeat })
    }

    pub fn finalized(&mut self, key: Key, returned: &str) {
        self.finals.push((key, returned.into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    fn step(l: &mut Ledger, k: Key, text: &str, returned: &str) -> (Input, Repeat) {
        let e = l.finalizing(k, text).unwrap();
        l.finalized(k, returned);
        (e.input, e.repeat)
    }

    #[test]
    fn a_repaired_text_that_comes_back_is_certain() {
        let (mut l, a, b) = (Ledger::default(), key(&[1.0]), key(&[1.0, 2.0]));
        l.decoded(a, "raw a", MS);
        assert_eq!(step(&mut l, a, "raw a", "fixed a"), (Input::Raw, Repeat::No));
        l.decoded(b, "raw b", MS);
        assert_eq!(step(&mut l, b, "raw b", "raw b"), (Input::Raw, Repeat::No));
        assert_eq!(step(&mut l, a, "fixed a", "fixed a"), (Input::AlreadyFinal, Repeat::Certain));
        // unchanged text looks raw, but there was only one decode
        assert_eq!(step(&mut l, b, "raw b", "raw b"), (Input::Raw, Repeat::Certain));
    }

    #[test]
    fn equal_samples_may_be_another_range() {
        let (mut l, a) = (Ledger::default(), key(&[0.0; 4]));
        l.decoded(a, "x", MS);
        assert_eq!(step(&mut l, a, "x", "x"), (Input::Raw, Repeat::No));
        l.decoded(a, "x", MS);
        assert_eq!(step(&mut l, a, "x", "x"), (Input::Raw, Repeat::Possible));
        assert_eq!(step(&mut l, a, "x", "x"), (Input::Raw, Repeat::Certain));
    }

    #[test]
    fn strange_input_is_reported() {
        let (mut l, a) = (Ledger::default(), key(&[1.0]));
        assert!(l.finalizing(a, "x").is_err());
        l.decoded(a, "raw", MS);
        assert_eq!(l.finalizing(a, "other").unwrap().input, Input::Unknown);
    }
}
