import json
import threading
import time
from pathlib import Path

import ariondb
import pytest

CASES = json.loads((Path(__file__).parents[3] / "conformance/cases.json").read_text("utf-8"))


def fill(v, names):
    if isinstance(v, str) and v.startswith("$"):
        return names[v[1:]]
    if isinstance(v, list):
        return [fill(x, names) for x in v]
    if isinstance(v, dict):
        return {k: fill(x, names) for k, x in v.items()}
    return v


def matches(want, got):
    if isinstance(want, dict):
        return all(k in got and matches(v, got[k]) for k, v in want.items())
    if isinstance(want, list):
        return len(want) == len(got) and all(map(matches, want, got))
    return want == got


def test_conformance(tmp_path):
    names = {}
    with ariondb.open(tmp_path / "m", "pw") as db:
        for i, c in enumerate(CASES):
            if "sleep" in c:
                time.sleep(c["sleep"] / 1000)
            elif "now" in c:
                names[c["now"]] = time.time_ns() // 1_000_000
            elif "error" in c:
                with pytest.raises(ariondb.ArionError) as e:
                    db.call(c["op"], **fill(c["args"], names))
                assert e.value.code == c["error"], i
            else:
                got = db.call(c["op"], **fill(c["args"], names))
                assert "expect" not in c or matches(fill(c["expect"], names), got), (i, got)
                if "save" in c:
                    names[c["save"]] = got
    with pytest.raises(ariondb.ArionError) as e:
        db.stats()
    assert e.value.code == "closed"


def test_methods(tmp_path):
    with ariondb.open(tmp_path / "m", "pw", durability="process") as db:
        a = db.remember("s", "Ana likes tea", entities=["Ana"], vector=(1.0, 0.0), metadata={"k": "v"})
        db.remember_many("s", [{"text": "Bo likes coffee", "vector": (0.0, 1.0)}])
        db.link("s", "Ana", "knows", "Bo", source_memory=a)
        hits = db.recall("s", "tea", principals=["s"], vector=[1, 0], k=1)
        assert hits[0]["memory"]["metadata"] == {"k": "v"}
        assert db.neighbors("s", "Ana", principals=["s"])[0]["entity"] == "Bo"
        assert db.get("s", a, principals=["s"])["text"] == "Ana likes tea"
        assert len(db.history("s", a, principals=["s"])) == 1
        assert len(db.add_document("docs", "tea.md", "# Tea\n\nHot.\n\n# Milk\n\nCold.", readers=["*"])) == 2
        both = db.recall(["s", "docs", "missing"], "tea", principals=["s"], k=2)
        assert {h["scope"] for h in both} == {"s", "docs"}
        csv = tmp_path / "prices.csv"
        csv.write_text("item,price\ntea,3\n")
        db.add_file("docs", csv, name="prices", readers=["*"], metadata={"kind": "table"})
        hits = db.recall("docs", "tea", principals=["s"], filter={"kind": ["table"]}, all_words=True, recency_bias=0.2)
        assert [h["memory"]["text"] for h in hits] == ["item: tea; price: 3"]
        assert "[1] (prices) item: tea" in db.prompt("How much is tea?", hits)
        assert [d["name"] for d in db.documents("docs", principals=["s"])] == ["prices", "tea.md"]
        assert db.end_document("docs", "prices") == 1
        with pytest.raises(ariondb.ArionError, match="llm"):
            db.remember_chat("s", [("I like tea", "Noted")])
        db.forget_scope("docs")
        db.end("s", a)
        receipt = db.forget_memory("s", a)
        assert db.verify_receipt(receipt, "s")
        assert db.verify_receipt(db.forget_scope("s"), "s")
        assert db.scopes() == [] and db.audit(1)[0]["op"] == "forgotten"
        db.compact()
        db.checkpoint()
        assert db.verify()["records_checked"] == 0 and db.stats()["scopes"] == 0


def test_threads(tmp_path):
    with ariondb.open(tmp_path / "m", "pw", durability="process") as db:
        def work(n):
            for i in range(50):
                db.remember("s", f"note {n} {i}")
        ts = [threading.Thread(target=work, args=(n,)) for n in range(4)]
        [t.start() for t in ts]
        [t.join() for t in ts]
        assert len(db.recall("s", "note", principals=["s"], k=1000)) == 200
