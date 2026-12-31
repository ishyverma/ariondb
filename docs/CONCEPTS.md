# Concepts

The ideas you need to use ArionDB well. For how it works inside, read [Design](DESIGN.md).

## 1. Knowledge and memories

| | Knowledge | Memories |
|---|---|---|
| What it is | What your organisation has written down | What your agent has learned about a user |
| Examples | Policies, product facts, runbooks | Preferences, decisions, things already tried |
| Who reads it | Many people | Usually one user |
| Suggested scope | One shared scope, such as `company_docs` | One per user, such as `user_123` |
| Readers | `["*"]`, or named groups | Leave empty: only the scope's own name |

This is a way to organise your data, not a setting. Both are found with `recall`.

**Facts:** store one per `remember`. Short facts are found more precisely and can be corrected one at a time. A language model can also [find them in a conversation](#8-help-from-a-language-model).

**Documents:** `add_document` splits text into passages of up to `passage_chars` characters (default 1000), at paragraphs and sentences where possible.

- Names ending in `.md` are also split at headings, and each passage starts with its headings, such as `Refunds > Annual plans`.
- Adding the same name again replaces the whole document in one step. The old version stays in history.
- Each passage has `document` and `part` in its metadata.
- `add_file` reads text, Markdown, PDF, DOCX, CSV and TSV files. Each row of a table becomes `column: value; column: value`. Scanned PDFs have no text to read.
- `documents` lists what a scope holds. `end_document` removes a document from results but keeps its history; to destroy it, forget its passages or the scope.

## 2. Scopes

A scope is a separate space with its own encryption key. Choose scopes by asking two questions: *what must never appear together, and what will be forgotten together?*

| You are building | Use |
|---|---|
| An app with many users | One shared scope for knowledge, and one scope per user |
| A product for companies | One database folder per company, with scopes inside it |
| Test and production | A separate database folder for each |

`recall` reads one scope, or a list of up to 100 as one ranked list:

```python
db.recall(["company_docs", "user_123"], question, principals=["user_123"])
```

Each hit names its `scope`; memory ids are only unique within one. In a list, scopes that do not exist are skipped, because a new user has none yet.

Use stable ids such as `user_123`. Emails and display names change.

## 3. Recall

```python
hits = db.recall("user_123", "where does Ana work?", principals=["user_123"], k=5)
```

Three searches run and their rankings are merged:

| Search | Finds | Needs |
|---|---|---|
| Vector | The same meaning in different words | An embedder, or a `vector` on the memory and on the question |
| Keyword | The same words, names and codes | Nothing |
| Graph | Facts connected to the ones found | `entities` on memories, or links |

Each hit has a `score`, the `memory`, and `why`: its rank in each search and its path through the graph. Useful settings:

- `k`: how many results. Default 10.
- `hops`: how far to walk the graph. Default 1; 0 turns it off.
- `ef`: vector search effort. Higher is more accurate and slower. Default 64.
- `filter`: only memories with this metadata, such as `{"kind": "policy", "team": ["sales", "support"]}`. All names must match; for a list, any of its values will do.
- `all_words`: only memories that contain every word of the question. Good for codes and names.
- `alpha`: 1.0 counts only meaning, 0.0 only words. Default 0.5.
- `recency_bias`: 0.0 to 1.0. The part of the score given to age halves every 30 days, so with 0.4 a very old fact keeps 60% of its score. Default 0.

`db.prompt(question, hits)` writes the question and the results as one numbered prompt for your model.

### Search by meaning

Pass `embedder={"url": ..., "model": ..., "key": ...}` to `open`. ArionDB then asks that server for a vector for every memory and question that comes without one. Any server with an OpenAI-style `/embeddings` address works.

- Texts and questions are sent to the server. Use a local one if they must not leave the machine.
- If the server cannot be reached, the call fails with `model` and nothing is stored.
- Keep the same model for the life of a scope. Vectors from different models do not compare, and ArionDB notices only when their lengths differ.
- Memories stored before you set an embedder keep having no vector.

## 4. Relationships

```python
db.link("user_123", "Ana", "reports_to", "Bo", exclusive=True)
db.neighbors("user_123", "Ana", principals=["user_123"], hops=2)
```

`exclusive` ends the previous link of the same kind, because a person has one manager at a time. You state the links; A language model can also find them for you.

A link with a `source_memory` ends when that memory is replaced or ended.

## 5. Who is asking

Every read needs `principals`: the identities of the caller. A memory is returned only if one of them is among its readers. Without `principals`, the read is refused.

Take the identity from the signed-in session, never from the message or the model. ArionDB trusts what your application tells it.

## 6. Time

Each fact records when it was **true** and when the database **learned** it.

| You want | Use |
|---|---|
| To correct a fact | `remember(..., replaces=id)` |
| To say it stopped being true | `end(scope, id)` |
| What the agent knew on a date | `recall(..., as_of=time)` |
| What was true on a date | `recall(..., valid_at=time)` |
| Every version of a fact | `history(scope, id, ...)` |

Times are Unix milliseconds.

## 7. Forgetting

Correcting keeps history. Forgetting destroys it.

- `forget_scope(scope)` destroys the scope's key, so everything in it becomes unreadable at once.
- `forget_memory(scope, id)` does the same for one memory. It re-encrypts the rest of the scope, so it is slower.

Both return a receipt. Backups made earlier are not affected: read [Security](SECURITY.md) before you promise deletion to anyone.

## 8. Help from a language model

```python
db = ariondb.open("./shop.arion", "a long passphrase",
                  llm={"url": "http://localhost:11434/v1", "model": "your-model"})
```

Any server with an OpenAI-style `/chat/completions` address works. Three things then become possible:

| Use | What happens | Requests to the model |
|---|---|---|
| `remember_chat(scope, turns)` | Finds the facts in a conversation, with their entities and links. A fact that corrects a known one replaces it. | 1 |
| `add_document(..., extract=True)` | Finds the entities and links in each passage | 1 per passage |
| `recall(..., think=True)` | Rewords the question up to 3 ways, then puts the best results first | 2 |

```python
db.remember_chat("user_123", [("We moved to the annual plan.", "Noted.")], user_name="Ana")
```

- Models that think before they answer can take minutes. Add `"reasoning_effort": "none"` to `llm` to turn that off. Leave it out for models that do not know the setting.
- Models make mistakes. ArionDB checks that ids and names are valid, not that a fact is true. Everything learned can be seen, corrected and forgotten like any other memory.
- A conversation can only replace facts that its `readers` may see.
- Conversations, passages and results are sent to that server.
- `think` takes as long as the model does. Without it, no recall calls a language model.

## Common mistakes

| What you see | Why | What to do |
|---|---|---|
| `permission_required` | No `principals` were given | Pass the caller's identity |
| No results, but the memory exists | The caller is not among its readers | Add `readers` when storing it |
| `scope_not_found` for a new user | A scope is created by its first write | Treat it as "no memories yet", or recall a list of scopes |
| Fewer results than expected from a list | A scope name is misspelled, so it was skipped | Compare it with `scopes()` |
| Same meaning, different words, no match | There are no vectors | Set an `embedder`, or pass `vector` when storing and when asking |
| Old facts still returned | The new fact was added without `replaces` | Pass the old id in `replaces` |
| `locked` | Another process has the database open | Open it in one process; share it between threads |
