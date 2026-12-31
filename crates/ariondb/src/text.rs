//! Keyword search: an inverted index (word -> documents containing it) ranked by BM25.
//! Rare words count more, repeated words count less each time, long texts are normalised.
use crate::hnsw::Hit;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::cmp::Reverse;

const K1: f32 = 1.2;
const B: f32 = 0.75;

pub(crate) fn tokens(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()).map(str::to_lowercase)
}

/// Folds English plurals so that "seat" finds "seats". Deliberately small: a stronger
/// stemmer would start to merge unrelated words.
fn fold(mut t: String) -> String {
    let n = t.len();
    if n > 4 && t.ends_with("ies") {
        t.truncate(n - 3);
        t.push('y');
    } else if n > 3 && t.ends_with('s') && !["ss", "us", "is"].iter().any(|e| t.ends_with(e)) {
        t.truncate(n - 1);
    }
    t
}

#[derive(Default)]
pub(crate) struct TextIndex {
    postings: HashMap<String, Vec<(u32, u32)>>, // word -> (document, times it appears)
    lengths: Vec<u32>,
    total: u64,
}

impl TextIndex {
    /// Documents must be added in order: 0, 1, 2, ...
    pub fn add(&mut self, doc: u32, text: &str) {
        debug_assert_eq!(doc as usize, self.lengths.len());
        let (mut counts, mut len) = (HashMap::<String, u32>::new(), 0);
        for t in tokens(text).map(fold) {
            *counts.entry(t).or_default() += 1;
            len += 1;
        }
        for (t, n) in counts {
            self.postings.entry(t).or_default().push((doc, n));
        }
        self.lengths.push(len);
        self.total += len as u64;
    }

    /// Documents that contain every word of the query.
    pub fn with_all(&self, query: &str) -> HashSet<u32> {
        let mut lists: Vec<_> = tokens(query).map(fold).map(|t| self.postings.get(&t).map_or(&[][..], |l| l)).collect();
        lists.sort_unstable_by_key(|l| l.len());
        let Some((first, rest)) = lists.split_first() else { return HashSet::new() };
        // Postings are in document order, so each can be found by halving.
        let has = |l: &&[(u32, u32)], d: &u32| l.binary_search_by_key(d, |p| p.0).is_ok();
        first.iter().map(|p| p.0).filter(|d| rest.iter().all(|l| has(l, d))).collect()
    }

    pub fn search(&self, query: &str, k: usize, admit: &dyn Fn(u32) -> bool) -> Vec<Hit> {
        let n = self.lengths.len() as f32;
        let avg = (self.total as f32 / n).max(1.0);
        let mut scores: HashMap<u32, f32> = HashMap::new();
        for t in tokens(query).map(fold).collect::<HashSet<_>>() {
            let Some(list) = self.postings.get(&t) else { continue };
            let df = list.len() as f32;
            let idf = (1.0 + (n - df + 0.5) / (df + 0.5)).ln();
            for &(doc, tf) in list {
                let (tf, len) = (tf as f32, self.lengths[doc as usize] as f32);
                *scores.entry(doc).or_default() += idf * tf * (K1 + 1.0) / (tf + K1 * (1.0 - B + B * len / avg));
            }
        }
        let mut best: BinaryHeap<Reverse<Hit>> = BinaryHeap::new();
        for (id, sim) in scores {
            let h = Hit { sim, id };
            if best.len() >= k && best.peek().is_none_or(|w| h <= w.0) {
                continue;
            }
            if admit(id) {
                best.push(Reverse(h));
                if best.len() > k {
                    best.pop();
                }
            }
        }
        let mut out: Vec<_> = best.into_iter().map(|r| r.0).collect();
        out.sort_unstable_by(|a, b| b.cmp(a));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranks_rare_words_first_and_folds_plurals() {
        let mut t = TextIndex::default();
        for (i, d) in ["the seats", "the companies", "the the the bus", "Straße 北京"].iter().enumerate() {
            t.add(i as u32, d);
        }
        let ids = |q: &str| t.search(q, 9, &|_| true).iter().map(|h| h.id).collect::<Vec<_>>();
        assert_eq!(ids("the seat")[0], 0);
        assert_eq!(ids("company"), [1]);
        assert_eq!(ids("bus"), [2]);
        assert_eq!(ids("straße"), [3]);
        assert!(t.search("seat", 9, &|d| d != 0).is_empty());
    }
}
