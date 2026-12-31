//! Sharded block cache with CLOCK eviction (a cheap approximation of LRU).
use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

type Id = (u64, u32);
struct Slot {
    data: Arc<Vec<u8>>,
    /// Second chance: set on every hit, cleared when the clock hand passes.
    hot: bool,
}
#[derive(Default)]
struct Shard {
    map: HashMap<Id, Slot>,
    ring: VecDeque<Id>,
    bytes: usize,
}
pub(super) struct BlockCache {
    shards: Vec<Mutex<Shard>>,
    per_shard: usize,
}

impl BlockCache {
    pub fn new(capacity: usize) -> Self {
        BlockCache { shards: (0..16).map(|_| Mutex::default()).collect(), per_shard: capacity / 16 }
    }
    fn shard(&self, (t, b): Id) -> &Mutex<Shard> {
        let h = (t.wrapping_mul(31).wrapping_add(b as u64)).wrapping_mul(0x9E3779B97F4A7C15);
        &self.shards[(h >> 60) as usize]
    }
    pub fn get(&self, table: u64, block: u32) -> Option<Arc<Vec<u8>>> {
        let mut s = self.shard((table, block)).lock();
        let slot = s.map.get_mut(&(table, block))?;
        slot.hot = true;
        Some(slot.data.clone())
    }
    pub fn insert(&self, table: u64, block: u32, data: Arc<Vec<u8>>) {
        let id = (table, block);
        let mut s = self.shard(id).lock();
        if data.len() > self.per_shard || s.map.contains_key(&id) {
            return;
        }
        s.bytes += data.len();
        s.map.insert(id, Slot { data, hot: false });
        s.ring.push_back(id);
        while s.bytes > self.per_shard {
            let Some(victim) = s.ring.pop_front() else { break };
            let slot = s.map.get_mut(&victim).expect("ring and map hold the same ids");
            if std::mem::take(&mut slot.hot) {
                s.ring.push_back(victim);
            } else {
                let gone = s.map.remove(&victim).unwrap();
                s.bytes -= gone.data.len();
            }
        }
    }
}
