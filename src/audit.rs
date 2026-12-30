//! Keyed result comparison, deletion sensitivity and finite SQLite instance search.
#[path = "lineage.rs"]
pub(crate) mod lineage;
#[path = "parallel.rs"]
pub(crate) mod parallel;
#[path = "track.rs"]
pub(crate) mod track;
#[path = "wide.rs"]
mod wide;
use crate::{Args, Policy, engine::Key, probe, sqlite};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{
    Connection, ErrorCode, OpenFlags, params_from_iter,
    types::{Value, ValueRef},
};
use serde::Serialize;
use serde_json::{Value as Json, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::PathBuf,
    process::ExitCode,
};

#[derive(clap::Args)]
pub struct Options {
    #[command(flatten)]
    pub selection: lineage::Selection,
    /// Veri kökeni için birlikte çıkarılacak en çok kayıt sayısı (1–3, varsayılan 2)
    #[arg(long,requires="lineage",value_parser=clap::value_parser!(u32).range(1..=3))]
    depth: Option<u32>,
    /// Gömülü sipariş ve etiket örneğini kullan
    #[arg(long,conflicts_with_all=["db","before","after"])]
    demo: bool,
    #[arg(long, required_unless_present = "demo")]
    db: Option<PathBuf>,
    #[arg(long, required_unless_present = "demo")]
    before: Option<PathBuf>,
    #[arg(long, required_unless_present = "demo")]
    after: Option<PathBuf>,
    /// Virgülle ayrılmış benzersiz sonuç anahtarı
    #[arg(long, value_delimiter = ',', required_unless_present = "demo")]
    key: Vec<String>,
    /// Kaynak kayıt bütçesi. --focus eşleşmelerine öncelik verir. 0 deneyleri kapatır
    #[arg(long,default_value_t=8,value_parser=clap::value_parser!(u32).range(0..=16))]
    trace_rows: u32,
    /// SQLite işlem süresi sınırı, saniye (1–1800)
    #[arg(long, default_value_t=60, value_parser=clap::value_parser!(u64).range(1..=1800))]
    timeout_seconds: u64,
    /// İncelenecek veri düzenlerinin üst sınırı
    #[arg(long,default_value_t=256,value_parser=clap::value_parser!(u32).range(1..=4096))]
    worlds: u32,
    /// Silme ve korumaya ek olarak denenecek tamsayılar. Örnek orders.amount=499,507
    #[arg(long)]
    vary: Option<String>,
}

type Id = Vec<Key>;
type Record = BTreeMap<String, Json>;
#[derive(PartialEq)]
pub(crate) struct Table {
    pub(crate) columns: BTreeSet<String>,
    pub(crate) rows: BTreeMap<Id, Record>,
}
type Pair = [Table; 2];

fn table(db: &Connection, sql: &str, key: &[String], max: usize, params: &[Key]) -> Result<Table> {
    let mut stmt = db.prepare(sql)?;
    ensure!(
        stmt.readonly() && stmt.parameter_count() == params.len(),
        "Parametresiz SELECT gerekli"
    );
    let names = stmt.column_names().map(str::to_owned).collect::<Vec<_>>();
    let columns = names.iter().cloned().collect::<BTreeSet<_>>();
    ensure!(
        columns.len() == names.len() && !columns.contains(""),
        "Her sütun için benzersiz ad gerekli"
    );
    let keys = key
        .iter()
        .map(|s| {
            names
                .iter()
                .position(|n| n == s)
                .context("Sonuçta anahtar sütunu eksik")
        })
        .collect::<Result<Vec<_>>>()?;
    let mut rows = BTreeMap::new();
    let mut cur = stmt.query(params_from_iter(params.iter().map(bind)))?;
    while let Some(r) = cur.next()? {
        ensure!(rows.len() < max, "Satır sınırı aşıldı");
        let id = keys
            .iter()
            .map(|&i| sqlite::key(r.get_ref(i)?, &names[i], rows.len() + 1))
            .collect::<Result<Id>>()?;
        ensure!(
            params.is_empty() || params == id.as_slice(),
            "Odak anahtarı türü veya karşılaştırması belirsiz"
        );
        let mut row = Record::new();
        for (i, name) in names.iter().enumerate() {
            if keys.contains(&i) {
                continue;
            }
            let val = match r.get_ref(i)? {
                ValueRef::Null => Json::Null,
                ValueRef::Integer(n) => json!(n),
                ValueRef::Text(t) => json!(std::str::from_utf8(t)?),
                ValueRef::Real(n) if n.is_finite() => json!(n),
                _ => bail!("BLOB veya sonlu olmayan değer desteklenmiyor"),
            };
            row.insert(name.clone(), val);
        }
        ensure!(
            rows.insert(id, row).is_none(),
            "Sonuç anahtarı benzersiz olmalı. Çokluk için check kullanın"
        );
    }
    Ok(Table { columns, rows })
}
struct Query {
    sql: [String; 2],
    scoped: Option<([String; 2], Id)>,
    key: Vec<String>,
    max: usize,
}
impl Query {
    fn read(&self, db: &Connection) -> Result<Pair> {
        let (sql, params) = self
            .scoped
            .as_ref()
            .map_or((&self.sql, &[][..]), |(q, id)| (q, id.as_slice()));
        Ok([
            table(db, &sql[0], &self.key, self.max, params).context("Önceki sorgu")?,
            table(db, &sql[1], &self.key, self.max, params).context("Yeni sorgu")?,
        ])
    }
}
#[derive(Default, Serialize)]
struct Diff {
    added: usize,
    removed: usize,
    modified: usize,
    unchanged: usize,
    columns_added: Vec<String>,
    columns_removed: Vec<String>,
    cells: BTreeMap<String, usize>,
    examples: Vec<Json>,
}
impl Diff {
    fn changed(&self) -> bool {
        self.added + self.removed + self.modified > 0
            || !self.columns_added.is_empty()
            || !self.columns_removed.is_empty()
    }
}
fn diff(a: &Table, b: &Table, args: &Args) -> Diff {
    let mut d = Diff {
        columns_added: b.columns.difference(&a.columns).cloned().collect(),
        columns_removed: a.columns.difference(&b.columns).cloned().collect(),
        ..Diff::default()
    };
    for id in a
        .rows
        .keys()
        .chain(b.rows.keys().filter(|k| !a.rows.contains_key(*k)))
    {
        let (old, new) = (a.rows.get(id), b.rows.get(id));
        let mut edits = BTreeMap::new();
        let sample = args.show_keys && d.examples.len() < args.limit;
        let kind = match (old, new) {
            (None, Some(_)) => {
                d.added += 1;
                "added"
            }
            (Some(_), None) => {
                d.removed += 1;
                "removed"
            }
            (Some(l), Some(r)) => {
                for (name, x) in l {
                    if let Some(y) = r.get(name)
                        && x != y
                    {
                        *d.cells.entry(name.clone()).or_default() += 1;
                        if sample {
                            edits.insert(name, json!({"before":x,"after":y}));
                        }
                    }
                }
                if l.iter().all(|(n, x)| r.get(n).is_none_or(|y| x == y)) {
                    d.unchanged += 1;
                    continue;
                }
                d.modified += 1;
                "modified"
            }
            _ => unreachable!(),
        };
        if sample {
            d.examples.push(if kind == "modified" {
                json!({"kind":kind,"key":id,"cells":edits})
            } else {
                json!({"kind":kind,"key":id,"row":old.or(new)})
            });
        }
    }
    d
}

pub(crate) fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}
fn bind(k: &Key) -> Value {
    match k {
        Key::Integer(n) => Value::Integer(*n),
        Key::Text(s) => Value::Text(s.clone()),
    }
}
#[derive(Clone)]
pub(crate) struct Source {
    pub(crate) name: String,
    pub(crate) keys: Vec<String>,
    pub(crate) id: Id,
    pub(crate) column: Option<String>,
    pub(crate) values: Vec<i64>,
}
impl Source {
    fn describe(&self, show: bool) -> Json {
        if show {
            json!({"table":self.name,"columns":self.keys,"id":self.id})
        } else {
            json!({"table":self.name})
        }
    }
    fn apply(&self, db: &Connection, choice: usize) -> Result<bool> {
        if choice == 1 {
            return Ok(true);
        }
        let predicates = self
            .keys
            .iter()
            .map(|k| format!("{} IS ?", quote(k)))
            .collect::<Vec<_>>()
            .join(" AND ");
        let mut params = Vec::new();
        let t = quote(&self.name);
        let sql = if choice == 0 {
            format!("DELETE FROM main.{t} WHERE {predicates}")
        } else {
            params.push(Value::Integer(self.values[choice - 2]));
            format!(
                "UPDATE OR ABORT main.{t} SET {}=? WHERE {predicates}",
                quote(self.column.as_ref().unwrap())
            )
        };
        params.extend(self.id.iter().map(bind));
        let prev = db.total_changes();
        match db.prepare_cached(&sql)?.execute(params_from_iter(params)) {
            Err(e) if e.sqlite_error_code() == Some(ErrorCode::ConstraintViolation) => Ok(false),
            n => {
                ensure!(
                    n? == 1 && db.total_changes() - prev == 1,
                    "Beklenmeyen kaynak değişikliği"
                );
                Ok(true)
            }
        }
    }
}

fn sources(
    db: &mut Connection,
    reads: &BTreeSet<String>,
    o: &Options,
    q: &Query,
    graph: Option<&mut lineage::Lineage>,
) -> Result<(Vec<Source>, bool, usize)> {
    let limit = o.selection.pool(o.trace_rows)?;
    let explicit = o.selection.source_id()?;
    let mut sets = Vec::new();
    let mut vary = None;
    if let Some(v) = &o.vary {
        let (field, values) = v.split_once('=').context("--vary tablo.sütun=1,2 olmalı")?;
        let (t, c) = field
            .split_once('.')
            .context("--vary tablo.sütun=1,2 olmalı")?;
        let values = values
            .split(',')
            .map(str::parse::<i64>)
            .collect::<Result<BTreeSet<_>, _>>()?;
        ensure!(
            (1..=8).contains(&values.len()),
            "En çok 8 alternatif tamsayı desteklenir"
        );
        vary = Some((t, c, values));
    }
    for name in reads {
        let kind: String = db.query_row(
            "SELECT type FROM pragma_table_list WHERE schema='main' AND name=?1",
            [name],
            |r| r.get(0),
        )?;
        if kind == "view" {
            continue;
        }
        ensure!(
            kind == "table" && !name.to_ascii_lowercase().starts_with("sqlite_"),
            "Yalnız normal kaynak tablolar desteklenir"
        );
        let triggers: i64 = db.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type='trigger' AND tbl_name=?1",
            [name],
            |r| r.get(0),
        )?;
        ensure!(triggers == 0, "İzleme için tetikleyicisiz tablo gerekli");
        let mut stmt =
            db.prepare("SELECT name,pk,hidden FROM pragma_table_xinfo(?1) ORDER BY pk,cid")?;
        let cols = stmt
            .query_map([name], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut keys = cols
            .iter()
            .filter(|c| c.1 > 0)
            .map(|c| c.0.clone())
            .collect::<Vec<_>>();
        if keys.is_empty() {
            let k = ["rowid", "_rowid_", "oid"]
                .into_iter()
                .find(|s| !cols.iter().any(|c| c.0.eq_ignore_ascii_case(s)))
                .context("Görünür rowid gerekli")?;
            keys.push(k.to_owned());
        }
        let mut fields = keys.iter().map(|k| quote(k)).collect::<Vec<_>>().join(",");
        let order = fields.clone();
        let v = vary.as_ref().filter(|v| v.0 == name);
        if let Some((_, column, _)) = v {
            ensure!(
                cols.iter().any(|c| c.0 == *column && c.1 == 0 && c.2 == 0),
                "Değişken sütun mevcut, yazılabilir ve anahtardan ayrı olmalı"
            );
            fields.push_str(&format!(",{}", quote(column)));
        }
        let (suffix, params) = if let Some((table, id)) = &explicit {
            if !table.eq_ignore_ascii_case(name) {
                continue;
            }
            ensure!(
                keys.len() == id.len(),
                "Kaynak anahtarının alan sayısı uyuşmuyor"
            );
            let cond = keys
                .iter()
                .map(|k| format!("{} IS ?", quote(k)))
                .collect::<Vec<_>>()
                .join(" AND ");
            (
                format!("WHERE {cond} LIMIT 2"),
                id.iter().map(bind).collect::<Vec<_>>(),
            )
        } else {
            (
                format!("ORDER BY {order} LIMIT ?1"),
                vec![Value::Integer((limit + 1) as i64)],
            )
        };
        let mut stmt = db.prepare(&format!(
            "SELECT {fields} FROM main.{} {suffix}",
            quote(name)
        ))?;
        let mut rows = stmt.query(params_from_iter(params))?;
        let mut group = Vec::new();
        while let Some(row) = rows.next()? {
            let id = (0..keys.len())
                .map(|i| sqlite::key(row.get_ref(i)?, &keys[i], group.len() + 1))
                .collect::<Result<Id>>()?;
            let mut values = Vec::new();
            if let Some((_, _, alternatives)) = v {
                let old = row
                    .get::<_, i64>(keys.len())
                    .context("--vary yalnız tamsayı değerlerde kullanılabilir")?;
                values.extend(alternatives.iter().filter(|&&n| n != old).copied());
            }
            group.push(Source {
                name: name.clone(),
                keys: keys.clone(),
                id,
                column: v.map(|v| v.1.to_string()),
                values,
            });
        }
        sets.push(group);
    }
    if let Some((_, id)) = explicit {
        let selected = sets.into_iter().flatten().collect::<Vec<_>>();
        ensure!(
            selected.len() == 1 && selected[0].id == id,
            "Kaynak anahtarı bulunamadı veya belirsiz"
        );
        ensure!(
            o.vary.is_none() || selected[0].column.is_some(),
            "Değişken tablo seçilen kaynakla uyuşmuyor"
        );
        return Ok((selected, true, 0));
    }
    let templates = sets
        .iter()
        .filter_map(|s| s.first().cloned())
        .collect::<Vec<_>>();
    let (mut all, sampled) = crate::focus::select(sets, limit);
    let mut prioritized = 0;
    if let Some(g) = graph
        && let Some(id) = g.target(&o.selection)
    {
        let id = id.clone();
        let mut groups = Vec::new();
        sqlite::guard(db, true)?;
        for (side, sql) in q.sql.iter().enumerate() {
            let Some(shape) = crate::focus::Shape::parse(sql, &q.key, &id, false) else {
                continue;
            };
            let start = groups.len();
            for input in g.inputs(&shape, side, &o.selection) {
                let Some(template) = templates
                    .iter()
                    .find(|r| r.name.eq_ignore_ascii_case(&input.table))
                else {
                    continue;
                };
                let mut fields = template.keys.clone();
                if let Some(col) = &template.column {
                    fields.push(col.clone());
                }
                let candidate_sql =
                    shape.candidates(input, &fields, limit + 1, &o.selection.targets());
                let Ok(mut stmt) = db.prepare(&candidate_sql) else {
                    continue;
                };
                let mut cur = stmt.query(params_from_iter(id.iter().map(bind)))?;
                let mut group = vec![];
                while let Some(row) = cur.next()? {
                    let id = template
                        .keys
                        .iter()
                        .enumerate()
                        .map(|(i, k)| sqlite::key(row.get_ref(i)?, k, group.len() + 1))
                        .collect::<Result<Id>>()?;
                    let mut values = vec![];
                    if let Some((_, _, alts)) = vary.as_ref().filter(|_| template.column.is_some())
                    {
                        let old = row.get::<_, i64>(template.keys.len())?;
                        values.extend(alts.iter().filter(|&&n| n != old).copied());
                    }
                    group.push(Source {
                        name: template.name.clone(),
                        keys: template.keys.clone(),
                        id,
                        column: template.column.clone(),
                        values,
                    });
                }
                groups.push(group);
            }
            g.discovery[side] = Some(lineage::Discovery::new(&shape, &groups[start..]));
        }
        sqlite::allow_trial(db)?;
        let (mut first, overflow) = crate::focus::select(groups, limit);
        g.candidate_truncated = overflow;
        prioritized = first.len();
        for r in all {
            if first.len() == limit {
                break;
            }
            if !first.iter().any(|s| s.name == r.name && s.id == r.id) {
                first.push(r);
            }
        }
        all = first;
    }
    ensure!(
        vary.is_none() || all.iter().any(|s| s.column.is_some()),
        "Değişken tablo seçilen kaynaklarda bulunamadı"
    );
    Ok((all, sampled, prioritized))
}
fn valid(db: &Connection) -> Result<bool> {
    Ok(db.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
        [],
        |r| r.get(0),
    )?)
}

// Screen large single-key groups in bounded statements. Mixed tables and
// composite keys retain the exact per-row path. Only bind data, never SQL.
fn exclude_group(db: &Connection, mut rows: &[&Source]) -> Result<bool> {
    while let Some(first) = rows.first() {
        let count = if first.keys.len() == 1 {
            rows.iter()
                .take(256)
                .take_while(|r| r.name == first.name && r.keys == first.keys)
                .count()
        } else {
            1
        };
        if count == 1 {
            if !first.apply(db, 0)? {
                return Ok(false);
            }
        } else {
            let sql = format!(
                "DELETE FROM main.{} WHERE {} IN ({})",
                quote(&first.name),
                quote(&first.keys[0]),
                vec!["?"; count].join(",")
            );
            let before = db.total_changes();
            let params = params_from_iter(rows[..count].iter().map(|r| bind(&r.id[0])));
            match db.prepare_cached(&sql)?.execute(params) {
                Err(e) if e.sqlite_error_code() == Some(ErrorCode::ConstraintViolation) => {
                    return Ok(false);
                }
                n => ensure!(
                    n? == count && db.total_changes() - before == count as u64,
                    "Beklenmeyen toplu kaynak değişikliği"
                ),
            }
        }
        rows = &rows[count..];
    }
    Ok(true)
}

// Foreign keys are checked on the final state. No cascades or trigger side effects
// are allowed to silently expand a one-row intervention.
fn trial(
    db: &mut Connection,
    q: &Query,
    rows: &[Source],
    choices: &[usize],
    trace: bool,
) -> Result<Option<(bool, Pair)>> {
    db.execute_batch("BEGIN;")?;
    for (&choice, s) in choices.iter().zip(rows) {
        if choice == 0 && !s.apply(db, choice)? {
            db.execute_batch("ROLLBACK;")?;
            return Ok(None);
        }
    }
    for (&choice, s) in choices.iter().zip(rows) {
        if choice > 1 && !s.apply(db, choice)? {
            db.execute_batch("ROLLBACK;")?;
            return Ok(None);
        }
    }
    let ok = valid(db)?;
    if !ok && !trace {
        db.execute_batch("ROLLBACK;")?;
        return Ok(None);
    }
    sqlite::guard(db, true)?;
    let result = q.read(db)?;
    sqlite::allow_trial(db)?;
    db.execute_batch("ROLLBACK;")?;
    Ok(Some((ok, result)))
}

#[derive(Serialize)]
struct Impact {
    source: Json,
    constraints_valid: bool,
    before: Diff,
    after: Diff,
}
#[derive(Serialize, Default)]
struct Search {
    status: &'static str,
    space: u64,
    tested: u64,
    rejected: u64,
    budget: u32,
    selected: usize,
    sampled: bool,
    witness: Option<Json>,
}

fn search(
    db: &mut Connection,
    q: &Query,
    rows: &[Source],
    baseline: &Pair,
    args: &Args,
    mut s: Search,
) -> Result<Search> {
    if baseline[0] != baseline[1] {
        s.status = "already_different";
        return Ok(s);
    }
    if rows.is_empty() {
        s.status = "no_sources";
        return Ok(s);
    }
    // Enumerate by increasing number of retained source records.
    for size in 0..=rows.len() {
        for mask in 0..(1usize << rows.len()) {
            if mask.count_ones() as usize != size {
                continue;
            }
            let mut choices = (0..rows.len()).map(|i| (mask >> i) & 1).collect::<Vec<_>>();
            loop {
                if s.tested + s.rejected >= u64::from(s.budget) {
                    s.status = "budget_exhausted";
                    return Ok(s);
                }
                if let Some((_, pair)) = trial(db, q, rows, &choices, false)? {
                    s.tested += 1;
                    if pair[0] != pair[1] {
                        sqlite::guard(db, true)?;
                        ensure!(q.read(db)? == *baseline, "Başlangıç geri yüklenemedi");
                        sqlite::allow_trial(db)?;
                        let again =
                            trial(db, q, rows, &choices, false)?.context("Tanık geçersiz")?;
                        ensure!(again.1 == pair, "Karşı örnek tekrarlanamadı");
                        let changes = choices
                            .iter()
                            .zip(rows)
                            .filter(|(c, _)| **c != 1)
                            .map(|(&c, r)| {
                                let mut edit = r.describe(args.show_keys);
                                if c == 0 {
                                    edit["action"] = json!("delete")
                                } else {
                                    edit["action"] = json!("set");
                                    edit["column"] = json!(r.column);
                                    if args.show_keys {
                                        edit["value"] = json!(r.values[c - 2]);
                                    }
                                }
                                edit
                            })
                            .collect::<Vec<_>>();
                        s.status = "verified";
                        s.witness = Some(
                            json!({"retained":size,"changes":changes,"difference":diff(&pair[0],&pair[1],args)}),
                        );
                        return Ok(s);
                    }
                } else {
                    s.rejected += 1
                }
                let mut next = false;
                for (i, c) in choices.iter_mut().enumerate() {
                    if *c == 0 {
                        continue;
                    }
                    if *c <= rows[i].values.len() {
                        *c += 1;
                        next = true;
                        break;
                    }
                    *c = 1;
                }
                if !next {
                    break;
                }
            }
        }
    }
    ensure!(s.tested + s.rejected == s.space, "Arama sayıları uyuşmuyor");
    s.status = "matched_in_domain";
    Ok(s)
}

#[derive(Serialize)]
struct Report {
    schema_version: u8,
    mode: &'static str,
    keys: Vec<String>,
    tables: BTreeSet<String>,
    difference: Diff,
    impact: Vec<Impact>,
    search: Search,
    #[serde(skip_serializing_if = "Option::is_none")]
    lineage: Option<lineage::Lineage>,
}
fn analyze(args: &Args, o: &Options) -> Result<Report> {
    ensure!(
        args.probe.is_none()
            && args.radius.is_none()
            && args.trial_limit.is_none()
            && !args.ordered
            && !args.plan
            && args.probe_rows == 32,
        "audit için --vary, --worlds ve --trace-rows kullanın"
    );
    ensure!(
        !args.counts_only || (!args.show_keys && args.html.is_none()),
        "--counts-only ile ayrıntı kullanılamaz"
    );
    ensure!(
        !matches!(args.fail_on, Policy::Summary),
        "audit ile --fail-on any veya never kullanın"
    );
    ensure!(
        o.trace_rows > 0 || o.vary.is_none(),
        "--vary için kaynak kaydı gerekli"
    );
    ensure!(
        !o.selection.all_effects || o.trace_rows > 0,
        "--all-effects için pozitif --trace-rows gerekli"
    );
    ensure!(
        !o.selection.explain || o.trace_rows > 0,
        "--explain için pozitif --trace-rows gerekli"
    );
    let (conn, sql) = if o.demo {
        let c = Connection::open_in_memory()?;
        c.execute_batch(include_str!("../examples/orders.sql"))?;
        (
            c,
            [
                include_str!("../examples/audit-before.sql").into(),
                include_str!("../examples/audit-after.sql").into(),
            ],
        )
    } else {
        (
            Connection::open_with_flags(
                o.db.as_ref().context("--db gerekli")?,
                OpenFlags::SQLITE_OPEN_READ_ONLY,
            )?,
            [
                fs::read_to_string(o.before.as_ref().context("--before gerekli")?)?,
                fs::read_to_string(o.after.as_ref().context("--after gerekli")?)?,
            ],
        )
    };
    let key = if o.demo && o.key.is_empty() {
        vec!["region".to_string()]
    } else {
        o.key.clone()
    };
    ensure!(
        !key.is_empty() && key.iter().collect::<BTreeSet<_>>().len() == key.len(),
        "Benzersiz sonuç anahtarı gerekli"
    );
    let mut q = Query {
        scoped: None,
        sql,
        key,
        max: args.max_rows,
    };
    let mut db = if o.trace_rows == 0 {
        conn
    } else {
        probe::snapshot(conn)?
    };
    sqlite::start_with_timeout(&mut db, o.timeout_seconds)?;
    if o.trace_rows == 0 {
        db.execute_batch("BEGIN;")?
    }
    let reads = sqlite::Reads::default();
    sqlite::guard_reads(&mut db, true, Some(reads.clone()))?;
    if o.selection.focus_only {
        let id = o.selection.id()?.context("--focus gerekli")?;
        let filter = |sql: &str| -> Result<String> {
            let stmt = db.prepare(sql)?;
            ensure!(
                stmt.readonly()
                    && stmt.parameter_count() == 0
                    && stmt.column_names().collect::<BTreeSet<_>>().len() == stmt.column_count(),
                "Parametresiz sorgu ve benzersiz alanlar gerekli"
            );
            let shape = crate::focus::Shape::parse(sql, &q.key, &id, false)
                .context("--focus-only için sorgu aşamaları çözümlenemedi")?;
            Ok(shape.filtered(&q.key, &id, false))
        };
        q.scoped = Some(([filter(&q.sql[0])?, filter(&q.sql[1])?], id));
    }
    let pair = q.read(&db)?;
    let tables = reads
        .lock()
        .map_err(|_| anyhow::anyhow!("Kaynaklar okunamadı"))?
        .columns
        .keys()
        .cloned()
        .collect();
    let mut lineage = if o.selection.lineage {
        let plans = [
            lineage::plan(&mut db, &q.sql[0])?,
            lineage::plan(&mut db, &q.sql[1])?,
        ];
        Some(lineage::Lineage::new(
            plans,
            [&pair[0], &pair[1]],
            &q.key,
            &o.selection,
            args,
        )?)
    } else {
        None
    };
    let difference = diff(&pair[0], &pair[1], args);
    let mut impact = Vec::new();
    let mut result = Search {
        status: "disabled",
        space: 0,
        tested: 0,
        rejected: 0,
        budget: o.worlds,
        selected: 0,
        sampled: false,
        witness: None,
    };
    if o.trace_rows > 0 {
        sqlite::allow_trial(&mut db)?;
        db.execute_batch("PRAGMA foreign_keys=OFF;")?;
        ensure!(
            valid(&db)?,
            "Başlangıç verisinde geçersiz yabancı anahtar var"
        );
        // Clone the private snapshot, never reopen the live database.
        let mut replicas = Vec::new();
        for _ in 1..o.selection.workers() {
            let mut copy = Connection::open_in_memory()?;
            let step = rusqlite::backup::Backup::new(&db, &mut copy)?.step(-1)?;
            ensure!(
                matches!(step, rusqlite::backup::StepResult::Done),
                "Tarama kopyası alınamadı"
            );
            sqlite::start_with_timeout(&mut copy, o.timeout_seconds)?;
            copy.execute_batch("PRAGMA foreign_keys=OFF;")?;
            sqlite::guard(&mut copy, true)?;
            ensure!(q.read(&copy)? == pair, "Tarama başlangıcı uyuşmuyor");
            sqlite::allow_trial(&mut copy)?;
            replicas.push(copy);
        }
        let wide = o.selection.pool(o.trace_rows)? > 262_144;
        let (mut rows, mut sampled, mut prioritized) = if wide {
            wide::select(
                &mut db,
                &mut replicas,
                &tables,
                o,
                &q,
                lineage.as_mut().context("Veri kökeni gerekli")?,
                &pair,
            )?
        } else {
            sources(&mut db, &tables, o, &q, lineage.as_mut())?
        };
        if let Some(graph) = &mut lineage
            && o.selection.screening()
            && !wide
        {
            sampled |= rows.len() > o.trace_rows as usize;
            graph.narrow(
                &mut rows,
                o.trace_rows as usize,
                &mut prioritized,
                pair.each_ref(),
                |groups| {
                    let mut workers = std::iter::once(&mut db)
                        .chain(replicas.iter_mut())
                        .collect::<Vec<_>>();
                    parallel::ordered(&mut workers, groups, |conn, drop| {
                        let db = &mut **conn;
                        db.execute_batch("BEGIN;")?;
                        let result = (|| {
                            if !exclude_group(db, drop)? || !valid(db)? {
                                return Ok(None);
                            }
                            sqlite::guard(db, true)?;
                            let p = q.read(db);
                            sqlite::allow_trial(db)?;
                            p.map(Some)
                        })();
                        db.execute_batch("ROLLBACK;")?;
                        result
                    })
                },
            )?;
        }
        ensure!(
            !o.selection.all_effects || o.vary.is_none() || rows.iter().any(|r| r.column.is_some()),
            "Değişken tabloya ait aday seçilmedi"
        );
        if let Some(graph) = &mut lineage {
            graph.attach(&rows, sampled, o.depth.unwrap_or(2), prioritized, false)?;
        }
        result.sampled = sampled;
        result.selected = rows.len();
        result.space = rows.iter().map(|r| 2 + r.values.len() as u64).product();
        for (index, r) in rows.iter().enumerate() {
            let mut choices = vec![1; rows.len()];
            choices[index] = 0;
            let (ok, changed) =
                trial(&mut db, &q, &rows, &choices, true)?.context("Kaynak etkisi ölçülemedi")?;
            if let Some(graph) = &mut lineage {
                graph.impact(
                    index,
                    None,
                    pair.each_ref(),
                    ok.then_some(changed.each_ref()),
                )?;
                if o.selection.all_effects
                    && let Some(field) = &r.column
                {
                    for (i, value) in r.values.iter().enumerate() {
                        choices[index] = i + 2;
                        let result = trial(&mut db, &q, &rows, &choices, false)?;
                        graph.impact(
                            index,
                            Some((field, *value)),
                            pair.each_ref(),
                            result.as_ref().map(|(_, p)| p.each_ref()),
                        )?;
                    }
                }
                graph.record(
                    1 << index,
                    pair.each_ref(),
                    ok.then_some(changed.each_ref()),
                );
            }
            impact.push(Impact {
                source: r.describe(args.show_keys),
                constraints_valid: ok,
                before: diff(&pair[0], &changed[0], args),
                after: diff(&pair[1], &changed[1], args),
            });
        }
        if let Some(graph) = &mut lineage {
            let mut workers = std::iter::once(&mut db)
                .chain(replicas.iter_mut())
                .collect::<Vec<_>>();
            graph.joint(&mut workers, &q, &rows, &pair)?;
        }
        if let Some(graph) = &mut lineage {
            graph.compare_effects();
        }
        result = search(&mut db, &q, &rows, &pair, args, result)?;
        sqlite::guard(&mut db, true)?;
        ensure!(q.read(&db)? == pair, "Kararsız sorgu veya geri alma hatası");
    }
    Ok(Report {
        schema_version: 1,
        mode: "audit",
        keys: q.key,
        tables,
        difference,
        impact,
        search: result,
        lineage,
    })
}
pub fn run(args: &Args, o: &Options) -> Result<ExitCode> {
    render(args, analyze(args, o)?)
}
pub(crate) fn postgres_report(
    args: &Args,
    keys: &[String],
    before: Table,
    after: Table,
    lineage: Option<lineage::Lineage>,
) -> Result<ExitCode> {
    render(
        args,
        Report {
            schema_version: 1,
            mode: "postgres_keyed",
            lineage,
            keys: keys.to_vec(),
            tables: BTreeSet::new(),
            difference: diff(&before, &after, args),
            impact: Vec::new(),
            search: Search {
                status: "disabled",
                ..Search::default()
            },
        },
    )
}
fn render(args: &Args, r: Report) -> Result<ExitCode> {
    let d = &r.difference;
    let s = &r.search;
    let affected = r
        .impact
        .iter()
        .filter(|x| x.before.changed() || x.after.changed())
        .count();
    if let Some(path) = &args.html {
        save(&r, path, affected)?
    }
    let mut value = if args.counts_only {
        json!({"schema_version":1,"mode":if r.mode=="postgres_keyed"{"postgres_keyed_counts"}else{"audit_counts"},"added":d.added,"removed":d.removed,"modified":d.modified,"unchanged":d.unchanged,
            "schema_changes":d.columns_added.len()+d.columns_removed.len(),"affected_sources":affected,"selected":s.selected,
            "sampled":s.sampled,"status":s.status,"tested":s.tested,"rejected":s.rejected})
    } else {
        serde_json::to_value(&r)?
    };
    if r.lineage.as_ref().is_some_and(|g| g.focus_only) {
        value["scope"] = json!("focus_only");
    }
    let drift = r.lineage.as_ref().map_or(0, |g| g.changes());
    if args.counts_only && r.lineage.is_some() {
        value["lineage_changes"] = json!(drift);
        if let Some(g) = &r.lineage {
            g.counts(&mut value);
        }
    }
    let mut out = std::io::stdout().lock();
    serde_json::to_writer_pretty(&mut out, &value)?;
    writeln!(out)?;
    if matches!(args.fail_on, Policy::Lineage) {
        if drift > 0 {
            return Ok(ExitCode::from(1));
        }
        if args.strict && r.lineage.as_ref().is_none_or(|g| g.incomplete()) {
            return Ok(ExitCode::from(2));
        }
        return Ok(ExitCode::SUCCESS);
    }
    let found = s.witness.is_some() || d.changed() || drift > 0;
    if args.strict
        && !found
        && (d.unchanged == 0
            || s.sampled
            || r.lineage.as_ref().is_some_and(|g| g.sampled)
            || matches!(s.status, "budget_exhausted" | "no_sources"))
    {
        return Ok(ExitCode::from(2));
    }
    Ok(ExitCode::from(u8::from(
        found && matches!(args.fail_on, Policy::Any),
    )))
}

fn save(r: &Report, path: &std::path::Path, affected: usize) -> Result<()> {
    use crate::html::escape;
    use std::fmt::Write as _;
    let mut h = crate::html::header();
    let d = &r.difference;
    let s = &r.search;
    if r.lineage.as_ref().is_some_and(|g| g.focus_only) {
        h.push_str("<p><strong>Yalnızca odak anahtarı karşılaştırıldı.</strong> Diğer sonuç satırları kapsam dışındadır.</p>");
    }
    let title = match s.status {
        "verified" => "Karşı örnek iki kez doğrulandı",
        "already_different" => "İlk sonuçlar zaten farklı",
        "matched_in_domain" => "Taranan geçerli düzenlerde sonuçlar aynı",
        "budget_exhausted" => "Deneme sınırına ulaşıldı",
        "disabled" => "Yalnız sonuç karşılaştırması",
        _ => "İncelenecek kaynak kaydı yok",
    };
    write!(
        h,
        r#"<header><h1>SQL incelemesi</h1><p>Anahtar · {}</p></header>
    <div class="grid metrics"><div>Eklenen / silinen<strong>{} / {}</strong></div><div>Değişen satır<strong>{}</strong></div><div>Eşleşen satır<strong>{}</strong></div></div>
    <section class="panel"><h2>{title}</h2><p>{} olası düzen · {} geçerli deneme · {} reddedildi</p><small>{} Bu inceleme genel SQL eşdeğerliğini kanıtlamaz.</small></section>"#,
        escape(&r.keys.join(", ")),
        d.added,
        d.removed,
        d.modified,
        d.unchanged,
        s.space,
        s.tested,
        s.rejected,
        if s.sampled {
            "Kaynakların bir bölümü seçildi."
        } else {
            ""
        }
    )?;
    if s.status == "disabled" {
        h.truncate(
            h.rfind("<section class=\"panel\">")
                .context("Rapor bölümü eksik")?,
        );
        if r.mode == "postgres_keyed" {
            h.push_str("<p>PostgreSQL · Salt okunur · REPEATABLE READ · TLS</p>");
        }
    }
    if let Some(graph) = &r.lineage {
        h.push_str(&graph.html()?)
    }
    if d.changed() {
        write!(
            h,
            "<details open><summary>Sonuç farkları</summary><pre>{}</pre></details>",
            escape(&serde_json::to_string_pretty(d)?)
        )?
    }
    if let Some(w) = &s.witness {
        write!(
            h,
            "<h2>Karşı örnek</h2><p>Seçili kayıtlardan {} tanesi kaldı. Diğer kaynak kayıtları sabit tutuldu.</p>",
            w["retained"]
        )?;
        for change in w["changes"].as_array().unwrap() {
            write!(
                h,
                "<p><b>{}</b> · {} · {}</p>",
                escape(change["table"].as_str().unwrap()),
                escape(&change.get("id").map(Json::to_string).unwrap_or_default()),
                if change["action"] == "delete" {
                    "Kaydı çıkar".to_owned()
                } else {
                    escape(&change.to_string())
                }
            )?;
        }
        write!(
            h,
            "<details open><summary>Yeni sonuç farkları</summary><pre>{}</pre></details>",
            escape(&serde_json::to_string_pretty(&w["difference"])?)
        )?;
    }
    if s.status != "disabled" {
        write!(
            h,
            "<h2>Kaynak etkisi · {affected} / {}</h2><p>Her satır başlangıç kopyasından tek başına çıkarıldı. Kısıt ihlali olan denemeler yalnız etkiyi gösterir.</p>",
            s.selected
        )?;
    }
    for x in &r.impact {
        let n = |d: &Diff| d.added + d.removed + d.modified;
        write!(
            h,
            "<details><summary>{} {} · Önce {} / Sonra {} satır etkilendi {}</summary><pre>{}</pre></details>",
            escape(x.source["table"].as_str().unwrap()),
            escape(&x.source.get("id").map(Json::to_string).unwrap_or_default()),
            n(&x.before),
            n(&x.after),
            if x.constraints_valid {
                ""
            } else {
                "· Kısıt ihlali"
            },
            escape(&serde_json::to_string_pretty(x)?)
        )?;
    }
    h.push_str(&crate::html::footer(if r.mode == "postgres_keyed" {
        "PostgreSQL"
    } else {
        "SQLite"
    }));
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    out.write_all(h.as_bytes())?;
    out.sync_all()?;
    Ok(())
}
