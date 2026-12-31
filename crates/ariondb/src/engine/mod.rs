//! A log-structured merge tree (LSM), written from scratch.
//!
//! Write path: WAL -> memtable (skip list) -> L0 files -> compaction into L1..L6.
//! Read path:  memtable -> frozen memtables -> L0 (newest first) -> one file per level.
//!
//! Every write gets a sequence number and old versions are kept while a snapshot
//! needs them (MVCC), so readers see one consistent moment and never wait for writers.
mod cache;
mod table;
mod wal;

use crate::error::{corrupt, invalid, Error, Result};
use cache::BlockCache;
use crossbeam_skiplist::SkipMap;
use parking_lot::{Condvar, Mutex, RwLock};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use table::{Table, TableBuilder};
use wal::Wal;

const LEVELS: usize = 7;
const L0_COMPACT: usize = 4;
const L0_STALL: usize = 12;
const MAX_FROZEN: usize = 2;

pub(crate) type Value = Option<Box<[u8]>>; // None is a tombstone

/// Sorts by key, then newest version first.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) struct IKey {
    key: Box<[u8]>,
    seq: Reverse<u64>,
}

#[derive(Default)]
pub(crate) struct Batch {
    ops: Vec<(Box<[u8]>, Value)>,
    bytes: usize,
}
impl Batch {
    pub fn put(&mut self, key: &[u8], value: Vec<u8>) {
        self.bytes += key.len() + value.len() + 7;
        self.ops.push((key.into(), Some(value.into())));
    }
    /// The database itself forgets by destroying keys, so only tests delete today.
    #[allow(dead_code)]
    pub fn delete(&mut self, key: &[u8]) {
        self.bytes += key.len() + 7;
        self.ops.push((key.into(), None));
    }
    pub fn bytes(&self) -> usize {
        self.bytes
    }
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
}

/// When a write counts as done.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Durability {
    /// Flushed to the physical disk. Survives power loss.
    #[default]
    Full,
    /// Handed to the operating system. Survives a process crash, not power loss.
    Process,
}

#[derive(Clone)]
pub(crate) struct EngineOptions {
    pub durability: Durability,
    pub memtable_bytes: usize,
    pub cache_bytes: usize,
}

struct MemTable {
    map: SkipMap<IKey, Value>,
    bytes: AtomicUsize,
    wal_no: u64,
}
impl MemTable {
    fn new(wal_no: u64) -> Arc<Self> {
        Arc::new(MemTable { map: SkipMap::new(), bytes: AtomicUsize::new(0), wal_no })
    }
    fn insert(&self, k: IKey, v: Value) {
        self.bytes.fetch_add(k.key.len() + v.as_ref().map_or(0, |v| v.len()) + 64, Ordering::Relaxed);
        self.map.insert(k, v);
    }
    fn get(&self, key: &[u8], seq: u64) -> Option<Value> {
        let e = self.map.lower_bound(std::ops::Bound::Included(&IKey { key: key.into(), seq: Reverse(seq) }))?;
        (*e.key().key == *key).then(|| e.value().clone())
    }
}

type Levels = Vec<Vec<Arc<Table>>>;

/// Everything a reader needs, swapped as one unit.
#[derive(Clone)]
struct State {
    mem: Arc<MemTable>,
    frozen: Vec<Arc<MemTable>>, // oldest first
    levels: Levels,
}

struct Writer {
    wal: Wal,
    last_seq: u64,
}
#[derive(Default)]
struct SyncState {
    done: u64,
    running: bool,
}
#[derive(Default)]
struct Background {
    stop: bool,
    compact_all: bool,
    busy: bool,
}

#[derive(Serialize, Deserialize, Default)]
struct Manifest {
    next_file: u64,
    last_seq: u64,
    first_wal: u64,
    levels: Vec<Vec<u64>>,
}

type KeepFn = Box<dyn Fn(&[u8]) -> bool + Send + Sync>;

struct Inner {
    dir: PathBuf,
    opts: EngineOptions,
    state: RwLock<Arc<State>>,
    writer: Mutex<Writer>,
    sync: Mutex<SyncState>,
    sync_cv: Condvar,
    visible: AtomicU64,
    snapshots: Mutex<BTreeMap<u64, usize>>,
    next_file: AtomicU64,
    cache: BlockCache,
    bg: Mutex<Background>,
    bg_cv: Condvar,
    failure: RwLock<Option<String>>,
    /// Compaction drops records for which this returns false (forgotten scopes).
    keep: KeepFn,
}

pub(crate) struct Engine {
    inner: Arc<Inner>,
    thread: Option<JoinHandle<()>>,
}

/// Pins a moment in time; compaction keeps every version it can see.
pub(crate) struct Snapshot {
    inner: Arc<Inner>,
    seq: u64,
}
impl Drop for Snapshot {
    fn drop(&mut self) {
        let mut s = self.inner.snapshots.lock();
        if let Some(n) = s.get_mut(&self.seq) {
            *n -= 1;
            if *n == 0 {
                s.remove(&self.seq);
            }
        }
    }
}

pub(crate) fn sync_dir(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

/// Replaces a file so that a crash leaves either the old or the new content.
pub(crate) fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("tmp");
    let mut f = File::create(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)?;
    sync_dir(path.parent().unwrap_or(Path::new(".")))
}

fn wal_path(dir: &Path, no: u64) -> PathBuf {
    dir.join(format!("{no:08}.wal"))
}
fn sst_path(dir: &Path, no: u64) -> PathBuf {
    dir.join(format!("{no:08}.sst"))
}

fn read_manifest(dir: &Path) -> Result<Manifest> {
    let path = dir.join("MANIFEST");
    let raw = match std::fs::read(&path) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // Never treat existing data as an empty database.
            let orphans = std::fs::read_dir(dir)?
                .flatten()
                .any(|f| f.path().extension().is_some_and(|e| e == "sst" || e == "wal"));
            if orphans {
                return Err(corrupt("MANIFEST is missing but data files exist"));
            }
            return Ok(Manifest { next_file: 1, ..Default::default() });
        }
        Err(e) => return Err(e.into()),
    };
    if raw.len() < 4 || crc32fast::hash(&raw[4..]).to_le_bytes() != raw[..4] {
        return Err(corrupt("MANIFEST checksum mismatch"));
    }
    postcard::from_bytes(&raw[4..]).map_err(|_| corrupt("MANIFEST cannot be decoded"))
}

fn write_manifest(dir: &Path, m: &Manifest) -> Result<()> {
    let body = postcard::to_allocvec(m).map_err(|e| corrupt(e.to_string()))?;
    let mut out = crc32fast::hash(&body).to_le_bytes().to_vec();
    out.extend(body);
    atomic_write(&dir.join("MANIFEST"), &out)
}

impl Engine {
    pub fn open(dir: &Path, opts: EngineOptions, keep: KeepFn) -> Result<Engine> {
        let m = read_manifest(dir)?;
        let mut levels: Levels = vec![vec![]; LEVELS];
        for (l, files) in m.levels.iter().enumerate() {
            for no in files {
                let slot = levels.get_mut(l).ok_or_else(|| corrupt("MANIFEST has too many levels"))?;
                slot.push(Arc::new(Table::open(&sst_path(dir, *no), *no)?));
            }
        }
        // Collect logs to replay; delete leftovers from an interrupted flush or compaction.
        let (mut wals, mut stale) = (vec![], vec![]);
        let mut next = m.next_file;
        for f in std::fs::read_dir(dir)?.flatten() {
            let p = f.path();
            let Some(no) = p.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse::<u64>().ok()) else { continue };
            next = next.max(no + 1);
            match p.extension().and_then(|e| e.to_str()) {
                Some("wal") if no >= m.first_wal => wals.push(no),
                Some("wal") => stale.push(p),
                Some("sst") if !m.levels.iter().flatten().any(|n| *n == no) => stale.push(p),
                _ => {}
            }
        }
        wals.sort_unstable();
        let mem = MemTable::new(0);
        let mut last_seq = m.last_seq;
        for no in &wals {
            last_seq = last_seq.max(wal::replay(&wal_path(dir, *no), |k, v| mem.insert(k, v))?);
        }
        if !mem.map.is_empty() {
            levels[0].push(Arc::new(write_memtable(dir, next, &mem)?));
            next += 1;
        }
        let wal_no = next;
        let wal = Wal::create(&wal_path(dir, wal_no))?;
        sync_dir(dir)?;
        next += 1;
        write_manifest(dir, &Manifest { next_file: next, last_seq, first_wal: wal_no, levels: numbers(&levels) })?;
        for no in wals {
            let _ = std::fs::remove_file(wal_path(dir, no));
        }
        for p in stale {
            let _ = std::fs::remove_file(p);
        }
        let inner = Arc::new(Inner {
            dir: dir.into(),
            cache: BlockCache::new(opts.cache_bytes),
            opts,
            state: RwLock::new(Arc::new(State { mem: MemTable::new(wal_no), frozen: vec![], levels })),
            writer: Mutex::new(Writer { wal, last_seq }),
            sync: Mutex::new(SyncState { done: last_seq, running: false }),
            sync_cv: Condvar::new(),
            visible: AtomicU64::new(last_seq),
            snapshots: Mutex::default(),
            next_file: AtomicU64::new(next),
            bg: Mutex::default(),
            bg_cv: Condvar::new(),
            failure: RwLock::new(None),
            keep,
        });
        let worker = inner.clone();
        let thread = std::thread::Builder::new().name("ariondb-compaction".into()).spawn(move || worker.background())?;
        Ok(Engine { inner, thread: Some(thread) })
    }

    /// Applies a batch atomically. When this returns Ok the write is durable
    /// (per the durability option) and visible.
    pub fn commit(&self, batch: Batch) -> Result<()> {
        if batch.is_empty() {
            return Ok(());
        }
        if batch.bytes > 1 << 30 {
            return Err(invalid("batch is larger than 1 GiB"));
        }
        let i = &*self.inner;
        let seq = {
            let mut w = i.writer.lock();
            i.check()?;
            i.make_room(&mut w)?;
            let first = w.last_seq + 1;
            w.wal.append(first, &batch).map_err(|e| i.fail(e))?;
            let mem = i.state.read().mem.clone();
            for (n, (key, v)) in batch.ops.into_iter().enumerate() {
                w.last_seq = first + n as u64;
                mem.insert(IKey { key, seq: Reverse(w.last_seq) }, v);
            }
            if i.opts.durability == Durability::Process {
                i.visible.store(w.last_seq, Ordering::Release);
                return Ok(());
            }
            w.last_seq
        };
        i.sync_to(seq)
    }

    /// Forces everything written so far onto the disk, whatever the durability mode.
    pub fn sync(&self) -> Result<()> {
        let seq = self.inner.writer.lock().last_seq;
        self.inner.sync_to(seq)
    }

    pub fn get(&self, key: &[u8]) -> Result<Value> {
        // State first, sequence second: compaction may only drop versions that are
        // invisible to states taken after it, never ones this state still needs.
        let state = self.inner.state.read().clone();
        let seq = self.inner.visible.load(Ordering::Acquire);
        self.inner.lookup(&state, key, seq)
    }

    pub fn snapshot(&self) -> Snapshot {
        let mut s = self.inner.snapshots.lock();
        let seq = self.inner.visible.load(Ordering::Acquire);
        *s.entry(seq).or_default() += 1;
        Snapshot { inner: self.inner.clone(), seq }
    }

    /// Visits live keys starting with `prefix`, in order, as of the snapshot.
    pub fn scan(&self, prefix: &[u8], snap: &Snapshot, mut f: impl FnMut(&[u8], &[u8]) -> Result<()>) -> Result<()> {
        let state = self.inner.state.read().clone();
        let start = IKey { key: prefix.into(), seq: Reverse(u64::MAX) };
        let mut sources: Vec<Source> = vec![];
        for m in state.frozen.iter().chain([&state.mem]) {
            let range = m.map.range(start.clone()..);
            sources.push(Box::new(range.map(|e| Ok((e.key().clone(), e.value().clone())))));
        }
        for t in state.levels.iter().flatten() {
            if *t.last >= *prefix && (*t.first <= *prefix || t.first.starts_with(prefix)) {
                sources.push(Box::new(t.iter_from(prefix)));
            }
        }
        let mut done: Option<Box<[u8]>> = None;
        for item in Merge::new(sources)? {
            let (k, v) = item?;
            if !k.key.starts_with(prefix) {
                break;
            }
            if k.seq.0 > snap.seq || done.as_ref() == Some(&k.key) {
                continue;
            }
            if let Some(v) = v {
                f(&k.key, &v)?;
            }
            done = Some(k.key);
        }
        Ok(())
    }

    /// Writes the memtable out to files and waits for it.
    pub fn flush(&self) -> Result<()> {
        let i = &*self.inner;
        {
            let mut w = i.writer.lock();
            i.check()?;
            if !i.state.read().mem.map.is_empty() {
                i.rotate(&mut w)?;
            }
        }
        i.wait_until(|i, _| i.state.read().frozen.is_empty())
    }

    /// Rewrites every file, dropping dead versions and forgotten scopes.
    pub fn compact_all(&self) -> Result<()> {
        self.flush()?;
        self.inner.bg.lock().compact_all = true;
        self.inner.bg_cv.notify_all();
        self.inner.wait_until(|_, bg| !bg.compact_all && !bg.busy)
    }

    /// Re-reads every block of every file and checks the checksums.
    pub fn verify(&self) -> Result<u64> {
        let state = self.inner.state.read().clone();
        let mut n = 0;
        for t in state.levels.iter().flatten() {
            for e in t.iter_from(&[]) {
                e?;
                n += 1;
            }
        }
        Ok(n)
    }

    /// (files per level, bytes in files)
    pub fn shape(&self) -> (Vec<usize>, u64) {
        let s = self.inner.state.read().clone();
        (s.levels.iter().map(Vec::len).collect(), s.levels.iter().flatten().map(|t| t.size).sum())
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.sync();
        self.inner.bg.lock().stop = true;
        self.inner.bg_cv.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Inner {
    fn check(&self) -> Result<()> {
        match &*self.failure.read() {
            Some(m) => Err(Error::Poisoned(m.clone())),
            None => Ok(()),
        }
    }
    /// After a failed write or fsync we cannot know what reached the disk, so the
    /// only safe thing is to refuse more writes until the database is reopened.
    fn fail(&self, e: Error) -> Error {
        self.failure.write().get_or_insert_with(|| e.to_string());
        self.bg_cv.notify_all();
        self.sync_cv.notify_all();
        e
    }

    /// Group commit: one thread flushes the disk on behalf of everyone waiting.
    fn sync_to(&self, seq: u64) -> Result<()> {
        let mut s = self.sync.lock();
        loop {
            self.check()?;
            if s.done >= seq {
                return Ok(());
            }
            if s.running {
                self.sync_cv.wait(&mut s);
                continue;
            }
            s.running = true;
            drop(s);
            let (file, upto) = {
                let w = self.writer.lock();
                (w.wal.file.clone(), w.last_seq)
            };
            let r = file.sync_data();
            s = self.sync.lock();
            s.running = false;
            match r {
                Ok(()) => {
                    s.done = s.done.max(upto);
                    self.visible.fetch_max(upto, Ordering::AcqRel);
                }
                Err(e) => return Err(self.fail(e.into())),
            }
            self.sync_cv.notify_all();
        }
    }

    fn make_room(&self, w: &mut Writer) -> Result<()> {
        if self.state.read().mem.bytes.load(Ordering::Relaxed) < self.opts.memtable_bytes {
            return Ok(());
        }
        // Backpressure: let compaction catch up instead of piling up files.
        self.wait_until(|i, _| {
            let s = i.state.read();
            s.frozen.len() < MAX_FROZEN && s.levels[0].len() < L0_STALL
        })?;
        self.rotate(w)
    }

    fn rotate(&self, w: &mut Writer) -> Result<()> {
        w.wal.file.sync_data().map_err(|e| self.fail(e.into()))?;
        let no = self.next_file.fetch_add(1, Ordering::Relaxed);
        let wal = Wal::create(&wal_path(&self.dir, no))?;
        sync_dir(&self.dir)?;
        w.wal = wal;
        {
            let mut s = self.state.write();
            let mut n = State::clone(&s);
            n.frozen.push(std::mem::replace(&mut n.mem, MemTable::new(no)));
            *s = Arc::new(n);
        }
        let _g = self.bg.lock();
        self.bg_cv.notify_all();
        Ok(())
    }

    fn wait_until(&self, ok: impl Fn(&Inner, &Background) -> bool) -> Result<()> {
        let mut bg = self.bg.lock();
        loop {
            self.check()?;
            if ok(self, &bg) {
                return Ok(());
            }
            self.bg_cv.wait(&mut bg);
        }
    }

    fn lookup(&self, s: &State, key: &[u8], seq: u64) -> Result<Value> {
        if let Some(v) = s.mem.get(key, seq) {
            return Ok(v);
        }
        for m in s.frozen.iter().rev() {
            if let Some(v) = m.get(key, seq) {
                return Ok(v);
            }
        }
        for t in s.levels[0].iter().rev() {
            if let Some(v) = t.get(key, seq, &self.cache)? {
                return Ok(v);
            }
        }
        for level in &s.levels[1..] {
            // Files in a level never overlap, so at most one can hold the key.
            let i = level.partition_point(|t| *t.last < *key);
            if let Some(t) = level.get(i).filter(|t| *t.first <= *key) {
                if let Some(v) = t.get(key, seq, &self.cache)? {
                    return Ok(v);
                }
            }
        }
        Ok(None)
    }

    fn background(&self) {
        loop {
            let all = {
                let mut bg = self.bg.lock();
                bg.busy = false;
                self.bg_cv.notify_all();
                loop {
                    if bg.stop || self.failure.read().is_some() {
                        return;
                    }
                    let s = self.state.read().clone();
                    if !s.frozen.is_empty() || bg.compact_all || pick(&s.levels).is_some() {
                        break;
                    }
                    self.bg_cv.wait(&mut bg);
                }
                bg.busy = true;
                bg.compact_all
            };
            let s = self.state.read().clone();
            let r = if let Some(m) = s.frozen.first() {
                self.flush_one(m)
            } else if all {
                let r = self.compact_everything(&s.levels);
                self.bg.lock().compact_all = false;
                r
            } else if let Some(l) = pick(&s.levels) {
                self.compact_level(&s.levels, l)
            } else {
                Ok(())
            };
            if let Err(e) = r {
                self.fail(e);
            }
        }
    }

    /// Saves the new file layout, then makes it visible. Only the background thread calls this.
    fn install(&self, levels: Levels, flushed: bool) -> Result<()> {
        let (first_wal, frozen) = {
            let s = self.state.read();
            let frozen: Vec<_> = s.frozen.iter().skip(flushed as usize).cloned().collect();
            (frozen.first().unwrap_or(&s.mem).wal_no, frozen)
        };
        let last_seq = levels.iter().flatten().map(|t| t.max_seq).max().unwrap_or(0).max(self.visible.load(Ordering::Acquire));
        let m = Manifest { next_file: self.next_file.load(Ordering::Relaxed), last_seq, first_wal, levels: numbers(&levels) };
        write_manifest(&self.dir, &m)?;
        let mut s = self.state.write();
        // A writer may have frozen another memtable while the manifest was written.
        let mut n = State::clone(&s);
        n.frozen.drain(..flushed as usize);
        debug_assert!(n.frozen.len() >= frozen.len());
        n.levels = levels;
        *s = Arc::new(n);
        Ok(())
    }

    fn flush_one(&self, m: &Arc<MemTable>) -> Result<()> {
        let no = self.next_file.fetch_add(1, Ordering::Relaxed);
        let table = write_memtable(&self.dir, no, m)?;
        let mut levels = self.state.read().levels.clone();
        levels[0].push(Arc::new(table));
        self.install(levels, true)?;
        let _ = std::fs::remove_file(wal_path(&self.dir, m.wal_no));
        Ok(())
    }

    fn compact_level(&self, levels: &Levels, l: usize) -> Result<()> {
        let from: Vec<_> = if l == 0 {
            levels[0].clone()
        } else {
            // Oldest file first: a cheap way to rotate through the key space.
            levels[l].iter().min_by_key(|t| t.no).cloned().into_iter().collect()
        };
        let lo = from.iter().map(|t| &t.first).min().unwrap().clone();
        let hi = from.iter().map(|t| &t.last).max().unwrap().clone();
        let (into, rest): (Vec<_>, Vec<_>) =
            levels[l + 1].iter().cloned().partition(|t| t.last >= lo && t.first <= hi);
        let bottom = levels[l + 2..].iter().all(Vec::is_empty);
        let inputs: Vec<_> = from.iter().chain(&into).cloned().collect();
        let made = self.merge(&inputs, bottom)?;
        let mut next = levels.clone();
        next[l].retain(|t| !from.iter().any(|f| f.no == t.no));
        next[l + 1] = rest;
        next[l + 1].extend(made);
        next[l + 1].sort_by(|a, b| a.first.cmp(&b.first));
        self.replace(next, &inputs)
    }

    fn compact_everything(&self, levels: &Levels) -> Result<()> {
        let inputs: Vec<_> = levels.iter().flatten().cloned().collect();
        if inputs.is_empty() {
            return Ok(());
        }
        let total: u64 = inputs.iter().map(|t| t.size).sum();
        let target = (1..LEVELS - 1).find(|l| total <= level_limit(*l)).unwrap_or(LEVELS - 1);
        let mut next: Levels = vec![vec![]; LEVELS];
        next[target] = self.merge(&inputs, true)?;
        self.replace(next, &inputs)
    }

    fn replace(&self, next: Levels, old: &[Arc<Table>]) -> Result<()> {
        self.install(next, false)?;
        for t in old {
            t.obsolete.store(true, Ordering::Release);
        }
        Ok(())
    }

    fn merge(&self, inputs: &[Arc<Table>], bottom: bool) -> Result<Vec<Arc<Table>>> {
        let oldest_reader = {
            let s = self.snapshots.lock();
            s.keys().next().copied().unwrap_or_else(|| self.visible.load(Ordering::Acquire))
        };
        let sources = inputs.iter().map(|t| Box::new(t.iter_from(&[])) as Source).collect();
        let mut paths = vec![];
        let mut out: Option<(u64, TableBuilder)> = None;
        let mut newer: Option<(Box<[u8]>, u64)> = None; // previous version of this key
        for item in Merge::new(sources)? {
            let (k, v) = item?;
            let shadowed = matches!(&newer, Some((key, seq)) if *key == k.key && *seq <= oldest_reader);
            newer = Some((k.key.clone(), k.seq.0));
            let dead = v.is_none() && bottom && k.seq.0 <= oldest_reader;
            if shadowed || dead || !(self.keep)(&k.key) {
                continue;
            }
            // Versions of one key stay in one file, or lookups would miss some.
            if out.as_ref().is_some_and(|(_, b)| b.size() >= 8 << 20 && b.last_key() != Some(&k.key)) {
                let (no, b) = out.take().unwrap();
                paths.push((no, b.finish()?));
            }
            if out.is_none() {
                let no = self.next_file.fetch_add(1, Ordering::Relaxed);
                out = Some((no, TableBuilder::new(sst_path(&self.dir, no))?));
            }
            out.as_mut().unwrap().1.add(k, &v)?;
        }
        if let Some((no, b)) = out {
            paths.push((no, b.finish()?));
        }
        sync_dir(&self.dir)?;
        paths.into_iter().map(|(no, p)| Ok(Arc::new(Table::open(&p, no)?))).collect()
    }
}

fn numbers(l: &Levels) -> Vec<Vec<u64>> {
    l.iter().map(|f| f.iter().map(|t| t.no).collect()).collect()
}
fn level_limit(l: usize) -> u64 {
    (32u64 << 20) * 10u64.pow(l as u32 - 1)
}
fn pick(levels: &Levels) -> Option<usize> {
    if levels[0].len() >= L0_COMPACT {
        return Some(0);
    }
    (1..LEVELS - 1).find(|l| levels[*l].iter().map(|t| t.size).sum::<u64>() > level_limit(*l))
}
fn write_memtable(dir: &Path, no: u64, m: &MemTable) -> Result<Table> {
    let path = sst_path(dir, no);
    let mut b = TableBuilder::new(path.clone())?;
    for e in m.map.iter() {
        b.add(e.key().clone(), e.value())?;
    }
    b.finish()?;
    sync_dir(dir)?;
    Table::open(&path, no)
}

type Source<'a> = Box<dyn Iterator<Item = Result<(IKey, Value)>> + 'a>;

/// K-way merge of sorted sources using a heap.
struct Merge<'a> {
    sources: Vec<Source<'a>>,
    heap: BinaryHeap<Reverse<(IKey, usize, Value)>>,
}
impl<'a> Merge<'a> {
    fn new(sources: Vec<Source<'a>>) -> Result<Self> {
        let mut m = Merge { heap: BinaryHeap::with_capacity(sources.len()), sources };
        for i in 0..m.sources.len() {
            m.pull(i)?;
        }
        Ok(m)
    }
    fn pull(&mut self, i: usize) -> Result<()> {
        if let Some(item) = self.sources[i].next() {
            let (k, v) = item?;
            self.heap.push(Reverse((k, i, v)));
        }
        Ok(())
    }
}
impl Iterator for Merge<'_> {
    type Item = Result<(IKey, Value)>;
    fn next(&mut self) -> Option<Self::Item> {
        let Reverse((k, i, v)) = self.heap.pop()?;
        if let Err(e) = self.pull(i) {
            self.heap.clear();
            return Some(Err(e));
        }
        Some(Ok((k, v)))
    }
}

#[cfg(test)]
mod tests;
