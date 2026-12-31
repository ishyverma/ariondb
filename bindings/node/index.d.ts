/** Unix time in milliseconds, as returned by Date.now(). */
export type Millis = number;
export type Vector = number[] | Float32Array | Float64Array;

export interface Options {
  /** "full" survives power loss (default); "process" survives a process crash and is faster. */
  durability?: "full" | "process";
  audit_reads?: boolean;
  memtable_mb?: number;
  cache_mb?: number;
  /** Makes a vector for every memory and question that comes without one. */
  embedder?: ModelServer;
  /** A language model for rememberChat, extract and think. */
  llm?: ModelServer;
}
/** Any server that speaks the OpenAI format. What the model works on is sent to it. */
export interface ModelServer {
  /** Address without "/embeddings" or "/chat/completions", e.g. "http://localhost:11434/v1". */
  url: string;
  model: string;
  key?: string;
  /** For language models that think first: "none", "low", ... Leave out for other models. */
  reasoning_effort?: string;
}
export interface NewDocument {
  /** Adding the same name again replaces the document. ".md" files are split at headings. */
  name: string;
  text: string;
  entities?: string[];
  readers?: string[];
  source?: string;
  metadata?: Record<string, string>;
  /** Longest passage, in characters. Default 1000. */
  passage_chars?: number;
  /** Ask the language model for the entities and relationships in each passage. */
  extract?: boolean;
}
export interface NewChat {
  turns: { user: string; assistant: string }[];
  user_name?: string;
  readers?: string[];
  source?: string;
  metadata?: Record<string, string>;
}
export interface Document {
  name: string;
  /** Memory ids of its passages, in order. */
  passages: number[];
}
export interface NewMemory {
  text: string;
  vector?: Vector;
  entities?: string[];
  /** Who may see it. Default: only the scope's own name. "*" means everyone. */
  readers?: string[];
  source?: string;
  metadata?: Record<string, string>;
  valid_from?: Millis;
  valid_to?: Millis;
  /** Id of the memory this one corrects. */
  replaces?: number;
}
export interface NewLink {
  from: string;
  relation: string;
  to: string;
  source_memory?: number;
  readers?: string[];
  valid_from?: Millis;
  valid_to?: Millis;
  exclusive?: boolean;
}
export interface View {
  /** Who is asking. Required. */
  principals: string[];
  /** What was known at this moment. */
  as_of?: Millis;
  /** What was true at this moment. */
  valid_at?: Millis;
}
export interface Query extends View {
  text?: string;
  vector?: Vector;
  k?: number;
  hops?: number;
  ef?: number;
  /** Only memories with this metadata. A list allows any of its values. */
  filter?: Record<string, string | string[]>;
  /** Only memories that contain every word of `text`. */
  all_words?: boolean;
  /** 1 counts only meaning, 0 only words. Default 0.5. */
  alpha?: number;
  /** 0 to 1: how much newer facts are favoured. Default 0. */
  recency_bias?: number;
  /** Let the language model reword the question and order the results. Slower. */
  think?: boolean;
}
export interface Memory {
  id: number;
  text: string;
  entities: string[];
  readers: string[];
  source: string | null;
  metadata: Record<string, string>;
  recorded_at: Millis;
  valid_from: Millis;
  valid_to: Millis | null;
  replaces: number | null;
  replaced_by: number | null;
}
export interface Recalled {
  /** Where it was found. Memory ids are only unique within a scope. */
  scope: string;
  score: number;
  why: {
    vector_rank: number | null;
    similarity: number | null;
    keyword_rank: number | null;
    bm25: number | null;
    graph_rank: number | null;
    /** Place given by the language model, when `think` was on. */
    model_rank: number | null;
    path: string[];
  };
  memory: Memory;
}
export interface Neighbor {
  entity: string;
  hops: number;
  path: string[];
}
export interface Receipt {
  scope_id: number;
  forgotten_at: Millis;
  commitment: string;
  nonce: string;
  audit_index: number;
  audit_hash: string;
}
export interface AuditEntry {
  index: number;
  at: Millis;
  op: string;
  scope_id: number;
  detail: unknown;
  hash: string;
}
export type ErrorCode =
  | "io" | "corruption" | "wrong_key" | "locked" | "closed" | "scope_not_found"
  | "not_found" | "permission_required" | "invalid" | "poisoned" | "model";

export class ArionError extends Error {
  code: ErrorCode;
}

export class Db {
  private constructor();
  static open(path: string, passphrase: string, options?: Options): Promise<Db>;
  /** Runs any operation by name. */
  call(op: string, args?: Record<string, unknown>): Promise<unknown>;
  remember(scope: string, memory: string | NewMemory): Promise<number>;
  rememberMany(scope: string, items: NewMemory[]): Promise<number[]>;
  addDocument(scope: string, document: NewDocument): Promise<number[]>;
  /** Text, Markdown, PDF, DOCX, CSV or TSV. The name defaults to the path. */
  addFile(scope: string, path: string, options?: Partial<Omit<NewDocument, "text">>): Promise<number[]>;
  documents(scope: string, view: View): Promise<Document[]>;
  /** Ends every passage. The document stays in history. Returns how many ended. */
  endDocument(scope: string, name: string): Promise<number>;
  /** Lets the language model find the facts. Corrections replace old facts. */
  rememberChat(scope: string, chat: NewChat): Promise<number[]>;
  /** Writes the question and the results as one prompt for a language model. */
  prompt(question: string, hits: Recalled[]): Promise<string>;
  link(scope: string, link: NewLink): Promise<number>;
  end(scope: string, id: number, at?: Millis): Promise<null>;
  /** Searches one scope, or several together. In a list, scopes that do not exist are skipped. */
  recall(scope: string | string[], query: Query): Promise<Recalled[]>;
  neighbors(scope: string, entity: string, options: View & { hops?: number; limit?: number }): Promise<Neighbor[]>;
  get(scope: string, id: number, view: View): Promise<Memory>;
  history(scope: string, id: number, view: View): Promise<Memory[]>;
  forgetScope(scope: string): Promise<Receipt>;
  forgetMemory(scope: string, id: number): Promise<Receipt>;
  verifyReceipt(receipt: Receipt, scope?: string): Promise<boolean>;
  verify(): Promise<{ audit_entries: number; records_checked: number }>;
  audit(limit?: number): Promise<AuditEntry[]>;
  scopes(): Promise<string[]>;
  stats(): Promise<{ scopes: number; files_per_level: number[]; table_bytes: number; audit_entries: number }>;
  compact(): Promise<null>;
  checkpoint(): Promise<null>;
  close(): Promise<void>;
}
