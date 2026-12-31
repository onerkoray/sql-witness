//! A bounded, read-only view of the local measurement log.
use super::{Context, ExitCode, Json, PathBuf, Result, emit, ensure, json, now};
use rusqlite::{Connection, OpenFlags, params};
use std::fmt::Write;

pub(super) fn reader(path: &std::path::Path) -> Result<Connection> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
    ensure!(
        db.query_row("PRAGMA application_id", [], |r| r.get::<_, i64>(0))?
            == super::store::STORE_ID,
        "SQL Witness geçmişi gerekli"
    );
    Ok(db)
}

#[derive(clap::Args)]
pub(crate) struct History {
    /// İzleyicinin SQLite ölçüm dosyası
    #[arg(long)]
    pub(super) history: PathBuf,
    /// Başlangıç dahil, Unix zamanı (ms)
    #[arg(long)]
    from_ms: i64,
    /// Bitiş hariç, Unix zamanı (ms)
    #[arg(long)]
    to_ms: i64,
    /// Zaman dilimi genişliği, en fazla 240 dilim
    #[arg(long)]
    bucket_ms: Option<i64>,
}
impl History {
    pub(crate) fn run(&self) -> Result<ExitCode> {
        emit(&self.summary()?)?;
        Ok(ExitCode::SUCCESS)
    }
    pub(super) fn request(history: PathBuf, start: &str, end: &str) -> Result<Json> {
        Self {
            history,
            from_ms: start.parse()?,
            to_ms: end.parse()?,
            bucket_ms: None,
        }
        .summary()
    }
    fn summary(&self) -> Result<Json> {
        ensure!(
            self.from_ms >= 0 && self.to_ms > self.from_ms,
            "Başlangıç bitişten önce olmalı"
        );
        let span = self.to_ms - self.from_ms;
        let step = self.bucket_ms.unwrap_or((span - 1) / 60 + 1);
        ensure!(
            step > 0 && (span - 1) / step < 240,
            "1–240 zaman dilimi gerekli"
        );
        let db = reader(&self.history)?;
        let mut stmt=db.prepare("SELECT (time_ms-?1)/?3, count(*), sum(json_extract(report,'$.events')),
            sum(json_extract(report,'$.transactions')),sum(json_extract(report,'$.changed_cells')),
            sum(kind='impact'),sum(json_extract(report,'$.poll_ms')),max(json_extract(report,'$.poll_ms')),
            max(json_extract(report,'$.wal_distance_bytes')),min(time_ms),max(time_ms),
            coalesce(max(time_ms) FILTER (WHERE kind='impact' AND NOT coalesce(json_extract(report,'$.wal_deferred'),0)),
                     max(time_ms) FILTER (WHERE kind!='idle' AND NOT coalesce(json_extract(report,'$.wal_deferred'),0)),
                     max(time_ms) FILTER (WHERE NOT coalesce(json_extract(report,'$.wal_deferred'),0)))
            FROM measurements WHERE time_ms>=?1 AND time_ms<?2 GROUP BY 1 ORDER BY 1")?;
        let mut rows = stmt.query(params![self.from_ms, self.to_ms, step])?;
        let mut bins = Vec::new();
        let mut totals = [0i64; 6];
        let mut peak = [0i64; 2];
        let mut first = None;
        let mut last = None;
        while let Some(row) = rows.next()? {
            let t = self.from_ms + step * row.get::<_, i64>(0)?;
            let mut v = [0i64; 8];
            for (i, x) in v.iter_mut().enumerate() {
                *x = row.get::<_, Option<i64>>(i + 1)?.unwrap_or(0);
            }
            for (a, b) in totals.iter_mut().zip(v) {
                *a = a.checked_add(b).context("Ölçüm toplamı çok büyük")?;
            }
            peak[0] = peak[0].max(v[6]);
            peak[1] = peak[1].max(v[7]);
            first.get_or_insert(row.get::<_, i64>(9)?);
            last = Some(row.get::<_, i64>(10)?);
            bins.push(json!({"time_ms":t,"inspect_ms":row.get::<_,Option<i64>>(11)?,"samples":v[0],"events":v[1],"transactions":v[2],"cells":v[3],"alerts":v[4],"avg_poll_ms":v[5] as f64/v[0] as f64,"max_poll_ms":v[6],"max_wal_bytes":v[7]}));
        }
        Ok(
            json!({"from_ms":self.from_ms,"to_ms":self.to_ms,"bucket_ms":step,"first_ms":first,"last_ms":last,
            "totals":{"samples":totals[0],"events":totals[1],"transactions":totals[2],"cells":totals[3],"alerts":totals[4],
            "avg_poll_ms":(totals[0]>0).then(||totals[5] as f64/totals[0] as f64),"max_poll_ms":peak[0],"max_wal_bytes":peak[1]},"buckets":bins}),
        )
    }
}

pub(super) fn metrics(data: &[u8]) -> Result<Vec<u8>> {
    let snapshot: Json = serde_json::from_slice(data)?;
    let mut output = String::new();
    let members: Vec<(&str, &Json)> = if let Some(s) = snapshot["sources"].as_object() {
        s.iter().map(|(k, v)| (k.as_str(), v)).collect()
    } else {
        vec![("default", &snapshot)]
    };
    let time = now();
    for (name, kind, help, path) in [
        (
            "up",
            "gauge",
            "1 when the last poll is healthy and recent.",
            "",
        ),
        (
            "events_total",
            "counter",
            "WAL events observed this session.",
            "/totals/events",
        ),
        (
            "transactions_total",
            "counter",
            "Committed transactions this session.",
            "/totals/transactions",
        ),
        (
            "changed_cells_total",
            "counter",
            "Net cell changes this session.",
            "/totals/cells",
        ),
        (
            "alerts_total",
            "counter",
            "Impact notifications this session.",
            "/totals/alerts",
        ),
        (
            "anomalies_total",
            "counter",
            "Polls with one or more newly detected spikes this session.",
            "/totals/anomalies",
        ),
        (
            "anomaly_signals",
            "gauge",
            "Signals at or above the adaptive threshold for this poll.",
            "/latest/anomaly/hits",
        ),
        (
            "otlp_pending",
            "gauge",
            "OTLP spans queued for delivery.",
            "/latest/history/otlp/pending",
        ),
        (
            "otlp_sent_total",
            "counter",
            "OTLP spans accepted in this history.",
            "/latest/history/otlp/sent",
        ),
        (
            "otlp_dropped_total",
            "counter",
            "OTLP spans dropped in this history.",
            "/latest/history/otlp/dropped",
        ),
        (
            "active_rules",
            "gauge",
            "Rules currently matching including suppressed alerts.",
            "/latest/active_rules",
        ),
        (
            "last_poll_timestamp_seconds",
            "gauge",
            "Unix time of the latest successful poll.",
            "/latest/time_ms",
        ),
        (
            "poll_duration_seconds",
            "gauge",
            "Duration of the latest poll.",
            "/latest/poll_ms",
        ),
        (
            "wal_deferred",
            "gauge",
            "1 when a partial WAL tail is awaiting a later poll.",
            "/latest/wal_deferred",
        ),
        (
            "wal_distance_bytes",
            "gauge",
            "WAL distance before reading.",
            "/latest/wal_distance_bytes",
        ),
        (
            "history_samples",
            "gauge",
            "Measurements in local history.",
            "/latest/history/stored",
        ),
        (
            "webhook_pending",
            "gauge",
            "Webhook requests awaiting delivery.",
            "/latest/history/pending",
        ),
        (
            "webhook_retrying",
            "gauge",
            "Failed requests awaiting retry.",
            "/latest/history/retrying",
        ),
        (
            "webhook_delivered_total",
            "counter",
            "Webhook deliveries recorded in this history.",
            "/latest/history/delivered",
        ),
    ] {
        writeln!(
            output,
            "# HELP sql_witness_{name} {help}\n# TYPE sql_witness_{name} {kind}"
        )?;
        for &(source, d) in &members {
            let r = &d["latest"];
            let value = if path.is_empty() {
                let stale = 5000.max(
                    d["interval_ms"].as_u64().unwrap_or(0) * 3 + r["poll_ms"].as_u64().unwrap_or(0),
                );
                u8::from(
                    r["time_ms"]
                        .as_u64()
                        .is_some_and(|t| time.saturating_sub(t) <= stale)
                        && d["kind"] != "retry",
                ) as f64
            } else if let Some(v) = d.pointer(path) {
                if let Some(flag) = v.as_bool() {
                    u8::from(flag) as f64
                } else if let Some(list) = v.as_array() {
                    list.len() as f64
                } else if let Some(n) = v.as_f64() {
                    if name.ends_with("_seconds") {
                        n / 1000.0
                    } else {
                        n
                    }
                } else {
                    continue;
                }
            } else {
                continue;
            };
            writeln!(output, "sql_witness_{name}{{source=\"{source}\"}} {value}")?;
        }
    }
    Ok(output.into_bytes())
}
