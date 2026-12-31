"""The same small graph in ArionDB and in HydraDB's open engine, one client, one machine.

Start HydraDB with the Docker recipe from its README (we used 0.6.0), then run this with
the Python that has `ariondb` installed. It adds nodes 1..2000 to HydraDB's default graph.

Read benchmarks/README.md first: the two systems make different trade-offs.
"""
import http.client
import json
import random
import tempfile
import time

import ariondb

TOKEN = "local-development-token-32-bytes"
NODES, EDGES, READS, WRITES = 2000, 10_000, 1000, 200


class Hydra:
    def __init__(self):
        self.http = http.client.HTTPConnection("127.0.0.1", 8443)  # one kept-alive connection

    def run(self, query, **parameters):
        body = json.dumps({"cell_id": "cell-0", "query": query, "parameters": parameters})
        self.http.request("POST", "/v1/graphs/default/query", body,
                          {"Authorization": f"Bearer {TOKEN}", "Content-Type": "application/json"})
        r = self.http.getresponse()
        raw = r.read()
        if r.status != 200:
            raise RuntimeError(f"{r.status}: {raw[:400]!r}")
        return json.loads(raw)


def measure(name, n, f):
    f(0)
    us = []
    for i in range(n):
        t = time.perf_counter()
        f(i)
        us.append((time.perf_counter() - t) * 1e6)
    us.sort()
    print(f"{name:<48} p50 {us[n // 2]:>9.0f} µs   p99 {us[int(n * .99)]:>9.0f} µs", flush=True)


rng = random.Random(1)
edges = sorted({(rng.randint(1, NODES), rng.randint(1, NODES)) for _ in range(EDGES)})
starts = [rng.randint(1, NODES) for _ in range(READS)]

hydra = Hydra()
for i in range(0, len(edges), 1000):
    hydra.run("UNWIND $rows AS row CREATE (a {id: row.src})-[:KNOWS]->(b {id: row.dst})",
              rows=[{"src": a, "dst": b} for a, b in edges[i:i + 1000]])

folder = tempfile.mkdtemp()
with ariondb.open(folder, "bench", durability="process") as db:
    for a, b in edges:
        db.link("g", f"n{a}", "knows", f"n{b}")

ONE = "MATCH (a {id: $src})-[:KNOWS]->(b) RETURN b.id AS id"
TWO = "MATCH (a {id: $src})-[:KNOWS*1..2]->(b) RETURN DISTINCT b.id AS id"
with ariondb.open(folder, "bench") as db:
    # Both must agree on the data before timing anything.
    out = {b for a, b in edges if a == starts[0]}
    got = hydra.run(ONE, src=starts[0])
    text = json.dumps(got)
    assert all(str(b) in text for b in out), text[:500]
    near = {n["entity"] for n in db.neighbors("g", f"n{starts[0]}", principals=["g"], limit=1000)}
    assert {f"n{b}" for b in out if b != starts[0]} <= near

    print(f"{len(edges)} edges, {NODES} nodes\n")
    measure("HydraDB  near-empty query (transport cost)", READS, lambda i: hydra.run("MATCH (a {id: $src}) RETURN a.id AS id", src=starts[i]))
    measure("HydraDB  1 hop", READS, lambda i: hydra.run(ONE, src=starts[i]))
    measure("ArionDB  1 hop", READS, lambda i: db.neighbors("g", f"n{starts[i]}", principals=["g"], limit=1000))
    measure("HydraDB  2 hops", READS, lambda i: hydra.run(TWO, src=starts[i]))
    measure("ArionDB  2 hops", READS, lambda i: db.neighbors("g", f"n{starts[i]}", principals=["g"], hops=2, limit=1000))
    measure("HydraDB  one durable write", WRITES, lambda i: hydra.run(
        "UNWIND $rows AS row CREATE (a {id: row.src})-[:KNOWS]->(b {id: row.dst})", rows=[{"src": 5000 + i, "dst": 6000 + i}]))
    measure("ArionDB  one durable write", WRITES, lambda i: db.link("g", f"n{5000 + i}", "knows", f"n{6000 + i}"))
    size = [len(db.neighbors("g", f"n{s}", principals=["g"], hops=2, limit=1000)) for s in starts[:50]]
    hs = [len({r for r in json.dumps(hydra.run(TWO, src=s)).split('"value"')[1:]}) for s in starts[:50]]
    print(f"\nmean 2-hop result size: ArionDB {sum(size) / 50:.0f} (both directions), HydraDB {sum(hs) / 50:.0f} (outgoing)")
