//! Candidate keys guide measurement. Only replay establishes observed effects.
#[path = "correlated.rs"]
mod correlated;
#[path = "stages.rs"]
mod stages;
use crate::{
    audit::{Source, quote},
    engine::Key,
};
use sqlparser::{
    ast::{Expr, Ident, SelectItem, SetExpr, Statement, TableFactor},
    dialect::{Dialect, PostgreSqlDialect, SQLiteDialect},
    keywords::Keyword,
    parser::Parser,
    tokenizer::{Location, Token, Tokenizer},
};
use std::{collections::BTreeSet, ops::Range};

pub(crate) struct Input {
    pub(crate) qualified: bool,
    pub table: String,
    pub relation: String,
    pub alias: String,
    pub explicit_alias: bool,
    pub span: Range<usize>,
}
pub(crate) struct Shape {
    pub original_len: usize,
    correlations: std::collections::BTreeMap<usize, String>,
    pub inputs: Vec<Input>,
    pub sql: String,
    pub partition_filter: Option<&'static str>,
    from: String,
    predicates: Vec<String>,
    graph: Option<stages::Graph>,
}
fn offset(s: &str, at: Location) -> Option<usize> {
    let start = if at.line == 1 {
        0
    } else {
        s.match_indices('\n')
            .nth(at.line.checked_sub(2)? as usize)?
            .0
            + 1
    };
    let col = at.column.checked_sub(1)? as usize;
    let line = s[start..].split('\n').next()?;
    Some(
        start
            + line
                .char_indices()
                .map(|(i, _)| i)
                .chain([line.len()])
                .nth(col)?,
    )
}
fn label(id: &Ident, pg: bool) -> String {
    if pg && id.quote_style.is_none() {
        id.value.to_ascii_lowercase()
    } else {
        id.value.clone()
    }
}
// sqlparser gives INTERSECT higher priority, whereas SQLite groups compound
// SELECTs from the left. A parenthesized Query remains an opaque operand.
pub(crate) fn sqlite_set_tree(body: &SetExpr, pg: bool) -> Option<SetExpr> {
    if pg {
        return None;
    }
    let SetExpr::SetOperation {
        op,
        set_quantifier,
        left,
        right,
    } = body
    else {
        return None;
    };
    let SetExpr::SetOperation {
        op: next,
        set_quantifier: quant,
        left: b,
        right: c,
    } = right.as_ref()
    else {
        return None;
    };
    Some(SetExpr::SetOperation {
        op: *next,
        set_quantifier: *quant,
        left: Box::new(SetExpr::SetOperation {
            op: *op,
            set_quantifier: *set_quantifier,
            left: left.clone(),
            right: b.clone(),
        }),
        right: c.clone(),
    })
}
pub(crate) fn parameter(value: &Key, position: usize) -> String {
    let cast = match value {
        Key::Text(_) => "text",
        Key::Integer(_) => "bigint",
    };
    format!("${position}::{cast}")
}
impl Shape {
    pub fn parse(sql: &str, keys: &[String], focus: &[Key], pg: bool) -> Option<Self> {
        if sql.len() > 16384 || keys.len() != focus.len() {
            return None;
        }
        let dialect: &dyn Dialect = if pg {
            &PostgreSqlDialect {}
        } else {
            &SQLiteDialect {}
        };
        let tokens = Tokenizer::new(dialect, sql).tokenize_with_location().ok()?;
        if tokens.len() > 512 {
            return None;
        }
        let count = |kw: Keyword| {
            tokens
                .iter()
                .filter(|t| matches!(&t.token,Token::Word(w) if w.keyword==kw))
                .count()
        };
        let selects = count(Keyword::SELECT);
        let overs = count(Keyword::OVER);
        let unique_offset = |kw| {
            let mut hits = tokens
                .iter()
                .filter(|t| matches!(&t.token,Token::Word(w) if w.keyword==kw));
            let pos = hits.next()?.span.start;
            hits.next().is_none().then(|| offset(sql, pos)).flatten()
        };
        let group_at = unique_offset(Keyword::GROUP);
        let where_at = unique_offset(Keyword::WHERE);
        let end = tokens
            .iter()
            .find(|t| matches!(t.token, Token::SemiColon))
            .map_or(Some(sql.len()), |t| offset(sql, t.span.start))?;
        let stmts = Parser::new(dialect)
            .with_recursion_limit(32)
            .with_tokens_with_locations(tokens)
            .parse_statements()
            .ok()?;
        let [Statement::Query(q)] = stmts.as_slice() else {
            return None;
        };
        if selects > 1 || overs > 0 || q.with.is_some() {
            let Some((mut graph, inputs)) =
                stages::Graph::build(sql, q, keys, focus, pg, selects, overs)
            else {
                if overs != 0 {
                    return None;
                }
                return correlated::parse(&sql[..end], q, keys, focus, pg, selects);
            };
            let mut sql = sql[..end].to_owned();
            let partition_filter = group_at.and_then(|group| {
                let [input] = inputs.as_slice() else {
                    return None;
                };
                if group < input.span.end || group >= end {
                    return None;
                }
                let plan = graph.partition(q, input, keys, focus)?;
                // Insert after FROM so original relation spans remain valid
                // for PostgreSQL exclusion. Preserve WHERE precedence.
                if plan.has_where {
                    let start = where_at? + "WHERE".len();
                    if start >= group || start <= input.span.end {
                        return None;
                    }
                    sql.insert_str(group, "\n) ");
                    sql.insert_str(start, &format!(" ({}) AND (", plan.predicate));
                } else {
                    sql.insert_str(group, &format!(" WHERE ({}) ", plan.predicate));
                }
                graph.restrict(&plan);
                Some(plan.method)
            });
            return Some(Self {
                original_len: end,
                correlations: Default::default(),
                inputs,
                sql,
                partition_filter,
                graph: Some(graph),
                from: String::new(),
                predicates: vec![],
            });
        }
        if !q.locks.is_empty() {
            return None;
        }
        let SetExpr::Select(select) = q.body.as_ref() else {
            return None;
        };
        if select.into.is_some() || select.from.is_empty() {
            return None;
        }
        let mut predicates = Vec::new();
        if let Some(cond) = &select.selection {
            predicates.push(format!("({cond})"));
        }
        for (i, key) in keys.iter().enumerate() {
            let expr = select.projection.iter().find_map(|item| {
                let (expr, alias) = match item {
                    SelectItem::UnnamedExpr(x) => (x, None),
                    SelectItem::ExprWithAlias { expr, alias } => (expr, Some(alias)),
                    _ => return None,
                };
                let id = match expr {
                    Expr::Value(_) if alias.is_some() => alias?,
                    Expr::Identifier(id) => id,
                    Expr::CompoundIdentifier(ids) if ids.len() == 2 => ids.last()?,
                    _ => return None,
                };
                (label(alias.unwrap_or(id), pg) == *key).then_some(expr)
            })?;
            let param = if pg {
                parameter(&focus[i], i + 1)
            } else {
                format!("?{}", i + 1)
            };
            predicates.push(format!("({expr}) = {param}"));
        }
        let mut inputs = vec![];
        for group in &select.from {
            for table in
                std::iter::once(&group.relation).chain(group.joins.iter().map(|j| &j.relation))
            {
                let TableFactor::Table {
                    name,
                    alias,
                    args: None,
                    ..
                } = table
                else {
                    return None;
                };
                if name.0.len() > 2 || alias.as_ref().is_some_and(|a| !a.columns.is_empty()) {
                    return None;
                }
                let last = name.0.last()?;
                let span = offset(sql, name.0.first()?.span.start)?..offset(sql, last.span.end)?;
                let relation = name.to_string();
                if pg && sql.get(span.clone())? != relation {
                    return None;
                }
                let qualifier = alias.as_ref().map(|a| &a.name).unwrap_or(last);
                inputs.push(Input {
                    qualified: name.0.len() > 1,
                    table: label(last, pg),
                    relation,
                    span,
                    alias: qualifier.to_string(),
                    explicit_alias: alias.is_some(),
                });
            }
        }
        if inputs.len() > 16 {
            return None;
        }
        let from = select
            .from
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        Some(Self {
            original_len: end,
            correlations: Default::default(),
            inputs,
            sql: sql[..end].to_owned(),
            partition_filter: None,
            from,
            predicates,
            graph: None,
        })
    }
    pub fn filtered(&self, keys: &[String], focus: &[Key], pg: bool) -> String {
        let filters = keys
            .iter()
            .zip(focus)
            .enumerate()
            .map(|(i, (name, v))| {
                let arg = if pg {
                    parameter(v, i + 1)
                } else {
                    format!("?{}", i + 1)
                };
                format!("sw_result.{} = {arg}", quote(name))
            })
            .collect::<Vec<_>>();
        format!(
            "SELECT * FROM (\n{}\n) AS sw_result WHERE {}",
            self.sql,
            filters.join(" AND ")
        )
    }
    pub fn stats(&self) -> [usize; 5] {
        self.graph.as_ref().map_or(
            [1 + self.correlations.len(), 0, 0, 0, 0],
            stages::Graph::stats,
        )
    }
    pub fn extra_stats(&self) -> [usize; 3] {
        use sqlparser::ast::SetOperator;
        let count = |op| self.graph.as_ref().map_or(0, |g| g.set_count(op));
        [
            count(SetOperator::Intersect),
            count(SetOperator::Except),
            self.correlations.len(),
        ]
    }
    pub fn candidates(
        &self,
        input: &Input,
        keys: &[String],
        limit: usize,
        columns: &[&str],
    ) -> String {
        if let Some(g) = &self.graph {
            return g.candidates(input, keys, limit, columns);
        }
        let fields = keys
            .iter()
            .map(|k| format!("{}.{}", input.alias, quote(k)))
            .collect::<Vec<_>>();
        let present = fields
            .iter()
            .map(|k| format!("{k} IS NOT NULL"))
            .collect::<Vec<_>>()
            .join(" AND ");
        let fields = fields.join(", ");
        format!(
            "SELECT DISTINCT {fields} FROM {} WHERE {} AND {present} ORDER BY {fields} LIMIT {limit}",
            self.correlations
                .get(&input.span.start)
                .unwrap_or(&self.from),
            self.predicates.join(" AND ")
        )
    }
}

// Alternate between query sides and tables. Repeated IDs in joins and
// self-joins must occupy a single slot in the intervention mask.
pub(crate) fn select(groups: Vec<Vec<Source>>, limit: usize) -> (Vec<Source>, bool) {
    let mut groups = groups.into_iter().map(Vec::into_iter).collect::<Vec<_>>();
    let mut seen = BTreeSet::new();
    let mut rows = Vec::new();
    loop {
        let start = rows.len();
        for group in &mut groups {
            if let Some(source) = group.find(|r| seen.insert((r.name.clone(), r.id.clone()))) {
                if rows.len() == limit {
                    return (rows, true);
                }
                rows.push(source);
            }
        }
        if rows.len() == start {
            return (rows, false);
        }
    }
}
