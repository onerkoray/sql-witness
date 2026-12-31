"""Real disposable pgoutput, durable restarts and a loopback OTLP/HTTP receiver."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import re
import subprocess
import sqlite3
from contextlib import closing
from threading import Thread

ROOT = Path(__file__).resolve().parents[1]


def exercise(admin, base, auth, folder, previous=None, ui=False):
    try:
        from google.protobuf.json_format import Parse
        from opentelemetry.proto.collector.trace.v1.trace_service_pb2 import ExportTraceServiceRequest
    except ImportError:
        Parse = None
    requests = []
    retried = set()
    reject_tags = False

    def count_events(span):
        return int(next(a["value"]["intValue"] for a in span["attributes"] if a["key"]=="sqlwitness.events"))

    def verify_queue(reports, dropped):
        # Other legitimate signals (e.g. a slow poll on a busy runner) may
        # generate their own traces. Verify each committed poll independently.
        expected = [r["time_ms"] for r in reports if r["kind"] != "idle" and not r["wal_deferred"]]
        unique = {entry["traceId"]: entry for entry in requests}
        assert sorted(int(s["endTimeUnixNano"])//1_000_000 for s in unique.values()) == sorted(expected)
        assert len(requests) == len(unique) + len(retried)
        with closing(sqlite3.connect(history)) as db:
            status = db.execute("SELECT sent,dropped,(SELECT count(*) FROM trace_queue) FROM trace_stats").fetchone()
        assert status == (len(expected)-dropped, dropped, 0), (status, len(expected), dropped)

    class Receiver(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            assert self.path == "/v1/traces"
            assert self.headers.get_content_type() == "application/json"
            raw = self.rfile.read(int(self.headers["Content-Length"]))
            assert all(v not in raw for v in [b"SELECT ", b"wal_sales", b"cursor", b"samples",
                                              auth["SQL_WITNESS_WAL_PASSWORD"].encode()])
            if Parse:
                # OTLP JSON uses hex IDs, protobuf JSON uses base64 for bytes.
                import base64
                message = json.loads(raw)
                for item in message["resourceSpans"][0]["scopeSpans"][0]["spans"]:
                    for key in ("spanId", "traceId"):
                        item[key] = base64.b64encode(bytes.fromhex(item[key])).decode()
                parsed = Parse(json.dumps(message), ExportTraceServiceRequest())
                assert len(parsed.resource_spans[0].scope_spans[0].spans[0].trace_id) == 16
            body = json.loads(raw)["resourceSpans"][0]
            span, = body["scopeSpans"][0]["spans"]
            assert re.fullmatch("[0-9a-f]{32}", span["traceId"])
            assert re.fullmatch("[0-9a-f]{16}", span["spanId"])
            assert int(span["startTimeUnixNano"]) <= int(span["endTimeUnixNano"])
            requests.append(span)
            retry = count_events(span)==96 and span["traceId"] not in retried
            if retry:
                retried.add(span["traceId"])
            self.send_response(503 if retry else 200)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b'{"partialSuccess":{"rejectedSpans":"1"}}' if reject_tags and count_events(span)==1 else b'{}')

    history = folder / "observe.sqlite"
    server = ThreadingHTTPServer(("127.0.0.1", 0), Receiver)
    Thread(target=server.serve_forever, daemon=True).start()
    env = dict(auth, SW_TRACE=f"http://127.0.0.1:{server.server_port}/v1/traces")
    rules = folder / "rules.json"
    rules.write_text(json.dumps([dict(name="very_busy", metric="events", min=500)]), encoding="utf8")
    flags = [*base, "--manifest", ROOT / "examples/pg-wal.json", "--state", folder / "observe.swtrack",
             "--wal-slot", "sw_test", "--publication", "sw_test_pub", "--wal-user", "witness_wal",
             "--ack-wal", "--watch", "--interval-ms", "100", "--history", history, "--rules", rules,
             "--anomaly", "--otlp-env", "SW_TRACE", "--max-polls"]

    def run(*args, code=0, override=None):
        p = subprocess.run(args, env=override or env, capture_output=True, timeout=45)
        assert p.returncode == code, (p.returncode, p.stderr[-500:])
        assert b"/v1/traces" not in p.stdout + p.stderr
        return list(map(json.loads, p.stdout.splitlines())) if not code else []

    def lookup(at, *extra, code=0):
        return run(base[0], "pg-lineage", "--history", history, "--at-ms", str(at), *extra, code=code)

    try:
        run(*flags, "1", code=2, override=dict(env, SW_TRACE="http://external.invalid/v1/traces"))
        if previous:
            seed, = run(previous, *flags[1:flags.index("--anomaly")], "--max-polls", "1")
            assert seed["kind"] == "baseline" and len(lookup(seed["time_ms"])[0]["queries"]) == 3
            admin("UPDATE wal_tags SET label='seed'")
        warm = run(*flags, "16")
        assert warm[-1]["anomaly"]["samples"] >= 12
        verify_queue(warm, 0)
        admin("UPDATE wal_sales SET amount=amount+1 WHERE id<=96")
        burst, = run(*flags, "1")
        assert burst["alert"] and burst["alarms"] == [] and burst["changed_cells"] == 17
        hits = {h["metric"]: h for h in burst["anomaly"]["hits"]}
        assert hits["events"]["observed"] == 96 and hits["events"]["median"] == 0
        assert hits["changed_cells"]["new"]
        why = burst["explanation"]
        assert why["evidence"] == "single_source" and why["candidate_tables"] == ["public.wal_sales"]
        assert [q["cells"] for q in why["ranked_queries"]] == [16, 1]
        assert "totals" in why["summary"]
        run(*flags, "1", code=2, override=dict(env, SW_TRACE=env["SW_TRACE"]+"-other"))
        settled = run(*flags, "18")
        verify_queue([*warm, burst, *settled], 0)
        attempts = [s for s in requests if count_events(s)==96]
        assert len(attempts)==2 and attempts[0]==attempts[1]
        events = [e["name"] for e in attempts[0]["events"]]
        assert events.count("sqlwitness.query") == 3 and events.count("sqlwitness.anomaly") >= 2
        t = burst["time_ms"]
        lookup((seed if previous else warm[0])["time_ms"] - 1, code=2)
        lookup(t, "--node", "unknown", code=2)
        assert lookup(t-1)[0]["changed_cells"] == 0
        up, = lookup(t, "--node", "overview", "--direction", "upstream")
        assert up["selected_nodes"] == ["overview", "public.wal_sales", "totals"]
        assert up["queries"][0]["delta"]["columns"] == {"total": 16}
        assert "samples" not in up["queries"][0]["delta"]
        down, = lookup(t, "--node", "totals", "--direction", "downstream")
        assert down["selected_nodes"] == ["overview", "totals"]
        private = lookup(t, "--counts-only")[0]
        assert private["queries"] is None and "wal_sales" not in json.dumps(private)
        assert private["explanation"]["evidence"] == "counts_only"
        assert lookup(t)[0]["explanation"] == why
        lookup(t, "--compare-ms", str(t), code=2)
        lookup(t, "--compare-ms", str(t-1), "--counts-only", code=2)
        assert lookup(t, "--compare-ms", str(t-1))[0]["changes"]["added"]["edges"] == []
        reject_tags = True
        admin("UPDATE wal_tags SET label='beta'")
        final = run(*flags, "4")
        verify_queue([*warm, burst, *settled, *final], 1)
        assert lookup(t)[0]["changed_cells"] == 17
        summary, = run(base[0], "pg-history", "--history", history, "--from-ms", str(t),
                       "--to-ms", str(settled[-1]["time_ms"]+1), "--bucket-ms", "60000")
        latest_alert = max(r["time_ms"] for r in [burst, *settled] if r["alert"])
        assert summary["buckets"][0]["inspect_ms"] == latest_alert
        # Two real manifest revisions over the same underlying sales.
        alternate = folder / "revised.json"
        original = json.loads((ROOT/"examples/pg-wal.json").read_text(encoding="utf8"))
        queries = original["queries"]
        next_flags = flags[:flags.index("--otlp-env")]
        next_flags[next_flags.index("--manifest")+1] = alternate

        def change_manifest(items):
            alternate.write_text(json.dumps(dict(queries=items)), encoding="utf8")
            r, = run(*next_flags, "--max-polls", "1")
            return r["time_ms"]

        direct = dict(queries[1],sql="SELECT 1 AS id, sum(amount)::bigint AS value FROM public.wal_sales")
        second = change_manifest([queries[0], direct, queries[2]])
        third = change_manifest([dict(queries[0],name="teams"),
                                 dict(queries[1],sql=queries[1]["sql"].replace("totals","teams")), queries[2]])
        diff1 = lookup(second, "--compare-ms", str(t))[0]
        diff2 = lookup(third, "--compare-ms", str(t))[0]
        assert diff1["changes"]["removed"]["edges"] == [["totals","overview"]]
        assert diff1["changes"]["added"]["edges"] == [["public.wal_sales","overview"]]
        assert diff1["after"]["changed_cells"] == 0
        assert diff2["changes"]["added"]["nodes"] == ["teams"]
        assert diff2["changes"]["removed"]["nodes"] == ["totals"]
        if ui:
            with subprocess.Popen([*next_flags,"--dashboard","0","--otlp-env","SW_TRACE"],
                                  stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, env=env) as proc:
                try:
                    url = proc.stderr.readline().decode().strip()
                    assert url.startswith("http://127.0.0.1:")
                    admin("UPDATE wal_sales SET amount=amount+1 WHERE id<=96")
                    subprocess.run(["node","scripts/compare-test.mjs",url,str(t),str(second),str(third)],
                                   check=True,cwd=ROOT,timeout=65)
                finally:
                    proc.terminate()
                    proc.wait(timeout=12)
        # Keep only synthetic measurements for the optional offline walkthrough.
        if not previous:
            reports = [*warm, burst]
            capture = dict(kind=burst["kind"], latest=burst, last_change=burst,
                           alerts=[r for r in reversed(reports) if r["alert"]],
                           interval_ms=100, samples=[dict(time_ms=r["time_ms"], events=r["events"],
                           cells=r["changed_cells"]) for r in reports],
                           totals=dict(events=sum(r["events"] for r in reports),
                                       cells=sum(r["changed_cells"] for r in reports),
                                       transactions=sum(r["transactions"] for r in reports), alerts=sum(r["alert"] for r in reports)))
            (ROOT / "target").mkdir(exist_ok=True)
            (ROOT / "target/diff-recording.json").write_text(json.dumps(diff1), encoding="utf8")
            (ROOT / "target/comparison-recording.json").write_text(
                json.dumps([diff1["before"],diff1["after"],diff2["after"]]), encoding="utf8")
            (ROOT / "target/anomaly-recording.json").write_text(json.dumps(capture), encoding="utf8")
        return dict(explanation=True,rewired=True,comparison_ui=ui,upgrade=bool(previous), protobuf_schema=bool(Parse), events=96, cells=17, anomaly_restart=True, as_of=True, otlp_retry=True,
                    endpoint_binding=True, partial_rejection=True, private_lookup=True)
    finally:
        server.shutdown()
        server.server_close()
