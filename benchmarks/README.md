# Benchmarks

## Finding the right chat: LongMemEval

[LongMemEval](https://github.com/xiaowu0162/LongMemEval) (Wu et al., ICLR 2025) asks questions about past chats. In its S version, each question comes with about 48 chat sessions, and the answer is in one or a few of them. This test stores the sessions, asks the question, and checks which sessions ArionDB returns first.

Measured on 31 December 2026 on an Apple M3 with 8 GB: ArionDB 0.1.0, embeddings from `all-minilm` (45 MB) running on the same machine.

| Setting | A right session in the first 5 | Every right session in the first 5 | Every right session in the first 10 | nDCG at 10 |
|---|---|---|---|---|
| Words and meaning (default) | **98.1%** | 89.6% | 95.3% | 93.2% |
| Meaning only | 97.7% | 86.6% | 94.5% | 90.9% |
| Words only | 96.8% | 84.3% | 91.7% | 89.6% |

Picking 5 sessions at random would include a right one 19% of the time.

| Kind of question, default setting | Questions | A right session in 5 | Every right session in 5 | Every right session in 10 |
|---|---|---|---|---|
| Something the assistant said | 56 | 100.0% | 100.0% | 100.0% |
| A fact that changed later | 72 | 100.0% | 98.6% | 100.0% |
| Something the user said | 64 | 96.9% | 96.9% | 100.0% |
| A preference | 30 | 93.3% | 93.3% | 96.7% |
| Several sessions together | 121 | 100.0% | 83.5% | 90.9% |
| Dates and order | 127 | 96.1% | 81.1% | 92.1% |

**How to read this.**

- **It measures finding, not answering.** No language model wrote or graded an answer. Many published LongMemEval scores, including HydraDB's, are the share of questions answered correctly. Those are harder to get and cannot be compared with the numbers above.
- It covers 470 of the 500 questions. The other 30 ask about things that were never said, so there is no session to find. LongMemEval's own retrieval test leaves them out too.
- The weak spots are questions that need several sessions, or dates such as "10 days ago".
- ArionDB ran with its default settings. Nothing was tuned on these questions.
- A search took 2.9 ms (median) without the embedding: 50 results, over about 200 long exchanges, with four tests running at once.

To repeat it (about 15 minutes), follow the first lines of [longmemeval.py](longmemeval.py).

## Speed

Apple M3, 8 GB. 20,000 memories, 384 dimensions, encryption and audit log on, synthetic clustered data. Run it yourself: `cargo run --release -p ariondb --example bench`.

| Operation | p50 | p99 |
|---|---|---|
| Recall: vector + keyword + graph, 10 results | 0.24 ms | 0.42 ms |
| Recall: vector only | 0.18 ms | 0.79 ms |
| Neighbours, 2 hops | 0.015 ms | 0.023 ms |
| Single write, flushed to the physical disk | 3.1 ms | 4.1 ms |

Bulk insert runs at about 5,000 memories/s. The first query after opening takes about 130 ms because it loads the scope into memory.

### Comparison with HydraDB's open engine

Measured on 31 December 2026 on an Apple M3 with 8 GB of RAM. ArionDB 0.1.0, HydraDB 0.6.0 (official Docker image, local store, the single-node recipe from its README, telemetry off). A graph of 2,000 nodes and 9,983 edges, one Python client.

| Operation | HydraDB p50 / p99 | ArionDB p50 / p99 |
|---|---|---|
| Near-empty query (mostly transport) | 0.41 / 0.72 ms | not applicable |
| 1 hop | 0.81 / 1.15 ms | 0.03 / 0.12 ms |
| 2 hops | 1.62 / 2.85 ms | 0.09 / 0.36 ms |
| One durable write | 13.4 / 18.6 ms | 3.7 / 4.4 ms |

**What this shows.** For a small graph on one machine, a library in your process beats a database behind a network connection.

**What it does not show.** That ArionDB is a better database.

- HydraDB is a server for many machines, with object storage as its source of truth. ArionDB is limited to one process and to scopes that fit in RAM.
- HydraDB ran in Docker's virtual machine and was called over HTTP. ArionDB ran natively, in process.
- HydraDB's optional `graph-indexer` was not running. Its indexes target larger graphs.
- The queries differ slightly: ArionDB walked links in both directions and returned about 102 entities for two hops, HydraDB outgoing links only and about 29.
- Durable writes went to different file systems, so the flush cost differs too.
- HydraDB's hosted product, with its vector search and ranking, was not tested.

To repeat it, start HydraDB as its README describes, then:

```sh
bindings/python/.venv/bin/python benchmarks/compare_hydradb.py
```
