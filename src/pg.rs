//! TLS connections sharing one read-only snapshot for both PostgreSQL statements.
#[path = "pg_trace.rs"]
mod trace;
use crate::audit::lineage::{Lineage, Origin, Plan, Selection};
use crate::{
    Args, Policy, audit,
    engine::{self, Data, Key},
};
use anyhow::{Context, Result, bail, ensure};
use postgres::{
    Config, IsolationLevel, Row, Transaction,
    config::SslMode,
    fallible_iterator::FallibleIterator,
    types::{ToSql, Type},
};
use rustls::{
    ClientConfig, RootCertStore,
    pki_types::{CertificateDer, pem::PemObject},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
    process::ExitCode,
    time::Duration,
};
use tokio_postgres_rustls::MakeRustlsConnect;

#[derive(clap::Args)]
pub struct Options {
    #[command(flatten)]
    pub selection: Selection,
    #[command(flatten)]
    server: Server,
    #[arg(long)]
    before: PathBuf,
    #[arg(long)]
    after: PathBuf,
    /// Benzersiz anahtar sütunları. Belirtilmezse group_key, row_id, value katkıları karşılaştırılır
    #[arg(long, value_delimiter = ',')]
    key: Vec<String>,
    /// Odak hücresinde salt okunur dışlama deneyleri için toplam kayıt bütçesi (0–16)
    #[arg(long,default_value_t=0,value_parser=clap::value_parser!(u32).range(0..=16))]
    trace_rows: u32,
    /// Salt okunur sorgu girdisinde bir tamsayıyı değiştir. Örnek orders.amount=499,507
    #[arg(long, requires = "all_effects")]
    vary: Option<String>,
    /// Birlikte dışlanacak en çok kayıt sayısı (1–3, varsayılan 1)
    #[arg(long,requires="trace_rows",value_parser=clap::value_parser!(u32).range(1..=3))]
    depth: Option<u32>,
}
#[derive(clap::Args)]
pub(crate) struct Server {
    /// Sunucu adı veya IP. TLS sertifikası bu adla eşleşmeli
    #[arg(long)]
    pub(crate) host: String,
    #[arg(long,default_value_t=5432,value_parser=clap::value_parser!(u16).range(1..))]
    pub(crate) port: u16,
    /// PostgreSQL veritabanı adı
    #[arg(long)]
    pub(crate) database: String,
    /// Salt okunur rol. Parola SQL_WITNESS_PGPASSWORD ortam değişkeninden okunur
    #[arg(long)]
    pub(crate) user: String,
    /// Özel güven kökleri (PEM). Verilmezse WebPKI kökleri kullanılır
    #[arg(long)]
    pub(crate) ca: Option<PathBuf>,
    /// Her SQL ifadesi için sunucu zaman sınırı
    #[arg(long,default_value_t=30000,value_parser=clap::value_parser!(u32).range(1..=300000))]
    pub(crate) timeout_ms: u32,
}

pub(crate) fn connect(o: &Server) -> Result<postgres::Client> {
    connection(o, &o.user, "SQL_WITNESS_PGPASSWORD")
}
pub(crate) fn decoder(o: &Server, role: &str, password_env: &str) -> Result<postgres::Client> {
    ensure!(
        role != o.user && !role.is_empty(),
        "WAL okuyucusu için ayrı rol gerekli"
    );
    connection(o, role, password_env)
}
pub(crate) fn connection(o: &Server, role: &str, password_env: &str) -> Result<postgres::Client> {
    ensure!(
        !o.host.is_empty() && !o.host.contains(['/', '\\']) && !o.host.starts_with('@'),
        "TCP sunucu adı gerekli"
    );
    let mut cfg = Config::new();
    cfg.host(&o.host)
        .port(o.port)
        .dbname(&o.database)
        .user(role)
        .application_name("sql-witness")
        .ssl_mode(SslMode::Require)
        .connect_timeout(Duration::from_secs(8));
    if let Some(password) = std::env::var_os(password_env) {
        cfg.password(
            password
                .into_string()
                .map_err(|_| anyhow::anyhow!("Parola UTF-8 olmalı"))?,
        );
    }
    let tls = if let Some(path) = &o.ca {
        let mut roots = RootCertStore::empty();
        for cert in CertificateDer::pem_file_iter(path)? {
            roots.add(cert?)?;
        }
        ensure!(!roots.is_empty(), "PEM dosyasında kök sertifika yok");
        let config = ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth();
        MakeRustlsConnect::new(config)
    } else {
        MakeRustlsConnect::with_webpki_roots()
    };
    cfg.connect(tls)
        .context("PostgreSQL bağlantısı kurulamadı. Adres, TLS sertifikası ve rolü kontrol edin")
}

fn integer(t: &Type) -> bool {
    matches!(*t, Type::INT2 | Type::INT4 | Type::INT8)
}
fn key_type(t: &Type) -> bool {
    integer(t) || matches!(*t, Type::TEXT | Type::VARCHAR | Type::BPCHAR)
}
fn cell(r: &Row, i: usize) -> Result<Value> {
    let t = r.columns()[i].type_();
    Ok(match *t {
        Type::INT2 => json!(r.try_get::<_, Option<i16>>(i)?),
        Type::INT4 => json!(r.try_get::<_, Option<i32>>(i)?),
        Type::INT8 => json!(r.try_get::<_, Option<i64>>(i)?),
        Type::TEXT | Type::VARCHAR | Type::BPCHAR => json!(r.try_get::<_, Option<&str>>(i)?),
        Type::BOOL => json!(r.try_get::<_, Option<bool>>(i)?),
        Type::FLOAT4 | Type::FLOAT8 => {
            let n = if *t == Type::FLOAT4 {
                r.try_get::<_, Option<f32>>(i)?.map(f64::from)
            } else {
                r.try_get::<_, Option<f64>>(i)?
            };
            ensure!(n.is_none_or(f64::is_finite), "Sonlu olmayan ondalık değer");
            json!(n)
        }
        _ => bail!("Desteklenmeyen PostgreSQL türü. Açık tür dönüşümü kullanın"),
    })
}
fn key(r: &Row, i: usize) -> Result<Key> {
    match cell(r, i)? {
        Value::String(t) => Ok(Key::Text(t)),
        Value::Number(n) => Ok(Key::Integer(n.as_i64().context("Tamsayı gerekli")?)),
        _ => bail!("Anahtar NULL olamaz"),
    }
}
enum Output {
    Bag(Data),
    Table(audit::Table),
}

fn origins(tx: &mut Transaction<'_>, stmt: &postgres::Statement, sql: &str) -> Result<Plan> {
    let mut plan = Plan {
        formula: crate::expressions::parse(
            sql,
            stmt.columns().iter().map(|c| c.name().to_owned()).collect(),
            true,
        ),
        ..Plan::default()
    };
    let rels = stmt
        .columns()
        .iter()
        .filter_map(|c| c.table_oid())
        .collect::<Vec<_>>();
    let mut catalog = BTreeMap::new();
    if !rels.is_empty() {
        for row in tx.query(
            "SELECT a.attrelid, a.attnum, n.nspname::text, c.relname::text, a.attname::text
          FROM pg_catalog.pg_attribute a JOIN pg_catalog.pg_class c ON c.oid=a.attrelid
          JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
          WHERE a.attrelid=ANY($1::oid[]) AND NOT a.attisdropped",
            &[&rels],
        )? {
            let k = (row.try_get::<_, u32>(0)?, row.try_get::<_, i16>(1)?);
            catalog.insert(
                k,
                Origin {
                    schema: row.try_get(2)?,
                    table: row.try_get(3)?,
                    column: row.try_get(4)?,
                },
            );
        }
    }
    for c in stmt.columns() {
        let origin = c
            .table_oid()
            .zip(c.column_id())
            .and_then(|k| catalog.get(&k))
            .cloned();
        plan.origins.insert(c.name().to_string(), origin);
    }
    Ok(plan)
}
fn read(
    tx: &mut Transaction<'_>,
    stmt: &postgres::Statement,
    keys: &[String],
    max: usize,
) -> Result<Output> {
    read_bound(tx, stmt, keys, max, &[])
}
fn read_bound(
    tx: &mut Transaction<'_>,
    stmt: &postgres::Statement,
    keys: &[String],
    max: usize,
    params: &[&(dyn ToSql + Sync)],
) -> Result<Output> {
    // Extended-query Parse accepts a single statement. Validate metadata even for zero rows.

    let cols = stmt.columns();
    ensure!(
        stmt.params().len() == params.len() && !cols.is_empty(),
        "Tek, parametresiz ve sonuç döndüren sorgu gerekli"
    );
    let names = cols.iter().map(|c| c.name().to_owned()).collect::<Vec<_>>();
    let columns = names.iter().cloned().collect::<BTreeSet<_>>();
    ensure!(
        columns.len() == cols.len() && !columns.contains(""),
        "Sütun adları benzersiz olmalı"
    );
    let mut data = Data::default();
    let mut rows = BTreeMap::new();
    let mut indexes = Vec::new();
    if keys.is_empty() {
        ensure!(
            names == ["group_key", "row_id", "value"]
                && key_type(cols[0].type_())
                && key_type(cols[1].type_())
                && integer(cols[2].type_()),
            "Katkı sorgusu group_key, row_id ve tamsayı value sütunları gerektirir"
        );
    } else {
        for name in keys {
            let i = names
                .iter()
                .position(|x| x == name)
                .context("Sonuç anahtarı bulunamadı")?;
            ensure!(
                key_type(cols[i].type_()),
                "Anahtar metin veya tamsayı olmalı"
            );
            indexes.push(i);
        }
        for c in cols {
            ensure!(
                key_type(c.type_())
                    || matches!(*c.type_(), Type::BOOL | Type::FLOAT4 | Type::FLOAT8),
                "Desteklenmeyen PostgreSQL türü {}. Açık dönüşüm kullanın",
                c.type_()
            );
        }
    }
    let mut iter = tx.query_raw(stmt, params.iter().copied())?;
    let mut n = 0;
    while let Some(r) = iter.next()? {
        n += 1;
        ensure!(n <= max, "Satır sınırı aşıldı");
        if keys.is_empty() {
            data.push(
                key(&r, 0)?,
                key(&r, 1)?,
                cell(&r, 2)?.as_i64().context("value NULL olamaz")?,
            );
        } else {
            let id = indexes
                .iter()
                .map(|&i| key(&r, i))
                .collect::<Result<Vec<_>>>()?;
            let mut record = BTreeMap::new();
            for (i, name) in names.iter().enumerate() {
                if !indexes.contains(&i) {
                    record.insert(name.clone(), cell(&r, i)?);
                }
            }
            ensure!(
                rows.insert(id, record).is_none(),
                "Sonuç anahtarı benzersiz olmalı"
            );
        }
    }
    if keys.is_empty() {
        Ok(Output::Bag(data))
    } else {
        Ok(Output::Table(audit::Table { columns, rows }))
    }
}

pub(crate) fn keyed(
    tx: &mut Transaction<'_>,
    sql: &str,
    keys: &[String],
    max: usize,
) -> Result<audit::Table> {
    let stmt = tx.prepare(sql)?;
    let Output::Table(table) = read(tx, &stmt, keys, max)? else {
        unreachable!()
    };
    Ok(table)
}

pub fn run(args: &Args, o: &Options) -> Result<ExitCode> {
    ensure!(
        args.probe.is_none()
            && !args.ordered
            && !args.plan
            && args.radius.is_none()
            && args.trial_limit.is_none()
            && args.probe_rows == 32,
        "PostgreSQL salt okunur karşılaştırmada SQLite seçenekleri kullanılamaz"
    );
    ensure!(
        !args.counts_only || (!args.show_keys && args.html.is_none()),
        "--counts-only ile ayrıntı kullanılamaz"
    );
    ensure!(
        o.key.is_empty() || !matches!(args.fail_on, Policy::Summary),
        "Anahtarlı kipte --fail-on any veya never kullanın"
    );
    ensure!(
        o.key.iter().all(|k| !k.is_empty())
            && o.key.iter().collect::<BTreeSet<_>>().len() == o.key.len(),
        "Anahtar adları boş veya tekrarlı olamaz"
    );
    ensure!(
        !o.selection.lineage || !o.key.is_empty(),
        "PostgreSQL veri kökeni için --key gerekli"
    );
    ensure!(
        o.trace_rows == 0 || o.selection.focus.is_some() || o.selection.source.is_some(),
        "PostgreSQL kayıt deneyleri için --key --lineage --focus gerekli"
    );
    ensure!(
        !o.selection.all_effects || o.trace_rows > 0 || o.selection.source.is_some(),
        "--all-effects için pozitif --trace-rows gerekli"
    );
    ensure!(
        o.trace_rows > 0 || o.selection.source.is_some() || o.depth.is_none(),
        "--depth için pozitif --trace-rows gerekli"
    );
    let before = fs::read_to_string(&o.before)?;
    ensure!(
        !o.selection.explain || o.trace_rows > 0,
        "--explain için pozitif --trace-rows gerekli"
    );
    let after = fs::read_to_string(&o.after)?;
    let mut clients = (0..o.selection.workers())
        .map(|_| connect(&o.server))
        .collect::<Result<Vec<_>>>()?;
    let mut transactions = Vec::new();
    let mut snapshot: Option<String> = None;
    for client in &mut clients {
        let mut tx = client
            .build_transaction()
            .isolation_level(IsolationLevel::RepeatableRead)
            .read_only(true)
            .start()?;
        if let Some(id) = &snapshot {
            tx.batch_execute(&format!("SET TRANSACTION SNAPSHOT '{id}'"))?;
        }
        tx.batch_execute(&format!(
            "SET LOCAL statement_timeout = {}; SET LOCAL idle_in_transaction_session_timeout = 60000",
            o.server.timeout_ms
        ))?;
        if snapshot.is_none() && o.selection.workers() > 1 {
            let id: String = tx
                .query_one("SELECT pg_catalog.pg_export_snapshot()", &[])?
                .try_get(0)?;
            ensure!(
                !id.is_empty() && id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-'),
                "Geçersiz PostgreSQL anlık görüntü kimliği"
            );
            snapshot = Some(id);
        }
        transactions.push(tx);
    }
    let tx = &mut transactions[0];
    let (a_sql, b_sql) = (before, after);
    let before = tx.prepare(&a_sql).context("Önceki PostgreSQL sorgusu")?;
    let after = tx.prepare(&b_sql).context("Yeni PostgreSQL sorgusu")?;
    let plans = if o.selection.lineage {
        Some([origins(tx, &before, &a_sql)?, origins(tx, &after, &b_sql)?])
    } else {
        None
    };
    let mut baseline = |stmt: &postgres::Statement, sql: &str| -> Result<Output> {
        if !o.selection.focus_only {
            return read(tx, stmt, &o.key, args.max_rows);
        }
        ensure!(stmt.params().is_empty(), "Parametresiz sorgu gerekli");
        let target = o.selection.id()?.context("--focus gerekli")?;
        let shape = crate::focus::Shape::parse(sql, &o.key, &target, true)
            .context("--focus-only için sorgu aşamaları çözümlenemedi")?;
        let filtered = tx.prepare(&shape.filtered(&o.key, &target, true))?;
        let params = target.iter().map(trace::param).collect::<Vec<_>>();
        let out = read_bound(tx, &filtered, &o.key, args.max_rows, &params)?;
        if let Output::Table(t) = &out {
            ensure!(
                t.rows.keys().all(|k| k == &target),
                "Belirsiz odak anahtarı"
            );
        }
        Ok(out)
    };
    let a = baseline(&before, &a_sql).context("Önceki PostgreSQL sorgusu")?;
    let b = baseline(&after, &b_sql).context("Yeni PostgreSQL sorgusu")?;
    match (a, b) {
        (Output::Bag(a), Output::Bag(b)) => {
            for tx in transactions.into_iter().rev() {
                tx.rollback().context("PostgreSQL işlemi kapatılamadı")?;
            }
            crate::emit(args, engine::compare(a, b, args.show_keys, args.limit))
        }
        (Output::Table(a), Output::Table(b)) => {
            let mut lineage = plans
                .map(|p| Lineage::new(p, [&a, &b], &o.key, &o.selection, args))
                .transpose()?;
            if o.trace_rows > 0 || o.selection.source.is_some() {
                trace::measure(
                    &mut transactions,
                    o,
                    args.max_rows,
                    [&a_sql, &b_sql],
                    [&a, &b],
                    lineage.as_mut().context("Veri kökeni gerekli")?,
                )?;
            }
            for tx in transactions.into_iter().rev() {
                tx.rollback().context("PostgreSQL işlemi kapatılamadı")?;
            }
            audit::postgres_report(args, &o.key, a, b, lineage)
        }
        _ => unreachable!(),
    }
}
