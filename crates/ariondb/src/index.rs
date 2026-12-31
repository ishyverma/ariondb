//! The in-memory side of one scope: everything needed to answer a query except the
//! texts themselves, which stay encrypted on disk until they are part of a result.
use crate::crypto::ScopeKey;
use crate::error::{Error, Result};
use crate::graph::Adjacency;
use crate::hnsw::{Hit, Hnsw};
use crate::text::{tokens, TextIndex};
use crate::types::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

const FOREVER: Millis = i64::MAX;
const MAX_FANOUT: usize = 64;
const MAX_ENTITIES: usize = 512;
const NONE: u32 = u32::MAX;
pub(crate) const RRF: f32 = 60.0;

/// Metadata that marks a memory as a passage of a document.
pub(crate) const DOCUMENT: &str = "document";
pub(crate) const PART: &str = "part";

/// A memory as stored on disk (before encryption).
#[derive(Serialize, Deserialize, Clone)]
pub(crate) struct MemoryRecord {
    pub text: String,
    pub vector: Option<Vec<f32>>,
    pub entities: Vec<String>,
    pub readers: Vec<String>,
    pub source: Option<String>,
    pub metadata: BTreeMap<String, String>,
    pub recorded_at: Millis,
    pub valid_from: Millis,
    pub valid_to: Option<Millis>,
    pub replaces: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone)]
pub(crate) struct LinkRecord {
    pub from: String,
    pub relation: String,
    pub to: String,
    pub source_memory: Option<u64>,
    pub readers: Vec<String>,
    pub recorded_at: Millis,
    pub valid_from: Millis,
    pub valid_to: Option<Millis>,
}

/// Written next to a fact when we learn that it ended. The fact itself never changes.
#[derive(Serialize, Deserialize, Clone, Copy)]
pub(crate) struct Closure {
    pub closed_at: Millis,
    pub valid_to: Millis,
    pub by: Option<u64>,
}

/// Both time axes of a fact: when it was true, and when we knew it.
#[derive(Clone, Copy)]
pub(crate) struct Span {
    pub recorded_at: Millis,
    pub valid_from: Millis,
    pub valid_to: Millis,
    pub closure: Option<Closure>,
}
impl Span {
    pub fn end(&self, as_of: Millis) -> Millis {
        match self.closure {
            Some(c) if c.closed_at <= as_of => c.valid_to.min(self.valid_to),
            _ => self.valid_to,
        }
    }
    pub fn visible(&self, as_of: Millis, valid_at: Millis) -> bool {
        self.recorded_at <= as_of && self.valid_from <= valid_at && valid_at < self.end(as_of)
    }
}

struct Doc {
    id: u64,
    span: Span,
    readers: Box<[u32]>,
    entities: Box<[u32]>,
    /// Metadata, each "name = value" as one number.
    tags: Box<[u32]>,
    replaces: Option<u64>,
}
struct Edge {
    id: u64,
    from: u32,
    to: u32,
    relation: u32,
    span: Span,
    readers: Box<[u32]>,
}

#[derive(Default)]
struct Names {
    ids: HashMap<String, u32>,
    names: Vec<String>,
}
impl Names {
    fn intern(&mut self, key: String, name: &str) -> u32 {
        *self.ids.entry(key).or_insert_with(|| {
            self.names.push(name.to_string());
            self.names.len() as u32 - 1
        })
    }
}
pub(crate) fn entity_key(name: &str) -> String {
    tokens(name).collect::<Vec<_>>().join(" ")
}

fn tag(name: &str, value: &str) -> String {
    format!("{}:{name}{value}", name.len()) // the length keeps "a"+"bc" and "ab"+"c" apart
}

/// A resolved `View`: names turned into numbers, defaults filled in.
pub(crate) struct Eye {
    who: HashSet<u32>,
    as_of: Millis,
    valid_at: Millis,
    /// Set by `narrow`: one of each set is needed, and the document must be in `only`.
    tags: Vec<HashSet<u32>>,
    only: Option<HashSet<u32>>,
}

pub(crate) struct Found {
    pub id: u64,
    pub score: f32,
    pub why: Why,
}

#[derive(Default)]
pub(crate) struct Index {
    /// None once the scope is forgotten; every read and write checks it.
    pub key: Option<ScopeKey>,
    docs: Vec<Doc>,
    slot: HashMap<u64, u32>,
    doc_of_vec: Vec<u32>,
    edges: Vec<Edge>,
    edge_slot: HashMap<u64, u32>,
    principals: Names,
    entities: Names,
    relations: Names,
    tags: Names,
    /// Links by the memory that proves them.
    proved: HashMap<u64, Vec<u64>>,
    /// Passages of each document, old versions included.
    documents: HashMap<String, Vec<u64>>,
    pub text: TextIndex,
    pub vectors: Hnsw,
    out: Adjacency,
    into: Adjacency,
    mentions: Adjacency,
}

impl Index {
    pub fn key(&self) -> Result<&ScopeKey> {
        self.key.as_ref().ok_or(Error::ScopeNotFound)
    }

    fn readers(&mut self, names: &[String]) -> Box<[u32]> {
        names.iter().map(|n| self.principals.intern(n.clone(), n)).collect()
    }

    pub fn add_memory(&mut self, id: u64, r: &MemoryRecord) {
        let doc = self.docs.len() as u32;
        let readers = self.readers(&r.readers);
        let entities: Box<[u32]> = r.entities.iter().map(|e| self.entities.intern(entity_key(e), e)).collect();
        for e in &entities {
            self.mentions.add(*e, doc);
        }
        self.text.add(doc, &r.text);
        if let Some(v) = &r.vector {
            self.vectors.push(v);
            self.doc_of_vec.push(doc);
        }
        let span = Span { recorded_at: r.recorded_at, valid_from: r.valid_from, valid_to: r.valid_to.unwrap_or(FOREVER), closure: None };
        let tags = r.metadata.iter().map(|(k, v)| self.tags.intern(tag(k, v), "")).collect();
        self.docs.push(Doc { id, span, readers, entities, tags, replaces: r.replaces });
        self.slot.insert(id, doc);
        if let Some(name) = r.metadata.get(DOCUMENT) {
            self.documents.entry(name.clone()).or_default().push(id);
        }
    }

    pub fn add_link(&mut self, id: u64, r: &LinkRecord) {
        let slot = self.edges.len() as u32;
        let readers = self.readers(&r.readers);
        let from = self.entities.intern(entity_key(&r.from), &r.from);
        let to = self.entities.intern(entity_key(&r.to), &r.to);
        let relation = self.relations.intern(r.relation.clone(), &r.relation);
        let span = Span { recorded_at: r.recorded_at, valid_from: r.valid_from, valid_to: r.valid_to.unwrap_or(FOREVER), closure: None };
        self.edges.push(Edge { id, from, to, relation, span, readers });
        if let Some(m) = r.source_memory {
            self.proved.entry(m).or_default().push(id);
        }
        self.edge_slot.insert(id, slot);
        self.out.add(from, slot);
        self.into.add(to, slot);
    }

    pub fn close_memory(&mut self, id: u64, c: Closure) {
        if let Some(s) = self.slot.get(&id) {
            self.docs[*s as usize].span.closure = Some(c);
        }
    }
    pub fn close_link(&mut self, id: u64, c: Closure) {
        if let Some(s) = self.edge_slot.get(&id) {
            self.edges[*s as usize].span.closure = Some(c);
        }
    }
    pub fn memory_span(&self, id: u64) -> Option<&Span> {
        self.slot.get(&id).map(|s| &self.docs[*s as usize].span)
    }
    pub fn link_span(&self, id: u64) -> Option<&Span> {
        self.edge_slot.get(&id).map(|s| &self.edges[*s as usize].span)
    }
    pub fn reader_names(&self, id: u64) -> Option<Vec<String>> {
        let d = &self.docs[*self.slot.get(&id)? as usize];
        Some(d.readers.iter().map(|r| self.principals.names[*r as usize].clone()).collect())
    }
    /// Open links that this memory proves.
    pub fn proved_by(&self, memory: u64) -> Vec<u64> {
        let all = self.proved.get(&memory).into_iter().flatten().copied();
        all.filter(|id| self.link_span(*id).is_some_and(|s| s.closure.is_none())).collect()
    }
    /// Documents with at least one passage the caller sees, by name.
    pub fn documents(&self, eye: &Eye) -> Vec<Document> {
        let mut out: Vec<_> = self.documents.iter().map(|(name, all)| Document {
            name: name.clone(),
            passages: all.iter().copied().filter(|id| self.sees_memory(eye, *id)).collect(),
        }).filter(|d| !d.passages.is_empty()).collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }
    /// Current passages of a document.
    pub fn open_passages(&self, name: &str) -> Vec<u64> {
        let all = self.documents.get(name).into_iter().flatten().copied();
        all.filter(|id| self.memory_span(*id).is_some_and(|s| s.closure.is_none())).collect()
    }
    /// Open links `from --relation--> *`.
    pub fn open_links(&self, from: &str, relation: &str) -> Vec<u64> {
        let (Some(f), Some(r)) = (self.entities.ids.get(&entity_key(from)), self.relations.ids.get(relation)) else {
            return vec![];
        };
        let edges = self.out.of(*f).map(|e| &self.edges[e as usize]);
        edges.filter(|e| e.relation == *r && e.span.closure.is_none()).map(|e| e.id).collect()
    }

    pub fn eye(&self, v: &View, now: Millis) -> Result<Eye> {
        if v.principals.is_empty() {
            return Err(Error::PermissionRequired);
        }
        if v.principals.iter().any(|p| p == "*") {
            return Err(crate::error::invalid("\"*\" is only allowed in readers, not as a caller identity"));
        }
        let ids = &self.principals.ids;
        let who = v.principals.iter().map(|p| p.as_str()).chain(["*"]).filter_map(|p| ids.get(p).copied()).collect();
        let as_of = v.as_of.unwrap_or(now);
        Ok(Eye { who, as_of, valid_at: v.valid_at.unwrap_or(as_of).min(FOREVER - 1), tags: vec![], only: None })
    }
    /// Limits what is seen to memories that match the filters of a query.
    pub fn narrow(&self, eye: &mut Eye, q: &Query) {
        eye.tags = q.filter.iter().map(|(name, allowed)| {
            let values = match allowed {
                Allowed::One(v) => std::slice::from_ref(v),
                Allowed::Any(v) => v,
            };
            values.iter().filter_map(|v| self.tags.ids.get(&tag(name, v)).copied()).collect()
        }).collect();
        eye.only = q.all_words.then(|| self.text.with_all(&q.text));
    }
    fn sees(&self, eye: &Eye, readers: &[u32], span: &Span) -> bool {
        span.visible(eye.as_of, eye.valid_at) && readers.iter().any(|r| eye.who.contains(r))
    }
    /// Permission only, ignoring time (used by history).
    pub fn may_read(&self, eye: &Eye, id: u64) -> bool {
        self.slot.get(&id).is_some_and(|s| {
            let d = &self.docs[*s as usize];
            d.span.recorded_at <= eye.as_of && d.readers.iter().any(|r| eye.who.contains(r))
        })
    }
    pub fn sees_memory(&self, eye: &Eye, id: u64) -> bool {
        self.slot.get(&id).is_some_and(|s| self.sees_doc(eye, *s))
    }
    fn sees_doc(&self, eye: &Eye, doc: u32) -> bool {
        let d = &self.docs[doc as usize];
        self.sees(eye, &d.readers, &d.span)
            && eye.tags.iter().all(|any| d.tags.iter().any(|t| any.contains(t)))
            && eye.only.as_ref().is_none_or(|o| o.contains(&doc))
    }

    /// Every version of a memory, oldest first.
    pub fn versions(&self, id: u64) -> Vec<u64> {
        let doc = |id: u64| self.slot.get(&id).map(|s| &self.docs[*s as usize]);
        let mut first = id;
        while let Some(p) = doc(first).and_then(|d| d.replaces).filter(|p| doc(*p).is_some()) {
            first = p;
        }
        let mut out = vec![first];
        while let Some(n) = doc(*out.last().unwrap()).and_then(|d| d.span.closure?.by).filter(|n| doc(*n).is_some()) {
            out.push(n);
        }
        out
    }

    /// Breadth-first walk over links this caller may see, in both directions.
    /// Returns entity -> (hops, weight, step that led here).
    fn walk(&self, eye: &Eye, start: &[(u32, f32)], hops: usize) -> Vec<Step> {
        let mut seen: HashSet<u32> = HashSet::new();
        let mut steps: Vec<Step> = vec![];
        for (e, weight) in start {
            if seen.insert(*e) {
                steps.push(Step { entity: *e, hops: 0, weight: *weight, parent: NONE, edge: NONE });
            }
        }
        let mut i = 0;
        while i < steps.len() && steps.len() < MAX_ENTITIES {
            let s = steps[i];
            i += 1;
            if s.hops == hops {
                continue;
            }
            // Hubs connect to everything, so each of their links says less.
            let degree = self.out.degree(s.entity) + self.into.degree(s.entity);
            let weight = s.weight * 0.6 / (1.0 + (degree.max(1) as f32).ln() * 0.2);
            for dir in [&self.out, &self.into] {
                let seen_edges = dir.of(s.entity).filter(|e| {
                    let e = &self.edges[*e as usize];
                    self.sees(eye, &e.readers, &e.span)
                });
                for edge in seen_edges.take(MAX_FANOUT) {
                    let e = &self.edges[edge as usize];
                    let other = if e.from == s.entity { e.to } else { e.from };
                    if seen.insert(other) {
                        steps.push(Step { entity: other, hops: s.hops + 1, weight, parent: i as u32 - 1, edge });
                    }
                }
            }
        }
        steps
    }

    fn path(&self, steps: &[Step], mut i: usize) -> Vec<String> {
        let mut out = vec![];
        loop {
            let s = &steps[i];
            out.push(self.entities.names[s.entity as usize].clone());
            if s.parent == NONE {
                break;
            }
            let e = &self.edges[s.edge as usize];
            let name = &self.relations.names[e.relation as usize];
            // "<-" marks a link that was followed backwards.
            out.push(if e.to == s.entity { name.clone() } else { format!("<-{name}") });
            i = s.parent as usize;
        }
        out.reverse();
        out
    }

    pub fn neighbors(&self, eye: &Eye, entity: &str, hops: usize, limit: usize) -> Vec<Neighbor> {
        let Some(e) = self.entities.ids.get(&entity_key(entity)) else { return vec![] };
        let steps = self.walk(eye, &[(*e, 1.0)], hops);
        (1..steps.len())
            .take(limit)
            .map(|i| Neighbor {
                entity: self.entities.names[steps[i].entity as usize].clone(),
                hops: steps[i].hops,
                path: self.path(&steps, i),
            })
            .collect()
    }

    /// Entities whose full name appears in the query.
    fn named_in(&self, text: &str) -> Vec<u32> {
        let words: Vec<_> = tokens(text).take(64).collect();
        let mut out = vec![];
        for i in 0..words.len() {
            for j in (i + 1..=words.len().min(i + 5)).rev() {
                if let Some(e) = self.entities.ids.get(&words[i..j].join(" ")) {
                    out.push(*e);
                    break;
                }
            }
        }
        out
    }

    /// Runs vector, keyword and graph search and merges them with reciprocal rank
    /// fusion: each list gives 1 / (60 + rank), so no score scales need to match.
    pub fn recall(&self, eye: &Eye, q: &Query, unit: Option<&[f32]>) -> Vec<Found> {
        let wide = (q.k * 4).max(50);
        let mut found: HashMap<u32, (f32, Why)> = HashMap::new();
        if let Some(v) = unit {
            let hits = self.vectors.search(v, wide, q.ef, &|i| self.sees_doc(eye, self.doc_of_vec[i as usize]));
            for (r, h) in hits.iter().enumerate() {
                let f = found.entry(self.doc_of_vec[h.id as usize]).or_default();
                f.0 += 2.0 * q.alpha / (RRF + r as f32 + 1.0);
                f.1.vector_rank = Some(r + 1);
                f.1.similarity = Some(h.sim);
            }
        }
        for (r, h) in self.text.search(&q.text, wide, &|d| self.sees_doc(eye, d)).iter().enumerate() {
            let f = found.entry(h.id).or_default();
            f.0 += 2.0 * (1.0 - q.alpha) / (RRF + r as f32 + 1.0);
            f.1.keyword_rank = Some(r + 1);
            f.1.bm25 = Some(h.sim);
        }
        if q.hops > 0 {
            self.expand(eye, q, &mut found, wide);
        }
        if q.recency_bias > 0.0 {
            for (d, f) in &mut found {
                f.0 *= freshness(q.recency_bias, self.docs[*d as usize].span.valid_from, eye.valid_at);
            }
        }
        let mut out: Vec<_> =
            found.into_iter().map(|(d, (score, why))| Found { id: self.docs[d as usize].id, score, why }).collect();
        // Newer wins ties, and the order is always the same for the same data.
        out.sort_unstable_by(|a, b| b.score.total_cmp(&a.score).then(b.id.cmp(&a.id)));
        out.truncate(q.k);
        out
    }

    fn expand(&self, eye: &Eye, q: &Query, found: &mut HashMap<u32, (f32, Why)>, wide: usize) {
        let mut top: Vec<_> = found.iter().map(|(d, f)| Hit { sim: f.0, id: *d }).collect();
        top.sort_unstable_by(|a, b| b.cmp(a));
        let mut start: Vec<(u32, f32)> = self.named_in(&q.text).into_iter().map(|e| (e, 1.0)).collect();
        for (r, h) in top.iter().take(5).enumerate() {
            start.extend(self.docs[h.id as usize].entities.iter().map(|e| (*e, 0.5 / (r + 1) as f32)));
        }
        let steps = self.walk(eye, &start, q.hops);
        let mut best: HashMap<u32, (f32, usize)> = HashMap::new();
        for (i, s) in steps.iter().enumerate() {
            let weight = s.weight / (1.0 + (self.mentions.degree(s.entity).max(1) as f32).ln() * 0.2);
            for d in self.mentions.of(s.entity).filter(|d| self.sees_doc(eye, *d)).take(MAX_FANOUT) {
                let b = best.entry(d).or_insert((0.0, i));
                if weight > b.0 {
                    *b = (weight, i);
                }
            }
        }
        let mut hits: Vec<_> = best.iter().map(|(d, b)| Hit { sim: b.0, id: *d }).collect();
        hits.sort_unstable_by(|a, b| b.cmp(a));
        for (r, h) in hits.iter().take(wide).enumerate() {
            let f = found.entry(h.id).or_default();
            f.0 += 0.5 / (RRF + r as f32 + 1.0); // graph evidence is indirect, so it counts half
            f.1.graph_rank = Some(r + 1);
            f.1.path = self.path(&steps, best[&h.id].1);
        }
    }
}

/// What a fact's score is multiplied by. The part given to age halves every 30 days, so
/// with a bias of 0.4 a very old fact keeps 60% of its score.
fn freshness(bias: f32, valid_from: Millis, now: Millis) -> f32 {
    const HALF_LIFE: f64 = 30.0 * 24.0 * 3_600_000.0;
    let age = now.saturating_sub(valid_from).max(0) as f64;
    1.0 - bias * (1.0 - 0.5f64.powf(age / HALF_LIFE) as f32)
}

/// Merges results of several scopes. Their scores only compare places within one scope,
/// so everything is ranked again by the values that mean the same everywhere.
pub(crate) fn merge(mut all: Vec<Recalled>, q: &Query, now: Millis) -> Vec<Recalled> {
    all.iter_mut().for_each(|r| r.score = 0.0);
    rerank(&mut all, 2.0 * q.alpha, |r| r.why.similarity.map(f64::from), |w, p| w.vector_rank = Some(p));
    rerank(&mut all, 2.0 * (1.0 - q.alpha), |r| r.why.bm25.map(f64::from), |w, p| w.keyword_rank = Some(p));
    rerank(&mut all, 0.5, |r| r.why.graph_rank.map(|r| -(r as f64)), |w, p| w.graph_rank = Some(p));
    if q.recency_bias > 0.0 {
        let now = q.valid_at.or(q.as_of).unwrap_or(now);
        all.iter_mut().for_each(|r| r.score *= freshness(q.recency_bias, r.memory.valid_from, now));
    }
    all.sort_by(|a, b| b.score.total_cmp(&a.score)); // stable: ties keep the order of the scopes
    all.truncate(q.k);
    all
}
fn rerank(all: &mut [Recalled], weight: f32, value: fn(&Recalled) -> Option<f64>, note: fn(&mut Why, usize)) {
    let mut order: Vec<_> = all.iter().enumerate().filter_map(|(i, r)| Some((value(r)?, i))).collect();
    order.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut place = 0;
    for (n, (v, i)) in order.iter().enumerate() {
        if n == 0 || *v != order[n - 1].0 {
            place = n + 1; // equal values share a place
        }
        all[*i].score += weight / (RRF + place as f32);
        note(&mut all[*i].why, place);
    }
}

#[derive(Clone, Copy)]
struct Step {
    entity: u32,
    hops: usize,
    weight: f32,
    parent: u32,
    edge: u32,
}
