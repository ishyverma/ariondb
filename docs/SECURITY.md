# What is protected, and what is not

No outside expert has reviewed this code.

## Protected

| Against | How |
|---|---|
| Someone who copies the database folder | Content, entity names, scope names and vectors are encrypted. They need the passphrase. |
| Changed or swapped records | Authenticated encryption; the read fails. |
| An edited or shortened audit log | Keyed hash chain. The latest entry is also saved in the encrypted keyring at each checkpoint and each forget. |
| One user's agent reading another's memory | Separate scopes, and readers on every memory. No identity, no answer. |

## What "provable forgetting" means

A valid receipt shows that this database destroyed the key, and when. After that, the database and its files cannot reveal the data, even to someone with the passphrase.

It **cannot** prove that nobody made a copy earlier. In particular:

- **A backup of the `KEYS` file from before the forgetting still holds the key.** Anyone with it, the passphrase and the old data can read everything. Expire backups of `KEYS`.
- An SSD may keep old blocks of the `KEYS` file for a while. They are still encrypted with the passphrase. Use full-disk encryption as well.
- Text that already went to a model, a log or a screen is outside the database.
- Freed memory is not wiped, except for keys. A dump of the running process may contain recent text.

## Not protected

- **Model servers see your text.** An `embedder` gets every memory and question that has no vector. An `llm` gets conversations, passages and results when you use `remember_chat`, `extract` or `think`. Forgetting cannot reach copies they keep. Use a local server or one you trust, and `https` across a network.
- **A conversation or document can try to mislead the model** that extracts from it. The harm is limited: it can add false facts, and replace facts that the same readers can see, but not reach other scopes. History keeps what was replaced.
- **Files are parsed inside your process.** A damaged PDF or Word file gives an error, but one built to attack a parser is a risk. Take care with files from strangers.
- **Your application is trusted.** It tells ArionDB who is asking; ArionDB does not check passwords. Writing, ending and forgetting are not restricted by readers.
- **Sizes and counts are visible**: how many records each numbered scope has, how big they are, and audit times and operation names.
- **Keyword scores use statistics from the whole scope**, including memories the caller cannot see. Put users who must not learn even that in separate scopes.
- **Replacing the whole folder with an older copy is not detected.** Keep the latest audit hash somewhere else if that matters.
- A lost passphrase cannot be recovered.
