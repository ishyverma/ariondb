# Limits

What ArionDB cannot do, or does slowly.

- One process opens a database at a time. Threads are fine.
- A scope's index, including its vectors, stays in RAM once used.
- Scanned PDFs have no text to read. Tables are searched as text: there is no SQL and no sums.
- Extraction and `think` are as good as the model you choose. They were tried with one small local model (`qwen3.5:2b`), which was often right but not always: in six runs over one sentence it named the entities every time and found the relationships in only three. [LongMemEval](../benchmarks/README.md) measures how well search finds the right chat. Nothing yet measures the quality of answers.
- Without an embedding server or your own vectors, search matches words and relationships, not meaning.
- `forget_memory` re-encrypts its whole scope, so it is slow for very large ones.
- The keyring is rewritten when a scope is created. Fine for thousands of scopes, not for millions.
- The audit log is read in full on open and never trimmed. Set `audit_reads=False` if you read a lot.
- Links are inserted one at a time. Keyword search knows English plurals only and does not split Chinese or Japanese into words.
- CI tests the Rust core on macOS, Linux and Windows, and the bindings on macOS and Linux. The bindings are untested on Windows.
