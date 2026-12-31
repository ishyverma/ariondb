// The start of docs/QUICKSTART.md in TypeScript/JavaScript.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Db } from "../bindings/node/index.js";

const folder = mkdtempSync(join(tmpdir(), "arion-"));
const db = await Db.open(join(folder, "shop.arion"), "a long passphrase");

await db.addDocument("company_docs", {
  name: "refund-policy.md",
  text: "# Refund policy\n\nRefunds are available within 30 days. Annual plans are refunded pro rata.",
  entities: ["Refunds"],
  readers: ["*"],
});
await db.remember("user_123", {
  text: "Customer asked for a refund and was told to wait for the billing cycle to close.",
  entities: ["Refunds"],
});

const text = "Can this customer get a refund, and what have we told them?";
const hits = await db.recall(["company_docs", "user_123"], { text, principals: ["user_123"], k: 5 });
for (const hit of hits) console.log(`[${hit.scope}] ${hit.memory.text}`);

const receipt = await db.forgetScope("user_123");
console.log("Forgotten, receipt valid:", await db.verifyReceipt(receipt, "user_123"));
await db.close();
rmSync(folder, { recursive: true });
