use crate::audit::{Audit, AuditEntry};
use crate::crypto::{random, Contents, Key, Keyring, ScopeKey};
use crate::document;
use crate::engine::{Batch, Durability, Engine, EngineOptions};
use crate::error::{corrupt, invalid, Error, Result};
use crate::hnsw::dot;
use crate::files;
use crate::index::*;
use crate::server::{Client, ModelServer};
use crate::types::*;
use parking_lot::{ArcMutexGuard, Mutex, RawMutex, RwLock};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

// Kinds of record inside a scope. Loading relies on this order.
const MEMORY: u8 = 1;
const MEMORY_END: u8 = 2;
const LINK: u8 = 3;
const LINK_END: u8 = 4;
const VECTOR_GRAPH: u8 = 5;
const NEXT_ID: u8 = 6;

/// scope(8) | kind(1) | id(8), big-endian so that byte order equals numeric order.
fn record_key(scope: u64, kind: u8, id: u64) -> [u8; 17] {
    let mut k = [0; 17];
    k[..8].copy_from_slice(&scope.to_be_bytes());
    k[8] = kind;
    k[9..].copy_from_slice(&id.to_be_bytes());
    k
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub durability: Durability,
    /// Record reads in the audit log too, not only changes.
    pub audit_reads: bool,
    pub memtable_mb: usize,
    pub cache_mb: usize,
    /// Makes a vector for every memory and question that comes without one.
    pub embedder: Option<ModelServer>,
    /// A language model for `remember_chat`, `extract` and `think`.
    pub llm: Option<ModelServer>,
}
impl Default for Options {
    fn default() -> Self {
        Options { durability: Durability::Full, audit_reads: true, memtable_mb: 32, cache_mb: 64, embedder: None, llm: None }
    }
}

struct Scope {
    /// Serialises writers. Holds the next id for memories and links.
    writer: Arc<Mutex<Writer>>,
    /// Readers share it; writers take it only to publish a finished write.
    index: RwLock<Index>,
}
struct Writer {
    next_id: u64,
    saved_vectors: usize,
}
#[derive(Default)]
struct Slot(Mutex<Option<Arc<Scope>>>);

/// An open ArionDB database. Share it between threads with `Arc`.
pub struct Db {
    engine: Engine,
    keyring: Mutex<Keyring>,
    /// Scope numbers whose data compaction must keep.
    alive: Arc<RwLock<HashSet<u64>>>,
    scopes: Mutex<HashMap<String, Arc<Slot>>>,
    audit: Mutex<Audit>,
    clock: AtomicI64,
    embedder: Option<Client>,
    pub(crate) llm: Option<Client>,
    opts: Options,
    _lock: File,
}

fn encode<T: Serialize>(v: &T) -> Result<zeroize::Zeroizing<Vec<u8>>> {
    postcard::to_allocvec(v).map(Into::into).map_err(|e| corrupt(e.to_string()))
}
fn decode<T: DeserializeOwned>(b: &[u8]) -> Result<T> {
    postcard::from_bytes(b).map_err(|_| corrupt("record cannot be decoded"))
}
fn seal<T: Serialize>(b: &mut Batch, key: &ScopeKey, kind: u8, id: u64, v: &T) -> Result<()> {
    let k = record_key(key.id, kind, id);
    b.put(&k, key.key.seal(&k, &encode(v)?)?);
    Ok(())
}
fn unit(v: &[f32]) -> Result<Vec<f32>> {
    let n = dot(v, v).sqrt();
    if v.is_empty() || v.len() > 8192 || !n.is_finite() || n == 0.0 {
        return Err(invalid("a vector needs 1 to 8192 finite numbers and must not be all zeros"));
    }
    Ok(v.iter().map(|x| x / n).collect())
}
fn check_name(what: &str, s: &str) -> Result<()> {
    if s.trim().is_empty() || s.len() > 512 {
        return Err(invalid(format!("{what} must be 1 to 512 bytes")));
    }
    Ok(())
}
fn check_span(from: Millis, to: Option<Millis>) -> Result<()> {
    if to.is_some_and(|t| t <= from) {
        return Err(invalid("valid_to must be after valid_from"));
    }
    Ok(())
}
/// Ends a memory together with the links it proves.
fn close_with_links(b: &mut Batch, ix: &Index, key: &ScopeKey, id: u64, c: Closure, links: &mut Vec<(u64, Closure)>) -> Result<()> {
    seal(b, key, MEMORY_END, id, &c)?;
    let c = Closure { by: None, ..c };
    for l in ix.proved_by(id) {
        seal(b, key, LINK_END, l, &c)?;
        links.push((l, c));
    }
    Ok(())
}
fn commitment(nonce: &str, name: &str) -> String {
    blake3::hash(format!("ariondb-forget:{nonce}:{name}").as_bytes()).to_hex().to_string()
}

impl Db {
    /// Opens or creates a database folder. The passphrase cannot be recovered.
    pub fn open(path: impl AsRef<Path>, passphrase: &str) -> Result<Db> {
        Self::open_with(path, passphrase, Options::default())
    }

    pub fn open_with(path: impl AsRef<Path>, passphrase: &str, opts: Options) -> Result<Db> {
        if passphrase.is_empty() {
            return Err(invalid("a passphrase is required"));
        }
        if !(1..=1024).contains(&opts.memtable_mb) || opts.cache_mb > 1 << 20 {
            return Err(invalid("memtable_mb must be 1 to 1024 and cache_mb at most 1048576"));
        }
        let embedder = opts.embedder.clone().map(Client::new).transpose()?;
        let llm = opts.llm.clone().map(Client::new).transpose()?;
        let dir = path.as_ref();
        std::fs::create_dir_all(dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
        let lock = File::options().create(true).truncate(false).write(true).open(dir.join("LOCK"))?;
        lock.try_lock().map_err(|e| match e {
            std::fs::TryLockError::WouldBlock => Error::Locked,
            std::fs::TryLockError::Error(e) => Error::Io(e),
        })?;
        let keyring = Keyring::open(dir, passphrase)?;
        let audit = Audit::open(dir, keyring.contents.audit_key.clone(), keyring.contents.audit_head)?;
        let alive = Arc::new(RwLock::new(keyring.contents.scopes.values().map(|s| s.id).collect::<HashSet<_>>()));
        let keep = alive.clone();
        let engine = Engine::open(
            dir,
            EngineOptions { durability: opts.durability, memtable_bytes: opts.memtable_mb << 20, cache_bytes: opts.cache_mb << 20 },
            Box::new(move |k| keep.read().contains(&u64::from_be_bytes(k[..8].try_into().unwrap()))),
        )?;
        Ok(Db {
            engine,
            keyring: Mutex::new(keyring),
            alive,
            scopes: Mutex::default(),
            audit: Mutex::new(audit),
            clock: AtomicI64::new(0),
            embedder,
            llm,
            opts,
            _lock: lock,
        })
    }

    /// Current time that never goes backwards, even if the system clock does.
    fn now(&self) -> Millis {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        self.clock.fetch_max(t, Ordering::AcqRel).max(t)
    }

    fn log(&self, op: &str, scope: u64, detail: serde_json::Value) -> Result<AuditEntry> {
        self.audit.lock().append(self.now(), op, scope, detail)
    }

    fn scope(&self, name: &str, create: bool) -> Result<Arc<Scope>> {
        check_name("scope", name)?;
        // `scopes` and `keyring` are never held together here: `destroy` holds the keyring
        // when it needs `scopes`, so the opposite order would freeze both.
        let open = self.scopes.lock().get(name).cloned();
        let slot = match open {
            Some(s) => s,
            None => {
                let known = self.keyring.lock().contents.scopes.contains_key(name);
                if !create && !known {
                    return Err(Error::ScopeNotFound);
                }
                self.scopes.lock().entry(name.to_string()).or_default().clone()
            }
        };
        let mut slot = slot.0.lock();
        if let Some(s) = &*slot {
            return Ok(s.clone());
        }
        let known = self.keyring.lock().contents.scopes.get(name).cloned();
        let key = match known {
            Some(k) => k,
            None if !create => return Err(Error::ScopeNotFound),
            None => {
                let new = Key::generate()?;
                let mut ring = self.keyring.lock();
                let key = ring.update(|c| {
                    let k = ScopeKey { id: c.next_scope, key: new };
                    c.next_scope += 1;
                    c.scopes.insert(name.to_string(), k.clone());
                    k
                })?;
                drop(ring);
                self.alive.write().insert(key.id);
                self.log("scope_created", key.id, json!({}))?;
                key
            }
        };
        let (index, writer) = self.load(key)?;
        let s = Arc::new(Scope { writer: Arc::new(Mutex::new(writer)), index: RwLock::new(index) });
        *slot = Some(s.clone());
        Ok(s)
    }

    /// Opens a scope for writing. If it was forgotten while we waited for our turn, tries
    /// again, which finds or creates the scope that now has the name.
    fn writable(&self, name: &str, create: bool) -> Result<(Arc<Scope>, ArcMutexGuard<RawMutex, Writer>)> {
        loop {
            let s = self.scope(name, create)?;
            let w = s.writer.lock_arc();
            if s.index.read().key.is_some() {
                return Ok((s, w));
            }
            drop(w);
            std::thread::yield_now(); // `destroy` is about to drop the old scope from the list
        }
    }

    /// Rebuilds a scope's in-memory index by decrypting its records once.
    fn load(&self, key: ScopeKey) -> Result<(Index, Writer)> {
        let mut ix = Index::default();
        let (mut max_id, mut next, mut chunks, mut latest) = (0, 1, vec![], 0);
        let snap = self.engine.snapshot();
        self.engine.scan(&key.id.to_be_bytes(), &snap, |k, v| {
            let plain = key.key.open(k, v)?;
            let id = u64::from_be_bytes(k[9..17].try_into().unwrap());
            match k[8] {
                MEMORY => {
                    let r: MemoryRecord = decode(&plain)?;
                    latest = latest.max(r.recorded_at);
                    ix.add_memory(id, &r);
                    max_id = max_id.max(id);
                }
                MEMORY_END => {
                    let c: Closure = decode(&plain)?;
                    latest = latest.max(c.closed_at);
                    ix.close_memory(id, c)
                }
                LINK => {
                    let r: LinkRecord = decode(&plain)?;
                    latest = latest.max(r.recorded_at);
                    ix.add_link(id, &r);
                    max_id = max_id.max(id);
                }
                LINK_END => {
                    let c: Closure = decode(&plain)?;
                    latest = latest.max(c.closed_at);
                    ix.close_link(id, c)
                }
                VECTOR_GRAPH => chunks.extend_from_slice(&plain),
                NEXT_ID => next = decode(&plain)?,
                k => return Err(corrupt(format!("unknown record kind {k}"))),
            }
            Ok(())
        })?;
        self.clock.fetch_max(latest, Ordering::AcqRel);
        if !chunks.is_empty() {
            ix.vectors.restore(decode(&chunks)?);
        }
        let saved_vectors = ix.vectors.linked();
        ix.vectors.link_pending();
        ix.key = Some(key);
        Ok((ix, Writer { next_id: next.max(max_id + 1), saved_vectors }))
    }

    /// Saves the vector graph so the next open does not have to rebuild it.
    fn save_vectors(&self, s: &Scope, w: &mut Writer) -> Result<()> {
        const CHUNK: usize = 1 << 20;
        let ix = s.index.read();
        let (n, key) = (ix.vectors.linked(), ix.key()?);
        let plain = encode(ix.vectors.graph())?;
        let mut b = Batch::default();
        // Old chunks past the new end cannot exist: the graph only ever grows.
        for (i, part) in plain.chunks(CHUNK).enumerate() {
            let k = record_key(key.id, VECTOR_GRAPH, i as u64);
            b.put(&k, key.key.seal(&k, part)?);
        }
        drop(ix);
        self.engine.commit(b)?;
        w.saved_vectors = n;
        Ok(())
    }

    /// Stores one memory and returns its id.
    pub fn remember(&self, scope: &str, m: NewMemory) -> Result<u64> {
        Ok(self.remember_many(scope, vec![m])?[0])
    }

    /// Stores many memories as one atomic write: all of them or none.
    pub fn remember_many(&self, scope: &str, items: Vec<NewMemory>) -> Result<Vec<u64>> {
        self.store(scope, items, None)
    }

    /// Splits a document into passages and stores each as a memory. If the scope already
    /// has a document with this name, its passages end in the same atomic write.
    pub fn add_document(&self, scope: &str, d: NewDocument) -> Result<Vec<u64>> {
        let markdown = d.name.rsplit_once('.').is_some_and(|(_, end)| files::is_markdown(&end.to_lowercase()));
        self.add_text(scope, d, markdown)
    }

    /// Like `add_document`, reading the text from a file: text, Markdown, PDF, DOCX,
    /// CSV or TSV. `d.text` must be empty; `d.name` defaults to the path.
    pub fn add_file(&self, scope: &str, path: impl AsRef<Path>, mut d: NewDocument) -> Result<Vec<u64>> {
        if !d.text.is_empty() {
            return Err(invalid("give a file or a text, not both"));
        }
        if d.name.is_empty() {
            d.name = path.as_ref().display().to_string();
        }
        let (text, markdown) = files::read(path.as_ref())?;
        self.add_text(scope, NewDocument { text, ..d }, markdown)
    }

    fn add_text(&self, scope: &str, d: NewDocument, markdown: bool) -> Result<Vec<u64>> {
        check_name("document name", &d.name)?;
        let max = d.passage_chars.unwrap_or(1000);
        if !document::PASSAGE.contains(&max) {
            return Err(invalid("passage_chars must be 100 to 20000"));
        }
        if d.text.len() > 16 << 20 {
            return Err(invalid("a document must be at most 16 MiB"));
        }
        if d.metadata.contains_key(DOCUMENT) || d.metadata.contains_key(PART) {
            return Err(invalid("the metadata names \"document\" and \"part\" are set by add_document"));
        }
        let parts = document::split(&d.text, markdown, max);
        if parts.is_empty() {
            return Err(invalid("the document has no text"));
        }
        let items = parts.into_iter().enumerate().map(|(n, text)| {
            let mut metadata = d.metadata.clone();
            metadata.insert(DOCUMENT.into(), d.name.clone());
            metadata.insert(PART.into(), (n + 1).to_string());
            NewMemory {
                text,
                entities: d.entities.clone(),
                readers: d.readers.clone(),
                source: Some(d.source.clone().unwrap_or_else(|| d.name.clone())),
                metadata,
                ..Default::default()
            }
        });
        if d.extract {
            self.store_annotated(scope, items.collect(), &d.name)
        } else {
            self.store(scope, items.collect(), Some(&d.name))
        }
    }

    /// The documents in a scope that the caller may see.
    pub fn documents(&self, scope: &str, view: View) -> Result<Vec<Document>> {
        let s = self.scope(scope, false)?;
        let ix = s.index.read();
        let out = ix.documents(&ix.eye(&view, self.now())?);
        self.log_read("documents", ix.key()?, &view.principals, out.len())?;
        Ok(out)
    }

    /// Ends every passage of a document. It stays in history; to destroy it, forget the
    /// passages or the scope. Returns how many passages ended.
    pub fn end_document(&self, scope: &str, name: &str) -> Result<usize> {
        self.end_all(scope, None, "end_document", |ix| match ix.open_passages(name) {
            ids if ids.is_empty() => Err(Error::NotFound(format!("document {name}"))),
            ids => Ok(ids),
        })
    }

    pub(crate) fn store(&self, scope: &str, items: Vec<NewMemory>, document: Option<&str>) -> Result<Vec<u64>> {
        if items.is_empty() {
            return Ok(vec![]);
        }
        // Check everything that does not depend on stored data before creating a scope.
        let mut dim = None;
        let mut records = Vec::with_capacity(items.len());
        let now = self.now();
        for m in items {
            if m.text.trim().is_empty() || m.text.len() > 1 << 20 {
                return Err(invalid("text must be 1 byte to 1 MiB"));
            }
            for e in &m.entities {
                check_name("entity", e)?;
                if entity_key(e).is_empty() {
                    return Err(invalid("an entity name needs at least one letter or digit"));
                }
            }
            m.readers.iter().try_for_each(|r| check_name("reader", r))?;
            let vector = m.vector.as_deref().map(unit).transpose()?;
            if let Some(v) = &vector {
                if *dim.get_or_insert(v.len()) != v.len() {
                    return Err(invalid("vectors in one scope must have the same length"));
                }
            }
            let valid_from = m.valid_from.unwrap_or(now);
            check_span(valid_from, m.valid_to)?;
            let mut seen = HashSet::new();
            records.push(MemoryRecord {
                text: m.text,
                vector,
                entities: m.entities.into_iter().map(|e| e.trim().to_string()).filter(|e| seen.insert(entity_key(e))).collect(),
                readers: m.readers,
                source: m.source,
                metadata: m.metadata,
                recorded_at: now,
                valid_from,
                valid_to: m.valid_to,
                replaces: m.replaces,
            });
        }
        // Before any lock is taken: the server may be slow.
        if let Some(e) = &self.embedder {
            let mut bare: Vec<_> = records.iter_mut().filter(|r| r.vector.is_none()).collect();
            let vectors = e.embed(&bare.iter().map(|r| r.text.as_str()).collect::<Vec<_>>())?;
            for (r, v) in bare.iter_mut().zip(vectors) {
                if *dim.get_or_insert(v.len()) != v.len() {
                    return Err(invalid("vectors in one scope must have the same length"));
                }
                r.vector = Some(unit(&v)?);
            }
        }
        let (s, mut w) = self.writable(scope, true)?;
        // Taken again under the lock so that times never run backwards within a scope.
        let now = self.now();
        let mut batch = Batch::default();
        let mut links = vec![];
        let (ids, closures) = {
            let ix = s.index.read();
            let key = ix.key()?;
            if dim.is_some_and(|d| ix.vectors.dim != 0 && ix.vectors.dim != d) {
                return Err(invalid(format!("this scope uses vectors of length {}", ix.vectors.dim)));
            }
            let (mut ids, mut closures) = (vec![], HashMap::new());
            for old in document.map(|d| ix.open_passages(d)).unwrap_or_default() {
                let c = Closure { closed_at: now, valid_to: records[0].valid_from, by: None };
                close_with_links(&mut batch, &ix, key, old, c, &mut links)?;
                closures.insert(old, c);
            }
            for (n, r) in records.iter_mut().enumerate() {
                let id = w.next_id + n as u64;
                r.recorded_at = now;
                if let Some(old) = r.replaces {
                    let span = ix.memory_span(old).ok_or_else(|| Error::NotFound(format!("memory {old}")))?;
                    let c = Closure { closed_at: now, valid_to: r.valid_from, by: Some(id) };
                    if span.closure.is_some() || closures.insert(old, c).is_some() {
                        return Err(invalid(format!("memory {old} was already replaced or ended")));
                    }
                    if r.readers.is_empty() {
                        r.readers = ix.reader_names(old).unwrap_or_default();
                    }
                    close_with_links(&mut batch, &ix, key, old, c, &mut links)?;
                }
                if r.readers.is_empty() {
                    r.readers = vec![scope.to_string()];
                }
                seal(&mut batch, key, MEMORY, id, r)?;
                ids.push(id);
            }
            (ids, closures)
        };
        self.engine.commit(batch)?;
        w.next_id += ids.len() as u64;
        let scope_id = {
            let mut ix = s.index.write();
            for (id, r) in ids.iter().zip(&records) {
                ix.add_memory(*id, r);
            }
            for (id, c) in closures {
                ix.close_memory(id, c);
            }
            for (id, c) in links {
                ix.close_link(id, c);
            }
            ix.vectors.link_pending();
            ix.key()?.id
        };
        self.log("remember", scope_id, json!({"count": ids.len(), "first_id": ids[0]}))?;
        if s.index.read().vectors.linked() > 1000 + w.saved_vectors * 5 / 4 {
            self.save_vectors(&s, &mut w)?;
        }
        Ok(ids)
    }

    /// Adds a relationship and returns its id.
    pub fn link(&self, scope: &str, l: NewLink) -> Result<u64> {
        check_name("relation", &l.relation)?;
        for e in [&l.from, &l.to] {
            check_name("entity", e)?;
            if entity_key(e).is_empty() {
                return Err(invalid("an entity name needs at least one letter or digit"));
            }
        }
        l.readers.iter().try_for_each(|r| check_name("reader", r))?;
        check_span(l.valid_from.unwrap_or_else(|| self.now()), l.valid_to)?;
        let (s, mut w) = self.writable(scope, l.source_memory.is_none())?;
        let (now, id) = (self.now(), w.next_id);
        let mut batch = Batch::default();
        let (record, closed) = {
            let ix = s.index.read();
            let key = ix.key()?;
            let mut readers = l.readers;
            if let Some(m) = l.source_memory {
                let inherited = ix.reader_names(m).ok_or_else(|| Error::NotFound(format!("memory {m}")))?;
                if readers.is_empty() {
                    readers = inherited;
                }
            }
            if readers.is_empty() {
                readers = vec![scope.to_string()];
            }
            let r = LinkRecord {
                from: l.from.trim().into(),
                relation: l.relation,
                to: l.to.trim().into(),
                source_memory: l.source_memory,
                readers,
                recorded_at: now,
                valid_from: l.valid_from.unwrap_or(now),
                valid_to: l.valid_to,
            };
            let mut closed = vec![];
            if l.exclusive {
                let c = Closure { closed_at: now, valid_to: r.valid_from, by: Some(id) };
                for old in ix.open_links(&r.from, &r.relation) {
                    seal(&mut batch, key, LINK_END, old, &c)?;
                    closed.push((old, c));
                }
            }
            seal(&mut batch, key, LINK, id, &r)?;
            (r, closed)
        };
        self.engine.commit(batch)?;
        w.next_id += 1;
        let mut ix = s.index.write();
        for (old, c) in &closed {
            ix.close_link(*old, *c);
        }
        ix.add_link(id, &record);
        let scope_id = ix.key()?.id;
        drop(ix);
        self.log("link", scope_id, json!({"id": id, "ended": closed.len()}))?;
        Ok(id)
    }

    /// Marks a memory or link as no longer true from `at` (default: now) onwards.
    /// It stays visible when you look at earlier moments. Links that a memory proves end with it.
    pub fn end(&self, scope: &str, id: u64, at: Option<Millis>) -> Result<()> {
        self.end_all(scope, at, "end", |_| Ok(vec![id])).map(|_| ())
    }

    fn end_all(&self, scope: &str, at: Option<Millis>, op: &str, pick: impl FnOnce(&Index) -> Result<Vec<u64>>) -> Result<usize> {
        let (s, _w) = self.writable(scope, false)?;
        let now = self.now();
        let c = Closure { closed_at: now, valid_to: at.unwrap_or(now), by: None };
        let mut batch = Batch::default();
        let (mut memories, mut links) = (vec![], vec![]);
        let ids = {
            let ix = s.index.read();
            let key = ix.key()?;
            let ids = pick(&ix)?;
            for &id in &ids {
                let (span, memory) = match (ix.memory_span(id), ix.link_span(id)) {
                    (Some(s), _) => (s, true),
                    (_, Some(s)) => (s, false),
                    _ => return Err(Error::NotFound(format!("memory or link {id}"))),
                };
                if span.closure.is_some() {
                    return Err(invalid(format!("{id} was already replaced or ended")));
                }
                if memory {
                    close_with_links(&mut batch, &ix, key, id, c, &mut links)?;
                    memories.push(id);
                } else {
                    seal(&mut batch, key, LINK_END, id, &c)?;
                    links.push((id, c));
                }
            }
            ids
        };
        self.engine.commit(batch)?;
        let mut ix = s.index.write();
        for id in memories {
            ix.close_memory(id, c);
        }
        for (id, c) in links {
            ix.close_link(id, c);
        }
        let scope_id = ix.key()?.id;
        drop(ix);
        self.log(op, scope_id, json!({"id": ids[0], "count": ids.len()}))?;
        Ok(ids.len())
    }

    fn fetch(&self, ix: &Index, id: u64, as_of: Option<Millis>) -> Result<Memory> {
        let key = ix.key()?;
        let k = record_key(key.id, MEMORY, id);
        let sealed = self.engine.get(&k)?.ok_or_else(|| corrupt(format!("memory {id} is missing")))?;
        let r: MemoryRecord = decode(&key.key.open(&k, &sealed)?)?;
        let span = ix.memory_span(id).ok_or_else(|| corrupt("index and storage disagree"))?;
        let as_of = as_of.unwrap_or(Millis::MAX);
        let end = span.end(as_of);
        Ok(Memory {
            id,
            text: r.text,
            entities: r.entities,
            readers: r.readers,
            source: r.source,
            metadata: r.metadata,
            recorded_at: r.recorded_at,
            valid_from: r.valid_from,
            valid_to: (end != Millis::MAX).then_some(end),
            replaces: r.replaces,
            replaced_by: span.closure.filter(|c| c.closed_at <= as_of).and_then(|c| c.by),
        })
    }

    fn log_read(&self, op: &str, key: &ScopeKey, principals: &[String], results: usize) -> Result<()> {
        if self.opts.audit_reads {
            // Keyed with the scope's own key: once that is destroyed, the reader
            // names in the log cannot be guessed either.
            let who: Vec<_> = principals.iter().map(|p| key.key.mac(p.as_bytes()).to_hex()[..16].to_string()).collect();
            self.log(op, key.id, json!({"who": who, "results": results}))?;
        }
        Ok(())
    }

    /// Finds the most relevant memories the caller may see.
    pub fn recall(&self, scope: &str, q: Query) -> Result<Vec<Recalled>> {
        self.recall_across(&[scope], q)
    }

    /// Searches several scopes and returns one ranked list, such as shared knowledge
    /// together with one user's memories. Scopes that do not exist are skipped, because
    /// a new user has none yet; it is an error only if none of them exists.
    pub fn recall_across(&self, scopes: &[&str], q: Query) -> Result<Vec<Recalled>> {
        if q.principals.is_empty() {
            return Err(Error::PermissionRequired);
        }
        if q.k == 0 || q.k > 1000 || q.hops > 4 || q.ef > 10_000 {
            return Err(invalid("k must be 1 to 1000, hops at most 4, ef at most 10000"));
        }
        if q.vector.is_none() && q.text.trim().is_empty() {
            return Err(invalid("give a text, a vector, or both"));
        }
        if !(0.0..=1.0).contains(&q.alpha) || !(0.0..=1.0).contains(&q.recency_bias) {
            return Err(invalid("alpha and recency_bias must be 0 to 1"));
        }
        if q.all_words && entity_key(&q.text).is_empty() {
            return Err(invalid("all_words needs words in text"));
        }
        if scopes.is_empty() || scopes.len() > 100 {
            return Err(invalid("give 1 to 100 scopes"));
        }
        if q.think {
            return self.recall_thinking(scopes, q);
        }
        let mut open = vec![];
        for (n, name) in scopes.iter().enumerate() {
            match self.scope(name, false) {
                Ok(_) if scopes[..n].contains(name) => {}
                Ok(s) => open.push((n, *name, s)),
                Err(Error::ScopeNotFound) => {}
                Err(e) => return Err(e),
            }
        }
        if open.is_empty() {
            return Err(Error::ScopeNotFound);
        }
        let unit = match (&q.vector, &self.embedder) {
            (Some(v), _) => Some(unit(v)?),
            (None, Some(e)) => e.embed(&[&q.text])?.first().map(|v| unit(v)).transpose()?,
            _ => None,
        };
        // Always locked in the same order, or two calls could each wait for the other.
        open.sort_unstable_by_key(|(_, name, _)| *name);
        // Held until the results are decrypted, so forgetting waits for running reads
        // and nothing can be returned after it.
        let mut held: Vec<_> = open.iter().map(|(n, name, s)| (*n, *name, s.index.read())).collect();
        held.retain(|(.., ix)| ix.key.is_some()); // forgotten a moment ago
        if held.is_empty() {
            return Err(Error::ScopeNotFound);
        }
        held.sort_unstable_by_key(|(n, ..)| *n);
        let (mut out, now) = (vec![], self.now());
        for (_, name, ix) in &held {
            if unit.as_ref().is_some_and(|v| ix.vectors.dim != 0 && v.len() != ix.vectors.dim) {
                return Err(invalid(format!("scope {name} uses vectors of length {}", ix.vectors.dim)));
            }
            let mut eye = ix.eye(&q.view(), now)?;
            ix.narrow(&mut eye, &q);
            for f in ix.recall(&eye, &q, unit.as_deref()) {
                let memory = self.fetch(ix, f.id, q.as_of)?;
                out.push(Recalled { scope: name.to_string(), score: f.score, why: f.why, memory });
            }
        }
        if held.len() > 1 {
            out = merge(out, &q, now);
        }
        for (_, name, ix) in &held {
            self.log_read("recall", ix.key()?, &q.principals, out.iter().filter(|r| r.scope == *name).count())?;
        }
        Ok(out)
    }

    /// Drops results that the caller may no longer read, because they were ended or
    /// forgotten since they were found.
    pub(crate) fn keep_readable(&self, hits: &mut Vec<Recalled>, q: &Query) -> Result<()> {
        let names: std::collections::BTreeSet<String> = hits.iter().map(|h| h.scope.clone()).collect();
        let mut open = vec![];
        for name in &names {
            match self.scope(name, false) {
                Ok(s) => open.push((name, s)),
                Err(Error::ScopeNotFound) => {}
                Err(e) => return Err(e),
            }
        }
        let now = self.now();
        // In name order, like every place that holds several scopes.
        let held = open.iter().map(|(n, s)| {
            let ix = s.index.read();
            Ok((*n, (ix.eye(&q.view(), now)?, ix)))
        });
        let held = held.collect::<Result<HashMap<_, _>>>()?;
        hits.retain(|h| {
            held.get(&h.scope).is_some_and(|(eye, ix)| {
                // The time tells apart a new scope that reuses the name and the ids.
                ix.sees_memory(eye, h.memory.id) && ix.memory_span(h.memory.id).is_some_and(|s| s.recorded_at == h.memory.recorded_at)
            })
        });
        Ok(())
    }

    /// Entities connected to `entity`, nearest first, each with the path to it.
    pub fn neighbors(&self, scope: &str, entity: &str, hops: usize, limit: usize, view: View) -> Result<Vec<Neighbor>> {
        if hops == 0 || hops > 6 {
            return Err(invalid("hops must be 1 to 6"));
        }
        let s = self.scope(scope, false)?;
        let ix = s.index.read();
        let eye = ix.eye(&view, self.now())?;
        let out = ix.neighbors(&eye, entity, hops, limit);
        self.log_read("neighbors", ix.key()?, &view.principals, out.len())?;
        Ok(out)
    }

    pub fn get(&self, scope: &str, id: u64, view: View) -> Result<Memory> {
        let s = self.scope(scope, false)?;
        let ix = s.index.read();
        let eye = ix.eye(&view, self.now())?;
        // Hidden and missing look the same, so ids reveal nothing.
        let m = if ix.sees_memory(&eye, id) { Ok(self.fetch(&ix, id, view.as_of)?) } else { Err(Error::NotFound(format!("memory {id}"))) };
        self.log_read("get", ix.key()?, &view.principals, m.is_ok() as usize)?;
        m
    }

    /// Every version of a memory the caller may see, oldest first.
    pub fn history(&self, scope: &str, id: u64, view: View) -> Result<Vec<Memory>> {
        let s = self.scope(scope, false)?;
        let ix = s.index.read();
        let eye = ix.eye(&view, self.now())?;
        if !ix.may_read(&eye, id) {
            return Err(Error::NotFound(format!("memory {id}")));
        }
        let ids = ix.versions(id).into_iter().filter(|v| ix.may_read(&eye, *v));
        let out = ids.map(|v| self.fetch(&ix, v, view.as_of)).collect::<Result<Vec<_>>>()?;
        self.log_read("history", ix.key()?, &view.principals, out.len())?;
        Ok(out)
    }

    /// Destroys a scope's encryption key. All its memories, links, vectors and index
    /// data become unreadable, including in old files that still hold the ciphertext.
    pub fn forget_scope(&self, scope: &str) -> Result<Receipt> {
        let (s, _w) = self.writable(scope, false)?;
        let mut ix = s.index.write();
        let old = ix.key()?.id;
        let change = |c: &mut Contents| {
            c.scopes.remove(scope);
        };
        self.destroy(scope, old, change, || {
            self.alive.write().remove(&old);
            *ix = Index::default(); // drops the key (zeroed) and all indexed data
            drop(ix);
            self.scopes.lock().remove(scope);
        })
    }

    /// Forgets one memory and the links it proved. The rest of the scope is encrypted
    /// again with a fresh key and the old key is destroyed, so this takes time
    /// proportional to the size of the scope.
    pub fn forget_memory(&self, scope: &str, id: u64) -> Result<Receipt> {
        const PART: usize = 4 << 20;
        let (s, mut w) = self.writable(scope, false)?;
        let old = s.index.read().key()?.clone();
        if s.index.read().memory_span(id).is_none() {
            return Err(Error::NotFound(format!("memory {id}")));
        }
        let mut new = ScopeKey { id: 0, key: Key::generate()? };
        new.id = self.keyring.lock().update(|c| {
            c.next_scope += 1;
            c.next_scope - 1
        })?;
        self.alive.write().insert(new.id);
        // Copy first, swap keys last. A crash in between leaves the old scope intact
        // and an unreadable half copy that the next compaction removes.
        let copy = || -> Result<()> {
            let mut batch = Batch::default();
            seal(&mut batch, &new, NEXT_ID, 0, &w.next_id)?;
            let mut dropped = HashSet::new();
            let snap = self.engine.snapshot();
            self.engine.scan(&old.id.to_be_bytes(), &snap, |k, v| {
                let (kind, rid) = (k[8], u64::from_be_bytes(k[9..17].try_into().unwrap()));
                if (kind == MEMORY || kind == MEMORY_END) && rid == id
                    || kind == VECTOR_GRAPH
                    || kind == NEXT_ID
                    || kind == LINK_END && dropped.contains(&rid)
                {
                    return Ok(());
                }
                let plain = old.key.open(k, v)?;
                if kind == LINK && decode::<LinkRecord>(&plain)?.source_memory == Some(id) {
                    dropped.insert(rid);
                    return Ok(());
                }
                let nk = record_key(new.id, kind, rid);
                batch.put(&nk, new.key.seal(&nk, &plain)?);
                if batch.bytes() > PART {
                    self.engine.commit(std::mem::take(&mut batch))?;
                }
                Ok(())
            })?;
            self.engine.commit(batch)?;
            self.engine.sync()
        };
        copy()?;
        let loaded = self.load(new.clone())?;
        let mut ix = s.index.write();
        let change = |c: &mut Contents| {
            c.scopes.insert(scope.to_string(), new.clone());
        };
        // If anything above failed, the half copy stays until the next open.
        self.destroy(scope, old.id, change, || {
            (*ix, *w) = loaded;
            self.alive.write().remove(&old.id);
        })
    }

    /// `change` edits the keyring; `done` runs as soon as that is on disk, even if
    /// writing the receipt fails afterwards.
    fn destroy(&self, name: &str, id: u64, change: impl FnOnce(&mut Contents), done: impl FnOnce()) -> Result<Receipt> {
        let mut ring = self.keyring.lock();
        let mut audit = self.audit.lock();
        let nonce = blake3::Hash::from(random::<32>()?).to_hex().to_string();
        let commitment = commitment(&nonce, name);
        audit.append(self.now(), "forget_started", id, json!({"commitment": commitment}))?;
        audit.sync()?;
        let head = (audit.count, audit.head);
        ring.update(|c| {
            change(c);
            c.audit_head = head;
        })?;
        done();
        let e = audit.append(self.now(), "forgotten", id, json!({"commitment": commitment}))?;
        audit.sync()?;
        Ok(Receipt { scope_id: id, forgotten_at: e.at, commitment, nonce, audit_index: e.index, audit_hash: e.hash })
    }

    /// Checks a receipt: the audit log is intact and contains it, and the key is gone.
    /// Pass the scope name as well to confirm that the receipt is about that scope.
    pub fn verify_receipt(&self, r: &Receipt, scope: Option<&str>) -> Result<bool> {
        let ring = self.keyring.lock();
        let entries = self.audit.lock().verify(ring.contents.audit_head)?;
        let logged = r.audit_index.checked_sub(1).and_then(|i| entries.get(i as usize)).is_some_and(|e| {
            e.op == "forgotten"
                && e.hash == r.audit_hash
                && e.scope_id == r.scope_id
                && e.at == r.forgotten_at
                && e.detail["commitment"] == r.commitment.as_str()
        });
        let named = scope.is_none_or(|s| commitment(&r.nonce, s) == r.commitment);
        Ok(logged && named && ring.contents.scopes.values().all(|s| s.id != r.scope_id))
    }

    /// Checks the audit chain and every checksum in the table files, and decrypts
    /// every record of every scope.
    pub fn verify(&self) -> Result<Verified> {
        let (head, keys) = {
            let ring = self.keyring.lock();
            (ring.contents.audit_head, ring.contents.scopes.values().cloned().collect::<Vec<_>>())
        };
        let audit_entries = self.audit.lock().verify(head)?.len() as u64;
        self.engine.verify()?;
        let (snap, mut records_checked) = (self.engine.snapshot(), 0);
        for key in keys {
            self.engine.scan(&key.id.to_be_bytes(), &snap, |k, v| {
                key.key.open(k, v)?;
                records_checked += 1;
                Ok(())
            })?;
        }
        Ok(Verified { audit_entries, records_checked })
    }

    /// The last `limit` audit entries, oldest first.
    pub fn audit(&self, limit: usize) -> Result<Vec<AuditEntry>> {
        let head = self.keyring.lock().contents.audit_head;
        let mut e = self.audit.lock().verify(head)?;
        Ok(e.split_off(e.len().saturating_sub(limit)))
    }

    pub fn scopes(&self) -> Vec<String> {
        self.keyring.lock().contents.scopes.keys().cloned().collect()
    }

    pub fn stats(&self) -> Stats {
        let (files_per_level, table_bytes) = self.engine.shape();
        let scopes = self.keyring.lock().contents.scopes.len();
        Stats { scopes, files_per_level, table_bytes, audit_entries: self.audit.lock().count }
    }

    /// Rewrites all files, physically removing the ciphertext of forgotten data.
    pub fn compact(&self) -> Result<()> {
        self.engine.compact_all()
    }

    /// Saves indexes for a quick reopen and flushes everything to disk. Also done on drop.
    pub fn checkpoint(&self) -> Result<()> {
        let open: Vec<_> = self.scopes.lock().values().cloned().collect();
        for slot in open {
            let Some(s) = slot.0.lock().clone() else { continue };
            let mut w = s.writer.lock();
            let n = s.index.read().vectors.linked();
            if n > w.saved_vectors && n >= 1000 {
                match self.save_vectors(&s, &mut w) {
                    Err(Error::ScopeNotFound) => {} // forgotten meanwhile
                    r => r?,
                }
            }
        }
        self.engine.sync()?;
        let mut ring = self.keyring.lock();
        let audit = self.audit.lock();
        audit.sync()?;
        let head = (audit.count, audit.head);
        if ring.contents.audit_head != head {
            ring.update(|c| c.audit_head = head)?;
        }
        Ok(())
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        let _ = self.checkpoint();
    }
}
