//! Adaptive group exclusions. A negative probe is not evidence of independence.
//! Only the subsequent bounded search can certify a minimum on the shortlist.
use super::{Cell, Json, Lineage, Result, Selection, Source, Table, value};
use serde::Serialize;
use std::cmp::Reverse;
use std::ops::Range;

#[derive(Serialize)]
pub(super) struct Report {
    method: &'static str,
    pool: usize,
    retained: usize,
    budget: usize,
    probes: usize,
    rejected: usize,
    resolved_signals: usize,
    narrowed: bool,
}

impl Selection {
    pub(crate) fn screening(&self) -> bool {
        self.candidate_pool.is_some()
    }
}

// Prefer a change in the discrepancy to a common movement of both outputs.
// Keep equal numeric gaps invariant even if the values themselves move.
#[derive(Clone, PartialEq)]
enum Signal {
    Gap(i128),
    Other([Option<Json>; 2]),
}

type Signals = Option<Vec<Signal>>;
fn observe(cells: &[Cell], pair: [&Table; 2]) -> Signals {
    Some(
        cells
            .iter()
            .map(|cell| {
                let v = pair.map(|t| value(t, &cell.id, &cell.column));
                match v.map(|val| val.and_then(Json::as_i64)) {
                    [Some(a), Some(b)] => Signal::Gap(i128::from(b) - i128::from(a)),
                    _ => Signal::Other(v.map(|x| x.cloned())),
                }
            })
            .collect(),
    )
}

type Rank = (usize, u128);
fn score(a: &Signals, b: &Signals) -> Rank {
    let (Some(a), Some(b)) = (a, b) else {
        return (0, 0);
    };
    let mut result = (0, 0);
    for (x, y) in a.iter().zip(b) {
        if x == y {
            continue;
        }
        match (x, y) {
            (Signal::Gap(x), Signal::Gap(y)) => {
                result.0 += 1;
                result.1 += x.abs_diff(*y);
            }
            // Losing the row on both sides is not by itself a useful signal.
            (_, Signal::Other([None, None])) | (Signal::Other([None, None]), _) => {}
            _ => result.0 += 1,
        }
    }
    result
}

struct Block {
    range: Range<usize>,
    // Interactions may be visible only with the sibling already excluded.
    context: Vec<Range<usize>>,
    before: Signals,
    after: Signals,
    rank: Rank,
}
impl Block {
    fn child(
        &self,
        range: Range<usize>,
        sibling: Range<usize>,
        alone: &Signals,
        other: &Signals,
    ) -> Self {
        let direct = score(&self.before, alone);
        let conditional = score(other, &self.after);
        let mut context = self.context.clone();
        let (before, after, rank) = if conditional > direct {
            context.push(sibling);
            (other.clone(), self.after.clone(), conditional)
        } else {
            (self.before.clone(), alone.clone(), direct)
        };
        Self {
            range,
            context,
            before,
            after,
            rank,
        }
    }
}

impl Lineage {
    pub(crate) fn narrow(
        &mut self,
        rows: &mut Vec<Source>,
        keep: usize,
        prioritized: &mut usize,
        base: [&Table; 2],
        mut run: impl FnMut(&[&Source]) -> Result<Option<[Table; 2]>>,
    ) -> Result<()> {
        let pool = rows.len();
        let mut report = Report {
            method: "paired_group_exclusion",
            pool,
            retained: pool.min(keep),
            budget: self.screen_budget,
            probes: 0,
            rejected: 0,
            resolved_signals: 0,
            narrowed: pool > keep,
        };
        if pool <= keep {
            self.screening = Some(report);
            return Ok(());
        }
        let mut probes = 0;
        let mut probe = |context: &[Range<usize>], range: Range<usize>| -> Result<Signals> {
            let group = context
                .iter()
                .cloned()
                .chain([range])
                .flatten()
                .map(|i| &rows[i])
                .collect::<Vec<_>>();
            let response = run(&group)?;
            if response.is_none() {
                report.rejected += 1;
            }
            Ok(response.and_then(|pair| observe(&self.cells, pair.each_ref())))
        };
        let before = observe(&self.cells, base);
        let after = probe(&[], 0..pool)?;
        probes += 1;
        let mut blocks = vec![Block {
            range: 0..pool,
            context: vec![],
            rank: score(&before, &after),
            before,
            after,
        }];
        while probes + 2 <= report.budget {
            let Some((index, _)) = blocks
                .iter()
                .enumerate()
                .filter(|(_, b)| b.range.len() > 1)
                .max_by_key(|(_, b)| (b.rank, b.range.len(), Reverse(b.range.start)))
            else {
                break;
            };
            let parent = blocks.swap_remove(index);
            let mid = parent.range.start + parent.range.len() / 2;
            let l = parent.range.start..mid;
            let r = mid..parent.range.end;
            let left = probe(&parent.context, l.clone())?;
            let right = probe(&parent.context, r.clone())?;
            probes += 2;
            blocks.push(parent.child(l.clone(), r.clone(), &left, &right));
            blocks.push(parent.child(r, l, &right, &left));
            if blocks
                .iter()
                .filter(|b| b.range.len() == 1 && b.rank.0 > 0)
                .count()
                >= keep
                && blocks.iter().all(|b| b.range.len() == 1 || b.rank.0 == 0)
            {
                break;
            }
        }
        report.probes = probes;
        report.resolved_signals = blocks
            .iter()
            .filter(|b| b.range.len() == 1 && b.rank.0 > 0)
            .count();
        blocks.sort_by_key(|b| (Reverse(b.rank), b.range.len(), b.range.start));
        // Round-robin over unresolved blocks so one large group cannot take all slots.
        let mut ids = Vec::with_capacity(keep);
        while ids.len() < keep {
            for b in &mut blocks {
                if let Some(i) = b.range.next() {
                    ids.push(i)
                }
                if ids.len() == keep {
                    break;
                }
            }
        }
        *prioritized = ids.iter().filter(|&&i| i < *prioritized).count();
        *rows = ids.into_iter().map(|i| rows[i].clone()).collect();
        self.screening = Some(report);
        Ok(())
    }
}
