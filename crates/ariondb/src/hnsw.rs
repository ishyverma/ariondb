//! HNSW: approximate nearest-neighbour search over vectors.
//!
//! Think of motorways and side streets. Upper layers hold few points with long links,
//! layer 0 holds everything. A search drops in at the top, walks greedily towards the
//! query, and goes down a layer whenever it cannot get closer.
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

const M: usize = 16;
const M0: usize = 32;
const EF_BUILD: usize = 128;
/// Below this size a full scan is about as fast, and exact.
const EXACT_BELOW: usize = 1000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Hit {
    pub sim: f32,
    pub id: u32,
}
impl Eq for Hit {}
impl PartialOrd for Hit {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Hit {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.sim.total_cmp(&o.sim).then(o.id.cmp(&self.id))
    }
}

/// The links without the vectors; this is what gets saved so reopening is quick.
#[derive(Serialize, Deserialize, Default, Clone)]
pub(crate) struct Graph {
    entry: u32,
    max_level: usize,
    links0: Vec<u32>, // M0 slots per node, stored flat so a hop is one cache miss
    count0: Vec<u8>,
    upper: Vec<Vec<Vec<u32>>>, // node -> level-1 -> links
}

#[derive(Default)]
pub(crate) struct Hnsw {
    pub dim: usize,
    vecs: Vec<f32>,
    graph: Graph,
}

/// Dot product written in 16 lanes so the compiler turns it into SIMD.
pub(crate) fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut acc = [0f32; 16];
    let ((ca, ra), (cb, rb)) = (a.as_chunks::<16>(), b.as_chunks::<16>());
    let tail: f32 = ra.iter().zip(rb).map(|(x, y)| x * y).sum();
    for (x, y) in ca.iter().zip(cb) {
        for i in 0..16 {
            acc[i] += x[i] * y[i];
        }
    }
    acc.iter().sum::<f32>() + tail
}

thread_local! {
    /// "Visited" marks. Bumping the epoch clears them all in O(1).
    static VISITED: RefCell<(Vec<u32>, u32)> = const { RefCell::new((Vec::new(), 0)) };
}

fn level_for(id: u32) -> usize {
    // Deterministic pseudo-random level, so the same inserts build the same graph.
    let mut h = (id as u64 + 1).wrapping_mul(0x9E3779B97F4A7C15);
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94D049BB133111EB);
    let u = ((h ^ (h >> 31)) >> 11) as f64 / (1u64 << 53) as f64;
    ((-(1.0 - u).ln() / (M as f64).ln()) as usize).min(12)
}

impl Hnsw {
    pub fn len(&self) -> usize {
        self.vecs.len() / self.dim.max(1)
    }
    pub fn linked(&self) -> usize {
        self.graph.count0.len()
    }
    pub fn vec(&self, id: u32) -> &[f32] {
        &self.vecs[id as usize * self.dim..][..self.dim]
    }
    pub fn graph(&self) -> &Graph {
        &self.graph
    }
    /// Stores a unit-length vector without linking it yet.
    pub fn push(&mut self, v: &[f32]) -> u32 {
        self.dim = v.len();
        self.vecs.extend_from_slice(v);
        self.len() as u32 - 1
    }
    /// Uses saved links if they are well-formed; otherwise they are ignored and rebuilt.
    pub fn restore(&mut self, g: Graph) {
        let n = g.count0.len();
        let ok = n <= self.len()
            && n > 0
            && g.links0.len() == n * M0
            && g.upper.len() == n
            && (g.entry as usize) < n
            && g.upper[g.entry as usize].len() == g.max_level
            && g.count0.iter().all(|c| *c as usize <= M0)
            && g.links0.iter().all(|l| (*l as usize) < n)
            && g.upper.iter().all(|lv| {
                lv.iter().enumerate().all(|(l, ids)| ids.iter().all(|i| g.upper.get(*i as usize).is_some_and(|u| u.len() > l)))
            });
        if ok {
            self.graph = g;
        }
    }
    /// Links every stored vector that is not in the graph yet.
    pub fn link_pending(&mut self) {
        while self.linked() < self.len() {
            self.link(self.linked() as u32);
        }
    }

    fn links(&self, id: u32, level: usize) -> &[u32] {
        if level == 0 {
            &self.graph.links0[id as usize * M0..][..self.graph.count0[id as usize] as usize]
        } else {
            &self.graph.upper[id as usize][level - 1]
        }
    }
    fn set_links(&mut self, id: u32, level: usize, ids: &[u32]) {
        if level == 0 {
            self.graph.links0[id as usize * M0..][..ids.len()].copy_from_slice(ids);
            self.graph.count0[id as usize] = ids.len() as u8;
        } else {
            self.graph.upper[id as usize][level - 1] = ids.to_vec();
        }
    }

    fn link(&mut self, id: u32) {
        let level = level_for(id);
        let g = &mut self.graph;
        g.links0.resize(g.links0.len() + M0, 0);
        g.count0.push(0);
        g.upper.push(vec![vec![]; level]);
        if id == 0 {
            g.max_level = level;
            return;
        }
        let q = self.vec(id).to_vec();
        let mut near = vec![Hit { sim: dot(&q, self.vec(self.graph.entry)), id: self.graph.entry }];
        for l in (level + 1..=self.graph.max_level).rev() {
            near = self.search_layer(&q, &near, 1, l, &|_| true);
        }
        for l in (0..=level.min(self.graph.max_level)).rev() {
            near = self.search_layer(&q, &near, EF_BUILD, l, &|_| true);
            let chosen = self.select(&near, M);
            self.set_links(id, l, &chosen);
            let cap = if l == 0 { M0 } else { M };
            for n in chosen {
                let mut ids = self.links(n, l).to_vec();
                ids.push(id);
                if ids.len() > cap {
                    let v = self.vec(n);
                    let mut c: Vec<_> = ids.iter().map(|i| Hit { sim: dot(v, self.vec(*i)), id: *i }).collect();
                    c.sort_unstable_by(|a, b| b.cmp(a));
                    ids = self.select(&c, cap);
                }
                self.set_links(n, l, &ids);
            }
        }
        if level > self.graph.max_level {
            self.graph.max_level = level;
            self.graph.entry = id;
        }
    }

    /// Prefers neighbours in different directions: skip a candidate that is closer to
    /// one already chosen than to us. Keeps clusters connected to each other.
    fn select(&self, sorted: &[Hit], m: usize) -> Vec<u32> {
        let mut out: Vec<u32> = Vec::with_capacity(m);
        let mut skipped = vec![];
        for c in sorted {
            if out.len() == m {
                break;
            }
            if out.iter().all(|o| dot(self.vec(c.id), self.vec(*o)) < c.sim) {
                out.push(c.id);
            } else {
                skipped.push(c.id);
            }
        }
        let room = m - out.len();
        out.extend(skipped.into_iter().take(room));
        out
    }

    /// Best-first search in one layer. `admit` decides what may appear in the result;
    /// rejected points are still walked through, so filters do not cut the graph apart.
    fn search_layer(&self, q: &[f32], start: &[Hit], ef: usize, level: usize, admit: &dyn Fn(u32) -> bool) -> Vec<Hit> {
        VISITED.with_borrow_mut(|(marks, epoch)| {
            if marks.len() < self.len() {
                marks.resize(self.len(), 0);
            }
            *epoch = epoch.wrapping_add(1);
            if *epoch == 0 {
                marks.fill(0);
                *epoch = 1;
            }
            let mut todo = BinaryHeap::new();
            let mut best: BinaryHeap<Reverse<Hit>> = BinaryHeap::new();
            for h in start {
                marks[h.id as usize] = *epoch;
                todo.push(*h);
                if admit(h.id) {
                    best.push(Reverse(*h));
                }
            }
            while best.len() > ef {
                best.pop();
            }
            while let Some(c) = todo.pop() {
                if best.len() >= ef && c.sim < best.peek().unwrap().0.sim {
                    break;
                }
                for &n in self.links(c.id, level) {
                    if std::mem::replace(&mut marks[n as usize], *epoch) == *epoch {
                        continue;
                    }
                    let h = Hit { sim: dot(q, self.vec(n)), id: n };
                    if best.len() < ef || h.sim > best.peek().unwrap().0.sim {
                        todo.push(h);
                        if admit(n) {
                            best.push(Reverse(h));
                            if best.len() > ef {
                                best.pop();
                            }
                        }
                    }
                }
            }
            let mut out: Vec<_> = best.into_iter().map(|r| r.0).collect();
            out.sort_unstable_by(|a, b| b.cmp(a));
            out
        })
    }

    pub fn exact(&self, q: &[f32], k: usize, admit: &dyn Fn(u32) -> bool) -> Vec<Hit> {
        let mut best: BinaryHeap<Reverse<Hit>> = BinaryHeap::new();
        for id in (0..self.len() as u32).filter(|i| admit(*i)) {
            let h = Hit { sim: dot(q, self.vec(id)), id };
            if best.len() < k {
                best.push(Reverse(h));
            } else if best.peek().is_some_and(|w| h > w.0) {
                best.pop();
                best.push(Reverse(h));
            }
        }
        let mut out: Vec<_> = best.into_iter().map(|r| r.0).collect();
        out.sort_unstable_by(|a, b| b.cmp(a));
        out
    }

    pub fn search(&self, q: &[f32], k: usize, ef: usize, admit: &dyn Fn(u32) -> bool) -> Vec<Hit> {
        if k == 0 || self.len() == 0 {
            return vec![];
        }
        if self.len() < EXACT_BELOW {
            return self.exact(q, k, admit);
        }
        let mut near = vec![Hit { sim: dot(q, self.vec(self.graph.entry)), id: self.graph.entry }];
        for l in (1..=self.graph.max_level).rev() {
            near = self.search_layer(q, &near, 1, l, &|_| true);
        }
        let mut out = self.search_layer(q, &near, ef.max(k), 0, admit);
        if out.len() < k {
            // The filter hides most points: be exact rather than return too few.
            return self.exact(q, k, admit);
        }
        out.truncate(k);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn data(n: usize, dim: usize, seed: u64) -> Vec<Vec<f32>> {
        let mut s = seed;
        let mut r = move || {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((s >> 33) as f32 / (1u64 << 31) as f32) - 0.5
        };
        (0..n)
            .map(|_| {
                let v: Vec<f32> = (0..dim).map(|_| r()).collect();
                let n = dot(&v, &v).sqrt();
                v.iter().map(|x| x / n).collect()
            })
            .collect()
    }
    #[test]
    fn recall_with_and_without_filters() {
        let mut h = Hnsw::default();
        for v in data(4000, 32, 1) {
            h.push(&v);
        }
        h.link_pending();
        for modulo in [1, 5, 500] {
            let admit = |i: u32| i.is_multiple_of(modulo);
            let (mut found, mut total) = (0, 0);
            for q in data(60, 32, 99) {
                let want = h.exact(&q, 10, &admit);
                let got = h.search(&q, 10, 128, &admit);
                assert!(got.iter().all(|g| admit(g.id)));
                total += want.len();
                found += want.iter().filter(|w| got.iter().any(|g| g.id == w.id)).count();
            }
            let recall = found as f64 / total as f64;
            assert!(recall > 0.93, "recall {recall} with 1/{modulo} visible");
        }
        // A saved graph must give identical answers, and a damaged one must be refused.
        let mut again = Hnsw::default();
        for i in 0..4000 {
            again.push(h.vec(i));
        }
        let mut broken = h.graph().clone();
        broken.links0[5] = u32::MAX;
        again.restore(broken);
        assert_eq!(again.linked(), 0);
        again.restore(h.graph().clone());
        assert_eq!(again.linked(), 4000);
        let q = &data(1, 32, 5)[0];
        assert_eq!(h.search(q, 10, 64, &|_| true), again.search(q, 10, 64, &|_| true));
    }
}
