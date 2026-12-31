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

    # Use cases. `found` is what recall returned, in order.
    def ask(scopes, question, who, **kw):
        return slim(db.recall(scopes, question, principals=who, **kw))

    db.add_document("help", "refunds.md", "# Refunds\n\nRefunds over $500 need a manager.", readers=["*"], entities=["Refunds"])
    db.remember("maya", "Maya asked for a $900 refund.", entities=["Maya", "Refunds"])
    db.remember("maya", "Priya: away until Monday.", entities=["Priya"])
    db.link("maya", "Maya", "reports_to", "Priya", exclusive=True)

    was = db.remember("sam", "Sam's office is in Shoreditch.", entities=["Sam"])
    then = moment()
    db.remember("sam", "Sam's office is in King's Cross.", entities=["Sam"], replaces=was)

    db.add_document("code", "runbook.md", "# Error E42\n\nThe ledger is locked. Restart its worker.", readers=["*"], entities=["Ledger"])
    db.link("code", "Payments team", "owns", "Ledger", readers=["*"])
    db.remember("code", "On call this week: Priya.", readers=["*"], entities=["Payments team"])

    f = Path(d) / "salaries.csv"
    f.write_text("role,band\nManager,M1\n")
    db.add_file("team", f, name="salaries.csv", readers=["group:hr"])

    out["cases"] = {
        "support": ask(["help", "maya"], "Who can approve Maya's refund?", ["maya"], k=3),
        "assistant": ask("sam", "Where is Sam's office?", ["sam"]),
        "assistant_then": ask("sam", "Where is Sam's office?", ["sam"], as_of=then),
        "code": ask("code", "What does E42 mean?", ["dev"]),
        "hr": ask("team", "Which band is a manager in?", ["hana", "group:hr"]),
        "not_hr": ask("team", "Which band is a manager in?", ["sam"]),
    }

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
