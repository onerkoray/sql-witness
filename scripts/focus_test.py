"""Compare the same 100,003-row fixture on SQLite and PostgreSQL."""
import hashlib
import json
from contextlib import closing
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
FLAGS = ["--key", "region,customer", "--lineage", "--focus", '["TR",7]',
         "--column", "total", "--trace-rows", "3", "--depth", "2"]

def validate(report, method):
    graph = report["lineage"]
    assert graph["method"] == method and graph["sampled"]
    assert not graph["candidate_truncated"]
    assert graph["prioritized"] == 3 and graph["tested"] == 6 and not graph["rejected"]
    assert graph["changed_effects"] == [0] and report["difference"]["unchanged"] == 2
    cell, = graph["cells"]
    assert [x["display"] for x in cell["baseline"]] == ["1000", "1000"]
    assert {tuple(s["id"]) for s in graph["sources"]} == {(i,"TR") for i in [100001,100002,100003]}
    effects = []
    for side in cell["effects"]:
        assert all(len(e["sources"]) == 1 for e in side)
        effects.append({graph["sources"][e["sources"][0]]["id"][0]:e["result"]["display"] for e in side})
    assert effects == [{100001:"600",100002:"400"},{100002:"400",100003:"600"}]
    return effects

def exercise(exe):
    with tempfile.TemporaryDirectory() as directory:
        db = Path(directory) / "focus.sqlite"
        html = Path(directory) / "focus.html"
        with closing(sqlite3.connect(db)) as cx:
            cx.executescript((ROOT / "examples/focus.sql").read_text(encoding="utf-8"))
            assert cx.execute("SELECT count(*) FROM payments").fetchone() == (100003,)
        digest = hashlib.sha256(db.read_bytes()).digest()
        base = [exe,"audit","--db",db,"--before",ROOT / "examples/focus-before.sql",
                "--after",ROOT / "examples/focus-after.sql",*FLAGS,"--worlds","1"]
        p = subprocess.run([*base,"--show-keys","--html",html,"--fail-on","lineage"],capture_output=True,timeout=60)
        assert p.returncode == 1, p.stderr
        effects = validate(json.loads(p.stdout),"deletion")
        safe = json.loads(subprocess.check_output([*base,"--counts-only"],timeout=60))
        assert safe["lineage_prioritized"] == 3 and safe["lineage_tested"] == 6 and safe["lineage_changes"] == 1
        assert "TR" not in str(safe)
        detail = Path(directory) / "detail.sql"
        detail.write_text("SELECT id, amount FROM payments",encoding="utf-8")
        scoped = json.loads(subprocess.check_output([exe,"audit","--db",db,"--before",detail,"--after",detail,
            "--key","id","--lineage","--focus","[100003]","--focus-only","--max-rows","1",
            "--trace-rows","1","--show-keys"],timeout=60))
        assert scoped["scope"] == "focus_only" and scoped["difference"]["unchanged"] == 1
        assert scoped["lineage"]["sources"][0]["id"] == [100003,"TR"]
        assert not scoped["lineage"]["cells"][0]["effects"][0][0]["result"]["present"]
        assert digest == hashlib.sha256(db.read_bytes()).digest()
        (ROOT / "SQL-Witness-Focus.html").write_bytes(html.read_bytes())
        return {"engine":subprocess.check_output([exe,"--version"],text=True).strip(),
                "source_rows":100003,"scoped_output_rows":1,"prioritized":3,"tested":6,"effects":effects,"source_unchanged":True}

if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O")
    print(json.dumps(exercise(Path(sys.argv[1]).resolve()),indent=2))
