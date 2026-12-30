"""Local grouped window qualification. All fixtures are disposable."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from pathlib import Path
import hashlib
import json
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[1]
COUNT = 2_000_000
ZONES = 256
FOCUS = COUNT // 8
DDL = """CREATE TABLE scale_units(id INTEGER PRIMARY KEY, zone INTEGER NOT NULL,
    bucket INTEGER NOT NULL, amount INTEGER NOT NULL);"""
INDEX = """CREATE INDEX scale_cover ON scale_units(zone,bucket,amount);
    ANALYZE scale_units;"""
CHECK = "SELECT count(*),sum(id),sum(zone),sum(bucket),sum(amount) FROM scale_units"
QUERY = """SELECT zone, bucket AS slot, CAST(SUM(SUM(amount)) OVER (
    PARTITION BY zone ORDER BY bucket {direction} ROWS 1 PRECEDING) AS BIGINT) AS total
    FROM scale_units GROUP BY zone,bucket HAVING COUNT(*)=4"""


def members(bucket):
    return set(range(4*bucket+1, 4*bucket+5))


def total(*buckets):
    return str(sum(n%97+1 for b in buckets for n in members(b)))


def validate(g):
    assert g["tested"] == g["prioritized"] == 12 and g["changed_effects"] == [0]
    assert not g["candidate_truncated"] and not g["rejected"]
    ids = [s["id"][0] for s in g["sources"]]
    assert len(set(ids)) == 12
    cell, = g["cells"]
    for side, delta in enumerate([-ZONES, ZONES]):
        plan = g["discovery"][side]
        assert plan["partition_filter"] == "key" and plan["grouped_windows"] == 1
        expected = dict.fromkeys(members(FOCUS))
        expected.update(dict.fromkeys(members(FOCUS+delta), total(FOCUS, FOCUS+2*delta)))
        assert {ids[j] for j in plan["sources"]} == set(expected)
        assert cell["baseline"][side]["display"] == total(FOCUS, FOCUS+delta)
        effects = cell["effects"][side]
        assert len(effects) == 8 and all(len(e["sources"]) == 1 for e in effects)
        observed = {ids[e["sources"][0]]: e["result"].get("display") for e in effects}
        assert observed == expected, (observed, expected)


def measure(exe, folder, args, env, database, create_index, fingerprint):
    paths = [folder / "asc.sql", folder / "desc.sql"]
    for path, direction in zip(paths, ["ASC", "DESC"]):
        path.write_text(QUERY.format(direction=direction), encoding="utf-8")
    cmd = [exe, *args, "--before", paths[0], "--after", paths[1], "--key", "zone,slot",
           "--lineage", "--focus", json.dumps([FOCUS%ZONES, FOCUS]), "--focus-only",
           "--column", "total", "--trace-rows", "12", "--depth", "1", "--max-rows", "1", "--show-keys"]

    def once():
        start = time.perf_counter()
        proc = subprocess.run(cmd, env=env, capture_output=True, timeout=90)
        elapsed = (time.perf_counter()-start)*1000
        assert proc.returncode == 0, proc.stderr.decode(errors="replace")[:400]
        report = json.loads(proc.stdout)
        assert report["scope"] == "focus_only"
        validate(report["lineage"])
        return round(elapsed, 2)

    def serial():
        original = fingerprint()
        once()
        samples = [once() for _ in range(3)]
        assert fingerprint() == original
        return {"ms": samples, "median_ms": statistics.median(samples)}

    plain = serial()
    create_index()
    indexed = serial()
    original = fingerprint()
    batches = []
    for workers in [4, 8]:
        gate = threading.Barrier(workers, timeout=30)

        def worker():
            gate.wait()
            return once()

        with ThreadPoolExecutor(max_workers=workers) as pool:
            start = time.perf_counter()
            jobs = [pool.submit(worker) for _ in range(workers*2)]
            samples = [j.result() for j in jobs]
            duration = time.perf_counter()-start
        batches.append({"workers": workers, "ms": samples, "median_ms": round(statistics.median(samples), 2),
                        "max_ms": max(samples), "requests_per_second": round(len(samples)/duration, 2)})
    assert fingerprint() == original
    result = {"engine": subprocess.check_output([exe,"--version"],text=True).strip(),
              "database": database, "scope": "local_synthetic", "rows": COUNT,
              "groups": COUNT//4, "partitions": ZONES, "focus": [FOCUS%ZONES,FOCUS],
              "verified_runs": 8+sum(len(b["ms"]) for b in batches), "source_unchanged": True,
              "candidates": 12, "primary_only": plain, "indexed": indexed, "parallel": batches}
    label = "sqlite" if database == "SQLite" else "postgres"
    (ROOT / f"scale-{label}.json").write_text(json.dumps(result, indent=2)+"\n", encoding="utf-8")
    return result


def postgres(exe, folder, args, env, version, admin):
    admin(DDL + f"""
        INSERT INTO scale_units
        SELECT n,((n-1)/4)%{ZONES},(n-1)/4,n%97+1 FROM generate_series(1,{COUNT}) AS t(n);
        ANALYZE scale_units;
        GRANT SELECT ON scale_units TO witness_reader;""")
    return measure(exe, folder, args, env, version, lambda: admin(INDEX), lambda: admin(CHECK))


def sqlite(exe):
    with tempfile.TemporaryDirectory() as temp:
        folder = Path(temp)
        db = folder / "scale.sqlite"
        with closing(sqlite3.connect(db)) as conn:
            conn.executescript(DDL)
            with conn:
                conn.executemany("INSERT INTO scale_units VALUES(?,?,?,?)",
                                 ((n, ((n-1)//4)%ZONES, (n-1)//4, n%97+1) for n in range(1, COUNT+1)))
                conn.execute("ANALYZE")
        def create_index():
            with closing(sqlite3.connect(db)) as conn:
                conn.executescript(INDEX)
        return measure(exe, folder, ["audit", "--db", db, "--worlds", "1"], None, "SQLite",
                       create_index, lambda: hashlib.sha256(db.read_bytes()).digest())


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O")
    print(json.dumps(sqlite(Path(sys.argv[1]).resolve())))
