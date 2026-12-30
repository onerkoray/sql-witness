"""Sparse interaction benchmark shared by SQLite and PostgreSQL."""
from contextlib import closing
from math import comb, isclose, log, sqrt
from pathlib import Path
import json
import sqlite3
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
FLAGS = ["--key", "id", "--focus", "[1]", "--lineage", "--explain",
         "--column", "total", "--trace-rows", "10", "--depth", "1",
         "--candidate-pool", "8192", "--screen-budget", "95",
         "--explain-budget", "175", "--shapley-samples", "1024",
         "--shapley-seed", "2026", "--shapley-bound", "32", "--show-keys"]
MARKS = {1777, 5321, 8189}


def exercise(run, html, retained=10):
    a, b = [(ROOT / f"examples/screen-{side}.sql").read_text(encoding="utf-8")
            for side in ("before", "after")]
    flags = FLAGS.copy()
    ordered = sum(comb(retained, size) for size in (1, 2, 3))
    flags[flags.index("--trace-rows")+1] = str(retained)
    flags[flags.index("--explain-budget")+1] = str(ordered)
    start = time.perf_counter()
    graph = run(a, b, *flags, "--html", html)["lineage"]
    elapsed = round((time.perf_counter()-start)*1000, 2)
    screen = graph["screening"]
    assert screen["pool"] == 8192 and screen["retained"] == retained
    assert screen["narrowed"] and screen["probes"] <= 95 and screen["rejected"] == 0
    keys = [r["id"][0] for r in graph["sources"]]
    assert len(set(keys)) == retained and MARKS <= set(keys)
    e = graph["explanation"]
    assert e["examined"] == ordered and not e["exhaustive"] and e["ties_complete"]
    assert e["minimum_size"] == 3 and e["minimum_count"] == 1 and e["replayed"]
    assert {keys[i] for i in e["solutions"][0]["sources"]} == MARKS
    assert e["attribution"] == "sampled_shapley"
    assert e["sampling"]["permutations"] == 1024
    assert e["sampling"]["additional_masks"] <= 2**retained-1-ordered
    assert e["baseline_gap"] == "30" and e["residual_gap"] == "0"
    total = 0
    estimates = {}
    # A marked row is pivotal exactly when it is the first of three removed.
    # All the other rows only change COUNT(*) equally on both sides.
    width = 32 * sqrt(2*log(40)/1024)
    for row in e["records"]:
        key = keys[row["source"]]
        assert row["direct"]["gap"] == "30"
        assert "gap_share" not in row and "shapley" not in row
        point = row["estimate"]["gap_share"]
        mean = point["mean"]
        lo, hi = point["interval"]
        assert isclose(hi-lo, 2*width)
        assert row["estimate"]["shapley"][0]["mean"] == 1
        assert row["estimate"]["shapley"][1]["mean"] == 1+mean
        if key in MARKS:
            assert row["responsibility"] == "1/3" and lo <= 10 <= hi
            estimates[str(key)] = point
        else:
            assert mean == 0 and row["responsibility"] is None
        total += mean
    assert isclose(total, 30)
    return dict(pool=8192, retained=retained, group_probes=screen["probes"], minimum=3,
                ordered_masks=ordered, space=2**retained-1,
                estimates=estimates, sampling=e["sampling"], elapsed_ms=elapsed)


def sqlite(exe, retained=10):
    with tempfile.TemporaryDirectory() as temp:
        folder = Path(temp)
        db = folder / "screen.sqlite"
        with closing(sqlite3.connect(db)) as con:
            con.executescript((ROOT/"examples/screen.sql").read_text(encoding="utf8"))
        original = db.read_bytes()

        def run(a, b, *flags):
            files = [folder/"a.sql", folder/"b.sql"]
            for f, sql in zip(files, [a,b]):
                f.write_text(sql, encoding="utf8")
            return json.loads(subprocess.check_output(
                [exe, "audit", "--db", db, "--before", files[0], "--after", files[1],
                 "--worlds", "1", *flags], timeout=90))

        html = folder/"screen.html"
        report = exercise(run, html, retained)
        assert db.read_bytes() == original
        report.update(source_unchanged=True, database="SQLite",
                      engine=subprocess.check_output([exe,"--version"],text=True).strip())
        if retained in (10,16):
            name = "Screen-Wide" if retained == 16 else "Screen"
            (ROOT/f"SQL-Witness-{name}.html").write_bytes(html.read_bytes())
        return report


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O")
    print(json.dumps(sqlite(Path(sys.argv[1]).resolve(),16 if "--wide" in sys.argv else 10),indent=2))
