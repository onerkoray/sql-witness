//! Read only the committed interval (checkpoint, head] in one repeatable-read
//! snapshot. A sequence alone cannot preserve commit order across writers.
use super::{
    Args, Checkpoint, ExitCode, Manifest, Map, PathBuf, Plan, Run, Set, State, encode, fs, hash,
    quote, validate,
};
use crate::{focus::Shape, pg};
use anyhow::{Context, Result, ensure};
use postgres::{IsolationLevel, Transaction};
use serde::{Deserialize, Serialize};
use sqlparser::{
    dialect::PostgreSqlDialect,
    tokenizer::{Token, Tokenizer},
};

#[path = "pg_wal.rs"]
mod wal;
#[path = "pg_watch.rs"]
pub(crate) mod watch;
#[derive(clap::Args)]
pub struct Options {
    #[command(flatten)]
    server: pg::Server,
    /// Bağımlılık sıralı PostgreSQL SELECT sorguları
    #[arg(long)]
    manifest: PathBuf,
    /// Son başarılı günlük konumunu ve sonuç özetlerini tutan yerel dosya
    #[arg(long)]
    state: PathBuf,
    /// Ayrılmış pgoutput mantıksal çoğaltma yuvası
    #[arg(long,requires_all=["publication","wal_user"])]
    wal_slot: Option<String>,
    /// Filtrelenmemiş, açık tablo listeli yayın
    #[arg(long, requires = "wal_slot")]
    publication: Option<String>,
    /// Ayrı WAL rolü, parola SQL_WITNESS_WAL_PASSWORD üzerinden okunur
    #[arg(long, requires = "wal_slot")]
    wal_user: Option<String>,
    /// Başarılı yerel kayıttan sonra yalnız bu izleyiciye ait yuvayı ilerlet
    #[arg(long, requires = "wal_slot")]
    ack_wal: bool,
    #[command(flatten)]
    live: watch::WatchOptions,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Cursor {
    identity: String,
    pub position: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wal: Option<wal::Offset>,
}

fn cursor(tx: &mut Transaction<'_>, server: &pg::Server) -> Result<Cursor> {
    let row = tx
        .query_one(
            "SELECT stream::text, position FROM sql_witness.head WHERE singleton",
            &[],
        )
        .context("PostgreSQL günlüğü bulunamadı veya okunamıyor")?;
    let stream: String = row.try_get(0)?;
    let position: i64 = row.try_get(1)?;
    ensure!(position >= 0, "Geçersiz günlük konumu");
    let identity = hash(&serde_json::to_vec(&(
        &server.host,
        server.port,
        &server.database,
        &server.user,
        stream,
    ))?);
    Ok(Cursor {
        identity,
        position,
        wal: None,
    })
}

// The manifest must explicitly reference ordinary, tracked source tables.
// Reject views, inheritance, partial or disabled triggers and row policies.
fn relation(
    tx: &mut Transaction<'_>,
    input: &str,
    publication: Option<&str>,
) -> Result<(String, u32, String)> {
    if let Some(name) = publication {
        return wal::relation(tx, input, name);
    }
    let row=tx.query_one(
        "SELECT pg_catalog.quote_ident(n.nspname)||'.'||pg_catalog.quote_ident(c.relname),
                c.oid, t.oid, (SELECT string_agg(a.attname::text || ':' || a.atttypid::text || ':' || a.atttypmod::text, ',' ORDER BY a.attnum)
                    FROM pg_catalog.pg_attribute a WHERE a.attrelid=c.oid AND a.attnum>0 AND NOT a.attisdropped), t.xmin::text
         FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
         JOIN pg_catalog.pg_trigger t ON t.tgrelid=c.oid
         WHERE c.oid=pg_catalog.to_regclass($1::text) AND c.relkind='r' AND NOT c.relhassubclass
         AND NOT c.relrowsecurity AND c.relpersistence='p' AND t.tgtype=60
         AND t.tgenabled IN ('O','A') AND t.tgqual IS NULL AND t.tgattr=''::int2vector
         AND t.tgfoid='sql_witness.capture()'::regprocedure
         AND pg_catalog.has_table_privilege(c.oid,'SELECT')",
         &[&input]).context("Tek, etkin ve eksiksiz günlük tetikleyicisi olan okunabilir tablo gerekli")?;
    let oid: u32 = row.try_get(1)?;
    let trigger: u32 = row.try_get(2)?;
    let fields: String = row.try_get(3)?;
    // ALTER TABLE ... DISABLE/ENABLE can hide writes between observations.
    // A changed trigger catalog tuple forces an uncached read.
    let trigger_version: String = row.try_get(4)?;
    Ok((
        row.try_get(0)?,
        oid,
        hash(&serde_json::to_vec(&(
            oid,
            trigger,
            fields,
            trigger_version,
        ))?),
    ))
}

// Restrict cacheable expressions to a small deterministic SQL subset. The
// query author must still supply stable ordering and tracked data sources.
fn validate_sql(sql: &str) -> Result<()> {
    let tokens = Tokenizer::new(&PostgreSqlDialect {}, sql).tokenize()?;
    let tokens = tokens
        .into_iter()
        .filter(|t| !matches!(t, Token::Whitespace(_)))
        .collect::<Vec<_>>();
    for (i, t) in tokens.iter().enumerate() {
        let Token::Word(word) = t else { continue };
        let id = word.value.to_ascii_lowercase();
        ensure!(
            !matches!(
                id.as_str(),
                "current_date"
                    | "current_time"
                    | "current_timestamp"
                    | "localtimestamp"
                    | "localtime"
                    | "current_user"
                    | "session_user"
                    | "current_role"
                    | "current_schema"
                    | "tablesample"
            ),
            "Zamana veya oturuma bağlı sorgu izlenemez"
        );
        if matches!(tokens.get(i + 1), Some(Token::LParen)) {
            ensure!(
                word.quote_style.is_none()
                    && (i == 0 || tokens[i - 1] != Token::Period)
                    && matches!(
                        id.as_str(),
                        "count"
                            | "sum"
                            | "min"
                            | "max"
                            | "avg"
                            | "abs"
                            | "round"
                            | "coalesce"
                            | "nullif"
                            | "greatest"
                            | "least"
                            | "lower"
                            | "upper"
                            | "length"
                            | "cast"
                            | "row_number"
                            | "rank"
                            | "dense_rank"
                            | "over"
                            | "as"
                            | "in"
                            | "filter"
                            | "exists"
                            | "where"
                            | "and"
                            | "or"
                            | "not"
                            | "select"
                            | "when"
                            | "from"
                            | "on"
                            | "by"
                            | "distinct"
                    ),
                "Günlük için desteklenmeyen işlev veya ifade"
            );
        }
    }
    Ok(())
}

fn prepare(
    tx: &mut Transaction<'_>,
    manifest: Manifest,
    next: &mut State,
    changed: &Set<u32>,
    names: &mut Set<String>,
    publication: Option<&str>,
) -> Result<Vec<Plan>> {
    ensure!(
        (1..=128).contains(&manifest.queries.len()),
        "1–128 sorgu gerekli"
    );
    let mut plans = Vec::<Plan>::new();
    let mut definitions = Vec::<String>::new();
    for mut node in manifest.queries {
        ensure!(
            !node.name.is_empty()
                && node.name.len() <= 63
                && node
                    .name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                && !plans.iter().any(|p| p.node.name == node.name),
            "Benzersiz küçük harfli sorgu adı gerekli"
        );
        ensure!(
            !node.key.is_empty() && node.key.iter().collect::<Set<_>>().len() == node.key.len(),
            "Benzersiz sonuç anahtarı gerekli"
        );
        let shape = Shape::parse(&node.sql, &[], &[], true)
            .context("PostgreSQL sorgu bağımlılıkları çözümlenemedi")?;
        validate_sql(&node.sql)?;
        let mut inputs = Set::new();
        let mut sources = Set::new();
        let mut ancestors = Set::new();
        for input in shape.inputs {
            if !input.qualified {
                let p = plans.iter().find(|p| p.node.name == input.table).context(
                    "Kaynak tablosunu şema adıyla yazın veya önceki bir sorguyu kullanın",
                )?;
                inputs.insert(p.node.name.clone());
                ancestors.insert(p.node.name.clone());
                ancestors.extend(p.ancestors.iter().cloned());
                sources.extend(p.sources.iter().cloned());
            } else {
                let (name, oid, signature) = relation(tx, &input.relation, publication)?;
                if changed.contains(&oid) {
                    names.insert(name.clone());
                }
                inputs.insert(name.clone());
                sources.insert(name.clone());
                next.tables.insert(name, signature);
            }
        }
        ensure!(!sources.is_empty(), "İzlenebilir kaynak gerekli");
        let parents = plans
            .iter()
            .enumerate()
            .filter(|(_, p)| ancestors.contains(&p.node.name))
            .map(|(i, _)| definitions[i].as_str())
            .collect::<Vec<_>>();
        node.sql.truncate(shape.original_len);
        let definition = format!("{} AS (\n{}\n)", quote(&node.name), node.sql);
        if !parents.is_empty() {
            node.sql = format!(
                "WITH {} SELECT * FROM (\n{}\n) AS sw_result",
                parents.join(", "),
                node.sql
            );
        }
        let revision = hash(&serde_json::to_vec(&(env!("CARGO_PKG_VERSION"), &node))?);
        definitions.push(definition);
        plans.push(Plan {
            node,
            inputs,
            ancestors,
            sources,
            revision,
        });
    }
    Ok(plans)
}

pub fn run(args: &Args, o: &Options) -> Result<ExitCode> {
    validate(args)?;
    let manifest = fs::read(&o.manifest)?;
    let _: Manifest = serde_json::from_slice(&manifest)?;
    let (checkpoint, previous) = Checkpoint::open(&o.state)?;
    if o.live.watch {
        return watch::run(args, o, &manifest, &checkpoint, previous, None);
    }
    ensure!(
        previous.pending_alert.is_none() && previous.pending_history.is_none(),
        "Bekleyen kayıt için --watch ve önceki teslim seçenekleriyle devam edin"
    );
    let mut session = Session::connect(o)?;
    let (measurement, ack) = session.measure(args, o, &manifest, previous)?;
    checkpoint.save(&measurement.next)?;
    session.acknowledge(ack)?;
    measurement.print()
}

struct Session {
    reader: postgres::Client,
    decoder: Option<postgres::Client>,
}
impl Session {
    fn connect(o: &Options) -> Result<Self> {
        Ok(Self {
            reader: pg::connection(&o.server, &o.server.user, o.live.reader_env())?,
            decoder: o
                .wal_user
                .as_deref()
                .map(|role| pg::decoder(&o.server, role, o.live.decoder_env()))
                .transpose()?,
        })
    }
    fn acknowledge(&mut self, ack: Option<wal::Ack>) -> Result<()> {
        if let Some(job) = ack {
            job.advance(self.decoder.as_mut().context("WAL bağlantısı gerekli")?)
                .context("Yerel durum kaydedildi ancak WAL onayı başarısız oldu")?;
        }
        Ok(())
    }
    fn measure(
        &mut self,
        args: &Args,
        o: &Options,
        manifest: &[u8],
        previous: State,
    ) -> Result<(super::Measurement, Option<wal::Ack>)> {
        let manifest = serde_json::from_slice(manifest)?;
        let client = &mut self.reader;
        let mut lag_bytes = None;
        let mut deferred = false;
        let mut tx = client
            .build_transaction()
            .isolation_level(IsolationLevel::RepeatableRead)
            .read_only(true)
            .start()?;
        tx.batch_execute(&format!("SET LOCAL statement_timeout={}; SET LOCAL idle_in_transaction_session_timeout=60000; SET LOCAL search_path=pg_catalog; SET LOCAL TIME ZONE 'UTC'",o.server.timeout_ms))?;
        let mut ack = None;
        let (head, events, changed) = if let Some(slot) = &o.wal_slot {
            let batch = wal::read(
                &mut tx,
                o,
                slot,
                &previous,
                self.decoder.as_mut().context("WAL bağlantısı gerekli")?,
            )?;
            lag_bytes = Some(batch.lag_bytes);
            deferred = batch.deferred;
            ack = batch.ack;
            (batch.head, batch.events, batch.changed)
        } else {
            let head = cursor(&mut tx, &o.server)?;
            let start = if previous.generation == 0 {
                head.position
            } else {
                let prev = previous
                    .journal
                    .as_ref()
                    .context("PostgreSQL günlük durumu gerekli")?;
                ensure!(
                    prev.identity == head.identity
                        && prev.position >= 0
                        && prev.position <= head.position,
                    "Günlük kimliği veya konumu uyuşmuyor. Yeni bir durum dosyasıyla başlangıç alın"
                );
                prev.position
            };
            let events = head.position - start;
            let mut count = 0i64;
            let mut changed = Set::new();
            let stmt = "SELECT relation_id,count(*) FROM sql_witness.events
                      WHERE seq>$1 AND seq<=$2 GROUP BY relation_id";
            for row in tx.query(stmt, &[&start, &head.position])? {
                changed.insert(row.try_get::<_, u32>(0)?);
                count += row.try_get::<_, i64>(1)?;
            }
            ensure!(
                count == events,
                "Günlükte eksik olay var. Yeni bir durum dosyasıyla başlangıç alın"
            );
            (head, events, changed)
        };
        let mut next = State {
            generation: previous.generation.checked_add(1).context("Durum sınırı")?,
            journal: Some(head),
            ..State::default()
        };
        let mut changed_tables = Set::new();
        let plans = prepare(
            &mut tx,
            manifest,
            &mut next,
            &changed,
            &mut changed_tables,
            o.publication.as_deref(),
        )?;
        changed_tables.extend(
            next.tables
                .iter()
                .filter(|(name, signature)| {
                    previous
                        .tables
                        .get(*name)
                        .is_some_and(|prev| prev != *signature)
                })
                .map(|(name, _)| name.clone()),
        );
        let mut run = Run {
            previous,
            next,
            selected: None,
            changed_tables,
            baseline: Map::new(),
            events: Some(events),
        };
        let summary = run.measure(args, &plans, |p, keys| {
            let result = pg::keyed(&mut tx, &p.node.sql, &p.node.key, args.max_rows)?;
            ensure!(!args.strict || !result.rows.is_empty(), "Boş sonuç");
            encode(result, args.show_keys, keys)
        })?;
        tx.rollback()?;
        let mut result = run.finish(args, summary)?;
        if o.live.watch {
            result.output["wal_deferred"] = serde_json::json!(deferred);
            result.output["wal_distance_bytes"] = serde_json::json!(lag_bytes);
        }
        Ok((result, ack))
    }
}

impl Cursor {
    pub(super) fn description(&self, events: i64) -> String {
        if let Some(offset) = &self.wal {
            format!(
                "WAL · {} işlem · {events} olay · LSN {}",
                offset.transactions, offset.lsn
            )
        } else {
            format!("{events} günlük olayı")
        }
    }
    pub(super) fn report(&self, out: &mut serde_json::Value) {
        if let Some(offset) = &self.wal {
            out["mode"] = serde_json::json!("postgres_wal");
            out["cursor"] = serde_json::json!(offset.lsn);
            out["transactions"] = serde_json::json!(offset.transactions);
        } else {
            out["mode"] = serde_json::json!("postgres_journal");
            out["cursor"] = serde_json::json!(self.position);
        }
    }
}
