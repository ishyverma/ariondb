"""How often does ArionDB find the right past chat? Measured on LongMemEval-S (Wu et al., ICLR 2025).

Each of the 500 questions comes with about 48 past chat sessions. The answer is in one or a few of them. This stores
the sessions in ArionDB, asks the question, and checks whether the right sessions are among the first ones returned.
It measures finding, not answering: no language model writes or grades an answer.

    ollama pull all-minilm
    curl -L -o longmemeval_s.json https://huggingface.co/datasets/xiaowu0162/longmemeval-cleaned/resolve/main/longmemeval_s_cleaned.json
    bindings/python/.venv/bin/python benchmarks/longmemeval.py longmemeval_s.json

One memory is one exchange: what the user said and the reply. The first 900 characters of it are embedded, about as
much as the model reads; word search sees all of it. Vectors are kept in a file beside the data.
"""
import array
import collections
import hashlib
import json
import math
import multiprocessing
import os
import statistics
import sys
import tempfile
import time
import urllib.request
from datetime import datetime, timezone

import ariondb

URL, MODEL, SIZE, CUT = "http://localhost:11434/v1/embeddings", "all-minilm", 384, 900
# The first is ArionDB as it comes. The other two show what each half does alone.
SETTINGS = {"words and meaning (default)": {}, "meaning only": {"alpha": 1.0}, "words only": {"alpha": 0.0}}


def exchanges(session):
    """Splits a session at every user turn."""
    out = []
    for turn in session:
        if turn["role"] == "user" or not out:
            out.append([])
        out[-1].append(f"{turn['role']}: {turn['content']}")
    return ["\n".join(e) for e in out]


def key(text):
    return hashlib.sha256(text[:CUT].encode()).digest()


def embed(texts):
    body = json.dumps({"model": MODEL, "input": texts}).encode()
    request = urllib.request.Request(URL, body, {"Content-Type": "application/json"})
    with urllib.request.urlopen(request, timeout=300) as r:
        return [d["embedding"] for d in json.load(r)["data"]]


def vectors(questions, path):
    """Embeds every text once. Can be stopped and started again."""
    known = {}
    if os.path.exists(path):
        with open(path, "rb") as f:
            while len(row := f.read(32 + 4 * SIZE)) == 32 + 4 * SIZE:
                known[row[:32]] = row[32:]
    texts = {}
    for q in questions:
        for text in [q["question"], *(e for s in q["haystack_sessions"] for e in exchanges(s))]:
            if key(text) not in known:
                texts[key(text)] = text[:CUT]
    todo = sorted(texts.items(), key=lambda t: len(t[1]))
    began = time.time()
    with open(path, "ab") as f:
        for i in range(0, len(todo), 64):
            part = todo[i:i + 64]
            for (k, _), vector in zip(part, embed([t for _, t in part])):
                known[k] = array.array("f", vector).tobytes()
                f.write(k + known[k])
            if i % 6400 == 0:
                print(f"embedded {i} of {len(todo)}, {time.time() - began:.0f} s", file=sys.stderr, flush=True)
    return known


def when(text):
    return int(datetime.strptime(text, "%Y/%m/%d (%a) %H:%M").replace(tzinfo=timezone.utc).timestamp() * 1000)


def gain(relevant):
    return sum(r / (1 if i == 0 else math.log2(i + 1)) for i, r in enumerate(relevant))


def score(ranked, right):
    """The measures of LongMemEval's own eval_utils.py, for whole sessions."""
    out = {}
    for k in (5, 10):
        top = ranked[:k]
        out[f"any@{k}"] = float(any(s in top for s in right))
        out[f"all@{k}"] = float(all(s in top for s in right))
        out[f"ndcg@{k}"] = gain([s in right for s in top]) / gain([1] * min(k, len(right)))
    return out


def ask(q):
    unpack = lambda text: array.array("f", KNOWN[key(text)]).tolist()
    result = {"id": q["question_id"], "type": q["question_type"], "scores": {}, "ms": {}}
    with tempfile.TemporaryDirectory() as d, ariondb.open(f"{d}/m.arion", "benchmark", durability="process") as db:
        db.remember_many("user", [
            # The session is kept as a plain number: its real id would give the answer away.
            {"text": e, "vector": unpack(e), "source": str(n), "valid_from": when(date), "readers": ["*"]}
            for n, (session, date) in enumerate(zip(q["haystack_sessions"], q["haystack_dates"])) for e in exchanges(session)])
        right = {str(n) for n, s in enumerate(q["haystack_session_ids"]) if s in q["answer_session_ids"]}
        vector = unpack(q["question"])
        db.recall("user", "warm up", vector=vector, principals=["user"])
        for name, options in SETTINGS.items():
            began = time.perf_counter()
            hits = db.recall("user", q["question"], vector=vector, principals=["user"], k=50, **options)
            result["ms"][name] = (time.perf_counter() - began) * 1000
            ranked = list(dict.fromkeys(h["memory"]["source"] for h in hits))
            result["scores"][name] = score(ranked, right)
    return result


def main():
    global KNOWN
    path = sys.argv[1]
    questions = json.load(open(path))
    KNOWN = vectors(questions, path + f".{MODEL}.vectors")
    # As in LongMemEval's own retrieval test: questions whose answer is "you never told me" have nothing to find.
    questions = [q for q in questions if not q["question_id"].endswith("_abs")]
    with multiprocessing.get_context("fork").Pool(4) as pool:
        results = pool.map(ask, questions, chunksize=5)
    print(f"{len(results)} questions, {MODEL}\n")
    names = ["any@5", "all@5", "ndcg@5", "any@10", "all@10", "ndcg@10"]
    print("| Setting | " + " | ".join(names) + " | median ms |\n|" + "---|" * (len(names) + 2))
    for s in SETTINGS:
        mean = [statistics.mean(r["scores"][s][n] for r in results) for n in names]
        print(f"| {s} | " + " | ".join(f"{100 * m:.1f}%" for m in mean) + f" | {statistics.median(r['ms'][s] for r in results):.2f} |")
    kinds = collections.defaultdict(list)
    for r in results:
        kinds[r["type"]].append(r["scores"]["words and meaning (default)"])
    print("\n| Kind of question | Questions | " + " | ".join(names) + " |\n|" + "---|" * (len(names) + 2))
    for kind, scores in sorted(kinds.items()):
        print(f"| {kind} | {len(scores)} | " + " | ".join(f"{100 * statistics.mean(x[n] for x in scores):.1f}%" for n in names) + " |")
    with open(path + ".results.json", "w") as f:
        json.dump(results, f)


if __name__ == "__main__":
    main()
