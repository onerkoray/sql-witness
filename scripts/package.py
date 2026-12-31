"""Build local review packages from a tested Windows release. No network or publication."""
from pathlib import Path
import hashlib
import json
import re
import shutil
import subprocess
import zipfile

root = Path(__file__).resolve().parent.parent
version = json.loads((root / "package.json").read_text(encoding="utf-8"))["version"]
manifest = (root / "Cargo.toml").read_text(encoding="utf-8")
crate_version = re.search(r'^version\s*=\s*"([^"]+)"', manifest, re.M)
if not crate_version or crate_version.group(1) != version:
    raise SystemExit("Development source and published site have different versions. Keep the existing release archives.")
exe = root / "target/windows/release/sql-witness.exe"
if subprocess.check_output([exe, "--version"]).decode().strip() != f"sql-witness {version}":
    raise SystemExit("CLI and site versions differ")
if json.loads((root / "validation.json").read_text(encoding="utf-8"))["engine"] != "sql-witness " + version:
    raise SystemExit("Missing validation for this release")
if json.loads((root / "benchmark.json").read_text(encoding="utf-8"))["engine"] != "sql-witness " + version:
    raise SystemExit("Missing benchmark for this release")
pg = json.loads((root / "postgres-validation.json").read_text(encoding="utf-8"))
required = {"partition_filter", "recursive_cte", "recursive_cycle", "grouped_window", "tls_verified", "untrusted_ca_rejected", "read_only", "snapshot_during_commit", "timeout",
            "multistage", "focus_only", "record_exclusion", "window_union", "expression_paths", "column_lineage", "disconnect", "restricted_role", "keyed_diff", "export_parity", "empty_type_check", "partial_output_rejected"}
if (len(pg) != 4 or {int(r["server"].split()[1].split(".")[0]) for r in pg} != {16, 17, 18, 19}
        or any(r["engine"] != "sql-witness " + version or any(r.get(k) is not True for k in required) for r in pg)):
    raise SystemExit("PostgreSQL test matrix is incomplete or stale")
wal = json.loads((root / "wal-validation.json").read_text(encoding="utf-8"))
checks = ("full_refresh_equal", "failed_read_preserved", "external_advance_rejected",
          "incomplete_publication_rejected")
for report in pg:
    heavy = report["wal_load"]
    if (heavy["server"] != report["server"] or heavy["engine"] != report["engine"]
            or (heavy["writers"], heavy["commits"], heavy["events"]) != (8, 4000, 64000)
            or not heavy["late_commit_checked"] or heavy["hot_key_commits"] != 400
            or heavy["polls"] < 2):
        raise SystemExit("Missing concurrent WAL stress test for " + report["server"])
if wal not in [r["wal_load"] for r in pg]:
    raise SystemExit("WAL benchmark does not match the PostgreSQL matrix")
for entry in [r[k] for r in pg for k in ("wal","wal_load")]:
    if (entry["scope"] != "local_synthetic" or entry["replay_events"] != 0
            or entry["rollbacks"] != entry["writers"] or entry["elapsed_ms"] <= 0
            or not all(entry.get(k) is True for k in checks)):
        raise SystemExit("Missing WAL recovery and replay validation")
if any(r["wal"]["server"] != r["server"] or
       (r["wal"]["writers"], r["wal"]["commits"], r["wal"]["events"]) != (2, 20, 80) for r in pg):
    raise SystemExit("Concurrent PostgreSQL WAL validation is incomplete or stale")
impact = json.loads((root / "web/impact-validation.json").read_text(encoding="utf-8"))
if (impact["wal"] != wal or any(run["engine"] != wal["engine"] for run in
        [impact["pg"], impact["journal"], impact["sqliteTrack"], *impact["sqlite"]])):
    raise SystemExit("Homepage tracking measurements are stale")
if (impact["pg"]["pool"] != 2000000 or not impact["pg"]["serial_parallel_equal"]
        or not impact["pg"]["source_aggregates_unchanged"] or impact["journal"]["orders"] != 2000000
        or any(not impact["journal"].get(k) for k in ("rollback_excluded", "gap_rejected",
               "failed_read_preserved_cursor", "stream_reset_rejected", "disabled_trigger_rejected"))):
    raise SystemExit("PostgreSQL screening or journal verification is incomplete")
line = json.loads((root / "lineage-validation.json").read_text(encoding="utf-8"))
if (line["engine"] != "sql-witness " + version or not line["source_unchanged"]
        or line["minimal_effects_by_size"] != [16, 8, 4] or line["output_cells"] != 16):
    raise SystemExit("Lineage validation is incomplete or stale")
focus = json.loads((root / "focus-validation.json").read_text(encoding="utf-8"))
if (focus["engine"] != "sql-witness " + version or not focus["source_unchanged"] or focus["tested"] != 6
        or focus["source_rows"] != 100003 or focus["prioritized"] != 3 or focus["scoped_output_rows"] != 1):
    raise SystemExit("Focus validation is incomplete or stale")
stages = json.loads((root / "stages-validation.json").read_text(encoding="utf-8"))
if (stages["engine"] != "sql-witness " + version or stages["verified_frames"] != 36
        or not stages["source_unchanged"] or any(r["stage_rows"] != 10005 for r in pg)):
    raise SystemExit("Missing multistage validation")
for db, prefix in [("sqlite", "SQLite"), ("postgres", "PostgreSQL ")]:
    scale = json.loads((root / f"scale-{db}.json").read_text(encoding="utf-8"))
    if (scale["engine"] != "sql-witness " + version or not scale["database"].startswith(prefix)
            or scale["scope"] != "local_synthetic" or not scale["source_unchanged"]
            or scale["rows"] != 2000000 or scale["groups"] != 500000 or scale["partitions"] != 256
            or scale["verified_runs"] != 32 or scale["candidates"] != 12
            or any(len(scale[k]["ms"]) != 3 for k in ("primary_only", "indexed"))
            or [(r["workers"],len(r["ms"])) for r in scale["parallel"]] != [(4,8),(8,16)]):
        raise SystemExit(f"Missing scale validation for {db}")
    load = json.loads((root / f"load-{db}.json").read_text(encoding="utf-8"))
    if (load["engine"] != "sql-witness " + version or not load["database"].startswith(prefix)
            or load["scope"] != "local_synthetic" or not load["source_unchanged"]
            or load["rows"] != 100000 or load["concurrency"] != 2 or load["verified_runs"] != 20
            or [(w["name"], w["candidates"]) for w in load["workloads"]] != [("recursive",10), ("grouped_window",8)]
            or any(len(w["serial_ms"]) != 5 or len(w["parallel_ms"]) != 4 for w in load["workloads"])):
        raise SystemExit(f"Missing local load checks for {db}")
effects=json.loads((root/"effects-validation.json").read_text(encoding="utf-8"))
if (effects["engine"]!="sql-witness "+version or effects["record_trials"]!=4 or effects["affected_cells"]!=34
        or effects.get("update_cells_by_query")!=[10000,3]
        or not all(effects[k] for k in ["source_unchanged","redaction","missing_target","correlated","membership"])
        or any(not r.get("set_operations") or not r.get("correlated") or r.get("record_effects")!=34 for r in pg)):
    raise SystemExit("Record effect validation is incomplete or stale")
causes=json.loads((root/"causal-validation.json").read_text(encoding="utf-8"))
expected={"minimum_size":2,"solutions":4,"subsets":15,"permutations":24,
          "gap_share_sum":"-30","replayed":True,"budget_checked":True,"redaction":True}
if (causes.get("engine")!="sql-witness "+version or not causes.get("source_unchanged")
        or any(case.get(k)!=v for case in [causes]+[r.get("causal",{}) for r in pg] for k,v in expected.items())):
    raise SystemExit("Missing or stale causal validation")
screen = json.loads((root/"screen-validation.json").read_text(encoding="utf-8"))
calibration = json.loads((root/"shapley-validation.json").read_text(encoding="utf-8"))
engine = "sql-witness " + version
if (calibration["engine"] != engine or calibration["seeds"] != 100
        or calibration["nominal"] != 0.95 or calibration["permutations"] != 512
        or any(case["joint_solutions"] != 2 for case in [causes]+[r["causal"] for r in pg])):
    raise SystemExit("Missing Shapley calibration or joint explanation results")
for name, retained, examined in [("sqlite",10,175),("wide",16,696)]:
    run = screen[name]
    if (run["engine"] != engine or not run["source_unchanged"] or run["pool"] != 8192
            or run["retained"] != retained or run["minimum"] != 3 or run["ordered_masks"] != examined
            or run["sampling"]["permutations"] != 1024 or run["sampling"]["confidence"] != 0.95
            or set(run["estimates"]) != {"1777","5321","8189"}):
        raise SystemExit(f"Missing screening validation for {name}")
if (screen["postgres"] != [dict(database=r["server"],screening=r["screening"],engine=r["engine"]) for r in pg]
        or any(r["screening"]["estimates"] != screen["sqlite"]["estimates"] for r in pg)):
    raise SystemExit("PostgreSQL screening validation differs from measured results")
parallel=json.loads((root/"parallel-validation.json").read_text(encoding="utf-8"))
for key,size,repeats in [("sqlite",100000,3),("sqlite_limit",262144,1)]:
    run=parallel[key]
    if (run["engine"]!=engine or run["pool"]!=size or run["retained"]!=10 or run["minimum"]!=3
            or not run["serial_parallel_equal"] or not run["source_unchanged"]
            or any(len(run["elapsed_ms"][n])!=repeats for n in ("1","4"))):
        raise SystemExit(f"Missing parallel validation for {size}")
if (any(not row["parallel_snapshot_equal"] for row in pg)
        or parallel["postgres"] != [{k:r[k] for k in ("engine","server","read_only","tls_verified",
            "snapshot_during_commit","parallel_snapshot_equal","screening")} for r in pg]):
    raise SystemExit("PostgreSQL parallel checks are missing or stale")
tracking = json.loads((root / "tracking-validation.json").read_text(encoding="utf-8"))
if tracking["screening"] != impact["sqlite"] or tracking["incremental"] != impact["sqliteTrack"]:
    raise SystemExit("SQLite measurements and homepage disagree")
for run, size in zip(tracking["screening"], [2000000,4194304], strict=True):
    if (run["engine"] != engine or run["pool"] != size or run["minimum"] != 3
            or not run["serial_parallel_equal"] or not run["source_unchanged"]):
        raise SystemExit(f"Missing wide SQLite validation for {size}")
run = tracking["incremental"]
if (run["engine"] != engine or run["sales_rows"] != 2000000 or run["unchanged"]["reused"] != 4
        or run["one_update"]["changed_cells"] != 3 or run["one_exclusion"]["affected"] != 3):
    raise SystemExit("Missing incremental SQLite validation")
reports=[(name+"-validation.json",name+"-validation.json") for name in ("effects","causal","screen","shapley","parallel")]
for name in ["Graph","Graph-Joint","Parallel"]:
    reports.append((f"SQL-Witness-{name}.html",name.lower()+".html"))
for kind in ["Effects","Sets","Causes","Screen","Screen-Wide","Joint"]:
    for suffix in ["","-Postgres"]:
        name=kind+suffix
        reports.append((f"SQL-Witness-{name}.html",name.lower()+".html"))
for src, dest in reports+[("scale-sqlite.json","scale-sqlite.json"), ("scale-postgres.json","scale-postgres.json"),
                  ("SQL-Witness-Tree.html","tree.html"), ("SQL-Witness-Tree-Postgres.html","tree-postgres.html"),
                  ("load-sqlite.json","load-sqlite.json"), ("load-postgres.json","load-postgres.json"),
                  ("SQL-Witness-Stages-Postgres.html","postgres-stages.html"), ("stages-validation.json","stages-validation.json"),
                  ("SQL-Witness-Focus.html","focus.html"), ("SQL-Witness-Postgres.html","postgres-focus.html"),
                  ("focus-validation.json","focus-validation.json"), ("SQL-Witness-Window.html","window.html"), ("SQL-Witness-Lineage.html","lineage.html"), ("lineage-validation.json","lineage-validation.json"), ("postgres-validation.json","postgres-validation.json"), ("benchmark.json","benchmark.json"), ("validation.json","validation.json"),
                  ("SQL-Witness-Audit.html","audit.html"), ("SQL-Witness-Demo.html","report.html")]:
    if (root / src).read_bytes() != (root / "web" / dest).read_bytes():
        raise SystemExit(f"Stale site asset {dest}")
common = ["LICENSE", "SQL-Witness-Tree.html", "SQL-Witness-Tree-Postgres.html", "load-sqlite.json", "load-postgres.json", "PERFORMANS.md", "SQL-Witness-Stages-Postgres.html", "stages-validation.json", "SQL-Witness-Postgres.html", "SQL-Witness-Focus.html", "focus-validation.json", "SQL-Witness-Window.html", "SQL-Witness-Lineage.html", "VERI-KOKENI.md", "lineage-validation.json", "POSTGRESQL.md", "postgres-validation.json", "SQL-Witness-Audit.html", "AUDIT.md", "benchmark.json", "KARSILASTIRMA.md", "README.md", "FAZLAR.md", "validation.json", "SQL-Witness-Demo.html", "examples"]
common.extend([f"SURUM-{version}.md","wal-validation.json","web/impact-validation.json","IZLEME.md","tracking-validation.json","NEDENSELLIK.md","scale-sqlite.json", "scale-postgres.json"])
common.extend(["CANLI-IZLEME.md","SQL-Witness-Watch.html","fleet-validation.json",
               "watch-validation.json","soak-validation.json","history-validation.json"])
daily=json.loads((root/"history-validation.json").read_text(encoding="utf8"))
if (daily["engine"]!=engine or daily["samples"]!=86400 or daily["buckets"]!=24 or not daily["independent_sums_equal"]):
    raise SystemExit("Incomplete historical range validation")
soak=json.loads((root/"soak-validation.json").read_text(encoding="utf8"))
if (soak["engine"]!=engine or soak.get("executable_sha256")!=hashlib.sha256(exe.read_bytes()).hexdigest()
        or soak["duration_s"]<900 or soak["writers"]!=8 or soak["events"]!=16*soak["commits"]
        or soak["events"]<=0 or soak["replay_events"] or not soak["history_equal"] or not soak["full_refresh_equal"]
        or soak["forced_disconnects"]!=3 or soak["scrapes"]<1 or not 0<soak["alerts"]<soak["polls"]):
    raise SystemExit("Incomplete endurance test")
for file,keys in [("fleet",["metrics","alarm_restart","history_range","retry_after_restart","isolated_failure"]),
                  ("watch",["retry_recovered","no_duplicate_replay","notification_recovered","counts_only"])]:
    rows=json.loads((root/f"{file}-validation.json").read_text(encoding="utf8"))
    if file=="watch":
        rows=rows["watch"]
    if ({r["server"] for r in rows}!={r["server"] for r in pg}
            or any(r["engine"]!=engine or any(not r.get(k) for k in keys) for r in rows)):
        raise SystemExit(f"Missing {file} validation")
common.extend(src for src,_ in reports)
source = [item for item in common if not item.startswith("web/")] + ["vercel.json", ".vercelignore", ".gitattributes", "src", "tests", ".github", "scripts", ".gitignore", "web", "Cargo.lock", "Cargo.toml",
                   "build-windows.ps1", "verify.py", "benchmark.py", "katkilar.py", "test_katkilar.py", "package.json", "package-lock.json"]
hashes = []
def bundle(label, paths):
    archive = root / f"SQL-Witness-{version}-{label}.zip"
    with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=8) as z:
        for name in paths:
            item = root / name
            for path in sorted(item.rglob("*")) if item.is_dir() else [item]:
                if not path.is_file() or "__pycache__" in path.parts:
                    continue
                if path.is_relative_to(root / "web/downloads"):
                    if label == "source" or path.name not in {
                        f"SQL-Witness-{version}-Windows-x64.zip", f"SQL-Witness-{version}-source.zip",
                        "SHA256SUMS.txt"
                    }:
                        continue
                arc = path.name if path == exe else path.relative_to(root).as_posix()
                z.write(path, arc)
    with zipfile.ZipFile(archive) as check:
        if check.testzip() is not None or len(check.namelist()) != len(set(check.namelist())):
            raise SystemExit(f"Invalid archive {archive.name}")
    hashes.append(hashlib.sha256(archive.read_bytes()).hexdigest() + "  " + archive.name)
    print(archive.name, archive.stat().st_size)
    return archive

downloads = root / "web/downloads"
downloads.mkdir(exist_ok=True)
for part in [bundle("Windows-x64",common+[exe]),bundle("source",source)]:
    shutil.copyfile(part, downloads / part.name)
(downloads / "SHA256SUMS.txt").write_text("\n".join(hashes)+"\n", encoding="ascii")
bundle("site", ["web","oss-preview"])
(root / "SHA256SUMS.txt").write_text("\n".join(hashes)+"\n", encoding="ascii")
