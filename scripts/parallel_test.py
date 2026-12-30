"""Compare full serial and parallel JSON outputs with the same seeded workload."""
from argparse import ArgumentParser
from contextlib import closing
from hashlib import sha256
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory
from time import perf_counter
import json
import sqlite3
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def exercise(exe, size, repeats, report):
    marks = [size // 5, size // 2 + 1, size - 3]
    with TemporaryDirectory() as directory:
        db = Path(directory) / "ledger.sqlite"
        with closing(sqlite3.connect(db)) as con:
            con.executescript("""
                CREATE TABLE ledger(seq INTEGER PRIMARY KEY, marked INTEGER NOT NULL);
                WITH RECURSIVE numbers(n) AS (
                  SELECT 1 UNION ALL SELECT n+1 FROM numbers WHERE n < %d
                )
                INSERT INTO ledger SELECT n, n IN (%d,%d,%d) FROM numbers;
            """ % (size, *marks))
        original = sha256(db.read_bytes()).digest()
        flags = [exe, "audit", "--db", db, "--key", "id", "--focus", "[1]",
                 "--before", ROOT/"examples/screen-before.sql", "--after", ROOT/"examples/screen-after.sql",
                 "--lineage", "--column", "total", "--explain", "--trace-rows", "10",
                 "--candidate-pool", str(size), "--screen-budget", "127", "--depth", "1",
                 "--worlds", "1", "--explain-budget", "175", "--shapley-samples", "256",
                 "--shapley-bound", "32", "--shapley-seed", "2026", "--show-keys"]
        if size > 262144:
            flags += ["--timeout-seconds","1100"]
        times = {1: [], 4: []}
        reference = None
        for turn in range(repeats):
            for workers in ([1, 4] if turn % 2 == 0 else [4, 1]):
                command = flags + ["--scan-workers", str(workers)]
                start = perf_counter()
                data = json.loads(subprocess.check_output(command, timeout=1200))
                times[workers].append(round((perf_counter()-start)*1000, 2))
                graph = data["lineage"]
                assert graph.pop("scan_workers") == workers
                assert graph["screening"]["pool"] == size and graph["screening"]["retained"] == 10
                exp = graph["explanation"]
                assert exp["minimum_size"] == 3 and exp["minimum_count"] == 1 and exp["replayed"]
                keys = [graph["sources"][k]["id"][0] for k in exp["solutions"][0]["sources"]]
                assert sorted(keys) == marks and exp["attribution"] == "sampled_shapley"
                if reference is None:
                    reference = data
                assert data == reference, "worker count changed the analysis"
                assert sha256(db.read_bytes()).digest() == original
        if report:
            subprocess.run(flags+["--scan-workers","4","--html",report],check=True,
                           timeout=1200,stdout=subprocess.DEVNULL)
            assert sha256(db.read_bytes()).digest() == original
        return dict(engine=subprocess.check_output([exe,"--version"],text=True).strip(),
                    scope="local_synthetic",database="SQLite",pool=size,known_sources=marks,
                    retained=10,minimum=3,probes=graph["screening"]["probes"],ordered_masks=exp["examined"],
                    sampling=exp["sampling"],serial_parallel_equal=True,source_unchanged=True,
                    elapsed_ms=times,median_ms={k:median(v) for k,v in times.items()})


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without optimization")
    parser=ArgumentParser()
    parser.add_argument("exe",type=Path)
    parser.add_argument("--size",type=int,default=8192)
    parser.add_argument("--repeats",type=int,default=1)
    parser.add_argument("--html",type=Path)
    args=parser.parse_args()
    if not 1024 <= args.size <= 4194304 or args.repeats < 1:
        parser.error("Use 1024–4194304 records and at least one repeat")
    print(json.dumps(exercise(args.exe.resolve(),args.size,args.repeats,args.html),indent=2))
