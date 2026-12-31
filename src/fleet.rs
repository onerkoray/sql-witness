//! Run one independent reader/decoder pair per database. Only the read-only
//! HTTP snapshot is shared. No worker modifies process environment variables.
use super::{
    Args, Checkpoint, Context, ExitCode, Json, PathBuf, PgOptions, Result, WatchOptions, dashboard,
    emit, ensure, fs, json, now, thread,
};
use crate::pg;
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(clap::Args)]
pub(crate) struct Fleet {
    /// Kaynak listesi. Göreli manifest ve CA yolları bu dosyaya göredir
    #[arg(long)]
    config: PathBuf,
    /// Her kaynak için ayrı durum ve SQLite geçmişinin tutulacağı dizin
    #[arg(long)]
    state_dir: PathBuf,
    /// Yalnızca izleyiciye ayrılmış yuvaları ilerlet
    #[arg(long, required = true)]
    ack_wal: bool,
    /// Yerel panel bağlantı noktası (0 ile otomatik seç)
    #[arg(long)]
    dashboard: Option<u16>,
    #[arg(long,default_value_t=1000,value_parser=clap::value_parser!(u64).range(100..=60000))]
    interval_ms: u64,
    #[arg(long,value_parser=clap::value_parser!(u64).range(1..))]
    max_polls: Option<u64>,
    #[arg(long,default_value_t=10000,value_parser=clap::value_parser!(u32).range(1..=10000000))]
    keep: u32,
    #[arg(long,default_value_t=1,value_parser=clap::value_parser!(u64).range(1..))]
    min_cells: u64,
    #[arg(long,default_value_t=5,value_parser=clap::value_parser!(u32).range(0..=30))]
    retries: u32,
    /// Kaynak başına alt dizinde JSON etki dosyaları üret
    #[arg(long)]
    alerts: Option<PathBuf>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    sources: Vec<Source>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    name: String,
    host: String,
    port: Option<u16>,
    database: String,
    user: String,
    wal_user: String,
    publication: String,
    wal_slot: String,
    manifest: PathBuf,
    ca: Option<PathBuf>,
    password_env: String,
    wal_password_env: String,
    #[serde(default)]
    anomaly: bool,
    otlp_env: Option<String>,
    webhook_env: Option<String>,
    rules: Option<PathBuf>,
}

impl Fleet {
    fn sources(&self) -> Result<Vec<PgOptions>> {
        ensure!(self.ack_wal, "--ack-wal gerekli");
        let list: List = serde_json::from_slice(&fs::read(&self.config)?)?;
        ensure!(
            (1..=16).contains(&list.sources.len()),
            "1–16 kaynak gerekli"
        );
        let base = self.config.parent().context("Ayar dizini eksik")?;
        let mut names = BTreeSet::new();
        let mut slots = BTreeSet::new();
        let mut jobs = Vec::new();
        for row in list.sources {
            let name = row.name;
            ensure!(
                (1..=48).contains(&name.len())
                    && name.bytes().all(|c| c.is_ascii_lowercase()
                        || c.is_ascii_digit()
                        || c == b'-'
                        || c == b'_')
                    && names.insert(name.clone()),
                "Benzersiz küçük harfli kaynak adı gerekli"
            );
            let port = row.port.unwrap_or(5432);
            ensure!(
                port != 0
                    && !row.host.is_empty()
                    && !row.database.is_empty()
                    && row.user != row.wal_user
                    && slots.insert((row.host.to_ascii_lowercase(), port, row.wal_slot.clone())),
                "Çakışan yuva, adres veya rol"
            );
            for var in [&row.password_env, &row.wal_password_env] {
                ensure!(
                    !var.is_empty()
                        && var.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                        && std::env::var_os(var).is_some(),
                    "Kaynak {name} için parola ortam değişkeni eksik"
                );
            }
            ensure!(
                row.rules.is_none() || self.min_cells == 1,
                "Kurallarla --min-cells birlikte kullanılamaz"
            );
            let manifest = base.join(row.manifest);
            let _: super::super::Manifest = serde_json::from_slice(&fs::read(&manifest)?)?;
            jobs.push(PgOptions {
                server: pg::Server {
                    host: row.host,
                    port,
                    user: row.user,
                    database: row.database,
                    ca: row.ca.map(|p| base.join(p)),
                    timeout_ms: 30000,
                },
                manifest,
                state: self.state_dir.join(format!("{name}.swtrack")),
                wal_slot: Some(row.wal_slot),
                publication: Some(row.publication),
                wal_user: Some(row.wal_user),
                ack_wal: true,
                live: WatchOptions {
                    watch: true,
                    source: Some(name.clone()),
                    dashboard: None,
                    interval_ms: Some(self.interval_ms),
                    max_polls: self.max_polls,
                    keep: Some(self.keep),
                    min_cells: Some(self.min_cells),
                    retries: Some(self.retries),
                    history: Some(self.state_dir.join(format!("{name}.sqlite"))),
                    anomaly: row.anomaly,
                    otlp_env: row.otlp_env,
                    webhook_env: row.webhook_env,
                    rules: row.rules.map(|p| base.join(p)),
                    credentials: Some((row.password_env, row.wal_password_env)),
                    alerts: self.alerts.as_ref().map(|d| d.join(name)),
                },
            });
        }
        Ok(jobs)
    }
}
pub(crate) fn monitor(args: &Args, cfg: &Fleet) -> Result<ExitCode> {
    super::super::validate(args)?;
    let jobs = cfg.sources()?;
    fs::create_dir_all(&cfg.state_dir)?;
    let names: Vec<_> = jobs.iter().filter_map(|o| o.live.source.clone()).collect();
    let histories = jobs
        .iter()
        .filter_map(|o| Some((o.live.source.clone()?, o.live.history.clone()?)))
        .collect();
    let mut panels = cfg
        .dashboard
        .map(|port| dashboard::Panel::fleet(port, cfg.interval_ms, &names, histories))
        .transpose()?
        .unwrap_or_default();
    let failed = thread::scope(|scope| {
        let mut handles = Vec::new();
        for o in jobs {
            let name = o.live.source.clone().expect("configured source");
            let panel = panels.remove(&name);
            handles.push(scope.spawn(move || {
                let report = panel.as_ref().map(|p| p.reporter());
                let result = (|| {
                    let (file, state) = Checkpoint::open(&o.state)?;
                    let manifest = fs::read(&o.manifest)?;
                    super::run(args, &o, &manifest, &file, state, panel)
                })();
                if let Err(err) = result {
                    let event: Json =
                        json!({"kind":"error","time_ms":now(),"source":name,"alert":false});
                    if let Some(report) = report {
                        let _ = report(event.clone());
                    }
                    let _ = emit(&event);
                    if !args.counts_only {
                        eprintln!("{name} · {err:#}");
                    }
                    return true;
                }
                false
            }));
        }
        let mut failed = false;
        for h in handles {
            failed |= h.join().unwrap_or(true);
        }
        failed
    });
    Ok(if failed {
        ExitCode::from(2)
    } else {
        ExitCode::SUCCESS
    })
}
