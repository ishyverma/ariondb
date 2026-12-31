# ArionDB and HydraDB

Both give AI agents memory: they store knowledge and memories, connect them in a graph, and return the context that fits the person asking. They are built for different places. HydraDB is a hosted platform. ArionDB is a library inside your app.

HydraDB's documentation shaped how ArionDB explains agent memory, and we credit it gladly. ArionDB is an independent project, not affiliated with or endorsed by HydraDB. This page is based on [HydraDB's v2 documentation](https://docs.hydradb.com/get-started/v2/introduction), read on 31 December 2026.

## The same ideas, side by side

| Idea | HydraDB | ArionDB |
|---|---|---|
| Separate customers | `database` | A database folder |
| Group inside it | `collection` | Scope |
| Add context | `context.ingest` | `add_document` or `remember` |
| Ask | `query` | `recall` |
| Shared documents | `type: "knowledge"` | A shared scope with `readers=["*"]` |
| A user's memories | `type: "memory"` | The user's own scope |
| Who is asking | `acl`, optional on a query | `principals`, required on every read |
| Several groups in one query | `collections`; each must exist | A list of scopes; missing ones are skipped |
| Combined search | Meaning, keywords and a context graph | Vectors, BM25 and a graph |
| Replace a source | Ingest again with the same `id` | Add again under the same name; the old version stays in history |
| Remove a user | Delete the collection | `forget_scope`, which returns a receipt |

## Where they differ

| | HydraDB | ArionDB |
|---|---|---|
| Runs | As a hosted service you call | Inside your process; offline unless you name a remote embedder |
| Scale | Serverless, built for very large data | One process; a scope's index must fit in RAM |
| New context | Indexed in the background | Ready when `remember` returns |
| Models for embeddings, extraction and reranking | Included and tuned | You choose a server, local or remote |
| Files | PDF, Word, Markdown, CSV, Excel and more | Text, Markdown, PDF, Word, CSV, TSV |
| Facts from conversations | `infer: true` | `remember_chat` |
| Graph from documents | Always built | With `extract=True` |
| Careful queries | `mode: "thinking"` | `think=True` |
| Filters and tuning | `metadata_filters` with several operators, `alpha`, `recency_bias`, `operator` | `filter` (equals, any of), `alpha`, `recency_bias`, `all_words` |
| Ready-made prompt | `build_string` | `prompt` |
| Questions over tables | Answered with SQL | Rows are searched as text |
| Your own graph queries | Cypher | `neighbors` only |
| Webhooks, dashboard, accounts | Yes | None: it is a library |
| App data and plugins | Slack, Jira, Gmail and others | None; an MCP server and a CLI |
| Published answer-quality benchmarks | Yes, self-reported | None yet |
| Maturity | Commercial product | Experimental |

## Which to choose

**Choose HydraDB** to upload files, connect apps and get tuned retrieval without running anything, or when your data is large.

**Choose ArionDB** when memory must stay on the machine, work offline, answer "what did we know then?", or be forgotten with a receipt, and you are comfortable with experimental software.

## Speed

[The benchmark](../benchmarks/README.md) compares graph reads and writes with HydraDB's open-source engine, not its hosted product, and explains why it is not a like-for-like race. Neither result says which gives better answers.
