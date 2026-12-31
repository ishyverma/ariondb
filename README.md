# ArionDB

**Memory for AI agents, inside your own app.** ArionDB stores what your agent knows and what it has learned about each user, then finds the right context when the agent needs it.

It is a library, not a service: no server, no account, and your data stays in a folder you own. Use it from Python, TypeScript, Go and Rust.

> **Status: experimental.** Well tested for its age, but with no outside security review and no production use.

## What ArionDB is

ArionDB is a context layer for AI applications. You give it two kinds of context:

- **Knowledge:** policies, product facts and notes that many people may read.
- **Memories:** preferences, decisions and past events that belong to one user.

Both are stored the same way. Each lives in a **scope**, such as `company_docs` or `user_123`, and you choose who may read it. Your agent asks a question in plain words, and ArionDB returns the matching facts with the reason each one was found.

## The problem

A language model forgets everything when a conversation ends. The usual fix is a vector database, which finds text that *looks similar* to the question. An agent needs more than that:

| The agent must know | Similar text alone fails because |
|---|---|
| What is true **now** | "Ana works at Acme" and "Ana works at Globex" look equally good |
| How things are **connected** | The answer may be about Ana's manager, who the question never names |
| Who is **asking** | One customer's history must not appear in another's answer |
| What must be **gone** | Old copies can stay on disk after a delete |

Teams often solve this with a vector database, a graph database, a permissions table and code to keep them in step. ArionDB puts those parts in one library.

## See it work

A customer asks about a refund. The agent needs the company policy *and* what this customer was already told.

```python
import ariondb

with ariondb.open("./shop.arion", "a long passphrase") as db:
    # Knowledge: everyone may read it
    policy = "# Refund policy\n\nRefunds are available within 30 days. Annual plans are refunded pro rata."
    db.add_document("company_docs", "refund-policy.md", policy, entities=["Refunds"], readers=["*"])

    # Memory: only this customer
    told = db.remember("user_123", "Customer asked for a refund and was told to wait for the billing cycle to close.",
                       entities=["Refunds"])

    # One question, both scopes
    for hit in db.recall(["company_docs", "user_123"], "Can this customer get a refund?", principals=["user_123"]):
        print(hit["memory"]["text"])
```

```text
Customer asked for a refund and was told to wait for the billing cycle to close.
Refund policy

Refunds are available within 30 days. Annual plans are refunded pro rata.
```

Pass those lines to any model as context. Later, the facts change and the customer leaves:

```python
    db.remember("user_123", "The customer's refund was approved.", entities=["Refunds"], replaces=told)
    db.recall("user_123", "refund", principals=["user_123"])                  # approved
    db.recall("user_123", "refund", principals=["user_123"], as_of=last_week)  # what we knew then

    receipt = db.forget_scope("user_123")     # destroys this customer's key
    db.verify_receipt(receipt, "user_123")    # True
```

The [Quickstart](docs/QUICKSTART.md) runs this from start to finish.

## What you get

- **One question, three searches.** Meaning (vectors), words (BM25) and relationships (graph) are merged into one ranked list. Each result says why it is there.
- **Shared and personal together.** One `recall` can search the company's knowledge and one user's memories.
- **Your files.** Text, Markdown, PDF, Word and CSV files are read and split into passages for you.
- **Precise questions.** Filter by metadata, require every word, balance meaning against words, or favour newer facts.
- **Help from a model, if you want it.** Name a server, such as Ollama or OpenAI, and ArionDB can search by meaning, find the facts in a conversation, build the graph from documents, and reorder results for quality.
- **Memory that stays current.** A correction replaces the old fact but keeps it in history, so you can ask what the agent believed on any date.
- **Forgetting you can check.** Every scope has its own encryption key. Forgetting destroys the key and returns a receipt. [What that proves, and what it does not](docs/SECURITY.md).
- **Closed by default.** Content is encrypted on disk, and a read that does not say who is asking is refused.
- **A record of every access.** The audit log shows tampering and holds no memory content.
- **Nothing to wait for.** A memory can be recalled as soon as `remember` returns.

## What you can build

- Support agents that know the help center and each customer's history: [see the cookbook](docs/COOKBOOK.md)
- Personal assistants that remember one person across sessions
- Coding agents that keep a project's decisions and conventions
- Desktop and on-premises tools whose memory must not leave the machine
- Apps that must delete a user's data and show that they did

## Get started

Packages are not published yet, so build from this repository. You need Rust 1.89+, and `uv`, Node 20+ and Go 1.22+ for the bindings.

```sh
scripts/test-bindings.sh                                    # builds and tests Python, Node and Go
bindings/python/.venv/bin/python examples/quickstart.py     # the example above, in full
```

**Command line**

```sh
export ARION_KEY="a long passphrase"
cargo run --release -p ariondb-cli -- remember ana "Ana prefers window seats" --about Ana
cargo run --release -p ariondb-cli -- add docs README.md --reader "*"
cargo run --release -p ariondb-cli -- recall ana "which seat?" --also docs
```

**Memory for any MCP client**

```json
{"mcpServers": {"memory": {
  "command": "/path/to/ariondb/target/release/arion",
  "args": ["--db", "/path/to/memory.arion", "mcp", "--scope", "ana"],
  "env": {"ARION_KEY": "a long passphrase"}
}}}
```

Scope and identity are fixed when the server starts. The model cannot change them, so a prompt injection cannot reach another user's memory.

## Documentation

| If you want to | Read |
|---|---|
| Run your first example | [Quickstart](docs/QUICKSTART.md) |
| Understand scopes, recall, time and forgetting | [Concepts](docs/CONCEPTS.md) |
| Build a complete agent | [Cookbook: support agent](docs/COOKBOOK.md) |
| Compare it with HydraDB | [ArionDB and HydraDB](docs/HYDRADB.md) |
| Know what is protected | [Security](docs/SECURITY.md) |
| Learn how the database works inside | [Design](docs/DESIGN.md) |

## Performance

Apple M3, 8 GB. 20,000 memories, 384 dimensions, encryption and audit log on, synthetic clustered data. Run it yourself: `cargo run --release -p ariondb --example bench`.

| Operation | p50 | p99 |
|---|---|---|
| Recall: vector + keyword + graph, 10 results | 0.24 ms | 0.42 ms |
| Recall: vector only | 0.18 ms | 0.79 ms |
| Neighbours, 2 hops | 0.015 ms | 0.023 ms |
| Single write, flushed to the physical disk | 3.1 ms | 4.1 ms |

Bulk insert runs at about 5,000 memories/s. The first query after opening takes about 130 ms because it loads the scope into memory.

[benchmarks/](benchmarks/README.md) compares graph reads and writes with HydraDB's open engine, and explains why that is not a like-for-like race.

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
- Scanned PDFs have no text to read. Tables are searched as text: there is no SQL and no sums.
- Extraction and `think` are as good as the model you choose. They are tested against a stand-in server; there are no quality benchmarks yet.
- Without an embedding server or your own vectors, search matches words and relationships, not meaning.
- `forget_memory` re-encrypts its whole scope, so it is slow for very large ones.
- The keyring is rewritten when a scope is created. Fine for thousands of scopes, not for millions.
- The audit log is read in full on open and never trimmed. Set `audit_reads=False` if you read a lot.
- Links are inserted one at a time. Keyword search knows English plurals only and does not split Chinese or Japanese into words.
- CI tests the Rust core on macOS, Linux and Windows, and the bindings on macOS and Linux. The bindings are untested on Windows.

## Credits

ArionDB owes a lot to [HydraDB](https://hydradb.com). Its [documentation](https://docs.hydradb.com/get-started/v2/introduction) shaped how this project explains agent memory: the split between knowledge and memories, the refund example, the order of the guides, and the idea of asking shared and personal context in one query. Thank you to the HydraDB team.

The code and text here are written independently. ArionDB is not affiliated with or endorsed by HydraDB. [How the two compare](docs/HYDRADB.md).

## Licence

MIT
