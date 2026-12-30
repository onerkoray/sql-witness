"""Independent regression tests for checkpoints, source intervention and wide scans."""
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
import json
import sqlite3
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def exercise(exe, folder):
    db = folder / "orders.sqlite"
    manifest = folder / "nodes.json"
    state = folder / "history.swtrack"
    html = folder / "one.html"
    original = (ROOT / "examples/track.json").read_bytes()
    manifest.write_bytes(original)
    with closing(sqlite3.connect(db)) as con:
        con.executescript((ROOT / "examples/orders.sql").read_text())
        con.executescript("""
            INSERT INTO orders VALUES(104,'private region', 0);
            INSERT INTO labels VALUES (103, 'sensitive label');
        """)

    def run(*flags, code=0, source=None):
        args = ["--state", state] if source is None else ["--source", source]
        before = db.read_bytes()
        result = subprocess.run([exe, "track", "--manifest", manifest, "--db", db, *args, *flags],
                                capture_output=True, timeout=30)
        assert db.read_bytes() == before
        assert result.returncode == code, (result.returncode, result.stderr.decode(), result.stdout[:600])
        if code != 2:
            return json.loads(result.stdout)
        assert not result.stdout

    assert run()["executed"] == 4
    assert b"sensitive label" not in state.read_bytes()
    second = run()
    assert (second["generation"], second["reused"], second["executed"]) == (2, 4, 0)
    assert second["queries"][2]["inputs"] == ["regional"]
    assert second["queries"][2]["sources"] == ["orders"]
    with closing(sqlite3.connect(db)) as con:
        con.executescript("UPDATE orders SET amount=711 WHERE id=102")
    changed = run("--fail-on", "any", code=1)
    assert (changed["affected"], changed["executed"], changed["reused"]) == (3, 3, 1)
    assert changed["queries"][1]["delta"]["columns"] == {"sales": 1}
    assert changed["queries"][2]["delta"]["columns"] == {"total": 1}
    assert changed["queries"][3]["status"] == "reused"
    assert "711" not in json.dumps(changed)
    with closing(sqlite3.connect(db)) as con:
        con.executescript("UPDATE orders SET region='X' WHERE id=104")
    same = run("--fail-on", "lineage", code=1)
    assert same["affected"] == 0 and same["executed"] == 3 and same["changed_tables"] == ["orders"]
    with closing(sqlite3.connect(db)) as con:
        con.executescript("DELETE FROM labels WHERE label='sensitive label'; INSERT INTO labels VALUES(101, 'new tag')")
    diff = run("--show-keys")
    assert diff["reused"] == 3 and diff["affected"] == 1
    tags = diff["queries"][3]["delta"]
    assert tags["added"] == tags["removed"] == 1 and tags["changed_cells"] == 2
    assert "sensitive label" not in json.dumps(tags) and "new tag" in json.dumps(tags)
    saved = state.read_bytes()
    impact = run("--html", html, "--show-keys", "--fail-on", "any", source="orders=[102]", code=1)
    assert (impact["executed"], impact["affected"], impact["changed_cells"]) == (3, 3, 5)
    assert impact["queries"][3]["status"] == "unrelated"
    assert impact["queries"][0]["delta"]["samples"][0]["id"] == [102]
    assert 'href="#query-1"' in html.read_text(encoding="utf8")
    assert run(source="orders=[104]")["affected"] == 0
    counts = run("--counts-only", source="orders=[102]")
    assert "queries" not in counts and "orders" not in json.dumps(counts)
    for source in ('orders=[101]', 'orders=["102"]', 'orders=[987]', 'missing=[1]'):
        run(source=source, code=2)
    run("--max-rows", "1", code=2)
    run("--html", html, code=2)
    for query in ("DELETE FROM orders", "SELECT random() AS id", "SELECT id FROM orders; SELECT 1",
                  "SELECT 1 AS id FROM orders", "SELECT * FROM overview", "SELECT id FROM missing"):
        manifest.write_text(json.dumps({"queries":[{"name":"bad", "key":["id"], "sql":query}]}))
        run(code=2)
    assert saved == state.read_bytes()
    manifest.write_bytes(original.replace(b"amount > 0", b"amount >= 0"))
    revised = run()
    assert revised["reused"] == 1 and revised["affected"] == 3
    assert all(r["status"] == "redefined" for r in revised["queries"][:3])
    nodes = json.loads(original)["queries"]
    manifest.write_text(json.dumps({"queries":nodes[:-1]}))
    assert run()["removed"] == ["tags"]
    nodes = [nodes[0], dict(name="volume", key=["id"], sql="SELECT 1 AS id, count(*) AS n FROM amounts")]
    manifest.write_text(json.dumps({"queries":nodes}))
    assert run()["queries"][1]["inputs"] == ["amounts"]
    nodes[0]["sql"] += " AND amount > 600"
    manifest.write_text(json.dumps({"queries":nodes}))
    assert run()["queries"][1]["delta"]["columns"] == {"n": 1}
    cte = "WITH s AS (SELECT region, amount FROM orders) SELECT region, sum(amount) AS sales FROM s GROUP BY region"
    manifest.write_text(json.dumps({"queries":[dict(name="totals", key=["region"], sql=cte)]}))
    assert run()["queries"][0]["inputs"] == ["orders"]
    with closing(sqlite3.connect(db)) as con:
        con.executescript("""
          CREATE TABLE shipping(zone TEXT, id INTEGER, fee INTEGER, PRIMARY KEY(zone,id)) WITHOUT ROWID;
          INSERT INTO shipping VALUES('AA',1,NULL),('BB',1,12);
        """)
    manifest.write_text(json.dumps({"queries":[dict(name="fees", key=["zone","id"], sql="SELECT * FROM shipping")]}))
    assert run()["executed"] == 1
    assert run()["reused"] == 1
    fee = run(source='shipping=["AA",1]')
    assert fee["changed_cells"] == 1 and fee["queries"][0]["delta"]["removed"] == 1
    for content in (b"not a checkpoint", saved[:-2]):
        state.write_bytes(content)
        run(code=2)
        assert content == state.read_bytes()

    # All retained ids are sparse. The two scan strategies must agree, even
    # when only a subset of physical table keys belong to the focused group.
    ledger = folder / "ledger.sqlite"
    with closing(sqlite3.connect(ledger)) as con:
        con.executescript("""
            CREATE TABLE ledger(seq INTEGER PRIMARY KEY, marked INTEGER NOT NULL);
            WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<1024)
            INSERT INTO ledger SELECT i*3, i IN (200,513,1021) FROM n;
        """)
    args = [exe,"audit","--db",ledger,"--key","id","--focus","[1]","--lineage","--column","total",
            "--explain","--trace-rows","8","--screen-budget","127","--depth","1","--worlds","1",
            "--show-keys","--before",ROOT/"examples/screen-before.sql","--after",ROOT/"examples/screen-after.sql"]
    def audit(cap):
        return json.loads(subprocess.check_output(args+["--candidate-pool", str(cap)],timeout=30))
    assert audit(1024) == audit(4194304)
    assert audit(262145)["lineage"]["explanation"]["minimum_size"] == 3
    print("PASS checkpoint reuse, updates, source impacts, failure recovery and sparse integer pools")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without optimization")
    with TemporaryDirectory() as directory:
        exercise(Path(sys.argv[1]).resolve(), Path(directory))
