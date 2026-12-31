//! Public inputs and outputs. The same names are used in every language binding.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Unix time in milliseconds.
pub type Millis = i64;

/// A memory to store. Only `text` is required.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NewMemory {
    pub text: String,
    /// Embedding from any model. All vectors in one scope must have the same length.
    pub vector: Option<Vec<f32>>,
    /// People, companies, projects... this memory talks about. They become graph nodes.
    pub entities: Vec<String>,
    /// Who may see it. Empty means only the scope's own name. `"*"` means everyone.
    pub readers: Vec<String>,
    /// Where it came from: a URL, a message id, a file.
    pub source: Option<String>,
    pub metadata: BTreeMap<String, String>,
    /// When it became true in the real world. Defaults to now.
    pub valid_from: Option<Millis>,
    /// When it stopped being true, if known.
    pub valid_to: Option<Millis>,
    /// Id of the memory this one corrects. The old one stays in history.
    pub replaces: Option<u64>,
}

impl NewMemory {
    pub fn new(text: impl Into<String>) -> Self {
        NewMemory { text: text.into(), ..Default::default() }
    }
    pub fn vector(mut self, v: Vec<f32>) -> Self {
        self.vector = Some(v);
        self
    }
    pub fn about(mut self, entities: &[&str]) -> Self {
        self.entities = entities.iter().map(|s| s.to_string()).collect();
        self
    }
    pub fn readers(mut self, readers: &[&str]) -> Self {
        self.readers = readers.iter().map(|s| s.to_string()).collect();
        self
    }
    pub fn replaces(mut self, id: u64) -> Self {
        self.replaces = Some(id);
        self
    }
}

/// A document to split into passages, each stored as one memory.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NewDocument {
    /// Identifies the document in its scope. Adding the same name again replaces it.
    /// Names ending in `.md` or `.markdown` are split at their headings.
    pub name: String,
    pub text: String,
    pub entities: Vec<String>,
    pub readers: Vec<String>,
    /// Defaults to the name.
    pub source: Option<String>,
    pub metadata: BTreeMap<String, String>,
    /// Longest passage, in characters. Defaults to 1000.
    pub passage_chars: Option<usize>,
    /// Ask the language model for the entities and relationships in each passage.
    pub extract: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Turn {
    pub user: String,
    pub assistant: String,
}

/// A conversation to learn facts from.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NewChat {
    pub turns: Vec<Turn>,
    /// Lets facts say "Ana likes tea" instead of "the user likes tea".
    pub user_name: Option<String>,
    pub readers: Vec<String>,
    pub source: Option<String>,
    pub metadata: BTreeMap<String, String>,
}

/// A document as it is now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub name: String,
    /// Memory ids of its passages, in order.
    pub passages: Vec<u64>,
}

/// One allowed metadata value, or several of which any will do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Allowed {
    One(String),
    Any(Vec<String>),
}

/// A relationship between two entities: `from --relation--> to`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NewLink {
    pub from: String,
    pub relation: String,
    pub to: String,
    /// The memory that proves this link. Its readers are inherited if none are given.
    pub source_memory: Option<u64>,
    pub readers: Vec<String>,
    pub valid_from: Option<Millis>,
    pub valid_to: Option<Millis>,
    /// Ends other current `from --relation--> *` links (a person has one manager).
    pub exclusive: bool,
}

/// Who is asking, and about which moment. Shared by every read.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct View {
    /// Identities of the caller. Required: reads without one are refused.
    pub principals: Vec<String>,
    /// What the database knew at this moment. Defaults to now.
    pub as_of: Option<Millis>,
    /// What was true in the world at this moment. Defaults to `as_of`.
    pub valid_at: Option<Millis>,
}

impl View {
    pub fn of(principal: &str) -> Self {
        View { principals: vec![principal.into()], ..Default::default() }
    }
    pub fn as_of(mut self, t: Millis) -> Self {
        self.as_of = Some(t);
        self
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Query {
    pub text: String,
    pub vector: Option<Vec<f32>>,
    pub k: usize,
    /// How far to walk the graph from the best matches. 0 turns graph search off.
    pub hops: usize,
    /// Vector search effort: higher is more accurate and slower.
    pub ef: usize,
    /// Only memories whose metadata has all of these.
    pub filter: BTreeMap<String, Allowed>,
    /// Only memories that contain every word of `text`.
    pub all_words: bool,
    /// Balance between meaning (1.0) and words (0.0). 0.5 counts them equally.
    pub alpha: f32,
    /// How much newer facts are favoured, from 0.0 (not at all) to 1.0.
    pub recency_bias: f32,
    /// Let the language model reword the question and order the results. Slower.
    pub think: bool,
    pub principals: Vec<String>,
    pub as_of: Option<Millis>,
    pub valid_at: Option<Millis>,
}
impl Default for Query {
    fn default() -> Self {
        Query {
            text: String::new(),
            vector: None,
            k: 10,
            hops: 1,
            ef: 64,
            filter: BTreeMap::new(),
            all_words: false,
            alpha: 0.5,
            recency_bias: 0.0,
            think: false,
            principals: vec![],
            as_of: None,
            valid_at: None,
        }
    }
}
impl Query {
    pub fn new(text: impl Into<String>, principal: &str) -> Self {
        Query { text: text.into(), principals: vec![principal.into()], ..Default::default() }
    }
    pub(crate) fn view(&self) -> View {
        View { principals: self.principals.clone(), as_of: self.as_of, valid_at: self.valid_at }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Memory {
    pub id: u64,
    pub text: String,
    pub entities: Vec<String>,
    pub readers: Vec<String>,
    pub source: Option<String>,
    pub metadata: BTreeMap<String, String>,
    pub recorded_at: Millis,
    pub valid_from: Millis,
    pub valid_to: Option<Millis>,
    pub replaces: Option<u64>,
    pub replaced_by: Option<u64>,
}

/// Why a memory was returned. Ranks start at 1; None means that search did not find it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Why {
    pub vector_rank: Option<usize>,
    pub similarity: Option<f32>,
    pub keyword_rank: Option<usize>,
    pub bm25: Option<f32>,
    pub graph_rank: Option<usize>,
    /// Place given by the language model, when `think` was on.
    pub model_rank: Option<usize>,
    /// Steps through the graph, e.g. `["Ana", "works_at", "Acme"]`.
    pub path: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recalled {
    /// Where it was found. Memory ids are only unique within a scope.
    pub scope: String,
    pub score: f32,
    pub why: Why,
    pub memory: Memory,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Neighbor {
    pub entity: String,
    pub hops: usize,
    pub path: Vec<String>,
}

/// Evidence that a scope or memory was forgotten. Keep it; it contains no personal data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Receipt {
    /// Number of the destroyed key.
    pub scope_id: u64,
    pub forgotten_at: Millis,
    /// Hash of (nonce, scope name): lets someone who knows the name confirm the match.
    pub commitment: String,
    pub nonce: String,
    pub audit_index: u64,
    pub audit_hash: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Verified {
    pub audit_entries: u64,
    pub records_checked: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Stats {
    pub scopes: usize,
    pub files_per_level: Vec<usize>,
    pub table_bytes: u64,
    pub audit_entries: u64,
}
