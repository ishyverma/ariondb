import assert from "node:assert/strict";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Db } from "ariondb";

const db = await Db.open(join(mkdtempSync(join(tmpdir(), "arion-")), "m.arion"), "a long passphrase");
await db.remember("ana", { text: "Ana prefers window seats", entities: ["Ana"] });
const hits = await db.recall("ana", { text: "which seat?", principals: ["ana"] });
assert.equal(hits[0].memory.text, "Ana prefers window seats");
await db.close();
console.log("node: ok");
