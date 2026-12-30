//! Project a replacement value for one key without changing a database row.
//! Preserve column order, names and integer widths, including self-joins.
use super::*;

pub(super) struct EditContext<'a> {
    pub shapes: &'a [Shape],
    pub tables: &'a BTreeMap<String, Relation>,
    pub keys: &'a [String],
    pub base: [&'a Table; 2],
    pub max_rows: usize,
}

impl EditContext<'_> {
    pub fn measure(
        &self,
        tx: &mut Transaction<'_>,
        spec: &str,
        sources: &[Source],
        graph: &mut Lineage,
    ) -> Result<()> {
        let (name, values) = spec
            .split_once('=')
            .context("--vary tablo.sütun=1,2 olmalı")?;
        let (relation, field) = name
            .rsplit_once('.')
            .context("--vary tablo.sütun=1,2 olmalı")?;
        let values = values
            .split(',')
            .map(str::parse::<i64>)
            .collect::<Result<BTreeSet<_>, _>>()?;
        ensure!(
            (1..=8).contains(&values.len()),
            "En çok 8 alternatif tamsayı desteklenir"
        );
        let table = self
            .tables
            .get(relation)
            .or_else(|| self.tables.values().find(|t| t.name == relation))
            .context("Değişken tablo sorguda bulunamadı")?;
        ensure!(
            !table.keys.iter().any(|k| k == field),
            "Kaynak anahtarı değiştirilemez"
        );
        let cols=tx.query("SELECT attname::text,atttypid::int,attgenerated::text FROM pg_catalog.pg_attribute
            WHERE attrelid=pg_catalog.to_regclass($1::text) AND attnum>0 AND NOT attisdropped ORDER BY attnum",&[&table.name])?;
        let mut names = vec![];
        let mut cast = None;
        for col in cols {
            let n: String = col.try_get(0)?;
            ensure!(
                col.try_get::<_, String>(2)?.is_empty(),
                "Üretilen sütunlu tabloda değer benzetimi desteklenmiyor"
            );
            if n == field {
                cast = match col.try_get::<_, i32>(1)? {
                    20 => Some("bigint"),
                    21 => Some("smallint"),
                    23 => Some("integer"),
                    _ => None,
                };
            }
            names.push(n);
        }
        let cast = cast.context("Değişken sütun smallint, integer veya bigint olmalı")?;
        let mut matched = false;
        for (idx, source) in sources
            .iter()
            .enumerate()
            .filter(|(_, s)| s.name == table.name)
        {
            matched = true;
            let condition = source
                .keys
                .iter()
                .zip(&source.id)
                .enumerate()
                .map(|(i, (key, v))| format!("{} = {}", quote(key), parameter(v, i + 1)))
                .collect::<Vec<_>>()
                .join(" AND ");
            let args = source.id.iter().map(param).collect::<Vec<_>>();
            let old: i64 = tx
                .query_one(
                    &format!(
                        "SELECT {}::bigint FROM {} WHERE {condition}",
                        quote(field),
                        table.name
                    ),
                    &args,
                )?
                .try_get(0)
                .context("Değişken değer NULL olamaz")?;
            let fields = names
                .iter()
                .map(|name| {
                    let n = quote(name);
                    if name == field {
                        format!(
                            "CASE WHEN {condition} THEN ${}::bigint::{cast} ELSE {n} END AS {n}",
                            args.len() + 1
                        )
                    } else {
                        n
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            let mut statements = vec![];
            for shape in self.shapes {
                let mut sql = shape.sql.clone();
                let mut touched = false;
                for input in shape
                    .inputs
                    .iter()
                    .rev()
                    .filter(|i| self.tables[&i.relation].name == table.name)
                {
                    let alias = if input.explicit_alias {
                        String::new()
                    } else {
                        format!(" AS {}", input.alias)
                    };
                    sql.replace_range(
                        input.span.clone(),
                        &format!("(SELECT {fields} FROM {}){alias}", table.name),
                    );
                    touched = true;
                }
                statements.push(if touched {
                    Some(tx.prepare(&sql)?)
                } else {
                    None
                });
            }
            for &value in std::iter::once(&old).chain(values.iter().filter(|&&v| v != old)) {
                let mut bindings = args.clone();
                bindings.push(&value);
                let mut read = |side: usize| -> Result<Option<Table>> {
                    let Some(stmt) = &statements[side] else {
                        return Ok(None);
                    };
                    let Output::Table(t) =
                        read_bound(tx, stmt, self.keys, self.max_rows, &bindings)?
                    else {
                        unreachable!()
                    };
                    Ok(Some(t))
                };
                let a = read(0)?;
                let b = read(1)?;
                let changed = [
                    a.as_ref().unwrap_or(self.base[0]),
                    b.as_ref().unwrap_or(self.base[1]),
                ];
                if value == old {
                    ensure!(
                        changed == self.base,
                        "Başlangıç değeriyle yeniden okuma eşleşmedi"
                    );
                } else {
                    graph.impact(idx, Some((field, value)), self.base, Some(changed))?;
                }
            }
        }
        ensure!(matched, "Değişken tabloya ait aday seçilmedi");
        Ok(())
    }
}
