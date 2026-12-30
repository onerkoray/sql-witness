//! Counterfactuals on a fixed database snapshot. Each bit denotes an excluded
//! source. The empty mask is the observed pair, not an extra SQL execution.
use super::{Cell, Json, Observation, Table, observation, value};
use anyhow::{Result, ensure};
use serde::Serialize;
#[path = "sampling.rs"]
mod sampling;
pub(super) use sampling::Sampling;

type Pair = [Option<Json>; 2];
const MAX_TIES: usize = 100;

fn read(cell: &Cell, tables: [&Table; 2]) -> Pair {
    tables.map(|t| value(t, &cell.id, &cell.column).cloned())
}

pub(super) fn delta(old: Option<&Json>, new: Option<&Json>) -> Option<String> {
    let (a, b) = (old?, new?);
    if let (Some(x), Some(y)) = (a.as_i64(), b.as_i64()) {
        return Some((i128::from(y) - i128::from(x)).to_string());
    }
    let diff = b.as_f64()? - a.as_f64()?;
    diff.is_finite().then(|| diff.to_string())
}

fn gap(pair: &Pair) -> Option<String> {
    delta(pair[0].as_ref(), pair[1].as_ref())
}
fn fraction(value: i128, denominator: i128) -> String {
    let (mut a, mut b) = (value.abs(), denominator);
    while b != 0 {
        (a, b) = (b, a % b)
    }
    if a == denominator {
        (value / a).to_string()
    } else {
        format!("{}/{}", value / a, denominator / a)
    }
}

#[derive(Serialize)]
struct Outcome {
    result: [Observation; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    delta: Option<[Option<String>; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gap: Option<String>,
}
impl Outcome {
    fn new(base: &Pair, new: &Pair, show: bool) -> Self {
        Self {
            result: new.each_ref().map(|v| observation(v.as_ref(), show)),
            delta: show.then(|| std::array::from_fn(|i| delta(base[i].as_ref(), new[i].as_ref()))),
            gap: if show { gap(new) } else { None },
        }
    }
}

#[derive(Serialize)]
struct Solution {
    sources: Vec<usize>,
    #[serde(flatten)]
    outcome: Outcome,
}

#[derive(Serialize)]
struct Contribution {
    source: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    estimate: Option<sampling::Estimate>,
    direct: Option<Outcome>,
    // A valid contingency plus this source reaches the goal. Removing the
    // contingency alone must itself be valid and must not reach the goal.
    pivotal_size: Option<u32>,
    responsibility: Option<String>,
    contingency: Option<Vec<usize>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    shapley: Option<[String; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gap_share: Option<String>,
}

#[derive(Serialize)]
pub(super) struct Explanation {
    column: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    sampling: Option<sampling::Summary>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    additional: Vec<Explanation>,
    goal: &'static str,
    scope: &'static str,
    pub status: &'static str,
    pub minimum_size: Option<u32>,
    pub minimum_count: usize,
    ties_complete: bool,
    ties_truncated: bool,
    pub examined: usize,
    pub rejected: usize,
    space: usize,
    budget: usize,
    pub exhaustive: bool,
    replayed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    baseline_gap: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    residual_gap: Option<String>,
    pub attribution: &'static str,
    solutions: Vec<Solution>,
    records: Vec<Contribution>,
}

#[derive(Clone, Copy)]
struct Test {
    hit: bool,
    amounts: [Option<i64>; 2],
}
impl Test {
    fn new(pair: &Pair, equalize: bool) -> Self {
        // Dropping both rows or converting both amounts to NULL does not
        // explain a discrepancy between two observed values.
        let hit = if equalize {
            pair[0] == pair[1] && pair[0].as_ref().is_some_and(|v| !v.is_null())
        } else {
            pair[0] != pair[1]
        };
        Self {
            hit,
            amounts: pair.each_ref().map(|v| v.as_ref().and_then(Json::as_i64)),
        }
    }
}

pub(super) struct Study {
    column: String,
    sampled: Option<sampling::ResultSet>,
    pub budget: usize,
    base: Pair,
    equalize: bool,
    show: bool,
    tests: Vec<Option<Test>>,
    direct: Vec<Option<Outcome>>,
    examined: usize,
    rejected: usize,
    minimum: Option<u32>,
    count: usize,
    solutions: Vec<Solution>,
    first: Option<(u32, Pair)>,
    replayed: bool,
}

fn members(mask: u32) -> Vec<usize> {
    (0..16).filter(|i| mask & (1 << i) != 0).collect()
}

// A mask has to satisfy every target in the *same* SQL execution.
// Intersecting independently minimal sets loses larger joint solutions.
pub(super) fn record_all(
    studies: &mut [Study],
    cells: &[Cell],
    mask: u32,
    changed: Option<[&Table; 2]>,
) {
    if studies.first().is_none_or(|s| s.examined >= s.budget) {
        return;
    }
    let Some(tables) = changed else {
        for s in studies {
            s.examined += 1;
            s.rejected += 1;
        }
        return;
    };
    debug_assert_eq!(studies.len(), cells.len());
    if studies.len() == 1 {
        let pair = read(&cells[0], tables);
        let test = Test::new(&pair, studies[0].equalize);
        studies[0].record(mask, pair, test);
        return;
    }
    let results = studies
        .iter()
        .zip(cells)
        .map(|(s, c)| {
            let pair = read(c, tables);
            let test = Test::new(&pair, s.equalize);
            (pair, test)
        })
        .collect::<Vec<_>>();
    let joint = results.iter().all(|(_, t)| t.hit);
    for (study, (pair, mut test)) in studies.iter_mut().zip(results) {
        // Responsibility uses the joint predicate, numeric attribution stays per column.
        test.hit = joint;
        study.record(mask, pair, test);
    }
}

pub(super) fn finish_all(studies: Vec<Study>) -> Option<Explanation> {
    let mut reports = studies.into_iter().map(Study::finish);
    let mut main = reports.next()?;
    main.additional = reports.collect();
    Some(main)
}

impl Study {
    pub fn new(cell: &Cell, base: [&Table; 2], budget: usize, show: bool) -> Self {
        let base = read(cell, base);
        let equalize = base[0] != base[1];
        Self {
            column: cell.column.clone(),
            sampled: None,
            budget,
            base,
            equalize,
            show,
            tests: vec![],
            direct: vec![],
            examined: 0,
            rejected: 0,
            minimum: None,
            count: 0,
            solutions: vec![],
            first: None,
            replayed: false,
        }
    }
    pub fn start(&mut self, n: usize) -> Result<()> {
        ensure!(
            self.budget >= n,
            "--explain-budget en az seçilen kayıt sayısı kadar olmalı ({n})"
        );
        self.tests = vec![None; 1 << n];
        self.tests[0] = Some(Test::new(&self.base, self.equalize));
        self.direct = (0..n).map(|_| None).collect();
        Ok(())
    }
    fn record(&mut self, mask: u32, pair: Pair, test: Test) {
        self.examined += 1;
        self.tests[mask as usize] = Some(test);
        let size = mask.count_ones();
        if size == 1 {
            self.direct[mask.trailing_zeros() as usize] =
                Some(Outcome::new(&self.base, &pair, self.show));
        }
        if !test.hit || self.minimum.is_some_and(|k| size > k) {
            return;
        }
        // Enumeration is by increasing cardinality, then by numeric mask.
        if self.minimum.is_none() {
            self.minimum = Some(size);
            self.first = Some((mask, pair.clone()));
        }
        self.count += 1;
        if self.solutions.len() < MAX_TIES {
            self.solutions.push(Solution {
                sources: members(mask),
                outcome: Outcome::new(&self.base, &pair, self.show),
            });
        }
    }
    pub fn replay_mask(&self) -> Option<u32> {
        self.first.as_ref().map(|p| p.0)
    }
    pub fn verify(&mut self, cell: &Cell, pair: [&Table; 2]) -> Result<()> {
        ensure!(
            self.first
                .as_ref()
                .is_some_and(|(_, p)| *p == read(cell, pair)),
            "En küçük açıklama yeniden çalıştırıldığında farklı sonuç verdi"
        );
        self.replayed = true;
        Ok(())
    }
    fn attribution(&self) -> &'static str {
        if !self.show {
            return "redacted";
        }
        if self.direct.is_empty() {
            return "no_sources";
        }
        if self.examined + 1 != self.tests.len() {
            if let Some(s) = &self.sampled {
                return s.status;
            }
            return "incomplete";
        }
        if self.rejected > 0 {
            return "invalid_subsets";
        }
        if self
            .tests
            .iter()
            .flatten()
            .any(|t| t.amounts.contains(&None))
        {
            return "non_integer_or_missing";
        }
        "exact_shapley"
    }
    pub fn finish(mut self) -> Explanation {
        let n = self.direct.len();
        let space = self.tests.len() - 1;
        let exhaustive = self.examined == space;
        let status = if n == 0 {
            "no_sources"
        } else if self.minimum.is_some() {
            "minimum_found"
        } else if exhaustive {
            "no_solution"
        } else {
            "budget_exhausted"
        };
        let attribution = self.attribution();
        let residual_gap = self.tests[space]
            .filter(|_| self.show && n > 0)
            .and_then(|end| {
                let [Some(a), Some(b)] = end.amounts else {
                    return None;
                };
                Some((i128::from(b) - i128::from(a)).to_string())
            })
            .or_else(|| self.sampled.as_ref()?.residual_gap.clone());
        let mut factorial = [1i128; 17];
        for i in 1..=n {
            factorial[i] = factorial[i - 1] * i as i128
        }
        let mut records = vec![];
        for i in 0..n {
            let bit = 1 << i;
            let mut pivotal: Option<u32> = None;
            let mut sums = [0i128; 2];
            for mask in 0..=space {
                if mask & bit != 0 {
                    continue;
                }
                let (Some(with), Some(without)) = (self.tests[mask], self.tests[mask | bit]) else {
                    continue;
                };
                let k = mask.count_ones() as usize;
                if without.hit && !with.hit && pivotal.is_none_or(|m| m.count_ones() > k as u32) {
                    pivotal = Some(mask as u32);
                }
                if attribution == "exact_shapley" {
                    // Contribution when this record is present vs absent.
                    // For n<=16 all weighted sums of i64 differences fit i128.
                    let weight = factorial[k] * factorial[n - k - 1];
                    for (j, sum) in sums.iter_mut().enumerate() {
                        *sum += weight
                            * (i128::from(with.amounts[j].unwrap())
                                - i128::from(without.amounts[j].unwrap()));
                    }
                }
            }
            let pivotal_size = pivotal.map(|m| m.count_ones() + 1);
            let responsibility = pivotal_size
                .map(|s| fraction(1, i128::from(s)))
                .or_else(|| exhaustive.then(|| "0".into()));
            let exact = attribution == "exact_shapley";
            records.push(Contribution {
                source: i,
                estimate: self
                    .sampled
                    .as_ref()
                    .and_then(|r| r.estimates.get(i).copied()),
                direct: self.direct[i].take(),
                pivotal_size,
                responsibility,
                contingency: pivotal.map(members),
                shapley: exact.then(|| sums.map(|v| fraction(v, factorial[n]))),
                gap_share: exact.then(|| fraction(sums[1] - sums[0], factorial[n])),
            });
        }
        let ties_complete = self.minimum.map_or(exhaustive, |k| {
            (1..=space).filter(|m| m.count_ones() <= k).count() <= self.examined
        });
        Explanation {
            column: self.column,
            sampling: self.sampled.map(|s| s.summary),
            additional: vec![],
            goal: if self.equalize {
                "equalize"
            } else {
                "separate"
            },
            scope: "selected_sources",
            residual_gap,
            status,
            minimum_size: self.minimum,
            minimum_count: self.count,
            ties_complete,
            ties_truncated: self.count > self.solutions.len(),
            examined: self.examined,
            rejected: self.rejected,
            space,
            budget: self.budget,
            exhaustive,
            replayed: self.replayed,
            baseline_gap: if self.show { gap(&self.base) } else { None },
            attribution,
            solutions: self.solutions,
            records,
        }
    }
}
