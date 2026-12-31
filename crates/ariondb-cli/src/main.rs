mod mcp;

use ariondb::{Allowed, Db, ModelServer, Memory, NewDocument, NewLink, NewMemory, Options, Query, Receipt, Result, View};
use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

/// ArionDB: memory for AI agents. The passphrase is read from ARION_KEY.
///
/// To search by meaning, set ARION_EMBED_URL (e.g. http://localhost:11434/v1) and
/// ARION_EMBED_MODEL, plus ARION_EMBED_KEY if the server wants one. For --extract and
/// --think, set ARION_LLM_URL, ARION_LLM_MODEL and ARION_LLM_KEY in the same way.
/// ARION_LLM_REASONING=none makes models that think first answer at once.
#[derive(Parser)]
#[command(name = "arion", version)]
struct Cli {
    /// Database folder
    #[arg(long, default_value = "./memory.arion", global = true)]
    db: PathBuf,
    #[command(subcommand)]
    cmd: Cmd,
}
#[derive(Args)]
struct Asker {
    /// Who is asking (default: the scope itself)
    #[arg(long = "as", value_name = "PRINCIPAL")]
    who: Vec<String>,
    /// What was known at this Unix time in milliseconds
    #[arg(long)]
    as_of: Option<i64>,
}
impl Asker {
    fn view(self, scope: &str) -> View {
        let principals = if self.who.is_empty() { vec![scope.into()] } else { self.who };
        View { principals, as_of: self.as_of, valid_at: None }
    }
}
#[derive(Subcommand)]
enum Cmd {
    /// Store a memory
    Remember {
        scope: String,
        text: String,
        /// Entity this is about (repeatable)
        #[arg(long)]
        about: Vec<String>,
        /// Who may read it (repeatable)
        #[arg(long)]
        reader: Vec<String>,
        /// Id of the memory this corrects
        #[arg(long)]
        replaces: Option<u64>,
    },
    /// Split files into passages and store them: text, Markdown, PDF, DOCX, CSV or TSV. Adding a file again replaces it
    Add {
        scope: String,
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Entity they are about (repeatable)
        #[arg(long)]
        about: Vec<String>,
        /// Who may read them (repeatable)
        #[arg(long)]
        reader: Vec<String>,
        /// Ask the language model for entities and relationships
        #[arg(long)]
        extract: bool,
    },
    /// List the documents in a scope
    Documents {
        scope: String,
        #[command(flatten)]
        asker: Asker,
    },
    /// End a document. It stays in history
    EndDocument { scope: String, name: String },
    /// Search memories
    Recall {
        scope: String,
        query: String,
        /// Another scope to search at the same time (repeatable)
        #[arg(long)]
        also: Vec<String>,
        /// Only memories with this metadata, as name=value (repeatable; the same name twice means either)
        #[arg(long = "where", value_name = "NAME=VALUE")]
        filter: Vec<String>,
        /// Only memories that contain every word
        #[arg(long)]
        all_words: bool,
        /// Favour newer facts, from 0 to 1
        #[arg(long, default_value_t = 0.0)]
        newer: f32,
        /// Let the language model reword the question and order the results
        #[arg(long)]
        think: bool,
        #[arg(short, default_value_t = 5)]
        k: usize,
        #[command(flatten)]
        asker: Asker,
    },
    /// Connect two entities
    Link {
        scope: String,
        from: String,
        relation: String,
        to: String,
        /// End other current links with the same start and relation
        #[arg(long)]
        exclusive: bool,
    },
    /// Show what an entity is connected to
    Neighbors {
        scope: String,
        entity: String,
        #[arg(long, default_value_t = 2)]
        hops: usize,
        #[command(flatten)]
        asker: Asker,
    },
    /// Show all versions of a memory
    History {
        scope: String,
        id: u64,
        #[command(flatten)]
        asker: Asker,
    },
    /// Destroy the key of a scope, or of one memory with --id. Cannot be undone
    Forget {
        scope: String,
        #[arg(long)]
        id: Option<u64>,
        /// Confirm
        #[arg(long)]
        yes: bool,
    },
    /// Check a receipt file made by `forget`
    CheckReceipt { file: PathBuf, scope: Option<String> },
    /// Check all checksums, encryption and the audit log
    Verify,
    /// Print the audit log
    Audit {
        #[arg(short, default_value_t = 20)]
        n: usize,
    },
    /// Print database statistics
    Stats,
    /// Rewrite files, removing the remains of forgotten data
    Compact,
    /// Serve one scope to an AI agent over MCP (stdin/stdout)
    Mcp {
        #[arg(long)]
        scope: String,
        /// Fixed identity of the agent (default: the scope itself)
        #[arg(long = "as", value_name = "PRINCIPAL")]
        who: Option<String>,
        /// Also offer the forget_memory tool
        #[arg(long)]
        allow_forget: bool,
    },
}

fn show(m: &Memory) {
    println!("#{} {}", m.id, m.text);
    if let Some(by) = m.replaced_by {
        println!("    replaced by #{by}");
    }
}
fn pretty(v: &impl serde::Serialize) {
    println!("{}", serde_json::to_string_pretty(v).expect("plain data"));
}

fn run(cli: Cli) -> Result<()> {
    let key = std::env::var("ARION_KEY").map_err(|_| ariondb::Error::Invalid("set the passphrase in ARION_KEY".into()))?;
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let server = |kind: &str| match (var(&format!("ARION_{kind}_URL")), var(&format!("ARION_{kind}_MODEL"))) {
        (Some(url), Some(model)) => Ok(Some(ModelServer { url, model, key: var(&format!("ARION_{kind}_KEY")), reasoning_effort: var(&format!("ARION_{kind}_REASONING")) })),
        (None, None) => Ok(None),
        _ => Err(ariondb::Error::Invalid(format!("set both ARION_{kind}_URL and ARION_{kind}_MODEL, or neither"))),
    };
    let db = Db::open_with(&cli.db, &key, Options { embedder: server("EMBED")?, llm: server("LLM")?, ..Default::default() })?;
    match cli.cmd {
        Cmd::Remember { scope, text, about, reader, replaces } => {
            let m = NewMemory { text, entities: about, readers: reader, replaces, ..Default::default() };
            println!("#{}", db.remember(&scope, m)?);
        }
        Cmd::Add { scope, files, about, reader, extract } => {
            for f in files {
                let d = NewDocument { extract, entities: about.clone(), readers: reader.clone(), ..Default::default() };
                println!("{}: {} passages", f.display(), db.add_file(&scope, &f, d)?.len());
            }
        }
        Cmd::Documents { scope, asker } => {
            let v = asker.view(&scope);
            db.documents(&scope, v)?.iter().for_each(|d| println!("{}: {} passages", d.name, d.passages.len()));
        }
        Cmd::EndDocument { scope, name } => println!("ended {} passages", db.end_document(&scope, &name)?),
        Cmd::Recall { scope, query, also, filter, all_words, newer, think, k, asker } => {
            let mut wanted: std::collections::BTreeMap<String, Vec<String>> = Default::default();
            for f in filter {
                let (name, value) = f.split_once('=').ok_or_else(|| ariondb::Error::Invalid(format!("--where needs name=value, not {f}")))?;
                wanted.entry(name.into()).or_default().push(value.into());
            }
            let filter = wanted.into_iter().map(|(k, v)| (k, Allowed::Any(v))).collect();
            let v = asker.view(&scope);
            let scopes: Vec<_> = std::iter::once(&scope).chain(&also).map(String::as_str).collect();
            let hits = db.recall_across(&scopes, Query { text: query, k, filter, all_words, recency_bias: newer, think, principals: v.principals, as_of: v.as_of, ..Default::default() })?;
            if hits.is_empty() {
                println!("nothing found");
            }
            for h in hits {
                if !also.is_empty() {
                    print!("{} ", h.scope);
                }
                show(&h.memory);
                let mut why = vec![];
                if let Some(r) = h.why.vector_rank {
                    why.push(format!("meaning #{r}"));
                }
                if let Some(r) = h.why.keyword_rank {
                    why.push(format!("words #{r}"));
                }
                if h.why.graph_rank.is_some() {
                    why.push(format!("graph: {}", h.why.path.join(" ")));
                }
                if let Some(r) = h.why.model_rank {
                    why.push(format!("model #{r}"));
                }
                println!("    score {:.4} ({})", h.score, why.join(", "));
            }
        }
        Cmd::Link { scope, from, relation, to, exclusive } => {
            println!("#{}", db.link(&scope, NewLink { from, relation, to, exclusive, ..Default::default() })?)
        }
        Cmd::Neighbors { scope, entity, hops, asker } => {
            let v = asker.view(&scope);
            for n in db.neighbors(&scope, &entity, hops, 100, v)? {
                println!("{}", n.path.join(" "));
            }
        }
        Cmd::History { scope, id, asker } => {
            let v = asker.view(&scope);
            db.history(&scope, id, v)?.iter().for_each(show);
        }
        Cmd::Forget { scope, id, yes } => {
            if !yes {
                return Err(ariondb::Error::Invalid("this cannot be undone; add --yes to confirm".into()));
            }
            let r = match id {
                Some(id) => db.forget_memory(&scope, id)?,
                None => db.forget_scope(&scope)?,
            };
            pretty(&r);
        }
        Cmd::CheckReceipt { file, scope } => {
            let r: Receipt = serde_json::from_slice(&std::fs::read(file)?).map_err(|e| ariondb::Error::Invalid(e.to_string()))?;
            let ok = db.verify_receipt(&r, scope.as_deref())?;
            println!("{}", if ok { "valid: the key is destroyed and the audit log agrees" } else { "NOT valid" });
            if !ok {
                std::process::exit(1);
            }
        }
        Cmd::Verify => pretty(&db.verify()?),
        Cmd::Audit { n } => db.audit(n)?.iter().for_each(|e| println!("{:>6}  {}  scope {:<4} {:<15} {}", e.index, e.at, e.scope_id, e.op, e.detail)),
        Cmd::Stats => pretty(&db.stats()),
        Cmd::Compact => db.compact()?,
        Cmd::Mcp { scope, who, allow_forget } => mcp::serve(&db, &scope, who.as_deref().unwrap_or(&scope), allow_forget)?,
    }
    Ok(())
}

fn main() {
    if let Err(e) = run(Cli::parse()) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
