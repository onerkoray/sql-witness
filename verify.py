"""SQL Witness release checks. Run with python -B verify.py path/to/sql-witness[.exe]."""
from collections import Counter
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter
import argparse
import json
import platform
import random
import secrets
import sqlite3
import subprocess
import statistics

ROOT = Path(__file__).resolve().parent


def run(*args, code=0):
    process = subprocess.run([EXE, *args, "--json"], cwd=ROOT, capture_output=True, timeout=90)
    if process.returncode != code:
        raise RuntimeError((args, process.returncode, process.stderr.decode(errors="replace")))
    if code == 2:
        assert not process.stdout
        return None
    return json.loads(process.stdout)


def oracle(data):
    values = [n for key, n in data]
    return dict(count=len(values), sum=str(sum(values)), min=min(values, default=None),
                max=max(values, default=None))


def compare_export(tmp):
    rng = random.Random(9715)
    groups = {}
    path = tmp / "pairs.jsonl"
    counts = [0, 0]
    with path.open("w", encoding="utf-8") as out:
        for g in range(2000):
            a = [(rng.randint(1, 8), rng.randint(-20, 20)) for _ in range(rng.randint(2, 19))]
            b = a.copy()
            match g % 6:
                case 0:
                    rng.shuffle(b)
                case 1:
                    b[0] = (100, a[0][1])
                case 2:
                    b.pop()
                case 3:
                    b.clear()
                case 4:
                    b.extend([a[1], a[1]])
                case 5:
                    a.clear()
            groups[g] = a, b
            for side, rows in enumerate([a, b]):
                for key, amount in rows:
                    print(json.dumps([("before", "after")[side], g, key, amount]), file=out)
                counts[side] += len(rows)
        print(json.dumps(["end", *counts]), file=out)
    result = run("replay", "--input", path, "--limit", "100", "--show-keys")
    changes = {v["group_key"]: v for v in result["findings"]}
    assert len(changes) + result["unchanged"] == len(groups)
    for g, (a, b) in groups.items():
        if Counter(a) == Counter(b):
            assert g not in changes
            continue
        group = changes.pop(g)
        assert group["before"] == oracle(a) and group["after"] == oracle(b)
        assert group["status"] == ("summary_changed" if oracle(a) != oracle(b) else "contribution_changed")
        left, right = Counter(a), Counter(b)
        expected = sorted((k, v, left[k, v], right[k, v]) for k, v in set(a+b) if left[k, v] != right[k, v])
        assert expected == [(c["row_id"], c["value"], c["before"], c["after"]) for c in group["changes"]]
    assert not changes
    return {"seed": 9715, "groups": len(groups), "input_rows": counts}


def probes(tmp):
    path = tmp / "trials.sqlite"
    sql1, sql2 = tmp / "a.sql", tmp / "b.sql"
    args = ["check", "--db", path, "--before", sql1, "--after", sql2,
            "--probe", "orders.id.amount", "--show-keys"]
    tests = 0
    with closing(sqlite3.connect(path)) as db:
        db.execute("CREATE TABLE orders(id TEXT PRIMARY KEY, amount INTEGER CHECK(amount<=500))")
        db.execute("INSERT INTO orders VALUES ('İstanbul',500)")
        db.commit()
        for threshold in range(486, 514):
            a = f"SELECT 1 group_key,id row_id,amount value FROM orders WHERE amount>={threshold}"
            b = a.replace(">=", ">")
            sql1.write_text(a, encoding="utf-8")
            sql2.write_text(b, encoding="utf-8")
            before = path.read_bytes()
            result = run(*args)["probe"]
            assert before == path.read_bytes()
            expected = {500: "already_different", 499: "verified"}.get(threshold, "not_found")
            assert result["status"] == expected
            if threshold != 500:
                assert result["skipped"] == 1 and result["evaluated"] == 1
            if threshold == 499:
                w = result["witness"]
                assert w["row_id"] == "İstanbul" and w["replacement"] == 499
                assert w["before"]["count"] == 1 and w["after"]["count"] == 0
            tests += 1
        db.execute("CREATE TRIGGER side_effect AFTER UPDATE ON orders BEGIN DELETE FROM orders; END")
        db.commit()
        run(*args, code=2)
        assert db.execute("SELECT amount FROM orders").fetchall() == [(500,)]
    return {"threshold_cases": tests, "trigger_rejected": True}


def workload(tmp):
    path = tmp / "load.sqlite"
    sql1, sql2 = tmp / "a.sql", tmp / "b.sql"
    with closing(sqlite3.connect(path)) as db:
        db.execute("CREATE TABLE facts(id INTEGER PRIMARY KEY, n INTEGER NOT NULL)")
        db.executemany("INSERT INTO facts VALUES (?,?)", ((i, i % 211) for i in range(100000)))
        db.commit()
    query = "SELECT id%100 group_key, id row_id, n value FROM facts"
    sql1.write_text(query, encoding="utf-8")
    sql2.write_text(query + " ORDER BY id DESC", encoding="utf-8")
    times = []
    for _ in range(5):
        start = perf_counter()
        result = run("check", "--db", path, "--before", sql1, "--after", sql2)
        times.append(round(1000 * (perf_counter() - start), 1))
        assert result["unchanged"] == 100 and not result["findings"]
    return {"rows_per_side": 100000, "wall_ms": times, "median_ms": statistics.median(times)}


def load_limit(tmp):
    path = tmp / "limit.sqlite"
    with closing(sqlite3.connect(path)) as db:
        db.execute("CREATE TABLE facts(id INTEGER PRIMARY KEY)")
        db.execute("""WITH RECURSIVE nums(n) AS (VALUES(1) UNION ALL
                      SELECT n+1 FROM nums WHERE n<1000000)
                      INSERT INTO facts SELECT n FROM nums""")
        db.commit()
    sql1, sql2 = tmp / "a.sql", tmp / "b.sql"
    sql1.write_text("SELECT id%100 group_key, id row_id, id value FROM facts", encoding="utf-8")
    sql2.write_text("SELECT id%100 group_key, id row_id, id+(id=1000000) value FROM facts", encoding="utf-8")
    args = ["check", "--db", path, "--before", sql1, "--after", sql2]
    start = perf_counter()
    r = run(*args, "--show-keys", "--fail-on", "any", code=1)
    elapsed = round(1000 * (perf_counter() - start), 1)
    assert r["unchanged"] == 99 and r["summary_changed"] == 1
    assert r["findings"][0]["changes"][0]["row_id"] == 1000000
    run(*args, "--max-rows", "999999", code=2)
    return {"rows_per_side": 1000000, "changed_id": 1000000,
            "wall_ms": elapsed, "partial_comparison_rejected": True}


def wal_and_overflow(tmp):
    p = tmp / "ledger.sqlite"
    a, b = tmp / "a.sql", tmp / "b.sql"
    a.write_text("SELECT 1 group_key,id row_id,n value FROM t", encoding="utf-8")
    b.write_text("SELECT 1 group_key,id row_id,n value FROM t WHERE n=9223372036854775807", encoding="utf-8")
    with closing(sqlite3.connect(p)) as db:
        assert db.execute("PRAGMA journal_mode=WAL").fetchone()[0] == "wal"
        db.execute("CREATE TABLE t(id INTEGER PRIMARY KEY, n INTEGER)")
        db.execute("INSERT INTO t VALUES(1,9223372036854775807)")
        db.commit()
        db.execute("UPDATE t SET n=0 WHERE id=1")
        r = run("check", "--db", p, "--before", a, "--after", b, "--probe", "t.id.n")
        db.rollback()
        assert r["probe"]["skipped"] == 1
        w = r["probe"]["witness"]
        assert w["original"] == 2**63 - 1 and w["replacement"] == 2**63 - 2
        assert db.execute("SELECT n FROM t").fetchone()[0] == 2**63 - 1
    return {"uncommitted_update_excluded": True, "overflow_skipped": True}


def pg_export(tmp, bindir):
    # No daemon, listener, user database or stored login. The cluster is disposable.
    data = tmp / "fresh"
    pw = tmp / "init.txt"
    pw.write_text(secrets.token_urlsafe(32) + "\n", encoding="ascii")
    proc = subprocess.run([bindir / "initdb", "-D", data, "-A", "scram-sha-256", "--pwfile", pw,
                           "--no-sync", "--no-locale", "-E", "UTF8"], capture_output=True, timeout=60)
    pw.unlink()
    if proc.returncode:
        raise RuntimeError(proc.stderr.decode(errors="replace"))
    export = tmp / "export.csv"
    query = " ".join(x for x in (ROOT / "examples/postgres.sql").read_text(encoding="utf-8").splitlines()
                     if not x.startswith("--")).strip().rstrip(";")
    command = "COPY (" + query + ") TO '" + export.as_posix().replace("'", "''") + "' WITH (FORMAT CSV);\n"
    proc = subprocess.run([bindir / "postgres", "--single", "-D", data, "-c", "exit_on_error=on", "postgres"],
                          input=command.encode(), capture_output=True, timeout=60)
    if proc.returncode or not export.exists():
        raise RuntimeError((proc.stderr + proc.stdout).decode(errors="replace"))
    import csv
    out = tmp / "pg.jsonl"
    with export.open(encoding="utf-8", newline="") as f:
        out.write_text("\n".join(r[0] for r in csv.reader(f)), encoding="utf-8")
    assert run("replay", "--input", out, "--show-keys") == run("demo", "--show-keys")
    return subprocess.check_output([bindir / "postgres", "--version"]).decode().strip()


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Run without -O so assertions are active")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("--pg-bin", type=Path)
    parser.add_argument("--atlas", type=Path)
    parser.add_argument("--stress", action="store_true")
    options = parser.parse_args()
    EXE = options.exe.resolve(strict=True)
    result = {"engine": subprocess.check_output([EXE, "--version"]).decode().strip(),
              "platform": platform.system() + " " + platform.machine()}
    with TemporaryDirectory() as directory:
        tmp = Path(directory)
        result["oracle"] = compare_export(tmp)
        result["probe"] = probes(tmp)
        result["workload"] = workload(tmp)
        result["wal"] = wal_and_overflow(tmp)
        if options.stress:
            result["large"] = load_limit(tmp)
        if options.atlas:
            a = run("check", "--db", options.atlas.resolve(), "--before", "examples/atlas-before.sql",
                    "--after", "examples/atlas-after.sql", "--limit", "0")
            assert (a["unchanged"], a["summary_changed"], a["contribution_changed"]) == (0, 1553, 404)
            result["atlas"] = [a["unchanged"], a["summary_changed"], a["contribution_changed"]]
        if options.pg_bin:
            result["postgres_export"] = pg_export(tmp, options.pg_bin.resolve())
    print(json.dumps(result, indent=2))
