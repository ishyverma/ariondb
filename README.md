# ArionDB

**Agent memory at full gallop.** An embedded context database for AI agents, written in Rust, with time travel and provable forgetting. Use it from Rust, Python, TypeScript and Go.

There is no server to run. Like SQLite, it is a library that keeps its data in a folder.

```python
import ariondb

with ariondb.open("./memory.arion", "a long passphrase") as db:
    old = db.remember("ana", "Ana works at Acme", entities=["Ana", "Acme"])
    db.remember("ana", "Ana works at Globex", entities=["Ana", "Globex"], replaces=old)

    db.recall("ana", "where does Ana work?", principals=["ana"])                    # Globex
    db.recall("ana", "where does Ana work?", principals=["ana"], as_of=last_month)  # what we knew then

    receipt = db.forget_scope("ana")    # destroys Ana's encryption key
    db.verify_receipt(receipt, "ana")   # True
```

> **Status: experimental.** Built from scratch to explore how databases work. It is well tested for its age, but it has had no outside security review and no production use.

## What it does

- **One query, three searches.** Vector (HNSW), keyword (BM25) and graph results are merged. Each hit says why it was found, including its path through the graph.
- **Time travel.** Every fact stores when it was true and when it was learned. Corrections never overwrite.
- **Provable forgetting.** Each scope (a user, a team, an agent) has its own key. Forgetting destroys the key and returns a receipt you can check later.
- **Closed by default.** All content is encrypted on disk. A read must say who is asking, or it is refused.
- **Tamper-evident audit log.** Reads and writes are chained by keyed hashes and contain no memory content.
- **Crash safe.** Tested by killing the process mid-write, again and again.

## Speed

Apple M3, 8 GB. 20,000 memories, 384 dimensions, encryption and audit log on, synthetic clustered data. Run it yourself: `cargo run --release -p ariondb --example bench`.

| Operation | p50 | p99 |
|---|---|---|
| Recall: vector + keyword + graph, 10 results | 0.24 ms | 0.42 ms |
| Recall: vector only | 0.18 ms | 0.79 ms |
| Neighbours, 2 hops | 0.015 ms | 0.023 ms |
| Single write, flushed to the physical disk | 3.1 ms | 4.1 ms |

Bulk insert runs at about 5,000 memories/s. The first query after opening takes about 130 ms because it loads the scope into memory.

[benchmarks/](benchmarks/README.md) compares graph reads and writes with HydraDB's open engine, and explains why that is not a like-for-like race.

## Try it

You need Rust 1.89+, and `uv`, Node 20+ and Go 1.22+ for the bindings.

```sh
scripts/test-rust.sh           # Rust tests
scripts/test-bindings.sh       # builds and tests Python, Node and Go
examples/cross_language.sh     # Python writes, Go reads, TypeScript forgets
```

Packages are not published yet, so for now each language uses this repository.

**Command line**

```sh
export ARION_KEY="a long passphrase"
cargo run --release -p ariondb-cli -- remember ana "Ana prefers window seats" --about Ana
cargo run --release -p ariondb-cli -- recall ana "which seat?"
```

**Memory for Claude or any MCP client**

```json
{"mcpServers": {"memory": {
  "command": "/path/to/ariondb/target/release/arion",
  "args": ["--db", "/path/to/memory.arion", "mcp", "--scope", "ana"],
  "env": {"ARION_KEY": "a long passphrase"}
}}}
```

Scope and identity are fixed when the server starts. The model cannot change them, so a prompt injection cannot reach another user's memory.

## How it works

```mermaid
flowchart TD
  API["Rust · Python · TypeScript · Go · CLI · MCP"] --> DB["Database layer<br/>permissions, time, audit"]
  DB --> IX["In-memory index per scope<br/>HNSW · BM25 · CSR graph"]
  DB --> ENC["Encrypt with the scope's key"]
  ENC --> WAL["Write-ahead log"] --> MEM["Memtable"] --> SST["Sorted files, compaction"]
  KEYS["Keyring<br/>one key per scope"] --> ENC
```

[docs/DESIGN.md](docs/DESIGN.md) walks through every part and the reasons behind it. [docs/SECURITY.md](docs/SECURITY.md) says exactly what is protected and what is not.

## Limits

- One process opens a database at a time. Threads are fine.
- A scope's index, including its vectors, stays in RAM once used.
- Embeddings and fact extraction are up to you. ArionDB calls no AI model.
- `forget_memory` re-encrypts its whole scope, so it is slow for very large ones.
- The keyring is rewritten when a scope is created. Fine for thousands of scopes, not for millions.
- The audit log is read in full on open and never trimmed. Set `audit_reads=False` if you read a lot.
- Links are inserted one at a time. Keyword search knows English plurals only and does not split Chinese or Japanese into words.
- CI tests the Rust core on macOS, Linux and Windows, and the bindings on macOS and Linux. The bindings are untested on Windows.

## Licence

MIT
