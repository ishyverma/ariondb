"""Measures how recall time grows with the number of memories, and writes speed.js.

    ../bindings/python/.venv/bin/python make_speed.py
"""
import json
import random
import statistics
import tempfile
import time
from pathlib import Path

import ariondb

SIZES = [1_000, 5_000, 10_000, 20_000, 40_000]
WORDS = [f"word{i}" for i in range(3000)]
r = random.Random(1)
centres = [[r.gauss(0, 1) for _ in range(128)] for _ in range(100)]


def vector():
    return [x + r.gauss(0, 0.4) for x in r.choice(centres)]


points = []
with tempfile.TemporaryDirectory() as d, ariondb.open(f"{d}/m.arion", "pw", durability="process") as db:
    have = 0
    for size in SIZES:
        while have < size:
            db.remember_many("s", [{"text": " ".join(r.choices(WORDS, k=15)), "vector": vector(),
                                    "entities": [f"thing {r.randrange(2000)}"]} for _ in range(500)])
            have += 500
        took = []
        for n in range(330):
            text, v = f"{r.choice(WORDS)} {r.choice(WORDS)} thing {r.randrange(2000)}", vector()
            start = time.perf_counter()
            db.recall("s", text, principals=["s"], vector=v)
            took.append((time.perf_counter() - start) * 1000)
        took = sorted(took[30:])  # the first ones warm up the caches
        points.append({"memories": size, "median": round(statistics.median(took), 3), "p95": round(took[int(len(took) * 0.95)], 3)})
        print(points[-1], flush=True)

Path(__file__).with_name("speed.js").write_text(
    "// Made by make_speed.py: meaning + words + relationships, 10 results, 128 numbers per vector, called from Python.\n"
    f"window.ARION_SPEED = {json.dumps(points)};\n")
