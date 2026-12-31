"""Verify a day of simulated one-second measurements against an independent sum."""
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
import json
import sqlite3
import subprocess
import sys
import time

START = 1_767_225_600_000
HOUR = 3_600_000


def exercise(exe):
    with TemporaryDirectory() as temp:
        db = Path(temp) / "day.sqlite"
        with closing(sqlite3.connect(db)) as con:
            con.executescript("""
                PRAGMA application_id=0x53575131;
                CREATE TABLE measurements(seq INTEGER PRIMARY KEY, time_ms INTEGER, kind TEXT, report TEXT);
                CREATE INDEX history_time ON measurements(time_ms);
            """)
            expected = []
            for hour in range(24):
                rows = []
                sums = dict(events=0, transactions=0, cells=0, alerts=0)
                for offset in range(3600):
                    i = hour*3600+offset
                    n = (i*13)%31
                    entry = dict(events=n, transactions=int(n>0), changed_cells=n%5,
                                 poll_ms=2+i%7, wal_distance_bytes=n*32)
                    alert = n>=25
                    sums["events"] += n
                    sums["transactions"] += int(n>0)
                    sums["cells"] += n%5
                    sums["alerts"] += int(alert)
                    rows.append((START+i*1000,"impact" if alert else "idle" if n==0 else "change",
                                 json.dumps(entry)))
                con.executemany("INSERT INTO measurements(time_ms,kind,report) VALUES(?,?,?)",rows)
                expected.append(sums)
            con.commit()
        started = time.monotonic()
        output = json.loads(subprocess.check_output([exe,"pg-history","--history",db,
            "--from-ms",str(START),"--to-ms",str(START+24*HOUR),"--bucket-ms",str(HOUR)],timeout=60))
        elapsed = round((time.monotonic()-started)*1000,2)
        totals = output["totals"]
        assert totals["samples"]==86400 and totals["max_poll_ms"]==8 and totals["max_wal_bytes"]==960
        for i,(bins,row) in enumerate(zip(output["buckets"],expected,strict=True)):
            assert bins["time_ms"]==START+i*HOUR and bins["samples"]==3600
            for key,value in row.items():
                assert value==bins[key]
        for key in expected[0]:
            assert totals[key]==sum(row[key] for row in expected)
        assert output["first_ms"]==START and output["last_ms"]==START+24*HOUR-1000
        return dict(engine=subprocess.check_output([exe,"--version"],text=True).strip(),
                    scope="generated_history",samples=86400,buckets=24,elapsed_ms=elapsed,
                    independent_sums_equal=True)


if __name__=="__main__":
    if not __debug__:
        raise SystemExit("Run without optimization")
    print(json.dumps(exercise(Path(sys.argv[1]).resolve()),indent=2))
