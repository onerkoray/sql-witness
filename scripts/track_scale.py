"""Reproduce a bounded three-level DAG and an independent branch on SQLite."""
from argparse import ArgumentParser
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter
import json
import sqlite3
import subprocess


def exercise(exe, size):
    with TemporaryDirectory() as directory:
        folder = Path(directory)
        db, manifest, state = [folder / name for name in ("sales.sqlite", "queries.json", "data.swtrack")]
        with closing(sqlite3.connect(db)) as conn:
            conn.executescript(f"""
                CREATE TABLE sales(id INTEGER PRIMARY KEY, amount INTEGER NOT NULL);
                CREATE TABLE zones(id INTEGER PRIMARY KEY, name TEXT NOT NULL);
                INSERT INTO zones VALUES(1,'north'), (2,'south');
                WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM seq WHERE n<{size})
                INSERT INTO sales SELECT n, 100 FROM seq;
            """)
        queries = [
            ("by_zone", "zone", "SELECT id%128 AS zone, sum(amount) AS sales FROM sales GROUP BY id%128"),
            ("by_team", "team", "SELECT zone%8 AS team, sum(sales) AS revenue FROM by_zone GROUP BY zone%8"),
            ("dashboard", "id", "SELECT 1 AS id, sum(revenue) AS total FROM by_team"),
            ("directory", "id", "SELECT * FROM zones")
        ]
        manifest.write_text(json.dumps({"queries":[dict(name=name, key=[key], sql=sql)
                                                  for name, key, sql in queries]}))
        result = {"engine": subprocess.check_output([exe, "--version"], text=True).strip(),
                  "scope":"local_synthetic", "database":"SQLite", "sales_rows":size}
        for step in ("baseline", "unchanged", "one_update", "one_exclusion"):
            if step == "one_update":
                with closing(sqlite3.connect(db)) as conn:
                    conn.executescript(f"UPDATE sales SET amount=99 WHERE id={size}")
            mode = ["--source", f"sales=[{size}]"] if step == "one_exclusion" else ["--state",state]
            start = perf_counter()
            run = subprocess.check_output([exe,"track","--db",db,"--manifest",manifest,*mode],timeout=180)
            elapsed = round((perf_counter()-start)*1000, 2)
            report = json.loads(run)
            expected = {"baseline":(4,0,0), "unchanged":(0,4,0),
                        "one_update":(3,1,3), "one_exclusion":(3,0,3)}[step]
            assert (report["executed"], report["reused"], report["changed_cells"]) == expected, report
            if step.startswith("one"):
                assert [r["delta"]["columns"] for r in report["queries"]] == [
                    {"sales":1}, {"revenue":1}, {"total":1}, {}]
            result[step] = dict(elapsed_ms=elapsed, **{key:report[key] for key in
                               ("executed","reused","affected","changed_cells")})
        with closing(sqlite3.connect(db)) as conn:
            assert conn.execute("SELECT count(*),sum(amount) FROM sales").fetchone() == (size, size*100-1)
        result["checkpoint_bytes"] = state.stat().st_size
        return result


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without optimization")
    parser = ArgumentParser()
    parser.add_argument("exe", type=Path)
    parser.add_argument("--size", type=int, default=2000000)
    args = parser.parse_args()
    if not 1024 <= args.size <= 4194304:
        parser.error("Use 1024–4194304 records")
    print(json.dumps(exercise(args.exe.resolve(), args.size), indent=2))
