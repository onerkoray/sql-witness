"""Compare the CLI's lineage with independent Python evaluation of all small deletions."""
from contextlib import closing
from itertools import combinations
from pathlib import Path
from tempfile import TemporaryDirectory
import json
import sqlite3
import subprocess
import sys

ORDERS = {10: ("A",8), 11: ("A",8), 12: ("A",0), 13: ("B",-3), 14: ("B",7)}
LINKS = {21:10,22:10,23:11,24:14}
COLUMNS = ("total", "n", "peak", "unique_orders")
MISSING = object()


def evaluate(dropped):
    orders = {i: rec for i, rec in ORDERS.items() if ("orders",i) not in dropped}
    links = [i for j,i in LINKS.items() if ("labels",j) not in dropped]
    if not all(i in orders for i in links):
        return None
    cells = {}
    for side, ids in enumerate([list(orders), links]):
        for region in ("A","B"):
            subset = [i for i in ids if orders[i][0] == region]
            if not subset:
                continue
            values = [orders[i][1] for i in subset]
            for name, n in zip(COLUMNS, (sum(values),len(values),max(values),len(set(subset)))):
                cells[region,name,side] = n
    return cells


def test(exe, root):
    db = root / "test.sqlite"
    with closing(sqlite3.connect(db)) as conn:
        conn.executescript("""
            CREATE TABLE orders(id INTEGER PRIMARY KEY, region TEXT, amount INTEGER);
            CREATE TABLE labels(id INTEGER PRIMARY KEY, oid INTEGER REFERENCES orders(id));
        """)
        conn.executemany("INSERT INTO orders VALUES(?,?,?)",[(k,*v) for k,v in ORDERS.items()])
        conn.executemany("INSERT INTO labels VALUES(?,?)",LINKS.items())
        conn.commit()
    before = db.read_bytes()
    paths = [root / "a.sql", root / "b.sql"]
    for path,join in zip(paths, [""," JOIN labels l ON l.oid=o.id"]):
        path.write_text("SELECT o.region,sum(o.amount) total,count(*) n,max(o.amount) peak,"
                        "count(distinct o.id) unique_orders FROM orders o" + join +
                        " GROUP BY o.region", encoding="utf-8")
    cmd = [exe,"audit","--db",db,"--before",paths[0],"--after",paths[1],"--key","region",
           "--lineage","--show-keys","--depth","3","--trace-rows","9"]
    graph = json.loads(subprocess.check_output(cmd, timeout=60))["lineage"]
    assert not graph["sampled"] and not graph["truncated"]
    refs = [(s["table"],s["id"][0]) for s in graph["sources"]]
    assert set(refs) == {("orders",k) for k in ORDERS} | {("labels",k) for k in LINKS}
    base = evaluate(set())
    changed = {k:{} for k in base}
    accepted = rejected = 0
    for depth in range(1,4):
        for combo in combinations(refs, depth):
            deleted = frozenset(combo)
            state = evaluate(deleted)
            if state is None:
                rejected += 1
                continue
            accepted += 1
            for key, old in base.items():
                current = state.get(key,MISSING)
                if old != current:
                    changed[key][deleted] = current
    assert (graph["tested"],graph["rejected"]) == (accepted,rejected)
    checked = set()
    counts = [0,0,0]
    for cell in graph["cells"]:
        for side, effects in enumerate(cell["effects"]):
            key = (json.loads(cell["key"])[0],cell["column"],side)
            assert key not in checked
            checked.add(key)
            assert int(cell["baseline"][side]["display"]) == base[key]
            wanted = {d:v for d,v in changed[key].items() if not any(s<d for s in changed[key])}
            found = {}
            for e in effects:
                dropped = frozenset(refs[i] for i in e["sources"])
                assert dropped not in found
                counts[len(dropped)-1] += 1
                result = e["result"]
                found[dropped] = int(result["display"]) if result["present"] else MISSING
            assert wanted == found, (key, wanted, found)
    assert checked == set(base) and all(counts)
    assert db.read_bytes() == before
    return {"engine":subprocess.check_output([exe,"--version"]).decode().strip(),
            "source_rows":len(refs),"output_cells":len(checked),"valid":accepted,"rejected":rejected,
            "minimal_effects_by_size":counts,"source_unchanged":True}


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Disable -O to enable assertions")
    with TemporaryDirectory() as folder:
        print(json.dumps(test(Path(sys.argv[1]).resolve(),Path(folder)),indent=2))
