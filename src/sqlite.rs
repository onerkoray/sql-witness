use crate::engine::{Data, Key};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{
    Connection,
    hooks::{AuthAction, AuthContext, Authorization},
    types::ValueRef,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
#[derive(Default)]
pub struct Dependencies {
    pub direct: BTreeSet<String>,
    pub accessors: BTreeSet<String>,
    pub columns: BTreeMap<String, BTreeSet<String>>,
    pub functions: BTreeSet<String>,
}
pub type Reads = Arc<Mutex<Dependencies>>;

pub fn key(value: ValueRef<'_>, column: &str, number: usize) -> Result<Key> {
    match value {
        ValueRef::Integer(n) => Ok(Key::Integer(n)),
        ValueRef::Text(s) => Ok(Key::Text(std::str::from_utf8(s)?.to_owned())),
        _ => bail!("Satır {number}: {column} TEXT veya INTEGER olmalı, NULL kabul edilmez"),
    }
}

pub fn statement<'a>(db: &'a Connection, sql: &str) -> Result<rusqlite::Statement<'a>> {
    let stmt = db.prepare(sql)?;
    ensure!(
        stmt.readonly() && stmt.parameter_count() == 0,
        "Parametresiz SELECT gerekli"
    );
    ensure!(
        stmt.column_names().eq(["group_key", "row_id", "value"]),
        "Sütunlar sırasıyla group_key, row_id, value olmalı"
    );
    Ok(stmt)
}

pub type Entry = (Key, Key, i64);
pub fn entry(row: &rusqlite::Row<'_>, n: usize, max_rows: usize) -> Result<Entry> {
    ensure!(
        n <= max_rows,
        "Sorgu {max_rows} satır sınırını aştı. Karşılaştırma iptal edildi"
    );
    let group = key(row.get_ref(0)?, "group_key", n)?;
    let id = key(row.get_ref(1)?, "row_id", n)?;
    let ValueRef::Integer(value) = row.get_ref(2)? else {
        bail!("Satır {n}: value INTEGER olmalı. Tutarlar için kuruş kullanın");
    };
    Ok((group, id, value))
}

fn read(db: &Connection, sql: &str, max_rows: usize) -> Result<Data> {
    let mut stmt = statement(db, sql)?;
    let mut rows = stmt.query([])?;
    let mut data = Data::default();
    let mut n = 0;
    while let Some(row) = rows.next()? {
        n += 1;
        let (group, id, value) = entry(row, n, max_rows)?;
        data.push(group, id, value);
    }
    Ok(data)
}

pub struct Queries<'a> {
    pub before: &'a str,
    pub after: &'a str,
    pub max_rows: usize,
}

#[derive(Debug, serde::Serialize)]
pub struct Plans {
    pub before: Vec<String>,
    pub after: Vec<String>,
}

fn plan(db: &Connection, sql: &str) -> Result<Vec<String>> {
    let mut stmt = db.prepare(&format!("EXPLAIN QUERY PLAN {sql}"))?;
    let rows = stmt.query_map([], |row| row.get(3))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn start(db: &mut Connection) -> Result<()> {
    start_with_timeout(db, 60)
}
pub fn start_with_timeout(db: &mut Connection, seconds: u64) -> Result<()> {
    db.execute_batch(
        "PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON; PRAGMA temp_store=MEMORY;",
    )?;
    let start = Instant::now();
    db.progress_handler(
        10000,
        Some(move || start.elapsed() > Duration::from_secs(seconds)),
    )?;
    Ok(())
}

// No caller-provided SQL is prepared outside this guard. Errors abort the run.
pub fn guard(db: &mut Connection, strict: bool) -> Result<()> {
    guard_reads(db, strict, None)
}
pub fn guard_reads(db: &mut Connection, strict: bool, reads: Option<Reads>) -> Result<()> {
    db.execute_batch("PRAGMA query_only=ON;")?;
    watch_reads(db, strict, reads)
}

// Replace the observer on an already guarded connection without reissuing PRAGMA.
pub fn watch_reads(db: &mut Connection, strict: bool, reads: Option<Reads>) -> Result<()> {
    db.authorizer(Some(move |ctx: AuthContext<'_>| {
        if let (Some(list), Some(owner)) = (&reads, ctx.accessor) {
            let Ok(mut info) = list.lock() else {
                return Authorization::Deny;
            };
            info.accessors.insert(owner.to_owned());
        }
        match ctx.action {
            AuthAction::Read {
                table_name,
                column_name,
            } => {
                if let Some(list) = &reads {
                    let Ok(mut tables) = list.lock() else {
                        return Authorization::Deny;
                    };
                    if ctx.accessor.is_none() {
                        tables.direct.insert(table_name.to_owned());
                    }
                    let fields = tables.columns.entry(table_name.to_owned()).or_default();
                    if !column_name.is_empty() {
                        fields.insert(column_name.to_owned());
                    }
                }
                Authorization::Allow
            }
            AuthAction::Select | AuthAction::Recursive => Authorization::Allow,
            AuthAction::Function { function_name }
                if (!strict
                    || !matches!(
                        function_name.to_ascii_lowercase().as_str(),
                        "changes"
                            | "total_changes"
                            | "last_insert_rowid"
                            | "date"
                            | "datetime"
                            | "time"
                            | "strftime"
                            | "julianday"
                            | "unixepoch"
                            | "timediff"
                            | "current_timestamp"
                            | "current_time"
                            | "current_date"
                    ))
                    && !matches!(
                        function_name.to_ascii_lowercase().as_str(),
                        "load_extension" | "writefile" | "readfile" | "random" | "randomblob"
                    ) =>
            {
                if let Some(list) = &reads {
                    let Ok(mut info) = list.lock() else {
                        return Authorization::Deny;
                    };
                    info.functions.insert(function_name.to_owned());
                }
                Authorization::Allow
            }
            _ => Authorization::Deny,
        }
    }))?;

    Ok(())
}

pub fn pair(db: &Connection, q: &Queries<'_>) -> Result<(Data, Data)> {
    let left = read(db, q.before, q.max_rows).context("Önceki sorgu")?;
    let right = read(db, q.after, q.max_rows).context("Yeni sorgu")?;
    Ok((left, right))
}

pub fn plans(db: &Connection, q: &Queries<'_>) -> Result<Plans> {
    Ok(Plans {
        before: plan(db, q.before)?,
        after: plan(db, q.after)?,
    })
}

// Only used on the private in-memory copy, before a parameterized trial.
pub fn allow_trial(db: &mut Connection) -> Result<()> {
    db.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)?;
    db.execute_batch("PRAGMA query_only=OFF;")?;
    Ok(())
}
