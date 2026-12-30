//! Streaming single-key screening in the same exported snapshot as final replay.
use super::{
    Key, Output, Param, Relation, Result, Shape, Source, Table, Transaction, param, parameter,
    quote, read_bound,
};
use crate::audit::{
    lineage::{Discovery, Lineage},
    parallel,
};
use anyhow::ensure;
use postgres::fallible_iterator::FallibleIterator;
use std::ops::Range;

pub(super) fn collect(
    tx: &mut Transaction<'_>,
    sql: &str,
    params: &[Param<'_>],
    ids: &mut Vec<i64>,
    limit: usize,
) -> Result<()> {
    let stmt = tx.prepare(sql)?;
    ensure!(
        stmt.columns().len() == 1 && super::super::integer(stmt.columns()[0].type_()),
        "Geniş taramada tamsayı birincil anahtar gerekli"
    );
    let mut rows = tx.query_raw(&stmt, params.iter().copied())?;
    while let Some(row) = rows.next()? {
        let Key::Integer(id) = super::super::key(&row, 0)? else {
            unreachable!()
        };
        ids.push(id);
    }
    ids.sort_unstable();
    ids.dedup();
    ids.truncate(limit + 1);
    Ok(())
}

pub(super) struct Pool<'a> {
    pub table: &'a Relation,
    pub shapes: &'a [Shape],
    pub keys: &'a [String],
    pub target: &'a [Key],
}
impl Pool<'_> {
    fn probe(
        &self,
        tx: &mut Transaction<'_>,
        ids: &[i64],
        ranges: &[Range<usize>],
    ) -> Result<[Table; 2]> {
        // Only substitute an interval when every integer in it is selected.
        // Sparse spans use one bound array, including for negative and extreme keys.
        let key = format!("sw_base.{}", quote(&self.table.keys[0]));
        let mut tests = vec![];
        let mut params = self.target.iter().map(param).collect::<Vec<_>>();
        let mut sparse = Vec::<i64>::new();
        for range in ranges {
            let slice = &ids[range.clone()];
            let first = &slice[0];
            let last = &slice[slice.len() - 1];
            if first.abs_diff(*last) == (slice.len() - 1) as u64 {
                let i = params.len() + 1;
                tests.push(format!(
                    "{key} NOT BETWEEN ${i}::bigint AND ${}::bigint",
                    i + 1
                ));
                params.push(first);
                params.push(last);
            } else {
                sparse.extend_from_slice(slice);
            }
        }
        if !sparse.is_empty() {
            params.push(&sparse);
            tests.push(format!("NOT EXISTS (SELECT 1 FROM pg_catalog.unnest(${}::bigint[]) AS sw_drop(id) WHERE sw_drop.id={key})",params.len()));
        }
        if tests.is_empty() {
            tests.push("TRUE".into());
        }
        let pred = self
            .keys
            .iter()
            .zip(self.target)
            .enumerate()
            .map(|(i, (k, v))| format!("{} = {}", quote(k), parameter(v, i + 1)))
            .collect::<Vec<_>>()
            .join(" AND ");
        let mut read = |shape: &Shape| -> Result<Table> {
            let mut sql = shape.sql.clone();
            for input in shape.inputs.iter().rev() {
                let alias = if input.explicit_alias {
                    String::new()
                } else {
                    format!(" AS {}", input.alias)
                };
                let filter = format!(
                    "(SELECT sw_base.* FROM {} AS sw_base WHERE {}){alias}",
                    self.table.name,
                    tests.join(" AND ")
                );
                sql.replace_range(input.span.clone(), &filter);
            }
            let stmt = tx.prepare(&format!(
                "SELECT * FROM (\n{sql}\n) AS sw_result WHERE {pred}"
            ))?;
            let bound = if shape.inputs.is_empty() {
                &params[..self.target.len()]
            } else {
                &params
            };
            let Output::Table(table) = read_bound(tx, &stmt, self.keys, 1, bound)? else {
                unreachable!()
            };
            Ok(table)
        };
        Ok([read(&self.shapes[0])?, read(&self.shapes[1])?])
    }

    pub fn screen(
        &self,
        workers: &mut [Transaction<'_>],
        graph: &mut Lineage,
        base: [&Table; 2],
        matches: [Vec<i64>; 2],
        limit: usize,
        keep: usize,
    ) -> Result<(Vec<Source>, bool)> {
        let mut ids = matches.concat();
        ids.sort_unstable();
        ids.dedup();
        ensure!(
            !ids.is_empty(),
            "Odak anahtarında sınanabilir kayıt bulunamadı"
        );
        let overflow = ids.len() > limit;
        ids.truncate(limit);
        for tx in workers.iter_mut() {
            for (r, b) in self.probe(tx, &ids, &[])?.iter().zip(base) {
                ensure!(
                    r.columns == b.columns && r.rows.get(self.target) == b.rows.get(self.target),
                    "Grup deneyi başlangıcı doğrulanamadı"
                );
            }
        }
        let mut prioritized = ids.len();
        let selected = graph.narrow_ranges(ids.len(), keep, &mut prioritized, base, |groups| {
            parallel::ordered(workers, groups, |tx, group| {
                self.probe(tx, &ids, group).map(Some)
            })
        })?;
        let rows = selected
            .iter()
            .map(|&i| Source {
                name: self.table.name.clone(),
                keys: self.table.keys.clone(),
                id: vec![Key::Integer(ids[i])],
                column: None,
                values: vec![],
            })
            .collect::<Vec<_>>();
        for (side, group) in matches.iter().enumerate() {
            let retained = selected
                .iter()
                .zip(&rows)
                .filter(|(i, _)| group.binary_search(&ids[**i]).is_ok())
                .map(|(_, r)| (r.name.clone(), r.id.clone()))
                .collect();
            graph.discovery[side] = Some(Discovery::from_matches(
                &self.shapes[side],
                group.len(),
                retained,
            ));
        }
        Ok((rows, overflow))
    }
}
