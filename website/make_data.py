"""Runs the examples on the page through ArionDB and writes the answers to data.js.

    ../bindings/python/.venv/bin/python make_data.py
"""
import json
import tempfile
import time
from pathlib import Path

import ariondb


def moment():
    time.sleep(0.01)
    t = time.time_ns() // 1_000_000
    time.sleep(0.01)
    return t


def slim(hits):
    return [{"scope": h["scope"], "text": h["memory"]["text"], "words": h["why"]["keyword_rank"],
             "path": h["why"]["path"] if h["why"]["graph_rank"] else []} for h in hits]


out = {}
with tempfile.TemporaryDirectory() as d, ariondb.open(f"{d}/page.arion", "a long passphrase") as db:
    # The stack at the top: five days of one customer.
    me = ["user_4821"]
    ids, days = {}, []
    story = [("Mon", "plan", "On the monthly plan", None), ("Tue", "refund", "Asked for a refund", None),
             ("Wed", "refund2", "Refund is with finance", "refund"), ("Thu", "plan2", "Moved to annual plan", "plan"),
             ("Fri", "refund3", "Refund approved", "refund2")]
    for day, key, text, old in story:
        ids[key] = db.remember("user_4821", text, entities=["Customer"], replaces=ids.get(old))
        t = moment()
        known = db.recall("user_4821", "customer refund plan", principals=me, as_of=t)
        days.append({"day": day, "text": text, "replaces": [s[1] for s in story].index(old) if old else None,
                     "known": sorted((h["memory"]["id"] - 1 for h in known), reverse=True)})
    out["days"] = days

    # Questions over shared knowledge and one person's memories.
    def doc(name, text, **kw):
        db.add_document("company_docs", name, text, readers=["*"], **kw)

    doc("refunds.md", "# Refunds\n\nRefunds are available within 30 days. Annual plans are refunded pro rata.", entities=["Refunds"])
    doc("runbook.md", "# Error E42\n\nThe ledger is locked. Restart the ledger worker.", entities=["Ledger"])
    db.remember("maya", "Maya asked for a refund on 30 September.", entities=["Maya", "Refunds"])
    db.remember("maya", "Priya: away until Monday.", entities=["Priya"])
    db.link("maya", "Maya", "reports_to", "Priya", exclusive=True)
    out["asks"] = []
    for q, kw in [("Can Maya get a refund?", {"k": 2}), ("What does E42 mean?", {"k": 1}), ("Can Maya's manager approve this?", {"k": 2})]:
        out["asks"].append({"question": q, "hits": slim(db.recall(["company_docs", "maya"], q, principals=["maya"], **kw))})

    # The same question from two people.
    db.add_document("team", "handbook.md", "# On call\n\nThe on-call engineer changes every Monday.", readers=["*"])
    f = Path(d) / "salaries.csv"
    f.write_text("role,band\nEngineer,L4\nManager,M1\n")
    db.add_file("team", f, name="salaries.csv", readers=["group:hr"])
    out["people"] = []
    for name, who in [("Sam, engineer", ["sam"]), ("Hana, HR", ["hana", "group:hr"])]:
        out["people"].append({"name": name, "principals": who, "files": [x["name"] for x in db.documents("team", principals=who)],
                              "hits": [h["text"] for h in slim(db.recall("team", "Which band is a manager in?", principals=who))]})

    receipt = db.forget_scope("user_4821")
    assert db.verify_receipt(receipt, "user_4821")
    out["receipt"] = receipt
    try:
        db.recall("user_4821", "refund", principals=me)
    except ariondb.ArionError as e:
        out["gone"] = e.code
    files = {p.suffix or p.name for p in Path(f"{d}/page.arion").iterdir()}
    out["files"] = sorted(files)

Path(__file__).with_name("data.js").write_text("// Made by make_data.py. Every answer here came from ArionDB.\nwindow.ARION = " + json.dumps(out, indent=1, ensure_ascii=False) + ";\n")
