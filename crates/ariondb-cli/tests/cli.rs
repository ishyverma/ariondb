use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn arion(db: &Path, args: &[&str], input: &str) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_arion"))
        .arg("--db").arg(db).args(args).env("ARION_KEY", "pw")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    c.wait_with_output().unwrap()
}
fn ok(db: &Path, args: &[&str]) -> String {
    let o = arion(db, args, "");
    assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap()
}

#[test]
fn remember_correct_forget() {
    let d = tempfile::tempdir().unwrap();
    let db = &d.path().join("m");
    assert_eq!(ok(db, &["remember", "ana", "Ana works at Acme", "--about", "Ana"]).trim(), "#1");
    ok(db, &["remember", "ana", "Ana works at Globex", "--replaces", "1"]);
    let r = ok(db, &["recall", "ana", "where does Ana work"]);
    assert!(r.contains("Globex") && !r.contains("Acme"), "{r}");
    assert!(ok(db, &["history", "ana", "2"]).contains("replaced by #2"));
    assert!(!arion(db, &["forget", "ana"], "").status.success(), "needs --yes");
    let receipt = d.path().join("receipt.json");
    std::fs::write(&receipt, ok(db, &["forget", "ana", "--yes"])).unwrap();
    assert!(ok(db, &["check-receipt", receipt.to_str().unwrap(), "ana"]).starts_with("valid"));
    assert!(!arion(db, &["recall", "ana", "Ana"], "").status.success());
}

#[test]
fn add_files_and_search_two_scopes() {
    let d = tempfile::tempdir().unwrap();
    let db = &d.path().join("m");
    let file = d.path().join("refunds.md");
    let path = file.to_str().unwrap();
    std::fs::write(&file, "# Refunds\n\nWithin 30 days.\n\n## Annual plans\n\nPro rata.").unwrap();
    assert!(ok(db, &["add", "docs", path, "--reader", "*"]).contains("2 passages"));
    ok(db, &["remember", "ana", "Ana asked about refunds"]);
    let r = ok(db, &["recall", "ana", "refunds", "--also", "docs"]);
    assert!(r.contains("ana #1 Ana asked") && r.contains("docs #1 Refunds"), "{r}");
    assert_eq!(ok(db, &["recall", "docs", "refunds", "--as", "x", "--where", "part=2", "--all-words"]).matches('#').count(), 2);
    assert!(ok(db, &["documents", "docs", "--as", "x"]).contains(": 2 passages"));
    assert!(ok(db, &["end-document", "docs", path]).contains("ended 2"));
    assert!(!arion(db, &["recall", "docs", "refunds", "--think"], "").status.success(), "no language model is set");
    assert!(!arion(db, &["add", "docs", "missing.md"], "").status.success());
}

#[test]
fn mcp_is_pinned_to_one_scope_and_identity() {
    let d = tempfile::tempdir().unwrap();
    let db = &d.path().join("m");
    ok(db, &["remember", "team", "boss only secret", "--reader", "boss"]);
    let call = |id: u32, name: &str, args: &str| {
        format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"tools/call\",\"params\":{{\"name\":\"{name}\",\"arguments\":{args}}}}}\n")
    };
    let input = [
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-03-26\"}}\n".to_string(),
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n".into(),
        "not json\n".into(),
        call(2, "remember", "{\"text\":\"agent note\"}"),
        call(3, "recall", "{\"query\":\"secret note\",\"principals\":[\"boss\"],\"scope\":\"x\"}"),
        call(4, "history", "{\"id\":1}"),
        call(5, "remember", "{\"text\":\"overwrite\",\"replaces\":1}"),
        call(6, "forget_memory", "{\"id\":2}"),
    ]
    .concat();
    let o = arion(db, &["mcp", "--scope", "team", "--as", "agent"], &input);
    let out: Vec<serde_json::Value> = String::from_utf8(o.stdout).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(out.len(), 7);
    assert_eq!(out[0]["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(out[1]["error"]["code"], -32700);
    let body = out[3]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(body.contains("agent note") && !body.contains("secret"), "{body}");
    for o in &out[4..7] {
        assert_eq!(o["result"]["isError"], true, "{o}");
    }
}
