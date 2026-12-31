# Quickstart

Store a company policy and a customer's memory, recall both, correct one, then forget the customer.

## 1. Build it

Packages are not published yet. From the repository root:

```sh
scripts/test-bindings.sh
```

You need Rust 1.89+, `uv`, Node 20+ and Go 1.22+. The script builds and tests all three bindings.

## 2. Run the whole example

```sh
bindings/python/.venv/bin/python examples/quickstart.py   # Python
node examples/quickstart.mjs                              # JavaScript: store, recall and forget
```

The rest of this page explains the Python version.

## 3. Open a database

```python
import ariondb

db = ariondb.open("./shop.arion", "a long passphrase")
```

This creates the folder if it is new. The passphrase unlocks everything in it and cannot be recovered, so keep it in a secret store. Call `db.close()` when you finish, or use `with`.

## 4. Store knowledge and a memory

```python
policy = "# Refund policy\n\nRefunds are available within 30 days. Annual plans are refunded pro rata."
db.add_document("company_docs", "refund-policy.md", policy, entities=["Refunds"], readers=["*"])

told = db.remember("user_123", "Customer asked for a refund and was told to wait for the billing cycle to close.",
                   entities=["Refunds"])
```

`add_document` splits longer text into passages. `remember` stores one fact.

| Argument | What it is |
|---|---|
| First value | The scope: where this fact lives. It is created on the first write. |
| Second value | The document's name, or the fact in plain words. Adding a document again under the same name replaces it. |
| `entities` | The people, things or topics it is about. They connect facts in the graph. |
| `readers` | Who may read it. `"*"` means everyone. Left out, only the scope's own name may. |

## 5. Recall both

```python
question = "Can this customer get a refund, and what have we told them?"

for hit in db.recall(["company_docs", "user_123"], question, principals=["user_123"], k=5):
    print(f"[{hit['scope']}] {hit['memory']['text']}")
```

```text
[user_123] Customer asked for a refund and was told to wait for the billing cycle to close.
[company_docs] Refund policy

Refunds are available within 30 days. Annual plans are refunded pro rata.
```

`principals` says who is asking. ArionDB returns facts, not a written answer: put them in your model's prompt.

This example matches words and relationships. To match by meaning too, name an embedding server when you open the database:

```python
db = ariondb.open("./shop.arion", "a long passphrase",
                  embedder={"url": "http://localhost:11434/v1", "model": "nomic-embed-text"})
```

That address is a local [Ollama](https://ollama.com). For OpenAI use `https://api.openai.com/v1`, with your `key`. The server receives your texts and questions.

## 6. Correct a memory

```python
db.remember("user_123", "The customer's refund was approved.", entities=["Refunds"], replaces=told)
```

Recall now returns the approval. Add `as_of` with an earlier time, in Unix milliseconds, to see what the agent knew then.

## 7. Forget the customer

```python
receipt = db.forget_scope("user_123")
db.verify_receipt(receipt, "user_123")   # True
```

This cannot be undone. [Security](SECURITY.md) explains what the receipt proves.

## What you have built

```mermaid
flowchart LR
  A([Open]) --> B([Remember]) --> C([Recall]) --> D([Pass to your model])
  C --> E([Correct]) --> C
  C --> F([Forget])
```

Next: [Concepts](CONCEPTS.md), or a complete [support agent](COOKBOOK.md).
