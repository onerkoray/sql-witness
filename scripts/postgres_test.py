"""Integration test against a disposable localhost-only PostgreSQL cluster. Never uses a configured server."""
import argparse
import qualification
import scale
import effects_test
import causal_test
import screen_test
import journal_test
import wal_test
from focus_test import FLAGS, validate
import json
import os
import secrets
import socket
import subprocess
import tempfile
import time
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def wide_scan(admin, run, example, size, engine, version):
    assert 262144 < size <= 4194304
    marks = [size // 5, size // 2 + 1, size - 3]
    admin(f"""
        CREATE TABLE ledger(seq bigint PRIMARY KEY, marked integer NOT NULL);
        INSERT INTO ledger SELECT n, (n IN ({','.join(map(str,marks))}))::int
        FROM generate_series(1,{size}) AS n;
        GRANT SELECT ON ledger TO witness_reader;
        ANALYZE ledger;
    """)
    checksum = "SELECT count(*),sum(seq),sum(marked),sum(seq*marked) FROM ledger"
    before = admin(checksum)
    reference = None
    elapsed = {}
    for workers in [1,4]:
        start = time.perf_counter()
        data = run(example("screen-before.sql"),example("screen-after.sql"),
                   "--key","id","--focus","[1]","--column","total","--lineage","--explain",
                   "--candidate-pool",str(size),"--screen-budget","143","--trace-rows","6",
                   "--scan-workers",str(workers),"--depth","1","--explain-budget","41","--show-keys")
        elapsed[str(workers)] = round((time.perf_counter()-start)*1000,2)
        g = data["lineage"]
        assert g.pop("scan_workers") == workers
        assert g["screening"]["pool"] == size and g["screening"]["retained"] == 6
        exp = g["explanation"]
        assert exp["minimum_size"] == 3 and exp["replayed"]
        assert sorted(g["sources"][i]["id"][0] for i in exp["solutions"][0]["sources"]) == marks
        assert reference is None or data == reference
        reference = data
        assert admin(checksum) == before
    return dict(engine=engine, server="PostgreSQL "+version, scope="local_synthetic", pool=size, retained=6,
                known_sources=marks, minimum=3, probes=g["screening"]["probes"], ordered_masks=exp["examined"],
                serial_parallel_equal=True, source_aggregates_unchanged=True, elapsed_ms=elapsed)


def exercise(exe, bindir, openssl, folder, docker):
    cluster = folder / "data"
    admin = secrets.token_urlsafe(36)
    reader = secrets.token_urlsafe(36)
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith(("PG", "SQL_WITNESS_PG", "SQL_WITNESS_WAL"))}

    def cmd(*argv, sql=None, password=None, cwd=folder):
        result = subprocess.run(argv, input=sql.encode() if sql else None, cwd=cwd, timeout=55,
                                env=env if password is None else dict(env, PGPASSWORD=password),
                                capture_output=True)
        if result.returncode:
            message = result.stderr.decode(errors="replace").replace(admin,"***").replace(reader,"***")
            raise RuntimeError((Path(argv[0]).name, message[-1000:]))
        return result.stdout.decode(errors="replace").strip()

    pw = folder / "pw"
    pw.write_text(admin + "\n", encoding="ascii")
    if docker:
        cluster.mkdir()
    else:
        cmd(bindir / "initdb", "-A", "scram-sha-256", "-U", "witness_admin", "-D", cluster, "--pwfile", pw,
            "--no-sync", "-E", "UTF8", "--no-locale")
        pw.unlink()
    ca = folder / "ca.pem"
    # Temporary test certificates never leave this directory.
    cmd(openssl, "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
        "-subj", "/CN=Local Witness Test Root", "-addext", "basicConstraints=critical,CA:TRUE",
        "-keyout", "ca.key", "-out", ca)
    cmd(openssl, "req", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=localhost",
        "-keyout", cluster / "server.key", "-out", "server.csr")
    (cluster / "server.key").chmod(0o600)
    (folder / "extensions").write_text("subjectAltName=IP:127.0.0.1\nextendedKeyUsage=serverAuth\n", encoding="ascii")
    cmd(openssl, "x509", "-req", "-in", "server.csr", "-CA", ca, "-CAkey", "ca.key", "-CAcreateserial",
        "-days", "1", "-extfile", "extensions", "-out", cluster / "server.crt")
    env.update(PGSSLMODE="verify-full", PGSSLROOTCERT=str(ca), PGCONNECT_TIMEOUT="4")
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = str(s.getsockname()[1])
    ctl = [bindir / "pg_ctl", "-D", cluster, "-t", "30", "-w"]
    log = folder / "server.log"
    addr = ["-h", "127.0.0.1", "-p", port, "-U", "witness_admin", "-d", "postgres"]

    def admin_query(sql):
        return cmd(bindir / "psql", "-X", "-w", "-qAt", "-v", "ON_ERROR_STOP=1", *addr, sql=sql, password=admin)

    before, after = folder / "a.sql", folder / "b.sql"
    base = [exe, "postgres", "--database", "postgres", "--host", "127.0.0.1", "--port", port,
            "--user", "witness_reader", "--json", "--before", before, "--after", after]
    auth = dict(env, SQL_WITNESS_PGPASSWORD=reader)

    def run(a, b, *flags, code=0, trusted=True):
        before.write_text(a, encoding="utf-8")
        after.write_text(b, encoding="utf-8")
        p = subprocess.run([*base, *(["--ca", ca] if trusted else []), *flags],
                           capture_output=True, env=auth, timeout=900 if args.wide else (90 if "--candidate-pool" in flags else 15))
        assert reader.encode() not in p.stdout + p.stderr
        assert p.returncode == code, (p.returncode, code, p.stderr.decode(errors="replace"))
        if code == 2:
            assert not p.stdout
            return None
        return json.loads(p.stdout)

    def example(name):
        return (ROOT / "examples" / name).read_text(encoding="utf-8")

    container = None
    try:
        if docker:
            # Copy disposable fixtures only. No host mounts or data volumes are reused.
            container = cmd("docker", "create", "--rm", "--publish", f"127.0.0.1:{port}:5432",
                            "-e", "POSTGRES_PASSWORD_FILE=/tmp/witness-pass",
                            "-e", "POSTGRES_USER=witness_admin", "-e", "POSTGRES_DB=postgres",
                            "--entrypoint", "bash", f"postgres:{docker}-bookworm", "-ec",
                            "chown postgres:postgres /tmp/witness-*; chmod 600 /tmp/witness-*; "
                            "exec docker-entrypoint.sh postgres -c wal_level=logical -c ssl=on "
                            "-c ssl_cert_file=/tmp/witness-crt -c ssl_key_file=/tmp/witness-key")
            for src, dest in [(pw,"pass"),(cluster/"server.key","key"),(cluster/"server.crt","crt")]:
                cmd("docker", "cp", src, container + ":/tmp/witness-" + dest)
            pw.unlink()
            cmd("docker", "start", container)
            for _ in range(120):
                try:
                    if admin_query("SELECT 1") == "1":
                        break
                except RuntimeError:
                    time.sleep(.25)
            else:
                raise RuntimeError("Disposable PostgreSQL container did not become ready")
        else:
            with (cluster / "postgresql.conf").open("a", encoding="utf-8") as conf:
                conf.write(f"\nlisten_addresses='127.0.0.1'\nport={port}\nssl=on\nwal_level=logical\nunix_socket_directories=''\n")
            try:
                proc = subprocess.run([*ctl,"-l",log,"start"], cwd=folder, env=env, timeout=45,
                                      stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                if proc.returncode:
                    raise RuntimeError("PostgreSQL startup failed")
            except RuntimeError:
                if log.is_file():
                    print(log.read_text(errors="replace")[-1200:], file=sys.stderr)
                raise
        version = admin_query("SHOW server_version")
        if docker:
            assert version.split(".")[0] == docker, version
        admin_query(example("orders.sql") + f"""
            CREATE ROLE witness_reader LOGIN PASSWORD '{reader}';
            GRANT SELECT ON orders, labels TO witness_reader;
            CREATE TABLE private_data (item int);
        """)
        if args.wide:
            return wide_scan(admin_query, run, example, args.wide, cmd(exe, "--version"), version)
        if args.observe_test or args.watch_test or args.watch_ui or args.fleet_test or args.soak_seconds:
            import watch_test
            password = secrets.token_urlsafe(36)
            admin_query(f"CREATE ROLE witness_wal LOGIN REPLICATION PASSWORD '{password}'")
            admin_query(example("pg-wal.sql"))
            if args.observe_test:
                import observe_test
                result = observe_test.exercise(admin_query, [exe,"pg-track",*base[2:10],"--ca",ca],
                                                dict(auth, SQL_WITNESS_WAL_PASSWORD=password), folder, args.upgrade_from, args.watch_ui)
                return dict(engine=cmd(exe,"--version"),server="PostgreSQL "+version,**result)
            if args.soak_seconds:
                import watch_soak
                result = watch_soak.exercise(admin_query, [exe,"pg-track",*base[2:10],"--ca",ca],
                                             dict(auth, SQL_WITNESS_WAL_PASSWORD=password), folder, args.soak_seconds)
                return dict(engine=cmd(exe,"--version"),server="PostgreSQL "+version,**result)
            if args.fleet_test:
                import fleet_test
                admin_query("CREATE DATABASE catalog")

                def catalog(sql):
                    return cmd(bindir / "psql", "-X", "-w", "-qAt", "-v", "ON_ERROR_STOP=1",
                               *addr[:-1], "catalog", sql=sql, password=admin)

                catalog(example("pg-wal.sql").replace("'sw_test'", "'sw_catalog'"))
                result = fleet_test.exercise(exe, folder, port, admin_query, catalog,
                                             dict(auth, SW_READER=reader, SW_DECODER=password))
                return dict(engine=cmd(exe,"--version"), server="PostgreSQL "+version, **result)
            watch = watch_test.exercise(admin_query, [exe,"pg-track",*base[2:10],"--ca",ca],
                                        dict(auth, SQL_WITNESS_WAL_PASSWORD=password),folder,args.watch_ui)
            return dict(engine=cmd(exe,"--version"),server="PostgreSQL "+version,**watch)
        if not args.journal_size:
            wal = wal_test.exercise(admin_query, [*base[:1],"pg-track",*base[2:10],"--ca",ca], auth, folder, version, args.wal_load)
            if args.wal_load:
                return dict(engine=cmd(exe,"--version"), **wal)
        journal = journal_test.exercise(admin_query, [*base[:1],"pg-track",*base[2:10],"--ca",ca], auth, folder, version, args.journal_size)
        if args.journal_size:
            return journal
        admin_query("""
            CREATE SCHEMA ledger;
            SET search_path TO ledger;
        """ + example("window.sql") + """
            GRANT USAGE ON SCHEMA ledger TO witness_reader;
            GRANT SELECT ON ledger.orders, ledger.refunds TO witness_reader;
        """)
        admin_query(example("tree.sql") + " GRANT SELECT ON units TO witness_reader;")
        tree_html = folder / "tree-pg.html"
        tree = run(example("tree-before.sql"), example("tree-after.sql"), *qualification.FLAGS,
                   "--html", tree_html, "--fail-on", "lineage", code=1)
        qualification.validate_tree(tree, "exclusion")
        if args.example_report:
            (ROOT / "SQL-Witness-Tree-Postgres.html").write_bytes(tree_html.read_bytes())
        cycle = """WITH RECURSIVE seen(id) AS (
            SELECT 101 UNION SELECT o.id FROM seen s JOIN orders o
            ON o.id=CASE WHEN s.id=103 THEN 101 ELSE s.id+1 END)
            SELECT id,id AS val FROM seen"""
        ring = run(cycle, cycle, "--key", "id", "--lineage", "--focus", "[103]", "--column", "val",
                   "--trace-rows", "3", "--show-keys")["lineage"]
        assert ring["prioritized"] == 3 and {s["id"][0] for s in ring["sources"]} == {101,102,103}
        shadow = """WITH orders(id,amount) AS (
            SELECT 0,0 UNION ALL SELECT o.id,o.amount FROM orders o
        ) SELECT id,amount AS val FROM orders"""
        plain = run(shadow, shadow, "--key", "id", "--lineage", "--focus", "[102]", "--column", "val",
                    "--trace-rows", "1", "--show-keys")["lineage"]
        assert plain["discovery"][0]["recursive_ctes"] == 0 and plain["sources"][0]["id"] == [102]
        qualification.check_partitions(run)
        admin_query(example("effects.sql")+" GRANT SELECT ON entries, holds TO witness_reader;")
        checksum = "SELECT string_agg(id::text||'='||amount::text,',' ORDER BY id) FROM entries"
        original_values = admin_query(checksum)
        effects_summary = effects_test.exercise(run,folder,True,args.example_report)
        admin_query(example("causes.sql")+" GRANT SELECT ON sales TO witness_reader;")
        causal = causal_test.exercise(run,folder,True,args.example_report,ROOT/"examples")
        admin_query(example("screen.sql")+" GRANT SELECT ON public.ledger TO witness_reader;")
        serial = {}
        def remember(a, b, *flags):
            result = run(a, b, *flags)
            serial.update(result["lineage"])
            return result

        screening = screen_test.exercise(remember,folder/"screen.html")
        parallel = run(example("screen-before.sql"),example("screen-after.sql"),
                       *screen_test.FLAGS, "--scan-workers","4")["lineage"]
        assert serial.pop("scan_workers") == 1 and parallel.pop("scan_workers") == 4
        assert parallel == serial, "Parallel snapshot produced different lineage"
        # The compact path must preserve exact membership for a sparse subset.
        sparse = [example("screen-"+side+".sql").strip().rstrip(";")+" WHERE seq%2=1" for side in ["before","after"]]
        common = ["--key","id","--lineage","--explain","--focus","[1]","--column","total",
                  "--trace-rows","5","--screen-budget","101","--show-keys","--scan-workers","2"]
        compact = run(*sparse,*common,"--candidate-pool","4194304")["lineage"]
        assert compact == run(*sparse,*common,"--candidate-pool","8192")["lineage"]
        assert compact["screening"]["pool"] == 4096 and compact["explanation"]["minimum_size"] == 3
        if args.example_report:
            wide = folder/"screen-wide.html"
            screen_test.exercise(run, wide, 16)
            (ROOT/"SQL-Witness-Screen-Wide-Postgres.html").write_bytes(wide.read_bytes())
        assert admin_query("SELECT count(*) FROM public.ledger")=="8192"
        # A composite key must be excluded as a tuple, never as a product
        # of independent key lists. Both columns have repeated values.
        admin_query("""
            CREATE TABLE parts(batch int, code text, marked int, PRIMARY KEY(batch,code));
            INSERT INTO parts SELECT n,s,CASE WHEN n=4 AND s='b' THEN 1 ELSE 0 END
                FROM generate_series(1,4) n CROSS JOIN (VALUES ('a'),('b')) x(s);
            GRANT SELECT ON parts TO witness_reader;
        """)
        key_trial=run("SELECT 1 id, COUNT(*) total FROM parts",
                      "SELECT 1 id, COUNT(*)+COALESCE(SUM(marked),0) total FROM parts",
                      "--key","id","--lineage","--explain","--focus","[1]","--column","total",
                      "--trace-rows","1","--candidate-pool","8","--screen-budget","15","--show-keys")["lineage"]
        run("SELECT 1 id, COUNT(*) total FROM parts","SELECT 1 id, COUNT(*) total FROM parts",
            *common,"--candidate-pool","262145",code=2)
        assert key_trial["sources"][0]["id"]==[4,"b"]
        assert key_trial["explanation"]["minimum_size"]==1
        assert key_trial["explanation"]["solutions"][0]["delta"]==["-1","-2"]
        if args.example_report:
            (ROOT/"SQL-Witness-Screen-Postgres.html").write_bytes((folder/"screen.html").read_bytes())
        assert admin_query("SELECT sum(amount) FROM sales")=="140"
        assert admin_query(checksum)==original_values
        for op,expected in [("INTERSECT ALL",1),("EXCEPT ALL",0)]:
            sql = f"SELECT id,amount FROM entries {op} SELECT entry_id,amount FROM holds"
            mixed = run(sql,sql,"--lineage","--key","id","--focus","[3]","--column","amount",
                        "--all-effects","--show-keys","--trace-rows","3","--depth","2")["lineage"]
            assert mixed["prioritized"]==3
            assert int(mixed["cells"][0]["baseline"][0]["present"])==expected
            assert any(len(e["sources"])==2 for e in mixed["cells"][0]["effects"][0])
        if args.scale:
            scale.postgres(exe, folder, [*base[1:base.index("--before")], "--ca", ca],
                           auth, "PostgreSQL " + version, admin_query)
        if args.load:
            admin_query(qualification.DDL + """
                INSERT INTO load_units SELECT n,NULLIF((n+2)/4,0),(n-1)/4,((n-1)/4)%16,n%97+1
                FROM generate_series(1,100000) AS t(n);
                ANALYZE load_units;
                GRANT SELECT ON load_units TO witness_reader;""")
            check = "SELECT count(*),sum(id),sum(amount),sum(parent_id),sum(bucket),sum(zone) FROM load_units"
            original = admin_query(check)
            metrics = qualification.run_load(exe, folder, [*base[1:base.index("--before")], "--ca", ca],
                                             auth, "PostgreSQL " + version, args.baseline.resolve() if args.baseline else None)
            assert original == admin_query(check)
            metrics["source_unchanged"] = True
            (ROOT / "load-postgres.json").write_text(json.dumps(metrics, indent=2)+"\n", encoding="utf-8")

        def ledger(side):
            return example(f"window-{side}.sql").replace("FROM orders","FROM ledger.orders").replace("FROM refunds","FROM ledger.refunds")
        window = run(ledger("before"), ledger("after"), "--key", "seq", "--lineage", "--column", "balance",
                     "--focus", "[102]", "--show-keys")["lineage"]
        assert [v["display"] for v in window["cells"][0]["baseline"]] == ["1000","1000"]
        assert window["changed_paths"] == ["balance"] and not window["changed_effects"]
        assert window["method"] == "metadata" and not window["sources"]
        for query, direction in zip(window["queries"], ["ASC","DESC"]):
            paths = query["formula"]["outputs"]["balance"]
            assert not query["formula"]["partial"] and len(paths) == 6
            assert [p["input"] for p in paths if "role" not in p] == ["ledger.orders.amount","ledger.refunds.amount"]
            assert sum(p.get("role") == "partition" for p in paths) == 2
            assert sum("ORDER BY " + direction in p["steps"] for p in paths) == 2
        admin_query("SET search_path TO ledger;\n" + example("stages-extra.sql"))
        assert admin_query("SELECT count(*) FROM ledger.orders") == "10004"
        stage_flags = ["--key","seq","--lineage","--column","balance","--focus","[102]",
                       "--focus-only","--trace-rows","4","--depth","2","--show-keys"]
        stage_html = folder / "stages-pg.html"
        traced = run(ledger("before"),ledger("after"),*stage_flags,"--fail-on","lineage",
                     "--html",stage_html,code=1)["lineage"]
        assert traced["method"] == "exclusion" and traced["prioritized"] == 4
        for part,expected in zip(traced["discovery"], [{101,102},{102,103,104}]):
            assert (part["selects"],part["unions"],part["windows"],part["matched"]) == (4,1,1,len(expected))
            assert {traced["sources"][i]["id"][0] for i in part["sources"]} == expected
        assert traced["changed_effects"] == [0] and traced["tested"] == 10
        assert {s["id"][0] for s in traced["sources"]} == {101,102,103,104}
        effects = [{traced["sources"][e["sources"][0]]["id"][0]:e["result"].get("display")
                    for e in side} for side in traced["cells"][0]["effects"]]
        assert effects == [{101:"500",102:None},{102:None,103:"250",104:"1250"}]
        duplicate = """WITH u(id,amount) AS (
            SELECT id,amount FROM public.orders WHERE id=101
            UNION SELECT id AS amount,amount AS id FROM ledger.orders WHERE id=101)
            SELECT id,amount FROM u"""
        duplicated = run(duplicate,duplicate,"--key","id","--lineage","--focus","[101]",
                         "--trace-rows","2","--depth","2","--show-keys")["lineage"]
        assert duplicated["prioritized"] == 2
        assert {r["table"] for r in duplicated["sources"]} == {"public.orders","ledger.orders"}
        assert duplicated["cells"][0]["effects"][0] == [{"sources":[0,1],"result":{"present":False}}]
        limited = """WITH w AS (SELECT id, SUM(amount) OVER win AS val FROM public.orders
                     WINDOW win AS (PARTITION BY region ORDER BY id DESC ROWS 1 PRECEDING))
                     SELECT id,val FROM w"""
        f = run(limited,limited,"--key","id","--lineage","--focus","[102]","--column","val",
                "--trace-rows","2","--show-keys")["lineage"]
        assert f["prioritized"] == 2 and {s["id"][0] for s in f["sources"]} == {102,103}
        if args.example_report:
            (ROOT / "SQL-Witness-Stages-Postgres.html").write_bytes(stage_html.read_bytes())
        admin_query(example("focus.sql") + " GRANT SELECT ON payments TO witness_reader;")
        fa, fb = example("focus-before.sql"), example("focus-after.sql")
        pg_html = folder / "focus-pg.html"
        impact = run(fa, fb, *FLAGS, "--show-keys", "--html", pg_html, "--fail-on", "lineage", code=1)
        validate(impact, "exclusion")
        assert admin_query("SELECT count(*) FROM payments") == "100003"
        assert reader.encode() not in pg_html.read_bytes()
        if args.example_report:
            (ROOT / "SQL-Witness-Postgres.html").write_bytes(pg_html.read_bytes())
        detail = "SELECT id, amount FROM payments"
        scoped = run(detail,detail,"--key","id","--lineage","--focus","[100003]","--focus-only","--max-rows","1",
                     "--trace-rows","1","--show-keys")
        assert scoped["scope"] == "focus_only" and scoped["difference"]["unchanged"] == 1
        assert scoped["lineage"]["sources"][0]["id"] == [100003,"TR"]
        assert not scoped["lineage"]["cells"][0]["effects"][0][0]["result"]["present"]
        safe = run(fa, fb, *FLAGS, "--counts-only")
        assert safe["sampled"] and safe["tested"] == 6 and safe["affected_sources"] == 3
        assert "TR" not in str(safe) and "payments" not in str(safe)
        # Removing either tied maximum alone leaves the cell unchanged.
        tied = "SELECT region, MAX(amount) AS total FROM public.orders GROUP BY region;"
        switches = ["--key","region","--lineage","--focus",'["TR"]',"--trace-rows","3","--depth","2"]
        pair = run(tied,tied,*switches,"--show-keys")["lineage"]
        assert pair["tested"] == 6 and not pair["sampled"]
        assert pair["cells"][0]["effects"][0] == [{"sources":[0,1],"result":{"present":True,"display":"250"}}]
        masked = run(tied,tied,*switches)["lineage"]
        assert all(set(source) == {"table"} for source in masked["sources"])
        assert "display" not in masked["cells"][0]["effects"][0][0]["result"]
        joined = """SELECT a.region, SUM(a.amount) AS total
                    FROM public.orders AS a JOIN ledger.orders AS b ON a.id=b.id
                    WHERE b.region='TR' GROUP BY a.region; -- ignored"""
        linked=run(joined,joined,*switches,"--show-keys")["lineage"]
        assert {s["table"] for s in linked["sources"]} == {"public.orders","ledger.orders"}
        assert len(linked["cells"][0]["effects"][0]) == 3 and linked["candidate_truncated"]
        ranked=joined.replace("SUM(a.amount)","SUM(b.amount)")
        one=run(ranked,ranked,"--key","region","--lineage","--column","total","--focus",'["TR"]',
                "--trace-rows","1","--show-keys")["lineage"]
        assert one["sources"][0]["table"] == "ledger.orders" and one["candidate_truncated"]
        # Check key binding and relation spans with quoted identifiers and Unicode comments.
        quoted = """SELECT /* sipariş */ "P".region, max("P".amount) AS total FROM "orders" AS "P" GROUP BY "P".region;"""
        assert run(quoted,quoted,*switches)["lineage"]["tested"] == 6
        bad = "SELECT label AS region, order_id AS total FROM labels"
        run(bad,bad,"--key","region","--lineage","--focus",'["a"]',"--trace-rows","1",code=2)
        run(tied,tied,"--key","region","--lineage","--trace-rows","1",code=2)
        assert run("WITH q AS ("+tied[:-1]+") SELECT region,total FROM q",tied,*switches)["lineage"]["tested"] == 6
        run("WITH RECURSIVE q AS ("+tied[:-1]+" LIMIT 3) SELECT region,total FROM q",tied,*switches,code=2)
        a, b = example("before.sql"), example("after.sql")
        demo = json.loads(cmd(exe, "demo", "--show-keys", "--json"))
        replay = json.loads(cmd(exe, "replay", "--input", ROOT / "examples/orders.jsonl", "--show-keys", "--json"))
        assert run(a, b, "--show-keys", "--fail-on", "any", code=1) == replay == demo
        assert run(example("pg-before.sql"), example("pg-after.sql"), "--show-keys") == demo
        flags = ["--key", "region,id"]
        left = "SELECT region,id,amount,true active,NULL::text note FROM orders"
        right = "SELECT region,id,amount+1 amount,false active,'İzmir' note FROM orders WHERE id<>102"
        report = folder / "audit.html"
        keyed = run(left, right, *flags, "--show-keys", "--html", report, "--lineage",
                    "--column", "amount", "--focus", '["TR",101]')
        d = keyed["difference"]
        line = keyed["lineage"]
        assert line["method"] == "metadata" and not line["sources"] and len(line["cells"]) == 1
        assert line["queries"][0]["origins"]["amount"] == {"schema":"public","table":"orders","column":"amount"}
        assert line["queries"][1]["origins"]["amount"] is None
        assert line["queries"][1]["formula"]["outputs"]["amount"] == [{"input":"orders.amount","steps":["+"]}]
        assert line["queries"][1]["formula"]["controls"][0]["steps"][-1] == "WHERE"
        assert [c["display"] for c in line["cells"][0]["baseline"]] == ["500", "501"]
        rename = run("SELECT id,amount AS cents FROM orders", "SELECT id,amount AS cents FROM orders",
                     "--key", "id", "--lineage", "--column", "cents")
        assert rename["lineage"]["queries"][0]["origins"]["cents"]["column"] == "amount"
        assert "display" not in rename["lineage"]["cells"][0]["baseline"][0]
        run(a, b, "--lineage", code=2)
        drift = run("SELECT 1 id,id AS origin FROM orders WHERE id=103",
                    "SELECT 1 id,order_id AS origin FROM labels WHERE order_id=103",
                    "--key", "id", "--lineage", "--fail-on", "lineage", code=1)
        assert drift["difference"]["unchanged"] == 1
        assert drift["lineage"]["changed_origins"] == ["origin"]
        assert d["modified"] == 2 and d["removed"] == 1 and d["cells"] == {"active":2, "amount":2, "note":2}
        assert "PostgreSQL" in report.read_text(encoding="utf-8")
        redacted = run(left, right, *flags, "--counts-only")
        assert redacted["modified"] == 2 and "İzmir" not in json.dumps(redacted, ensure_ascii=False)
        run(a, b, trusted=False, code=2)
        run(a, b, "--max-rows", "2", code=2)
        run(a, b + "\nSELECT 2;", code=2)
        run(a, "SELECT 1 group_key,2 row_id,1.2::numeric value WHERE false", code=2)
        run(a, "SELECT 1 group_key,2 row_id,NULL::int value", code=2)
        run(a, "SELECT 1 group_key,item row_id,1 value FROM private_data", code=2)
        run(left, left+" UNION ALL "+left, *flags, code=2)
        run(a, "SELECT 1 group_key,2 row_id,3 value FROM pg_sleep(2)", "--timeout-ms", "100", code=2)
        # Let the role attempt DML so read-only protection is tested independently of grants.
        admin_query("GRANT UPDATE ON orders TO witness_reader;")
        run(a, "UPDATE orders SET amount=0 RETURNING region group_key,id row_id,amount value", code=2)
        admin_query("REVOKE UPDATE ON orders FROM witness_reader;")
        assert admin_query("SELECT sum(amount) FROM orders") == "1250"
        state = """SELECT current_setting('transaction_read_only') group_key,
                    current_setting('transaction_isolation') row_id,
                    ssl::int value FROM pg_stat_ssl WHERE pid=pg_backend_pid()"""
        assert run(state,"SELECT 'on'::text group_key,'repeatable read'::text row_id,1 value")["unchanged"] == 1
        for disconnect in (False, True):
            before.write_text("SELECT region group_key,id row_id,amount value FROM orders CROSS JOIN pg_sleep(2)", encoding="utf-8")
            after.write_text(a, encoding="utf-8")
            with subprocess.Popen([*base, "--ca", ca], env=auth, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as p:
                for _ in range(40):
                    pid = admin_query("SELECT pid FROM pg_stat_activity WHERE application_name='sql-witness' AND wait_event='PgSleep'")
                    if pid:
                        break
                    time.sleep(.025)
                assert pid.isdigit()
                if disconnect:
                    assert admin_query(f"SELECT pg_terminate_backend({int(pid)})") == "t"
                else:
                    admin_query("UPDATE orders SET amount=700 WHERE id=101;")
                out, err = p.communicate(timeout=10)
                if disconnect:
                    assert p.returncode == 2 and not out
                else:
                    assert p.returncode == 0 and json.loads(out)["unchanged"] == 1, err
                    assert admin_query("SELECT sum(amount) FROM orders") == "1450"
        return {"engine": cmd(exe, "--version"), "server": "PostgreSQL " + version,
                "tls_verified": True, "untrusted_ca_rejected": True, "read_only": True,
                "snapshot_during_commit": True, "timeout": True, "disconnect": True,
                "restricted_role": True, "keyed_diff": True, "export_parity": True,
                "recursive_cte": True, "grouped_window": True, "recursive_cycle": True,
                "partition_filter": True,
                "record_effects": effects_summary["affected_cells"], "correlated": True, "set_operations":True,
                "wal":wal, "journal":journal,"causal": causal, "screening": screening, "parallel_snapshot_equal": True,
                "stage_rows": 10005, "multistage": True, "focus_only": True, "record_exclusion": True, "focus_rows": 100003, "window_union": True, "expression_paths": True, "column_lineage": True, "empty_type_check": True, "partial_output_rejected": True}
    finally:
        if container:
            cmd("docker", "rm", "-f", "-v", container)
        elif (cluster / "postmaster.pid").exists():
            cmd(*ctl, "-m", "fast", "stop")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O")
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    parser.add_argument("--pg-bin", type=Path, required=True)
    parser.add_argument("--docker", choices=["16","17","18","19"], help="Use a fresh local Docker image for the selected server version")
    parser.add_argument("--load", action="store_true")
    parser.add_argument("--fleet-test", action="store_true", help="Check two databases, webhook recovery and history in Chrome")
    parser.add_argument("--soak-seconds", type=int, help="Sustain 8 local writers and exercise recovery (10 to 86400 seconds)")
    parser.add_argument("--upgrade-from", type=Path, help="Seed --observe-test with a previous SQL Witness executable")
    parser.add_argument("--observe-test", action="store_true", help="Verify anomalies, historical queries and OTLP on loopback")
    parser.add_argument("--watch-test", action="store_true", help="Check the continuous pgoutput consumer on a disposable cluster")
    parser.add_argument("--watch-ui", action="store_true", help="Also test the live dashboard in Chrome")
    parser.add_argument("--wal-load", action="store_true", help="Run concurrent writers against a disposable pgoutput slot")
    parser.add_argument("--journal-size", type=int, default=0, help="Run the disposable change journal load test")
    parser.add_argument("--wide", type=int, help="Run the isolated million-key validation instead of the compatibility suite")
    parser.add_argument("--scale", action="store_true")
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--example-report", action="store_true")
    parser.add_argument("--openssl", default="openssl")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        print(json.dumps(exercise(args.exe.resolve(), args.pg_bin.resolve(), args.openssl, Path(directory), args.docker), indent=2))
