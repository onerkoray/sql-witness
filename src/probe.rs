//! Bounded, deterministic single-cell experiments on an isolated SQLite snapshot.
use crate::{
    engine::{Data, Key, Summary},
    sqlite::{self, Queries},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{
    Connection, ErrorCode, OptionalExtension,
    backup::{Backup, StepResult},
    params,
    types::Value,
};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Debug, Serialize)]
pub struct Witness {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_id: Option<Key>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_key: Option<Key>,
    pub original: i64,
    pub replacement: i64,
    pub baseline: Summary,
    pub before: Summary,
    pub after: Summary,
}

#[derive(Debug, Serialize)]
pub struct Search {
    pub target: String,
    pub status: &'static str,
    pub radius: u32,
    pub candidate_limit: usize,
    pub trial_limit: usize,
    pub rows_tried: usize,
    pub evaluated: usize,
    pub skipped: usize,
    pub witness: Option<Witness>,
}

pub fn snapshot(source: Connection) -> Result<Connection> {
    source.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON; BEGIN;")?;
    let size: i64 = source.query_row(
        "SELECT page_count*page_size FROM pragma_page_count,pragma_page_size",
        [],
        |r| r.get(0),
    )?;
    ensure!(
        (0..=128 * 1024 * 1024).contains(&size),
        "Deneme kopyası en fazla 128 MiB olabilir"
    );
    let mut copy = Connection::open_in_memory()?;
    let result = Backup::new(&source, &mut copy)?.step(-1)?;
    ensure!(matches!(result, StepResult::Done), "Anlık kopya alınamadı");
    Ok(copy)
}

struct Target {
    lookup: String,
    update: String,
    scan: String,
}

fn target(db: &Connection, spec: &str) -> Result<Target> {
    let names: Vec<_> = spec.split('.').collect();
    ensure!(
        names.len() == 3
            && names
                .iter()
                .all(|s| !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_')),
        "--probe tablo.anahtar.değer biçiminde olmalı"
    );
    let (t, k, v) = (names[0], names[1], names[2]);
    let valid:bool=db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_list WHERE schema='main' AND name=?1 AND type='table')
        AND (SELECT count(*) FROM pragma_table_xinfo(?1) WHERE pk>0)=1
        AND EXISTS(SELECT 1 FROM pragma_table_xinfo(?1) WHERE name=?2 AND pk=1 AND hidden=0)
        AND EXISTS(SELECT 1 FROM pragma_table_xinfo(?1) WHERE name=?3 AND pk=0 AND hidden=0)
        AND NOT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='trigger' AND tbl_name=?1)",
        [t,k,v], |r| r.get(0))?;
    ensure!(
        valid && !t.to_ascii_lowercase().starts_with("sqlite_"),
        "Kaynak, tetikleyicisiz bir tablo, tek sütunlu birincil anahtar ve ayrı bir değer sütunu gerektirir. İsimlerin yazımını kontrol edin"
    );
    Ok(Target {
        lookup: format!("SELECT \"{k}\",\"{v}\" FROM main.\"{t}\" WHERE \"{k}\"=?1"),
        update: format!("UPDATE OR ABORT main.\"{t}\" SET \"{v}\"=?1 WHERE \"{k}\"=?2"),
        scan: format!(
            "SELECT \"{k}\" FROM main.\"{t}\" WHERE typeof(\"{v}\")='integer' AND typeof(\"{k}\") IN ('integer','text') ORDER BY \"{k}\" LIMIT ?1"
        ),
    })
}

fn bind(k: &Key) -> Value {
    match k {
        Key::Integer(n) => Value::Integer(*n),
        Key::Text(s) => Value::Text(s.clone()),
    }
}

fn candidates(
    db: &Connection,
    t: &Target,
    priority: BTreeSet<Key>,
    limit: usize,
) -> Result<Vec<(Key, i64)>> {
    let mut scan = db.prepare(&t.scan)?;
    let mut rows = scan.query([limit as i64])?;
    let mut ids = priority.iter().cloned().collect::<Vec<_>>();
    while let Some(row) = rows.next()? {
        let k = sqlite::key(row.get_ref(0)?, "anahtar", ids.len())?;
        if !priority.contains(&k) {
            ids.push(k);
        }
    }
    let mut result = Vec::new();
    let mut stmt = db.prepare(&t.lookup)?;
    for id in ids {
        if let Some((key, Value::Integer(n))) = stmt
            .query_row([bind(&id)], |r| {
                Ok((r.get::<_, Value>(0)?, r.get::<_, Value>(1)?))
            })
            .optional()?
            && key == bind(&id)
        {
            result.push((id, n));
            if result.len() == limit {
                break;
            }
        }
    }
    Ok(result)
}

fn trial(
    db: &mut Connection,
    t: &Target,
    id: &Key,
    n: i64,
    q: &Queries<'_>,
) -> Result<Option<(Data, Data)>> {
    db.execute_batch("BEGIN;")?;
    let previous = db.total_changes();
    let changed = db.execute(&t.update, params![n, bind(id)]);
    match changed {
        Err(e) if e.sqlite_error_code() == Some(ErrorCode::ConstraintViolation) => {
            db.execute_batch("ROLLBACK;")?;
            return Ok(None);
        }
        other => ensure!(
            other? == 1 && db.total_changes() - previous == 1,
            "Deneme birden fazla kaydı etkiledi"
        ),
    }
    let value: Value = db.query_row(&t.lookup, [bind(id)], |r| r.get(1))?;
    ensure!(value == Value::Integer(n), "Sütun tamsayıyı dönüştürdü");
    let invalid: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
        [],
        |r| r.get(0),
    )?;
    if invalid {
        db.execute_batch("ROLLBACK;")?;
        return Ok(None);
    }
    sqlite::guard(db, true)?;
    let changed = sqlite::pair(db, q)?;
    sqlite::allow_trial(db)?;
    db.execute_batch("ROLLBACK;")?;
    Ok(Some(changed))
}

pub struct Options<'a> {
    pub spec: &'a str,
    pub limit: usize,
    pub show: bool,
    pub radius: u32,
    pub budget: usize,
}

pub fn search(
    db: &mut Connection,
    q: &Queries<'_>,
    base: &(Data, Data),
    opt: Options<'_>,
) -> Result<Search> {
    sqlite::allow_trial(db)?;
    let t = target(db, opt.spec)?;
    let mut s = Search {
        target: opt.spec.to_owned(),
        status: "not_found",
        radius: opt.radius,
        candidate_limit: opt.limit,
        trial_limit: opt.budget,
        rows_tried: 0,
        evaluated: 0,
        skipped: 0,
        witness: None,
    };
    if !base.0.has_shared_baseline(&base.1) {
        s.status = "already_different";
        return Ok(s);
    }
    let keys = base.0.candidates(&base.1, opt.limit);
    // Search smaller distances across all candidates first. Never infer a result from a skipped trial.
    let candidates = candidates(db, &t, keys, opt.limit)?;
    for distance in 1..=i64::from(opt.radius) {
        for (index, (id, old)) in candidates.iter().enumerate() {
            for step in [distance, -distance] {
                if s.evaluated + s.skipped >= opt.budget {
                    s.status = "budget_exhausted";
                    return Ok(s);
                }
                s.rows_tried = s.rows_tried.max(index + 1);
                let Some(new) = old.checked_add(step) else {
                    s.skipped += 1;
                    continue;
                };
                let Some((a, b)) = trial(db, &t, id, new, q)? else {
                    s.skipped += 1;
                    continue;
                };
                s.evaluated += 1;
                if let Some(g) = a.new_divergence(&b, base) {
                    // Verify both restoration and reproduction, including multiplicities.
                    sqlite::guard(db, true)?;
                    ensure!(
                        &sqlite::pair(db, q)? == base,
                        "Geri alma sonrası başlangıç sonucu değişti"
                    );
                    sqlite::allow_trial(db)?;
                    let again = trial(db, &t, id, new, q)?.context("Deneme tekrarlanamadı")?;
                    ensure!(a == again.0 && b == again.1, "Deneme sonucu tekrarlanamadı");
                    s.witness = Some(Witness {
                        row_id: opt.show.then(|| id.clone()),
                        group_key: opt.show.then(|| g.clone()),
                        original: *old,
                        replacement: new,
                        baseline: base.0.summary(&g).cloned().unwrap_or_default(),
                        before: a.summary(&g).cloned().unwrap_or_default(),
                        after: b.summary(&g).cloned().unwrap_or_default(),
                    });
                    s.status = "verified";
                    return Ok(s);
                }
            }
        }
    }
    if s.evaluated == 0 {
        s.status = "no_valid_trial";
    }
    Ok(s)
}
