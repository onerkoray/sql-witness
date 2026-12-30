//! Large SQLite pools store a key once per stream. Screening passes index
//! ranges to workers and materializes full Source records only for finalists.
use super::{Options, Pair, Query, Source, bind, lineage, parallel, quote, valid};
use crate::{engine::Key, focus::Shape, sqlite};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params_from_iter};
use std::collections::BTreeSet;

fn exclude(db: &Connection, table: &str, key: &str, mut ids: &[i64]) -> Result<()> {
    while let Some(&start) = ids.first() {
        // Never delete across gaps in filtered pools, including at i64::MAX.
        let n = ids
            .iter()
            .enumerate()
            .take_while(|&(i, &v)| start.checked_add(i as i64) == Some(v))
            .count();
        let prev = db.total_changes();
        let (expected, actual) = if n >= 32 {
            let sql = format!("DELETE FROM main.{table} WHERE {key} BETWEEN ? AND ?");
            (n, db.prepare_cached(&sql)?.execute([start, ids[n - 1]])?)
        } else {
            let size = ids.len().min(256);
            let sql = format!(
                "DELETE FROM main.{table} WHERE {key} IN ({})",
                vec!["?"; size].join(",")
            );
            (
                size,
                db.prepare_cached(&sql)?
                    .execute(params_from_iter(&ids[..size]))?,
            )
        };
        ensure!(
            actual == expected && db.total_changes() - prev == expected as u64,
            "Beklenmeyen toplu kaynak değişikliği"
        );
        ids = &ids[expected..];
    }
    Ok(())
}

pub(super) fn select(
    db: &mut Connection,
    replicas: &mut [Connection],
    reads: &BTreeSet<String>,
    o: &Options,
    q: &Query,
    graph: &mut lineage::Lineage,
    pair: &Pair,
) -> Result<(Vec<Source>, bool, usize)> {
    let limit = o.selection.pool(o.trace_rows)?;
    ensure!(
        reads.len() == 1 && o.vary.is_none(),
        "262144 üstü tarama tek SQLite tablosu gerektirir ve --vary desteklemez"
    );
    let name = reads.first().unwrap();
    let key:String=db.query_row(
        "SELECT name FROM pragma_table_xinfo(?1) WHERE pk>0
         AND (SELECT count(*) FROM pragma_table_xinfo(?1) WHERE pk>0)=1
         AND EXISTS (SELECT 1 FROM pragma_table_list WHERE schema='main' AND name=?1 AND type='table')
         AND NOT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='trigger' AND tbl_name=?1)",
        [name],|r|r.get(0)).context("Tetikleyicisiz tablo ve tek tamsayı birincil anahtar gerekli")?;
    let t = quote(name);
    let k = quote(&key);
    let id = graph
        .target(&o.selection)
        .context("Tarama için odak hücresi gerekli")?
        .clone();
    let mut matches = [Vec::<i64>::new(), Vec::new()];
    let mut shapes = [None, None];
    sqlite::guard(db, true)?;
    for (side, sql) in q.sql.iter().enumerate() {
        let Some(shape) = Shape::parse(sql, &q.key, &id, false) else {
            continue;
        };
        let keys = std::slice::from_ref(&key);
        for input in graph.inputs(&shape, side, &o.selection) {
            if !input.table.eq_ignore_ascii_case(name) {
                continue;
            }
            let statement = shape.candidates(input, keys, limit + 1, &o.selection.targets());
            let Ok(mut stmt) = db.prepare(&statement) else {
                continue;
            };
            let mut cur = stmt.query(params_from_iter(id.iter().map(bind)))?;
            let group = &mut matches[side];
            while let Some(row) = cur.next()? {
                group.push(row.get(0).context("Tamsayı anahtar gerekli")?);
            }
            group.sort_unstable();
            group.dedup();
            group.truncate(limit + 1);
        }
        shapes[side] = Some(shape);
    }
    sqlite::allow_trial(db)?;
    let mut ids = matches.concat();
    ids.sort_unstable();
    ids.dedup();
    graph.candidate_truncated = ids.len() > limit;
    ids.truncate(limit);
    let mut prioritized = ids.len();
    // Fill free slots in key order without building a per-record hash map.
    let sampled = {
        let mut stmt = db.prepare(&format!(
            "SELECT {k} FROM main.{t} ORDER BY {k} LIMIT {}",
            limit + 1
        ))?;
        let mut cur = stmt.query([])?;
        let mut count = 0;
        let mut pos = 0;
        while let Some(row) = cur.next()? {
            let v: i64 = row.get(0).context("Tamsayı anahtar gerekli")?;
            count += 1;
            if ids.len() == limit {
                continue;
            }
            while pos < prioritized && ids[pos] < v {
                pos += 1;
            }
            if pos == prioritized || ids[pos] != v {
                ids.push(v)
            }
        }
        count > o.trace_rows as usize
    };
    let mut workers = std::iter::once(db)
        .chain(replicas.iter_mut())
        .collect::<Vec<_>>();
    let selected = graph.narrow_ranges(
        ids.len(),
        o.trace_rows as usize,
        &mut prioritized,
        pair.each_ref(),
        |groups| {
            parallel::ordered(&mut workers, groups, |worker, ranges| {
                let conn = &mut **worker;
                conn.execute_batch("BEGIN;")?;
                let result = (|| {
                    for range in ranges {
                        exclude(conn, &t, &k, &ids[range.clone()])?;
                    }
                    if !valid(conn)? {
                        return Ok(None);
                    }
                    sqlite::guard(conn, true)?;
                    let result = q.read(conn);
                    sqlite::allow_trial(conn)?;
                    result.map(Some)
                })();
                conn.execute_batch("ROLLBACK;")?;
                result
            })
        },
    )?;
    let rows = selected
        .into_iter()
        .map(|i| Source {
            name: name.clone(),
            keys: vec![key.clone()],
            id: vec![Key::Integer(ids[i])],
            column: None,
            values: vec![],
        })
        .collect::<Vec<_>>();
    for (side, shape) in shapes.iter().enumerate() {
        if let Some(shape) = shape {
            let group = &matches[side];
            let retained = rows
                .iter()
                .filter(|r| matches!(&r.id[0],Key::Integer(n) if group.binary_search(n).is_ok()))
                .map(|r| (name.clone(), r.id.clone()))
                .collect();
            graph.discovery[side] = Some(lineage::Discovery::from_matches(
                shape,
                group.len(),
                retained,
            ));
        }
    }
    Ok((rows, sampled, prioritized))
}
