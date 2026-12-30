//! Compile an auxiliary read-only query. Forward relations contain user columns
//! only. Demand flows back by matching tuples, so DISTINCT/UNION never see PKs.
use super::{Input, label, offset, parameter};
use crate::{audit::quote, engine::Key};
use sqlparser::{
    ast::{
        Expr, FunctionArguments, GroupByExpr, Ident, JoinConstraint, JoinOperator, NamedWindowExpr,
        Query, Select, SelectItem, SetExpr, SetOperator, SetQuantifier, TableAlias, TableFactor,
        WindowFrameBound, WindowType,
    },
    dialect::{Dialect, PostgreSqlDialect, SQLiteDialect},
    parser::Parser,
    tokenizer::{Token, Tokenizer},
};
use std::collections::{BTreeMap, BTreeSet};

type Scope = BTreeMap<String, usize>;
struct Link {
    alias: String,
    child: Option<usize>,
    leaf: Option<usize>,
}
struct Frame {
    partition: Option<String>,
    column: usize,
    extra: Vec<String>,
    inverse: String,
}
struct Project {
    fields: Vec<String>,
    references: Vec<BTreeSet<String>>,
    from: String,
    tail: String,
    groups: Vec<String>,
    links: Vec<Link>,
    frames: Vec<Frame>,
    grouped: bool,
}
struct Stage {
    set: Option<SetOperator>,
    names: Vec<String>,
    sql: String,
    arms: Vec<usize>,
    project: Option<Project>,
    feedback: Option<String>,
}
pub(super) struct Graph {
    stages: Vec<Stage>,
    filters: Vec<String>,
    selects: usize,
    pg: bool,
}
fn list(v: impl Iterator<Item = String>) -> String {
    v.collect::<Vec<_>>().join(", ")
}
fn name(id: &Ident, pg: bool) -> String {
    if pg {
        label(id, true)
    } else {
        id.value.to_ascii_lowercase()
    }
}
fn aliases(a: &TableAlias, pg: bool) -> Option<Vec<String>> {
    (!a.columns.is_empty()).then(|| a.columns.iter().map(|c| name(&c.name, pg)).collect())
}
fn projection(item: &SelectItem) -> Option<(&Expr, Option<&Ident>)> {
    match item {
        SelectItem::ExprWithAlias { expr, alias } => Some((expr, Some(alias))),
        SelectItem::UnnamedExpr(e) => Some((e, None)),
        _ => None,
    }
}
fn direct(e: &Expr) -> Option<&Ident> {
    match e {
        Expr::Identifier(id) => Some(id),
        Expr::CompoundIdentifier(ids) => ids.last(),
        _ => None,
    }
}
fn opposite(bound: &WindowFrameBound) -> Option<String> {
    use WindowFrameBound::*;
    Some(match bound {
        CurrentRow => "CURRENT ROW".into(),
        Preceding(None) => "UNBOUNDED FOLLOWING".into(),
        Following(None) => "UNBOUNDED PRECEDING".into(),
        Preceding(Some(n)) if matches!(**n, Expr::Value(_)) => format!("{n} FOLLOWING"),
        Following(Some(n)) if matches!(**n, Expr::Value(_)) => format!("{n} PRECEDING"),
        _ => return None,
    })
}
// If row j is in row i's frame, row i is in the reflected frame of j.
// Keep partition, direction, peer semantics and NULL placement in the engine.
fn frame(s: &Select, func: &sqlparser::ast::Function, col: usize, pg: bool) -> Option<Frame> {
    let spec = match func.over.as_ref()? {
        WindowType::WindowSpec(spec) => spec,
        WindowType::NamedWindow(id) => {
            let def = s
                .named_window
                .iter()
                .find(|d| name(&d.0, pg) == name(id, pg))?;
            let NamedWindowExpr::WindowSpec(spec) = &def.1 else {
                return None;
            };
            spec
        }
    };
    if spec.window_name.is_some() {
        return None;
    }
    let mut extra = vec![];
    let mut parts = vec![];
    let mut order = vec![];
    for (i, e) in spec.partition_by.iter().enumerate() {
        let field = format!("__sw_p{col}_{i}");
        extra.push(format!("{e} AS {field}"));
        parts.push(field);
    }
    for (i, item) in spec.order_by.iter().enumerate() {
        let field = format!("__sw_o{col}_{i}");
        extra.push(format!("{} AS {field}", item.expr));
        let mut resolved = item.clone();
        resolved.expr = Expr::Identifier(Ident::new(field));
        order.push(resolved.to_string());
    }
    let mut inverse = String::new();
    if !parts.is_empty() {
        inverse.push_str(&format!("PARTITION BY {} ", parts.join(", ")));
    }
    if !order.is_empty() {
        inverse.push_str(&format!("ORDER BY {} ", order.join(", ")));
    }
    let function = func.name.0.last()?.value.to_ascii_uppercase();
    let bounds = match function.as_str() {
        "LAG" | "LEAD" => {
            let FunctionArguments::List(args) = &func.args else {
                return None;
            };
            let n = args
                .args
                .get(1)
                .map(ToString::to_string)
                .unwrap_or("1".into())
                .parse::<i64>()
                .ok()?;
            // Removing an intervening row can shift the referenced offset.
            if n < 0 {
                return None;
            }
            if function == "LAG" {
                format!("ROWS BETWEEN CURRENT ROW AND {n} FOLLOWING")
            } else {
                format!("ROWS BETWEEN {n} PRECEDING AND CURRENT ROW")
            }
        }
        "ROW_NUMBER" | "DENSE_RANK" | "RANK" => {
            "RANGE BETWEEN CURRENT ROW AND UNBOUNDED FOLLOWING".into()
        }
        "CUME_DIST" | "NTILE" | "PERCENT_RANK" => {
            "ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING".into()
        }
        _ => {
            if let Some(f) = &spec.window_frame {
                let end = f
                    .end_bound
                    .as_ref()
                    .unwrap_or(&WindowFrameBound::CurrentRow);
                format!(
                    "{} BETWEEN {} AND {}",
                    f.units,
                    opposite(end)?,
                    opposite(&f.start_bound)?
                )
            } else {
                "RANGE BETWEEN CURRENT ROW AND UNBOUNDED FOLLOWING".into()
            }
        }
    };
    inverse.push_str(&bounds);
    Some(Frame {
        partition: match spec.partition_by.as_slice() {
            [e] => direct(e).map(|id| name(id, pg)),
            _ => None,
        },
        column: col,
        extra,
        inverse,
    })
}
struct Builder<'a> {
    sql: &'a str,
    pg: bool,
    stages: Vec<Stage>,
    inputs: Vec<Input>,
    selects: usize,
}
impl Builder<'_> {
    fn query(&mut self, q: &Query, outer: &Scope, cols: Option<Vec<String>>) -> Option<usize> {
        if !q.locks.is_empty() || q.limit.is_some() || q.offset.is_some() || q.fetch.is_some() {
            return None;
        }
        let mut scope = outer.clone();
        if let Some(with) = &q.with {
            for cte in &with.cte_tables {
                let key = name(&cte.alias.name, self.pg);
                let labels = aliases(&cte.alias, self.pg);
                let start = self.inputs.len();
                let stage = if let Some(parts) =
                    crate::recursive::parts(&cte.query, &cte.alias.name, self.pg, with.recursive)
                {
                    let q = &cte.query;
                    if q.with.is_some()
                        || q.limit.is_some()
                        || q.offset.is_some()
                        || q.order_by.is_some()
                        || q.fetch.is_some()
                        || !q.locks.is_empty()
                    {
                        return None;
                    }
                    self.recursion(parts, &scope, &key, labels)?
                } else {
                    self.query(&cte.query, &scope, labels)?
                };
                // A forward or unsupported cyclic reference must not become a
                // physical input for exclusion, even if a similarly named table exists.
                if with.recursive
                    && self.inputs[start..].iter().any(|input| {
                        !input.qualified
                            && with.cte_tables.iter().any(|d| {
                                name(&d.alias.name, self.pg)
                                    == if self.pg {
                                        input.table.clone()
                                    } else {
                                        input.table.to_ascii_lowercase()
                                    }
                            })
                    })
                {
                    return None;
                }
                scope.insert(key, stage);
            }
        }
        self.body(&q.body, &scope, cols)
    }

    fn recursion(
        &mut self,
        parts: crate::recursive::Parts<'_>,
        scope: &Scope,
        key: &str,
        cols: Option<Vec<String>>,
    ) -> Option<usize> {
        let seed = self.body(parts.seed, scope, cols)?;
        let names = self.stages[seed].names.clone();
        let step_index = self.stages.len();
        let root = step_index + 1;
        if root >= 32 || parts.step.distinct.is_some() {
            return None;
        }
        let mut inner = scope.clone();
        inner.insert(key.to_owned(), root);
        let step = self.project(parts.step, &inner, Some(names.clone()))?;
        let p = step.project.as_ref()?;
        if self.stages.len() != step_index || p.grouped || !p.frames.is_empty() {
            return None;
        }
        let feedback = p
            .links
            .iter()
            .find(|l| l.child == Some(root))?
            .alias
            .clone();
        let all = if parts.all { " ALL" } else { "" };
        let sql = format!("SELECT * FROM __sw_s{seed} UNION{all} {}", step.sql);
        self.stages.push(step);
        self.stages.push(Stage {
            set: Some(SetOperator::Union),
            names,
            sql,
            arms: vec![seed, step_index],
            project: None,
            feedback: Some(feedback),
        });
        Some(root)
    }
    fn body(&mut self, body: &SetExpr, scope: &Scope, cols: Option<Vec<String>>) -> Option<usize> {
        if let Some(tree) = super::sqlite_set_tree(body, self.pg) {
            return self.body(&tree, scope, cols);
        }
        let stage = match body {
            SetExpr::Query(q) => return self.query(q, scope, cols),
            SetExpr::Select(s) => self.project(s, scope, cols)?,
            SetExpr::SetOperation {
                op,
                set_quantifier,
                left,
                right,
            } => {
                let all = match set_quantifier {
                    SetQuantifier::All => " ALL",
                    SetQuantifier::Distinct | SetQuantifier::None => "",
                    _ => return None,
                };
                let a = self.body(left, scope, cols)?;
                let names = self.stages[a].names.clone();
                let b = self.body(right, scope, Some(names.clone()))?;
                Stage {
                    set: Some(*op),
                    names,
                    sql: format!("SELECT * FROM __sw_s{a} {op}{all} SELECT * FROM __sw_s{b}"),
                    arms: vec![a, b],
                    project: None,
                    feedback: None,
                }
            }
            _ => return None,
        };
        if self.stages.len() >= 32 {
            return None;
        }
        self.stages.push(stage);
        Some(self.stages.len() - 1)
    }
    fn relation(&mut self, t: &mut TableFactor, scope: &Scope) -> Option<Link> {
        let (alias, child) = match t {
            TableFactor::Table {
                name: table,
                alias,
                args: None,
                ..
            } => {
                if table.0.len() > 2 || alias.as_ref().is_some_and(|a| !a.columns.is_empty()) {
                    return None;
                }
                let last = table.0.last()?;
                let id = alias.as_ref().map(|a| &a.name).unwrap_or(last).to_string();
                let child = if table.0.len() == 1 {
                    scope.get(&name(last, self.pg)).copied()
                } else {
                    None
                };
                if let Some(index) = child {
                    (id, index)
                } else {
                    let span = offset(self.sql, table.0.first()?.span.start)?
                        ..offset(self.sql, last.span.end)?;
                    let relation = table.to_string();
                    if self.pg && self.sql.get(span.clone())? != relation {
                        return None;
                    }
                    let leaf = span.start;
                    self.inputs.push(Input {
                        qualified: table.0.len() > 1,
                        table: label(last, self.pg),
                        relation,
                        alias: id.clone(),
                        explicit_alias: alias.is_some(),
                        span,
                    });
                    return Some(Link {
                        alias: id,
                        child: None,
                        leaf: Some(leaf),
                    });
                }
            }
            TableFactor::Derived {
                lateral: false,
                subquery,
                alias: Some(a),
            } => (
                a.name.to_string(),
                self.query(subquery, scope, aliases(a, self.pg))?,
            ),
            _ => return None,
        };
        let rewritten = format!("__sw_s{child} AS {alias}");
        let dialect: &dyn Dialect = if self.pg {
            &PostgreSqlDialect {}
        } else {
            &SQLiteDialect {}
        };
        *t = Parser::new(dialect)
            .try_with_sql(&rewritten)
            .ok()?
            .parse_table_factor()
            .ok()?;
        Some(Link {
            alias,
            child: Some(child),
            leaf: None,
        })
    }
    fn project(&mut self, s: &Select, scope: &Scope, cols: Option<Vec<String>>) -> Option<Stage> {
        if s.into.is_some()
            || s.qualify.is_some()
            || s.top.is_some()
            || cols.as_ref().is_some_and(|c| c.len() != s.projection.len())
        {
            return None;
        }
        self.selects += 1;
        let mut tables = s.from.clone();
        let mut links = vec![];
        for group in &mut tables {
            links.push(self.relation(&mut group.relation, scope)?);
            for j in &mut group.joins {
                match &j.join_operator {
                    JoinOperator::Inner(JoinConstraint::On(_) | JoinConstraint::Using(_))
                    | JoinOperator::LeftOuter(JoinConstraint::On(_) | JoinConstraint::Using(_))
                    | JoinOperator::RightOuter(JoinConstraint::On(_) | JoinConstraint::Using(_))
                    | JoinOperator::FullOuter(JoinConstraint::On(_) | JoinConstraint::Using(_))
                    | JoinOperator::CrossJoin => {}
                    _ => return None,
                }
                links.push(self.relation(&mut j.relation, scope)?);
            }
        }
        let from = if tables.is_empty() {
            if s.selection.is_some() {
                return None;
            }
            String::new()
        } else {
            format!(
                " FROM {}{}",
                list(tables.iter().map(ToString::to_string)),
                s.selection
                    .as_ref()
                    .map(|e| format!(" WHERE {e}"))
                    .unwrap_or_default()
            )
        };
        let GroupByExpr::Expressions(by, mods) = &s.group_by else {
            return None;
        };
        if !mods.is_empty() {
            return None;
        }
        let mut groups = Vec::new();
        for e in by {
            if matches!(e, Expr::Value(_)) {
                return None;
            }
            groups.push(e.to_string());
        }
        let mut names = vec![];
        let mut fields = vec![];
        let mut references = vec![];
        let dialect: &dyn Dialect = if self.pg {
            &PostgreSqlDialect {}
        } else {
            &SQLiteDialect {}
        };
        let mut frames = vec![];
        let mut grouped = !groups.is_empty() || s.having.is_some();
        for (i, item) in s.projection.iter().enumerate() {
            let (e, alias) = projection(item)?;
            let output = if let Some(names) = &cols {
                names[i].clone()
            } else {
                name(alias.or_else(|| direct(e))?, self.pg)
            };
            if names.contains(&output) {
                return None;
            }
            let mut inner = e;
            while let Expr::Cast { expr, .. } | Expr::Nested(expr) = inner {
                inner = expr;
            }
            if let Expr::Function(func) = inner {
                if func.over.is_some() {
                    frames.push(frame(s, func, i, self.pg)?);
                } else if matches!(
                    func.name.0.last()?.value.to_ascii_uppercase().as_str(),
                    "SUM"
                        | "MIN"
                        | "MAX"
                        | "COUNT"
                        | "AVG"
                        | "TOTAL"
                        | "STRING_AGG"
                        | "GROUP_CONCAT"
                ) {
                    grouped = true;
                }
            }
            let tokens = Tokenizer::new(dialect, &e.to_string()).tokenize().ok()?;
            references.push(
                tokens
                    .into_iter()
                    .filter_map(|t| match t {
                        Token::Word(w) => Some(if self.pg && w.quote_style.is_some() {
                            w.value
                        } else {
                            w.value.to_ascii_lowercase()
                        }),
                        _ => None,
                    })
                    .collect(),
            );
            fields.push(format!("{e} AS {}", quote(&output)));
            names.push(output);
        }

        let mut tail = from.clone();
        if !groups.is_empty() {
            tail.push_str(&format!(" GROUP BY {}", groups.join(", ")));
        }
        if let Some(e) = &s.having {
            tail.push_str(&format!(" HAVING {e}"));
        }
        if !s.named_window.is_empty() {
            tail.push_str(&format!(
                " WINDOW {}",
                list(s.named_window.iter().map(ToString::to_string))
            ));
        }
        let distinct = s
            .distinct
            .as_ref()
            .map(|d| format!("{d} "))
            .unwrap_or_default();
        if !distinct.is_empty() && distinct.trim() != "DISTINCT" {
            return None;
        }
        let sql = format!("SELECT {distinct}{}{tail}", fields.join(", "));
        let project = Project {
            fields,
            references,
            from,
            tail,
            groups,
            links,
            frames,
            grouped,
        };
        Some(Stage {
            set: None,
            names,
            sql,
            arms: vec![],
            project: Some(project),
            feedback: None,
        })
    }
}
fn same(names: &[String], a: &str, b: &str, pg: bool) -> String {
    names
        .iter()
        .map(|name| {
            let k = quote(name);
            // PostgreSQL array equality keeps two NULL elements equal and
            // permits a hash join. SQLite can index IS NOT DISTINCT FROM.
            if pg {
                format!("ARRAY[{a}.{k}] = ARRAY[{b}.{k}]")
            } else {
                format!("{a}.{k} IS NOT DISTINCT FROM {b}.{k}")
            }
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}
pub(super) struct Partition {
    pub method: &'static str,
    pub predicate: String,
    pub has_where: bool,
    from: String,
}

impl Graph {
    // Only discard complete partitions. In particular a predicate on the
    // ordered column would lose predecessors or change a HAVING result.
    pub(super) fn partition(
        &self,
        q: &Query,
        input: &Input,
        keys: &[String],
        focus: &[Key],
    ) -> Option<Partition> {
        let [stage] = self.stages.as_slice() else {
            return None;
        };
        let SetExpr::Select(s) = q.body.as_ref() else {
            return None;
        };
        let [table] = s.from.as_slice() else {
            return None;
        };
        if !table.joins.is_empty() || q.with.is_some() || s.distinct.is_some() || keys.is_empty() {
            return None;
        }
        let p = stage.project.as_ref()?;
        let partition = p.frames.first()?.partition.as_ref()?;
        if p.frames
            .iter()
            .any(|f| f.partition.as_ref() != Some(partition))
        {
            return None;
        }
        let GroupByExpr::Expressions(by, _) = &s.group_by else {
            return None;
        };
        let groups = by
            .iter()
            .map(|e| Some(name(direct(e)?, self.pg)))
            .collect::<Option<BTreeSet<_>>>()?;
        if !groups.contains(partition) {
            return None;
        }
        let mut lookup = vec![];
        let mut direct_filter = None;
        for (i, key) in keys.iter().enumerate() {
            let idx = stage.names.iter().position(|n| {
                if self.pg {
                    n == key
                } else {
                    n.eq_ignore_ascii_case(key)
                }
            })?;
            let field = name(direct(projection(&s.projection[idx])?.0)?, self.pg);
            if !groups.contains(&field) {
                return None;
            }
            let arg = if self.pg {
                parameter(&focus[i], i + 1)
            } else {
                format!("?{}", i + 1)
            };
            let term = format!("{} = {arg}", quote(&field));
            if &field == partition {
                direct_filter = Some(term.clone())
            }
            lookup.push(term);
        }
        let (method, predicate) = if let Some(term) = direct_filter {
            ("key", term)
        } else {
            // The key may occur in several partitions. Keep every match and
            // the NULL partition (IN alone would silently drop NULL peers).
            // Ignoring WHERE here is conservative, including during replay.
            let col = quote(partition);
            (
                "lookup",
                format!(
                    "{col} IN (SELECT {col} FROM {} WHERE {}) OR {col} IS NULL",
                    input.relation,
                    lookup.join(" AND ")
                ),
            )
        };
        let mut from = format!(" FROM {table} WHERE ({predicate})");
        if let Some(cond) = &s.selection {
            from.push_str(&format!(" AND ({cond})"))
        }
        Some(Partition {
            method,
            predicate,
            from,
            has_where: s.selection.is_some(),
        })
    }
    pub(super) fn restrict(&mut self, plan: &Partition) {
        let stage = &mut self.stages[0];
        let p = stage.project.as_mut().expect("single projection");
        // The forward query, inverse frame and expansion to physical keys
        // must see exactly the same groups.
        stage.sql.truncate(stage.sql.len() - p.tail.len());
        p.tail.replace_range(..p.from.len(), &plan.from);
        p.from.clone_from(&plan.from);
        stage.sql.push_str(&p.tail);
    }
    pub(super) fn build(
        sql: &str,
        q: &Query,
        keys: &[String],
        focus: &[Key],
        pg: bool,
        selects: usize,
        overs: usize,
    ) -> Option<(Self, Vec<Input>)> {
        if sql.to_ascii_lowercase().contains("__sw_") || selects > 24 {
            return None;
        }
        let mut b = Builder {
            sql,
            pg,
            stages: vec![],
            inputs: vec![],
            selects: 0,
        };
        let root = b.query(q, &Scope::new(), None)?;
        if b.selects != selects || b.inputs.is_empty() || b.inputs.len() > 16 {
            return None;
        }
        // A window nested inside an unsupported expression must not silently
        // degrade into equality on the current row.
        if b.stages
            .iter()
            .filter_map(|s| s.project.as_ref())
            .map(|p| p.frames.len())
            .sum::<usize>()
            != overs
        {
            return None;
        }
        let mut filters = vec![];
        for (i, k) in keys.iter().enumerate() {
            let idx = b.stages[root].names.iter().position(|n| {
                if pg {
                    n == k
                } else {
                    n.eq_ignore_ascii_case(k)
                }
            })?;
            let param = if pg {
                parameter(&focus[i], i + 1)
            } else {
                format!("?{}", i + 1)
            };
            filters.push(format!("{} = {param}", quote(&b.stages[root].names[idx])));
        }
        b.inputs.sort_by_key(|input| input.span.start);
        Some((
            Self {
                stages: b.stages,
                filters,
                selects,
                pg,
            },
            b.inputs,
        ))
    }
    pub(super) fn stats(&self) -> [usize; 5] {
        [
            self.selects,
            self.set_count(SetOperator::Union),
            self.stages
                .iter()
                .filter_map(|s| s.project.as_ref())
                .map(|p| p.frames.len())
                .sum(),
            self.stages.iter().filter(|s| s.feedback.is_some()).count(),
            self.stages
                .iter()
                .filter_map(|s| s.project.as_ref())
                .filter(|p| p.grouped && !p.frames.is_empty())
                .count(),
        ]
    }
    pub(super) fn set_count(&self, op: SetOperator) -> usize {
        self.stages
            .iter()
            .filter(|s| s.set.as_ref() == Some(&op))
            .count()
    }
    pub(super) fn candidates(
        &self,
        target: &Input,
        keys: &[String],
        limit: usize,
        column: Option<&str>,
    ) -> String {
        let mut ctes = self
            .stages
            .iter()
            .enumerate()
            // The recursive term is emitted inline in its UNION. Defining it
            // again as a CTE would introduce a forward reference.
            .filter(|(i, _)| self.stages.get(i + 1).is_none_or(|s| s.feedback.is_none()))
            .map(|(i, s)| format!("__sw_s{i} AS ({})", s.sql))
            .collect::<Vec<_>>();
        let root = self.stages.len() - 1;
        let mut needs = vec![Vec::<String>::new(); self.stages.len()];
        let mut wanted = vec![BTreeSet::<String>::new(); self.stages.len()];
        if let Some(col) = column {
            wanted[root].insert(if self.pg {
                col.into()
            } else {
                col.to_ascii_lowercase()
            });
        }
        // An EXCEPT may suppress the requested tuple. Start from its left
        // side, then match *all* columns in both arms, including NULLs.
        let mut seed = root;
        while self.stages[seed].set == Some(SetOperator::Except) {
            seed = self.stages[seed].arms[0];
        }
        needs[root].push(format!(
            "SELECT * FROM __sw_s{seed} WHERE {}",
            self.filters.join(" AND ")
        ));
        let mut found = vec![];
        for (i, s) in self.stages.iter().enumerate().rev() {
            if needs[i].is_empty() {
                continue;
            }
            if let Some(alias) = &s.feedback {
                // Reconstruct transitions between complete projected tuples.
                // The reverse walk always uses UNION so a cycle or a diamond
                // cannot repeatedly enqueue an already visited predecessor.
                let step = self.stages[i - 1].project.as_ref().expect("recursive term");
                let prev = list(
                    s.names
                        .iter()
                        .enumerate()
                        .map(|(k, n)| format!("{alias}.{} AS __sw_parent{k}", quote(n))),
                );
                let parents = list((0..s.names.len()).map(|k| format!("t.__sw_parent{k}")));
                let condition = same(&s.names, "t", "n", self.pg);
                ctes.push(format!(
                    "__sw_links{i} AS MATERIALIZED (SELECT {}, {prev}{})",
                    step.fields.join(", "),
                    step.from
                ));
                ctes.push(format!("__sw_seed{i} AS ({})", needs[i].join(" UNION ")));
                ctes.push(format!("__sw_n{i} AS (SELECT * FROM __sw_seed{i} UNION SELECT {parents} FROM __sw_n{i} n JOIN __sw_links{i} t ON {condition})"));
            } else {
                ctes.push(format!(
                    "__sw_n{i} AS MATERIALIZED ({})",
                    needs[i].join(" UNION ")
                ));
            }
            let selected = wanted[i].clone();
            let Some(p) = &s.project else {
                for &child in &s.arms {
                    needs[child].push(format!("SELECT * FROM __sw_n{i}"));
                    wanted[child].extend(selected.clone());
                }
                continue;
            };
            let mut payload = Vec::new();
            for (j, link) in p.links.iter().enumerate() {
                if link.child.is_some_and(|child| child > i) {
                    continue;
                }
                let names = if let Some(child) = link.child {
                    &self.stages[child].names
                } else if link.leaf == Some(target.span.start) {
                    keys
                } else {
                    continue;
                };
                let mut outputs = vec![];
                for (k, n) in names.iter().enumerate() {
                    payload.push(format!("{}.{} AS __sw_f{j}_{k}", link.alias, quote(n)));
                    outputs.push(format!("__sw_f{j}_{k} AS {}", quote(n)));
                }
                let feed = format!("SELECT {} FROM __sw_e{i}", outputs.join(", "));
                if let Some(child) = link.child {
                    needs[child].push(feed);
                    // A direct alias carries the selected window through projections.
                    for (idx, _) in s
                        .names
                        .iter()
                        .enumerate()
                        .filter(|(_, n)| selected.contains(*n))
                    {
                        for field in names {
                            if p.references[idx].contains(field) {
                                wanted[child].insert(field.clone());
                            }
                        }
                    }
                } else {
                    found.push(feed);
                }
            }
            if payload.is_empty() {
                continue;
            }
            let by_tuple = same(&s.names, "x", "n", self.pg);
            // De-duplicate demand before joining so a repeated request cannot
            // change the number or position of rows in a window.
            let matching = format!(
                "(SELECT DISTINCT n.*, 1 AS __sw_present FROM __sw_n{i} n) n ON {by_tuple}"
            );
            let visible = p.fields.join(", ");
            let refs = payload.join(", ");
            let group_names = (0..p.groups.len())
                .map(|k| format!("__sw_g{k}"))
                .collect::<Vec<_>>();
            let group_fields = p
                .groups
                .iter()
                .zip(&group_names)
                .map(|(e, n)| format!(", {e} AS {n}"))
                .collect::<String>();
            // A grouped window runs over one row per surviving group. Keep
            // physical keys outside this SELECT to avoid changing granularity.
            let carried = if p.grouped {
                group_fields.clone()
            } else {
                format!(", {refs}")
            };
            let frames = p
                .frames
                .iter()
                .filter(|f| selected.is_empty() || selected.contains(&s.names[f.column]))
                .collect::<Vec<_>>();
            let extra = frames
                .iter()
                .flat_map(|f| &f.extra)
                .map(|e| format!(", {e}"))
                .collect::<String>();
            ctes.push(format!("__sw_m{i} AS (SELECT x.*, COALESCE(n.__sw_present,0) AS __sw_hit FROM (SELECT {visible}{carried}{extra}{}) x LEFT JOIN {matching})",p.tail));
            let mut test = "__sw_hit = 1".to_owned();
            let mut markers = String::new();
            // A sliding sum can subtract departing hits. MAX may rescan the
            // remaining partition for every row of an unbounded suffix.
            for f in frames {
                markers.push_str(&format!(
                    ", SUM(__sw_hit) OVER ({}) AS __sw_w{}",
                    f.inverse, f.column
                ));
                test.push_str(&format!(" OR __sw_w{} > 0", f.column));
            }
            let selected_rows =
                format!("SELECT * FROM (SELECT m.*{markers} FROM __sw_m{i} m) flags WHERE {test}");
            if p.grouped {
                let condition = if group_names.is_empty() {
                    "TRUE".to_string()
                } else {
                    same(&group_names, "x", "m", self.pg)
                };
                ctes.push(format!("__sw_groups{i} AS MATERIALIZED ({selected_rows})"));
                ctes.push(format!("__sw_e{i} AS (SELECT m.* FROM (SELECT {refs}{group_fields}{}) m WHERE EXISTS (SELECT 1 FROM __sw_groups{i} x WHERE {condition}))",p.from));
            } else {
                ctes.push(format!("__sw_e{i} AS ({selected_rows})"));
            }
        }
        let present = keys
            .iter()
            .map(|k| format!("{} IS NOT NULL", quote(k)))
            .collect::<Vec<_>>()
            .join(" AND ");
        let fields = list(keys.iter().map(|k| quote(k)));
        let hits = if found.is_empty() {
            // Keep bound parameters for an unused CTE while returning no candidates.
            format!(
                "SELECT {} FROM __sw_n{root} WHERE 1=0",
                list(keys.iter().map(|k| format!("NULL AS {}", quote(k))))
            )
        } else {
            found.join(" UNION ALL ")
        };
        format!(
            "WITH RECURSIVE {} SELECT DISTINCT {fields} FROM ({hits}) src WHERE {present} ORDER BY {fields} LIMIT {limit}",
            ctes.join(", ")
        )
    }
}
