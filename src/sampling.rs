//! Permutation estimates use a separate cache. Random probes must never
//! certify minimum sets or alter responsibility in the ordered search.
use super::super::{Lineage, Table};
use super::{Study, Test, read};
use anyhow::{Result, ensure};
use rand::{SeedableRng, rngs::StdRng, seq::SliceRandom};
use serde::Serialize;

#[derive(Clone, Copy)]
pub(crate) struct Sampling {
    pub samples: u32,
    pub seed: u64,
    pub bound: Option<u64>,
}

#[derive(Serialize)]
pub(super) struct Summary {
    permutations: u32,
    seed: u64,
    confidence: f64,
    interval_method: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    absolute_bound: Option<u64>,
    additional_masks: usize,
}
pub(super) struct ResultSet {
    pub summary: Summary,
    pub status: &'static str,
    pub estimates: Vec<Estimate>,
    pub residual_gap: Option<String>,
}
#[derive(Serialize, Clone, Copy)]
pub(super) struct Estimate {
    shapley: [Interval; 2],
    gap_share: Interval,
}
#[derive(Serialize, Clone, Copy)]
struct Interval {
    mean: f64,
    standard_error: f64,
    interval: Option<[f64; 2]>,
}
#[derive(Default, Clone, Copy)]
struct Moments {
    sum: i128,
    origin: i128,
    centered_mean: f64,
    m2: f64,
}
impl Moments {
    fn add(&mut self, x: i128, count: u32, bound: Option<u64>) -> Result<()> {
        ensure!(
            bound.is_none_or(|b| x.abs() <= i128::from(b)),
            "Gözlenen marjinal katkı --shapley-bound değerini aşıyor"
        );
        if count == 1 {
            self.origin = x;
        }
        self.sum += x;
        // Center in integer space before taking differences in floating point.
        let y = (x - self.origin) as f64;
        let delta = y - self.centered_mean;
        self.centered_mean += delta / f64::from(count);
        self.m2 += delta * (y - self.centered_mean);
        Ok(())
    }
    fn estimate(self, cfg: Sampling) -> Interval {
        let n = f64::from(cfg.samples);
        let mean = self.sum as f64 / n;
        let se = (self.m2.max(0.) / (n * (n - 1.))).sqrt();
        let interval = if let Some(bound) = cfg.bound {
            // Hoeffding on [-B,B], fixed n and two tails.
            let b = bound as f64;
            let h = b * (2. * 40_f64.ln() / n).sqrt();
            Some([(mean - h).max(-b), (mean + h).min(b)])
        } else if se > 0. {
            let h = 1.959963984540054 * se;
            Some([mean - h, mean + h])
        } else {
            // No observed variation does not establish a zero-width interval.
            None
        };
        Interval {
            mean,
            standard_error: se,
            interval,
        }
    }
}

struct Column {
    cache: Vec<Option<[i64; 2]>>,
    stats: Vec<[Moments; 3]>,
    failure: Option<&'static str>,
}
impl Column {
    fn new(s: &Study) -> Self {
        let mut col = Self {
            cache: vec![None; s.tests.len()],
            stats: vec![[Moments::default(); 3]; s.direct.len()],
            failure: None,
        };
        for (i, t) in s.tests.iter().enumerate() {
            if let Some(t) = t {
                col.store(i, *t)
            }
        }
        if s.rejected > 0 {
            col.failure = Some("invalid_subsets")
        }
        col
    }
    fn store(&mut self, mask: usize, t: Test) {
        if let [Some(a), Some(b)] = t.amounts {
            self.cache[mask] = Some([a, b])
        } else {
            self.failure = Some("non_integer_or_missing")
        }
    }
    fn finish(self, cfg: Sampling, additional_masks: usize) -> ResultSet {
        let residual_gap = self
            .cache
            .last()
            .and_then(|x| *x)
            .map(|[a, b]| (i128::from(b) - i128::from(a)).to_string());
        let estimates = if self.failure.is_some() {
            vec![]
        } else {
            self.stats
                .into_iter()
                .map(|[left, right, gap]| Estimate {
                    shapley: [left.estimate(cfg), right.estimate(cfg)],
                    gap_share: gap.estimate(cfg),
                })
                .collect()
        };
        ResultSet {
            summary: Summary {
                permutations: if self.failure.is_some() {
                    0
                } else {
                    cfg.samples
                },
                seed: cfg.seed,
                confidence: 0.95,
                interval_method: if cfg.bound.is_some() {
                    "hoeffding"
                } else {
                    "normal_approximation"
                },
                absolute_bound: cfg.bound,
                additional_masks,
            },
            status: self.failure.unwrap_or("sampled_shapley"),
            estimates,
            residual_gap,
        }
    }
}

impl Lineage {
    pub(crate) fn sample(
        &mut self,
        mut query: impl FnMut(&[u32]) -> Result<Vec<Option<[Table; 2]>>>,
    ) -> Result<()> {
        let Some(cfg) = self.sampling else {
            return Ok(());
        };
        let Some(first) = self.studies.first() else {
            return Ok(());
        };
        if first.examined + 1 == first.tests.len() {
            return Ok(());
        }
        let mut cols = self.studies.iter().map(Column::new).collect::<Vec<_>>();
        let mut order = (0..first.direct.len()).collect::<Vec<_>>();
        let mut rng = StdRng::seed_from_u64(cfg.seed);
        let mut additional = 0;
        // Schedule each missing mask at most once, in first-use order. Replaying
        // the seeded permutations keeps accumulation identical to a serial run.
        let mut scheduled = Vec::new();
        let batch = self.scan_workers.unwrap_or(1);
        if batch > 1 {
            let mut seen = first.tests.iter().map(Option::is_some).collect::<Vec<_>>();
            let mut plan = order.clone();
            let mut planner = StdRng::seed_from_u64(cfg.seed);
            for _ in 0..cfg.samples {
                plan.shuffle(&mut planner);
                let mut mask = 0usize;
                for &i in &plan {
                    mask |= 1 << i;
                    if !std::mem::replace(&mut seen[mask], true) {
                        scheduled.push(mask as u32)
                    }
                }
            }
        }
        let mut replies = Vec::new().into_iter();
        'samples: for count in 1..=cfg.samples {
            order.shuffle(&mut rng);
            let mut mask = 0usize;
            for &index in &order {
                let next = mask | (1 << index);
                let Some(active) = cols.iter().find(|c| c.failure.is_none()) else {
                    break 'samples;
                };
                if active.cache[next].is_none() {
                    additional += 1;
                    if replies.len() == 0 {
                        let single = [next as u32];
                        let tasks = if batch == 1 {
                            &single[..]
                        } else {
                            let start = additional - 1;
                            &scheduled[start..scheduled.len().min(start + batch * 8)]
                        };
                        replies = query(tasks)?.into_iter();
                        ensure!(replies.len() == tasks.len(), "Eksik örnekleme deneyi");
                    }
                    if batch > 1 {
                        ensure!(
                            scheduled[additional - 1] == next as u32,
                            "Örnekleme sırası değişti"
                        );
                    }
                    let Some(pair) = replies.next().unwrap() else {
                        for c in &mut cols {
                            c.failure = Some("invalid_subsets")
                        }
                        break 'samples;
                    };
                    for (col, cell) in cols.iter_mut().zip(&self.cells) {
                        col.store(next, Test::new(&read(cell, pair.each_ref()), false));
                    }
                }
                for col in cols.iter_mut().filter(|c| c.failure.is_none()) {
                    let with = col.cache[mask].unwrap();
                    let without = col.cache[next].unwrap();
                    let [l, r] = [0, 1].map(|i| i128::from(with[i]) - i128::from(without[i]));
                    // Paired differences preserve covariance across the two queries.
                    for (stat, x) in col.stats[index].iter_mut().zip([l, r, r - l]) {
                        stat.add(x, count, cfg.bound)?;
                    }
                }
                mask = next;
            }
        }
        for (study, col) in self.studies.iter_mut().zip(cols) {
            study.sampled = Some(col.finish(cfg, additional))
        }
        Ok(())
    }
}
