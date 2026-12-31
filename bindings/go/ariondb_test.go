package ariondb

import (
	"encoding/json"
	"fmt"
	"os"
	"reflect"
	"strings"
	"sync"
	"testing"
	"time"
)

func fill(v any, names map[string]any) any {
	switch v := v.(type) {
	case string:
		if strings.HasPrefix(v, "$") {
			return names[v[1:]]
		}
	case []any:
		out := make([]any, len(v))
		for i, x := range v {
			out[i] = fill(x, names)
		}
		return out
	case map[string]any:
		out := map[string]any{}
		for k, x := range v {
			out[k] = fill(x, names)
		}
		return out
	}
	return v
}

func matches(want, got any) bool {
	switch w := want.(type) {
	case []any:
		g, ok := got.([]any)
		if !ok || len(w) != len(g) {
			return false
		}
		for i := range w {
			if !matches(w[i], g[i]) {
				return false
			}
		}
		return true
	case map[string]any:
		g, ok := got.(map[string]any)
		if !ok {
			return false
		}
		for k, v := range w {
			if x, ok := g[k]; !ok || !matches(v, x) {
				return false
			}
		}
		return true
	}
	return reflect.DeepEqual(want, got)
}

func open(t *testing.T, o *Options) *DB {
	t.Helper()
	db, err := Open(t.TempDir()+"/m", "pw", o)
	if err != nil {
		t.Fatal(err)
	}
	return db
}

func TestConformance(t *testing.T) {
	raw, err := os.ReadFile("../../conformance/cases.json")
	if err != nil {
		t.Fatal(err)
	}
	var cases []map[string]any
	if err := json.Unmarshal(raw, &cases); err != nil {
		t.Fatal(err)
	}
	db, names := open(t, nil), map[string]any{}
	for i, c := range cases {
		if ms, ok := c["sleep"].(float64); ok {
			time.Sleep(time.Duration(ms) * time.Millisecond)
			continue
		}
		if n, ok := c["now"].(string); ok {
			names[n] = time.Now().UnixMilli()
			continue
		}
		var got any
		err := db.Call(c["op"].(string), fill(c["args"], names), &got)
		want, _ := c["error"].(string)
		if Code(err) != want || (want == "" && err != nil) {
			t.Fatalf("case %d: error %v, want %q", i, err, want)
		}
		if e, ok := c["expect"]; ok && !matches(fill(e, names), got) {
			t.Fatalf("case %d: got %v", i, got)
		}
		if n, ok := c["save"].(string); ok {
			names[n] = got
		}
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := db.Stats(); Code(err) != "closed" {
		t.Fatal("expected closed, got", err)
	}
}

func TestMethods(t *testing.T) {
	db := open(t, &Options{Durability: "process", SkipReads: true})
	defer db.Close()
	check := func(err error) {
		t.Helper()
		if err != nil {
			t.Fatal(err)
		}
	}
	id, err := db.Remember("s", NewMemory{Text: "Ana likes tea", Vector: []float32{1, 0}, Entities: []string{"Ana"}})
	check(err)
	_, err = db.RememberMany("s", []NewMemory{{Text: "Bo"}, {Text: "Cy"}})
	check(err)
	_, err = db.Link("s", NewLink{From: "Ana", Relation: "knows", To: "Bo", SourceMemory: id})
	check(err)
	hits, err := db.Recall("s", Query{View: As("s"), Text: "tea", K: 1})
	check(err)
	if len(hits) != 1 || hits[0].Memory.ID != id {
		t.Fatal(hits)
	}
	if _, err := db.Recall("s", Query{Text: "tea"}); Code(err) != "permission_required" {
		t.Fatal(err)
	}
	n, err := db.Neighbors("s", "Ana", 1, As("s"))
	check(err)
	if len(n) != 1 || n[0].Entity != "Bo" {
		t.Fatal(n)
	}
	m, err := db.Get("s", id, As("s"))
	check(err)
	if m.Text != "Ana likes tea" {
		t.Fatal(m)
	}
	ids, err := db.AddDocument("docs", NewDocument{Name: "tea.md", Text: "# Tea\n\nHot.\n\n# Milk\n\nCold.", Readers: []string{"*"}})
	check(err)
	both, err := db.RecallAcross([]string{"s", "docs", "missing"}, Query{View: As("s"), Text: "tea", K: 2})
	check(err)
	if len(ids) != 2 || len(both) != 2 || both[0].Scope == both[1].Scope {
		t.Fatal(ids, both)
	}
	csv := t.TempDir() + "/prices.csv"
	check(os.WriteFile(csv, []byte("item,price\ntea,3\n"), 0o600))
	_, err = db.AddFile("docs", csv, NewDocument{Name: "prices", Readers: []string{"*"}, Metadata: map[string]string{"kind": "table"}})
	check(err)
	table, err := db.Recall("docs", Query{View: As("s"), Text: "tea", Filter: map[string][]string{"kind": {"table"}}, AllWords: true, RecencyBias: 0.2})
	check(err)
	p, err := db.Prompt("How much is tea?", table)
	check(err)
	docs, err := db.Documents("docs", As("s"))
	check(err)
	ended, err := db.EndDocument("docs", "prices")
	check(err)
	if !strings.Contains(p, "[1] (prices) item: tea; price: 3") || len(docs) != 2 || ended != 1 {
		t.Fatal(p, docs, ended)
	}
	if _, err := db.RememberChat("s", NewChat{Turns: []Turn{{User: "I like tea"}}}); Code(err) != "invalid" {
		t.Fatal(err)
	}
	_, err = db.ForgetScope("docs")
	check(err)
	check(db.End("s", id, nil))
	h, err := db.History("s", id, As("s"))
	check(err)
	if len(h) != 1 || h[0].ValidTo == nil {
		t.Fatal(h)
	}
	_, err = db.ForgetMemory("s", id)
	check(err)
	r, err := db.ForgetScope("s")
	check(err)
	if ok, err := db.VerifyReceipt(r, "s"); !ok || err != nil {
		t.Fatal(ok, err)
	}
	check(db.Compact())
	check(db.Checkpoint())
	v, err := db.Verify()
	check(err)
	a, err := db.Audit(1)
	check(err)
	s, err := db.Scopes()
	check(err)
	if v.RecordsChecked != 0 || a[0].Op != "forgotten" || len(s) != 0 {
		t.Fatal(v, a, s)
	}
}

func TestGoroutines(t *testing.T) {
	db := open(t, &Options{Durability: "process"})
	defer db.Close()
	var wg sync.WaitGroup
	for n := 0; n < 8; n++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for i := 0; i < 25; i++ {
				if _, err := db.Remember("s", NewMemory{Text: fmt.Sprint("note ", n, i)}); err != nil {
					t.Error(err)
				}
			}
		}()
	}
	wg.Wait()
	hits, err := db.Recall("s", Query{View: As("s"), Text: "note", K: 1000})
	if err != nil || len(hits) != 200 {
		t.Fatal(len(hits), err)
	}
}
