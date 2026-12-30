//! Each primary-key component is a bound array. Parallel unnest preserves
//! composite-key tuples and keeps the statement size independent of pool size.
use super::{
    BTreeMap, Key, Output, Relation, Result, Shape, Source, Statement, Table, ToSql, Transaction,
    param, parameter, quote, read_bound,
};
use anyhow::ensure;

struct Component {
    table: String,
    index: usize,
    integer: bool,
}
pub(super) struct GroupQuery {
    stmt: Statement,
    columns: Vec<Component>,
}

impl GroupQuery {
    pub(super) fn new(
        tx: &mut Transaction<'_>,
        shape: &Shape,
        tables: &BTreeMap<String, Relation>,
        sources: &[Source],
        keys: &[String],
        target: &[Key],
    ) -> Result<Self> {
        let mut sql = shape.sql.clone();
        let mut columns = vec![];
        for input in shape.inputs.iter().rev() {
            let table = &tables[&input.relation];
            let Some(sample) = sources.iter().find(|s| s.name == table.name) else {
                continue;
            };
            let mut arrays = vec![];
            let mut matches = vec![];
            let mut aliases = vec![];
            for (index, key) in table.keys.iter().enumerate() {
                let integer = matches!(sample.id[index], Key::Integer(_));
                let cast = if integer { "bigint" } else { "text" };
                columns.push(Component {
                    table: table.name.clone(),
                    index,
                    integer,
                });
                arrays.push(format!(
                    "pg_catalog.unnest(${}::{cast}[])",
                    target.len() + columns.len()
                ));
                aliases.push(format!("k{index}"));
                matches.push(format!("sw_base.{} = sw_drop.k{index}", quote(key)));
            }
            let alias = if input.explicit_alias {
                String::new()
            } else {
                format!(" AS {}", input.alias)
            };
            let filtered = format!(
                "(SELECT sw_base.* FROM {} AS sw_base WHERE NOT EXISTS (SELECT 1 FROM ROWS FROM ({}) AS sw_drop({}) WHERE {})){alias}",
                table.name,
                arrays.join(","),
                aliases.join(","),
                matches.join(" AND ")
            );
            sql.replace_range(input.span.clone(), &filtered);
        }
        let pred = keys
            .iter()
            .zip(target)
            .enumerate()
            .map(|(i, (k, v))| format!("{} = {}", quote(k), parameter(v, i + 1)))
            .collect::<Vec<_>>()
            .join(" AND ");
        let stmt = tx.prepare(&format!(
            "SELECT * FROM (\n{sql}\n) AS sw_result WHERE {pred}"
        ))?;
        Ok(Self { stmt, columns })
    }
    pub(super) fn read(
        &self,
        tx: &mut Transaction<'_>,
        keys: &[String],
        target: &[Key],
        drop: &[&Source],
    ) -> Result<Table> {
        let mut arrays: Vec<Box<dyn ToSql + Sync>> = vec![];
        for col in &self.columns {
            let mut ints = vec![];
            let mut text = vec![];
            for s in drop.iter().filter(|s| s.name == col.table) {
                match &s.id[col.index] {
                    Key::Integer(x) => ints.push(*x),
                    Key::Text(x) => text.push(x.clone()),
                }
            }
            ensure!(
                if col.integer {
                    text.is_empty()
                } else {
                    ints.is_empty()
                },
                "Kaynak anahtarı türü değişti"
            );
            if col.integer {
                arrays.push(Box::new(ints))
            } else {
                arrays.push(Box::new(text))
            }
        }
        let params = target
            .iter()
            .map(param)
            .chain(arrays.iter().map(|a| a.as_ref()))
            .collect::<Vec<_>>();
        let Output::Table(table) = read_bound(tx, &self.stmt, keys, 1, &params)? else {
            unreachable!()
        };
        Ok(table)
    }
}
