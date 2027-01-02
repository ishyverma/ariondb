# ArionDB

**Memory for AI agents, inside your own app.**

ArionDB stores what your agent knows and what it learns about each user, then finds the right facts when the agent needs them. It is a library, like SQLite: no server, no account, and your data stays in an encrypted folder you own. Use it from Python, TypeScript, Go and Rust.

> **Experimental.** Well tested for its age, but with no outside security review and no production use.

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

Give those lines to any model as context. When things change:

```python
    # Correct a fact. The old one stays in history.
    db.remember("user_123", "The customer's refund was approved.", entities=["Refunds"], replaces=told)

    # Ask what the agent knew at an earlier time.
    db.recall("user_123", "refund", principals=["user_123"], as_of=last_week)

    # Forget the customer, and keep the proof.
    receipt = db.forget_scope("user_123")
```

## Why not just a vector database?

A vector database finds text that *looks similar*. An agent also needs to know:

| | ArionDB |
|---|---|
| What is true **now**? | Corrections replace old facts, and you can still look back in time |
| How are things **connected**? | Meaning, words and a graph are searched together, and each result says why it was found |
| Who is **asking**? | Every read must name the caller, or it is refused |
| Is it really **gone**? | Forgetting destroys the encryption key and returns a receipt ([what that proves](docs/SECURITY.md)) |

It also reads **text, Markdown, PDF, Word and CSV** files, filters by metadata, and keeps a tamper-evident log of every access. If you name a **model server** such as Ollama or OpenAI, it can search by meaning, learn facts from conversations and reorder results.

## Get started

```sh
pip install ariondb                                          # Python 3.10+
npm install ariondb                                          # Node 20+
go get github.com/ishyverma/ariondb/bindings/go              # Go 1.22+ and a C compiler
cargo add ariondb                                            # Rust 1.89+
cargo install ariondb-cli                                    # the arion command line
```

The Python and Node packages need no Rust on macOS, 64-bit Windows, and Linux from about 2022 on (glibc 2.35+, x64 and ARM). Go works on macOS and Linux. Ready-made `arion` downloads are in the [latest release](https://github.com/ishyverma/ariondb/releases/latest).

Next, follow the [quickstart](docs/QUICKSTART.md). To work on ArionDB itself, clone this repository and run `scripts/test-bindings.sh`, which builds and tests everything.

## Examples

| Example | What it shows |
|---|---|
| [quickstart.py](examples/quickstart.py), [quickstart.mjs](examples/quickstart.mjs) | Store, ask, correct and forget |
| [personal_assistant.py](examples/personal_assistant.py) | Memory across restarts, looking back in time, relationships |
| [team_search.py](examples/team_search.py) | Searching files, where each person sees only what they may |
| [support_agent.py](examples/support_agent.py) | One help center, and a separate history for each customer |
| [with_a_model.py](examples/with_a_model.py) | Learning from a chat, building a graph, finding other words |
| [cross_language.sh](examples/cross_language.sh) | Python writes, Go reads, TypeScript forgets |

All but `with_a_model.py` run offline. The Python ones work after `pip install ariondb`. `scripts/test-examples.sh` runs them all in a clone you have built.

## Documentation

- [Quickstart](docs/QUICKSTART.md): your first database, step by step
- [Concepts](docs/CONCEPTS.md): scopes, recall, time, forgetting and models
- [Cookbook](docs/COOKBOOK.md): build a support agent
- [Command line and MCP](docs/CLI.md): use it from a terminal or an AI app
- [Security](docs/SECURITY.md) and [limits](docs/LIMITS.md): read these before you rely on it
- [Design](docs/DESIGN.md): how the database works inside
- [Benchmarks](benchmarks/README.md): on LongMemEval, a right chat is in the first 5 results for 98.1% of questions. A full recall over 20,000 memories takes about 0.3 ms on an Apple M3

## Credits

[HydraDB](https://hydradb.com) and its [documentation](https://docs.hydradb.com/get-started/v2/introduction) shaped how this project explains agent memory, and inspired several features. Thank you to the HydraDB team. The code and text here are written independently, and ArionDB is not affiliated with or endorsed by HydraDB. [How the two compare](docs/HYDRADB.md).

## Licence

[MIT](LICENSE)
