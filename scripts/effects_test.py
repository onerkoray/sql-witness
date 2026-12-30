"""Independent checks on SQLite and a disposable PostgreSQL cluster."""
from contextlib import closing
from pathlib import Path
import json
import sqlite3
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def example(name):
    return (ROOT / "examples" / name).read_text(encoding="utf-8")


def exercise(run, folder, pg, publish=False):
    flags = ["--key","id","--lineage","--focus","[2]","--trace-rows","2",
             "--all-effects","--limit","1","--depth","1"]
    html = folder / "effects-report.html"
    left, right = [example(f"effects-{side}.sql") for side in ("before","after")]
    def check(*extra):
        return run(left, right, *flags, "--column","balance","--vary","entries.amount=125",*extra)
    report = check("--show-keys","--html",html)
    g = report["lineage"]
    assert g["discovery"][0]["subqueries"] == 1 and g["discovery"][1]["windows"] == 1
    assert g["prioritized"] == 2 and not g["candidate_truncated"]
    assert [x["display"] for x in g["cells"][0]["baseline"]] == ["150","150"]
    assert len(g["record_effects"]) == 4
    for event in g["record_effects"]:
        source = g["sources"][event["source"]]["id"][0]
        assert source in (1,2) and event["valid"]
        update = event["action"]=="update"
        assert update or event["action"]==("exclude" if pg else "delete")
        if update:
            assert event["field"]=="amount" and event["replacement"]=="125"
        amounts = {1:100,2:50,3:30,4:40,5:10}
        changed = amounts.copy()
        if update:
            changed[source]=125
        else:
            del changed[source]
        for i, side in enumerate(event["changes"]):
            def cells(data):
                result = {}
                for n, v in data.items():
                    prior = [x for j,x in data.items() if j<=n]
                    result[(n,"balance")] = str(sum(prior[-2:] if i else prior))
                    result[(n,"amount")] = str(v)
                return result
            a,b = cells(amounts),cells(changed)
            expected = {k:(a.get(k),b.get(k)) for k in a.keys()|b.keys() if a.get(k)!=b.get(k)}
            actual = {(json.loads(c["key"])[0],c["column"]):(c["before"].get("display"),c["after"].get("display")) for c in side}
            assert len(actual)==len(side) and actual==expected, (event,expected)
    private = check()["lineage"]["record_effects"]
    assert all("replacement" not in e for e in private)
    assert all("key" not in c and "display" not in c["before"] and "display" not in c["after"]
               for e in private for side in e["changes"] for c in side)
    counts = check("--counts-only")
    assert counts["affected_cells"] == sum(len(side) for e in private for side in e["changes"])
    assert counts["affected_sources"]==2 and counts["record_trials"]==4
    direct = run(left, right, "--lineage","--all-effects","--source","entries=[4]",
                 "--key","id","--vary","entries.amount=65","--limit","0","--show-keys")["lineage"]
    assert not direct["cells"] and [s["id"] for s in direct["sources"]]==[[4]]
    update, = [e for e in direct["record_effects"] if e["action"]=="update"]
    assert [len(side) for side in update["changes"]]==[3,3]
    assert {c["key"] for c in update["changes"][0]}=={"[4]","[5]"}
    a,b = [example(f"membership-{side}.sql") for side in ("before","after")]
    sets = folder / "sets-report.html"
    graph = run(a,b,*flags,"--column","amount","--show-keys","--html",sets)["lineage"]
    assert graph["discovery"][0]["intersects"]==1 and graph["discovery"][1]["excepts"]==1
    assert all(d["matched"]==2 and len(d["sources"])==2 for d in graph["discovery"])
    assert {s["id"][0] for s in graph["sources"]}=={2,81}
    event, = [e for e in graph["record_effects"] if graph["sources"][e["source"]]["id"]==[81]]
    removed,added = [x[0] for x in event["changes"]]
    assert removed["before"]["display"]=="50" and not removed["after"]["present"]
    assert not added["before"]["present"] and added["after"]["display"]=="50"
    # Identical negative results. Removing a blocker exposes an unseen key.
    negative = """SELECT e.id,e.amount FROM entries e WHERE NOT EXISTS
        (SELECT 1 FROM holds h WHERE h.entry_id=e.id AND h.amount=e.amount)"""
    hidden = run(b,negative,*flags,"--column","amount","--show-keys")["lineage"]
    assert all(not o["present"] for o in hidden["cells"][0]["baseline"])
    assert all(len(es)==1 and es[0]["result"]["display"]=="50" for es in hidden["cells"][0]["effects"])
    for op in ["IN","NOT IN"]:
        membership = f"""SELECT e.id,e.amount FROM entries e WHERE e.id {op}
            (SELECT h.entry_id FROM holds h WHERE h.amount=e.amount)"""
        line = run(membership,membership,*flags,"--column","amount","--show-keys")["lineage"]
        assert {s["id"][0] for s in line["sources"]}=={2,81}
    if publish:
        suffix = "-Postgres" if pg else ""
        for path, kind in [(html,"Effects"),(sets,"Sets")]:
            (ROOT/f"SQL-Witness-{kind}{suffix}.html").write_bytes(path.read_bytes())
    return {"record_trials":4,"affected_cells":counts["affected_cells"],"membership":True,
            "correlated":True,"redaction":True,"missing_target":True}


def sqlite(exe, publish=True, run_root=ROOT):
    with tempfile.TemporaryDirectory() as name:
        folder = Path(name)
        db = folder/"entries.sqlite"
        with closing(sqlite3.connect(db)) as conn:
            conn.executescript((run_root/"examples/effects.sql").read_text(encoding="utf-8"))
        original = db.read_bytes()
        def run(a,b,*flags):
            paths = [folder/"a.sql",folder/"b.sql"]
            for path,sql in zip(paths,[a,b]):
                path.write_text(sql,encoding="utf-8")
            return json.loads(subprocess.check_output([exe,"audit","--db",db,"--worlds","1",
                    "--before",paths[0],"--after",paths[1],*flags],timeout=20))
        result = exercise(run,folder,False,publish)
        assert db.read_bytes()==original
        # A direct update must reach the last key even when the forward view
        # is capped at a single cell. Compare every key, not just the count.
        n = 10000
        with closing(sqlite3.connect(db)) as conn:
            conn.execute("CREATE TABLE stream(id INTEGER PRIMARY KEY,amount INTEGER)")
            with conn:
                conn.executemany("INSERT INTO stream VALUES(?,1)", ((i,) for i in range(1,n+1)))
        initial = db.read_bytes()
        running = "SELECT id,SUM(amount) OVER (ORDER BY id ROWS UNBOUNDED PRECEDING) AS total FROM stream"
        rolling = running.replace("UNBOUNDED","2")
        line = run(running,rolling,"--key","id","--lineage","--all-effects","--source","stream=[1]",
                   "--vary","stream.amount=2","--limit","1","--show-keys")["lineage"]
        assert line["truncated"] and len(line["cells"])==1
        edit, = [e for e in line["record_effects"] if e["action"]=="update"]
        for side, size in zip(edit["changes"],[n,3]):
            assert len(side)==size
            for i,c in enumerate(side,1):
                assert c["key"]==f"[{i}]" and c["column"]=="total"
                assert c["before"]["display"]==str(i) and c["after"]["display"]==str(i+1)
        assert db.read_bytes()==initial
        result["update_cells_by_query"] = [len(side) for side in edit["changes"]]
        result.update(engine=subprocess.check_output([exe,"--version"],text=True).strip(),source_unchanged=True)
        return result


if __name__=="__main__":
    if not __debug__:
        raise SystemExit("Run without -O")
    print(json.dumps(sqlite(Path(sys.argv[1]).resolve()),indent=2))
