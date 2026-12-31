use ariondb::*;
use std::path::Path;
use std::time::Duration;

fn fast() -> Options {
    Options { durability: Durability::Process, ..Default::default() }
}
fn open(p: &Path) -> Db {
    Db::open_with(p, "pw", fast()).unwrap()
}
fn texts(r: &[Recalled]) -> Vec<&str> {
    r.iter().map(|r| r.memory.text.as_str()).collect()
}
fn tick() {
    std::thread::sleep(Duration::from_millis(4));
}
fn code<T: std::fmt::Debug>(r: Result<T>) -> &'static str {
    r.unwrap_err().code()
}
/// All bytes of all files in the database folder.
fn raw(p: &Path) -> Vec<u8> {
    std::fs::read_dir(p).unwrap().flatten().flat_map(|f| std::fs::read(f.path()).unwrap()).collect()
}
fn holds(p: &Path, needle: &str) -> bool {
    raw(p).windows(needle.len()).any(|w| w == needle.as_bytes())
}

#[test]
fn time_travel() {
    let d = tempfile::tempdir().unwrap();
    let db = open(d.path());
    let a = db.remember("s", NewMemory::new("Ana works at Acme")).unwrap();
    tick();
    let before = db.audit(1).unwrap()[0].at + 1;
    tick();
    let b = db.remember("s", NewMemory::new("Ana works at Globex").replaces(a)).unwrap();
    let ask = |db: &Db, t: Option<i64>| {
        let r = db.recall("s", Query { as_of: t, ..Query::new("Ana works", "s") }).unwrap();
        r.iter().map(|r| r.memory.text.clone()).collect::<Vec<_>>()
    };
    let check = |db: &Db| {
        assert_eq!(ask(db, None), ["Ana works at Globex"]);
        assert_eq!(ask(db, Some(before)), ["Ana works at Acme"]);
        assert!(ask(db, Some(1)).is_empty());
        let h = db.history("s", b, View::of("s")).unwrap();
        assert_eq!(h.iter().map(|m| m.id).collect::<Vec<_>>(), [a, b]);
        assert_eq!((h[0].replaced_by, h[0].valid_to), (Some(b), Some(h[1].valid_from)));
        // At the earlier moment nobody knew that the fact would end.
        let old = db.get("s", a, View::of("s").as_of(before)).unwrap();
        assert_eq!((old.replaced_by, old.valid_to), (None, None));
    };
    check(&db);
    drop(db);
    check(&open(d.path()));
}

#[test]
fn world_time_and_knowledge_time_are_separate() {
    let d = tempfile::tempdir().unwrap();
    let db = open(d.path());
    // Recorded today, true only between 1000 and 2000.
    db.remember("s", NewMemory { valid_from: Some(1000), valid_to: Some(2000), ..NewMemory::new("old address") }).unwrap();
    let ask = |v, a| db.recall("s", Query { valid_at: v, as_of: a, ..Query::new("address", "s") }).unwrap().len();
    assert_eq!(ask(None, None), 0);
    assert_eq!((ask(Some(999), None), ask(Some(1000), None), ask(Some(1999), None), ask(Some(2000), None)), (0, 1, 1, 0));
    assert_eq!(ask(Some(1500), Some(1500)), 0, "in the year 1970 we did not know this yet");
}

#[test]
fn permissions_fail_closed_everywhere() {
    let d = tempfile::tempdir().unwrap();
    let db = open(d.path());
    let secret = db
        .remember("team", NewMemory::new("salary of Ana is secret").about(&["Ana", "Payroll"]).readers(&["hr"]).vector(vec![1.0, 0.0]))
        .unwrap();
    db.remember("team", NewMemory::new("Ana likes tea").about(&["Ana"]).readers(&["*"]).vector(vec![0.9, 0.1])).unwrap();
    db.link("team", NewLink { from: "Ana".into(), relation: "paid_by".into(), to: "Payroll".into(), source_memory: Some(secret), ..Default::default() })
        .unwrap();
    let q = |who: &str| Query { vector: Some(vec![1.0, 0.0]), hops: 3, ..Query::new("Ana salary Payroll secret", who) };
    let bob = db.recall("team", q("bob")).unwrap();
    assert_eq!(texts(&bob), ["Ana likes tea"]);
    assert!(!format!("{bob:?}").contains("Payroll"), "paths must not reveal hidden links");
    assert_eq!(db.recall("team", q("hr")).unwrap().len(), 2);
    assert_eq!(code(db.recall("team", Query { principals: vec![], ..q("x") })), "permission_required");
    assert_eq!(code(db.recall("team", q("*"))), "invalid");
    assert_eq!(code(db.get("team", secret, View::of("bob"))), "not_found");
    assert_eq!(code(db.get("team", 999, View::of("bob"))), "not_found");
    assert_eq!(code(db.history("team", secret, View::of("bob"))), "not_found");
    assert_eq!(code(db.neighbors("team", "Ana", 2, 10, View::default())), "permission_required");
    assert!(db.neighbors("team", "Ana", 2, 10, View::of("bob")).unwrap().is_empty());
    // The link inherited the readers of the memory that proves it.
    assert_eq!(db.neighbors("team", "Ana", 2, 10, View::of("hr")).unwrap()[0].path, ["Ana", "paid_by", "Payroll"]);
    // A corrected secret stays secret.
    let v2 = db.remember("team", NewMemory::new("salary corrected").replaces(secret)).unwrap();
    assert_eq!(code(db.get("team", v2, View::of("team"))), "not_found");
    // Default readers: only the scope itself. Other scopes are invisible.
    db.remember("team", NewMemory::new("salary default")).unwrap();
    assert!(!texts(&db.recall("team", q("bob")).unwrap()).contains(&"salary default"));
    assert_eq!(code(db.recall("other", q("team"))), "scope_not_found");
}

#[test]
fn graph_finds_what_words_cannot() {
    let d = tempfile::tempdir().unwrap();
    let db = open(d.path());
    let link = |f: &str, r: &str, t: &str, x| {
        db.link("s", NewLink { from: f.into(), relation: r.into(), to: t.into(), exclusive: x, ..Default::default() }).unwrap()
    };
    db.remember("s", NewMemory::new("The invoice went out late").about(&["Globex"])).unwrap();
    db.remember("s", NewMemory::new("Lunch was good")).unwrap();
    link("Ana", "manages", "Globex", false);
    let r = db.recall("s", Query::new("what is new with ana?", "s")).unwrap();
    assert_eq!(texts(&r), ["The invoice went out late"]);
    assert_eq!(r[0].why.path, ["Ana", "manages", "Globex"]);
    assert!(db.recall("s", Query { hops: 0, ..Query::new("ana", "s") }).unwrap().is_empty());
    // Exclusive links replace the current one but keep history.
    link("Acme", "led_by", "Ana", true);
    tick();
    let t = db.audit(1).unwrap()[0].at + 1;
    tick();
    link("Acme", "led_by", "Bo", true);
    let who = |v: View| db.neighbors("s", "acme", 1, 9, v).unwrap().into_iter().map(|n| n.entity).collect::<Vec<_>>();
    assert_eq!(who(View::of("s")), ["Bo"]);
    assert_eq!(who(View::of("s").as_of(t)), ["Ana"]);
}

#[test]
fn forgetting_a_scope() {
    let d = tempfile::tempdir().unwrap();
    let db = open(d.path());
    for s in ["ana", "bo"] {
        db.remember(s, NewMemory::new(format!("{s} UNIQUEPLAINTEXT")).about(&["SECRETENTITY"]).readers(&["secret@reader"])).unwrap();
    }
    let keys_before = std::fs::read(d.path().join("KEYS")).unwrap();
    let r = db.forget_scope("ana").unwrap();
    assert_eq!(code(db.recall("ana", Query::new("ana", "secret@reader"))), "scope_not_found");
    assert_eq!(code(db.forget_scope("ana")), "scope_not_found");
    assert!(db.verify_receipt(&r, Some("ana")).unwrap());
    assert!(!db.verify_receipt(&r, Some("bo")).unwrap());
    assert!(!db.verify_receipt(&Receipt { audit_index: 1, ..r.clone() }, None).unwrap());
    assert_eq!(db.recall("bo", Query::new("bo", "secret@reader")).unwrap().len(), 1);
    // The same name starts from nothing, with a new key.
    db.remember("ana", NewMemory::new("fresh start")).unwrap();
    assert_eq!(db.recall("ana", Query::new("UNIQUEPLAINTEXT ana", "secret@reader")).unwrap().len(), 0);
    assert!(db.verify_receipt(&r, Some("ana")).unwrap());
    db.remember("unique-scope-name", NewMemory::new("x")).unwrap();
    let size = db.stats().table_bytes;
    db.compact().unwrap();
    assert!(db.stats().table_bytes > size, "first flush");
    drop(db);
    for word in ["UNIQUEPLAINTEXT", "SECRETENTITY", "secret@reader", "unique-scope-name"] {
        assert!(!holds(d.path(), word), "{word} found in a file");
    }
    assert_ne!(keys_before, std::fs::read(d.path().join("KEYS")).unwrap());
    let db = open(d.path());
    assert!(db.verify_receipt(&r, Some("ana")).unwrap());
    db.verify().unwrap();
}

#[test]
fn forgetting_one_memory() {
    let d = tempfile::tempdir().unwrap();
    let db = open(d.path());
    let keep = db.remember("s", NewMemory::new("keep this").about(&["Acme"]).vector(vec![1.0, 0.0])).unwrap();
    let gone = db.remember("s", NewMemory::new("remove this").about(&["Hidden"]).vector(vec![0.0, 1.0])).unwrap();
    let l = |src| NewLink { from: "Acme".into(), relation: "r".into(), to: "Hidden".into(), source_memory: src, ..Default::default() };
    db.link("s", l(Some(gone))).unwrap();
    let last = db.remember("s", NewMemory::new("last this")).unwrap();
    let r = db.forget_memory("s", gone).unwrap();
    db.forget_memory("s", last).unwrap();
    let check = |db: &Db| {
        let hits = db.recall("s", Query { vector: Some(vec![0.0, 1.0]), ..Query::new("this", "s") }).unwrap();
        assert_eq!(texts(&hits), ["keep this"]);
        assert!(db.neighbors("s", "Acme", 2, 9, View::of("s")).unwrap().is_empty());
        assert_eq!(code(db.get("s", gone, View::of("s"))), "not_found");
        assert!(db.get("s", keep, View::of("s")).is_ok());
        assert!(db.verify_receipt(&r, Some("s")).unwrap());
    };
    check(&db);
    db.compact().unwrap();
    drop(db);
    let db = open(d.path());
    check(&db);
    assert!(db.remember("s", NewMemory::new("new")).unwrap() > last, "ids are never reused");
    db.verify().unwrap();
}

#[test]
fn audit_log_shows_tampering() {
    let make = || {
        let d = tempfile::tempdir().unwrap();
        let db = open(d.path());
        for _ in 0..3 {
            db.remember("s", NewMemory::new("x")).unwrap();
        }
        drop(db);
        let lines: Vec<String> = std::fs::read_to_string(d.path().join("AUDIT")).unwrap().lines().map(String::from).collect();
        (d, lines)
    };
    let edits: [fn(&mut Vec<String>); 4] = [
        |l| l[1] = l[1].replace("\"count\":1", "\"count\":2"),
        |l| l.swap(1, 2),
        |l| drop(l.remove(1)),
        |l| drop(l.pop()),
    ];
    for (i, edit) in edits.iter().enumerate() {
        let (d, mut l) = make();
        edit(&mut l);
        std::fs::write(d.path().join("AUDIT"), l.join("\n") + "\n").unwrap();
        assert!(matches!(Db::open(d.path(), "pw"), Err(Error::Corruption(_))), "edit {i} unnoticed");
    }
}

#[test]
fn bad_input_and_locking() {
    let d = tempfile::tempdir().unwrap();
    let db = open(d.path());
    assert!(matches!(Db::open(d.path(), "pw"), Err(Error::Locked)));
    let v = |v: Vec<f32>| db.remember("s", NewMemory::new("t").vector(v));
    assert_eq!(code(v(vec![0.0, 0.0])), "invalid");
    assert_eq!(code(v(vec![f32::NAN, 1.0])), "invalid");
    assert!(db.scopes().is_empty(), "rejected input must not create a scope");
    v(vec![1.0, 2.0]).unwrap();
    assert_eq!(code(v(vec![1.0])), "invalid");
    assert_eq!(code(db.recall("s", Query { vector: Some(vec![1.0]), ..Query::new("", "s") })), "invalid");
    assert_eq!(code(db.remember("s", NewMemory::new("  "))), "invalid");
    assert_eq!(code(db.remember("s", NewMemory::new("t").replaces(77))), "not_found");
    // One bad item rejects the whole batch.
    assert!(db.remember_many("s", vec![NewMemory::new("good"), NewMemory::new("t").replaces(77)]).is_err());
    assert!(db.recall("s", Query::new("good", "s")).unwrap().is_empty());
    drop(db);
    assert!(matches!(Db::open(d.path(), "wrong"), Err(Error::WrongKey)));
}

#[test]
fn large_scope_survives_reopen_with_its_vector_graph() {
    let d = tempfile::tempdir().unwrap();
    let mut s = 1u64;
    let mut rnd = || {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (s >> 40) as f32 / (1 << 24) as f32 - 0.5
    };
    let vs: Vec<Vec<f32>> = (0..3000).map(|_| (0..16).map(|_| rnd()).collect()).collect();
    let db = open(d.path());
    for part in vs.chunks(500) {
        db.remember_many("s", part.iter().map(|v| NewMemory::new("m").vector(v.clone())).collect()).unwrap();
    }
    let ask = |db: &Db| {
        let q = |i: usize| Query { vector: Some(vs[i].clone()), k: 1, ..Query::new("", "s") };
        (0..200).filter(|i| db.recall("s", q(i * 7)).unwrap()[0].memory.id == (i * 7 + 1) as u64).count()
    };
    assert!(ask(&db) >= 198);
    drop(db);
    let db = open(d.path());
    assert!(ask(&db) >= 198);
    db.verify().unwrap();
}

/// While one thread forgets the scope, readers must get the data or an error, and
/// nothing at all once forget_scope has returned.
#[test]
fn nothing_leaks_after_forget_returns() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let d = tempfile::tempdir().unwrap();
    let db = open(d.path());
    for _ in 0..30 {
        db.remember_many("s", (0..20).map(|i| NewMemory::new(format!("fact {i}"))).collect()).unwrap();
        let gone = AtomicBool::new(false);
        std::thread::scope(|t| {
            for _ in 0..4 {
                t.spawn(|| loop {
                    let was_gone = gone.load(SeqCst);
                    match db.recall("s", Query::new("fact", "s")) {
                        Ok(_) => assert!(!was_gone, "read succeeded after forgetting"),
                        Err(e) => {
                            assert_eq!(e.code(), "scope_not_found");
                            break;
                        }
                    }
                });
            }
            db.forget_scope("s").unwrap();
            gone.store(true, SeqCst);
        });
    }
}

#[test]
fn recall_across_scopes_ranks_by_relevance_and_keeps_permissions() {
    let d = tempfile::tempdir().unwrap();
    let db = open(d.path());
    let v = |a: f32, b: f32| vec![a, b];
    db.remember("weak", NewMemory::new("one").readers(&["*"]).vector(v(0.1, 1.0))).unwrap();
    db.remember("weak", NewMemory::new("two").readers(&["*"]).vector(v(0.0, 1.0))).unwrap();
    db.remember("good", NewMemory::new("three").readers(&["ana"]).vector(v(1.0, 0.0))).unwrap();
    db.remember("good", NewMemory::new("four").readers(&["*"]).vector(v(1.0, 0.2))).unwrap();
    let q = |who: &str| Query { vector: Some(v(1.0, 0.0)), k: 3, ..Query::new("", who) };
    // "one" is the best of its scope, but both facts of the other scope are closer.
    let r = db.recall_across(&["weak", "good", "weak", "none"], q("ana")).unwrap();
    assert_eq!(texts(&r), ["three", "four", "one"]);
    assert_eq!(r.iter().map(|r| r.why.vector_rank.unwrap()).collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!((r[0].scope.as_str(), r[2].scope.as_str()), ("good", "weak"));
    assert_eq!(texts(&db.recall_across(&["weak", "good"], q("bob")).unwrap()), ["four", "one", "two"]);
    assert_eq!(code(db.recall_across(&["good", "weak"], Query { principals: vec![], ..q("x") })), "permission_required");
    db.remember("long", NewMemory::new("x").vector(vec![1.0; 3])).unwrap();
    assert_eq!(code(db.recall_across(&["good", "long"], q("ana"))), "invalid");
}

/// Opposite orders, writers and forgetting at once: no deadlock, and no late results.
#[test]
fn recall_across_scopes_under_load() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let d = tempfile::tempdir().unwrap();
    let db = open(d.path());
    for _ in 0..15 {
        for s in ["a", "b"] {
            db.remember(s, NewMemory::new("fact").readers(&["*"])).unwrap();
        }
        let gone = AtomicBool::new(false);
        std::thread::scope(|t| {
            for order in [["a", "b"], ["b", "a"], ["a", "b"], ["b", "a"]] {
                let (db, gone) = (&db, &gone);
                t.spawn(move || {
                    for _ in 0..60 {
                        let was_gone = gone.load(SeqCst);
                        let r = db.recall_across(&order, Query::new("fact", "me")).unwrap();
                        assert!(!was_gone || r.iter().all(|r| r.scope == "b"), "read succeeded after forgetting");
                    }
                });
            }
            t.spawn(|| {
                for _ in 0..40 {
                    db.remember("b", NewMemory::new("fact").readers(&["*"])).unwrap();
                }
            });
            db.forget_scope("a").unwrap();
            gone.store(true, SeqCst);
        });
    }
}

#[test]
fn documents_are_replaced_as_a_whole() {
    let d = tempfile::tempdir().unwrap();
    let doc = |text: &str| NewDocument { name: "faq.md".into(), text: text.into(), readers: vec!["*".into()], ..Default::default() };
    let ask = |db: &Db, t| {
        let r = db.recall("s", Query { as_of: t, ..Query::new("answer", "me") }).unwrap();
        let mut r: Vec<_> = r.into_iter().map(|r| r.memory.text).collect();
        r.sort();
        r
    };
    let db = open(d.path());
    // Same source, but not a passage: it must survive.
    db.remember("s", NewMemory { source: Some("faq.md".into()), ..NewMemory::new("answer by hand").readers(&["*"]) }).unwrap();
    db.add_document("s", doc("# A\n\nanswer one\n\n# B\n\nanswer two")).unwrap();
    tick();
    let before = db.audit(1).unwrap()[0].at + 1;
    tick();
    drop(db);
    let db = open(d.path()); // the passages must be known after a reopen too
    db.add_document("s", doc("# A\n\nanswer three")).unwrap();
    assert_eq!(ask(&db, None), ["A\n\nanswer three", "answer by hand"]);
    assert_eq!(ask(&db, Some(before)), ["A\n\nanswer one", "B\n\nanswer two", "answer by hand"]);
    let marked = NewDocument { metadata: [("part".to_string(), "9".to_string())].into(), ..doc("x") };
    assert_eq!(code(db.add_document("s", marked)), "invalid");
}

/// A tiny embedding server: money words point one way, everything else the other.
fn embedding_server() -> (String, std::sync::mpsc::Receiver<serde_json::Value>) {
    use std::io::{BufRead, BufReader, Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1/", l.local_addr().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for c in l.incoming() {
            let mut c = BufReader::new(c.unwrap());
            let (mut len, mut auth, mut line) = (0, false, String::new());
            while c.read_line(&mut line).unwrap() > 2 {
                let h = line.to_lowercase();
                len = h.strip_prefix("content-length:").map_or(len, |v| v.trim().parse().unwrap());
                auth |= h.trim() == "authorization: bearer sesame";
                line.clear();
            }
            let mut body = vec![0; len];
            c.read_exact(&mut body).unwrap();
            let req: serde_json::Value = serde_json::from_slice(&body).unwrap();
            let vectors = req["input"].as_array().unwrap().iter().enumerate().map(|(i, t)| {
                let money = ["refund", "money"].iter().any(|w| t.as_str().unwrap().contains(w));
                serde_json::json!({"index": i, "embedding": if money { [1.0, 0.1] } else { [0.1, 1.0] }})
            });
            // Reversed on purpose: the index decides the order, not the position.
            let (status, out) = match req["model"].as_str().unwrap() {
                "good" if auth => ("200 OK", serde_json::json!({"data": vectors.rev().collect::<Vec<_>>()})),
                "short" => ("200 OK", serde_json::json!({"data": []})),
                _ => ("401 Unauthorized", serde_json::json!({"error": {"message": "bad key"}})),
            };
            let _ = tx.send(req);
            let out = out.to_string();
            write!(c.get_mut(), "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{out}", out.len()).unwrap();
        }
    });
    (url, rx)
}

#[test]
fn embedder_makes_vectors_for_memories_and_questions() {
    let (url, seen) = embedding_server();
    let d = tempfile::tempdir().unwrap();
    let with = |model: &str| {
        let e = Embedder { url: url.clone(), model: model.into(), key: Some("sesame".into()) };
        assert!(!format!("{e:?}").contains("sesame"));
        Db::open_with(d.path(), "pw", Options { embedder: Some(e), ..fast() })
    };
    let db = with("good").unwrap();
    let mut items: Vec<_> = (0..70).map(|i| NewMemory::new(format!("note {i}"))).collect();
    items[66] = NewMemory::new("refund approved");
    db.remember_many("s", items).unwrap();
    assert_eq!(seen.try_iter().map(|r| r["input"].as_array().unwrap().len()).collect::<Vec<_>>(), [64, 6]);
    // No word in common: only the vector can find it.
    let r = db.recall("s", Query { k: 1, ..Query::new("money back?", "s") }).unwrap();
    assert_eq!((texts(&r), r[0].why.keyword_rank), (vec!["refund approved"], None));
    seen.try_iter().for_each(drop);
    db.recall("s", Query { vector: Some(vec![1.0, 0.0]), ..Query::new("x", "s") }).unwrap();
    assert_eq!(seen.try_iter().count(), 0, "a given vector is used as it is");
    drop(db);
    for (model, message) in [("bad", "401 Unauthorized: bad key"), ("short", "too few")] {
        let db = with(model).unwrap();
        let e = db.remember("new", NewMemory::new("text")).unwrap_err();
        assert!(e.code() == "embedding" && e.to_string().contains(message), "{e}");
        assert_eq!(db.scopes(), ["s"], "a failed write leaves nothing behind");
    }
    let bad = Options { embedder: Some(Embedder { url: "localhost".into(), model: "m".into(), key: None }), ..fast() };
    assert_eq!(Db::open_with(d.path().join("x"), "pw", bad).err().unwrap().code(), "invalid");
    assert!(!holds(d.path(), "sesame"));
}
