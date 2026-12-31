//! One entry point for every language: an operation name plus JSON-like arguments.
//! Python, TypeScript, Go, the CLI and the MCP server all go through here, which is
//! what keeps them identical.
use crate::error::{invalid, Error, Result};
use crate::types::*;
use crate::{Db, Options};
use parking_lot::RwLock;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Map, Value};

/// A database that can be closed explicitly, for garbage-collected languages.
pub struct Handle(RwLock<Option<Db>>);

struct Args(Map<String, Value>);
impl Args {
    fn take<T: DeserializeOwned>(&mut self, name: &str) -> Result<T> {
        let v = self.0.remove(name).ok_or_else(|| invalid(format!("missing argument: {name}")))?;
        serde_json::from_value(v).map_err(|e| invalid(format!("{name}: {e}")))
    }
    fn or<T: DeserializeOwned>(&mut self, name: &str, default: T) -> Result<T> {
        match self.0.get(name) {
            None | Some(Value::Null) => {
                self.0.remove(name);
                Ok(default)
            }
            _ => self.take(name),
        }
    }
    /// Everything left over becomes one struct; unknown names are errors, not typos
    /// that silently do nothing.
    fn rest<T: DeserializeOwned>(self) -> Result<T> {
        serde_json::from_value(Value::Object(self.0)).map_err(|e| invalid(e.to_string()))
    }
    fn done(self) -> Result<()> {
        self.rest::<Nothing>().map(|_| ())
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

fn out(v: impl serde::Serialize) -> Result<Value> {
    serde_json::to_value(v).map_err(|e| invalid(e.to_string()))
}

impl Handle {
    pub fn open(path: &str, passphrase: &str, options: Value) -> Result<Handle> {
        let o: Options = if options.is_null() {
            Options::default()
        } else {
            serde_json::from_value(options).map_err(|e| invalid(format!("options: {e}")))?
        };
        Ok(Handle(RwLock::new(Some(Db::open_with(path, passphrase, o)?))))
    }

    /// Waits for running calls, saves and releases the database. Safe to call twice.
    pub fn close(&self) -> Result<()> {
        match self.0.write().take() {
            Some(db) => db.checkpoint(),
            None => Ok(()),
        }
    }

    pub fn call(&self, op: &str, args: Value) -> Result<Value> {
        let guard = self.0.read();
        let db = guard.as_ref().ok_or(Error::Closed)?;
        let mut a = match args {
            Value::Object(m) => Args(m),
            Value::Null => Args(Map::new()),
            _ => return Err(invalid("arguments must be an object")),
        };
        match op {
            "remember" => {
                let s: String = a.take("scope")?;
                out(db.remember(&s, a.rest()?)?)
            }
            "remember_many" => {
                let (s, items): (String, _) = (a.take("scope")?, a.take("items")?);
                a.done()?;
                out(db.remember_many(&s, items)?)
            }
            "add_document" => {
                let s: String = a.take("scope")?;
                out(db.add_document(&s, a.rest()?)?)
            }
            "add_file" => {
                let (s, path): (String, String) = (a.take("scope")?, a.take("path")?);
                out(db.add_file(&s, path, a.rest()?)?)
            }
            "documents" => {
                let s: String = a.take("scope")?;
                out(db.documents(&s, a.rest()?)?)
            }
            "end_document" => {
                let (s, name): (String, String) = (a.take("scope")?, a.take("name")?);
                a.done()?;
                out(db.end_document(&s, &name)?)
            }
            "remember_chat" => {
                let s: String = a.take("scope")?;
                out(db.remember_chat(&s, a.rest()?)?)
            }
            "prompt" => {
                let (question, hits): (String, Vec<Recalled>) = (a.take("question")?, a.take("hits")?);
                a.done()?;
                out(crate::prompt(&question, &hits))
            }
            "link" => {
                let s: String = a.take("scope")?;
                out(db.link(&s, a.rest()?)?)
            }
            "end" => {
                let (s, id, at): (String, _, _) = (a.take("scope")?, a.take("id")?, a.or("at", None)?);
                a.done()?;
                out(db.end(&s, id, at)?)
            }
            "recall" => {
                let scopes: Vec<String> = match a.or("scopes", None)? {
                    Some(all) => all,
                    None => vec![a.take("scope")?],
                };
                out(db.recall_across(&scopes.iter().map(String::as_str).collect::<Vec<_>>(), a.rest()?)?)
            }
            "neighbors" => {
                let (s, e): (String, String) = (a.take("scope")?, a.take("entity")?);
                let (hops, limit) = (a.or("hops", 1)?, a.or("limit", 100)?);
                out(db.neighbors(&s, &e, hops, limit, a.rest::<View>()?)?)
            }
            "get" | "history" => {
                let (s, id): (String, u64) = (a.take("scope")?, a.take("id")?);
                let v: View = a.rest()?;
                if op == "get" { out(db.get(&s, id, v)?) } else { out(db.history(&s, id, v)?) }
            }
            "forget_scope" => {
                let s: String = a.take("scope")?;
                a.done()?;
                out(db.forget_scope(&s)?)
            }
            "forget_memory" => {
                let (s, id): (String, u64) = (a.take("scope")?, a.take("id")?);
                a.done()?;
                out(db.forget_memory(&s, id)?)
            }
            "verify_receipt" => {
                let (r, s): (Receipt, Option<String>) = (a.take("receipt")?, a.or("scope", None)?);
                a.done()?;
                out(db.verify_receipt(&r, s.as_deref())?)
            }
            "audit" => {
                let n = a.or("limit", 100)?;
                a.done()?;
                out(db.audit(n)?)
            }
            "verify" | "stats" | "scopes" | "compact" | "checkpoint" => {
                a.done()?;
                match op {
                    "verify" => out(db.verify()?),
                    "stats" => out(db.stats()),
                    "scopes" => out(db.scopes()),
                    "compact" => out(db.compact()?),
                    _ => out(db.checkpoint()?),
                }
            }
            _ => Err(invalid(format!("unknown operation: {op}"))),
        }
    }

    /// Same as `call`, with JSON text on both sides and errors as data:
    /// `{"ok": ...}` or `{"error": {"code": "...", "message": "..."}}`.
    pub fn call_json(&self, op: &str, args: &str) -> String {
        let r = serde_json::from_str(args).map_err(|e| invalid(e.to_string())).and_then(|a| self.call(op, a));
        envelope(r).to_string()
    }
}

pub fn envelope(r: Result<Value>) -> Value {
    match r {
        Ok(v) => json!({ "ok": v }),
        Err(e) => json!({"error": {"code": e.code(), "message": e.to_string()}}),
    }
}
