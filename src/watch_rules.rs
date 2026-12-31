//! Decisions are checkpointed with the sample and committed with its delivery job.
use super::{Context, Json, Path, Result, ensure, fs, hash, json};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, VecDeque};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    name: String,
    metric: String,
    min: u64,
    consecutive: Option<u32>,
    cooldown_ms: Option<u64>,
    window: Option<usize>,
    factor: Option<f64>,
}
#[derive(Default, Deserialize, Serialize)]
struct State {
    samples: VecDeque<u64>,
    streak: u32,
    fired: Option<u64>,
}
pub(super) struct Rules {
    rules: Vec<Rule>,
    revision: String,
}
impl Rules {
    pub(super) fn load(path: &Path) -> Result<Self> {
        Self::parse(&fs::read(path).context("Alarm kuralları okunamadı")?)
    }
    fn parse(bytes: &[u8]) -> Result<Self> {
        let rules: Vec<Rule> = serde_json::from_slice(bytes)?;
        let mut names = BTreeSet::new();
        ensure!((1..=32).contains(&rules.len()), "1–32 alarm kuralı gerekli");
        for r in &rules {
            ensure!(
                (1..=48).contains(&r.name.len())
                    && r.name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                    && names.insert(&r.name),
                "Geçersiz veya tekrarlı alarm adı"
            );
            ensure!(
                matches!(
                    r.metric.as_str(),
                    "events" | "changed_cells" | "wal_distance_bytes" | "poll_ms"
                ) && r.min > 0
                    && r.consecutive.unwrap_or(1) > 0,
                "Alarm metriği veya eşiği geçersiz"
            );
            ensure!(
                matches!((r.window, r.factor), (None, None))
                    || matches!((r.window,r.factor),(Some(2..=120),Some(f)) if f>1.0 && f.is_finite()),
                "Sıçrama için 2–120 ölçüm ve 1 üzerinde çarpan gerekli"
            );
        }
        Ok(Self {
            rules,
            revision: hash(bytes),
        })
    }
    pub(super) fn apply(&self, report: &mut Json, previous: Json) -> Result<Json> {
        let mut states: Vec<State> = if previous["revision"] == self.revision {
            serde_json::from_value(previous["rules"].clone())?
        } else {
            self.rules.iter().map(|_| State::default()).collect()
        };
        ensure!(states.len() == self.rules.len(), "Kural durumu bozuk");
        let mut fired = Vec::new();
        let mut active = Vec::new();
        let time = report["time_ms"].as_u64().context("Ölçüm zamanı yok")?;
        for (rule, state) in self.rules.iter().zip(&mut states) {
            if report["kind"] == "baseline" {
                *state = State::default();
                continue;
            }
            let value = report[&rule.metric]
                .as_u64()
                .context("Kural metriği eksik")?;
            let mut hit = value >= rule.min;
            if let (Some(n), Some(factor)) = (rule.window, rule.factor) {
                let sum = state.samples.iter().map(|v| *v as f64).sum::<f64>();
                hit &= state.samples.len() == n && (value as f64) >= factor * sum / n as f64;
                state.samples.push_back(value);
                if state.samples.len() > n {
                    state.samples.pop_front();
                }
            }
            state.streak = if hit {
                state.streak.saturating_add(1)
            } else {
                0
            };
            if state.streak >= rule.consecutive.unwrap_or(1) {
                active.push(&rule.name);
                if state
                    .fired
                    .is_none_or(|t| time.saturating_sub(t) >= rule.cooldown_ms.unwrap_or(0))
                {
                    state.fired = Some(time);
                    fired.push(&rule.name);
                }
            }
        }
        report["alert"] = json!(!fired.is_empty());
        if !fired.is_empty() {
            report["kind"] = json!("impact");
        } else if report["kind"] == "impact" {
            report["kind"] = json!("change");
        }
        report["alarms"] = json!(fired);
        report["active_rules"] = json!(active);
        Ok(json!({"revision":self.revision,"rules":states}))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streak_spike_and_cooldown() {
        let rules=Rules::parse(br#"[{"name":"burst","metric":"events","window":2,"factor":2,"min":2,"cooldown_ms":500},{"name":"busy","metric":"events","min":4,"consecutive":2}]"#).unwrap();
        let mut state = Json::Null;
        for (i, (events, expected)) in [
            (1, json!([])),
            (1, json!([])),
            (4, json!(["burst"])),
            (10, json!(["busy"])),
            (0, json!([])),
        ]
        .into_iter()
        .enumerate()
        {
            let mut report = json!({"time_ms":100*i,"kind":"change","events":events});
            state = rules.apply(&mut report, state).unwrap();
            assert_eq!(report["alarms"], expected);
            if i == 3 {
                assert_eq!(report["active_rules"], json!(["burst", "busy"]));
            }
        }
    }
    #[test]
    fn rejects_invalid_windows() {
        assert!(Rules::parse(br#"[{"name":"bad","metric":"events","min":2,"window":0}]"#).is_err());
    }
}
