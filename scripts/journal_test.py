"""Exercise only the disposable PostgreSQL cluster owned by postgres_test.py."""
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]


def exercise(admin, base, auth, folder, server, size=0):
    state = folder / "pg.swtrack"
    manifest = folder / "pg.json"
    manifest.write_bytes((ROOT/"examples/pg-track.json").read_bytes())
    if size:
        assert 1024 <= size <= 4194304
        admin(f"""INSERT INTO orders SELECT i, (i%128)::text, 100
                  FROM generate_series(1000,{size+996}) AS i; ANALYZE orders;""")
        queries = json.loads(manifest.read_bytes())["queries"]
        queries[0] = dict(name="amounts",key=["region"],sql="SELECT region, sum(amount)::bigint AS amount FROM public.orders GROUP BY region")
        manifest.write_text(json.dumps({"queries":queries}),encoding="utf8")
    admin((ROOT/"examples/pg-journal.sql").read_text(encoding="utf8"))

    def track(*flags, code=0):
        saved = state.read_bytes() if state.exists() else None
        started = time.perf_counter()
        p = subprocess.run([*base,"--state",state,"--manifest",manifest,*flags],
                           env=auth,capture_output=True,timeout=100)
        ms = round((time.perf_counter()-started)*1000,2)
        assert p.returncode == code,(code,p.returncode,p.stderr.decode(errors="replace"))
        if code == 2:
            assert not p.stdout and state.read_bytes()==saved
            return None
        data = json.loads(p.stdout)
        data["elapsed_ms"] = ms
        return data

    baseline = track()
    assert baseline["mode"] == "postgres_journal" and baseline["executed"] == 4
    assert baseline["cursor"] == baseline["events"] == 0
    admin("BEGIN; UPDATE orders SET amount=0 WHERE id=102; ROLLBACK;")
    still = track()
    assert still["reused"] == 4 and still["events"] == still["cursor"] == 0
    if size:
        admin("UPDATE orders SET amount=711 WHERE id=102")
    else:
        # A pending writer must not invalidate a completed snapshot or lose
        # its event once committed. Only the disposable cluster is involved.
        with ThreadPoolExecutor(max_workers=1) as pool:
            pending = pool.submit(admin, "BEGIN; UPDATE orders SET amount=711 WHERE id=102; SELECT pg_sleep(3); COMMIT;")
            for _ in range(60):
                if admin("SELECT count(*) FROM pg_stat_activity WHERE wait_event='PgSleep'") == "1":
                    break
                time.sleep(.025)
            else:
                raise AssertionError("Writer did not enter a pending transaction")
            pending_read = track()
            assert pending_read["events"] == 0 and pending_read["reused"] == 4
            pending.result()
    update = track("--fail-on","any","--html",folder/"update.html",code=1)
    assert update["executed"] == update["affected"] == update["changed_cells"] == 3
    assert update["cursor"] == update["events"] == 1
    assert update["changed_tables"] == ["public.orders"]
    assert update["queries"][3]["status"] == "reused"
    assert update["queries"][2]["inputs"] == ["regional"]
    assert "PostgreSQL" in (folder/"update.html").read_text(encoding="utf8")
    admin("UPDATE orders SET amount=amount WHERE id=102")
    noop = track("--fail-on","lineage",code=1)
    assert (noop["executed"],noop["reused"],noop["affected"]) == (3,1,0)
    admin("INSERT INTO labels VALUES (102,'a')")
    tag = track()
    assert tag["executed"] == tag["changed_cells"] == 1 and tag["reused"] == 3
    assert tag["queries"][3]["delta"]["columns"] == {"uses":1}
    admin("DELETE FROM labels WHERE order_id=102; UPDATE orders SET amount=500 WHERE id=102")
    track("--max-rows","1",code=2)
    both = track()
    assert both["events"] == 2 and both["cursor"] == 5 and both["affected"] == 4
    admin("ALTER TABLE labels DISABLE TRIGGER sw_changes")
    track(code=2)
    admin("UPDATE labels SET label='z' WHERE label='a'; ALTER TABLE labels ENABLE TRIGGER sw_changes")
    recovered = track()
    assert recovered["events"] == 0 and recovered["executed"] == 1 and recovered["affected"] == 1
    orig = manifest.read_bytes()
    manifest.write_bytes(orig.replace(b"SELECT 1 AS id", b"SELECT random() AS id"))
    track(code=2)
    manifest.write_bytes(orig)
    admin("TRUNCATE labels")
    truncate = track()
    assert truncate["queries"][3]["delta"]["removed"] == 3
    admin("INSERT INTO labels VALUES (101,'a'),(101,'b'),(103,'c'); DELETE FROM sql_witness.events WHERE seq=7;")
    track(code=2)
    admin("UPDATE sql_witness.head SET stream=gen_random_uuid()")
    track(code=2)
    return dict(engine=subprocess.check_output([base[0],"--version"],text=True).strip(),
                server="PostgreSQL "+server,scope="local_synthetic",orders=size or 3,
                scenarios=dict(baseline=baseline,unchanged=still,update=update,noop=noop,label=tag),
                gap_rejected=True,stream_reset_rejected=True,rollback_excluded=True,
                disabled_trigger_rejected=True,failed_read_preserved_cursor=True,truncate_observed=True)
