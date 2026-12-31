"""Two disposable databases. All HTTP requests stay on the loopback interface."""
from contextlib import closing
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import sqlite3
import subprocess
from threading import Thread
import time
from urllib.request import build_opener, ProxyHandler

ROOT = Path(__file__).resolve().parents[1]


def exercise(exe, folder, port, sales, catalog, auth):
    received = []
    online = False

    class Receiver(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            assert self.path == "/secret-path"
            assert data["id"] == self.headers["Idempotency-Key"]
            assert set(data) == {"schema_version", "id", "type", "source", "time_ms", "generation",
                                 "events", "transactions", "affected", "changed_cells"}
            assert data["source"] == "sales" and data["type"] == "sql-witness.impact"
            received.append((online, data))
            self.send_response(204 if online else 503)
            self.end_headers()

    server = ThreadingHTTPServer(("127.0.0.1", 0), Receiver)
    Thread(target=server.serve_forever, daemon=True).start()
    env = dict(auth, SW_HOOK=f"http://127.0.0.1:{server.server_port}/secret-path")
    cfg = folder / "monitor.json"
    state = folder / "states"
    base = [exe, "pg-monitor", "--config", cfg, "--state-dir", state, "--ack-wal",
            "--interval-ms", "200", "--retries", "0"]
    common = dict(host="127.0.0.1", port=int(port), ca="ca.pem", user="witness_reader",
                  wal_user="witness_wal", publication="sw_test_pub", password_env="SW_READER",
                  wal_password_env="SW_DECODER", manifest=str(ROOT / "examples/pg-wal.json"))
    first = dict(common, name="sales", database="postgres", wal_slot="sw_test", webhook_env="SW_HOOK")
    second = dict(common, name="catalog", database="catalog", wal_slot="sw_catalog")

    def configure(*sources):
        cfg.write_text(json.dumps(dict(sources=sources)), encoding="utf8")

    def run(*extra, code=0, overrides=None):
        p = subprocess.run([*base, "--max-polls", "1", *extra], capture_output=True, timeout=30,
                           env=overrides or env)
        assert p.returncode == code, (p.returncode, p.stderr[-600:])
        assert b"secret-path" not in p.stdout + p.stderr
        return {r["source"]: r for r in map(json.loads, p.stdout.splitlines())}

    def query(sql):
        with closing(sqlite3.connect(state / "sales.sqlite")) as db:
            return db.execute(sql).fetchone()

    try:
        configure(first, dict(second, wal_slot="sw_test"))
        run(code=2)
        assert not state.exists()
        configure(first, second)
        assert {x["kind"] for x in run().values()} == {"baseline"}
        sales("UPDATE wal_sales SET amount=amount+1 WHERE id<=8")
        catalog("UPDATE wal_tags SET label='beta'")
        reports = run()
        assert reports["sales"]["changed_cells"] == 9 and reports["catalog"]["changed_cells"] == 1
        attempts, status = query("SELECT attempts,last_status FROM outbox")
        assert attempts >= 1 and status == 503
        assert received and not received[0][0]
        isolated = run(code=2, overrides=dict(env, SW_HOOK=env["SW_HOOK"]+"-other"))
        assert isolated["sales"]["kind"] == "error" and isolated["catalog"]["kind"] == "idle"
        assert query("SELECT count(*) FROM outbox") == (1,)
        online = True
        http = build_opener(ProxyHandler({}))
        with (folder / "events").open("wb") as log, subprocess.Popen(
            [*base, "--dashboard", "0", "--keep", "100"], env=env, stdout=log, stderr=subprocess.PIPE
        ) as proc:
            try:
                root = proc.stderr.readline().decode().strip()
                assert root.startswith("http://127.0.0.1:"), root

                def wait_for(predicate):
                    for _ in range(150):
                        with http.open(root + "status", timeout=3) as r:
                            body = r.read()
                            assert b"secret-path" not in body and b"SW_READER" not in body
                            group = json.loads(body).get("sources", {})
                        if group and all("latest" in d for d in group.values()) and predicate(group):
                            return group
                        time.sleep(.06)
                    raise AssertionError("No expected update in 9 seconds")

                previous = wait_for(lambda g: g["sales"]["latest"]["history"]["delivered"] == 1)
                assert previous["sales"]["totals"]["alerts"] == 0
                assert previous["sales"]["alerts"][0]["changed_cells"] == 9
                assert received[-1] == (True, received[0][1])
                for i, rows in enumerate([12, 48, 3, 96, 24], 1):
                    sales(f"UPDATE wal_sales SET amount=amount+1 WHERE id<={rows}")
                    catalog(f"INSERT INTO wal_tags SELECT n,'new' FROM generate_series({i*100},{i*100+2*i}) AS n")
                    sample = wait_for(lambda g: all(x["totals"]["alerts"] == i for x in g.values())
                                      and g["sales"]["latest"]["history"]["delivered"] == i+1)
                    time.sleep(.25)
                assert len([v for ok, v in received if ok]) == 6
                assert sample["sales"]["totals"]["events"] == 183
                assert sample["catalog"]["totals"]["events"] == 35
                with http.open(root+"metrics",timeout=5) as f:
                    metrics=f.read().decode()
                    assert f.headers.get_content_type()=="text/plain"
                    for name,events in [("sales",183),("catalog",35)]:
                        assert f'sql_witness_events_total{{source="{name}"}} {events}\n' in metrics
                    assert "wal_sales" not in metrics and "secret-path" not in metrics
                (ROOT / "target/fleet-recording.json").write_text(json.dumps(sample), encoding="utf8")
                subprocess.run(["node", "scripts/fleet-test.mjs", root], cwd=ROOT, check=True, timeout=45)
            finally:
                proc.terminate()
                proc.wait(timeout=10)
        run("--keep", "3")
        assert query("SELECT count(*) FROM measurements") == (3,)
        assert query("SELECT delivered FROM metadata") == (6,)
        assert query("SELECT count(*) FROM outbox") == (0,)
        assert b"secret-path" not in (state / "sales.sqlite").read_bytes()
        # Rule state is per source and survives one-shot process restarts.
        (folder/"rules.json").write_text(json.dumps([dict(name="repeat",metric="events",
             min=1,consecutive=2,cooldown_ms=60000)]),encoding="ascii")
        configure(dict(second,rules="rules.json"))
        for i in range(3):
            catalog(f"UPDATE wal_tags SET label='test{i}' WHERE id=1")
            row=run()["catalog"]
            assert row["alert"] == (i==1)
            assert row["active_rules"] == (["repeat"] if i else [])
        cmd=[exe,"pg-history","--history",state/"catalog.sqlite","--from-ms",str(row["time_ms"])]
        summary=json.loads(subprocess.check_output([*cmd,"--to-ms",str(row["time_ms"]+1)],env=env))
        assert summary["totals"]["samples"]==1 and summary["totals"]["cells"]==1
        invalid=subprocess.run([*cmd,"--to-ms",str(row["time_ms"])],env=env,capture_output=True)
        assert invalid.returncode==2
        return dict(databases=2, alarm_restart=True, history_range=True, metrics=True, webhook_delivered=6, retry_after_restart=True,
                    isolated_failure=True, history_limit=3, browser_widths=[1360, 390])
    finally:
        server.shutdown()
        server.server_close()
