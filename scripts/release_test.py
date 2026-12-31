"""Check the three locally built archives, then exercise the shipped binary in isolation."""
from contextlib import closing
from hashlib import sha256
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZipFile
import json
import sqlite3
import qualification
import effects_test
import causal_test
import subprocess
import sys

root = Path(__file__).resolve().parents[1]
version = json.loads((root / "package.json").read_text(encoding="utf-8"))["version"]


def archive(label):
    return f"SQL-Witness-{version}-{label}.zip"


def check():
    if not __debug__:
        raise SystemExit("Run without optimization")
    names = [archive(k) for k in ["Windows-x64", "source", "site"]]
    hashes = [sha256((root / n).read_bytes()).hexdigest() + "  " + n for n in names]
    assert (root / "SHA256SUMS.txt").read_text().splitlines() == hashes
    with ZipFile(root / names[2]) as site, ZipFile(root / names[1]) as source:
        assert site.testzip() is None and source.testzip() is None
        for name in names[:2]:
            assert site.read("web/downloads/" + name) == (root / name).read_bytes()
            assert name.encode() in site.read("web/index.html")
        assert site.read("web/downloads/SHA256SUMS.txt").decode().splitlines() == hashes[:2]
        assert "oss-preview/directory.html" in site.namelist()
        assert sorted(n for n in site.namelist() if n.endswith(".zip")) == sorted("web/downloads/" + n for n in names[:2])
        assert all(not n.endswith((".zip", ".exe", ".sqlite", ".db")) for n in source.namelist())
        for name in source.namelist():
            assert source.read(name) == (root / name).read_bytes(), name
            if name.startswith("web/"):
                assert source.read(name) == site.read(name), name
        with TemporaryDirectory() as d, ZipFile(root / names[0]) as dist:
            assert dist.testzip() is None
            for name in dist.namelist():
                if name != "sql-witness.exe":
                    assert dist.read(name) == source.read(name), name
            assert dist.read("sql-witness.exe") == (root / "target/windows/release/sql-witness.exe").read_bytes()
            soak = json.loads(dist.read("soak-validation.json"))
            assert soak["history_equal"] and soak["executable_sha256"] == sha256(dist.read("sql-witness.exe")).hexdigest()
            assert b"fetch(" not in dist.read("SQL-Witness-Watch.html")
            assert json.loads(dist.read("wal-validation.json")) == json.loads(site.read("web/impact-validation.json"))["wal"]
            for example in ["pg-wal.sql", "pg-wal.json", "pg-monitor.json", "pg-alarms.json"]:
                assert dist.read("examples/" + example)
            dist.extractall(d)
            folder = Path(d)
            exe = folder / "sql-witness.exe"
            for label in ["Effects","Effects-Postgres","Sets","Sets-Postgres","Causes","Causes-Postgres",
                          "Joint","Joint-Postgres","Screen","Screen-Postgres","Screen-Wide","Screen-Wide-Postgres",
                          "Graph","Graph-Joint","Parallel"]:
                assert site.read("web/"+label.lower()+".html")==dist.read("SQL-Witness-"+label+".html")
            assert site.read("web/effects-validation.json")==dist.read("effects-validation.json")
            assert site.read("web/causal-validation.json")==dist.read("causal-validation.json")
            causal = causal_test.sqlite(exe,publish=False,run_root=folder)
            assert causal["solutions"] == 4 and causal["joint_solutions"] == 2
            for file in ["screen-validation.json","shapley-validation.json","parallel-validation.json"]:
                assert site.read("web/"+file) == dist.read(file)
            assert effects_test.sqlite(exe,publish=False,run_root=folder)["affected_cells"]==34
            assert subprocess.check_output([exe, "--version"], cwd=d).decode().strip() == "sql-witness " + version
            for subcommand in ["pg-history","pg-track","pg-monitor"]:
                subprocess.run([exe,subcommand,"--help"],check=True,cwd=d,stdout=subprocess.DEVNULL)
            with closing(sqlite3.connect(folder / "shop.sqlite")) as db:
                db.executescript((folder / "examples/orders.sql").read_text(encoding="utf-8"))
            cmd = [exe, "check", "--db", "shop.sqlite", "--before", "examples/ordered-before.sql",
                   "--after", "examples/ordered-after.sql", "--ordered", "--strict", "--counts-only", "--fail-on", "any"]
            p = subprocess.run(cmd, cwd=d, capture_output=True, timeout=15)
            assert p.returncode == 1 and json.loads(p.stdout)["contribution_changed"] == 1, p
            example = subprocess.check_output([exe, "demo", "--probe", "orders.id.amount", "--radius", "12", "--json"], cwd=d)
            assert json.loads(example)["probe"]["status"] == "verified"
            audit = subprocess.check_output([exe, "audit", "--demo", "--counts-only"], cwd=d)
            info = json.loads(audit)
            assert info["status"] == "verified" and info["affected_sources"] == 6
            assert site.read("web/audit.html") == dist.read("SQL-Witness-Audit.html")
            traced = json.loads(subprocess.check_output([exe, "audit", "--demo", "--lineage", "--depth", "3"], cwd=d))
            assert traced["lineage"]["changed_effects"] == [0, 1]
            assert site.read("web/lineage-validation.json") == dist.read("lineage-validation.json")
            flow = json.loads(subprocess.check_output([exe, "audit", "--db", "shop.sqlite", "--key", "region",
                "--before", "examples/lineage-before.sql", "--after", "examples/lineage-after.sql",
                "--lineage", "--depth", "3", "--show-keys"], cwd=d))
            assert flow["difference"]["unchanged"] == 1
            for query in flow["lineage"]["queries"]:
                assert query["formula"]["outputs"]["total"] == [{"input":"orders.amount","steps":["*","net.fee","SUM"]}]
            for asset in ["load-sqlite.json", "load-postgres.json","scale-sqlite.json","scale-postgres.json"]:
                assert site.read("web/" + asset) == dist.read(asset)
            assert site.read("web/tree.html") == dist.read("SQL-Witness-Tree.html")
            assert site.read("web/tree-postgres.html") == dist.read("SQL-Witness-Tree-Postgres.html")
            with closing(sqlite3.connect(folder / "units.sqlite")) as db:
                db.executescript((folder / "examples/tree.sql").read_text(encoding="utf-8"))
            tree = subprocess.check_output([exe, "audit", "--db", "units.sqlite", "--worlds", "1",
                "--before", "examples/tree-before.sql", "--after", "examples/tree-after.sql",
                *qualification.FLAGS], cwd=d, timeout=15)
            qualification.validate_tree(json.loads(tree), "deletion")
            def run(a, b, *flags):
                for name, sql in [("first.sql",a),("next.sql",b)]:
                    (folder/name).write_text(sql, encoding="utf-8")
                return json.loads(subprocess.check_output([exe,"audit","--db","units.sqlite","--worlds","1",
                    "--before","first.sql","--after","next.sql",*flags], cwd=d, timeout=15))
            qualification.check_partitions(run)
            assert site.read("web/window.html") == dist.read("SQL-Witness-Window.html")
            with closing(sqlite3.connect(folder / "events.sqlite")) as db:
                db.executescript((folder / "examples/window.sql").read_text(encoding="utf-8"))
            window = json.loads(subprocess.check_output([exe, "audit", "--db", "events.sqlite", "--key", "seq",
                "--before", "examples/window-before.sql", "--after", "examples/window-after.sql",
                "--lineage", "--column", "balance", "--focus", "[102]", "--show-keys"], cwd=d))["lineage"]
            assert window["changed_paths"] == ["balance"] and window["changed_effects"] == [0]
            assert window["tested"] == 15 and not window["rejected"]
            assert [p["matched"] for p in window["discovery"]] == [2,3]
            assert window["prioritized"] == 4
            assert site.read("web/postgres-stages.html") == dist.read("SQL-Witness-Stages-Postgres.html")
            assert site.read("web/stages-validation.json") == dist.read("stages-validation.json")
            for web,report in [("focus","Focus"),("postgres-focus","Postgres")]:
                assert site.read(f"web/{web}.html") == dist.read(f"SQL-Witness-{report}.html")
            with closing(sqlite3.connect(folder / "focus.sqlite")) as db:
                db.executescript((folder / "examples/focus.sql").read_text(encoding="utf-8"))
            focused = json.loads(subprocess.check_output([exe, "audit", "--db", "focus.sqlite", "--key", "region,customer",
                "--before", "examples/focus-before.sql", "--after", "examples/focus-after.sql",
                "--lineage", "--focus", '["TR",7]', "--column", "total", "--focus-only", "--trace-rows", "3",
                "--counts-only","--max-rows","1"], cwd=d))
            assert focused["lineage_changes"] == 1 and focused["scope"] == "focus_only" and focused["lineage_tested"] == 6
            pg_help = subprocess.check_output([exe, "postgres", "--help"], cwd=d)
            assert all(opt in pg_help for opt in (b"--ca", b"--key", b"--timeout-ms"))
            assert site.read("web/postgres-validation.json") == dist.read("postgres-validation.json")
            for side in ["before", "after"]:
                assert site.read(f"web/pg-{side}.sql") == dist.read(f"examples/pg-{side}.sql")
            source.extractall(folder / "source")
            parallel=json.loads(subprocess.check_output(
                [sys.executable,"-B","scripts/parallel_test.py",exe],cwd=folder/"source",timeout=120))
            assert parallel["serial_parallel_equal"] and parallel["engine"]=="sql-witness "+version
            for options,key in [([], "sqlite"), (["--wide"], "wide")]:
                replay = json.loads(subprocess.check_output(
                    [sys.executable,"-B","scripts/screen_test.py",exe,*options],
                    cwd=folder / "source",timeout=120))
                original = json.loads(dist.read("screen-validation.json"))[key]
                for field in ["engine","pool","minimum","retained","ordered_masks","estimates","sampling"]:
                    assert replay[field] == original[field], (key,field)
            subprocess.run([sys.executable, "-B", "benchmark.py", exe, "--quick"], cwd=folder / "source",
                           check=True, stdout=subprocess.DEVNULL, timeout=90)
    print("PASS: archive hashes, downloads, source match, extracted CLI and regression cases")


if __name__ == "__main__":
    check()
