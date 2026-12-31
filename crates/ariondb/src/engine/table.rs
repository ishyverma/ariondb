//! Sorted string tables (SSTs): immutable, sorted, checksummed files.
//!
//! ```text
//! [block]* [index] [bloom] [footer]
//! block  = entries | crc32
//! footer = index_off(8) index_len(4) bloom_off(8) bloom_len(4) count(8) max_seq(8) crc(4) magic(8)
//! ```
//! A lookup asks the bloom filter ("definitely not here" is the common answer),
//! binary-searches the in-memory index, then reads exactly one block.
use super::cache::BlockCache;
use super::wal::Cursor;
use super::{IKey, Value};
use crate::error::{corrupt, Result};
use std::cmp::Reverse;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const MAGIC: &[u8; 8] = b"ARIONSST";
const FOOTER: usize = 52;
const BLOCK: usize = 4096;

fn hash(key: &[u8]) -> u64 {
    // FNV-1a with a strong final mix; only used for the bloom filter.
    let mut h = 0xcbf29ce484222325u64;
    for b in key {
        h = (h ^ *b as u64).wrapping_mul(0x100000001b3);
    }
    h = (h ^ (h >> 32)).wrapping_mul(0xd6e8feb86659fd93);
    h ^ (h >> 32)
}

struct Bloom(Vec<u8>);
impl Bloom {
    const PROBES: u64 = 7;
    fn build(hashes: &[u64]) -> Bloom {
        let mut b = Bloom(vec![0; (hashes.len() * 10).div_ceil(8).max(8)]);
        for h in hashes {
            for bit in b.bits(*h) {
                b.0[bit / 8] |= 1 << (bit % 8);
            }
        }
        b
    }
    fn bits(&self, h: u64) -> impl Iterator<Item = usize> {
        let (n, step) = (self.0.len() as u64 * 8, h.rotate_left(32) | 1);
        (0..Self::PROBES).map(move |i| (h.wrapping_add(i.wrapping_mul(step)) % n) as usize)
    }
    fn may_contain(&self, key: &[u8]) -> bool {
        self.bits(hash(key)).all(|bit| self.0[bit / 8] & (1 << (bit % 8)) != 0)
    }
}

fn put_entry(buf: &mut Vec<u8>, k: &IKey, v: &Value) {
    buf.extend_from_slice(&(k.key.len() as u16).to_le_bytes());
    buf.extend_from_slice(&k.key);
    buf.extend_from_slice(&k.seq.0.to_le_bytes());
    buf.push(v.is_some() as u8);
    let v = v.as_deref().unwrap_or(&[]);
    buf.extend_from_slice(&(v.len() as u32).to_le_bytes());
    buf.extend_from_slice(v);
}

/// Borrowed view of one entry: (key, sequence, value).
type Entry<'a> = (&'a [u8], u64, Option<&'a [u8]>);

fn entry<'a>(c: &mut Cursor<'a>) -> Result<Entry<'a>> {
    let klen = c.u16()? as usize;
    let key = c.take(klen)?;
    let seq = c.u64()?;
    let put = c.u8()? == 1;
    let vlen = c.u32()? as usize;
    let v = c.take(vlen)?;
    Ok((key, seq, put.then_some(v)))
}

pub(super) struct TableBuilder {
    path: PathBuf,
    out: BufWriter<File>,
    pos: u64,
    block: Vec<u8>,
    last: Option<IKey>,
    index: Vec<u8>,
    hashes: Vec<u64>,
    count: u64,
    max_seq: u64,
}

impl TableBuilder {
    pub fn new(path: PathBuf) -> Result<Self> {
        let out = BufWriter::with_capacity(1 << 17, File::create(&path)?);
        Ok(TableBuilder {
            path, out, pos: 0, block: vec![], last: None, index: vec![], hashes: vec![], count: 0, max_seq: 0,
        })
    }
    pub fn size(&self) -> u64 {
        self.pos + self.block.len() as u64
    }
    pub fn last_key(&self) -> Option<&[u8]> {
        self.last.as_ref().map(|k| &*k.key)
    }
    pub fn add(&mut self, k: IKey, v: &Value) -> Result<()> {
        if self.last_key() != Some(&k.key) {
            self.hashes.push(hash(&k.key));
        }
        put_entry(&mut self.block, &k, v);
        self.count += 1;
        self.max_seq = self.max_seq.max(k.seq.0);
        self.last = Some(k);
        if self.block.len() >= BLOCK {
            self.end_block()?;
        }
        Ok(())
    }
    fn section(&mut self, mut data: Vec<u8>) -> Result<(u64, u32)> {
        let crc = crc32fast::hash(&data);
        data.extend_from_slice(&crc.to_le_bytes());
        self.out.write_all(&data)?;
        let at = (self.pos, data.len() as u32);
        self.pos += data.len() as u64;
        Ok(at)
    }
    fn end_block(&mut self) -> Result<()> {
        if self.block.is_empty() {
            return Ok(());
        }
        let block = std::mem::take(&mut self.block);
        let (off, len) = self.section(block)?;
        let last = self.last.clone().expect("a non-empty block has a last key");
        put_entry(&mut self.index, &last, &None);
        self.index.extend_from_slice(&off.to_le_bytes());
        self.index.extend_from_slice(&len.to_le_bytes());
        Ok(())
    }
    pub fn finish(mut self) -> Result<PathBuf> {
        self.end_block()?;
        let index = std::mem::take(&mut self.index);
        let (io, il) = self.section(index)?;
        let bloom = Bloom::build(&self.hashes).0;
        let (bo, bl) = self.section(bloom)?;
        let mut f = Vec::with_capacity(FOOTER);
        f.extend_from_slice(&io.to_le_bytes());
        f.extend_from_slice(&il.to_le_bytes());
        f.extend_from_slice(&bo.to_le_bytes());
        f.extend_from_slice(&bl.to_le_bytes());
        f.extend_from_slice(&self.count.to_le_bytes());
        f.extend_from_slice(&self.max_seq.to_le_bytes());
        let crc = crc32fast::hash(&f);
        f.extend_from_slice(&crc.to_le_bytes());
        f.extend_from_slice(MAGIC);
        self.out.write_all(&f)?;
        self.out.flush()?;
        self.out.get_ref().sync_all()?;
        Ok(self.path)
    }
}

pub(super) struct Table {
    pub no: u64,
    pub size: u64,
    pub max_seq: u64,
    pub first: Box<[u8]>,
    pub last: Box<[u8]>,
    path: PathBuf,
    file: File,
    index: Vec<(IKey, u64, u32)>,
    bloom: Bloom,
    /// Set once compaction replaced this file; it is deleted when the last reader lets go.
    pub obsolete: AtomicBool,
}

impl Drop for Table {
    fn drop(&mut self) {
        if self.obsolete.load(Ordering::Acquire) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(unix)]
fn read_at(f: &File, buf: &mut [u8], off: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(f, buf, off)
}
#[cfg(windows)]
fn read_at(f: &File, mut buf: &mut [u8], mut off: u64) -> std::io::Result<()> {
    while !buf.is_empty() {
        let n = std::os::windows::fs::FileExt::seek_read(f, buf, off)?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        buf = &mut buf[n..];
        off += n as u64;
    }
    Ok(())
}

impl Table {
    pub fn open(path: &Path, no: u64) -> Result<Table> {
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        let bad = |what: &str| corrupt(format!("{}: {what}", path.display()));
        if size < FOOTER as u64 {
            return Err(bad("file is too short"));
        }
        let mut f = [0; FOOTER];
        read_at(&file, &mut f, size - FOOTER as u64)?;
        if &f[44..] != MAGIC || crc32fast::hash(&f[..40]).to_le_bytes() != f[40..44] {
            return Err(bad("damaged footer"));
        }
        let mut c = Cursor(&f);
        let (io, il, bo, bl) = (c.u64()?, c.u32()?, c.u64()?, c.u32()?);
        let (_count, max_seq) = (c.u64()?, c.u64()?);
        let index_raw = read_section(&file, size, io, il).map_err(|_| bad("damaged index"))?;
        let bloom = Bloom(read_section(&file, size, bo, bl).map_err(|_| bad("damaged bloom filter"))?);
        let mut index = vec![];
        let mut c = Cursor(&index_raw);
        while !c.0.is_empty() {
            let (k, s, _) = entry(&mut c)?;
            index.push((IKey { key: k.into(), seq: Reverse(s) }, c.u64()?, c.u32()?));
        }
        let last = index.last().ok_or_else(|| bad("no blocks"))?.0.key.clone();
        let block = read_section(&file, size, index[0].1, index[0].2).map_err(|_| bad("damaged first block"))?;
        let first = entry(&mut Cursor(&block))?.0.into();
        Ok(Table {
            no, size, max_seq, first, last, path: path.into(), file, index, bloom,
            obsolete: AtomicBool::new(false),
        })
    }

    fn block(&self, i: usize, cache: Option<&BlockCache>) -> Result<Arc<Vec<u8>>> {
        if let Some(b) = cache.and_then(|c| c.get(self.no, i as u32)) {
            return Ok(b);
        }
        let (_, off, len) = &self.index[i];
        let b = read_section(&self.file, self.size, *off, *len)
            .map_err(|e| corrupt(format!("{} block {i}: {e}", self.path.display())))?;
        let b = Arc::new(b);
        if let Some(c) = cache {
            c.insert(self.no, i as u32, b.clone());
        }
        Ok(b)
    }

    /// Newest version of `key` with sequence <= `seq`. Outer None = not in this file.
    pub fn get(&self, key: &[u8], seq: u64, cache: &BlockCache) -> Result<Option<Value>> {
        if !self.bloom.may_contain(key) {
            return Ok(None);
        }
        let i = self.index.partition_point(|(k, ..)| (&*k.key, k.seq) < (key, Reverse(seq)));
        if i == self.index.len() {
            return Ok(None);
        }
        let block = self.block(i, Some(cache))?;
        let mut c = Cursor(&block);
        while !c.0.is_empty() {
            let (k, s, v) = entry(&mut c)?;
            if k == key && s <= seq {
                return Ok(Some(v.map(Into::into)));
            }
            if k > key {
                break;
            }
        }
        Ok(None)
    }

    /// Iterates entries whose key is >= `from`. Bypasses the cache so that big
    /// scans and compactions do not evict hot blocks.
    pub fn iter_from<'a>(&'a self, from: &'a [u8]) -> impl Iterator<Item = Result<(IKey, Value)>> + 'a {
        let start = self.index.partition_point(|(k, ..)| &*k.key < from);
        (start..self.index.len()).flat_map(move |i| {
            let read = || -> Result<Vec<(IKey, Value)>> {
                let block = self.block(i, None)?;
                let (mut c, mut out) = (Cursor(&block), vec![]);
                while !c.0.is_empty() {
                    let (k, s, v) = entry(&mut c)?;
                    if k >= from {
                        out.push((IKey { key: k.into(), seq: Reverse(s) }, v.map(Into::into)));
                    }
                }
                Ok(out)
            };
            match read() {
                Ok(v) => v.into_iter().map(Ok).collect::<Vec<_>>(),
                Err(e) => vec![Err(e)],
            }
        })
    }
}

fn read_section(f: &File, size: u64, off: u64, len: u32) -> Result<Vec<u8>> {
    if len < 4 || off.checked_add(len as u64).is_none_or(|end| end > size) {
        return Err(corrupt("section lies outside the file"));
    }
    let mut b = vec![0; len as usize];
    read_at(f, &mut b, off)?;
    let crc = b.split_off(len as usize - 4);
    if crc32fast::hash(&b).to_le_bytes() != crc[..] {
        return Err(corrupt("checksum mismatch"));
    }
    Ok(b)
}
