"""Local qualification only. No network or external database configuration."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import sqlite3
import statistics
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
FLAGS = ["--key","level_no","--column","total","--lineage","--focus","[1]",
         "--trace-rows","5","--depth","2","--focus-only","--show-keys","--max-rows","1"]

def validate_tree(report, method):
    line = report["lineage"]
    assert line["method"] == method and line["prioritized"] == 5
    assert line["changed_effects"] == [0] and line["changed_paths"] == ["total"]
    assert line["tested"] == 15 and line["rejected"] == 0
    assert report["scope"] == "focus_only" and report["difference"]["unchanged"] == 1
    cell, = line["cells"]
    assert [r["display"] for r in cell["baseline"]] == ["300","300"]
    for i,expected in enumerate([{10:None,20:"180",30:"220"},{10:None,20:"110",30:"190",40:"230",50:"270"}]):
        plan = line["discovery"][i]
        assert plan["recursive_ctes"] == plan["grouped_windows"] == 1
        assert {line["sources"][j]["id"][0] for j in plan["sources"]} == set(expected)
        effects = cell["effects"][i]
        assert all(len(e["sources"])==1 for e in effects)
        assert {line["sources"][e["sources"][0]]["id"][0]:e["result"].get("display") for e in effects} == expected

COUNT = 100000


def check_partitions(run):
    # Compare against the ordinary window path with an equivalent numeric
    # partition expression. Two roots share the NULL partition.
    query = """SELECT parent_id AS area,id,CAST(SUM(SUM(amount)) OVER
        (PARTITION BY parent_id ORDER BY id ROWS 1 PRECEDING) AS BIGINT) AS total
        FROM units WHERE amount>0 OR id=60 GROUP BY parent_id,id"""
    control = query.replace("PARTITION BY parent_id", "PARTITION BY parent_id+0")
    for keys, focus, method, expected, value in [
        ("id", [70], "lookup", {10,70}, "1000"),
        ("id,area", [30,10], "key", {20,30}, "200")
    ]:
        g = run(query, control, "--key", keys, "--column", "total", "--focus", json.dumps(focus),
                "--focus-only", "--lineage", "--trace-rows", "2", "--depth", "1", "--show-keys")["lineage"]
        assert g["discovery"][0]["partition_filter"] == method
        assert "partition_filter" not in g["discovery"][1]
        assert not g["changed_effects"] and not g["rejected"] and g["tested"] == 2
        cell, = g["cells"]
        assert cell["effects"][0] == cell["effects"][1]
        assert [v["display"] for v in cell["baseline"]] == [value, value]
        for d in g["discovery"]:
            assert {g["sources"][j]["id"][0] for j in d["sources"]} == expected

DDL = """CREATE TABLE load_units(id INTEGER PRIMARY KEY, parent_id INTEGER, bucket INTEGER NOT NULL,
            zone INTEGER NOT NULL, amount INTEGER NOT NULL);
CREATE INDEX load_parent ON load_units(parent_id);
CREATE INDEX load_bucket ON load_units(zone, bucket);"""
UP = """WITH RECURSIVE chain(id,parent_id,total) AS (
    SELECT id,parent_id,amount FROM load_units WHERE id=100000
    UNION ALL
    SELECT p.id,p.parent_id,p.amount+c.total FROM chain c JOIN load_units p ON c.parent_id=p.id
) SELECT id,total FROM chain"""
ROLL = """SELECT bucket AS id, CAST(SUM(SUM(amount)) OVER (
    PARTITION BY zone ORDER BY bucket ROWS 1 PRECEDING) AS BIGINT) AS total
    FROM load_units GROUP BY zone,bucket HAVING COUNT(*)=4"""

def ancestors():
    n = COUNT
    while n:
        yield n
        n = (n+2)//4

def run_load(exe, folder, command, env, engine, baseline=None):
    rows = []
    def bucket_ids(*buckets):
        return {b * 4 + i for b in buckets for i in range(1, 5)}

    def total(ids):
        return str(sum(x % 97 + 1 for x in ids))

    cases = [
        ("recursive", UP, 1, set(ancestors())),
        ("grouped_window", ROLL, 24999, bucket_ids(24983, 24999))
    ]
    for name,sql,focus,expected in cases:
        # Removing any ancestor breaks the chain. In the grouped case,
        # losing a row removes its entire bucket via HAVING. If the previous
        # bucket disappears, the two-row frame reaches one bucket further.
        impacts = dict.fromkeys(expected)
        if name == "grouped_window":
            replacement = total(bucket_ids(24967, 24999))
            impacts.update(dict.fromkeys(bucket_ids(24983), replacement))
        query = folder / (name + ".sql")
        query.write_text(sql,encoding="utf-8")
        cmd = [exe,*command,"--before",query,"--after",query,"--key","id","--lineage",
               "--column","total","--focus",json.dumps([focus]),"--focus-only","--max-rows","1",
               "--show-keys","--trace-rows",str(len(expected)),"--depth","1"]
        def once(_, binary=exe):
            start = time.perf_counter()
            p = subprocess.run([binary,*cmd[1:]],env=env,capture_output=True,timeout=60)
            wall = (time.perf_counter()-start)*1000
            assert p.returncode == 0, (name,p.returncode,p.stderr.decode(errors="replace")[:250])
            g = json.loads(p.stdout)["lineage"]
            if binary == exe and name == "grouped_window":
                assert all(d["partition_filter"] == "lookup" for d in g["discovery"])
            assert g["tested"] == g["prioritized"] == len(expected) and not g["candidate_truncated"]
            assert not g["changed_effects"] and not g["rejected"]
            assert {s["id"][0] for s in g["sources"]} == expected
            cell, = g["cells"]
            assert [v["display"] for v in cell["baseline"]] == [total(expected)] * 2
            assert len(cell["effects"]) == 2
            for side in cell["effects"]:
                assert len(side) == len(expected) and all(len(e["sources"]) == 1 for e in side)
                observed = {g["sources"][e["sources"][0]]["id"][0]: e["result"].get("display") for e in side}
                assert observed == impacts, (name, observed, impacts)
            return round(wall,2)
        once(0)
        serial, control = [], []
        if baseline:
            once(0,baseline)
        for i in range(5):
            if baseline and i%2 == 0:
                control.append(once(i,baseline))
            serial.append(once(i))
            if baseline and i%2:
                control.append(once(i,baseline))
        with ThreadPoolExecutor(max_workers=2) as pool:
            start = time.perf_counter()
            parallel = list(pool.map(once, range(4)))
            elapsed = time.perf_counter()-start
        rows.append({"name":name,"focus":focus,"candidates":len(expected),"serial_ms":serial,
                     "serial_median_ms":round(statistics.median(serial),2),"parallel_ms":parallel,
                     "parallel_median_ms":round(statistics.median(parallel),2),
                     "parallel_max_ms":max(parallel),"throughput_per_second":round(4/elapsed,2)})
        if control:
            rows[-1]["control"] = {"engine":subprocess.check_output([baseline,"--version"],text=True).strip(),
                "serial_ms":control, "median_ms":statistics.median(control),
                "speedup":round(statistics.median(control)/statistics.median(serial),2)}
    return {"engine":subprocess.check_output([exe,"--version"],text=True).strip(),
            "database":engine,"platform":platform.platform(),"logical_cpus":os.cpu_count(),"rows":COUNT,
            "scope":"local_synthetic","concurrency":2,"warmups_per_case":1,"verified_runs":20,"workloads":rows}

def sqlite_run(exe, load, baseline):
    with tempfile.TemporaryDirectory() as temp:
        folder = Path(temp)
        db = folder / "units.sqlite"
        with closing(sqlite3.connect(db)) as conn:
            conn.executescript((ROOT/"examples/tree.sql").read_text(encoding="utf-8"))
        html = folder / "tree.html"
        args = ["audit","--db",db,"--worlds","1"]
        def run(a, b, *flags):
            paths = [folder/"left.sql", folder/"right.sql"]
            for path, sql in zip(paths, [a,b]):
                path.write_text(sql, encoding="utf-8")
            return json.loads(subprocess.check_output(
                [exe,*args,"--before",paths[0],"--after",paths[1],*flags],timeout=15))
        check_partitions(run)
        p = subprocess.run([exe,*args,"--before",ROOT/"examples/tree-before.sql",
            "--after",ROOT/"examples/tree-after.sql",*FLAGS,"--html",html,"--fail-on","lineage"],
            timeout=30,capture_output=True)
        assert p.returncode==1,p.stderr
        validate_tree(json.loads(p.stdout),"deletion")
        (ROOT/"SQL-Witness-Tree.html").write_bytes(html.read_bytes())
        if not load:
            return
        with closing(sqlite3.connect(db)) as conn:
            conn.executescript(DDL)
            with conn:
                conn.executemany("INSERT INTO load_units VALUES(?,?,?,?,?)",
                   ((n,(n+2)//4 or None,(n-1)//4,((n-1)//4)%16,n%97+1) for n in range(1,COUNT+1)))
                conn.execute("ANALYZE")
        initial = hashlib.sha256(db.read_bytes()).digest()
        metrics = run_load(exe,folder,args,None,"SQLite",baseline)
        assert initial == hashlib.sha256(db.read_bytes()).digest()
        metrics["source_unchanged"] = True
        (ROOT/"load-sqlite.json").write_text(json.dumps(metrics,indent=2)+"\n",encoding="utf-8")
        print(json.dumps(metrics))

if __name__=="__main__":
    if not __debug__:
        raise SystemExit("Run without -O")
    parser = argparse.ArgumentParser()
    parser.add_argument("exe",type=Path)
    parser.add_argument("--load",action="store_true")
    parser.add_argument("--baseline",type=Path)
    opts = parser.parse_args()
    sqlite_run(opts.exe.resolve(), opts.load, opts.baseline.resolve() if opts.baseline else None)
