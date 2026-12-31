# ArionDB

Memory for AI agents, inside your own app: an embedded, encrypted database with time travel and provable forgetting. No server and no account.

```js
import { Db } from "ariondb";

const db = await Db.open("./memory.arion", "a long passphrase");
await db.remember("ana", { text: "Ana prefers window seats", entities: ["Ana"] });
for (const hit of await db.recall("ana", { text: "which seat?", principals: ["ana"] })) console.log(hit.memory.text);
await db.close();
```

Experimental: no outside security review and no production use yet. Guides, examples and limits are in the [repository](https://github.com/ishyverma/ariondb).
