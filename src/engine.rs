//! Pure comparison of grouped bags. Column types and duplicate counts matter.
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(untagged)]
pub enum Key {
    Integer(i64),
    Text(String),
}

#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize)]
pub struct Summary {
    pub count: u64,
    // Serialize sums as decimal strings so a JSON consumer never rounds large sums.
    #[serde(serialize_with = "sum_as_string")]
    pub sum: i128,
    pub min: Option<i64>,
    pub max: Option<i64>,
}

fn sum_as_string<S: serde::Serializer>(n: &i128, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&n.to_string())
}

#[derive(Default, PartialEq, Eq)]
struct Group {
    summary: Summary,
    counts: BTreeMap<(Key, i64), u64>,
}

#[derive(Default, PartialEq, Eq)]
pub struct Data(BTreeMap<Key, Group>);

impl Summary {
    pub fn observe(&mut self, value: i64) {
        self.count += 1;
        self.sum += i128::from(value);
        self.min = Some(self.min.map_or(value, |n| n.min(value)));
        self.max = Some(self.max.map_or(value, |n| n.max(value)));
    }
}

impl Data {
    pub fn candidates(&self, other: &Self, limit: usize) -> BTreeSet<Key> {
        let mut ids = BTreeSet::new();
        for (key, a) in &self.0 {
            if let Some(b) = other.0.get(key)
                && a.summary == b.summary
            {
                for (left, right) in [(a, b), (b, a)] {
                    for (pair, n) in &left.counts {
                        if right.counts.get(pair) != Some(n) {
                            ids.insert(pair.0.clone());
                            if ids.len() >= limit {
                                return ids;
                            }
                        }
                    }
                }
            }
        }
        ids
    }

    pub fn summary(&self, key: &Key) -> Option<&Summary> {
        self.0.get(key).map(|g| &g.summary)
    }

    pub fn has_shared_baseline(&self, other: &Self) -> bool {
        (self.0.is_empty() && other.0.is_empty())
            || self.0.keys().any(|k| self.summary(k) == other.summary(k))
    }
    pub fn new_divergence(&self, other: &Self, base: &(Data, Data)) -> Option<Key> {
        self.0
            .keys()
            .chain(other.0.keys())
            .find(|k| self.summary(k) != other.summary(k) && base.0.summary(k) == base.1.summary(k))
            .cloned()
    }

    pub fn push(&mut self, group: Key, id: Key, value: i64) {
        let g = self.0.entry(group).or_default();
        g.summary.observe(value);
        *g.counts.entry((id, value)).or_default() += 1;
    }
}

#[derive(Debug, Serialize)]
pub struct Change {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_id: Option<Key>,
    pub value: i64,
    pub before: u64,
    pub after: u64,
}

#[derive(Debug, Serialize)]
pub struct Finding {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_key: Option<Key>,
    pub status: &'static str,
    pub before: Summary,
    pub after: Summary,
    pub changed_pairs: usize,
    pub changes: Vec<Change>,
}

#[derive(Default, Debug, Serialize)]
pub struct Report {
    pub schema_version: u8,
    pub keys_included: bool,
    pub unchanged: usize,
    pub summary_changed: usize,
    pub contribution_changed: usize,
    pub findings: Vec<Finding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probe: Option<crate::probe::Search>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plans: Option<crate::sqlite::Plans>,
}

pub fn compare(mut left: Data, mut right: Data, show: bool, limit: usize) -> Report {
    let mut report = Report {
        schema_version: 1,
        keys_included: show,
        ..Default::default()
    };
    let groups: BTreeSet<_> = left.0.keys().chain(right.0.keys()).cloned().collect();
    for key in groups {
        let a = left.0.remove(&key).unwrap_or_default();
        let b = right.0.remove(&key).unwrap_or_default();
        let status = if a.summary != b.summary {
            report.summary_changed += 1;
            "summary_changed"
        } else if a.counts != b.counts {
            report.contribution_changed += 1;
            "contribution_changed"
        } else {
            report.unchanged += 1;
            continue;
        };
        let mut changes = Vec::new();
        let mut changed_pairs = 0;
        let pairs: BTreeSet<_> = a.counts.keys().chain(b.counts.keys()).collect();
        for pair in pairs {
            let before = a.counts.get(pair).copied().unwrap_or(0);
            let after = b.counts.get(pair).copied().unwrap_or(0);
            if before != after {
                changed_pairs += 1;
                if changes.len() < limit {
                    changes.push(Change {
                        row_id: show.then(|| pair.0.clone()),
                        value: pair.1,
                        before,
                        after,
                    });
                }
            }
        }
        report.findings.push(Finding {
            group_key: show.then_some(key),
            status,
            before: a.summary,
            after: b.summary,
            changed_pairs,
            changes,
        });
    }
    report
}
