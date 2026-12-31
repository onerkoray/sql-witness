//! Durable, bounded samples and an independent delivery queue per source.
use super::{Context, Duration, Json, Path, PgOptions, Result, ensure, hash, json, now, thread};
use rusqlite::{Connection, OptionalExtension, params};
use std::sync::mpsc::{self, SyncSender, TrySendError};

pub(super) const STORE_ID: i64 = 0x53575131;
struct Hook {
    url: String,
    key: String,
}
impl Hook {
    fn parse(url: String) -> Result<Self> {
        let uri = url
            .parse::<ureq::http::Uri>()
            .map_err(|_| anyhow::anyhow!("Hedef adresi geçersiz"))?;
        let authority = uri.authority().context("Hedef sunucusu eksik")?;
        ensure!(
            !authority.as_str().contains('@')
                && !url.contains('#')
                && (uri.scheme_str() == Some("https")
                    || (uri.scheme_str() == Some("http") && uri.host() == Some("127.0.0.1"))),
            "Aktarım için HTTPS veya yerel 127.0.0.1 adresi gerekli"
        );
        Ok(Self {
            key: hash(url.as_bytes()),
            url,
        })
    }
    fn from_env(key: &Option<String>) -> Result<Option<Self>> {
        key.as_ref()
            .map(|key| {
                ensure!(
                    !key.is_empty() && key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'),
                    "Aktarım ortam değişkeni adı geçersiz"
                );
                Self::parse(std::env::var(key).context("Aktarım ortam değişkeni eksik")?)
            })
            .transpose()
    }
    fn worker(self, path: &Path, traces: bool) -> Result<Worker> {
        let db = Connection::open(path)?;
        db.busy_timeout(Duration::from_secs(5))?;
        let (send, recv) = mpsc::sync_channel(1);
        let handle = thread::Builder::new()
            .name(
                if traces {
                    "trace-delivery"
                } else {
                    "impact-delivery"
                }
                .into(),
            )
            .spawn(move || -> Result<()> {
                // Initialize the same process-wide TLS provider as the PostgreSQL client.
                let _ = rustls::ClientConfig::builder();
                let client: ureq::Agent = ureq::Agent::config_builder()
                    .max_redirects(0)
                    .proxy(None)
                    .timeout_global(Some(Duration::from_secs(4)))
                    .http_status_as_error(false)
                    .build()
                    .into();
                let mut active = false;
                loop {
                    let wait = if active {
                        Duration::ZERO
                    } else {
                        Duration::from_secs(1)
                    };
                    if matches!(
                        recv.recv_timeout(wait),
                        Err(mpsc::RecvTimeoutError::Disconnected)
                    ) {
                        return Ok(());
                    }
                    active = if traces {
                        super::otlp::deliver(&db, &client, &self.url, &self.key)?
                    } else {
                        self.deliver(&db, &client)?
                    };
                }
            })?;
        Ok(Worker {
            send: Some(send),
            handle: Some(handle),
        })
    }
    fn deliver(&self, db: &Connection, client: &ureq::Agent) -> Result<bool> {
        // Never hold a database transaction while waiting for the receiver.
        let job: Option<(String,String,u32)> = db.query_row(
                "SELECT id,body,attempts FROM outbox WHERE endpoint=?1 AND due<=?2 ORDER BY due,rowid LIMIT 1",
                params![self.key, now() as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).optional()?;
        let Some((id, body, attempts)) = job else {
            return Ok(false);
        };
        let result = client
            .post(&self.url)
            .header("Content-Type", "application/json")
            .header("Idempotency-Key", &id)
            .send(body.as_bytes());
        let status = result.ok().map_or(0, |r| r.status().as_u16());
        if (200..300).contains(&status) {
            let tx = db.unchecked_transaction()?;
            tx.execute("DELETE FROM outbox WHERE id=?1", [&id])?;
            tx.execute("UPDATE metadata SET delivered=delivered+1", [])?;
            tx.commit()?;
        } else {
            let delay = (1000u64 << attempts.min(9)).min(300000);
            db.execute(
                "UPDATE outbox SET attempts=attempts+1,due=?1,last_status=?2 WHERE id=?3",
                params![(now() + delay) as i64, status, id],
            )?;
        }
        Ok(true)
    }
}
struct Worker {
    send: Option<SyncSender<()>>,
    handle: Option<thread::JoinHandle<Result<()>>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.send.take();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}
pub(super) struct Store {
    db: Connection,
    keep: u32,
    endpoint: Option<String>,
    worker: Option<Worker>,
    anomaly: bool,
    otlp: Option<String>,
    exporter: Option<Worker>,
    owner: String,
    rules: Option<super::rules::Rules>,
    next: Json,
}
impl Store {
    pub(super) fn open(o: &PgOptions, private: bool) -> Result<Option<Self>> {
        let Some(path) = &o.live.history else {
            return Ok(None);
        };
        let rules = o
            .live
            .rules
            .as_deref()
            .map(super::rules::Rules::load)
            .transpose()?;
        let hook = Hook::from_env(&o.live.webhook_env)?;
        let collector = Hook::from_env(&o.live.otlp_env)?;
        let otlp = collector.as_ref().map(|h| h.key.clone());
        let endpoint = hook.as_ref().map(|h| h.key.clone());
        let s = &o.server;
        let owner = hash(&serde_json::to_vec(&(
            (&s.host, s.port, &s.database, &s.user),
            &o.wal_slot,
            &o.publication,
            &o.live.source,
            private,
            &o.state,
            path,
        ))?);
        let mut db = Connection::open(path).context("Geçmiş dosyası açılamadı")?;
        db.busy_timeout(Duration::from_secs(5))?;
        let id: i64 = db.query_row("PRAGMA application_id", [], |r| r.get(0))?;
        ensure!(
            id == STORE_ID
                || (id == 0
                    && db.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r
                        .get::<_, i64>(0))?
                        == 0),
            "SQL Witness geçmiş dosyası gerekli"
        );
        db.execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;",
        )?;
        let tx = db.transaction()?;
        if id == 0 {
            tx.pragma_update(None, "application_id", STORE_ID)?;
            tx.execute_batch("CREATE TABLE metadata(owner TEXT PRIMARY KEY, delivered INTEGER NOT NULL);
          CREATE TABLE measurements(seq INTEGER PRIMARY KEY,id TEXT NOT NULL UNIQUE,time_ms INTEGER NOT NULL,kind TEXT NOT NULL,report TEXT NOT NULL);
          CREATE INDEX measurement_kind ON measurements(kind,seq);
          CREATE INDEX recent_change ON measurements(seq) WHERE kind!='idle';
          CREATE TABLE outbox(id TEXT PRIMARY KEY,endpoint TEXT NOT NULL,body TEXT NOT NULL,attempts INTEGER DEFAULT 0,due INTEGER DEFAULT 0,last_status INTEGER);
          CREATE INDEX pending_due ON outbox(endpoint,due);
          CREATE INDEX retrying ON outbox(attempts) WHERE attempts>0;")?;
            tx.execute("INSERT INTO metadata VALUES (?1,0)", [&owner])?;
        }
        ensure!(
            tx.query_row("SELECT owner FROM metadata", [], |r| r.get::<_, String>(0))? == owner,
            "Kaynak veya gizlilik modu farklı. Ayrı geçmiş dosyası kullanın"
        );
        ensure!(
            tx.query_row(
                "SELECT count(*) FROM outbox WHERE endpoint IS NOT ?1",
                [&endpoint],
                |r| r.get::<_, i64>(0)
            )? == 0,
            "Bekleyen bildirimler için önceki webhook hedefi gerekli"
        );
        tx.execute_batch("CREATE INDEX IF NOT EXISTS history_time ON measurements(time_ms);
            CREATE TABLE IF NOT EXISTS alarm_state (id INTEGER PRIMARY KEY CHECK(id=1), state TEXT NOT NULL);")?;
        tx.execute_batch("CREATE TABLE IF NOT EXISTS trace_queue(id TEXT PRIMARY KEY,endpoint TEXT NOT NULL,body TEXT NOT NULL,attempts INTEGER DEFAULT 0,due INTEGER DEFAULT 0);
        CREATE INDEX IF NOT EXISTS trace_due ON trace_queue(endpoint,due);
        CREATE TABLE IF NOT EXISTS trace_stats(id INTEGER PRIMARY KEY CHECK(id=1), sent INTEGER NOT NULL,dropped INTEGER NOT NULL);
        INSERT OR IGNORE INTO trace_stats VALUES(1,0,0);")?;
        if let Some(key) = &otlp {
            ensure!(
                tx.query_row(
                    "SELECT count(*) FROM trace_queue WHERE endpoint!=?1",
                    [key],
                    |r| r.get::<_, i64>(0)
                )? == 0,
                "Bekleyen izler için önceki OTLP hedefi gerekli"
            );
        }
        tx.commit()?;
        let worker = hook.map(|h| h.worker(path, false)).transpose()?;
        let exporter = collector.map(|h| h.worker(path, true)).transpose()?;
        Ok(Some(Self {
            db,
            keep: o.live.keep.unwrap_or(10000),
            endpoint,
            worker,
            exporter,
            otlp,
            anomaly: o.live.anomaly,
            owner,
            rules,
            next: Json::Null,
        }))
    }
    pub(super) fn decide(&mut self, report: &mut Json) -> Result<()> {
        if self.rules.is_some() || self.anomaly {
            let state: Option<String> = self
                .db
                .query_row("SELECT state FROM alarm_state WHERE id=1", [], |r| r.get(0))
                .optional()?;
            let previous: Json = state
                .map(|s| serde_json::from_str(&s))
                .transpose()?
                .unwrap_or(Json::Null);
            if report["wal_deferred"] == true {
                self.next = previous;
            } else {
                let mut prior = previous;
                let model = prior
                    .as_object_mut()
                    .and_then(|s| s.remove("detector"))
                    .unwrap_or_default();
                if let Some(rules) = &self.rules {
                    self.next = rules.apply(report, prior)?;
                }
                if self.anomaly {
                    self.next["detector"] = super::anomaly::apply(report, &model)?;
                }
            }
        }
        Ok(())
    }
    pub(super) fn envelope(&self, report: &Json) -> Json {
        json!({"owner":self.owner,"endpoint":self.endpoint,"otlp":self.otlp,"report":report,"progress":self.next})
    }
    pub(super) fn replay(&mut self, pending: &Json) -> Result<()> {
        ensure!(
            pending["owner"] == self.owner
                && pending["endpoint"] == json!(self.endpoint)
                && pending["otlp"] == json!(self.otlp),
            "Bekleyen ölçümün kaynağı veya aktarım hedefi farklı"
        );
        self.next = pending["progress"].clone();
        self.record(&pending["report"])
    }
    pub(super) fn record(&mut self, report: &Json) -> Result<()> {
        let encoded = serde_json::to_string(report)?;
        let id = hash(&serde_json::to_vec(&(&self.owner, &encoded))?)
            .replace('/', "_")
            .replace('+', "-");
        let tx = self.db.transaction()?;
        let added = tx.execute(
            "INSERT INTO measurements(id,time_ms,kind,report) VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO NOTHING",
            params![id,report["time_ms"].as_i64(),report["kind"].as_str(),encoded],
        )?;
        if added == 1 {
            if !self.next.is_null() {
                tx.execute(
                    "INSERT OR REPLACE INTO alarm_state VALUES(1,?1)",
                    [self.next.to_string()],
                )?;
            } else {
                tx.execute("DELETE FROM alarm_state", [])?;
            }
            if let Some(key) = &self.otlp {
                super::otlp::enqueue(&tx, key, &id, report)?;
            }
            if let Some(endpoint) = &self.endpoint
                && report["alert"] == true
            {
                let mut body = json!({"id":id,"type":"sql-witness.impact","schema_version":1});
                for key in [
                    "source",
                    "alarms",
                    "anomaly",
                    "time_ms",
                    "generation",
                    "events",
                    "transactions",
                    "affected",
                    "changed_cells",
                ] {
                    if let Some(v) = report.get(key) {
                        body[key] = v.clone();
                    }
                }
                tx.execute(
                    "INSERT INTO outbox(id,endpoint,body) VALUES(?1,?2,?3)",
                    params![id, endpoint, body.to_string()],
                )?;
            }
            tx.execute(
                "DELETE FROM measurements WHERE seq <= (SELECT max(seq) FROM measurements)-?1",
                [self.keep],
            )?;
        }
        tx.commit()?;
        self.next = Json::Null;
        for send in [&self.worker, &self.exporter]
            .into_iter()
            .flatten()
            .filter_map(|w| w.send.as_ref())
        {
            ensure!(
                !matches!(send.try_send(()), Err(TrySendError::Disconnected(_))),
                "Aktarım işçisi durdu. Bildirimler kuyrukta saklanıyor"
            );
        }
        Ok(())
    }
    pub(super) fn status(&self) -> Result<Json> {
        // Sequence numbers are contiguous. Only a prefix is ever pruned.
        let (rows, pending, delivered, failures): (i64, i64, i64, i64) = self.db.query_row(
            "SELECT coalesce((SELECT max(seq) FROM measurements)-(SELECT min(seq) FROM measurements)+1,0),(SELECT count(*) FROM outbox),delivered,
         (SELECT count(*) FROM outbox WHERE attempts>0) FROM metadata",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        let mut result = json!({"stored":rows,"keep":self.keep,"webhook":self.endpoint.is_some(),"pending":pending,"delivered":delivered,"retrying":failures});
        if self.otlp.is_some() {
            let (sent, dropped, queued): (i64, i64, i64) = self.db.query_row(
                "SELECT sent,dropped,(SELECT count(*) FROM trace_queue) FROM trace_stats",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            result["otlp"] = json!({"sent":sent,"dropped":dropped,"pending":queued});
        }
        Ok(result)
    }
    pub(super) fn restore(&self) -> Result<Vec<Json>> {
        let mut stmt=self.db.prepare("SELECT report FROM measurements WHERE seq IN (
        SELECT seq FROM (SELECT seq FROM measurements ORDER BY seq DESC LIMIT 60)
        UNION SELECT seq FROM (SELECT seq FROM measurements WHERE kind='impact' ORDER BY seq DESC LIMIT 25)
        UNION SELECT seq FROM (SELECT seq FROM measurements WHERE kind!='idle' ORDER BY seq DESC LIMIT 1)
    ) ORDER BY seq")?;
        let mut rows = stmt.query([])?;
        let mut output = Vec::new();
        while let Some(r) = rows.next()? {
            output.push(serde_json::from_str(&r.get::<_, String>(0)?)?);
        }
        Ok(output)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn webhook_destinations() {
        for bad in [
            "http://outside.example/",
            "http://127.0.0.1.other.test/",
            "https://user:secret@example.com",
            "file:///tmp/test",
        ] {
            assert!(Hook::parse(bad.into()).is_err());
        }
        for good in ["https://example.org/hook", "http://127.0.0.1:9999/test"] {
            assert!(Hook::parse(good.into()).is_ok());
        }
    }
}
