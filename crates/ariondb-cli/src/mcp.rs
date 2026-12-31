//! Model Context Protocol server over stdin/stdout.
//!
//! The scope and identity are fixed when the server starts. They are not tool
//! arguments, so a prompt injection cannot talk the model into reading another user's
//! memory or acting as someone else.
use ariondb::{Db, Error, NewLink, NewMemory, Query, Result, View};
use serde_json::{json, Value};
use std::io::{BufRead, Write};

const PROTOCOLS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

fn tools(allow_forget: bool) -> Value {
    let names = json!({"type": "array", "items": {"type": "string"}});
    let tool = |name: &str, about: &str, props: Value, required: Value| {
        json!({"name": name, "description": about, "inputSchema": {"type": "object", "properties": props, "required": required}})
    };
    let mut t = vec![
        tool("remember", "Store one fact in long-term memory. Pass `replaces` when it corrects an earlier memory.",
            json!({"text": {"type": "string"}, "entities": names, "source": {"type": "string"}, "replaces": {"type": "integer"}}), json!(["text"])),
        tool("recall", "Search long-term memory. `as_of` (Unix ms) answers from what was known at that time.",
            json!({"query": {"type": "string"}, "k": {"type": "integer"}, "as_of": {"type": "integer"}}), json!(["query"])),
        tool("link", "Record a relationship between two entities. `exclusive` ends the previous one, e.g. a new manager.",
            json!({"from": {"type": "string"}, "relation": {"type": "string"}, "to": {"type": "string"}, "exclusive": {"type": "boolean"}}),
            json!(["from", "relation", "to"])),
        tool("neighbors", "List what an entity is connected to, with the path to each.",
            json!({"entity": {"type": "string"}, "hops": {"type": "integer"}}), json!(["entity"])),
        tool("history", "Show every version of a memory.", json!({"id": {"type": "integer"}}), json!(["id"])),
    ];
    if allow_forget {
        t.push(tool("forget_memory", "Permanently destroy one memory. Cannot be undone.", json!({"id": {"type": "integer"}}), json!(["id"])));
    }
    json!({ "tools": t })
}

struct Server<'a> {
    db: &'a Db,
    scope: &'a str,
    who: &'a str,
    allow_forget: bool,
}

impl Server<'_> {
    fn tool(&self, name: &str, a: &Value) -> Result<Value> {
        let text = |k: &str| a[k].as_str().map(String::from).ok_or_else(|| Error::Invalid(format!("{k} must be a string")));
        let id = || a["id"].as_u64().ok_or_else(|| Error::Invalid("id must be a number".into()));
        let readers = vec![self.who.to_string()];
        let v = match name {
            "remember" => {
                let entities = a["entities"].as_array().map(|v| v.iter().filter_map(|e| e.as_str().map(String::from)).collect());
                let replaces = a["replaces"].as_u64();
                if let Some(old) = replaces {
                    self.db.get(self.scope, old, View::of(self.who))?; // may only correct what it can see
                }
                let m = NewMemory {
                    text: text("text")?,
                    entities: entities.unwrap_or_default(),
                    source: a["source"].as_str().map(String::from),
                    readers: if replaces.is_some() { vec![] } else { readers },
                    replaces,
                    ..Default::default()
                };
                json!({"id": self.db.remember(self.scope, m)?})
            }
            "recall" => {
                let q = Query { k: a["k"].as_u64().unwrap_or(8).min(50) as usize, as_of: a["as_of"].as_i64(), ..Query::new(text("query")?, self.who) };
                match self.db.recall(self.scope, q) {
                    Err(Error::ScopeNotFound) => json!([]), // nothing stored yet
                    r => json!(r?),
                }
            }
            "link" => {
                let l = NewLink {
                    from: text("from")?, relation: text("relation")?, to: text("to")?, readers,
                    exclusive: a["exclusive"].as_bool().unwrap_or(false), ..Default::default()
                };
                json!({"id": self.db.link(self.scope, l)?})
            }
            "neighbors" => json!(self.db.neighbors(self.scope, &text("entity")?, a["hops"].as_u64().unwrap_or(1) as usize, 100, View::of(self.who))?),
            "history" => json!(self.db.history(self.scope, id()?, View::of(self.who))?),
            "forget_memory" if self.allow_forget => {
                self.db.get(self.scope, id()?, View::of(self.who))?;
                json!(self.db.forget_memory(self.scope, id()?)?)
            }
            _ => return Err(Error::Invalid(format!("unknown tool: {name}"))),
        };
        Ok(v)
    }

    fn handle(&self, req: &Value) -> Option<Value> {
        let id = req.get("id")?.clone(); // notifications get no answer
        let p = &req["params"];
        let result = match req["method"].as_str().unwrap_or("") {
            "initialize" => {
                let asked = p["protocolVersion"].as_str().unwrap_or("");
                let version = PROTOCOLS.iter().find(|v| **v == asked).unwrap_or(&PROTOCOLS[0]);
                json!({"protocolVersion": version, "capabilities": {"tools": {}},
                       "serverInfo": {"name": "ariondb", "version": env!("CARGO_PKG_VERSION")}})
            }
            "ping" => json!({}),
            "tools/list" => tools(self.allow_forget),
            "tools/call" => {
                let (body, failed) = match self.tool(p["name"].as_str().unwrap_or(""), &p["arguments"]) {
                    Ok(v) => (v.to_string(), false),
                    Err(e) => (format!("{}: {e}", e.code()), true),
                };
                json!({"content": [{"type": "text", "text": body}], "isError": failed})
            }
            m => return Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("unknown method: {m}")}})),
        };
        Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }
}

pub fn serve(db: &Db, scope: &str, who: &str, allow_forget: bool) -> Result<()> {
    let s = Server { db, scope, who, allow_forget };
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let answer = match serde_json::from_str::<Value>(&line) {
            Ok(req) => s.handle(&req),
            Err(e) => Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": e.to_string()}})),
        };
        if let Some(a) = answer {
            writeln!(out, "{a}")?;
            out.flush()?;
        }
    }
    Ok(())
}
