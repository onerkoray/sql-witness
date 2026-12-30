//! Candidate joins for direct one-level correlations. The original query is
//! used for every measurement, including negative predicates and aggregates.
use super::{Input, Shape, label, offset, parameter};
use crate::{audit::quote, engine::Key};
use sqlparser::ast::{
    BinaryOperator, Expr, FunctionArg, FunctionArgExpr, FunctionArguments, GroupByExpr, Query,
    Select, SelectItem, SetExpr, TableFactor,
};
use std::collections::BTreeMap;

fn simple(q: &Query) -> Option<&Select> {
    let SetExpr::Select(s) = q.body.as_ref() else {
        return None;
    };
    if q.with.is_some()
        || q.limit.is_some()
        || q.offset.is_some()
        || q.fetch.is_some()
        || !q.locks.is_empty()
        || s.into.is_some()
        || s.having.is_some()
        || s.qualify.is_some()
        || !matches!(&s.group_by,GroupByExpr::Expressions(xs,mods) if xs.is_empty() && mods.is_empty())
        || s.from.len() != 1
        || !s.from[0].joins.is_empty()
    {
        return None;
    }
    Some(s)
}

fn table(s: &Select, sql: &str, pg: bool) -> Option<Input> {
    let TableFactor::Table {
        name,
        alias,
        args: None,
        ..
    } = &s.from[0].relation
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
    Some(Input {
        qualified: name.0.len() > 1,
        table: label(last, pg),
        relation,
        alias: alias.as_ref().map(|a| &a.name).unwrap_or(last).to_string(),
        explicit_alias: alias.is_some(),
        span,
    })
}

fn item(col: &SelectItem) -> Option<(&Expr, Option<&sqlparser::ast::Ident>)> {
    match col {
        SelectItem::ExprWithAlias { expr, alias } => Some((expr, Some(alias))),
        SelectItem::UnnamedExpr(e) => Some((e, None)),
        _ => None,
    }
}

// Flattening an ambiguous bare column into a join could silently change its
// binding. Require qualified names in predicates shared between both scopes.
fn qualified(e: &Expr) -> bool {
    match e {
        Expr::CompoundIdentifier(ids) => ids.len() == 2,
        Expr::Value(_) => true,
        Expr::IsNull(e)
        | Expr::IsNotNull(e)
        | Expr::Nested(e)
        | Expr::UnaryOp { expr: e, .. }
        | Expr::Cast { expr: e, .. } => qualified(e),
        Expr::BinaryOp { left, right, .. } => qualified(left) && qualified(right),
        _ => false,
    }
}

#[derive(Default)]
struct Probes<'a> {
    inner: Vec<(&'a Query, Option<(&'a Expr, bool)>)>,
    filters: Vec<String>,
}
impl<'a> Probes<'a> {
    fn visit(&mut self, e: &'a Expr, filter: bool) -> Option<()> {
        match e {
            Expr::Nested(x) => return self.visit(x, filter),
            Expr::BinaryOp {
                left,
                op: BinaryOperator::And,
                right,
            } if filter => {
                self.visit(left, true)?;
                self.visit(right, true)?;
            }
            Expr::Subquery(q) if !filter => self.inner.push((q, None)),
            Expr::Exists { subquery, .. } => self.inner.push((subquery, None)),
            Expr::InSubquery {
                expr,
                subquery,
                negated,
            } if qualified(expr) => self.inner.push((subquery, Some((expr, *negated)))),
            Expr::Cast { expr, .. }
            | Expr::UnaryOp { expr, .. }
            | Expr::IsNull(expr)
            | Expr::IsNotNull(expr)
                if !filter =>
            {
                self.visit(expr, false)?
            }
            Expr::Function(f) if !filter => {
                let FunctionArguments::List(args) = &f.args else {
                    return None;
                };
                for arg in &args.args {
                    if let FunctionArg::Unnamed(FunctionArgExpr::Expr(x)) = arg {
                        self.visit(x, false)?;
                    }
                }
            }
            Expr::BinaryOp { left, right, .. } if !filter || !qualified(e) => {
                self.visit(left, false)?;
                self.visit(right, false)?;
            }
            _ if filter => {
                if !qualified(e) {
                    return None;
                }
                self.filters.push(format!("({e})"));
            }
            _ => {}
        }
        Some(())
    }
}

pub(super) fn parse(
    sql: &str,
    q: &Query,
    keys: &[String],
    focus: &[Key],
    pg: bool,
    selects: usize,
) -> Option<Shape> {
    if !(2..=16).contains(&selects) {
        return None;
    }
    let s = simple(q)?;
    let outer = table(s, sql, pg)?;
    let mut probes = Probes::default();
    for col in &s.projection {
        probes.visit(item(col)?.0, false)?
    }
    if let Some(cond) = &s.selection {
        probes.visit(cond, true)?
    }
    if probes.inner.len() + 1 != selects {
        return None;
    }
    for (i, key) in keys.iter().enumerate() {
        let field = s.projection.iter().find_map(|col| {
            let (expr, alias) = item(col)?;
            let id = match expr {
                Expr::Identifier(id) => id,
                Expr::CompoundIdentifier(ids) if ids.len() == 2 => ids.last()?,
                _ => return None,
            };
            (label(alias.unwrap_or(id), pg) == *key).then_some(id)
        })?;
        let arg = if pg {
            parameter(&focus[i], i + 1)
        } else {
            format!("?{}", i + 1)
        };
        probes.filters.push(format!(
            "{}.{} = {arg}",
            outer.alias,
            quote(&label(field, pg))
        ));
    }
    let from = s.from[0].to_string();
    let mut correlations = BTreeMap::new();
    let mut inputs = vec![];
    for (inner, membership) in probes.inner {
        let sub = simple(inner)?;
        let input = table(sub, sql, pg)?;
        if input.alias.eq_ignore_ascii_case(&outer.alias) {
            return None;
        }
        let mut terms = vec![];
        if let Some(cond) = &sub.selection {
            if !qualified(cond) {
                return None;
            }
            terms.push(format!("({cond})"));
        }
        if let Some((test, negated)) = membership {
            let [col] = sub.projection.as_slice() else {
                return None;
            };
            let (e, _) = item(col)?;
            if !qualified(e) {
                return None;
            }
            terms.push(if negated {
                format!("(({test}) = ({e}) OR ({e}) IS NULL OR ({test}) IS NULL)")
            } else {
                format!("(({test}) = ({e}))")
            });
        }
        if terms.is_empty() {
            return None;
        }
        correlations.insert(
            input.span.start,
            format!("{from} JOIN {} ON {}", sub.from[0], terms.join(" AND ")),
        );
        inputs.push(input);
    }
    inputs.push(outer);
    inputs.sort_by_key(|i| i.span.start);
    Some(Shape {
        original_len: sql.len(),
        sql: sql.to_owned(),
        inputs,
        from,
        correlations,
        predicates: probes.filters,
        partition_filter: None,
        graph: None,
    })
}
