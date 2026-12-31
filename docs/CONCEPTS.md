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

**Facts:** store one per `remember`. Short facts are found more precisely and can be corrected one at a time. ArionDB does not extract facts from conversations; ask your model to list them.

**Documents:** `add_document` splits text into passages of up to `passage_chars` characters (default 1000), at paragraphs and sentences where possible.

- Names ending in `.md` are also split at headings, and each passage starts with its headings, such as `Refunds > Annual plans`.
- Adding the same name again replaces the whole document in one step. The old version stays in history.
- Each passage has `document` and `part` in its metadata.
- PDF and Word files must be turned into text first.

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

### Search by meaning

Pass `embedder={"url": ..., "model": ..., "key": ...}` to `open`. ArionDB then asks that server for a vector for every memory and question that comes without one. Any server with an OpenAI-style `/embeddings` address works.

- Texts and questions are sent to the server. Use a local one if they must not leave the machine.
- If the server cannot be reached, the call fails with `embedding` and nothing is stored.
- Keep the same model for the life of a scope. Vectors from different models do not compare, and ArionDB notices only when their lengths differ.
- Memories stored before you set an embedder keep having no vector.

## 4. Relationships

```python
db.link("user_123", "Ana", "reports_to", "Bo", exclusive=True)
db.neighbors("user_123", "Ana", principals=["user_123"], hops=2)
```

`exclusive` ends the previous link of the same kind, because a person has one manager at a time. You state the links; ArionDB does not guess them from text.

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
