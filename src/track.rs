//! Compare keyed SQLite results across runs or under one source intervention.
//! SQL comes exclusively from the current manifest, never from a checkpoint.
#[path = "pg_journal.rs"]
pub(crate) mod journal;
use super::{Id, Source, Table, bind, lineage, quote, table, valid};
use crate::{Args, Policy, probe, sqlite};
use anyhow::{Context, Result, ensure};
use base64::prelude::{BASE64_STANDARD_NO_PAD, Engine};
use ring::digest::{self, SHA256};
use rusqlite::{Connection, OpenFlags, params_from_iter, types::ValueRef};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::{
    collections::{BTreeMap as Map, BTreeSet as Set},
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(clap::Args)]
pub struct Options {
    /// Salt okunur SQLite dosyası
    #[arg(long)]
    db: PathBuf,
    /// Bağımlılık sırasıyla ad, SQL ve sonuç anahtarlarını içeren JSON
    #[arg(long)]
    manifest: PathBuf,
    /// İlk çalıştırmada başlangıcı kaydet, sonraki çalıştırmalarda değişimleri ölç
    #[arg(long, required_unless_present = "source")]
    state: Option<PathBuf>,
    /// Anlık kopyadan bir kaydı çıkarıp bağlı sorguları ölç. Örnek orders=[5]
    #[arg(long, conflicts_with = "state")]
    source: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    queries: Vec<Node>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Node {
    name: String,
    key: Vec<String>,
    sql: String,
}

type Cells = Map<String, Map<String, String>>;
#[derive(Serialize, Deserialize)]
struct Saved {
    revision: String,
    inputs: Set<String>,
    sources: Set<String>,
    cells: Cells,
}
#[derive(Serialize, Deserialize, Default)]
struct State {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    journal: Option<journal::Cursor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_alert: Option<Json>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_history: Option<Json>,
    generation: u64,
    tables: Map<String, String>,
    queries: Map<String, Saved>,
}

fn hash(data: &[u8]) -> String {
    BASE64_STANDARD_NO_PAD.encode(digest::digest(&SHA256, data))
}

// Include hidden row identity when addressable. Tag types and frame lengths
// so concatenation, NULL, text and binary cannot alias one another.
fn fingerprint(db: &Connection, sql: &str) -> Result<String> {
    let mut stmt = db.prepare(sql)?;
    let columns = stmt.column_count();
    let mut rows = stmt.query([])?;
    let mut h = digest::Context::new(&SHA256);
    h.update(&(columns as u64).to_le_bytes());
    while let Some(row) = rows.next()? {
        for i in 0..columns {
            let value = row.get_ref(i)?;
            match value {
                ValueRef::Null => h.update(&[0]),
                ValueRef::Integer(n) => {
                    h.update(&[1]);
                    h.update(&n.to_le_bytes());
                }
                ValueRef::Real(n) => {
                    h.update(&[2]);
                    h.update(&n.to_le_bytes());
                }
                ValueRef::Text(b) | ValueRef::Blob(b) => {
                    h.update(&[if matches!(value, ValueRef::Text(_)) {
                        3
                    } else {
                        4
                    }]);
                    h.update(&(b.len() as u64).to_le_bytes());
                    h.update(b);
                }
            }
        }
    }
    Ok(BASE64_STANDARD_NO_PAD.encode(h.finish()))
}
fn scan(db: &Connection, name: &str) -> Result<String> {
    let without: bool = db
        .query_row(
            "SELECT wr FROM pragma_table_list WHERE schema='main' AND name=? AND type='table'",
            [name],
            |r| r.get(0),
        )
        .context("İzleme için normal SQLite tablosu gerekli")?;
    let mut fields = db.prepare("SELECT lower(name) FROM pragma_table_xinfo(?)")?;
    let names = fields
        .query_map([name], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Set<_>>>()?;
    let rowid = if without {
        None
    } else {
        ["rowid", "oid", "_rowid_"]
            .into_iter()
            .find(|x| !names.contains(*x))
    };
    let extra = rowid.map(|k| format!("{k},")).unwrap_or_default();
    fingerprint(
        db,
        &format!("SELECT {extra}* FROM main.{} NOT INDEXED", quote(name)),
    )
}

struct Plan {
    node: Node,
    ancestors: Set<String>,
    inputs: Set<String>,
    sources: Set<String>,
    revision: String,
}
fn prepare(db: &mut Connection, manifest: Manifest) -> Result<Vec<Plan>> {
    ensure!(
        (1..=128).contains(&manifest.queries.len()),
        "1–128 sorgu gerekli"
    );
    let mut reserved = db
        .prepare("SELECT name FROM main.sqlite_schema WHERE type IN ('table','view')")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Set<_>>>()?;
    let schema = fingerprint(db, "SELECT * FROM main.sqlite_schema ORDER BY rowid")?;
    let mut plans = Vec::<Plan>::new();
    for node in manifest.queries {
        ensure!(
            !node.name.trim().is_empty()
                && !reserved.iter().any(|n| n.eq_ignore_ascii_case(&node.name)),
            "Sorgu adı boş veya çakışıyor"
        );
        ensure!(
            !node.key.is_empty() && node.key.iter().collect::<Set<_>>().len() == node.key.len(),
            "Benzersiz sonuç anahtarı gerekli"
        );
        let reads = sqlite::Reads::default();
        sqlite::guard_reads(db, true, Some(reads.clone()))?;
        {
            let stmt = db.prepare(&node.sql)?;
            ensure!(
                stmt.readonly() && stmt.parameter_count() == 0 && stmt.column_count() > 0,
                "Parametresiz SELECT gerekli"
            );
            let columns = stmt
                .column_names()
                .map(str::to_ascii_lowercase)
                .collect::<Set<_>>();
            ensure!(
                columns.len() == stmt.column_count()
                    && !columns.contains("")
                    && node.key.iter().all(|k| stmt.column_names().any(|c| c == k)),
                "Benzersiz sütunlar ve geçerli anahtar gerekli"
            );
        }
        let deps = reads
            .lock()
            .map_err(|_| anyhow::anyhow!("Kaynaklar okunamadı"))?;
        let mut sources = deps.columns.keys().cloned().collect::<Set<_>>();
        let mut parents = Map::new();
        // COUNT(*) can expand a view without a column read on that view.
        // Include accessors in the revision even if no output field was read.
        let mut inputs = deps.direct.clone();
        let mut ancestors = Set::new();
        let mut indirect = Set::new();
        let mut inherited = Set::new();
        for p in &plans {
            if sources.remove(&p.node.name) || deps.accessors.contains(&p.node.name) {
                ancestors.insert(p.node.name.clone());
                indirect.extend(p.ancestors.iter().cloned());
                parents.insert(&p.node.name, &p.revision);
                inherited.extend(p.sources.iter().cloned());
            }
        }
        // A physical read inside a local CTE has an accessor too. Account for
        // every table that cannot have arrived via a named upstream query.
        inputs.extend(sources.difference(&inherited).cloned());
        sources.extend(inherited);
        inputs.extend(ancestors.difference(&indirect).cloned());
        ancestors.extend(indirect);
        let revision = hash(&serde_json::to_vec(&(
            env!("CARGO_PKG_VERSION"),
            rusqlite::version(),
            &schema,
            &node,
            parents,
        ))?);
        sqlite::allow_trial(db)?;
        // execute rejects trailing statements. Definitions are local to this
        // connection, and every execution below reinstalls the SELECT guard.
        db.execute(
            &format!("CREATE TEMP VIEW {} AS\n{}", quote(&node.name), node.sql),
            [],
        )?;
        reserved.insert(node.name.clone());
        plans.push(Plan {
            node,
            ancestors,
            inputs,
            sources,
            revision,
        });
    }
    Ok(plans)
}

fn encode(result: Table, show: bool, keys: &mut Map<String, Id>) -> Result<Cells> {
    let mut cells = Cells::new();
    for (id, row) in result.rows {
        let k = hash(&serde_json::to_vec(&id)?);
        if show {
            keys.insert(k.clone(), id);
        }
        let mut fields = Map::new();
        for (column, value) in row {
            fields.insert(column, hash(&serde_json::to_vec(&value)?));
        }
        cells.insert(k, fields);
    }
    Ok(cells)
}

#[derive(Default, Serialize)]
struct Delta {
    added: usize,
    removed: usize,
    modified: usize,
    changed_cells: usize,
    columns: Map<String, usize>,
    samples: Vec<Json>,
}
impl Delta {
    fn changed(&self) -> bool {
        self.added + self.removed + self.modified > 0
    }
}
fn compare(a: &Cells, b: &Cells, keys: &Map<String, Id>, limit: usize) -> Delta {
    let mut out = Delta::default();
    for k in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
        let x = a.get(k);
        let y = b.get(k);
        if x == y {
            continue;
        }
        let kind = match (x, y) {
            (None, _) => {
                out.added += 1;
                "added"
            }
            (_, None) => {
                out.removed += 1;
                "removed"
            }
            _ => {
                out.modified += 1;
                "modified"
            }
        };
        let changed = x
            .into_iter()
            .chain(y)
            .flat_map(|r| r.keys())
            .filter(|c| x.and_then(|r| r.get(*c)) != y.and_then(|r| r.get(*c)))
            .collect::<Set<_>>();
        out.changed_cells += changed.len();
        for col in &changed {
            *out.columns.entry((*col).clone()).or_default() += 1;
        }
        if out.samples.len() < limit {
            let mut item = json!({"kind":kind,"columns":changed});
            if let Some(id) = keys.get(k) {
                item["id"] = json!(id)
            }
            out.samples.push(item)
        }
    }
    out
}

// Checkpoint replacement is serialized, and only a verified SQL Witness file
// may be replaced. Incomplete runs never advance the saved generation.
const MAGIC: &str = "SQL Witness track v1";
struct Checkpoint<'a> {
    path: &'a Path,
    _lock: fs::File,
}
fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}
impl<'a> Checkpoint<'a> {
    fn open(path: &'a Path) -> Result<(Self, State)> {
        let lock = fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(sidecar(path, ".lock"))?;
        lock.try_lock()
            .context("Durum başka bir süreç tarafından kullanılıyor")?;
        let file = Self { path, _lock: lock };
        let state = file.load()?;
        Ok((file, state))
    }
    fn load(&self) -> Result<State> {
        let path = self.path;
        let state = if path.try_exists()? {
            let raw = fs::read_to_string(path)?;
            let mut parts = raw.splitn(3, '\n');
            ensure!(parts.next() == Some(MAGIC), "Tanımsız durum dosyası");
            let checksum = parts.next().context("Durum özeti eksik")?;
            let body = parts.next().context("Durum verisi eksik")?;
            ensure!(checksum == hash(body.as_bytes()), "Durum dosyası bozuk");
            serde_json::from_str(body)?
        } else {
            State::default()
        };
        Ok(state)
    }
    fn save(&self, state: &State) -> Result<()> {
        self.write_state(state, state.generation == 1)
    }
    fn write_state(&self, state: &State, initial: bool) -> Result<()> {
        let tmp = sidecar(self.path, &format!(".{}.tmp", std::process::id()));
        let body = serde_json::to_vec(state)?;
        let mut out = fs::File::create_new(&tmp)?;
        let result = (|| -> Result<()> {
            writeln!(out, "{MAGIC}\n{}", hash(&body))?;
            out.write_all(&body)?;
            out.sync_all()?;
            drop(out);
            if initial {
                fs::hard_link(&tmp, self.path)?;
                fs::remove_file(&tmp)?;
            } else {
                fs::rename(&tmp, self.path)?;
            }
            // Persist the directory entry before acknowledging an external
            // stream. A synced file alone does not make rename durable.
            #[cfg(unix)]
            if state.journal.is_some() {
                let parent = self
                    .path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or_else(|| Path::new("."));
                fs::File::open(parent)?.sync_all()?;
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}

fn intervention(db: &Connection, spec: &str, sources: &Set<String>) -> Result<Source> {
    let (name, raw) = spec
        .split_once('=')
        .context("--source tablo=[anahtar] olmalı")?;
    ensure!(
        sources.contains(name),
        "Kaynak izlenen sorgulara bağlı değil"
    );
    let id = lineage::Selection::parse_id(raw)?;
    let keys=db.prepare("SELECT name FROM pragma_table_xinfo(?1) WHERE pk>0 AND EXISTS(SELECT 1 FROM pragma_table_list WHERE schema='main' AND name=?1 AND type='table') AND NOT EXISTS(SELECT 1 FROM main.sqlite_schema WHERE type='trigger' AND tbl_name=?1) ORDER BY pk")?
        .query_map([name],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    ensure!(
        !keys.is_empty() && keys.len() == id.len(),
        "Tetikleyicisiz tablo ve tam birincil anahtar gerekli"
    );
    let fields = keys.iter().map(|k| quote(k)).collect::<Vec<_>>();
    let predicate = fields
        .iter()
        .map(|k| format!("{k} IS ?"))
        .collect::<Vec<_>>()
        .join(" AND ");
    let mut stmt = db.prepare(&format!(
        "SELECT {} FROM main.{} WHERE {predicate}",
        fields.join(","),
        quote(name)
    ))?;
    let mut cur = stmt.query(params_from_iter(id.iter().map(bind)))?;
    let r = cur.next()?.context("Kaynak bulunamadı")?;
    for (i, k) in keys.iter().enumerate() {
        ensure!(
            sqlite::key(r.get_ref(i)?, k, 1)? == id[i],
            "Kaynak anahtarı uyuşmuyor"
        );
    }
    ensure!(cur.next()?.is_none(), "Belirsiz kaynak anahtarı");
    Ok(Source {
        name: name.to_owned(),
        keys,
        id,
        column: None,
        values: vec![],
    })
}

#[derive(Serialize)]
struct Impact<'a> {
    name: &'a str,
    inputs: &'a Set<String>,
    sources: &'a Set<String>,
    status: &'static str,
    delta: Delta,
}
fn evaluate(
    db: &mut Connection,
    plan: &Plan,
    args: &Args,
    keys: &mut Map<String, Id>,
) -> Result<Cells> {
    sqlite::guard(db, true)?;
    let result = table(db, &plan.node.sql, &plan.node.key, args.max_rows, &[])?;
    ensure!(!args.strict || !result.rows.is_empty(), "Boş sonuç");
    sqlite::allow_trial(db)?;
    encode(result, args.show_keys, keys)
}
fn validate(args: &Args) -> Result<()> {
    ensure!(
        !args.ordered
            && args.probe.is_none()
            && args.radius.is_none()
            && args.trial_limit.is_none()
            && !args.plan
            && args.probe_rows == 32
            && !matches!(args.fail_on, Policy::Summary),
        "track için geçersiz seçenek"
    );
    ensure!(
        !args.counts_only || (!args.show_keys && args.html.is_none()),
        "--counts-only ile ayrıntı kullanılamaz"
    );
    Ok(())
}
pub fn run(args: &Args, o: &Options) -> Result<ExitCode> {
    validate(args)?;
    let manifest: Manifest = serde_json::from_slice(&fs::read(&o.manifest)?)?;
    let (checkpoint, previous) = if let Some(path) = &o.state {
        let (file, state) = Checkpoint::open(path)?;
        (Some(file), state)
    } else {
        (None, State::default())
    };
    ensure!(
        previous.journal.is_none(),
        "PostgreSQL durum dosyası SQLite ile kullanılamaz"
    );
    let conn = Connection::open_with_flags(&o.db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut db = if o.source.is_some() {
        probe::snapshot(conn)?
    } else {
        conn
    };
    sqlite::start(&mut db)?;
    db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN;")?;
    let plans = prepare(&mut db, manifest)?;
    let sources = plans
        .iter()
        .flat_map(|p| p.sources.iter().cloned())
        .collect::<Set<_>>();
    let mut next = State {
        generation: previous.generation.checked_add(1).context("Durum sınırı")?,
        ..State::default()
    };
    let mut changed_tables = Set::new();
    let mut selected = None;
    let mut baseline = Map::new();
    if let Some(spec) = &o.source {
        let row = intervention(&db, spec, &sources)?;
        ensure!(valid(&db)?, "Başlangıçta yabancı anahtar ihlali");
        for p in plans.iter().filter(|p| p.sources.contains(&row.name)) {
            let mut keys = Map::new();
            baseline.insert(
                p.node.name.clone(),
                (evaluate(&mut db, p, args, &mut keys)?, keys),
            );
        }
        ensure!(
            row.apply(&db, 0)? && valid(&db)?,
            "Kayıt çıkarma kısıt ihlali oluşturdu"
        );
        selected = Some(row.describe(args.show_keys));
        changed_tables.insert(row.name);
    } else {
        for name in sources {
            let sig = scan(&db, &name)?;
            if previous.tables.get(&name).is_some_and(|v| v != &sig) {
                changed_tables.insert(name.clone());
            }
            next.tables.insert(name, sig);
        }
    }
    let mut run = Run {
        previous,
        next,
        selected,
        baseline,
        changed_tables,
        events: None,
    };
    let summary = run.measure(args, &plans, |p, keys| evaluate(&mut db, p, args, keys))?;
    db.execute_batch("ROLLBACK;")?;
    let measurement = run.finish(args, summary)?;
    if let Some(file) = checkpoint {
        file.save(&measurement.next)?;
    }
    measurement.print()
}
struct Measurement {
    next: State,
    output: Json,
    code: ExitCode,
}
impl Measurement {
    fn print(self) -> Result<ExitCode> {
        writeln!(std::io::stdout().lock(), "{}", self.output)?;
        Ok(self.code)
    }
}
struct Run {
    previous: State,
    next: State,
    selected: Option<Json>,
    changed_tables: Set<String>,
    baseline: Map<String, (Cells, Map<String, Id>)>,
    events: Option<i64>,
}
struct Summary<'a> {
    reports: Vec<Impact<'a>>,
    reused: usize,
    executed: usize,
    topology: bool,
}
impl Run {
    fn measure<'a>(
        &mut self,
        args: &Args,
        plans: &'a [Plan],
        mut eval: impl FnMut(&Plan, &mut Map<String, Id>) -> Result<Cells>,
    ) -> Result<Summary<'a>> {
        let mut reports = Vec::new();
        let mut reused = 0;
        let mut executed = 0;
        let mut topology = false;
        for p in plans {
            let name = &p.node.name;
            let mut delta = Delta::default();
            let status;
            if self.selected.is_some() {
                if let Some((before, mut keys)) = self.baseline.remove(name) {
                    let after = eval(p, &mut keys)?;
                    delta = compare(&before, &after, &keys, args.limit);
                    status = if delta.changed() {
                        "affected"
                    } else {
                        "unchanged"
                    };
                    executed += 1;
                } else {
                    status = "unrelated"
                }
            } else {
                let old = self.previous.queries.remove(name);
                let same = old.as_ref().is_some_and(|s| {
                    s.revision == p.revision && s.sources == p.sources && s.inputs == p.inputs
                });
                let stable_inputs = p.sources.iter().all(|k| {
                    !self.changed_tables.contains(k)
                        && self.previous.tables.get(k) == self.next.tables.get(k)
                });
                let cells = if same && stable_inputs {
                    status = "reused";
                    reused += 1;
                    let cached = old.unwrap().cells;
                    ensure!(cached.len() <= args.max_rows, "Satır sınırı aşıldı");
                    ensure!(!args.strict || !cached.is_empty(), "Boş sonuç");
                    cached
                } else {
                    let mut keys = Map::new();
                    let current = eval(p, &mut keys)?;
                    executed += 1;
                    if let Some(saved) = old {
                        delta = compare(&saved.cells, &current, &keys, args.limit);
                        status = if !same {
                            "redefined"
                        } else if delta.changed() {
                            "affected"
                        } else {
                            "unchanged"
                        };
                    } else {
                        status = "baseline";
                    }
                    topology |= !same && self.previous.generation > 0;
                    current
                };
                self.next.queries.insert(
                    name.clone(),
                    Saved {
                        revision: p.revision.clone(),
                        sources: p.sources.clone(),
                        inputs: p.inputs.clone(),
                        cells,
                    },
                );
            }
            reports.push(Impact {
                name,
                inputs: &p.inputs,
                sources: &p.sources,
                status,
                delta,
            });
        }
        Ok(Summary {
            reports,
            reused,
            executed,
            topology,
        })
    }
    fn finish(self, args: &Args, summary: Summary<'_>) -> Result<Measurement> {
        let Self {
            previous,
            next,
            selected,
            changed_tables,
            events,
            ..
        } = self;
        let Summary {
            reports,
            reused,
            executed,
            topology,
        } = summary;
        let removed = previous.queries.keys().collect::<Vec<_>>();
        let affected = reports.iter().filter(|r| r.delta.changed()).count();
        let changed_cells = reports.iter().map(|r| r.delta.changed_cells).sum::<usize>();
        let lineage_changed = topology
            || !removed.is_empty()
            || (selected.is_none() && !changed_tables.is_empty())
            || affected > 0;
        let mut output = json!({"schema_version":1,"mode":if selected.is_some(){"source_impact"}else{"incremental"},
        "executed":executed,"reused":reused,"affected":affected,"changed_cells":changed_cells,
        "removed_queries":removed.len(),"lineage_changed":lineage_changed});
        if let Some(n) = events {
            output["events"] = json!(n);
            next.journal
                .as_ref()
                .context("Günlük konumu eksik")?
                .report(&mut output);
        }
        if selected.is_none() {
            output["generation"] = json!(next.generation);
        }
        if !args.counts_only {
            output["queries"] = json!(reports);
            output["removed"] = json!(removed);
            output["changed_tables"] = json!(changed_tables);
            if let Some(ref source) = selected {
                output["source"] = source.clone();
            }
        }
        if let Some(path) = &args.html {
            render(
                path,
                &reports,
                affected,
                changed_cells,
                selected.as_ref(),
                &removed,
                events.zip(next.journal.as_ref()),
            )?;
        }
        let fail = match args.fail_on {
            Policy::Never => false,
            Policy::Lineage => lineage_changed,
            Policy::Any => affected > 0 || topology || !removed.is_empty(),
            Policy::Summary => unreachable!(),
        };
        Ok(Measurement {
            next,
            output,
            code: ExitCode::from(u8::from(fail)),
        })
    }
}
fn render(
    path: &Path,
    reports: &[Impact<'_>],
    affected: usize,
    cells: usize,
    selected: Option<&Json>,
    removed: &[&String],
    events: Option<(i64, &journal::Cursor)>,
) -> Result<()> {
    use crate::html::{escape, footer, header};
    use std::fmt::Write as _;
    let mut h = header();
    let source = selected.is_some();
    let title = if source {
        "Tek kaydın etkisi"
    } else {
        "Artımlı veri kökeni"
    };
    let note = if source {
        "Seçili kayıt yalnızca anlık kopyadan çıkarıldı."
    } else {
        "İki ölçüm arasındaki farklar tek başına nedensellik göstermez."
    };
    write!(
        h,
        r#"<header><h1>{title}</h1></header><div class="grid metrics"><div>Sorgu<strong>{}</strong></div><div>Sonucu değişen<strong>{affected}</strong></div><div>Değişen hücre<strong>{cells}</strong></div></div>
    <section class="panel" id="lineage"><h2>Sorgular arası etki</h2><p>{note}</p>"#,
        reports.len()
    )?;
    if let Some((n, cursor)) = events {
        write!(h, "<p>PostgreSQL · {}</p>", escape(&cursor.description(n)))?;
    }
    if let Some(row) = selected {
        write!(
            h,
            "<p>Kaynak · <code>{} {}</code></p>",
            escape(row["table"].as_str().unwrap_or_default()),
            escape(&row.get("id").map(Json::to_string).unwrap_or_default())
        )?;
    }
    for name in removed {
        write!(h, "<p>İzlemeden çıkarıldı · {}</p>", escape(name))?;
    }
    h.push_str(include_str!("track.html"));
    for (i, r) in reports.iter().enumerate() {
        let d = &r.delta;
        let label = match r.status {
            "baseline" => "İlk ölçüm",
            "reused" => "Önceki sonuç",
            "redefined" => "Tanım değişti",
            "affected" => "Sonuç değişti",
            "unrelated" => "Bağımsız",
            _ => "Sonuç aynı",
        };
        write!(
            h,
            r#"<details id="query-{i}" data-impact="{}" data-name="{}" style="overflow-wrap:anywhere" {}><summary>{} · {label} · {} hücre</summary><p>Girdiler · "#,
            d.changed(),
            escape(r.name),
            if d.changed() { "open" } else { "" },
            escape(r.name),
            d.changed_cells
        )?;
        for input in r.inputs {
            let name = escape(input);
            if let Some(index) = reports.iter().position(|q| q.name == input) {
                write!(h, r##"<a href="#query-{index}">{name}</a> "##)?;
            } else {
                write!(h, "<b>{name}</b> ")?;
            }
        }
        write!(
            h,
            "</p><p>Satırlar · {} eklenen · {} silinen · {} değişen</p>",
            d.added, d.removed, d.modified
        )?;
        for (column, count) in &d.columns {
            write!(h, "<p>{} · {count} hücre</p>", escape(column))?;
        }
        for sample in &d.samples {
            if let Some(id) = sample.get("id") {
                write!(
                    h,
                    "<p><code>{}</code> → {}</p>",
                    escape(&id.to_string()),
                    escape(&sample["columns"].to_string())
                )?;
            }
        }
        h.push_str("</details>");
    }
    h.push_str(&footer(if events.is_some() {
        "PostgreSQL"
    } else {
        "SQLite"
    }));
    let mut out = fs::File::create_new(path)?;
    out.write_all(h.as_bytes())?;
    out.sync_all()?;
    Ok(())
}
