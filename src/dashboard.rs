//! Read-only loopback HTTP endpoint. No filesystem routes, request bodies,
//! external scripts, database credentials or SQL are served.
use super::{Context, Duration, Json, Result, ensure, json, thread};

use std::{
    collections::{BTreeMap, VecDeque},
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, RwLock},
};
type Histories = BTreeMap<String, std::path::PathBuf>;
type RangeJob = (TcpStream, String);
type RangeSender = std::sync::mpsc::SyncSender<RangeJob>;
type Snapshot = Arc<RwLock<Arc<Vec<u8>>>>;
type Fleet = Arc<RwLock<BTreeMap<String, Json>>>;
pub(in super::super) struct Panel {
    fleet: Option<(Fleet, String)>,
    snapshot: Snapshot,
    interval: u64,
    samples: VecDeque<Json>,
    alerts: VecDeque<Json>,
    events: u64,
    cells: u64,
    transactions: u64,
    notifications: u64,
    anomalies: u64,
    last: Option<Json>,
}
impl Panel {
    pub(super) fn start(
        port: u16,
        interval: u64,
        history: Option<std::path::PathBuf>,
    ) -> Result<Self> {
        Ok(Self::new(
            Self::listen(
                port,
                history.into_iter().map(|p| ("default".into(), p)).collect(),
            )?,
            interval,
            None,
        ))
    }
    pub(super) fn fleet(
        port: u16,
        interval: u64,
        names: &[String],
        histories: Histories,
    ) -> Result<BTreeMap<String, Self>> {
        let snapshot = Self::listen(port, histories)?;
        let group: Fleet = Arc::new(RwLock::new(
            names
                .iter()
                .map(|name| (name.clone(), json!({"kind":"starting"})))
                .collect(),
        ));
        Ok(names
            .iter()
            .map(|name| {
                (
                    name.clone(),
                    Self::new(
                        snapshot.clone(),
                        interval,
                        Some((group.clone(), name.clone())),
                    ),
                )
            })
            .collect())
    }
    pub(super) fn reporter(&self) -> impl Fn(Json) -> Result<()> + use<> {
        let snapshot = self.snapshot.clone();
        let fleet = self.fleet.clone();
        move |mut data: Json| {
            if let Some((group, name)) = &fleet {
                let mut members = group
                    .write()
                    .map_err(|_| anyhow::anyhow!("Panel grubu kilitli"))?;
                members.insert(name.clone(), data);
                data = json!({"kind":"fleet","sources":&*members});
                *snapshot
                    .write()
                    .map_err(|_| anyhow::anyhow!("Panel kilitli"))? =
                    Arc::new(serde_json::to_vec(&data)?);
            } else {
                *snapshot
                    .write()
                    .map_err(|_| anyhow::anyhow!("Panel kilitli"))? =
                    Arc::new(serde_json::to_vec(&data)?);
            }
            Ok(())
        }
    }
    fn listen(port: u16, histories: Histories) -> Result<Snapshot> {
        let listener =
            TcpListener::bind(("127.0.0.1", port)).context("Panel adresi kullanılamıyor")?;
        let host = listener.local_addr()?.to_string();
        let token = format!("/{:032x}/", rand::random::<u128>());
        let snapshot = Arc::new(RwLock::new(Arc::new(br#"{"kind":"starting"}"#.to_vec())));
        let shared = Arc::clone(&snapshot);
        // A long SQLite aggregation must not delay health checks or metrics.
        let (send, receive) = std::sync::mpsc::sync_channel::<RangeJob>(2);
        if !histories.is_empty() {
            thread::Builder::new()
                .name("history-reader".into())
                .spawn(move || {
                    for (client, route) in receive {
                        let _ = serve_range(client, &route, &histories);
                    }
                })?;
        }
        eprintln!("http://{host}{token}");
        thread::Builder::new()
            .name("dashboard".into())
            .spawn(move || {
                for request in listener.incoming() {
                    let Ok(stream) = request else { break };
                    let _ = serve(stream, &host, &token, &shared, &send);
                }
            })?;
        Ok(snapshot)
    }
    fn new(snapshot: Snapshot, interval: u64, fleet: Option<(Fleet, String)>) -> Self {
        Self {
            fleet,
            snapshot,
            interval,
            samples: VecDeque::new(),
            alerts: VecDeque::new(),
            events: 0,
            cells: 0,
            transactions: 0,
            notifications: 0,
            anomalies: 0,
            last: None,
        }
    }
    pub(super) fn restore(&mut self, reports: Vec<Json>) -> Result<()> {
        for report in reports {
            self.collect(&report);
        }
        self.events = 0;
        self.cells = 0;
        self.transactions = 0;
        self.notifications = 0;
        self.anomalies = 0;
        Ok(())
    }
    fn collect(&mut self, report: &Json) {
        if report["kind"] != "retry" {
            self.cells += report["changed_cells"].as_u64().unwrap_or_default();
            self.events += report["events"].as_u64().unwrap_or_default();
            self.transactions += report["transactions"].as_u64().unwrap_or_default();
            self.samples.push_back(json!({"time_ms":report["time_ms"],"events":report["events"],"cells":report["changed_cells"]}));
            if self.samples.len() > 60 {
                self.samples.pop_front();
            }
            if report["anomaly"]["hits"]
                .as_array()
                .is_some_and(|hits| hits.iter().any(|h| h["new"] == true))
            {
                self.anomalies += 1;
            }
            if report["alert"] == true {
                self.notifications += 1;
                let mut compact = report.clone();
                if let Some(queries) = compact.get_mut("queries").and_then(Json::as_array_mut) {
                    for q in queries {
                        if let Some(delta) = q["delta"].as_object_mut() {
                            delta.remove("samples");
                        }
                    }
                }
                self.alerts.push_front(compact);
                self.alerts.truncate(25);
            }
            if report["kind"] != "idle" || self.last.is_none() {
                self.last = Some(report.clone());
            }
        }
    }
    pub(super) fn update(&mut self, report: &Json) -> Result<()> {
        self.collect(report);
        self.reporter()(
            json!({"kind":report["kind"],"interval_ms":self.interval,"latest":report,
            "last_change":self.last,"samples":self.samples,"alerts":self.alerts,
            "totals":{"cells":self.cells,"events":self.events,"transactions":self.transactions,"alerts":self.notifications,"anomalies":self.anomalies}}),
        )
    }
}
fn serve_range(mut client: TcpStream, route: &str, histories: &Histories) -> Result<()> {
    let parts: Vec<_> = route.split('/').collect();
    let result = match &parts[..] {
        ["compare", name, start, end] => histories
            .get(*name)
            .and_then(|p| super::lineage::compare(p, start.parse().ok()?, end.parse().ok()?).ok()),
        ["lineage", name, at] => histories
            .get(*name)
            .and_then(|p| super::lineage::snapshot(p, at.parse().ok()?).ok()),
        ["range", name, start, end] => histories
            .get(*name)
            .and_then(|p| super::History::request(p.clone(), start, end).ok()),
        _ => None,
    };
    if let Some(value) = result {
        return respond(client, "application/json", value.to_string().as_bytes());
    }
    client
        .write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
    Ok(())
}

fn serve(
    mut stream: TcpStream,
    host: &str,
    token: &str,
    shared: &Snapshot,
    send: &RangeSender,
) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_millis(750)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut buf = [0u8; 8192];
    let mut n = 0;
    while !buf[..n].windows(4).any(|s| s == b"\r\n\r\n") {
        let len = stream.read(&mut buf[n..])?;
        ensure!(len > 0, "Eksik istek");
        n += len;
    }
    let mut lines = std::str::from_utf8(&buf[..n])?.lines();
    let request = lines
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>();
    let mut hosts = lines
        .take_while(|l| !l.is_empty())
        .filter_map(|l| l.split_once(':'))
        .filter(|(key, _)| key.eq_ignore_ascii_case("host"))
        .map(|(_, v)| v.trim());
    let path = match request.as_slice() {
        ["GET", path, "HTTP/1.1" | "HTTP/1.0"]
            if hosts.next() == Some(host) && hosts.next().is_none() =>
        {
            path.strip_prefix(token)
        }
        _ => None,
    };
    let snapshot = shared
        .read()
        .map_err(|_| anyhow::anyhow!("Panel okunamadı"))?
        .clone();
    let generated;
    let (mime, body): (&str, &[u8]) = match path {
        Some("") => ("text/html; charset=utf-8", include_bytes!("dashboard.html")),
        Some("style.css") => ("text/css; charset=utf-8", include_bytes!("dashboard.css")),
        Some("app.js") => (
            "text/javascript; charset=utf-8",
            include_bytes!("dashboard.js"),
        ),
        Some("metrics") => {
            generated = super::analysis::metrics(&snapshot)?;
            ("text/plain; version=0.0.4; charset=utf-8", &generated)
        }
        Some(route)
            if route.starts_with("range/")
                || route.starts_with("lineage/")
                || route.starts_with("compare/") =>
        {
            if let Err(e) = send.try_send((stream, route.to_owned())) {
                let (mut stream, _) = match e {
                    std::sync::mpsc::TrySendError::Full(job)
                    | std::sync::mpsc::TrySendError::Disconnected(job) => job,
                };
                stream.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
            }
            return Ok(());
        }
        Some("status") => ("application/json", &snapshot),
        _ => {
            stream.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )?;
            return Ok(());
        }
    };
    respond(stream, mime, body)
}
fn respond(mut stream: TcpStream, mime: &str, body: &[u8]) -> Result<()> {
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; style-src 'self'; script-src 'self'; connect-src 'self'; img-src data:; frame-ancestors 'none'; base-uri 'none'\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)?;
    Ok(())
}
