//! Write-ahead log.
//!
//! Every batch is appended here before anything else happens, so a crash can be
//! repaired by replaying the file. One record is one atomic batch:
//!
//! ```text
//! magic(4) | crc32(4) | len(4) | payload(len)
//! payload = first_seq(8) | count(4) | { op(1) | klen(2) | key | vlen(4) | value }*
//! ```
use super::{Batch, IKey, Value};
use crate::error::{corrupt, Result};
use std::cmp::Reverse;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

const MAGIC: [u8; 4] = *b"\xA1WAL";
const HEADER: usize = 12;

pub(super) struct Wal {
    pub file: Arc<File>,
}

impl Wal {
    pub fn create(path: &Path) -> Result<Wal> {
        let file = OpenOptions::new().create_new(true).append(true).open(path)?;
        Ok(Wal { file: Arc::new(file) })
    }

    pub fn append(&mut self, first_seq: u64, batch: &Batch) -> Result<()> {
        let mut buf = Vec::with_capacity(HEADER + 12 + batch.bytes);
        buf.extend_from_slice(&MAGIC);
        buf.extend_from_slice(&[0; 8]);
        buf.extend_from_slice(&first_seq.to_le_bytes());
        buf.extend_from_slice(&(batch.ops.len() as u32).to_le_bytes());
        for (key, value) in &batch.ops {
            buf.push(value.is_some() as u8);
            buf.extend_from_slice(&(key.len() as u16).to_le_bytes());
            buf.extend_from_slice(key);
            let v = value.as_deref().unwrap_or(&[]);
            buf.extend_from_slice(&(v.len() as u32).to_le_bytes());
            buf.extend_from_slice(v);
        }
        let len = (buf.len() - HEADER) as u32;
        buf[8..12].copy_from_slice(&len.to_le_bytes());
        let crc = crc32fast::hash(&buf[8..]);
        buf[4..8].copy_from_slice(&crc.to_le_bytes());
        (&*self.file).write_all(&buf)?;
        Ok(())
    }
}

/// Little cursor that never panics on short input.
pub(super) struct Cursor<'a>(pub &'a [u8]);
impl<'a> Cursor<'a> {
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if self.0.len() < n {
            return Err(corrupt("record is shorter than its header says"));
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    pub fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
}

/// Returns the payload and total size of a valid record at the start of `b`.
fn record(b: &[u8]) -> Option<(&[u8], usize)> {
    if b.len() < HEADER || b[..4] != MAGIC {
        return None;
    }
    let crc = u32::from_le_bytes(b[4..8].try_into().unwrap());
    let len = u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize;
    let end = HEADER.checked_add(len)?;
    if b.len() < end || crc32fast::hash(&b[8..end]) != crc {
        return None;
    }
    Some((&b[HEADER..end], end))
}

/// Replays a log. A damaged *tail* is normal after a crash: that write was never
/// acknowledged, so it is dropped. Damage with valid records after it means lost
/// acknowledged data, so that is reported instead of being silently skipped.
pub(super) fn replay(path: &Path, mut apply: impl FnMut(IKey, Value)) -> Result<u64> {
    let data = std::fs::read(path)?;
    let (mut pos, mut last_seq) = (0, 0);
    while pos < data.len() {
        let Some((payload, size)) = record(&data[pos..]) else {
            let rest = &data[pos + 1..];
            let later = (0..rest.len()).any(|i| rest[i] == MAGIC[0] && record(&rest[i..]).is_some());
            if later {
                return Err(corrupt(format!("{} is damaged at byte {pos}", path.display())));
            }
            break;
        };
        let mut c = Cursor(payload);
        let first = c.u64()?;
        let count = c.u32()?;
        for i in 0..count as u64 {
            let put = c.u8()? == 1;
            let klen = c.u16()? as usize;
            let key = c.take(klen)?.into();
            let vlen = c.u32()? as usize;
            let v = c.take(vlen)?;
            last_seq = first + i;
            apply(IKey { key, seq: Reverse(last_seq) }, put.then(|| v.into()));
        }
        pos += size;
    }
    Ok(last_seq)
}
