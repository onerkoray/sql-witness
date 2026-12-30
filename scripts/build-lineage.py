"""Generate the packaged CTE and window walkthroughs using an isolated demo database."""
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
import json
import sqlite3
import subprocess
import sys

root = Path(__file__).resolve().parents[1]
exe = Path(sys.argv[1]).resolve()
with TemporaryDirectory() as folder:
    db = Path(folder) / "orders.sqlite"
    report = Path(folder) / "lineage.html"
    with closing(sqlite3.connect(db)) as conn:
        conn.executescript((root / "examples/orders.sql").read_text(encoding="utf-8"))
    output = json.loads(subprocess.check_output([
        exe, "audit", "--db", db, "--key", "region", "--lineage", "--depth", "3",
        "--before", root / "examples/lineage-before.sql", "--after", root / "examples/lineage-after.sql",
        "--html", report, "--show-keys"
    ], timeout=60))
    for query in output["lineage"]["queries"]:
        if query["formula"]["outputs"]["total"] != [{"input":"orders.amount","steps":["*","net.fee","SUM"]}]:
            raise RuntimeError("Unexpected formula for the demo")
    if [x["display"] for x in output["lineage"]["cells"][0]["baseline"]] != ["2500","2500"]:
        raise RuntimeError("Unexpected demo data")
    (root / "SQL-Witness-Lineage.html").write_bytes(report.read_bytes())

    db = Path(folder) / "events.sqlite"
    report = Path(folder) / "window.html"
    with closing(sqlite3.connect(db)) as conn:
        conn.executescript((root / "examples/window.sql").read_text(encoding="utf-8"))
        conn.executescript((root / "examples/stages-extra.sql").read_text(encoding="utf-8"))
        assert conn.execute("SELECT count(*) FROM orders").fetchone()[0] == 10004
    original = db.read_bytes()
    output = json.loads(subprocess.check_output([
        exe, "audit", "--db", db, "--key", "seq", "--lineage", "--column", "balance",
        "--focus", "[102]", "--trace-rows","4","--focus-only","--max-rows","1","--before", root / "examples/window-before.sql",
        "--after", root / "examples/window-after.sql", "--html", report, "--show-keys"
    ], timeout=60))
    line = output["lineage"]
    cell = line["cells"][0]
    assert [x["display"] for x in cell["baseline"]] == ["1000","1000"]
    assert line["changed_paths"] == ["balance"]
    assert line["changed_effects"] == [0] and db.read_bytes() == original
    effects = [
        {line["sources"][e["sources"][0]]["id"][0]: e["result"].get("display")
         for e in side if len(e["sources"]) == 1} for side in cell["effects"]
    ]
    assert effects == [{101:"500", 102:None}, {102:None, 103:"250", 104:"1250"}]
    assert line["tested"] == 10 and not line["rejected"]
    assert line["prioritized"] == 4 and line["sampled"] and not line["candidate_truncated"]
    for plan,expected in zip(line["discovery"],[{101,102},{102,103,104}]):
        assert {line["sources"][i]["id"][0] for i in plan["sources"]} == expected
    for index, direction in enumerate(["ASC","DESC"]):
        f = line["queries"][index]["formula"]
        paths = f["outputs"]["balance"]
        assert not f["partial"] and len(paths) == 6
        assert [p["input"] for p in paths if "role" not in p] == ["orders.amount","refunds.amount"]
        assert sum("ORDER BY " + direction in p["steps"] for p in paths) == 2
    (root / "SQL-Witness-Window.html").write_bytes(report.read_bytes())
