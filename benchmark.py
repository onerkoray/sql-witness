"""Reproducible local comparisons. Only Windows reports peak working set."""
import argparse
import ctypes
import json
import platform
import random
import sqlite3
import statistics
import subprocess
import sys
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter


def peak_mib(proc):
    if sys.platform != "win32":
        return None
    from ctypes import wintypes as w

    class Counters(ctypes.Structure):
        _fields_ = [("cb", w.DWORD), ("faults", w.DWORD), ("peak", ctypes.c_size_t),
                    ("remaining", ctypes.c_size_t * 7)]

    info = Counters()
    info.cb = ctypes.sizeof(info)
    read = ctypes.WinDLL("psapi", use_last_error=True).GetProcessMemoryInfo
    read.argtypes = [w.HANDLE, ctypes.POINTER(Counters), w.DWORD]
    read.restype = w.BOOL
    if not read(int(proc._handle), ctypes.byref(info), info.cb):
        raise ctypes.WinError(ctypes.get_last_error())
    return round(info.peak / 1048576, 2)


def benchmark(exe, tmp, quick):
    db = tmp / "input.db"
    left, right = tmp / "before.sql", tmp / "after.sql"
    cmd = [exe, "check", "--db", db, "--before", left, "--after", right, "--show-keys", "--json"]

    def run(a, b, *args):
        for path, sql in [(left, a), (right, b)]:
            path.write_text(sql, encoding="utf-8")
        start = perf_counter()
        with subprocess.Popen([*cmd, *args], stdout=subprocess.PIPE, stderr=subprocess.PIPE) as p:
            try:
                out, err = p.communicate(timeout=90)
            except subprocess.TimeoutExpired:
                p.kill()
                p.communicate()
                raise
            ms = round(1000 * (perf_counter() - start), 2)
            if p.returncode:
                raise RuntimeError(err.decode(errors="replace"))
            return json.loads(out), ms, peak_mib(p)

    rng = random.Random(925)
    with closing(sqlite3.connect(db)) as conn:
        conn.executescript("""
        CREATE TABLE orders(id INTEGER PRIMARY KEY, amount INTEGER);
        INSERT INTO orders VALUES(1,500);
        CREATE TABLE samples(side INTEGER, g, k, v INTEGER);
        CREATE TABLE facts(id INTEGER PRIMARY KEY);
        """)
        for i in range(250):
            g = i if i % 2 else str(i)
            a = [(rng.choice([2, "2", "İ", "A", -1]), rng.randint(-5, 5)) for _ in range(20)]
            b = a.copy()
            if i % 3:
                b.extend([a[1], a[1]])
                b.pop(0)
            if i % 5 == 0:
                a.clear()
            for side, rows in enumerate([a, b]):
                conn.executemany("INSERT INTO samples VALUES(?,?,?,?)", [(side,g,*r) for r in rows])
        conn.commit()

    q = "SELECT g group_key,k row_id,v value FROM samples WHERE side={} ORDER BY 1,2,3"
    pair = [q.format(s) for s in (0, 1)]
    ref = run(*pair)[0]
    assert ref == run(*pair, "--ordered")[0]
    assert len(ref["findings"]) + ref["unchanged"] == 250
    result = {"engine": subprocess.check_output([exe, "--version"]).decode().strip(),
              "platform": platform.system() + " " + platform.machine(),
              "mixed_key_groups": 250, "seed": 925}
    cases = []
    base = "SELECT 1 group_key,id row_id,amount value FROM orders WHERE amount"
    for d in range(1, 13):
        for sign in [1, -1]:
            edge = 500 + sign * d
            op = "<" if sign == 1 else ">"
            a, b = base + f"{op}={edge}", base + f"{op}{edge}"
            case = {"edge": edge}
            for radius in (1, 12):
                out = run(a, b, "--probe", "orders.id.amount", "--radius", str(radius))[0]
                assert out["unchanged"] == 1 and not out["findings"]
                probe = out["probe"]
                found = probe["status"] == "verified"
                assert found == (d <= radius)
                if found:
                    assert probe["witness"]["replacement"] == edge
                    assert probe["evaluated"] == 2*d - (sign == 1)
                else:
                    assert probe["status"] == "not_found"
                case[f"radius_{radius}"] = found
            cases.append(case)
    controls = [(">=0", ">-1"), (">=0", ">=0 ORDER BY id DESC"), (">=0", ">=0")]
    for x, y in controls:
        r = run(base+x, base+y, "--probe", "orders.id.amount", "--radius", "12")[0]
        assert r["probe"]["status"] == "not_found" and r["probe"]["evaluated"] == 24
    result.update(boundaries=cases, matching_controls=len(controls), workloads=[])
    if quick:
        return result
    with closing(sqlite3.connect(db)) as conn:
        conn.execute("""WITH RECURSIVE seq(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM seq WHERE x<1000000)
                        INSERT INTO facts SELECT x FROM seq""")
        conn.commit()
    for n, key in [(100000, "printf('%096d',id)"), (1000000, "id")]:
        sql = f"SELECT 1 group_key,{key} row_id,id value FROM facts WHERE id<={n} ORDER BY id"
        changed = sql.replace("id value", f"id+(id={n}) value")
        ref = run(sql, changed, "--ordered")[0]
        assert len(ref["findings"]) == 1
        assert ref["findings"][0]["changes"][0]["row_id"] == (n if key == "id" else f"{n:096d}")
        modes = {"buffered": [], "ordered": []}
        for i in range(4):
            for label in list(modes)[::1 if i % 2 == 0 else -1]:
                r, ms, mib = run(sql, changed, *(["--ordered"] if label == "ordered" else []))
                assert r == ref
                modes[label].append(dict(ms=ms, peak_mib=mib))
        item = {"rows_per_side": n, "key": key}
        for label, runs in modes.items():
            item[label] = {"runs": runs, "median_ms": round(statistics.median(x["ms"] for x in runs), 2),
                           "median_peak_mib": statistics.median(x["peak_mib"] for x in runs)
                           if runs[0]["peak_mib"] is not None else None}
        result["workloads"].append(item)
    return result


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without Python optimization to enable checks")
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    parser.add_argument("--quick", action="store_true")
    opts = parser.parse_args()
    with TemporaryDirectory() as folder:
        print(json.dumps(benchmark(opts.exe.resolve(), Path(folder), opts.quick), indent=2))
