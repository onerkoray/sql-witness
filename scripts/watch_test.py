"""Only called with the temporary cluster from postgres_test.py."""
from http.client import HTTPConnection
import json
from pathlib import Path
from queue import Queue, Empty
import subprocess
from threading import Thread
from time import monotonic
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parents[1]


def exercise(admin, base, auth, folder, ui):
    state = folder / "live.swtrack"
    alerts = folder / "notifications"
    flags = [*base, "--manifest", ROOT / "examples/pg-wal.json", "--state", state,
             "--wal-slot", "sw_test", "--publication", "sw_test_pub", "--wal-user", "witness_wal",
             "--ack-wal", "--watch", "--alerts", alerts, "--interval-ms", "150"]

    def position():
        return admin("SELECT confirmed_flush_lsn FROM pg_replication_slots WHERE slot_name='sw_test'")

    def run(*args, code=0):
        p = subprocess.run([*args], env=auth, capture_output=True, timeout=30)
        assert p.returncode == code, (code, p.returncode, p.stderr[-400:])
        return [json.loads(line) for line in p.stdout.splitlines()] if not code else []

    run(*(x for x in flags if x != "--ack-wal"), "--max-polls", "1", code=2)
    run(*flags, "--max-polls", "1", "--show-keys", code=2)
    run(*flags, "--max-polls", "1", "--html", folder/"bad.html", code=2)
    run(*flags[:-2], "--max-polls", "1", "--interval-ms", "0", code=2)
    run(*flags, "--max-polls", "1", "--webhook-env", "SW_HOOK", code=2)
    assert not state.exists()
    if ui:
        flags.extend(["--history", folder / "history.sqlite"])

    start = monotonic()
    proc = subprocess.Popen([*flags, "--dashboard", "0"], stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE, env=auth)
    messages = Queue()

    def capture():
        for line in proc.stdout:
            messages.put(json.loads(line))
        messages.put(None)

    Thread(target=capture, daemon=True).start()

    def receive(kind):
        deadline = monotonic() + 25
        while monotonic() < deadline:
            try:
                data = messages.get(timeout=10)
            except Empty as error:
                raise AssertionError(("No watch output",admin("SELECT pg_current_wal_insert_lsn(),pg_current_wal_flush_lsn(),(SELECT confirmed_flush_lsn FROM pg_replication_slots WHERE slot_name='sw_test'),state,wait_event,left(query,120) FROM pg_stat_activity WHERE application_name='sql-witness'"))) from error
            if data is None:
                raise AssertionError(proc.stderr.read()[-600:])
            if data["kind"] == kind:
                return data
            assert data["kind"] == "idle", (kind, data)
        raise AssertionError("Missing " + kind)

    try:
        url = proc.stderr.readline().decode().strip()
        local = urlsplit(url)
        assert local.hostname == "127.0.0.1" and len(local.path) == 34, url

        def request(path, host=None, method="GET", status=200):
            conn = HTTPConnection("127.0.0.1", local.port, timeout=5)
            conn.request(method, path, headers={"Host": host} if host else {})
            response = conn.getresponse()
            assert response.status == status, response.status
            result = response.read()
            if status == 200:
                assert response.getheader("Cache-Control") == "no-store"
                assert "frame-ancestors 'none'" in response.getheader("Content-Security-Policy")
                assert not response.getheader("Access-Control-Allow-Origin")
            conn.close()
            return result

        def snapshot():
            return json.loads(request(local.path + "status"))

        first = receive("baseline")
        assert first["executed"] == 3 and not first["alert"]
        sample = state.read_bytes()
        assert receive("idle")["reused"] == 3 and state.read_bytes() == sample
        assert receive("idle")["generation"] == first["generation"]
        assert b"SQL Witness" in request(local.path)
        request("/", status=404)
        request(local.path+"status", "other.example", status=404)
        request(local.path+"status", method="POST", status=404)
        request(local.path+"../live.swtrack", status=404)
        assert snapshot()["totals"]["alerts"] == 0
        run(*flags, "--max-polls", "1", code=2)
        admin("BEGIN; UPDATE wal_sales SET amount=0; ROLLBACK; UPDATE wal_sales SET amount=amount WHERE id=1")
        same = receive("change")
        assert same["events"] == 1 and not same["alert"] and same["affected"] == 0
        assert not list(alerts.glob("*.json"))
        marked = monotonic()
        admin("BEGIN; UPDATE wal_sales SET amount=amount+1 WHERE id<=4; COMMIT;")
        changed = receive("impact")
        latency = round((monotonic()-marked)*1000, 2)
        assert changed["transactions"] == 1 and changed["events"] == 4
        assert changed["changed_cells"] == 5 and changed["affected"] == 2 and changed["reused"] == 1
        assert changed["alert"] and snapshot()["totals"]["alerts"] == 1
        report = next(alerts.glob("*.json")).read_bytes()
        assert json.loads(report)["generation"] == changed["generation"]
        assert all(x not in report for x in [b'"id":', b"SELECT ", auth["SQL_WITNESS_WAL_PASSWORD"].encode()])
        # Two persistent connections. Terminate only our temporary decoder.
        pids = "SELECT pid FROM pg_stat_activity WHERE application_name='sql-witness'"
        assert len(admin(pids).splitlines()) == 2
        assert admin("SELECT pg_terminate_backend(pid) FROM pg_stat_activity "
                     "WHERE application_name='sql-witness' AND usename='witness_wal'") == "t"
        assert receive("retry")["attempt"] == 1
        admin("UPDATE wal_tags SET label='second' WHERE id=1")
        tag = receive("impact")
        assert tag["events"] == tag["changed_cells"] == tag["executed"] == 1
        assert len(list(alerts.glob("*.json"))) == 2
        # A burst must be fully consumed even if it overlaps multiple polls.
        admin("BEGIN; UPDATE wal_sales SET amount=amount+1; COMMIT;\n" * 50)
        burst = 0
        while burst < 6400:
            part = receive("impact")
            burst += part["events"]
        assert burst == 6400
        quiet = receive("idle")
        assert isinstance(quiet["wal_deferred"], bool)
        if quiet["wal_deferred"]:
            confirmed = position()
            # PostgreSQL versions differ in how they pad hexadecimal LSNs.
            def lsn(raw):
                return tuple(int(x,16) for x in raw.split("/"))
            assert lsn(quiet["cursor"]) == lsn(confirmed), (quiet["cursor"],confirmed)
        live = snapshot()
        assert live["totals"]["events"] == 6406 and live["totals"]["transactions"] == 53
        assert live["last_change"]["alert"]
        if ui:
            (ROOT / "target/watch-recording.json").write_text(json.dumps(live), encoding="utf8")
            subprocess.run(["node", "scripts/dashboard-test.mjs", url], check=True, cwd=ROOT, timeout=90,
                           stdout=subprocess.DEVNULL)
        # Make the notification destination unavailable after startup.
        before = position()
        parked = folder / "saved"
        alerts.rename(parked)
        alerts.write_text("occupied",encoding="utf8")
        admin("UPDATE wal_sales SET amount=amount+1 WHERE id=1")
        assert proc.wait(timeout=15) == 2
        assert position() == before
        interrupted = state.read_bytes()
        saved = json.loads(interrupted.split(b"\n", 2)[2])
        assert saved["pending_alert"]["changed_cells"] == 2
        if ui:
            assert saved["pending_history"]["report"] == saved["pending_alert"]
        alerts.unlink()
        parked.rename(alerts)
    finally:
        if proc.poll() is None:
            proc.kill()
        proc.wait(timeout=10)
        proc.stdout.close()
        proc.stderr.close()

    files = len(list(alerts.glob("*.json")))
    if ui:
        run(*flags[:-2], "--max-polls", "1", code=2)
        assert position() == before
    resumed = run(*flags, "--max-polls", "2")
    assert len(resumed) == 2 and all(r["events"] == 0 for r in resumed)
    assert position() != before and len(list(alerts.glob("*.json"))) == files + 1
    # Simulate a crash after the atomic link and before clearing the pending
    # item. Redelivery must recognize the already published bytes.
    state.write_bytes(interrupted)
    retried, = run(*flags, "--max-polls", "1")
    assert retried["events"] == 0 and len(list(alerts.glob("*.json"))) == files + 1
    admin("UPDATE wal_tags SET label='third' WHERE id=1")
    small, = run(*flags, "--max-polls", "1", "--min-cells", "2")
    assert small["kind"] == "change" and not small["alert"]
    admin("UPDATE wal_tags SET label='last' WHERE id=1")
    if ui:
        assert small["history"]["stored"] == retried["history"]["stored"] + 1
        assert retried["history"]["stored"] == resumed[-1]["history"]["stored"] + 1
        run(*flags, "--max-polls", "1", "--counts-only", code=2)
        flags[-1] = folder / "private.sqlite"
    masked, = run(*flags, "--max-polls", "1", "--counts-only")
    assert masked["alert"] and "queries" not in masked and "changed_tables" not in masked
    admin("SELECT pg_drop_replication_slot('sw_test')")
    return dict(scope="local_synthetic", interval_ms=150, observed_commit_and_poll_ms=latency,
                elapsed_ms=round((monotonic()-start)*1000,2), burst_events=burst, burst_transactions=50,
                retry_recovered=True, checkpoint_lock=True, notification_recovered=True,
                no_duplicate_replay=True, deferred_poll=quiet["wal_deferred"], counts_only=True, dashboard_http=True, chrome=ui)
