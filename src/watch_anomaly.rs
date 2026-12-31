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
    explain(report);
    Ok(json!(model))
}

// Keep attribution observational. A shared upstream table alone cannot
// establish which individual write produced a result change.
pub(super) fn explain(report: &mut Json) {
    if report["anomaly"]["hits"]
        .as_array()
        .is_none_or(Vec::is_empty)
    {
        return;
    }
    let mut ranked = Vec::new();
    let tables = report["changed_tables"].as_array();
    let mut candidates = std::collections::BTreeSet::new();
    let mut redefined = false;
    for q in report["queries"].as_array().into_iter().flatten() {
        redefined |= q["status"] == "redefined" || q["status"] == "baseline";
        let cells = q["delta"]["changed_cells"].as_u64().unwrap_or(0);
        if cells == 0 {
            continue;
        }
        let sources: Vec<_> = q["sources"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| tables.is_some_and(|t| t.contains(*v)))
            .filter_map(Json::as_str)
            .collect();
        candidates.extend(sources.iter().copied());
        ranked.push(json!({"query":q["name"],"cells":cells,"columns":q["delta"]["columns"],"candidates":sources}));
    }
    ranked.sort_by_key(|v| std::cmp::Reverse(v["cells"].as_u64()));
    let class = if report["queries"].is_null() {
        "counts_only"
    } else if redefined || report["removed_queries"].as_u64().unwrap_or(0) > 0 {
        "definition_change"
    } else if candidates.len() > 1 {
        "multiple_sources"
    } else if candidates.len() == 1 {
        "single_source"
    } else if report["changed_cells"] == 0 && report["events"] != 0 {
        "writes_without_delta"
    } else {
        "insufficient_evidence"
    };
    let signals:Vec<_>=report["anomaly"]["hits"].as_array().into_iter().flatten().map(|h|{
        json!({"metric":h["metric"],"above_median":h["observed"].as_f64().unwrap_or_default()-h["median"].as_f64().unwrap_or_default()})
    }).collect();
    let explanation = match class {
        "single_source" => format!(
            "Etkilenen sorgularla ilişkili tek değişen tablo {}.",
            candidates.first().copied().unwrap_or_default()
        ),
        "multiple_sources" => format!(
            "{} olası kaynak tablo var. Ölçüm katkılarını birbirinden ayırmıyor.",
            candidates.len()
        ),
        "definition_change" => {
            "Sorgu tanımları değişti. Veri yazmalarının etkisi tek başına belirlenemiyor.".into()
        }
        "counts_only" => "Gizli ölçümde kaynak ve sorgu adları saklanmadı.".into(),
        "writes_without_delta" => "Yazmalara rağmen sonuç hücreleri aynı kaldı.".into(),
        _ => "Bu ölçümle sıçrama belirli bir tabloya bağlanamıyor.".into(),
    };
    let mut summary = explanation;
    if let Some(q) = ranked.first() {
        summary.push_str(&format!(
            " En fazla değişim {} sorgusunda görüldü ({} hücre).",
            q["query"].as_str().unwrap_or_default(),
            q["cells"]
        ));
    }
    if signals
        .iter()
        .any(|s| s["metric"] == "poll_ms" || s["metric"] == "wal_distance_bytes")
    {
        summary.push_str(" Süre ve WAL mesafesi için sunucu yükünü ayrıca kontrol et.");
    }
    report["explanation"] = json!({"summary":summary,"evidence":class,"signals":signals,"candidate_tables":candidates,"ranked_queries":ranked,
        "events":report["events"],"transactions":report["transactions"],"changed_cells":report["changed_cells"]});
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn attribution_only_uses_changed_ancestors() {
        let mut r = json!({"anomaly":{"hits":[{"metric":"events","observed":15,"median":2}]},
        "events":15,"changed_cells":6,"changed_tables":["a","b","irrelevant"],
        "queries":[{"name":"x","sources":["b"],"delta":{"changed_cells":1}},
        {"name":"y","sources":["a","quiet"],"delta":{"changed_cells":5}}]});
        explain(&mut r);
        assert_eq!(r["explanation"]["candidate_tables"], json!(["a", "b"]));
        assert_eq!(r["explanation"]["ranked_queries"][0]["query"], "y");
        assert_eq!(r["explanation"]["evidence"], "multiple_sources");
        r["queries"] = Json::Null;
        explain(&mut r);
        assert_eq!(r["explanation"]["evidence"], "counts_only");
        assert_eq!(r["explanation"]["candidate_tables"], json!([]));
    }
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
