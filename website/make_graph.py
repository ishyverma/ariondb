"""Builds the example graph at the top of the page: stores it in ArionDB, reads every link back, writes graph.js.

    ../bindings/python/.venv/bin/python make_graph.py
"""
import json
import math
import random
import tempfile
from pathlib import Path

import ariondb

r = random.Random(7)
PER_DAY = 44
FACTS = ["On the monthly plan", "Asked for a refund", "Refund is with finance", "Moved to annual plan", "Refund approved"]
first = "Maya Priya Sam Hana Leo Ines Omar Ana Ravi Noor Theo Mei Jonas Zara Ivan Lucia Kofi Elif Tomas Aiko".split()
last = "Chen Shah Ortiz Kaya Berg Silva Haddad Novak Mensah Ito".split()
areas = "Checkout Billing Search Login Mobile Pricing Onboarding Reports Ledger Support Shipping Returns".split()
names = {
    "Person": [f"{f} {l}" for f in first for l in last],
    "Project": [f"{a} {w}" for a in areas for w in ("redesign", "migration", "launch")],
    "Service": [f"{a} {w}" for a in areas for w in ("service", "worker")],
    "Document": [f"{a} {w}" for a in areas for w in ("runbook", "policy", "notes", "plan")],
    "Ticket": [f"Ticket {n}" for n in range(301, 361)],
    "Invoice": [f"Invoice {n}" for n in range(1040, 1090)],
}
for pool in names.values():
    r.shuffle(pool)

nodes, links = [], set()
for day, fact in enumerate(FACTS):
    nodes.append({"name": fact, "kind": "Memory", "day": day, "x": 0.5, "z": 0.12})
    placed = [(0.5, 0.12)]
    while len(placed) < PER_DAY:
        # Keep points apart, so that each can be pointed at.
        x, z = r.uniform(-0.72, 0.72), r.uniform(-0.72, 0.72)
        if all(math.dist((x, z), p) > 0.115 for p in placed):
            placed.append((x, z))
            kind = r.choices(list(names), weights=[5, 3, 2, 4, 3, 2])[0]
            nodes.append({"name": names[kind].pop(), "kind": kind, "day": day, "x": round(x, 3), "z": round(z, 3)})


def near(i, day):
    a = nodes[i]
    same = [k for k, n in enumerate(nodes) if n["day"] == day and k != i]
    return sorted(same, key=lambda k: math.dist((a["x"], a["z"]), (nodes[k]["x"], nodes[k]["z"])))


for i, n in enumerate(nodes):
    for k in near(i, n["day"])[: 4 if n["kind"] == "Memory" else r.choice([1, 2, 2, 3])]:
        links.add((min(i, k), max(i, k)))
    if n["day"] and i % 5 == 2:
        k = near(i, n["day"] - 1)[0]
        links.add((k, i))

with tempfile.TemporaryDirectory() as d, ariondb.open(f"{d}/graph.arion", "pw", durability="process") as db:
    for a, b in sorted(links):
        db.link("page", nodes[a]["name"], "linked_to", nodes[b]["name"])
    place = {n["name"]: i for i, n in enumerate(nodes)}
    assert len(place) == len(nodes), "names must be unique"
    found = set()
    for i, n in enumerate(nodes):
        for other in db.neighbors("page", n["name"], principals=["page"], hops=1):
            found.add((min(i, place[other["entity"]]), max(i, place[other["entity"]])))
    assert found == links

kinds = ["Memory", *names]
Path(__file__).with_name("graph.js").write_text(
    "// Made by make_graph.py: example names, with links read back from ArionDB.\n"
    "// Points are [name, kind, day, x, z].\n"
    "window.ARION_GRAPH = " + json.dumps({
        "kinds": kinds, "points": [[n["name"], kinds.index(n["kind"]), n["day"], n["x"], n["z"]] for n in nodes],
        "links": sorted(found)}, separators=(",", ":")) + ";\n")
print(len(nodes), "points,", len(found), "links")
