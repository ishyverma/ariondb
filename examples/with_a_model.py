"""Let a language model do the work: learn from a chat, build a graph, and find answers in other words.

Needs a model server that speaks the OpenAI format. For a local one, install Ollama and run:

    ollama pull qwen3.5:2b
    ARION_LLM_MODEL=qwen3.5:2b python examples/with_a_model.py

For another server, set ARION_LLM_URL and ARION_LLM_KEY too. A model's answers vary from run to run.
"""
import os
import sys
import tempfile

import ariondb

if "ARION_LLM_MODEL" not in os.environ:
    sys.exit(__doc__)

llm = {"url": os.environ.get("ARION_LLM_URL", "http://localhost:11434/v1"), "model": os.environ["ARION_LLM_MODEL"]}
if key := os.environ.get("ARION_LLM_KEY"):
    llm["key"] = key
# Small local models that think first are slow. Set this to "" for models that do not know the setting.
if effort := os.environ.get("ARION_LLM_REASONING", "none"):
    llm["reasoning_effort"] = effort

with tempfile.TemporaryDirectory() as folder, ariondb.open(f"{folder}/demo.arion", "a long passphrase", llm=llm) as db:
    print("1. Learn from a conversation")
    db.remember("ana", "Ana works at Acme.", entities=["Ana", "Acme"])
    for id in db.remember_chat("ana", [("I left Acme, I work at Globex now. And I'm vegetarian.", "Noted!")], user_name="Ana"):
        m = db.get("ana", id, principals=["ana"])
        print("  -", m["text"], f"(replaces #{m['replaces']})" if m["replaces"] else "")

    print("\n2. Build a graph from a document")
    text = "# Teams\n\nThe Payments team, led by Priya, owns the Billing service."
    passage = db.add_document("docs", "teams.md", text, readers=["*"], extract=True)[0]
    print("  about:", ", ".join(db.get("docs", passage, principals=["ana"])["entities"]))
    links = db.neighbors("docs", "Billing service", principals=["ana"], hops=2)
    for n in links:
        print("  -", " ".join(n["path"]))
    if not links:
        print("  (the model found no relationships this time; larger models do better)")

    print("\n3. Find an answer that uses other words")
    for fact in ["Refunds are available within 30 days.", "SSO is part of the Business plan.", "The office is in Pune."]:
        db.remember("docs", fact, readers=["*"])
    question = "Can I get my money back?"
    for think in (False, True):
        hits = db.recall("docs", question, principals=["ana"], k=1, think=think)
        print(f"  think={think}:", hits[0]["memory"]["text"] if hits else "(nothing)")
