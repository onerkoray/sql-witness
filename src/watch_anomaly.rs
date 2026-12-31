//! One bounded robust model per history. Advance only with a committed sample.
use super::{Context, Json, Result, json};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

const METRICS: [(&str, u64); 4] = [
    ("events", 10),
    ("changed_cells", 5),
    ("poll_ms", 100),
    ("wal_distance_bytes", 1 << 20),
];
const MIN: usize = 12;
const WINDOW: usize = 60;

#[derive(Default, Serialize, Deserialize)]
struct Model {
    samples: VecDeque<[u64; 4]>,
    active: [bool; 4],
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_unstable_by(f64::total_cmp);
    let n = values.len();
    (values[(n - 1) / 2] + values[n / 2]) / 2.0
}

pub(super) fn apply(report: &mut Json, previous: &Json) -> Result<Json> {
    let mut model: Model = if report["kind"] == "baseline" || previous.is_null() {
        Model::default()
    } else {
        serde_json::from_value(previous.clone())?
    };
    if report["wal_deferred"] == true {
        return Ok(json!(model));
    }
    let mut hits = Vec::new();
    let mut row = [0; 4];
    let n = model.samples.len();
    if report["kind"] != "baseline" {
        for (i, (key, floor)) in METRICS.into_iter().enumerate() {
            row[i] = report[key].as_u64().context("Anomali metriği eksik")?;
            if n < MIN {
                continue;
            }
            let mut values: Vec<_> = model.samples.iter().map(|r| r[i] as f64).collect();
            let center = median(&mut values);
            for v in &mut values {
                *v = (*v - center).abs()
            }
            let mad = median(&mut values);
            let threshold =
                (center + (6.0 * 1.4826 * mad).max(floor as f64).max(center * 0.5)).ceil();
            let high = row[i] as f64 >= threshold;
            if high {
                let fresh = !model.active[i];
                hits.push(json!({"metric":key,"observed":row[i],"median":center,"mad":mad,"threshold":threshold,"new":fresh}));
                if fresh {
                    report["kind"] = json!("impact");
                    report["alert"] = json!(true);
                }
            }
            model.active[i] = high;
        }
        model.samples.push_back(row);
        if model.samples.len() > WINDOW {
            model.samples.pop_front();
        }
    }
    report["anomaly"] = json!({"samples":n,"minimum":MIN,"window":WINDOW,"hits":hits});
    Ok(json!(model))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn robust_and_restartable() -> Result<()> {
        let mut state = Json::Null;
        for i in 0..90 {
            let events = if matches!(i, 3 | 12 | 13 | 15) {
                500
            } else {
                1
            };
            let mut r = json!({"kind":"change","alert":false,"events":events,"changed_cells":1,"poll_ms":4,"wal_distance_bytes":0});
            state = apply(&mut r, &state)?;
            assert_eq!(r["alert"], matches!(i, 12 | 15));
            if i == 12 {
                assert_eq!(r["anomaly"]["hits"][0]["threshold"], 11.0);
                let mut deferred = json!({"wal_deferred":true});
                assert_eq!(apply(&mut deferred, &state)?, state);
            }
        }
        assert_eq!(state["samples"].as_array().unwrap().len(), WINDOW);
        assert_eq!(
            apply(&mut json!({"kind":"baseline"}), &state)?["samples"],
            json!([])
        );
        Ok(())
    }
}
