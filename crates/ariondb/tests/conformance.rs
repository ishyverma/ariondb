//! Runs conformance/cases.json. The Python, Node and Go test suites run the same file.
use ariondb::api::Handle;
use serde_json::{Map, Value};

fn fill(v: &Value, vars: &Map<String, Value>) -> Value {
    match v {
        Value::String(s) if s.starts_with('$') => vars[&s[1..]].clone(),
        Value::Array(a) => a.iter().map(|v| fill(v, vars)).collect(),
        Value::Object(o) => o.iter().map(|(k, v)| (k.clone(), fill(v, vars))).collect::<Map<_, _>>().into(),
        v => v.clone(),
    }
}
/// Objects may have extra fields; lists must match in length.
fn matches(want: &Value, got: &Value) -> bool {
    match (want, got) {
        (Value::Object(w), Value::Object(g)) => w.iter().all(|(k, v)| g.get(k).is_some_and(|g| matches(v, g))),
        (Value::Array(w), Value::Array(g)) => w.len() == g.len() && w.iter().zip(g).all(|(w, g)| matches(w, g)),
        (w, g) => w == g,
    }
}

#[test]
fn conformance() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("../../../conformance/cases.json")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = Handle::open(dir.path().to_str().unwrap(), "pw", Value::Null).unwrap();
    let mut vars = Map::new();
    for (i, c) in cases.iter().enumerate() {
        if let Some(ms) = c["sleep"].as_u64() {
            std::thread::sleep(std::time::Duration::from_millis(ms));
        } else if let Some(name) = c["now"].as_str() {
            let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as u64;
            vars.insert(name.into(), now.into());
        } else {
            match (db.call(c["op"].as_str().unwrap(), fill(&c["args"], &vars)), c["error"].as_str()) {
                (Err(e), Some(code)) => assert_eq!(e.code(), code, "case {i}"),
                (Ok(got), None) => {
                    if let Some(w) = c.get("expect") {
                        assert!(matches(&fill(w, &vars), &got), "case {i}: got {got}");
                    }
                    if let Some(name) = c["save"].as_str() {
                        vars.insert(name.into(), got);
                    }
                }
                (r, _) => panic!("case {i}: {r:?}"),
            }
        }
    }
    db.close().unwrap();
    assert_eq!(db.call("stats", Value::Null).unwrap_err().code(), "closed");
}
