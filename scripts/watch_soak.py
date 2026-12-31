"""Run only via postgres_test.py on its private, disposable database."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from hashlib import sha256
from queue import Queue
from threading import Thread
from time import monotonic
from urllib.request import build_opener, ProxyHandler
import json
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def exercise(admin, base, auth, folder, seconds):
    assert 10 <= seconds <= 86400
    executable = sha256(Path(base[0]).read_bytes()).hexdigest()
    rules = folder / "rules.json"
    rules.write_text(json.dumps([
        dict(name="activity", metric="events", min=1, cooldown_ms=1000),
        dict(name="spike", metric="events", min=100, window=12, factor=2),
    ]), encoding="ascii")
    history = folder / "history.sqlite"
    state = folder / "live.swtrack"
    flags = [*base, "--manifest", ROOT / "examples/pg-wal.json", "--wal-user", "witness_wal",
             "--wal-slot", "sw_test", "--publication", "sw_test_pub", "--watch", "--ack-wal",
             "--interval-ms", "200"]
    watched = [*flags, "--state", state, "--history", history, "--anomaly", "--rules", rules, "--keep", "1000000"]
    proc = subprocess.Popen([*watched, "--dashboard", "0"], env=auth, stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE)
    messages = Queue()

    def capture():
        for row in proc.stdout:
            messages.put(json.loads(row))
        messages.put(None)

    def receive():
        item = messages.get(timeout=45)
        if item is None:
            raise RuntimeError(proc.stderr.read()[-400:])
        return item

    def write(i):
        sql = f"UPDATE wal_sales SET amount=amount+1 WHERE id BETWEEN {i*16+1} AND {i*16+16};"
        count = 0
        while monotonic() < deadline:
            admin(("BEGIN;" + sql + "COMMIT; SELECT pg_sleep(0.20);\n")*25 + "BEGIN;" + sql + "ROLLBACK;")
            count += 25
        return count

    Thread(target=capture, daemon=True).start()
    http = build_opener(ProxyHandler({}))
    try:
        url = proc.stderr.readline().decode().strip()
        assert url.startswith("http://127.0.0.1:"), url
        first = receive()
        assert first["kind"] == "baseline"
        start = monotonic()
        deadline = start + seconds
        disconnects = retries = tx = events = alarms = cells = scrapes = 0
        polls = []
        archived = None
        lookups = 0
        with ThreadPoolExecutor(max_workers=8) as pool:
            writers = [pool.submit(write, i) for i in range(8)]
            while True:
                r = receive()
                elapsed = monotonic() - start
                assert elapsed < seconds + 180
                if r["kind"] == "retry":
                    retries += 1
                    continue
                events += r["events"]
                tx += r["transactions"]
                cells += r["changed_cells"]
                polls.append(r["poll_ms"])
                alarms += int(r["alert"])
                if r["events"] and not r["wal_deferred"] and archived is None:
                    archived = r
                if len(polls) % 20 == 1:
                    if archived:
                        with http.open(url + f"lineage/default/{archived['time_ms']}", timeout=10) as reply:
                            point = json.load(reply)
                            assert point["time_ms"] == archived["time_ms"]
                            assert point["changed_cells"] == archived["changed_cells"]
                            assert point["anomaly"] == archived["anomaly"]
                            assert [q["name"] for q in point["queries"]] == ["totals", "overview", "tags"]
                            lookups += 1
                    with http.open(url + "metrics", timeout=10) as reply:
                        body = reply.read().decode()
                        assert 'sql_witness_up{source="default"} 1' in body
                        assert 'sql_witness_events_total' in body and 'wal_sales' not in body
                        if not scrapes:
                            (ROOT / "target").mkdir(exist_ok=True)
                            (ROOT / "target/watch-metrics.prom").write_text(body, encoding="ascii", newline="\n")
                        scrapes += 1
                if disconnects < 3 and elapsed >= seconds*(disconnects+1)/4:
                    assert admin("SELECT pg_terminate_backend(pid) FROM pg_stat_activity "
                                 "WHERE application_name='sql-witness' AND usename='witness_wal'") == "t"
                    disconnects += 1
                if all(w.done() for w in writers):
                    expected = sum(w.result() for w in writers)
                    if tx >= expected and not r["events"]:
                        break
        assert elapsed>=seconds and retries>=disconnects==3
        assert tx==expected and events==16*expected and 0<alarms<len(polls)
        assert int(admin("SELECT sum(amount) FROM wal_sales"))==12800+events
        with http.open(url+f"range/default/{first['time_ms']}/{r['time_ms']+1}",timeout=20) as response:
            chart=json.load(response)
    finally:
        proc.terminate()
        proc.wait(timeout=15)
        proc.stdout.close()
        proc.stderr.close()

    def one(*args):
        return json.loads(subprocess.check_output(args,env=auth,timeout=45))

    result=one(base[0],"pg-history","--history",history,"--from-ms",str(first["time_ms"]),
               "--to-ms",str(r["time_ms"]+1))
    totals=result["totals"]
    assert result==chart and totals["samples"]==len(polls)+1
    assert totals["cells"]==cells and totals["alerts"]==alarms and totals["events"]==events
    assert totals["transactions"]==tx and len(result["buckets"])<=60
    replay=one(*watched,"--max-polls","1")
    assert replay["events"]==0 and replay["reused"]==3
    assert replay["anomaly"]["samples"] >= 12 and lookups > 0
    full=folder/"full.swtrack"
    one(*flags,"--state",full,"--max-polls","1")

    def queries(path):
        return json.loads(path.read_bytes().split(b"\n",2)[2])["queries"]

    assert queries(state)==queries(full)
    admin("SELECT pg_drop_replication_slot('sw_test')")
    polls.sort()
    assert sha256(Path(base[0]).read_bytes()).hexdigest()==executable
    return dict(scope="local_synthetic",executable_sha256=executable,writers=8,interval_ms=200,duration_s=round(elapsed,2),
                commits=tx,events=events,rollbacks=tx//25,polls=len(polls),alerts=alarms,
                scrapes=scrapes,as_of_lookups=lookups,forced_disconnects=disconnects,retries=retries,replay_events=0,
                history_equal=True,full_refresh_equal=True,poll_p95_ms=polls[int(.95*len(polls))],
                poll_max_ms=max(polls))
