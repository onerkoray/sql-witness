//! One locked consumer per state. The slot is acknowledged only after a
//! durable checkpoint and, when configured, an idempotent local delivery.
use super::{
    Args, Checkpoint, Context, ExitCode, Options as PgOptions, Result, Session, State, ensure, fs,
    hash,
};
use crate::Policy;
use serde_json::{Value as Json, json};
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[path = "watch_analysis.rs"]
mod analysis;
#[path = "watch_anomaly.rs"]
mod anomaly;
#[path = "watch_lineage.rs"]
mod lineage;
#[path = "watch_otlp.rs"]
mod otlp;
pub(crate) use lineage::Lineage;
#[path = "watch_rules.rs"]
mod rules;
pub(crate) use analysis::History;
#[path = "dashboard.rs"]
mod dashboard;
#[path = "fleet.rs"]
mod fleet;
#[path = "watch_store.rs"]
mod store;
pub(crate) use fleet::{Fleet, monitor};

#[derive(clap::Args)]
pub(super) struct WatchOptions {
    /// WAL değişikliklerini sürekli izle. Ayrılmış yuvanın onayı gerekir
    #[arg(long, requires = "ack_wal")]
    pub watch: bool,
    /// İki ölçüm arasındaki bekleme (100–60000 ms, varsayılan 1000)
    #[arg(long,requires="watch",value_parser=clap::value_parser!(u64).range(100..=60000))]
    interval_ms: Option<u64>,
    /// Başarılı ölçüm sayısına ulaşınca dur. Varsayılan süresiz
    #[arg(long,requires="watch",value_parser=clap::value_parser!(u64).range(1..))]
    max_polls: Option<u64>,
    /// Bu kadar sonuç hücresi değiştiğinde bildir (varsayılan 1)
    #[arg(long,requires="watch",value_parser=clap::value_parser!(u64).range(1..))]
    min_cells: Option<u64>,
    /// Etki bildirimlerini ayrı JSON dosyaları olarak bu dizinde sakla
    #[arg(long, requires = "watch", value_name = "DİZİN")]
    alerts: Option<PathBuf>,
    /// Yerel canlı panel için 127.0.0.1 bağlantı noktası (0 ile otomatik seç)
    #[arg(long, requires = "watch", value_name = "PORT")]
    dashboard: Option<u16>,
    /// Geçici bağlantı hatasında artan beklemeli yeniden deneme sayısı (varsayılan 5)
    #[arg(long,requires="watch",value_parser=clap::value_parser!(u32).range(0..=30))]
    retries: Option<u32>,
    /// Ölçümleri saklayacak yerel SQLite dosyası
    #[arg(long, requires = "watch")]
    history: Option<PathBuf>,
    /// Saklanacak son ölçüm sayısı (varsayılan 10000)
    #[arg(long,requires="history",value_parser=clap::value_parser!(u32).range(1..=10000000))]
    keep: Option<u32>,
    /// Koşullu alarm kuralları (JSON), --min-cells yerine kullanılır
    #[arg(long, requires = "history", conflicts_with = "min_cells")]
    rules: Option<PathBuf>,
    /// Son 60 ölçüm üzerinden otomatik sıçrama tespiti
    #[arg(long, requires = "history")]
    anomaly: bool,
    /// OTLP/HTTP iz adresini içeren ortam değişkeninin adı
    #[arg(long, requires = "history")]
    otlp_env: Option<String>,
    /// HTTPS webhook adresini içeren ortam değişkeninin adı
    #[arg(long, requires = "history")]
    webhook_env: Option<String>,
    #[arg(skip)]
    source: Option<String>,
    #[arg(skip)]
    credentials: Option<(String, String)>,
}
impl WatchOptions {
    pub(super) fn reader_env(&self) -> &str {
        self.credentials
            .as_ref()
            .map_or("SQL_WITNESS_PGPASSWORD", |p| p.0.as_str())
    }
    pub(super) fn decoder_env(&self) -> &str {
        self.credentials
            .as_ref()
            .map_or("SQL_WITNESS_WAL_PASSWORD", |p| p.1.as_str())
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn transient(err: &anyhow::Error) -> bool {
    err.chain()
        .filter_map(|e| e.downcast_ref::<postgres::Error>())
        .any(|e| {
            e.is_closed()
                || e.code().is_some_and(|c| {
                    c.code().starts_with("08")
                        || matches!(c.code(), "57P01" | "57P02" | "57P03" | "53300")
                })
                || (e.code().is_none() && err.chain().any(|x| x.is::<io::Error>()))
        })
}
fn emit(data: &Json) -> Result<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "{data}")?;
    out.flush()?;
    Ok(())
}
fn deliver(folder: &Path, alert: &Json) -> Result<()> {
    let bytes = serde_json::to_vec(alert)?;
    let key = hash(&bytes).replace('/', "_").replace('+', "-");
    let path = folder.join(format!("impact-{key}.json"));
    if path.try_exists()? {
        ensure!(fs::read(&path)? == bytes, "Bildirim dosyası uyuşmuyor");
    } else {
        let tmp = folder.join(format!(".impact-{key}-{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&tmp)?;
        let result = (|| -> Result<()> {
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::hard_link(&tmp, &path)?;
            Ok(())
        })();
        let _ = fs::remove_file(&tmp);
        result?;
    }
    #[cfg(unix)]
    fs::File::open(folder)?.sync_all()?;
    Ok(())
}
fn drain(
    file: &Checkpoint<'_>,
    state: &mut State,
    folder: Option<&Path>,
    store: &mut Option<store::Store>,
) -> Result<()> {
    let pending = state.pending_history.is_some() || state.pending_alert.is_some();
    if let Some(report) = state.pending_history.take() {
        store
            .as_mut()
            .context("Bekleyen ölçüm için aynı --history dosyası gerekli")?
            .replay(&report)?;
    }
    if let Some(alert) = state.pending_alert.take() {
        let dir = folder.context("Bekleyen bildirim var. Aynı --alerts dizinini kullanın")?;
        deliver(dir, &alert).context("Bildirim yazılamadı. WAL konumu onaylanmadı")?;
    }
    if pending {
        file.write_state(state, false)?;
    }
    Ok(())
}

fn classify(output: &Json, min_cells: u64) -> &'static str {
    if output["generation"] == 1 {
        "baseline"
    } else if output["changed_cells"].as_u64().unwrap_or_default() >= min_cells {
        "impact"
    } else if output["events"] != 0 || output["lineage_changed"] == true {
        "change"
    } else {
        "idle"
    }
}

fn poll(
    session: &mut Session,
    args: &Args,
    o: &PgOptions,
    manifest: &[u8],
    file: &Checkpoint<'_>,
    previous: State,
    store: &mut Option<store::Store>,
) -> Result<(State, Json)> {
    let started = Instant::now();
    let old_generation = previous.generation;
    let old_cursor = previous
        .journal
        .as_ref()
        .and_then(|j| j.wal.as_ref())
        .map(|w| w.lsn.clone());
    let (measurement, ack) = session.measure(args, o, manifest, previous)?;
    let mut state = measurement.next;
    let mut output = measurement.output;
    let kind = classify(&output, o.live.min_cells.unwrap_or(1));
    output["kind"] = json!(kind);
    output["time_ms"] = json!(now());
    output["alert"] = json!(kind == "impact");
    if let Some(name) = &o.live.source {
        output["source"] = json!(name);
    }
    output["poll_ms"] = json!(started.elapsed().as_millis() as u64);
    if let Some(db) = store {
        db.decide(&mut output)?;
    }
    let kind = output["kind"].as_str().context("Ölçüm türü eksik")?;
    if kind == "impact" && o.live.alerts.is_some() {
        state.pending_alert = Some(output.clone());
    }
    // A heartbeat alone must not rewrite a potentially large checkpoint.
    if kind == "idle"
        && output["executed"] == 0
        && old_cursor.as_deref() == output["cursor"].as_str()
    {
        state.generation = old_generation;
        output["generation"] = json!(old_generation);
        if let Some(history) = store {
            history.record(&output)?;
        }
    } else {
        if let Some(history) = store {
            state.pending_history = Some(history.envelope(&output));
        }
        file.save(&state)?;
        drain(file, &mut state, o.live.alerts.as_deref(), store)?;
    }
    session.acknowledge(ack)?;
    if let Some(history) = store {
        output["history"] = history.status()?;
    }
    output["poll_ms"] = json!(started.elapsed().as_millis() as u64);
    Ok((state, output))
}

pub(super) fn run(
    args: &Args,
    o: &PgOptions,
    manifest: &[u8],
    file: &Checkpoint<'_>,
    mut state: State,
    shared_panel: Option<dashboard::Panel>,
) -> Result<ExitCode> {
    let options = &o.live;
    ensure!(
        !args.show_keys && args.html.is_none() && matches!(args.fail_on, Policy::Never),
        "--watch ile --show-keys, --html veya hata eşiği kullanılamaz"
    );
    let mut store = store::Store::open(o, args.counts_only)?;
    if let Some(dir) = &options.alerts {
        fs::create_dir_all(dir)?;
    }
    drain(file, &mut state, options.alerts.as_deref(), &mut store)?;
    let interval = options.interval_ms.unwrap_or(1000);
    let mut panel = options
        .dashboard
        .map(|port| dashboard::Panel::start(port, interval, options.history.clone()))
        .transpose()?
        .or(shared_panel);
    if let (Some(p), Some(db)) = (&mut panel, &store) {
        p.restore(db.restore()?)?;
    }
    let mut session = None;
    let mut failures = 0;
    let mut polls = 0;
    loop {
        let result = (|| {
            if session.is_none() {
                session = Some(Session::connect(o)?);
            }
            poll(
                session.as_mut().context("Bağlantı yok")?,
                args,
                o,
                manifest,
                file,
                state,
                &mut store,
            )
        })();
        match result {
            Ok((next, mut output)) => {
                polls += 1;
                failures = 0;
                state = next;
                output["poll"] = json!(polls);
                if let Some(panel) = &mut panel {
                    panel.update(&output)?;
                }
                emit(&output)?;
                if options.max_polls == Some(polls) {
                    return Ok(ExitCode::SUCCESS);
                }
                thread::sleep(Duration::from_millis(interval));
            }
            Err(e) if transient(&e) && failures < options.retries.unwrap_or(5) => {
                session = None;
                let delay = (250u64 << failures.min(7)).min(30000);
                failures += 1;
                let mut notice = json!({"kind":"retry","time_ms":now(),"attempt":failures,"delay_ms":delay,"alert":false});
                if let Some(name) = &options.source {
                    notice["source"] = json!(name);
                }
                if let Some(panel) = &mut panel {
                    panel.update(&notice)?;
                }
                emit(&notice)?;
                thread::sleep(Duration::from_millis(delay));
                state = file.load()?;
                ensure!(state.generation > 0 || polls == 0, "Takip durumu kayboldu");
                drain(file, &mut state, options.alerts.as_deref(), &mut store)?;
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn alert_policy_uses_net_cells() {
        let mut sample = json!({"generation":1,"events":6,"changed_cells":3});
        assert_eq!(classify(&sample, 1), "baseline");
        sample["generation"] = json!(2);
        assert_eq!(classify(&sample, 4), "change");
        assert_eq!(classify(&sample, 3), "impact");
        sample["changed_cells"] = json!(0);
        assert_eq!(classify(&sample, 1), "change");
        sample["events"] = json!(0);
        assert_eq!(classify(&sample, 1), "idle");
    }
}
