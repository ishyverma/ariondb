"""Builds the example graph at the top of the page: stores it in ArionDB, reads every link back, writes graph.js.

    ../bindings/python/.venv/bin/python make_graph.py
"""
import json
import math
import random
import tempfile
from pathlib import Path

import ariondb

r = random.Random(23)
POINTS, HUBS, TAILS = 150, 11, 5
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


def add(at, name=None):
    kind = "Memory" if name else r.choices(list(names), weights=[5, 3, 2, 4, 3, 2])[0]
    nodes.append({"name": name or names[kind].pop(), "kind": kind, "at": at})
    return len(nodes) - 1


def link(a, b):
    links.add((min(a, b), max(a, b)))


def spot():
    """A random place in a ball with dents and bulges, so that its outline is uneven."""
    while True:
        x, y, z = (r.uniform(-1, 1) for _ in range(3))
        far = math.hypot(x, y, z)
        if 0 < far < 0.86 + 0.14 * math.sin(3 * math.atan2(y, x) + 1) + 0.08 * math.sin(5 * math.atan2(z, x)):
            return x, y, z


def near(i):
    return sorted((k for k in range(len(nodes)) if k != i), key=lambda k: math.dist(nodes[i]["at"], nodes[k]["at"]))


while len(nodes) < POINTS:
    # Keep points apart, so that each can be pointed at.
    at = spot()
    if all(math.dist(at, n["at"]) > 0.13 for n in nodes):
        add(at, FACTS[len(nodes)] if len(nodes) < len(FACTS) else None)

# Everything knows a few things close by. A few hubs in the middle know many.
for i in range(POINTS):
    for k in r.sample(near(i)[:9], r.choice([1, 1, 2, 2])):
        link(i, k)
hubs = []
for i in sorted(range(len(FACTS), POINTS), key=lambda i: math.hypot(*nodes[i]["at"])):
    if len(hubs) < HUBS and all(math.dist(nodes[i]["at"], nodes[h]["at"]) > 0.34 for h in hubs):
        hubs.append(i)
        for k in r.sample(near(i)[:44], r.randint(10, 14)):
            link(i, k)
# Loose strands: each leaves the edge, wanders around it and sometimes comes back.
edge = sorted(range(POINTS), key=lambda i: -math.hypot(*nodes[i]["at"][:2]))
for t in range(TAILS):
    here = edge[t * 6]
    x, y, z = nodes[here]["at"]
    angle, far, way = math.atan2(y, x), math.hypot(x, y), r.choice([-1, 1])
    for _ in range(r.randint(3, 4)):
        angle += way * r.uniform(0.16, 0.3)
        far = min(1, far + r.uniform(0, 0.12))
        z *= 0.6
        there = add((math.cos(angle) * far, math.sin(angle) * far, z))
        link(here, there)
        here = there
    if t % 2:
        link(here, near(here)[1])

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
    "// Points are [name, kind, x, y, z].\n"
    "window.ARION_GRAPH = " + json.dumps({
        "kinds": kinds, "points": [[n["name"], kinds.index(n["kind"]), *(round(v, 3) for v in n["at"])] for n in nodes],
        "links": sorted(found)}, separators=(",", ":")) + ";\n")
print(len(nodes), "points,", len(found), "links")
