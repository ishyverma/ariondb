import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { ArionError, Db } from "./index.js";

const cases = JSON.parse(readFileSync(new URL("../../conformance/cases.json", import.meta.url), "utf8"));
const fresh = () => join(mkdtempSync(join(tmpdir(), "arion-")), "m");

const fill = (v, names) => {
  if (typeof v === "string" && v.startsWith("$")) return names[v.slice(1)];
  if (Array.isArray(v)) return v.map((x) => fill(x, names));
  if (v && typeof v === "object") return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, fill(x, names)]));
  return v;
};
const matches = (want, got) => {
  if (Array.isArray(want)) return want.length === got.length && want.every((w, i) => matches(w, got[i]));
  if (want && typeof want === "object") return Object.entries(want).every(([k, v]) => matches(v, got[k]));
  return want === got;
};

test("conformance", async () => {
  const db = await Db.open(fresh(), "pw");
  const names = {};
  for (const [i, c] of cases.entries()) {
    if (c.sleep) await sleep(c.sleep);
    else if (c.now) names[c.now] = Date.now();
    else if (c.error) {
      await assert.rejects(db.call(c.op, fill(c.args, names)), (e) => e instanceof ArionError && e.code === c.error, `case ${i}`);
    } else {
      const got = await db.call(c.op, fill(c.args, names));
      if ("expect" in c) assert.ok(matches(fill(c.expect, names), got), `case ${i}: ${JSON.stringify(got)}`);
      if (c.save) names[c.save] = got;
    }
  }
  await db.close();
  await assert.rejects(db.stats(), { code: "closed" });
});

test("methods", async () => {
  const db = await Db.open(fresh(), "pw", { durability: "process" });
  const a = await db.remember("s", { text: "Ana likes tea", vector: new Float32Array([1, 0]), entities: ["Ana"], source: undefined });
  await db.remember("s", "plain string");
  assert.deepEqual(await db.rememberMany("s", [{ text: "Bo", vector: new Float64Array([0, 1]) }]), [3]);
  await db.link("s", { from: "Ana", relation: "knows", to: "Bo", source_memory: a });
  const view = { principals: ["s"] };
  assert.equal((await db.recall("s", { text: "tea", k: 1, ...view }))[0].memory.id, a);
  assert.equal((await db.neighbors("s", "Ana", view))[0].entity, "Bo");
  assert.equal((await db.get("s", a, view)).text, "Ana likes tea");
  assert.equal((await db.addDocument("docs", { name: "tea.md", text: "# Tea\n\nHot.\n\n# Milk\n\nCold.", readers: ["*"] })).length, 2);
  const both = await db.recall(["s", "docs", "missing"], { text: "tea", k: 2, ...view });
  assert.deepEqual(both.map((h) => h.scope).sort(), ["docs", "s"]);
  const csv = `${fresh()}.csv`;
  writeFileSync(csv, "item,price\ntea,3\n");
  await db.addFile("docs", csv, { name: "prices", readers: ["*"], metadata: { kind: "table" } });
  const hits = await db.recall("docs", { text: "tea", filter: { kind: ["table"] }, all_words: true, recency_bias: 0.2, ...view });
  assert.match(await db.prompt("How much is tea?", hits), /\[1\] \(prices\) item: tea; price: 3/);
  assert.deepEqual((await db.documents("docs", view)).map((d) => d.name), ["prices", "tea.md"]);
  assert.equal(await db.endDocument("docs", "prices"), 1);
  await assert.rejects(db.rememberChat("s", { turns: [{ user: "I like tea", assistant: "Noted" }] }), { code: "invalid" });
  await db.forgetScope("docs");
  await db.end("s", a);
  assert.equal((await db.history("s", a, view)).length, 1);
  assert.ok(await db.verifyReceipt(await db.forgetMemory("s", a), "s"));
  assert.ok(await db.verifyReceipt(await db.forgetScope("s"), "s"));
  assert.equal((await db.audit(1))[0].op, "forgotten");
  assert.deepEqual(await db.scopes(), []);
  await db.compact();
  await db.checkpoint();
  assert.equal((await db.verify()).records_checked, 0);
  await db.close();
});

test("concurrent calls", async () => {
  const db = await Db.open(fresh(), "pw", { durability: "process" });
  const ids = await Promise.all(Array.from({ length: 100 }, (_, i) => db.remember("s", `note ${i}`)));
  assert.equal(new Set(ids).size, 100);
  await db.close();
});
