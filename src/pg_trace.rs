//! Counterfactual reads on the same PostgreSQL snapshot. No DDL, DML,
// temporary tables, row locks or SQL interpolation of record values.
use super::{Options, Output, read_bound};
#[path = "pg_edits.rs"]
mod edits;
use crate::{
    audit::{Source, Table, lineage::Lineage, quote},
    engine::Key,
    focus::{self, Shape, parameter},
};
use anyhow::{Context, Result, ensure};
use edits::EditContext;
use postgres::{Statement, Transaction, types::ToSql};
use std::collections::{BTreeMap, BTreeSet};

type Param<'a> = &'a (dyn ToSql + Sync);
pub(super) fn param(k: &Key) -> Param<'_> {
    match k {
        Key::Text(s) => s,
        Key::Integer(i) => i,
    }
}

struct Relation {
    name: String,
    keys: Vec<String>,
}
#[path = "pg_groups.rs"]
mod groups;
use groups::GroupQuery;
fn catalog(tx: &mut Transaction<'_>, name: &str) -> Result<Relation> {
    let rows = tx.query(
        "SELECT pg_catalog.quote_ident(n.nspname)||'.'||pg_catalog.quote_ident(c.relname),
                a.attname::text, a.atttypid IN (20,21,23,25,1043)
         FROM pg_catalog.pg_class c
         JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
         JOIN pg_catalog.pg_index i ON i.indrelid=c.oid AND i.indisprimary AND i.indisvalid
         CROSS JOIN LATERAL pg_catalog.unnest(i.indkey) WITH ORDINALITY AS k(num,pos)
         JOIN pg_catalog.pg_attribute a ON a.attrelid=c.oid AND a.attnum=k.num
         WHERE c.oid=pg_catalog.to_regclass($1::text) AND c.relkind='r' AND NOT c.relhassubclass
           AND k.pos<=i.indnkeyatts ORDER BY k.pos",
        &[&name],
    )?;
    let name = rows
        .first()
        .context("Kayıt deneyi için kalıtımsız normal tablo ve birincil anahtar gerekli")?
        .try_get(0)?;
    let mut keys = Vec::new();
    for row in rows {
        ensure!(
            row.try_get::<_, bool>(2)?,
            "Kaynak anahtarı tamsayı, text veya varchar olmalı"
        );
        keys.push(row.try_get(1)?);
    }
    Ok(Relation { name, keys })
}
struct Trial {
    stmt: Statement,
    bindings: Vec<Key>,
}
impl Trial {
    fn prepare(
        tx: &mut Transaction<'_>,
        shape: &Shape,
        tables: &BTreeMap<String, Relation>,
        sources: &[Source],
        keys: &[String],
        target: &[Key],
    ) -> Result<Self> {
        // Focus parameters keep the same numbers in the partition predicate
        // and the outer result filter. Exclusions follow the mask parameter.
        let mask = target.len() + 1;
        let mut bindings = target.to_vec();
        let mut sql = shape.sql.clone();
        // Replace only parsed relation spans, working backwards so byte offsets
        // in the original statement stay valid. Keep comments and literals.
        for input in shape.inputs.iter().rev() {
            let table = &tables[&input.relation];
            let mut filters = vec![];
            for (index, source) in sources
                .iter()
                .enumerate()
                .filter(|(_, s)| s.name == table.name)
            {
                let mut matches = vec![];
                for (k, v) in source.keys.iter().zip(&source.id) {
                    bindings.push(v.clone());
                    matches.push(format!(
                        "{} = {}",
                        quote(k),
                        parameter(v, bindings.len() + 1)
                    ));
                }
                filters.push(format!(
                    "((${mask}::int & {}) = 0 OR NOT ({}))",
                    1u32 << index,
                    matches.join(" AND ")
                ));
            }
            if filters.is_empty() {
                continue;
            }
            let alias = if input.explicit_alias {
                String::new()
            } else {
                format!(" AS {}", input.alias)
            };
            let filtered = format!(
                "(SELECT * FROM {} WHERE {}){alias}",
                table.name,
                filters.join(" AND ")
            );
            sql.replace_range(input.span.clone(), &filtered);
        }
        let mut predicates = vec![format!("${mask}::int >= 0")];
        for (i, (key, v)) in keys.iter().zip(target).enumerate() {
            predicates.push(format!("{} = {}", quote(key), parameter(v, i + 1)));
        }
        let stmt = tx.prepare(&format!(
            "SELECT * FROM (\n{}\n) AS sw_result WHERE {}",
            sql,
            predicates.join(" AND ")
        ))?;
        Ok(Self { stmt, bindings })
    }
    fn read(
        &self,
        tx: &mut Transaction<'_>,
        keys: &[String],
        mask: i32,
        full: Option<usize>,
    ) -> Result<Table> {
        let mut params = self.bindings.iter().map(param).collect::<Vec<_>>();
        params.insert(if full.is_some() { 0 } else { keys.len() }, &mask);
        let Output::Table(table) = read_bound(tx, &self.stmt, keys, full.unwrap_or(1), &params)?
        else {
            unreachable!()
        };
        Ok(table)
    }
}

pub(super) fn measure(
    tx: &mut Transaction<'_>,
    o: &Options,
    max_rows: usize,
    sql: [&str; 2],
    base: [&Table; 2],
    graph: &mut Lineage,
) -> Result<()> {
    let explicit = o.selection.source_id()?;
    let target = if explicit.is_some() {
        vec![]
    } else {
        graph
            .target(&o.selection)
            .context("Kayıt deneyi için --focus ve pozitif --limit gerekli")?
            .clone()
    };
    let limit = if explicit.is_some() {
        1
    } else {
        o.selection.pool(o.trace_rows)?
    };
    let params = target.iter().map(param).collect::<Vec<_>>();
    let mut tables = BTreeMap::new();
    let mut groups = vec![];
    let mut shapes = vec![];
    for (side, query) in sql.into_iter().enumerate() {
        let mut shape = Shape::parse(
            query,
            if explicit.is_some() { &[] } else { &o.key },
            &target,
            true,
        )
        .context("Kayıt deneyi için sorgu aşamaları çözümlenemedi")?;
        let start = groups.len();
        for input in graph.inputs(&shape, side, &o.selection) {
            let table = catalog(tx, &input.relation)?;
            if let Some((name, id)) = &explicit {
                if *name == input.relation || *name == table.name {
                    ensure!(
                        table.keys.len() == id.len(),
                        "Kaynak anahtarının alan sayısı uyuşmuyor"
                    );
                    let fields = table
                        .keys
                        .iter()
                        .map(|k| quote(k))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let cond = table
                        .keys
                        .iter()
                        .zip(id)
                        .enumerate()
                        .map(|(i, (k, v))| format!("{} = {}", quote(k), parameter(v, i + 1)))
                        .collect::<Vec<_>>()
                        .join(" AND ");
                    let row = tx.query_one(
                        &format!("SELECT {fields} FROM {} WHERE {cond}", table.name),
                        &id.iter().map(param).collect::<Vec<_>>(),
                    )?;
                    let actual = (0..id.len())
                        .map(|i| super::key(&row, i))
                        .collect::<Result<Vec<_>>>()?;
                    ensure!(actual == *id, "Kaynak anahtarı belirsiz");
                    groups.push(vec![Source {
                        name: table.name.clone(),
                        keys: table.keys.clone(),
                        id: actual,
                        column: None,
                        values: vec![],
                    }]);
                }
                tables.insert(input.relation.clone(), table);
                continue;
            }
            let stmt = shape.candidates(input, &table.keys, limit + 1, &o.selection.targets());
            let mut group = vec![];
            for row in tx.query(&stmt, &params)? {
                let id = (0..table.keys.len())
                    .map(|i| super::key(&row, i))
                    .collect::<Result<Vec<_>>>()?;
                group.push(Source {
                    name: table.name.clone(),
                    keys: table.keys.clone(),
                    id,
                    column: None,
                    values: vec![],
                });
            }
            groups.push(group);
            tables.insert(input.relation.clone(), table);
        }
        graph.discovery[side] = Some(crate::audit::lineage::Discovery::new(
            &shape,
            &groups[start..],
        ));
        if o.selection.all_effects {
            shape.sql = query[..shape.original_len].to_owned();
        }
        shapes.push(shape);
    }
    let (mut sources, overflow) = focus::select(groups, limit);
    ensure!(
        !sources.is_empty(),
        "Odak anahtarında sınanabilir kayıt bulunamadı"
    );
    // Distinguish exhaustion of the candidate budget from full table coverage.
    graph.candidate_truncated = overflow;
    let mut sampled = overflow;
    let names = tables.values().map(|r| &r.name).collect::<BTreeSet<_>>();
    for name in names {
        let n = sources.iter().filter(|s| s.name == *name).count();
        if tx
            .query_opt(&format!("SELECT 1 FROM {name} LIMIT 1 OFFSET {n}"), &[])?
            .is_some()
        {
            sampled = true;
            break;
        }
    }
    let full = o.selection.all_effects.then_some(max_rows);
    let mut prioritized = if explicit.is_some() { 0 } else { sources.len() };
    if o.selection.screening() {
        sampled |= sources.len() > o.trace_rows as usize;
        let probes = shapes
            .iter()
            .map(|shape| GroupQuery::new(tx, shape, &tables, &sources, &o.key, &target))
            .collect::<Result<Vec<_>>>()?;
        let mut run = |drop: &[&Source]| -> Result<[Table; 2]> {
            Ok([
                probes[0].read(tx, &o.key, &target, drop)?,
                probes[1].read(tx, &o.key, &target, drop)?,
            ])
        };
        for (replay, original) in run(&[])?.iter().zip(base) {
            ensure!(
                replay.columns == original.columns
                    && replay.rows.get(&target) == original.rows.get(&target),
                "Grup deneyi başlangıcı doğrulanamadı"
            );
        }
        graph.narrow(
            &mut sources,
            o.trace_rows as usize,
            &mut prioritized,
            base,
            |drop| run(drop).map(Some),
        )?;
    }
    let trials = shapes
        .iter()
        .map(|s| {
            Trial::prepare(
                tx,
                s,
                &tables,
                &sources,
                &o.key,
                if full.is_some() { &[] } else { &target },
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let check = |tx: &mut Transaction<'_>| -> Result<()> {
        for (trial, original) in trials.iter().zip(base) {
            let replay = trial.read(tx, &o.key, 0, full)?;
            if full.is_some() {
                ensure!(&replay == original, "Tam başlangıç sonucu doğrulanamadı");
                continue;
            }
            ensure!(
                replay.columns == original.columns
                    && replay.rows.get(&target) == original.rows.get(&target)
                    && replay.rows.len() == usize::from(original.rows.contains_key(&target)),
                "Filtreli başlangıç hücresi doğrulanamadı"
            );
        }
        Ok(())
    };
    check(tx)?;
    let depth = o.depth.unwrap_or(1).min(sources.len() as u32);
    graph.attach(&sources, sampled, depth, prioritized, true)?;
    for mask in graph.masks() {
        let a = trials[0].read(tx, &o.key, mask as i32, full)?;
        let b = trials[1].read(tx, &o.key, mask as i32, full)?;
        if mask.count_ones() == 1 {
            graph.impact(mask.trailing_zeros() as usize, None, base, Some([&a, &b]))?;
        }
        graph.record(mask, base, Some([&a, &b]));
    }
    if let Some(mask) = graph.replay_mask() {
        let a = trials[0].read(tx, &o.key, mask as i32, full)?;
        let b = trials[1].read(tx, &o.key, mask as i32, full)?;
        graph.verify_explanation([&a, &b])?;
    }
    graph.sample(|mask| {
        Ok(Some([
            trials[0].read(tx, &o.key, mask as i32, full)?,
            trials[1].read(tx, &o.key, mask as i32, full)?,
        ]))
    })?;
    if let Some(spec) = &o.vary {
        let context = EditContext {
            shapes: &shapes,
            tables: &tables,
            keys: &o.key,
            base,
            max_rows,
        };
        context.measure(tx, spec, &sources, graph)?;
    }
    check(tx)?;
    graph.compare_effects();
    Ok(())
}
