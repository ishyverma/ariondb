import os, tempfile
import ariondb

with ariondb.open(os.path.join(tempfile.mkdtemp(), "m.arion"), "a long passphrase") as db:
    db.remember("ana", "Ana prefers window seats", entities=["Ana"])
    hits = db.recall("ana", "which seat?", principals=["ana"])
    assert hits[0]["memory"]["text"] == "Ana prefers window seats", hits
    db.forget_scope("ana")
print("python: ok")
