# How ArionDB works

Written for someone who knows some programming and is still learning Rust and databases. Read it next to the code; each section names its file.

```mermaid
flowchart TD
  API["Rust · Python · TypeScript · Go · CLI · MCP"] --> DB["Database layer<br/>permissions, time, audit"]
  DB --> IX["In-memory index per scope<br/>HNSW · BM25 · CSR graph"]
  DB --> ENC["Encrypt with the scope's key"]
  ENC --> WAL["Write-ahead log"] --> MEM["Memtable"] --> SST["Sorted files, compaction"]
  KEYS["Keyring<br/>one key per scope"] --> ENC
```

## 1. The storage engine: `src/engine/`

The engine is a sorted key-value store. It knows nothing about memories.

**The problem.** Disks are fast at appending and slow at changing things in the middle. So we never change anything in place. This design is called a *log-structured merge tree* (LSM).

**A write**
1. The batch is appended to the **write-ahead log** (`wal.rs`) with a checksum.
2. It goes into the **memtable**, a sorted skip list in RAM.
3. The log is flushed to disk. Only now does the caller hear "done".

**When the memtable is full**, it is frozen and written out as a sorted file, an **SST** (`table.rs`). A background thread merges files into levels, where files never overlap. This is **compaction**.

**A read** checks the memtable, then frozen memtables, then files from newest to oldest. Two tricks keep this cheap: a **bloom filter** per file answers "definitely not here" without touching the disk, and a **block cache** (`cache.rs`) keeps hot 4 KB blocks in RAM.

**Group commit.** A flush takes milliseconds. If ten threads are waiting, one flushes for all ten (`sync_to`).

**Snapshots (MVCC).** Each write gets a sequence number, and old versions are kept while someone needs them. A reader picks a number and sees the database exactly as it was then.

**After a crash**, the log is replayed. A damaged end is normal: that write was never confirmed. Damage *in the middle* means confirmed data is lost, so opening fails loudly.

**If a flush fails**, the engine refuses further writes until reopened. After a failed `fsync` nobody can know what reached the disk.

## 2. Encryption: `src/crypto.rs`

```
passphrase --Argon2id--> master key --unlocks--> KEYS file --holds--> a random key per scope
```

Every record is encrypted *before* it enters the engine, using XChaCha20-Poly1305. The log, the files and every old copy hold only ciphertext. The record's key is authenticated too, so an attacker cannot swap two records.

## 3. Forgetting: `forget_scope` and `forget_memory` in `src/db.rs`

Deleting from an LSM is awkward: old copies remain in files until compaction. So we destroy the 32-byte key instead, and every copy becomes noise at once. This is *crypto-shredding*. Compaction removes the noise later.

For one memory, we copy the rest of the scope under a new key and destroy the old one. Replacing the `KEYS` file is a single atomic rename, so a crash leaves either the old state or the new one.

A running `recall` holds a read lock until it finishes, and forgetting takes the write lock. That is why nothing can be returned after `forget_scope` returns. `nothing_leaks_after_forget_returns` tests this.

## 4. Time: `Span` in `src/index.rs`

Each fact has two time axes:

- **valid time**: when it was true in the world (`valid_from`, `valid_to`)
- **recorded time**: when the database learned it (`recorded_at`)

When a fact ends we do not edit it. We write a small `Closure` beside it: "at time T we learned that this stopped being true at time F". Asking `as_of` a moment before T ignores the closure, so you see what the agent believed then. This is called a *bitemporal* model.

## 5. Search

- **Vectors, `src/hnsw.rs`.** HNSW is a graph of points with long links on top and short links below. Filters apply *during* the search. If too few allowed points are found, we fall back to an exact scan instead of returning too few.
- **Keywords, `src/text.rs`.** An inverted index with BM25 ranking.
- **Graph, `src/graph.rs`.** Neighbours sit in one flat array (CSR), with a small overlay for new links. Recall starts from entities named in the question or found in the best hits, and walks outwards. Links the caller may not see are never followed, so paths cannot leak them.
- **Merging, `Index::recall`.** Scores from different searches cannot be compared, but ranks can. *Reciprocal rank fusion* adds `1 / (60 + rank)` from each list. Graph hits count half, because they are indirect evidence.

- **Several scopes, `recall_across` and `merge`.** Each scope is searched alone, then the results are ranked again together by similarity and BM25 score. Ranks from separate scopes cannot be compared: the best of a poor scope may be worse than the tenth of a good one. BM25 depends on each scope's own word counts, so across scopes it is approximate. All scopes stay locked until the results are read, always in name order, so that two calls cannot wait for each other.

Only the texts of the final results are read and decrypted from storage.

## 6. Documents and models: `src/files.rs`, `src/document.rs`, `src/server.rs`, `src/assist.rs`

A document is not a new kind of record. It becomes ordinary memories that carry the document's name, so permissions, time travel and forgetting already work. Adding it again ends the old passages and stores the new ones in one atomic batch.

**Filters** are checked during each search, like permissions. Each `name = value` pair is a number held in RAM with the memory.

**The language model is never trusted.** It may only replace ids that it was shown, and only facts that the readers of the conversation can see. `think` holds no lock while the model works, which may take seconds, so it checks at the end that every result still exists and may still be read. Without that check, something forgotten meanwhile could come back.

Vectors are requested *before* any lock is taken. A slow server delays only the caller, and a failed one leaves nothing half-written.

## 7. One core, four languages: `src/api.rs`

Every binding calls the same function: an operation name plus JSON-like arguments. `conformance/cases.json` runs in Rust, Python, Node and Go, so a difference between languages is a failing test. The price is converting arguments, which matters most for long vectors.

## 8. How it is tested

| Risk | Test |
|---|---|
| Wrong answers after flushes, compactions, reopens | Random operations compared with a `BTreeMap` |
| Half-written log | Log cut at every byte position |
| Silent corruption | One bit flipped in every byte of a table file |
| Lost writes | Process killed with SIGKILL 12 times while writing and forgetting |
| Plaintext on disk | All files searched for known words |
| Edited audit log | Lines changed, swapped, removed, cut off |
| Late results or deadlock across scopes | Opposite orders, writers and forgetting at once |
| Forgotten data returned by a slow `think` | A scope is forgotten and its name reused while the model works |
| A model that answers nonsense | Unknown ids, bad links, code blocks, no JSON |
| Any rule above failing in combination | Random operations compared with a simple model, and eight threads doing everything at once |
| Approximate search too approximate | Compared with exact search, with and without filters |

## 9. Decisions worth questioning

- **Indexes live in RAM.** Simple and fast, but it limits scope size. Vectors on disk would be the next big step.
- **Writes within one scope queue up.** They share a flush only across scopes, or through `remember_many`.
- **Publishing a write briefly blocks readers of that scope**, because adding to HNSW changes shared links. Storage snapshots do not block; this index does.
- **No `unsafe` in the core.** The compiler enforces it (`#![forbid(unsafe_code)]`). Only the thin C and Node layers need `unsafe`.
