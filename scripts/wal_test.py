"""Integration coverage for the disposable cluster in postgres_test.py only."""
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import secrets
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]


def exercise(admin, base, auth, folder, server, load):
    password = secrets.token_urlsafe(36)
    admin(f"CREATE ROLE witness_wal LOGIN REPLICATION PASSWORD '{password}'")
    admin((ROOT / "examples/pg-wal.sql").read_text(encoding="utf8"))
    state = folder / "wal.swtrack"
    ack = "--ack-wal"

    def position():
        return admin("SELECT confirmed_flush_lsn FROM pg_replication_slots WHERE slot_name='sw_test'")

    def track(*flags, code=0, path=state, role="witness_wal", secret=password):
        saved = path.read_bytes() if path.exists() else None
        result = subprocess.run([*base, "--state", path, "--manifest", ROOT/"examples/pg-wal.json",
                                 "--wal-slot", "sw_test", "--publication", "sw_test_pub",
                                 "--wal-user", role, *flags],
                                env=dict(auth, SQL_WITNESS_WAL_PASSWORD=secret),
                                capture_output=True, timeout=70)
        if result.returncode != code:
            saved_cursor = json.loads(path.read_bytes().split(b"\n", 2)[2])["journal"] if path.exists() else None
            raise AssertionError((code, result.returncode, result.stderr.decode(errors="replace"), position(), saved_cursor))
        if code == 2:
            assert not result.stdout and path.read_bytes() == saved
            return None
        data = json.loads(result.stdout)
        assert data["mode"] == "postgres_wal"
        return data

    initial = position()
    assert track()["executed"] == 3
    track(ack, code=2, role="witness_reader", secret=auth["SQL_WITNESS_PGPASSWORD"])
    track(ack, code=2, secret=secrets.token_urlsafe(36))
    assert position() == initial
    admin("BEGIN; UPDATE wal_sales SET amount=0; ROLLBACK;")
    assert track()["reused"] == 3
    admin("BEGIN; INSERT INTO wal_tags VALUES(2,'b'); DELETE FROM wal_tags WHERE id=1; COMMIT;")
    first = track()
    assert first["events"] == 2 and first["transactions"] == first["executed"] == 1
    assert first["changed_tables"] == ["public.wal_tags"] and position() == initial
    assert track()["events"] == 0
    admin("UPDATE wal_sales SET amount=101 WHERE id=1")
    track(ack, "--max-rows", "1", code=2)
    assert position() == initial
    report = folder / "wal.html"
    report.write_text("existing", encoding="utf8")
    track(ack, "--html", report, code=2)
    assert position() == initial and report.read_text(encoding="utf8") == "existing"
    report = folder / "update-wal.html"
    update = track(ack, "--fail-on", "any", "--html", report, code=1)
    assert "WAL" in report.read_text(encoding="utf8") and update["cursor"] in report.read_text(encoding="utf8")
    assert update["executed"] == update["affected"] == 2 and update["events"] == 1
    def lsn(value):
        return tuple(int(part, 16) for part in value.split("/"))

    assert lsn(position()) == lsn(update["cursor"]) > lsn(initial)
    admin("TRUNCATE wal_tags")
    assert track(ack)["events"] == 1
    assert track(ack)["reused"] == 3

    if load:
        # A late commit with a smaller xid must still be processed after a
        # later writer committed first. Poll before allowing the late COMMIT.
        with ThreadPoolExecutor(max_workers=1) as pool:
            late = pool.submit(admin, "BEGIN; UPDATE wal_sales SET amount=amount+1 WHERE id=2; "
                               "SELECT pg_sleep(4); COMMIT;")
            for _ in range(60):
                if admin("SELECT count(*) FROM pg_stat_activity WHERE wait_event='PgSleep'") == "1":
                    break
                time.sleep(.025)
            else:
                raise AssertionError("Writer did not reach the pending transaction")
            admin("UPDATE wal_sales SET amount=amount-1 WHERE id=3")
            early = track(ack)
            assert early["events"] == early["transactions"] == 1 and not late.done()
            late.result()
            assert track(ack)["events"] == 1

    writers, rounds, width = (8, 500, 16) if load else (2, 10, 4)

    def write(i):
        # Disjoint keys permit independent commits. A rolled back batch must
        # never contribute to either the reported events or the SQL result.
        sql = f"UPDATE wal_sales SET amount=amount+1 WHERE id BETWEEN {1+i*width} AND {(i+1)*width};"
        admin(("BEGIN; " + sql + " COMMIT;\n") * rounds + "BEGIN; " + sql + " ROLLBACK;")

    start = time.perf_counter()
    reads = []
    with ThreadPoolExecutor(max_workers=writers) as pool:
        jobs = [pool.submit(write, i) for i in range(writers)]
        while not all(job.done() for job in jobs):
            reads.append(track(ack))
        for job in jobs:
            job.result()
    reads.append(track(ack))
    elapsed = time.perf_counter() - start
    events = sum(r["events"] for r in reads)
    commits = sum(r["transactions"] for r in reads)
    assert commits == writers * rounds and events == commits * width, (commits, events)
    assert all(r["reused"] == (1 if r["events"] else 3) for r in reads)
    assert int(admin("SELECT sum(amount) FROM wal_sales")) == 12801 + events
    assert track(ack)["events"] == 0
    full = folder / "full.swtrack"
    track(path=full)

    def queries(path):
        return json.loads(path.read_bytes().split(b"\n", 2)[2])["queries"]

    assert queries(full) == queries(state)
    if load:
        with ThreadPoolExecutor(max_workers=writers) as pool:
            jobs = [pool.submit(admin, "UPDATE wal_sales SET amount=amount+1 WHERE id=1;\n" * 50)
                    for _ in range(writers)]
            for job in jobs:
                job.result()
        hot = track(ack)
        assert hot["events"] == hot["transactions"] == writers * 50
        assert int(admin("SELECT amount FROM wal_sales WHERE id=1")) == 101 + rounds + writers * 50
        assert track(ack)["events"] == 0
        full = folder / "hot-full.swtrack"
        track(path=full)
        assert queries(full) == queries(state)
    admin("UPDATE wal_sales SET amount=0 WHERE id=1")
    admin("SELECT count(*) FROM pg_logical_slot_get_binary_changes('sw_test',NULL,NULL,"
          "'proto_version','1','publication_names','sw_test_pub')")
    track(ack, code=2)
    admin("ALTER PUBLICATION sw_test_pub SET (publish='insert')")
    track(path=full, code=2)
    admin("SELECT pg_drop_replication_slot('sw_test'); DROP PUBLICATION sw_test_pub; DROP TABLE wal_tags,wal_sales;")
    return dict(server="PostgreSQL " + server, scope="local_synthetic", writers=writers,
                late_commit_checked=load, hot_key_commits=writers * 50 if load else 0,
                commits=commits, events=events, rollbacks=writers, polls=len(reads),
                elapsed_ms=round(elapsed*1000, 2), events_per_second=round(events/elapsed, 2),
                full_refresh_equal=True, replay_events=0, failed_read_preserved=True,
                external_advance_rejected=True, incomplete_publication_rejected=True)
