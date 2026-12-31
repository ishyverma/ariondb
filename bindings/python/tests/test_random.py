"""Random work, checked against a simple model of what should be found, and with many threads."""
import random
import threading
import time

import ariondb
import pytest

SCOPES = ["s1", "s2", "s3"]


def now():
    return time.time_ns() // 1_000_000


@pytest.mark.parametrize("seed", range(4))
def test_recall_always_finds_exactly_what_it_should(tmp_path, seed):
    r = random.Random(seed)
    model = {s: {} for s in SCOPES}  # scope -> id -> what we know about it
    exists, moments = set(), []

    def start():
        return ariondb.open(tmp_path / "m", "pw", durability="process", memtable_mb=1, audit_reads=False)

    def recorded(scope, id, who):
        return db.get(scope, id, principals=[who])["recorded_at"]

    def visible(m, who, at):
        return m["from"] <= at < m["to"] and (who in m["readers"] or "*" in m["readers"])

    db = start()
    end = time.time() + 4
    step = 0
    while time.time() < end or step < 150:
        step += 1
        time.sleep(0.0011)  # so that no two steps share a millisecond
        s, word, what = r.choice(SCOPES), f"w{r.randrange(12)}", r.random()
        known = model[s]
        live = [i for i, m in known.items() if m["to"] == float("inf")]
        if what < 0.35:
            readers = r.choice([["*"], ["a"], ["b", "c"]])
            old = r.choice(live) if live and r.random() < 0.4 else None
            vector = [r.gauss(0, 1) for _ in range(4)] if r.random() < 0.7 else None
            id = db.remember(s, f"common {word}", readers=readers, replaces=old, vector=vector, entities=[word], metadata={"w": word})
            at = recorded(s, id, "a" if readers == ["*"] else readers[0])
            if old:
                known[old]["to"] = at
            known[id] = {"readers": readers, "from": at, "to": float("inf"), "word": word, "doc": None}
            exists.add(s)
        elif what < 0.45:
            name, count = r.choice(["one.md", "two.txt"]), r.randrange(1, 4)
            text = "\n\n".join("common " + "z" * 900 for _ in range(count))
            ids = db.add_document(s, name, text, readers=["*"])
            assert len(ids) == count
            at = recorded(s, ids[0], "a")
            for m in known.values():
                if m["doc"] == name:
                    m["to"] = min(m["to"], at)
            known.update({i: {"readers": ["*"], "from": at, "to": float("inf"), "word": None, "doc": name} for i in ids})
            exists.add(s)
        elif what < 0.50 and live:
            id = r.choice(live)
            db.end(s, id)
            at = db.audit(1)[0]["at"]
            known[id]["to"] = at
        elif what < 0.55 and known:
            id = r.choice(list(known))
            assert db.verify_receipt(db.forget_memory(s, id), s)
            del known[id]
        elif what < 0.57 and s in exists:
            assert db.verify_receipt(db.forget_scope(s), s)
            known.clear()
            exists.discard(s)
        elif what < 0.61:
            db.close()
            db = start()
        elif what < 0.63:
            db.compact()
        elif what < 0.70:
            moments.append(now())
            time.sleep(0.002)
        else:
            who, scopes = r.choice("abc"), r.sample(SCOPES, r.randrange(1, 4))
            at = r.choice(moments) if moments and r.random() < 0.4 else None
            by_filter, by_words = r.random() < 0.3, r.random() < 0.3
            ask = {"principals": [who], "k": 1000, "as_of": at, "all_words": by_words, "recency_bias": r.random()}
            if by_filter:
                ask["filter"] = {"w": [word, "other"]}
            if r.random() < 0.5:
                ask["vector"] = [1, 0, 0, 0]
            want = {(x, i) for x in scopes for i, m in model[x].items()
                    if visible(m, who, at or now()) and (m["word"] == word or not (by_filter or by_words))}
            try:
                got = db.recall(scopes, f"common {word}" if by_words else "common", **ask)
            except ariondb.ArionError as e:
                assert e.code == "scope_not_found" and not exists & set(scopes)
                continue
            assert {(h["scope"], h["memory"]["id"]) for h in got} == want, f"step {step}: {ask}"
    db.verify()
    db.close()


def test_many_threads_at_once(tmp_path):
    allowed = {"scope_not_found", "not_found"}  # someone else forgot it first
    failed = []
    with ariondb.open(tmp_path / "m", "pw", durability="process", memtable_mb=1) as db:
        end = time.time() + 6

        def forget_one(s, r):
            for h in db.recall(s, "fact", principals=["q"], k=1):
                db.forget_memory(s, h["memory"]["id"])

        def rarely(f):
            return lambda s, r: f(s) if r.random() < 0.1 else None

        work = [
            lambda s, r: db.remember(s, "fact", vector=[r.random(), 1], entities=["E"], readers=["*"]),
            lambda s, r: db.add_document(s, "d.md", "# A\n\nfact\n\n# B\n\nfact", readers=["*"]),
            lambda s, r: db.recall(r.sample("abc", 3), "fact E", principals=["q"], vector=[1, 0]),
            lambda s, r: db.link(s, "E", "x", f"F{r.randrange(9)}", exclusive=r.random() < 0.5),
            lambda s, r: db.neighbors(s, "E", principals=[s]),
            lambda s, r: db.documents(s, principals=["q"]),
            lambda s, r: db.end_document(s, "d.md"),
            forget_one,
            rarely(lambda s: db.verify_receipt(db.forget_scope(s), s) or failed.append("receipt")),
            rarely(lambda s: db.verify()),
            rarely(lambda s: db.compact()),
        ]

        def run(seed):
            r = random.Random(seed)
            while time.time() < end:
                job = r.randrange(len(work))
                try:
                    work[job](r.choice("abc"), r)
                except ariondb.ArionError as e:
                    if e.code not in allowed or job in (0, 1, 3):
                        failed.append((job, e.code, str(e)))

        threads = [threading.Thread(target=run, args=(n,), daemon=True) for n in range(8)]
        for t in threads:
            t.start()
        for t in threads:
            t.join(45)
        assert not any(t.is_alive() for t in threads), "frozen"
        assert not failed, failed[:5]
        db.verify()
