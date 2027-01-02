# ArionDB

Memory for AI agents, inside your own app: an embedded, encrypted database with time travel and provable forgetting. No server and no account.

```rust
use ariondb::{Db, NewMemory, Query};

fn main() -> ariondb::Result<()> {
    let db = Db::open("./memory.arion", "a long passphrase")?;
    db.remember("ana", NewMemory::new("Ana prefers window seats").about(&["Ana"]))?;
    for hit in db.recall("ana", Query::new("which seat?", "ana"))? {
        println!("{}", hit.memory.text);
    }
    Ok(())
}
```

Experimental: no outside security review and no production use yet. Guides, examples and limits are in the [repository](https://github.com/ishyverma/ariondb).
