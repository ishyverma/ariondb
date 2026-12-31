// Package ariondb is embedded memory for AI agents: graph, vector and keyword recall
// with time travel and provable forgetting.
//
// It links the Rust library statically. Build it first, from the repository root:
//
//	cargo build --release -p ariondb-ffi
package ariondb

/*
#cgo CFLAGS: -I${SRCDIR}/../../crates/ariondb-ffi/include
#cgo LDFLAGS: ${SRCDIR}/../../target/release/libariondb_ffi.a
#cgo linux LDFLAGS: -lm -ldl -lpthread
#include <stdlib.h>
#include "ariondb.h"
*/
import "C"

import (
	"encoding/json"
	"errors"
	"runtime"
	"strings"
	"unsafe"
)

// Error is returned for every database error. Code is the same in all languages.
type Error struct {
	Code    string `json:"code"`
	Message string `json:"message"`
}

func (e *Error) Error() string { return "ariondb: " + e.Message }

// Code returns the ArionDB error code inside err, or "".
func Code(err error) string {
	var e *Error
	if errors.As(err, &e) {
		return e.Code
	}
	return ""
}

// Options for Open. The zero value uses the defaults.
type Options struct {
	Durability string `json:"durability,omitempty"` // "full" (default) or "process"
	SkipReads  bool   `json:"-"`                    // do not record reads in the audit log
	MemtableMB int    `json:"memtable_mb,omitempty"`
	CacheMB    int    `json:"cache_mb,omitempty"`
	// Embedder makes a vector for every memory and question that comes without one.
	Embedder *ModelServer `json:"embedder,omitempty"`
	// LLM is a language model for RememberChat, Extract and Think.
	LLM *ModelServer `json:"llm,omitempty"`
}

// ModelServer is any server that speaks the OpenAI format. What the model works on is sent to it.
type ModelServer struct {
	URL   string `json:"url"` // without "/embeddings" or "/chat/completions", e.g. "http://localhost:11434/v1"
	Model string `json:"model"`
	Key   string `json:"key,omitempty"`
	// ReasoningEffort is for language models that think first: "none", "low", ... Leave empty for others.
	ReasoningEffort string `json:"reasoning_effort,omitempty"`
}

// NewMemory is a memory to store. Only Text is required. Times are Unix milliseconds.
type NewMemory struct {
	Text      string            `json:"text"`
	Vector    []float32         `json:"vector,omitempty"`
	Entities  []string          `json:"entities,omitempty"`
	Readers   []string          `json:"readers,omitempty"`
	Source    string            `json:"source,omitempty"`
	Metadata  map[string]string `json:"metadata,omitempty"`
	ValidFrom *int64            `json:"valid_from,omitempty"`
	ValidTo   *int64            `json:"valid_to,omitempty"`
	Replaces  uint64            `json:"replaces,omitempty"`
}

// NewDocument is text to split into passages. Adding the same Name again replaces the document.
type NewDocument struct {
	Name         string            `json:"name"` // ".md" files are split at headings
	Text         string            `json:"text"`
	Entities     []string          `json:"entities,omitempty"`
	Readers      []string          `json:"readers,omitempty"`
	Source       string            `json:"source,omitempty"`
	Metadata     map[string]string `json:"metadata,omitempty"`
	PassageChars int               `json:"passage_chars,omitempty"` // default 1000
	Extract      bool              `json:"extract,omitempty"`       // ask the language model for entities and links
}

type Turn struct {
	User      string `json:"user"`
	Assistant string `json:"assistant"`
}

// NewChat is a conversation to learn facts from.
type NewChat struct {
	Turns    []Turn            `json:"turns"`
	UserName string            `json:"user_name,omitempty"`
	Readers  []string          `json:"readers,omitempty"`
	Source   string            `json:"source,omitempty"`
	Metadata map[string]string `json:"metadata,omitempty"`
}

// Document is a document as it is now. Passages are memory ids, in order.
type Document struct {
	Name     string   `json:"name"`
	Passages []uint64 `json:"passages"`
}

// NewLink is a relationship From --Relation--> To.
type NewLink struct {
	From         string   `json:"from"`
	Relation     string   `json:"relation"`
	To           string   `json:"to"`
	SourceMemory uint64   `json:"source_memory,omitempty"`
	Readers      []string `json:"readers,omitempty"`
	ValidFrom    *int64   `json:"valid_from,omitempty"`
	ValidTo      *int64   `json:"valid_to,omitempty"`
	Exclusive    bool     `json:"exclusive,omitempty"`
}

// View says who is asking (required) and about which moment.
type View struct {
	Principals []string `json:"principals"`
	AsOf       *int64   `json:"as_of,omitempty"`
	ValidAt    *int64   `json:"valid_at,omitempty"`
}

// As is a View of the present for the given identities.
func As(principals ...string) View { return View{Principals: principals} }

// Query for Recall. Zero K, Hops and Ef use the defaults.
type Query struct {
	View
	Text   string    `json:"text,omitempty"`
	Vector []float32 `json:"vector,omitempty"`
	K      int       `json:"k,omitempty"`
	Hops   *int      `json:"hops,omitempty"` // nil means 1; point to 0 to turn graph search off
	Ef     int       `json:"ef,omitempty"`
	// Filter keeps only memories with this metadata. Any value of a list will do.
	Filter      map[string][]string `json:"filter,omitempty"`
	AllWords    bool                `json:"all_words,omitempty"`    // only memories with every word of Text
	Alpha       *float64            `json:"alpha,omitempty"`        // 1 counts only meaning, 0 only words; nil means 0.5
	RecencyBias float64             `json:"recency_bias,omitempty"` // 0 to 1: how much newer facts are favoured
	Think       bool                `json:"think,omitempty"`        // let the language model reword and reorder; slower
}

type Memory struct {
	ID         uint64            `json:"id"`
	Text       string            `json:"text"`
	Entities   []string          `json:"entities"`
	Readers    []string          `json:"readers"`
	Source     *string           `json:"source"`
	Metadata   map[string]string `json:"metadata"`
	RecordedAt int64             `json:"recorded_at"`
	ValidFrom  int64             `json:"valid_from"`
	ValidTo    *int64            `json:"valid_to"`
	Replaces   *uint64           `json:"replaces"`
	ReplacedBy *uint64           `json:"replaced_by"`
}

type Why struct {
	VectorRank  *int     `json:"vector_rank"`
	Similarity  *float32 `json:"similarity"`
	KeywordRank *int     `json:"keyword_rank"`
	BM25        *float32 `json:"bm25"`
	GraphRank   *int     `json:"graph_rank"`
	ModelRank   *int     `json:"model_rank"`
	Path        []string `json:"path"`
}

type Recalled struct {
	Scope  string  `json:"scope"` // memory ids are only unique within a scope
	Score  float32 `json:"score"`
	Why    Why     `json:"why"`
	Memory Memory  `json:"memory"`
}

type Neighbor struct {
	Entity string   `json:"entity"`
	Hops   int      `json:"hops"`
	Path   []string `json:"path"`
}

type Receipt struct {
	ScopeID     uint64 `json:"scope_id"`
	ForgottenAt int64  `json:"forgotten_at"`
	Commitment  string `json:"commitment"`
	Nonce       string `json:"nonce"`
	AuditIndex  uint64 `json:"audit_index"`
	AuditHash   string `json:"audit_hash"`
}

type AuditEntry struct {
	Index   uint64          `json:"index"`
	At      int64           `json:"at"`
	Op      string          `json:"op"`
	ScopeID uint64          `json:"scope_id"`
	Detail  json.RawMessage `json:"detail"`
	Hash    string          `json:"hash"`
}

type Stats struct {
	Scopes        int    `json:"scopes"`
	FilesPerLevel []int  `json:"files_per_level"`
	TableBytes    uint64 `json:"table_bytes"`
	AuditEntries  uint64 `json:"audit_entries"`
}

type Verified struct {
	AuditEntries   uint64 `json:"audit_entries"`
	RecordsChecked uint64 `json:"records_checked"`
}

// DB is an open database, safe for use by many goroutines.
type DB struct{ ptr *C.ArionDb }

func cstr(s string) (*C.char, error) {
	if strings.IndexByte(s, 0) >= 0 {
		return nil, &Error{"invalid", "strings must not contain a zero byte"}
	}
	return C.CString(s), nil
}

func answer(raw *C.char, out any) error {
	defer C.arion_free_string(raw)
	var r struct {
		OK    json.RawMessage `json:"ok"`
		Error *Error          `json:"error"`
	}
	if err := json.Unmarshal([]byte(C.GoString(raw)), &r); err != nil {
		return err
	}
	if r.Error != nil {
		return r.Error
	}
	if out == nil {
		return nil
	}
	return json.Unmarshal(r.OK, out)
}

// Open opens or creates a database folder. opts may be nil.
func Open(path, passphrase string, opts *Options) (*DB, error) {
	if opts == nil {
		opts = &Options{}
	}
	o, err := json.Marshal(struct {
		Options
		AuditReads bool `json:"audit_reads"`
	}{*opts, !opts.SkipReads})
	if err != nil {
		return nil, err
	}
	var c [3]*C.char
	for i, s := range []string{path, passphrase, string(o)} {
		if c[i], err = cstr(s); err != nil {
			return nil, err
		}
		defer C.free(unsafe.Pointer(c[i]))
	}
	var ptr *C.ArionDb
	if err := answer(C.arion_open(c[0], c[1], c[2], &ptr), nil); err != nil {
		return nil, err
	}
	db := &DB{ptr}
	runtime.SetFinalizer(db, func(d *DB) { C.arion_free(d.ptr) })
	return db, nil
}

// Close saves and releases the database. Later calls return the code "closed".
func (d *DB) Close() error {
	defer runtime.KeepAlive(d)
	return answer(C.arion_close(d.ptr), nil)
}

// Call runs any operation by name and decodes the result into out, which may be nil.
func (d *DB) Call(op string, args, out any) error {
	defer runtime.KeepAlive(d)
	a, err := json.Marshal(args)
	if err != nil {
		return err
	}
	cop, err := cstr(op)
	if err != nil {
		return err
	}
	defer C.free(unsafe.Pointer(cop))
	ca := C.CString(string(a)) // JSON escapes zero bytes
	defer C.free(unsafe.Pointer(ca))
	return answer(C.arion_call(d.ptr, cop, ca), out)
}

func call[T any](d *DB, op string, args any) (out T, err error) {
	err = d.Call(op, args, &out)
	return
}

type scoped struct {
	Scope string `json:"scope"`
}
type byID struct {
	Scope string `json:"scope"`
	ID    uint64 `json:"id"`
}

func (d *DB) Remember(scope string, m NewMemory) (uint64, error) {
	return call[uint64](d, "remember", struct {
		scoped
		NewMemory
	}{scoped{scope}, m})
}

// RememberMany stores all items as one atomic write.
func (d *DB) RememberMany(scope string, items []NewMemory) ([]uint64, error) {
	if items == nil {
		items = []NewMemory{}
	}
	return call[[]uint64](d, "remember_many", struct {
		scoped
		Items []NewMemory `json:"items"`
	}{scoped{scope}, items})
}

// AddDocument stores each passage as a memory and returns their ids.
func (d *DB) AddDocument(scope string, doc NewDocument) ([]uint64, error) {
	return call[[]uint64](d, "add_document", struct {
		scoped
		NewDocument
	}{scoped{scope}, doc})
}

// AddFile is AddDocument for a text, Markdown, PDF, DOCX, CSV or TSV file. doc.Text must
// be empty; doc.Name defaults to the path.
func (d *DB) AddFile(scope, path string, doc NewDocument) ([]uint64, error) {
	return call[[]uint64](d, "add_file", struct {
		scoped
		NewDocument
		Path string `json:"path"`
	}{scoped{scope}, doc, path})
}

func (d *DB) Documents(scope string, v View) ([]Document, error) {
	return call[[]Document](d, "documents", struct {
		scoped
		View
	}{scoped{scope}, v})
}

// EndDocument ends every passage and returns how many. The document stays in history.
func (d *DB) EndDocument(scope, name string) (int, error) {
	return call[int](d, "end_document", map[string]string{"scope": scope, "name": name})
}

// RememberChat lets the language model find the facts. Corrections replace old facts.
func (d *DB) RememberChat(scope string, chat NewChat) ([]uint64, error) {
	return call[[]uint64](d, "remember_chat", struct {
		scoped
		NewChat
	}{scoped{scope}, chat})
}

// Prompt writes the question and the results as one prompt for a language model.
func (d *DB) Prompt(question string, hits []Recalled) (string, error) {
	if hits == nil {
		hits = []Recalled{}
	}
	return call[string](d, "prompt", map[string]any{"question": question, "hits": hits})
}

func (d *DB) Link(scope string, l NewLink) (uint64, error) {
	return call[uint64](d, "link", struct {
		scoped
		NewLink
	}{scoped{scope}, l})
}

// End marks a memory or link as no longer true from at (nil: now).
func (d *DB) End(scope string, id uint64, at *int64) error {
	return d.Call("end", struct {
		byID
		At *int64 `json:"at"`
	}{byID{scope, id}, at}, nil)
}

func (d *DB) Recall(scope string, q Query) ([]Recalled, error) {
	return d.RecallAcross([]string{scope}, q)
}

// RecallAcross searches several scopes and returns one ranked list. Scopes that do not
// exist are skipped; it is an error only if none of them exists.
func (d *DB) RecallAcross(scopes []string, q Query) ([]Recalled, error) {
	if q.Principals == nil {
		q.Principals = []string{}
	}
	if scopes == nil {
		scopes = []string{}
	}
	return call[[]Recalled](d, "recall", struct {
		Scopes []string `json:"scopes"`
		Query
	}{scopes, q})
}

func (d *DB) Neighbors(scope, entity string, hops int, v View) ([]Neighbor, error) {
	return call[[]Neighbor](d, "neighbors", struct {
		scoped
		View
		Entity string `json:"entity"`
		Hops   int    `json:"hops"`
	}{scoped{scope}, v, entity, hops})
}

func (d *DB) Get(scope string, id uint64, v View) (Memory, error) {
	return call[Memory](d, "get", struct {
		byID
		View
	}{byID{scope, id}, v})
}

func (d *DB) History(scope string, id uint64, v View) ([]Memory, error) {
	return call[[]Memory](d, "history", struct {
		byID
		View
	}{byID{scope, id}, v})
}

func (d *DB) ForgetScope(scope string) (Receipt, error) {
	return call[Receipt](d, "forget_scope", scoped{scope})
}

func (d *DB) ForgetMemory(scope string, id uint64) (Receipt, error) {
	return call[Receipt](d, "forget_memory", byID{scope, id})
}

// VerifyReceipt also checks that the receipt is about scope, unless scope is "".
func (d *DB) VerifyReceipt(r Receipt, scope string) (bool, error) {
	args := map[string]any{"receipt": r}
	if scope != "" {
		args["scope"] = scope
	}
	return call[bool](d, "verify_receipt", args)
}

func (d *DB) Verify() (Verified, error) { return call[Verified](d, "verify", nil) }
func (d *DB) Stats() (Stats, error)     { return call[Stats](d, "stats", nil) }
func (d *DB) Scopes() ([]string, error) { return call[[]string](d, "scopes", nil) }
func (d *DB) Compact() error            { return d.Call("compact", nil, nil) }
func (d *DB) Checkpoint() error         { return d.Call("checkpoint", nil, nil) }
func (d *DB) Audit(limit int) ([]AuditEntry, error) {
	return call[[]AuditEntry](d, "audit", map[string]int{"limit": limit})
}
