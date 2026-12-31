"""Parse a disposable soak test sample using prometheus-client (test dependency only)."""
from pathlib import Path
from prometheus_client.parser import text_string_to_metric_families

if not __debug__:
    raise SystemExit("Run without optimization")
body = Path("target/watch-metrics.prom").read_text(encoding="ascii")
families = list(text_string_to_metric_families(body))
samples = {s.name: s for family in families for s in family.samples}
assert len(families) == 19 and len(samples) == 16
assert "sql_witness_anomalies_total" in samples and "sql_witness_anomaly_signals" in samples
assert all(s.labels == {"source": "default"} and s.value >= 0 for s in samples.values())
assert samples["sql_witness_up"].value == 1
assert samples["sql_witness_wal_deferred"].value in (0,1)
assert all(f.type in ("counter","gauge") and f.documentation for f in families)
assert samples["sql_witness_events_total"].value == 16*samples["sql_witness_transactions_total"].value
print("PASS Prometheus exposition, counters, gauges and label scope")
