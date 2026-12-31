"""An assistant that remembers one person: across restarts, through changes, and until they ask to be forgotten."""
import tempfile
import time

import ariondb


def now():
    return time.time_ns() // 1_000_000


def show(title, hits):
    print(f"\n{title}")
    for h in hits:
        print("  -", h["memory"]["text"])


with tempfile.TemporaryDirectory() as folder:
    path = f"{folder}/assistant.arion"
    me = ["maya"]  # who is asking; take it from your login, never from the chat

    # Monday: the first conversation.
    with ariondb.open(path, "a long passphrase") as db:
        db.remember("maya", "Maya is vegetarian.", entities=["Maya", "Food"])
        office = db.remember("maya", "Maya's office is in Shoreditch.", entities=["Maya", "Office"])
        db.link("maya", "Maya", "reports_to", "Priya", exclusive=True)
        db.link("maya", "Priya", "leads", "Payments team")

    # Friday: the program was restarted, and things changed.
    with ariondb.open(path, "a long passphrase") as db:
        monday = now()
        time.sleep(0.01)
        db.remember("maya", "Maya's office is in King's Cross.", entities=["Maya", "Office"], replaces=office)

        show("Where is the office?", db.recall("maya", "Where is Maya's office?", principals=me, k=1))
        show("Where did we think it was on Monday?",
             db.recall("maya", "Where is Maya's office?", principals=me, k=1, as_of=monday))

        print("\nHow is Maya connected to the Payments team?")
        for n in db.neighbors("maya", "Maya", principals=me, hops=2):
            if n["entity"] == "Payments team":
                print("  -", " ".join(n["path"]))

        # "Please delete everything you know about me."
        receipt = db.forget_scope("maya")
        print("\nForgotten. Receipt valid:", db.verify_receipt(receipt, "maya"))
        try:
            db.recall("maya", "office", principals=me)
        except ariondb.ArionError as e:
            print("Asking again gives:", e.code)
