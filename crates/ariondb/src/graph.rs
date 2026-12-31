//! Adjacency lists in compressed sparse row (CSR) form.
//!
//! All neighbours of all nodes sit in one array; `offsets[n]..offsets[n + 1]` is the
//! slice for node n. That is compact and fast to walk but expensive to insert into, so
//! new links go to a small overlay that is folded in once it grows.
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Adjacency {
    offsets: Vec<u32>,
    targets: Vec<u32>,
    overlay: HashMap<u32, Vec<u32>>,
    pending: usize,
}

impl Adjacency {
    pub fn add(&mut self, from: u32, to: u32) {
        self.overlay.entry(from).or_default().push(to);
        self.pending += 1;
        if self.pending > 1024 + self.targets.len() / 4 {
            self.fold();
        }
    }
    fn base(&self, n: u32) -> &[u32] {
        match self.offsets.get(n as usize..n as usize + 2) {
            Some(w) => &self.targets[w[0] as usize..w[1] as usize],
            None => &[],
        }
    }
    /// Newest links first.
    pub fn of(&self, n: u32) -> impl Iterator<Item = u32> + '_ {
        let new = self.overlay.get(&n).map_or(&[][..], |v| v);
        new.iter().rev().chain(self.base(n).iter().rev()).copied()
    }
    pub fn degree(&self, n: u32) -> usize {
        self.base(n).len() + self.overlay.get(&n).map_or(0, Vec::len)
    }
    fn fold(&mut self) {
        let nodes = self.overlay.keys().map(|k| *k as usize + 1).max().unwrap_or(0).max(self.offsets.len().saturating_sub(1));
        let mut offsets = Vec::with_capacity(nodes + 1);
        let mut targets = Vec::with_capacity(self.targets.len() + self.pending);
        offsets.push(0);
        for n in 0..nodes as u32 {
            targets.extend_from_slice(self.base(n));
            if let Some(v) = self.overlay.get(&n) {
                targets.extend_from_slice(v);
            }
            offsets.push(targets.len() as u32);
        }
        *self = Adjacency { offsets, targets, overlay: HashMap::new(), pending: 0 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_a_plain_map() {
        let (mut a, mut m, mut s) = (Adjacency::default(), HashMap::<u32, Vec<u32>>::new(), 7u32);
        for i in 0..20_000 {
            s = s.wrapping_mul(1103515245).wrapping_add(12345);
            let from = (s >> 8) % 300;
            a.add(from, i);
            m.entry(from).or_default().push(i);
        }
        for n in 0..310 {
            let mut want = m.get(&n).cloned().unwrap_or_default();
            assert_eq!(a.degree(n), want.len());
            want.reverse();
            assert_eq!(a.of(n).collect::<Vec<_>>(), want);
        }
    }
}
