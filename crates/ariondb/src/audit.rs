//! Tamper-evident audit log: one JSON object per line, each holding a keyed hash of
//! itself and the line before. Editing, reordering or removing a line breaks the chain.
//! Entries hold ids and counts, never memory content or names.
use crate::crypto::Key;
use crate::error::{corrupt, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuditEntry {
    /// Position in the log, starting at 1.
    pub index: u64,
    /// Unix time in milliseconds.
    pub at: i64,
    pub op: String,
    /// Internal scope number. 0 means the whole database.
    pub scope_id: u64,
    pub detail: Value,
    pub hash: String,
}

pub(crate) struct Audit {
    path: PathBuf,
    file: File,
    key: Key,
    pub count: u64,
    pub head: [u8; 32],
}

fn link(key: &Key, prev: &[u8; 32], e: &AuditEntry) -> blake3::Hash {
    let body = serde_json::to_vec(&(e.index, e.at, &e.op, e.scope_id, &e.detail)).expect("audit entries are plain data");
    key.mac(&[prev.as_slice(), &body].concat())
}

fn read(path: &Path, key: &Key) -> Result<(Vec<AuditEntry>, Vec<[u8; 32]>, u64)> {
    let raw = match std::fs::read(path) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
        Err(e) => return Err(e.into()),
    };
    let (mut entries, mut hashes, mut prev, mut good) = (vec![], vec![], [0; 32], 0u64);
    for line in raw.split_inclusive(|b| *b == b'\n') {
        if line.last() != Some(&b'\n') {
            break; // half-written last line after a crash
        }
        let n = entries.len() as u64 + 1;
        let e: AuditEntry = serde_json::from_slice(line).map_err(|_| corrupt(format!("audit line {n} is not valid")))?;
        let h = link(key, &prev, &e);
        if e.index != n || h.to_hex().as_str() != e.hash {
            return Err(corrupt(format!("audit log was modified at entry {n}")));
        }
        prev = *h.as_bytes();
        good += line.len() as u64;
        entries.push(e);
        hashes.push(prev);
    }
    Ok((entries, hashes, good))
}

impl Audit {
    pub fn open(dir: &Path, key: Key, saved: (u64, [u8; 32])) -> Result<Audit> {
        let path = dir.join("AUDIT");
        let (entries, hashes, good) = read(&path, &key)?;
        check_head(&hashes, saved)?;
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        if file.metadata()?.len() != good {
            file.set_len(good)?;
        }
        Ok(Audit { path, file, key, count: entries.len() as u64, head: hashes.last().copied().unwrap_or([0; 32]) })
    }

    pub fn append(&mut self, at: i64, op: &str, scope_id: u64, detail: Value) -> Result<AuditEntry> {
        let mut e = AuditEntry { index: self.count + 1, at, op: op.into(), scope_id, detail, hash: String::new() };
        let h = link(&self.key, &self.head, &e);
        e.hash = h.to_hex().to_string();
        let mut line = serde_json::to_vec(&e).map_err(|e| corrupt(e.to_string()))?;
        line.push(b'\n');
        let before = self.file.metadata()?.len();
        if let Err(err) = self.file.write_all(&line) {
            let _ = self.file.set_len(before); // do not leave half a line in the middle
            return Err(err.into());
        }
        self.count = e.index;
        self.head = *h.as_bytes();
        Ok(e)
    }
    pub fn sync(&self) -> Result<()> {
        Ok(self.file.sync_data()?)
    }
    /// Re-reads the file and checks the whole chain.
    pub fn verify(&self, saved: (u64, [u8; 32])) -> Result<Vec<AuditEntry>> {
        let (entries, hashes, _) = read(&self.path, &self.key)?;
        check_head(&hashes, saved)?;
        check_head(&hashes, (self.count, self.head))?;
        Ok(entries)
    }
}

fn check_head(hashes: &[[u8; 32]], (n, hash): (u64, [u8; 32])) -> Result<()> {
    if n > 0 && hashes.get(n as usize - 1) != Some(&hash) {
        return Err(corrupt("audit log was cut short or replaced"));
    }
    Ok(())
}
