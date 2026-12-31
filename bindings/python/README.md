# ArionDB

Memory for AI agents, inside your own app: an embedded, encrypted database with time travel and provable forgetting. No server and no account.

```python
import ariondb

with ariondb.open("./memory.arion", "a long passphrase") as db:
    db.remember("ana", "Ana prefers window seats", entities=["Ana"])
    for hit in db.recall("ana", "which seat?", principals=["ana"]):
        print(hit["memory"]["text"])
```

Experimental: no outside security review and no production use yet. Guides, examples and limits are in the [repository](https://github.com/ishyverma/ariondb).
