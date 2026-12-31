"""Quickstart: shared knowledge and one customer's memory, recalled together. See docs/QUICKSTART.md."""
import tempfile
import time

import ariondb

# A temporary folder, so this can be run again and again. Use a fixed path in a real app.
with tempfile.TemporaryDirectory() as folder, ariondb.open(f"{folder}/shop.arion", "a long passphrase") as db:
    # 1. Knowledge that every customer may read.
    policy = "# Refund policy\n\nRefunds are available within 30 days. Annual plans are refunded pro rata."
    db.add_document("company_docs", "refund-policy.md", policy, entities=["Refunds"], readers=["*"])

    # 2. A memory about one customer.
    told = db.remember("user_123", "Customer asked for a refund and was told to wait for the billing cycle to close.",
                       entities=["Refunds"])

    # 3. Ask both at once. There is no indexing to wait for.
    def context(question, **when):
        hits = db.recall(["company_docs", "user_123"], question, principals=["user_123"], k=5, **when)
        return "\n".join(f"[{h['scope']}] {h['memory']['text']}" for h in hits)

    question = "Can this customer get a refund, and what have we told them?"
    print("Now:", context(question), sep="\n")

    # 4. Things change. Correct the memory, then look at both moments.
    time.sleep(0.01)
    before = time.time_ns() // 1_000_000
    time.sleep(0.01)
    db.remember("user_123", "The customer's refund was approved.", entities=["Refunds"], replaces=told)
    print("\nAfter the correction:", context(question), sep="\n")
    print("\nWhat we knew before it:", context(question, as_of=before), sep="\n")

    # 5. The customer leaves. Destroy their key and keep the proof.
    receipt = db.forget_scope("user_123")
    print("\nForgotten, receipt valid:", db.verify_receipt(receipt, "user_123"))
