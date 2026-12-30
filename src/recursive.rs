//! Recognize a linear recursive UNION. Never treat the recursive reference
//! as a physical table. Identifier folding follows the selected SQL dialect.
use sqlparser::ast::{Ident, Query, Select, SetExpr, SetOperator, SetQuantifier, TableFactor};

pub(crate) struct Parts<'a> {
    pub seed: &'a SetExpr,
    pub step: &'a Select,
    pub all: bool,
}

pub(crate) fn parts<'a>(q: &'a Query, id: &Ident, pg: bool, recursive: bool) -> Option<Parts<'a>> {
    // A PostgreSQL WITH item can read a real table of the same name.
    // SQLite permits recursive WITH items without the RECURSIVE keyword.
    if pg && !recursive {
        return None;
    }
    let SetExpr::SetOperation {
        op: SetOperator::Union,
        left,
        right,
        set_quantifier,
    } = q.body.as_ref()
    else {
        return None;
    };
    let SetExpr::Select(step) = right.as_ref() else {
        return None;
    };
    let fold = |i: &Ident| {
        if pg && i.quote_style.is_some() {
            i.value.clone()
        } else {
            i.value.to_ascii_lowercase()
        }
    };
    let key = fold(id);
    let refs = step.from.iter()
        .flat_map(|g| std::iter::once(&g.relation).chain(g.joins.iter().map(|j| &j.relation)))
        .filter(|t| {
            matches!(t, TableFactor::Table { name, .. } if name.0.len() == 1 && fold(&name.0[0]) == key)
        })
        .count();
    if refs != 1 {
        return None;
    }
    let all = match set_quantifier {
        SetQuantifier::All => true,
        SetQuantifier::Distinct | SetQuantifier::None => false,
        _ => return None,
    };
    Some(Parts {
        seed: left,
        step,
        all,
    })
}
