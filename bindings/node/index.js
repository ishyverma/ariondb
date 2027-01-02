import { createRequire } from "node:module";

const platform = `${process.platform}-${process.arch}`;
let Native;
try {
  ({ Native } = createRequire(import.meta.url)(`./ariondb.${platform}.node`));
} catch (cause) {
  throw new Error(`ariondb could not load its library for ${platform}: ${cause.message}`, { cause });
}

export class ArionError extends Error {
  constructor({ code, message }) {
    super(message);
    this.name = "ArionError";
    this.code = code;
  }
}

const unwrap = (r) => {
  if (r.error) throw new ArionError(r.error);
  return r.ok;
};
// undefined means "not given"; typed arrays become plain ones.
const clean = (o) =>
  Object.fromEntries(
    Object.entries(o)
      .filter(([, v]) => v !== undefined)
      .map(([k, v]) => [k, ArrayBuffer.isView(v) ? Array.from(v) : v]),
  );

export class Db {
  #native = new Native();

  static async open(path, passphrase, options = {}) {
    const db = new Db();
    unwrap(await db.#native.open(path, passphrase, clean(options)));
    return db;
  }
  async call(op, args = {}) {
    return unwrap(await this.#native.call(op, clean(args)));
  }
  remember(scope, memory) {
    return this.call("remember", { scope, ...(typeof memory === "string" ? { text: memory } : memory) });
  }
  rememberMany(scope, items) {
    return this.call("remember_many", { scope, items: items.map(clean) });
  }
  addDocument(scope, document) {
    return this.call("add_document", { scope, ...document });
  }
  addFile(scope, path, options) {
    return this.call("add_file", { scope, path, ...options });
  }
  documents(scope, view) {
    return this.call("documents", { scope, ...view });
  }
  endDocument(scope, name) {
    return this.call("end_document", { scope, name });
  }
  rememberChat(scope, chat) {
    return this.call("remember_chat", { scope, ...chat });
  }
  prompt(question, hits) {
    return this.call("prompt", { question, hits });
  }
  link(scope, link) {
    return this.call("link", { scope, ...link });
  }
  end(scope, id, at) {
    return this.call("end", { scope, id, at });
  }
  recall(scope, query) {
    return this.call("recall", { ...(Array.isArray(scope) ? { scopes: scope } : { scope }), ...query });
  }
  neighbors(scope, entity, options) {
    return this.call("neighbors", { scope, entity, ...options });
  }
  get(scope, id, view) {
    return this.call("get", { scope, id, ...view });
  }
  history(scope, id, view) {
    return this.call("history", { scope, id, ...view });
  }
  forgetScope(scope) {
    return this.call("forget_scope", { scope });
  }
  forgetMemory(scope, id) {
    return this.call("forget_memory", { scope, id });
  }
  verifyReceipt(receipt, scope) {
    return this.call("verify_receipt", { receipt, scope });
  }
  verify() {
    return this.call("verify");
  }
  audit(limit) {
    return this.call("audit", { limit });
  }
  scopes() {
    return this.call("scopes");
  }
  stats() {
    return this.call("stats");
  }
  compact() {
    return this.call("compact");
  }
  checkpoint() {
    return this.call("checkpoint");
  }
  async close() {
    unwrap(await this.#native.close());
  }
}
