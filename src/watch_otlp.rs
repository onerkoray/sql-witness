//! OTLP/HTTP JSON. A poll is timed, query outcomes are events at observation time.
use super::{Json, Result, json, now};
use rusqlite::{Connection, OptionalExtension, params};

fn string(key: &str, value: &str) -> Json {
    json!({"key":key,"value":{"stringValue":value}})
}
fn int(key: &str, value: &Json) -> Json {
    json!({"key":key,"value":{"intValue":value.as_u64().unwrap_or_default().to_string()}})
}

fn trace(r: &Json) -> Json {
    let end = r["time_ms"].as_u64().unwrap_or_default();
    let start = end.saturating_sub(r["poll_ms"].as_u64().unwrap_or_default());
    let nanos = |ms: u64| (u128::from(ms) * 1_000_000).to_string();
    let mut attrs = vec![string(
        "sqlwitness.kind",
        r["kind"].as_str().unwrap_or_default(),
    )];
    for key in [
        "events",
        "transactions",
        "executed",
        "reused",
        "changed_cells",
        "generation",
        "wal_distance_bytes",
    ] {
        attrs.push(int(&format!("sqlwitness.{key}"), &r[key]));
    }
    if let Some(alias) = r["source"].as_str() {
        attrs.push(string("sqlwitness.source", alias))
    }
    let mut events = Vec::new();
    for q in r["queries"].as_array().into_iter().flatten() {
        events.push(
            json!({"timeUnixNano":nanos(end),"name":"sqlwitness.query","attributes":[
            string("sqlwitness.query.name",q["name"].as_str().unwrap_or_default()),
            string("sqlwitness.query.status",q["status"].as_str().unwrap_or_default()),
            int("sqlwitness.changed_cells",&q["delta"]["changed_cells"])]}),
        );
    }
    for hit in r["anomaly"]["hits"].as_array().into_iter().flatten() {
        events.push(
            json!({"timeUnixNano":nanos(end),"name":"sqlwitness.anomaly","attributes":[
            string("sqlwitness.metric",hit["metric"].as_str().unwrap_or_default()),
            int("sqlwitness.observed",&hit["observed"]),
            {"key":"sqlwitness.threshold","value":{"doubleValue":hit["threshold"]}}]}),
        );
    }
    let span = json!({"traceId":format!("{:032x}",rand::random::<u128>().max(1)),
        "spanId":format!("{:016x}",rand::random::<u64>().max(1)),
        "name":"sqlwitness.wal.poll","kind":1,"startTimeUnixNano":nanos(start),"endTimeUnixNano":nanos(end),
        "attributes":attrs,"events":events});
    json!({"resourceSpans":[{"resource":{"attributes":[string("service.name","sql-witness"),string("service.version",env!("CARGO_PKG_VERSION"))]},
        "scopeSpans":[{"scope":{"name":"sql-witness.pg-watch"},"spans":[span]}]}]})
}

pub(super) fn enqueue(db: &Connection, endpoint: &str, id: &str, r: &Json) -> Result<()> {
    if r["wal_deferred"] == true || r["kind"] == "idle" {
        return Ok(());
    }
    if db.query_row("SELECT count(*) FROM trace_queue", [], |row| {
        row.get::<_, i64>(0)
    })? >= 2048
    {
        db.execute("UPDATE trace_stats SET dropped=dropped+1", [])?;
    } else {
        db.execute(
            "INSERT INTO trace_queue(id,endpoint,body) VALUES(?1,?2,?3)",
            params![id, endpoint, trace(r).to_string()],
        )?;
    }
    Ok(())
}

fn accepted(body: &str) -> bool {
    let Ok(value) = serde_json::from_str::<Json>(body) else {
        return false;
    };
    value.is_object()
        && value.get("partialSuccess").is_none_or(|p| {
            p.is_object() && p.get("rejectedSpans").is_none_or(|v| v == 0 || v == "0")
        })
}

pub(super) fn deliver(db: &Connection, client: &ureq::Agent, url: &str, key: &str) -> Result<bool> {
    let job:Option<(String,String,u32)>=db.query_row(
        "SELECT id,body,attempts FROM trace_queue WHERE endpoint=?1 AND due<=?2 ORDER BY due,rowid LIMIT 1",
        params![key,now() as i64],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
    let Some((id, body, attempts)) = job else {
        return Ok(false);
    };
    let result = client
        .post(url)
        .header("Content-Type", "application/json")
        .send(body.as_bytes());
    let code = result.as_ref().map_or(0, |r| r.status().as_u16());
    if matches!(code, 0 | 429 | 502 | 503 | 504) && attempts < 8 {
        let seconds = result
            .as_ref()
            .ok()
            .and_then(|r| r.headers().get("Retry-After"))
            .and_then(|h| h.to_str().ok()?.parse::<u64>().ok())
            .unwrap_or(1 << attempts)
            .clamp(1, 3600);
        db.execute(
            "UPDATE trace_queue SET attempts=attempts+1,due=?1 WHERE id=?2",
            params![(now() + seconds * 1000) as i64, id],
        )?;
    } else {
        let ok = code == 200
            && result
                .ok()
                .and_then(|mut response| {
                    response
                        .body_mut()
                        .with_config()
                        .limit(65536)
                        .read_to_string()
                        .ok()
                })
                .is_some_and(|s| accepted(&s));
        let tx = db.unchecked_transaction()?;
        tx.execute("DELETE FROM trace_queue WHERE id=?1", [id])?;
        tx.execute(
            "UPDATE trace_stats SET sent=sent+?1,dropped=dropped+?2",
            params![ok, !ok],
        )?;
        tx.commit()?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_trace_and_partial_success() {
        let body = trace(
            &json!({"time_ms":100,"poll_ms":4,"cursor":"private","changed_tables":["private"],"kind":"change"}),
        );
        assert!(!body.to_string().contains("private"));
        let span = &body["resourceSpans"][0]["scopeSpans"][0]["spans"][0];
        assert_eq!(span["startTimeUnixNano"], "96000000");
        assert_eq!(span["events"], json!([]));
        assert!(accepted("{}"));
        assert!(!accepted(r#"{"partialSuccess":{"rejectedSpans":"1"}}"#));
        assert!(!accepted("<html>"));
    }
}
