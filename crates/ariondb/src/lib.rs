//! ArionDB is an embedded context database for AI agents: graph, vector and keyword
//! recall in one library, with time travel, per-reader permissions and provable
//! forgetting.
//!
//! ```
//! use ariondb::{Db, NewMemory, Query};
//! # let dir = tempfile::tempdir().unwrap();
//! # let path = dir.path();
//! let db = Db::open(path, "a long passphrase")?;
//! db.remember("ana", NewMemory::new("Ana prefers window seats").about(&["Ana"]))?;
//!
//! let hits = db.recall("ana", Query::new("which seat?", "ana"))?;
//! assert_eq!(hits[0].memory.text, "Ana prefers window seats");
//!
//! let receipt = db.forget_scope("ana")?;
//! assert!(db.verify_receipt(&receipt, Some("ana"))?);
//! # Ok::<(), ariondb::Error>(())
//! ```
#![forbid(unsafe_code)]
pub mod api;
mod assist;
mod audit;
mod crypto;
mod db;
mod document;
mod engine;
mod error;
mod files;
mod graph;
mod hnsw;
mod index;
mod server;
mod text;
mod types;

pub use assist::prompt;
pub use audit::AuditEntry;
pub use db::{Db, Options};
pub use engine::Durability;
pub use error::{Error, Result};
pub use server::ModelServer;
pub use types::*;
