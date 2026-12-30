//! Conservative SQL syntax paths, separate from database column metadata.
//! Never stringify whole expressions: they may contain private literal values.
use serde::Serialize;
use sqlparser::{
    ast::{
        Expr, FunctionArg, FunctionArgExpr, FunctionArguments, GroupByExpr, Ident, JoinConstraint,
        JoinOperator, NamedWindowDefinition, NamedWindowExpr, Query, SelectItem, SetExpr,
        SetOperator, SetQuantifier, Statement, TableAlias, TableFactor, WindowFrameBound,
        WindowType,
    },
    dialect::{Dialect, PostgreSqlDialect, SQLiteDialect},
    parser::Parser,
    tokenizer::Tokenizer,
};
use std::{collections::BTreeMap, rc::Rc};

#[derive(Clone, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Path {
    pub input: String,
    steps: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) role: Option<&'static str>,
    #[serde(skip)]
    pub combined: bool,
}

type Paths = Vec<Path>;
type Output = BTreeMap<String, Paths>;

#[derive(Serialize, Default)]
pub(crate) struct Formula {
    pub outputs: Output,
    pub controls: Paths,
    partial: bool,
    #[serde(skip)]
    pub has_union: bool,
}

#[derive(Clone)]
enum Relation {
    Base(String),
    Derived(Rc<Output>),
}
type Relations = BTreeMap<String, Relation>;
struct Scope<'a> {
    tables: Relations,
    ctes: &'a Relations,
    windows: &'a [NamedWindowDefinition],
    parent: Option<&'a Scope<'a>>,
}
impl Scope<'_> {
    fn lookup(&self, name: &str) -> Option<&Relation> {
        self.tables.get(name).or_else(|| self.parent?.lookup(name))
    }
}
fn dependency(mut paths: Paths, role: &'static str, label: &str) -> Option<Paths> {
    for path in &mut paths {
        path.role.get_or_insert(role);
    }
    step(paths, label)
}
fn bound(b: &WindowFrameBound) -> Option<&'static str> {
    use WindowFrameBound::*;
    Some(match b {
        CurrentRow => "CURRENT ROW",
        Preceding(None) => "UNBOUNDED PRECEDING",
        Following(None) => "UNBOUNDED FOLLOWING",
        Preceding(Some(e)) if matches!(**e, Expr::Value(_)) => "? PRECEDING",
        Following(Some(e)) if matches!(**e, Expr::Value(_)) => "? FOLLOWING",
        _ => return None,
    })
}
struct Analyzer {
    pg: bool,
    partial: bool,
    controls: Paths,
    budget: usize,
    has_union: bool,
}

fn step(mut paths: Paths, op: &str) -> Option<Paths> {
    if paths.len() > 64 {
        return None;
    }
    for p in &mut paths {
        if p.steps.len() >= 24 {
            return None;
        }
        p.steps.push(op.to_string());
    }
    Some(paths)
}
fn join(mut a: Paths, b: Paths) -> Option<Paths> {
    if a.len() + b.len() > 64 {
        return None;
    }
    a.extend(b);
    Some(a)
}
// Resolve symbolic feedback once per reachable field. This keeps paths
// finite for cycles, even when the data walk has thousands of iterations.
fn expand_feedback(paths: Paths, fields: &Output, stage: &str) -> Option<Paths> {
    let mut pending = paths;
    let mut seen = std::collections::BTreeSet::new();
    let mut out = vec![];
    while let Some(p) = pending.pop() {
        let Some(field) = p.input.strip_prefix('\0') else {
            out.push(p);
            if out.len() > 64 {
                return None;
            }
            continue;
        };
        if !seen.insert((field.to_string(), p.role)) {
            continue;
        }
        let sources = fields.get(field)?;
        // A level counter may depend exclusively on the iteration itself.
        if sources.iter().all(|s| s.input.starts_with('\0')) {
            out.push(Path {
                input: "*".into(),
                steps: p.steps.clone(),
                role: p.role,
                combined: true,
            });
        }
        for src in sources {
            let mut prior = src.clone();
            prior.role = p.role.or(src.role);
            prior.combined = true;
            prior.steps.push(format!("RECURSIVE {stage}.{field}"));
            prior.steps.extend(p.steps.iter().cloned());
            if prior.steps.len() > 24 || pending.len() >= 128 {
                return None;
            }
            pending.push(prior);
        }
    }
    out.sort();
    out.dedup();
    Some(out)
}
impl Analyzer {
    fn name(&self, id: &Ident) -> String {
        if self.pg && id.quote_style.is_some() {
            id.value.clone()
        } else {
            id.value.to_ascii_lowercase()
        }
    }

    fn column(&self, scope: &Scope, qualifier: Option<&Ident>, name: &Ident) -> Option<Paths> {
        let rel = if let Some(t) = qualifier {
            scope.lookup(&self.name(t))?
        } else if scope.tables.len() == 1 {
            let local = scope.tables.values().next()?;
            if scope.parent.is_some() && matches!(local, Relation::Base(_)) {
                return None;
            }
            local
        } else {
            return None;
        };
        match rel {
            Relation::Base(table) => Some(vec![Path {
                input: format!("{table}.{name}"),
                steps: vec![],
                role: None,
                combined: false,
            }]),
            Relation::Derived(fields) => fields.get(&self.name(name)).cloned(),
        }
    }
    fn expression(&mut self, scope: &Scope, e: &Expr) -> Option<Paths> {
        self.budget = self.budget.checked_sub(1)?;
        match e {
            Expr::Identifier(name) => self.column(scope, None, name),
            Expr::CompoundIdentifier(ids) if ids.len() == 2 => {
                self.column(scope, Some(&ids[0]), &ids[1])
            }
            Expr::Value(_) => Some(vec![]),
            Expr::Nested(x) => self.expression(scope, x),
            Expr::Cast { expr, .. } => step(self.expression(scope, expr)?, "CAST"),
            Expr::IsNull(x) | Expr::IsNotNull(x) => step(self.expression(scope, x)?, "NULL TEST"),
            Expr::UnaryOp { op, expr } => step(self.expression(scope, expr)?, &op.to_string()),
            Expr::BinaryOp { left, op, right } => {
                let paths = join(
                    self.expression(scope, left)?,
                    self.expression(scope, right)?,
                )?;
                step(paths, &op.to_string())
            }
            Expr::Case {
                operand,
                conditions,
                results,
                else_result,
            } => {
                let mut p = vec![];
                for c in operand.iter().map(|v| v.as_ref()).chain(conditions.iter()) {
                    p = join(p, step(self.expression(scope, c)?, "CASE WHEN")?)?;
                }
                for r in results.iter().chain(else_result.iter().map(|x| x.as_ref())) {
                    p = join(p, step(self.expression(scope, r)?, "CASE")?)?;
                }
                Some(p)
            }
            Expr::Subquery(q) => {
                let fields = self.query(q, scope.ctes, Some(&["scalar".into()]), Some(scope))?;
                step(fields.into_values().next()?, "SCALAR")
            }
            Expr::Exists { subquery, negated } => {
                let fields =
                    self.query(subquery, scope.ctes, Some(&["exists".into()]), Some(scope))?;
                let paths = fields.into_values().flatten().collect::<Vec<_>>();
                step(paths, if *negated { "NOT EXISTS" } else { "EXISTS" })
            }
            Expr::InSubquery {
                expr,
                subquery,
                negated,
            } => {
                let fields =
                    self.query(subquery, scope.ctes, Some(&["member".into()]), Some(scope))?;
                step(
                    join(self.expression(scope, expr)?, fields.into_values().next()?)?,
                    if *negated { "NOT IN" } else { "IN" },
                )
            }
            Expr::Function(f) if f.within_group.is_empty() => {
                let FunctionArguments::List(args) = &f.args else {
                    return None;
                };
                if !args.clauses.is_empty() {
                    return None;
                }
                let mut inputs = vec![];
                for arg in &args.args {
                    let FunctionArg::Unnamed(arg) = arg else {
                        return None;
                    };
                    match arg {
                        FunctionArgExpr::Expr(x) => {
                            inputs = join(inputs, self.expression(scope, x)?)?
                        }
                        FunctionArgExpr::Wildcard => inputs.push(Path {
                            input: "*".into(),
                            steps: vec![],
                            role: None,
                            combined: false,
                        }),
                        _ => return None,
                    }
                }
                if let Some(filter) = &f.filter {
                    inputs = join(inputs, step(self.expression(scope, filter)?, "FILTER")?)?;
                }
                let mut op = f.name.to_string().to_ascii_uppercase();
                if let Some(t) = &args.duplicate_treatment {
                    op.push(' ');
                    op.push_str(&t.to_string());
                }
                if let Some(over) = &f.over {
                    if args.args.is_empty() {
                        inputs.push(Path {
                            input: "*".into(),
                            steps: vec![],
                            role: None,
                            combined: false,
                        });
                    }
                    return self.window(scope, over, inputs, op);
                }
                step(inputs, &op)
            }
            _ => None,
        }
    }
    fn window(
        &mut self,
        scope: &Scope,
        over: &WindowType,
        mut inputs: Paths,
        mut op: String,
    ) -> Option<Paths> {
        let spec = match over {
            WindowType::WindowSpec(spec) => spec,
            WindowType::NamedWindow(id) => {
                let name = self.name(id);
                let def = scope.windows.iter().find(|d| self.name(&d.0) == name)?;
                let NamedWindowExpr::WindowSpec(spec) = &def.1 else {
                    return None;
                };
                spec
            }
        };
        if spec.window_name.is_some() {
            return None;
        }
        for expr in &spec.partition_by {
            inputs = join(
                inputs,
                dependency(self.expression(scope, expr)?, "partition", "PARTITION BY")?,
            )?;
        }
        for (position, item) in spec.order_by.iter().enumerate() {
            let mut label = if item.asc == Some(false) {
                "ORDER BY DESC"
            } else {
                "ORDER BY ASC"
            }
            .to_owned();
            if spec.order_by.len() > 1 {
                label.push_str(&format!(" [{}]", position + 1));
            }
            if let Some(first) = item.nulls_first {
                label.push_str(if first { " NULLS FIRST" } else { " NULLS LAST" });
            }
            inputs = join(
                inputs,
                dependency(self.expression(scope, &item.expr)?, "order", &label)?,
            )?;
        }
        op.push_str(" OVER");
        if let Some(frame) = &spec.window_frame {
            let start = bound(&frame.start_bound)?;
            let end = bound(
                frame
                    .end_bound
                    .as_ref()
                    .unwrap_or(&WindowFrameBound::CurrentRow),
            )?;
            op.push_str(&format!(" ({} {start} … {end})", frame.units));
        }
        step(inputs, &op)
    }
    fn control(&mut self, scope: &Scope, e: &Expr, kind: &str) {
        match self
            .expression(scope, e)
            .and_then(|paths| step(paths, kind))
        {
            Some(p) if self.controls.len() + p.len() <= 128 => self.controls.extend(p),
            _ => self.partial = true,
        }
    }
    fn relation(&mut self, t: &TableFactor, scope: &mut Scope) -> Option<()> {
        let (name, rel) = match t {
            TableFactor::Table {
                name,
                alias,
                args: None,
                ..
            } => {
                if alias.as_ref().is_some_and(|a| !a.columns.is_empty()) {
                    return None;
                }
                let label = self.name(name.0.last()?);
                let from_cte = if name.0.len() == 1 {
                    scope.ctes.get(&label).cloned()
                } else {
                    None
                };
                let rel = from_cte.unwrap_or_else(|| Relation::Base(name.to_string()));
                (
                    alias.as_ref().map(|a| self.name(&a.name)).unwrap_or(label),
                    rel,
                )
            }
            TableFactor::Derived {
                subquery,
                alias: Some(alias),
                lateral: false,
            } => {
                let name = self.name(&alias.name);
                let cols = self.aliases(alias);
                let outputs = self.query(subquery, scope.ctes, cols.as_deref(), scope.parent)?;
                let rel = self.derived(outputs, &name)?;
                (name, rel)
            }
            _ => return None,
        };
        if scope.tables.insert(name, rel).is_some() {
            return None;
        }
        Some(())
    }
    fn derived(&self, mut fields: Output, stage: &str) -> Option<Relation> {
        for (name, paths) in &mut fields {
            *paths = step(std::mem::take(paths), &format!("{stage}.{name}"))?;
        }
        Some(Relation::Derived(Rc::new(fields)))
    }

    fn aliases(&self, alias: &TableAlias) -> Option<Vec<String>> {
        (!alias.columns.is_empty())
            .then(|| alias.columns.iter().map(|c| self.name(&c.name)).collect())
    }
    fn labels(&self, mut body: &SetExpr) -> Option<Vec<String>> {
        // Compound query output names come from the first arm, in SELECT order.
        loop {
            match body {
                SetExpr::SetOperation { left, .. } => body = left,
                SetExpr::Query(q) => body = &q.body,
                SetExpr::Select(s) => {
                    return s
                        .projection
                        .iter()
                        .map(|item| {
                            Some(self.name(match item {
                                SelectItem::ExprWithAlias { alias, .. } => alias,
                                SelectItem::UnnamedExpr(Expr::Identifier(id)) => id,
                                SelectItem::UnnamedExpr(Expr::CompoundIdentifier(ids)) => {
                                    ids.last()?
                                }
                                _ => return None,
                            }))
                        })
                        .collect();
                }
                _ => return None,
            }
        }
    }
    fn query(
        &mut self,
        q: &Query,
        outer: &Relations,
        names: Option<&[String]>,
        parent: Option<&Scope>,
    ) -> Option<Output> {
        let mut ctes = outer.clone();
        if let Some(with) = &q.with {
            for def in &with.cte_tables {
                let name = self.name(&def.alias.name);
                let cols = self.aliases(&def.alias);
                let fields = if let Some(parts) =
                    crate::recursive::parts(&def.query, &def.alias.name, self.pg, with.recursive)
                {
                    let names = match cols {
                        Some(v) => v,
                        None => self.labels(parts.seed)?,
                    };
                    let symbols = names
                        .iter()
                        .map(|n| {
                            (
                                n.clone(),
                                vec![Path {
                                    input: format!("\0{n}"),
                                    steps: vec![],
                                    role: None,
                                    combined: true,
                                }],
                            )
                        })
                        .collect();
                    let mut inner = ctes.clone();
                    inner.insert(name.clone(), Relation::Derived(Rc::new(symbols)));
                    let start = self.controls.len();
                    let raw = self.query(&def.query, &inner, Some(&names), parent)?;
                    let controls = self.controls.split_off(start);
                    self.controls
                        .extend(expand_feedback(controls, &raw, &name)?);
                    let mut fields = Output::new();
                    for (k, v) in &raw {
                        fields.insert(k.clone(), expand_feedback(v.clone(), &raw, &name)?);
                    }
                    fields
                } else {
                    self.query(&def.query, &ctes, cols.as_deref(), parent)?
                };
                let source = self.derived(fields, &name)?;
                ctes.insert(name, source);
            }
        }
        let labels;
        let names = match names {
            Some(n) => n,
            None => {
                labels = self.labels(&q.body)?;
                &labels
            }
        };
        self.body(&q.body, &ctes, names, parent, 0)
    }

    fn body(
        &mut self,
        body: &SetExpr,
        ctes: &Relations,
        names: &[String],
        parent: Option<&Scope>,
        depth: usize,
    ) -> Option<Output> {
        if depth >= 24 {
            return None;
        }
        if let Some(tree) = crate::focus::sqlite_set_tree(body, self.pg) {
            return self.body(&tree, ctes, names, parent, depth + 1);
        }
        let s = match body {
            SetExpr::Query(q) => return self.query(q, ctes, Some(names), parent),
            SetExpr::SetOperation {
                op,
                set_quantifier,
                left,
                right,
            } => {
                let suffix = match set_quantifier {
                    SetQuantifier::All => " ALL",
                    SetQuantifier::None | SetQuantifier::Distinct => "",
                    _ => return None,
                };
                self.has_union = true;
                let mut arms = Vec::new();
                for (i, branch) in [left, right].into_iter().enumerate() {
                    let start = self.controls.len();
                    let mut fields = self.body(branch, ctes, names, parent, depth + 1)?;
                    let label = format!("{op}{suffix} [{}]", i + 1);
                    for paths in fields.values_mut() {
                        *paths = step(std::mem::take(paths), &label)?;
                        for path in paths {
                            path.combined = true;
                            if i == 1 && path.role.is_none() {
                                path.role = match op {
                                    SetOperator::Except => Some("exclusion"),
                                    SetOperator::Intersect => Some("membership"),
                                    SetOperator::Union => None,
                                };
                            }
                        }
                    }
                    for p in &mut self.controls[start..] {
                        if p.steps.len() >= 24 {
                            return None;
                        }
                        p.steps.push(label.clone());
                    }
                    arms.push(fields);
                }
                // Never claim complete lineage from just the arm that resolved.
                let mut b = arms.pop()?;
                let mut result = Output::new();
                for (label, a) in arms.pop()? {
                    if let Some(other) = b.remove(&label) {
                        result.insert(label, join(a, other)?);
                    }
                }
                return Some(result);
            }
            SetExpr::Select(s) => s,
            _ => return None,
        };
        if names.len() != s.projection.len() {
            return None;
        }
        let mut scope = Scope {
            tables: Relations::new(),
            ctes,
            windows: &s.named_window,
            parent,
        };
        for t in &s.from {
            self.relation(&t.relation, &mut scope)?;
            for j in &t.joins {
                self.relation(&j.relation, &mut scope)?;
                match &j.join_operator {
                    JoinOperator::Inner(on)
                    | JoinOperator::LeftOuter(on)
                    | JoinOperator::RightOuter(on)
                    | JoinOperator::FullOuter(on) => {
                        if let JoinConstraint::On(expr) = on {
                            self.control(&scope, expr, "JOIN")
                        } else {
                            self.partial = true
                        }
                    }
                    JoinOperator::CrossJoin => {}
                    _ => return None,
                }
            }
        }
        if let Some(cond) = &s.selection {
            self.control(&scope, cond, "WHERE")
        }
        match &s.group_by {
            GroupByExpr::Expressions(exprs, mods) if mods.is_empty() => {
                for expr in exprs {
                    // An alias can shadow a source name. Without schema binding do not guess.
                    let alias_ref = matches!(expr,Expr::Identifier(id) if s.projection.iter().any(|p|
                        matches!(p,SelectItem::ExprWithAlias{expr:e,alias} if self.name(alias)==self.name(id) && e!=expr)));
                    if matches!(expr, Expr::Value(_)) || alias_ref {
                        self.partial = true;
                    } else {
                        self.control(&scope, expr, "GROUP BY");
                    }
                }
            }
            _ => self.partial = true,
        }
        if let Some(cond) = &s.having {
            self.control(&scope, cond, "HAVING")
        }
        let mut result = Output::new();
        for (i, item) in s.projection.iter().enumerate() {
            let e = match item {
                SelectItem::UnnamedExpr(x) | SelectItem::ExprWithAlias { expr: x, .. } => x,
                _ => return None,
            };
            let label = names[i].clone();
            let Some(mut paths) = self.expression(&scope, e) else {
                self.partial = true;
                continue;
            };
            paths.sort();
            paths.dedup();
            if result.insert(label, paths).is_some() {
                return None;
            }
        }
        Some(result)
    }
}

// When the optional syntax analysis fails (e.g. SELECT *), a single
// SQLite metadata origin still cannot describe both arms of a UNION.
pub(crate) fn possible_union(sql: &str) -> bool {
    if !["union", "except", "intersect"].iter().any(|op| {
        sql.as_bytes()
            .windows(op.len())
            .any(|s| s.eq_ignore_ascii_case(op.as_bytes()))
    }) {
        return false;
    }
    sql.len()>16384 || Tokenizer::new(&SQLiteDialect{},sql).tokenize().map_or(true, |tokens|
        tokens.iter().any(|t| matches!(t,sqlparser::tokenizer::Token::Word(w) if matches!(w.keyword,sqlparser::keywords::Keyword::UNION | sqlparser::keywords::Keyword::EXCEPT | sqlparser::keywords::Keyword::INTERSECT))))
}

pub(crate) fn parse(sql: &str, columns: Vec<String>, pg: bool) -> Option<Formula> {
    if sql.len() > 16384 {
        return None;
    }
    let dialect: &dyn Dialect = if pg {
        &PostgreSqlDialect {}
    } else {
        &SQLiteDialect {}
    };
    let tokens = Tokenizer::new(dialect, sql).tokenize().ok()?;
    if tokens.len() > 512 {
        return None;
    }
    let statements = Parser::new(dialect)
        .with_recursion_limit(32)
        .with_tokens(tokens)
        .parse_statements()
        .ok()?;
    let [Statement::Query(q)] = statements.as_slice() else {
        return None;
    };
    let mut a = Analyzer {
        pg,
        partial: false,
        controls: vec![],
        budget: 512,
        has_union: false,
    };
    let outputs = a.query(q, &Relations::new(), Some(&columns), None)?;
    a.controls.sort();
    a.controls.dedup();
    Some(Formula {
        outputs,
        controls: a.controls,
        partial: a.partial,
        has_union: a.has_union,
    })
}
