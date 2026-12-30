"""Independent row-position oracle for window frames over two physical tables."""
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
import json
import sqlite3
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
ROWS = [701, 702, 703, 704, 705, 706, 707]
CASES = [
    ("UNBOUNDED PRECEDING", -100, 0),
    ("BETWEEN 2 PRECEDING AND 1 FOLLOWING", -2, 1),
    ("BETWEEN CURRENT ROW AND 2 FOLLOWING", 0, 2),
    ("BETWEEN 1 PRECEDING AND 1 PRECEDING", -1, -1),
    ("BETWEEN 1 FOLLOWING AND UNBOUNDED FOLLOWING", 1, 100),
    ("BETWEEN 2 FOLLOWING AND 3 FOLLOWING", 2, 3),
]

def frame(ids, target, lo, hi):
    pos = ids.index(target)
    return {n for i,n in enumerate(ids) if lo <= i-pos <= hi} | {target}

def exercise(exe):
    runs = checked = 0
    with TemporaryDirectory() as tmp:
        folder = Path(tmp)
        db = folder / "events.sqlite"
        with closing(sqlite3.connect(db)) as conn:
            with conn:
                for i,table in enumerate(["orders","refunds"]):
                    conn.execute(f"CREATE TABLE {table}(id INTEGER PRIMARY KEY, region TEXT, amount INTEGER)")
                    conn.executemany(f"INSERT INTO {table} VALUES(?,?,?)",
                                     [(x, "TR", x * 3) for x in ROWS[i::2]] + [(i, "GB", 1)])
        original = db.read_bytes()
        paths = [folder / "up.sql",folder / "down.sql"]
        for frame_sql,lo,hi in CASES:
            for path,direction in zip(paths,["ASC","DESC"]):
                path.write_text(f"""WITH movements(zone,seq,delta) AS (
                    SELECT region,id,amount FROM orders UNION ALL
                    SELECT region AS delta,id AS zone,-amount AS seq FROM refunds
                ), filtered AS (SELECT seq,delta,zone FROM movements WHERE delta <> 0),
                totals AS (SELECT seq, SUM(delta) OVER w AS running FROM filtered
                    WINDOW w AS (PARTITION BY zone ORDER BY seq {direction} ROWS {frame_sql}))
                SELECT seq AS k, running AS balance FROM totals""",encoding="utf-8")
            for target in [701,704,707]:
                out = json.loads(subprocess.check_output([
                    exe,"audit","--db",db,"--before",paths[0],"--after",paths[1],"--key","k",
                    "--lineage","--column","balance","--focus",json.dumps([target]),"--focus-only",
                    "--show-keys","--trace-rows","7","--depth","1","--worlds","1","--max-rows","1"
                ],timeout=30))
                line = out["lineage"]
                assert out["scope"] == "focus_only" and not line["candidate_truncated"]
                for stage,order in zip(line["discovery"],[ROWS, ROWS[::-1]]):
                    expected = frame(order,target,lo,hi)
                    actual = {line["sources"][idx]["id"][0] for idx in stage["sources"]}
                    assert actual == expected, (frame_sql,target,order,actual,expected)
                    assert (stage["selects"],stage["unions"],stage["windows"]) == (5,1,1)
                    checked += 1
                runs += 1
        assert db.read_bytes() == original
    return {"engine":subprocess.check_output([exe,"--version"],text=True).strip(),
            "comparisons":runs,"verified_frames":checked,"frame_shapes":len(CASES),
            "directions":["ASC","DESC"],"target_positions":["first","middle","last"],
            "source_unchanged":True}

if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O")
    print(json.dumps(exercise(Path(sys.argv[1]).resolve()),indent=2))
