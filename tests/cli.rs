use rusqlite::Connection;
use serde_json::Value;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{
    fs,
    process::{Command, Output},
};

const ORIGINAL: &str = include_str!("../examples/before.sql");
const JOIN: &str = include_str!("../examples/after.sql");

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_sql-witness"))
}

fn check(a: &str, b: &str, flags: &[&str]) -> Output {
    execute_case("check", a, b, flags)
}

fn audit(a: &str, b: &str, flags: &[&str]) -> Output {
    execute_case("audit", a, b, flags)
}

fn execute_case(command: &str, a: &str, b: &str, flags: &[&str]) -> Output {
    static CASE: AtomicUsize = AtomicUsize::new(0);
    let tmp = std::env::temp_dir().join(format!(
        "sql-witness-{}-{}-{}",
        std::process::id(),
        CASE.fetch_add(1, Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&tmp).unwrap();
    let db = tmp.join("örnek.sqlite");
    let before = tmp.join("önce.sql");
    let after = tmp.join("sonra.sql");
    Connection::open(&db)
        .unwrap()
        .execute_batch(include_str!("../examples/orders.sql"))
        .unwrap();
    let initial = fs::read(&db).unwrap();
    fs::write(&before, a).unwrap();
    fs::write(&after, b).unwrap();
    let output = cli()
        .args([command, "--json", "--db"])
        .arg(&db)
        .arg("--before")
        .arg(&before)
        .arg("--after")
        .arg(&after)
        .args(flags)
        .output()
        .unwrap();
    assert_eq!(fs::read(&db).unwrap(), initial);
    for file in [db, before, after] {
        fs::remove_file(file).unwrap();
    }
    fs::remove_dir(tmp).unwrap();
    output
}

fn report(out: Output, code: i32) -> Value {
    assert_eq!(
        out.status.code(),
        Some(code),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn demo_and_files_agree() {
    let args = ["--show-keys", "--fail-on", "any"];
    let got = report(check(ORIGINAL, JOIN, &args), 1);
    let demo = report(
        cli().args(["demo", "--json"]).args(args).output().unwrap(),
        1,
    );
    assert_eq!(got, demo);
    assert_eq!(got["contribution_changed"], 1);
    let g = &got["findings"][0];
    assert_eq!(g["before"], g["after"]);
    assert_eq!(g["before"]["sum"], "1250");
    assert_eq!(g["changes"][0]["row_id"], 101);
    assert_eq!(g["changes"][0]["after"], 2);
    assert_eq!(g["changes"][1]["row_id"], 102);
    assert_eq!(g["changes"][1]["after"], 0);
}

#[test]
fn privacy_and_summary_policy() {
    let got = report(
        check(ORIGINAL, JOIN, &["--fail-on", "summary", "--limit", "1"]),
        0,
    );
    let g = &got["findings"][0];
    assert!(g.get("group_key").is_none());
    assert!(g["changes"][0].get("row_id").is_none());
    assert_eq!(g["changed_pairs"], 2);
    assert_eq!(g["changes"].as_array().unwrap().len(), 1);
}

#[test]
fn order_and_empty() {
    let reordered = "SELECT region group_key, id row_id, amount value FROM orders ORDER BY id DESC";
    assert_eq!(
        report(check(ORIGINAL, reordered, &["--fail-on", "any"]), 0)["unchanged"],
        1
    );
    let empty = "SELECT 1 group_key, 2 row_id, 3 value WHERE 0";
    assert_eq!(
        report(check(empty, empty, &[]), 0)["findings"],
        serde_json::json!([])
    );
    assert_eq!(report(check(empty, ORIGINAL, &[]), 0)["summary_changed"], 1);
}

#[test]
fn groups_cannot_cancel_each_other() {
    let a = "SELECT id group_key, id row_id, amount value FROM orders";
    let b = "SELECT id+10 group_key, id row_id, amount value FROM orders";
    assert_eq!(
        report(check(a, b, &["--fail-on", "summary"]), 1)["summary_changed"],
        6
    );
}

#[test]
fn duplicate_counts_with_identical_distinct_rows() {
    let a = "SELECT 1 group_key, 1 row_id, 5 value UNION ALL SELECT 1,2,5 UNION ALL SELECT 1,1,5";
    let b = "SELECT 1 group_key, 1 row_id, 5 value UNION ALL SELECT 1,2,5 UNION ALL SELECT 1,2,5";
    assert_eq!(report(check(a, b, &[]), 0)["contribution_changed"], 1);
}

#[test]
fn typed_keys_and_wide_sums() {
    let a = "SELECT 1 group_key, 7 row_id, 9223372036854775807 value FROM orders";
    let b = a.replace("7 row_id", "'7' row_id");
    let got = report(check(a, &b, &[]), 0);
    assert_eq!(got["contribution_changed"], 1);
    assert_eq!(got["findings"][0]["after"]["sum"], "27670116110564327421");
}

#[test]
fn invalid_input_never_passes() {
    for sql in [
        "DELETE FROM orders",
        "PRAGMA query_only=OFF",
        "ATTACH ':memory:' AS other",
        "SELECT 1 group_key, 1 row_id, 1 value; SELECT 2",
        "SELECT 1,2,3",
        "SELECT 1 group_key, NULL row_id, 1 value",
        "SELECT 1 group_key, 1 row_id, 1.5 value",
        "SELECT 1 group_key, 1 row_id, random() value",
        "SELECT ? group_key, 2 row_id, 3 value",
    ] {
        let out = check(ORIGINAL, sql, &[]);
        assert_eq!(out.status.code(), Some(2), "{sql}");
        assert!(out.stdout.is_empty());
    }
    assert_eq!(
        check(ORIGINAL, JOIN, &["--max-rows", "2"]).status.code(),
        Some(2)
    );
}

#[test]
fn one_unit_exposes_join_error() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("../examples/orders.sql"))
        .unwrap();
    db.execute("UPDATE orders SET amount=amount+1 WHERE id=101", [])
        .unwrap();
    let sum = |q: &str| {
        db.query_row(
            &format!(
                "SELECT sum(value) FROM ({})",
                q.trim().trim_end_matches(';')
            ),
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
    };
    assert_eq!((sum(ORIGINAL), sum(JOIN)), (1251, 1252));
}

const PROBE: &[&str] = &["--probe", "orders.id.amount"];

#[test]
fn verified_and_replayed_without_touching_source() {
    let got = report(
        check(
            ORIGINAL,
            JOIN,
            &[
                "--probe",
                "orders.id.amount",
                "--plan",
                "--show-keys",
                "--limit",
                "0",
            ],
        ),
        0,
    );
    let p = &got["probe"];
    assert_eq!(p["status"], "verified");
    assert_eq!(p["witness"]["row_id"], 101);
    assert_eq!(p["witness"]["original"], 500);
    assert_eq!(p["witness"]["replacement"], 501);
    assert_eq!(p["witness"]["before"]["sum"], "1251");
    assert_eq!(p["witness"]["after"]["sum"], "1252");
    assert!(!got["plans"]["before"].as_array().unwrap().is_empty());
    assert_ne!(got["plans"]["before"], got["plans"]["after"]);
}

#[test]
fn finds_boundary_even_if_baselines_match() {
    let a = "SELECT 1 group_key,id row_id, amount value FROM orders WHERE amount>=499";
    let b = a.replace(">=499", ">499");
    let got = report(
        check(a, &b, &["--probe", "orders.id.amount", "--fail-on", "any"]),
        1,
    );
    assert_eq!(got["unchanged"], 1);
    assert_eq!(got["probe"]["evaluated"], 2);
    let w = &got["probe"]["witness"];
    assert_eq!(w["replacement"], 499);
    assert_eq!(w["before"]["sum"], "999");
    assert_eq!(w["after"]["sum"], "500");
    assert!(w.get("row_id").is_none());
    assert!(w.get("group_key").is_none());
}

#[test]
fn bounded_search_and_existing_differences() {
    let got = report(
        check(
            ORIGINAL,
            ORIGINAL,
            &["--probe", "orders.id.amount", "--probe-rows", "1"],
        ),
        0,
    );
    assert_eq!(got["probe"]["status"], "not_found");
    assert_eq!(got["probe"]["evaluated"], 2);
    let got = report(
        check(
            ORIGINAL,
            &ORIGINAL.replace("amount AS", "amount+1 AS"),
            PROBE,
        ),
        0,
    );
    assert_eq!(got["probe"]["status"], "already_different");
    assert_eq!(got["probe"]["evaluated"], 0);
}

#[test]
fn rejects_unsafe_or_ambiguous_trials() {
    for target in [
        "orders.amount.id",
        "labels.order_id.label",
        "orders.id.id",
        "orders.id.amount;DELETE",
        "orders.id.missing",
    ] {
        let out = check(ORIGINAL, JOIN, &["--probe", target]);
        assert_eq!(out.status.code(), Some(2), "{target}");
        assert!(out.stdout.is_empty());
    }
    for sql in [
        "DELETE FROM orders",
        "SELECT 1 group_key,2 row_id,changes() value",
        "SELECT 1 group_key,2 row_id,unixepoch() value",
    ] {
        assert_eq!(check(ORIGINAL, sql, PROBE).status.code(), Some(2));
    }
}

#[test]
fn non_integer_source_is_explicitly_skipped() {
    let got = report(check(ORIGINAL, JOIN, &["--probe", "orders.id.region"]), 0);
    assert_eq!(got["probe"]["status"], "no_valid_trial");
}

#[test]
fn export_matches_sqlite() {
    let got = report(
        cli()
            .args([
                "replay",
                "--input",
                "examples/orders.jsonl",
                "--json",
                "--show-keys",
            ])
            .output()
            .unwrap(),
        0,
    );
    assert_eq!(got, report(check(ORIGINAL, JOIN, &["--show-keys"]), 0));
}

#[test]
fn export_requires_complete_frame() {
    let path = std::env::temp_dir().join(format!("witness-invalid-{}.jsonl", std::process::id()));
    let mut f = fs::File::create_new(&path).unwrap();
    use std::io::Write;
    f.write_all(b"[\"before\",1,1,1]\n").unwrap();
    drop(f);
    for data in [
        None,
        Some("[\"end\",1,0]\n[\"before\",1,2,3]"),
        Some("[\"end\",1,0]"),
        Some("[\"before\",1,null,1]\n[\"end\",1,0]"),
    ] {
        if let Some(s) = data {
            fs::write(&path, s).unwrap();
        }
        let output = cli()
            .args(["replay", "--input"])
            .arg(&path)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn report_escapes_data_and_never_overwrites() {
    let out = std::env::temp_dir().join(format!("witness-report-{}.html", std::process::id()));
    let args = ["--html", out.to_str().unwrap(), "--show-keys"];
    let a = "SELECT '<img src=x>' group_key, '</script>' row_id, 9 value";
    report(check(a, ORIGINAL, &args), 0);
    let html = fs::read_to_string(&out).unwrap();
    assert!(html.contains("&lt;img src=x&gt;") && !html.contains("<img src=x>"));
    assert_eq!(check(ORIGINAL, JOIN, &args).status.code(), Some(2));
    assert_eq!(fs::read_to_string(&out).unwrap(), html);
    fs::remove_file(out).unwrap();
}

#[test]
fn ordered_merge_is_exact_and_rejects_a_late_inversion() {
    let a = "SELECT 1 group_key,1 row_id,7 value UNION ALL SELECT 1,1,7 UNION ALL SELECT 1,'1',7 UNION ALL SELECT 3,1,9";
    let b = "SELECT 1 group_key,1 row_id,7 value UNION ALL SELECT 1,'1',7 UNION ALL SELECT 1,'1',7 UNION ALL SELECT 2,1,9";
    let got = report(check(a, b, &["--ordered", "--show-keys"]), 0);
    assert_eq!(got, report(check(a, b, &["--show-keys"]), 0));
    for flags in [vec!["--ordered"], vec!["--ordered", "--strict"]] {
        let out = check(&format!("{a} UNION ALL SELECT 1,1,1"), b, &flags);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn finds_closest_radius_across_rows() {
    let left = "SELECT 1 group_key,id row_id,amount value FROM orders WHERE (id=101 AND amount>=490) OR (id=102 AND amount>=497)";
    let right = left.replace(">=", ">");
    let out = report(
        check(
            left,
            &right,
            &[
                "--probe",
                "orders.id.amount",
                "--radius",
                "10",
                "--show-keys",
            ],
        ),
        0,
    );
    let w = &out["probe"]["witness"];
    assert_eq!(w["row_id"], 102);
    assert_eq!(w["replacement"], 497);
    let stopped = report(
        check(
            left,
            &right,
            &[
                "--probe",
                "orders.id.amount",
                "--radius",
                "10",
                "--trial-limit",
                "3",
                "--strict",
            ],
        ),
        2,
    );
    assert_eq!(stopped["probe"]["status"], "budget_exhausted");
}

#[test]
fn a_known_difference_does_not_mask_other_groups() {
    let a = "SELECT id group_key,id row_id,amount value FROM orders";
    let b = "SELECT id group_key,id row_id,CASE WHEN id=101 THEN amount+1 WHEN id=102 AND amount=502 THEN 0 ELSE amount END value FROM orders";
    let r = report(
        check(
            a,
            b,
            &[
                "--probe",
                "orders.id.amount",
                "--radius",
                "2",
                "--show-keys",
            ],
        ),
        0,
    );
    assert_eq!(r["summary_changed"], 1);
    assert_eq!(r["probe"]["witness"]["group_key"], 102);
    assert_eq!(r["probe"]["witness"]["replacement"], 502);
}

#[test]
fn counts_only_omits_details_and_errors() {
    let got = report(
        check(
            ORIGINAL,
            JOIN,
            &["--counts-only", "--probe", "orders.id.amount"],
        ),
        0,
    );
    assert_eq!(
        got,
        serde_json::json!({"schema_version":1,"mode":"counts_only","unchanged":0,"contribution_changed":1,"summary_changed":0,"probe":{"status":"verified","evaluated":1,"skipped":0}})
    );
    for sql in ["SELECT * FROM private_details", "DELETE FROM orders"] {
        let out = check(sql, JOIN, &["--counts-only"]);
        assert_eq!(out.status.code(), Some(2));
        assert!(!String::from_utf8_lossy(&out.stderr).contains(sql));
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn strict_mode_never_treats_empty_or_unexecutable_checks_as_success() {
    let empty = "SELECT 1 group_key, 1 row_id, 1 value WHERE 0";
    assert_eq!(check(empty, empty, &["--strict"]).status.code(), Some(2));
    assert_eq!(
        check(
            ORIGINAL,
            ORIGINAL,
            &["--strict", "--probe", "orders.id.region"]
        )
        .status
        .code(),
        Some(2)
    );
    assert_eq!(
        check(
            ORIGINAL,
            JOIN,
            &["--ordered", "--probe", "orders.id.amount"]
        )
        .status
        .code(),
        Some(2)
    );
}

#[test]
fn audit_tracks_sources_and_returns_a_minimal_valid_subset() {
    let out = report(
        cli()
            .args(["audit", "--demo", "--show-keys", "--fail-on", "any"])
            .output()
            .unwrap(),
        1,
    );
    assert_eq!(out["difference"]["unchanged"], 1);
    assert_eq!(out["tables"], serde_json::json!(["labels", "orders"]));
    assert_eq!(out["search"]["space"], 64);
    assert_eq!(out["search"]["status"], "verified");
    assert_eq!(out["search"]["witness"]["retained"], 1);
    assert_eq!(out["search"]["witness"]["difference"]["removed"], 1);
    let impacts = out["impact"].as_array().unwrap();
    assert_eq!(impacts.len(), 6);
    let order = impacts
        .iter()
        .find(|v| v["source"]["table"] == "orders" && v["source"]["id"][0] == 101)
        .unwrap();
    assert_eq!(order["constraints_valid"], false);
    assert_eq!(
        order["before"]["examples"][0]["cells"]["total"]["after"],
        750
    );
    assert_eq!(
        order["after"]["examples"][0]["cells"]["total"]["after"],
        250
    );
    assert!(out["search"]["rejected"].as_u64().unwrap() > 0);
}

#[test]
fn audit_keyed_cell_and_schema_diff() {
    let a = "SELECT id,region,amount, NULL marker,1 old FROM orders WHERE id<103";
    let b = "SELECT region,id,amount+1 amount, 'X' marker,1 new FROM orders WHERE id>101";
    let out = report(
        audit(
            a,
            b,
            &["--key", "region,id", "--show-keys", "--fail-on", "any"],
        ),
        1,
    );
    let d = &out["difference"];
    for field in ["added", "removed", "modified"] {
        assert_eq!(d[field], 1)
    }
    assert_eq!(d["cells"], serde_json::json!({"amount":1,"marker":1}));
    assert_eq!(d["columns_added"][0], "new");
    assert_eq!(d["columns_removed"][0], "old");
    assert_eq!(out["search"]["status"], "already_different");
}

#[test]
fn audit_proves_only_its_finite_domain_and_checks_budgets() {
    let a = "SELECT id, amount FROM orders";
    let b = "SELECT amount, id FROM orders ORDER BY id DESC";
    let args = ["--key", "id", "--vary", "orders.amount=501,502", "--strict"];
    let r = report(audit(a, b, &args), 0);
    assert_eq!(r["search"]["space"], 64);
    // 101 and 103 have referencing labels. They must stay, 102 may be absent.
    assert_eq!(r["search"]["tested"], 3 * 4 * 3);
    assert_eq!(r["search"]["rejected"], 28);
    assert_eq!(r["search"]["status"], "matched_in_domain");
    for limit in ["--trace-rows", "--worlds"] {
        let r = report(audit(a, b, &["--key", "id", limit, "1", "--strict"]), 2);
        assert!(r["search"]["sampled"] == true || r["search"]["status"] == "budget_exhausted");
    }
    let safe = report(audit(a, b, &["--key", "id", "--counts-only"]), 0);
    assert!(!safe.to_string().contains("orders"));
    assert!(!safe.to_string().contains("500"));
}

#[test]
fn audit_combines_two_edits_when_no_single_edit_can_expose_the_fault() {
    let a = "SELECT 1 id,count(*) n FROM orders WHERE amount=507";
    let b = "SELECT 1 id,min(count(*),1) n FROM orders WHERE amount=507";
    let r = report(
        audit(
            a,
            b,
            &["--key", "id", "--vary", "orders.amount=507", "--show-keys"],
        ),
        0,
    );
    assert_eq!(r["search"]["status"], "verified");
    assert_eq!(r["search"]["witness"]["retained"], 2);
    let edits = r["search"]["witness"]["changes"].as_array().unwrap();
    assert_eq!(
        edits
            .iter()
            .filter(|c| c["action"] == "set" && c["value"] == 507)
            .count(),
        2
    );
    assert_eq!(r["search"]["witness"]["difference"]["cells"]["n"], 1);
}

#[test]
fn audit_rejects_ambiguous_inputs_and_write_queries() {
    let a = "SELECT id,amount FROM orders";
    for sql in [
        "SELECT region id FROM orders",
        "SELECT NULL id",
        "SELECT id, id FROM orders",
        "DELETE FROM orders RETURNING id",
        "SELECT id,random() FROM orders",
    ] {
        let out = audit(a, sql, &["--key", "id"]);
        assert_eq!(out.status.code(), Some(2), "{sql}");
        assert!(out.stdout.is_empty());
    }
    assert_eq!(
        audit(a, a, &["--key", "id", "--vary", "orders.id=9"])
            .status
            .code(),
        Some(2)
    );
    let r = report(audit(a, a, &["--key", "id", "--trace-rows", "0"]), 0);
    assert_eq!(r["search"]["status"], "disabled");
}

#[test]
fn lineage_separates_valid_joint_causes_from_invalid_single_removals() {
    let r = report(
        cli()
            .args([
                "audit",
                "--demo",
                "--lineage",
                "--depth",
                "3",
                "--column",
                "total",
                "--focus",
                "[\"TR\"]",
                "--show-keys",
            ])
            .output()
            .unwrap(),
        0,
    );
    let l = &r["lineage"];
    assert_eq!(
        l["tested"].as_u64().unwrap() + l["rejected"].as_u64().unwrap(),
        41
    );
    assert_eq!(l["queries"][0]["origins"]["region"]["column"], "region");
    assert_eq!(l["queries"][1]["origins"]["total"], Value::Null);
    assert!(l["queries"][0]["reads"].get("labels").is_none());
    assert_eq!(l["queries"][1]["reads"]["labels"][0], "order_id");
    let cell = &l["cells"][0];
    assert_eq!(cell["baseline"][0]["display"], "1250");
    let original = cell["effects"][0].as_array().unwrap();
    assert_eq!(original.len(), 3);
    let revised = cell["effects"][1].as_array().unwrap();
    assert_eq!(revised.len(), 3);
    assert!(
        revised
            .iter()
            .all(|e| e["sources"].as_array().unwrap().len() == 1)
    );
    let triple = original
        .iter()
        .find(|e| e["sources"].as_array().unwrap().len() == 3)
        .unwrap();
    assert_eq!(triple["result"]["display"], "750");
    let ids = triple["sources"].as_array().unwrap();
    assert!(
        ids.iter()
            .any(|i| l["sources"][i.as_u64().unwrap() as usize]["id"][0] == 101)
    );
    assert_eq!(l["cells"].as_array().unwrap().len(), 1);
}
#[test]
fn lineage_finds_a_masked_max_and_does_not_publish_values_by_default() {
    let sql = "SELECT 1 AS id, max(CASE WHEN order_id=101 THEN 5 ELSE 1 END) AS peak FROM labels";
    let r = report(
        audit(
            sql,
            sql,
            &[
                "--key",
                "id",
                "--lineage",
                "--column",
                "peak",
                "--show-keys",
            ],
        ),
        0,
    );
    let cell = &r["lineage"]["cells"][0];
    for effects in cell["effects"].as_array().unwrap() {
        assert_eq!(effects.as_array().unwrap().len(), 1);
        assert_eq!(effects[0]["sources"], serde_json::json!([0, 1]));
        assert_eq!(effects[0]["result"]["display"], "1");
    }
    let hidden = report(
        audit(sql, sql, &["--key", "id", "--lineage", "--depth", "1"]),
        0,
    );
    assert_eq!(
        hidden["lineage"]["cells"][0]["effects"][0],
        serde_json::json!([])
    );
    assert!(hidden["lineage"]["cells"][0].get("key").is_none());
    assert!(hidden["lineage"]["sources"][0].get("id").is_none());
    assert!(
        hidden["lineage"]["cells"][0]["baseline"][0]
            .get("display")
            .is_none()
    );
    let counts = report(
        audit(sql, sql, &["--key", "id", "--lineage", "--counts-only"]),
        0,
    );
    assert!(!counts.to_string().contains("labels"));
    assert!(counts.get("lineage").is_none());
}
#[test]
fn lineage_preserves_exact_ids_missing_rows_nulls_and_escaped_values() {
    let a = "SELECT id, amount AS aliased, NULL AS comment FROM orders";
    let b = "SELECT id, amount+1 AS aliased, '</script><img src=x>' AS comment FROM orders WHERE id!=102";
    let flags = [
        "--key",
        "id",
        "--lineage",
        "--focus",
        "[102]",
        "--column",
        "comment",
        "--show-keys",
        "--trace-rows",
        "0",
    ];
    let r = report(audit(a, b, &flags), 0);
    let l = &r["lineage"];
    assert_eq!(l["queries"][0]["origins"]["aliased"]["column"], "amount");
    assert_eq!(l["queries"][1]["origins"]["aliased"], Value::Null);
    assert_eq!(l["cells"][0]["baseline"][0]["display"], "null");
    assert_eq!(l["cells"][0]["baseline"][1]["present"], false);
    for arg in ["[\"102\"]", "[999]", "[null]", "bad"] {
        assert_eq!(
            audit(a, b, &["--key", "id", "--lineage", "--focus", arg])
                .status
                .code(),
            Some(2)
        );
    }
    let file = std::env::temp_dir().join(format!("lineage-{}.html", std::process::id()));
    let x = "SELECT 9223372036854775807 id,'</script><img src=x>' payload";
    let got = report(
        audit(
            x,
            x,
            &[
                "--key",
                "id",
                "--lineage",
                "--show-keys",
                "--html",
                file.to_str().unwrap(),
            ],
        ),
        0,
    );
    assert_eq!(got["lineage"]["cells"][0]["key"], "[9223372036854775807]");
    let html = fs::read_to_string(&file).unwrap();
    assert!(!html.contains("</script><img") && html.contains("\\u003c/script\\u003e"));
    fs::remove_file(file).unwrap();
}

#[test]
fn lineage_policy_reports_changed_sources_on_equal_results() {
    let flags = [
        "--key",
        "id",
        "--trace-rows",
        "0",
        "--lineage",
        "--fail-on",
        "lineage",
        "--strict",
    ];
    let a = "SELECT 1 id,id AS origin FROM orders WHERE id=103";
    let b = "SELECT 1 id,order_id AS origin FROM labels WHERE order_id=103";
    let out = report(audit(a, b, &flags), 1);
    assert_eq!(out["difference"]["unchanged"], 1);
    assert_eq!(
        out["lineage"]["changed_origins"],
        serde_json::json!(["origin"])
    );
    assert_eq!(audit(a, a, &flags).status.code(), Some(0));
    let unknown = "SELECT 1 id,103 AS origin";
    assert_eq!(audit(a, unknown, &flags).status.code(), Some(2));
    let out = report(
        cli()
            .args([
                "audit",
                "--demo",
                "--lineage",
                "--depth",
                "3",
                "--fail-on",
                "lineage",
                "--counts-only",
            ])
            .output()
            .unwrap(),
        1,
    );
    assert_eq!(out["lineage_changes"], 2);
    assert_eq!(
        cli()
            .args(["demo", "--fail-on", "lineage"])
            .output()
            .unwrap()
            .status
            .code(),
        Some(2)
    );
}

#[test]
fn expressions_separate_join_keys_from_aggregate_inputs() {
    let r = report(
        cli()
            .args(["audit", "--demo", "--lineage", "--trace-rows", "0"])
            .output()
            .unwrap(),
        0,
    );
    let queries = &r["lineage"]["queries"];
    for side in [0, 1] {
        let f = &queries[side]["formula"];
        assert_eq!(
            f["outputs"]["total"],
            serde_json::json!([{"input":"orders.amount","steps":["SUM"]}])
        );
        assert_eq!(
            f["outputs"]["orders"],
            serde_json::json!([{"input":"*","steps":["COUNT"]}])
        );
        assert_eq!(f["partial"], false);
    }
    assert_eq!(
        queries[1]["formula"]["controls"].as_array().unwrap().len(),
        3
    );
    assert_eq!(
        queries[1]["formula"]["controls"][0]["input"],
        "labels.order_id"
    );
}

#[test]
fn expressions_follow_ctes_and_redact_constants() {
    let a = "WITH net AS (SELECT id,amount*2 AS fee FROM orders WHERE region='PRIVATE') SELECT 1 AS id,coalesce(sum(fee),0) AS total FROM net";
    let r = report(
        audit(a, a, &["--key", "id", "--lineage", "--trace-rows", "0"]),
        0,
    );
    let f = &r["lineage"]["queries"][0]["formula"];
    assert_eq!(
        f["outputs"]["total"],
        serde_json::json!([{"input":"orders.amount","steps":["*","net.fee","SUM","COALESCE"]}])
    );
    assert_eq!(f["controls"][0]["input"], "orders.region");
    assert!(!r.to_string().contains("PRIVATE"));
}

#[test]
fn expressions_fall_back_on_ambiguous_or_unsupported_paths() {
    let a = "SELECT 1 id, SUM(amount) AS total FROM orders o JOIN labels l ON o.id=l.order_id";
    let b = "SELECT * FROM (SELECT 1 id, 3 AS total) AS x";
    let r = report(
        audit(a, b, &["--key", "id", "--lineage", "--trace-rows", "0"]),
        0,
    );
    let q = &r["lineage"]["queries"];
    assert_eq!(q[0]["formula"]["partial"], true);
    assert!(q[0]["formula"]["outputs"].get("total").is_none());
    assert_eq!(q[1]["formula"], Value::Null);
}

#[test]
fn union_maps_positions_across_nested_scopes_and_ignores_single_arm_metadata() {
    let sql="WITH u AS (SELECT id AS z,amount AS a FROM orders UNION SELECT order_id+1000 AS a,length(label) AS z FROM labels)
        SELECT d.z AS id, d.a AS val FROM (SELECT z,a FROM u) AS d";
    let r = report(
        audit(sql, sql, &["--key", "id", "--lineage", "--trace-rows", "0"]),
        0,
    );
    let q = &r["lineage"]["queries"][0];
    assert!(q["origins"]["id"].is_null());
    assert_eq!(q["formula"]["partial"], false);
    assert_eq!(
        q["formula"]["outputs"]["val"],
        serde_json::json!([
            {"input":"labels.label","steps":["LENGTH","UNION [2]","u.a","d.a"]},
            {"input":"orders.amount","steps":["UNION [1]","u.a","d.a"]}
        ])
    );
}
#[test]
fn unresolved_union_arm_cannot_imply_a_complete_path() {
    let sql = "SELECT id,amount AS val FROM orders UNION ALL SELECT 2000,MAX(amount) FROM orders o JOIN labels l ON o.id=l.order_id";
    let r = report(
        audit(sql, sql, &["--key", "id", "--lineage", "--trace-rows", "0"]),
        0,
    );
    let q = &r["lineage"]["queries"][0];
    assert_eq!(q["formula"]["partial"], true);
    assert!(q["formula"]["outputs"].get("val").is_none());
    assert!(q["origins"]["val"].is_null());
}
#[test]
fn scalar_subquery_resolves_local_and_correlated_aliases() {
    let sql = "SELECT o.id,(SELECT max(length(l.label)) FROM labels l WHERE l.order_id=o.id) AS n FROM orders o";
    let r = report(
        audit(sql, sql, &["--key", "id", "--lineage", "--trace-rows", "0"]),
        0,
    );
    let f = &r["lineage"]["queries"][0]["formula"];
    assert_eq!(f["partial"], false);
    assert_eq!(
        f["outputs"]["n"],
        serde_json::json!([
            {"input":"labels.label","steps":["LENGTH","MAX","SCALAR"]}
        ])
    );
    assert_eq!(f["controls"][0]["input"], "labels.order_id");
    assert_eq!(f["controls"][1]["input"], "orders.id");
}
#[test]
fn window_path_drift_is_separate_from_observed_effects() {
    let a = "SELECT id, SUM(amount) OVER (ORDER BY region,id) AS n FROM orders";
    let b = "SELECT id, SUM(amount) OVER (ORDER BY id,region) AS n FROM orders";
    let r = report(
        audit(
            a,
            b,
            &[
                "--key",
                "id",
                "--lineage",
                "--trace-rows",
                "0",
                "--fail-on",
                "lineage",
            ],
        ),
        0,
    );
    assert_eq!(r["lineage"]["changed_paths"], serde_json::json!(["n"]));
    assert_eq!(r["lineage"]["changed_effects"], serde_json::json!([]));
    assert_eq!(r["lineage"]["changed_origins"], serde_json::json!([]));
}
#[test]
fn unknown_compound_projection_does_not_claim_one_origin() {
    let sql = "SELECT * FROM orders UNION ALL SELECT id+10,region,amount FROM orders";
    let r = report(
        audit(sql, sql, &["--key", "id", "--lineage", "--trace-rows", "0"]),
        0,
    );
    let q = &r["lineage"]["queries"][0];
    assert!(q["formula"].is_null() && q["origins"]["amount"].is_null());
}
#[test]
fn named_and_inline_windows_keep_inputs_local_and_offsets_private() {
    let sql = "SELECT id, SUM(amount) OVER w AS running,
        row_number() OVER (ORDER BY amount ASC) AS pos FROM orders
        WINDOW w AS (PARTITION BY region ORDER BY id DESC NULLS LAST ROWS 91827 PRECEDING)";
    let r = report(
        audit(sql, sql, &["--key", "id", "--lineage", "--trace-rows", "0"]),
        0,
    );
    let f = &r["lineage"]["queries"][0]["formula"];
    assert_eq!(f["partial"], false);
    assert_eq!(f["controls"], serde_json::json!([]));
    assert_eq!(f["outputs"]["running"][1]["role"], "order");
    assert_eq!(
        f["outputs"]["running"][1]["steps"][0],
        "ORDER BY DESC NULLS LAST"
    );
    assert_eq!(f["outputs"]["running"][2]["role"], "partition");
    assert_eq!(
        f["outputs"]["pos"],
        serde_json::json!([
            {"input":"*","steps":["ROW_NUMBER OVER"]},
            {"input":"orders.amount","role":"order","steps":["ORDER BY ASC","ROW_NUMBER OVER"]}
        ])
    );
    assert!(!r.to_string().contains("91827"));
}

#[test]
fn focused_join_prioritizes_the_value_table_before_the_join_key() {
    let sql = "SELECT o.id AS k, l.label AS value FROM orders o JOIN labels l ON o.id=l.order_id WHERE o.id>=103";
    let r = report(
        audit(
            sql,
            sql,
            &[
                "--key",
                "k",
                "--lineage",
                "--column",
                "value",
                "--focus",
                "[103]",
                "--trace-rows",
                "1",
                "--show-keys",
            ],
        ),
        0,
    );
    let l = &r["lineage"];
    assert_eq!(l["prioritized"], 1);
    assert_eq!(l["candidate_truncated"], true);
    assert_eq!(l["sources"][0]["table"], "labels");
    assert_eq!(l["sources"][0]["id"][0], 3);
    assert_eq!(l["cells"][0]["effects"][0][0]["result"]["present"], false);
}
#[test]
fn focus_only_scopes_even_baseline_and_trials_but_normal_focus_keeps_global_diff() {
    let sql = "SELECT id,amount FROM orders; -- preserved";
    let other = "SELECT id,amount+CASE WHEN id=101 THEN 1 ELSE 0 END AS amount FROM orders";
    let flags = [
        "--key",
        "id",
        "--lineage",
        "--focus",
        "[102]",
        "--trace-rows",
        "1",
        "--show-keys",
    ];
    let full = report(audit(sql, other, &flags), 0);
    assert_eq!(full["difference"]["modified"], 1);
    let mut flags = flags.to_vec();
    flags.extend(["--focus-only", "--max-rows", "1"]);
    let r = report(audit(sql, other, &flags), 0);
    assert_eq!(r["scope"], "focus_only");
    assert_eq!(r["difference"]["modified"], 0);
    assert_eq!(r["difference"]["unchanged"], 1);
    assert_eq!(r["lineage"]["sources"][0]["id"][0], 102);
    assert_eq!(
        r["lineage"]["cells"][0]["effects"][0][0]["result"]["present"],
        false
    );
}
#[test]
fn focus_only_rejects_unbound_inputs_and_ambiguous_keys() {
    for sql in [
        "SELECT id,amount FROM orders WHERE id=?1",
        "SELECT id,amount,amount FROM orders",
        "SELECT id+0 AS id,amount FROM orders",
    ] {
        let p = audit(
            sql,
            sql,
            &[
                "--key",
                "id",
                "--lineage",
                "--focus",
                "[103]",
                "--focus-only",
            ],
        );
        assert_eq!(p.status.code(), Some(2));
        assert!(p.stdout.is_empty());
    }
}
#[test]
fn unsupported_focus_uses_explicitly_sampled_fallback() {
    let sql = "WITH src AS (SELECT id, amount FROM orders LIMIT 3) SELECT id,amount FROM src";
    let r = report(
        audit(
            sql,
            sql,
            &[
                "--key",
                "id",
                "--lineage",
                "--focus",
                "[103]",
                "--trace-rows",
                "1",
                "--strict",
                "--fail-on",
                "lineage",
            ],
        ),
        2,
    );
    assert_eq!(r["lineage"]["sampled"], true);
    assert_eq!(r["lineage"]["prioritized"], 0);
    // The first sampled order still has two referencing labels.
    assert_eq!(r["lineage"]["tested"], 0);
    assert_eq!(r["lineage"]["rejected"], 1);
}

fn focused_line(sql: &str, focus: &str, limit: &str) -> Value {
    report(
        audit(
            sql,
            sql,
            &[
                "--key",
                "id",
                "--lineage",
                "--column",
                "val",
                "--focus",
                focus,
                "--focus-only",
                "--trace-rows",
                limit,
                "--depth",
                "1",
                "--worlds",
                "1",
                "--show-keys",
            ],
        ),
        0,
    )["lineage"]
        .clone()
}

fn matched_sources(g: &Value) -> Vec<(String, i64)> {
    let mut ids = g["discovery"][0]["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            let r = &g["sources"][i.as_u64().unwrap() as usize];
            (
                r["table"].as_str().unwrap().to_owned(),
                r["id"][0].as_i64().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    ids.sort();
    ids
}
#[test]
fn cte_tracks_group_members_across_join_and_having() {
    let q="WITH eligible AS (SELECT id,amount FROM orders WHERE id<>102),
        grouped AS (SELECT o.id,SUM(o.amount) AS val FROM eligible o JOIN labels l ON l.order_id=o.id
                    GROUP BY o.id HAVING count(*)>0) SELECT id,val FROM grouped";
    let g = focused_line(q, "[103]", "2");
    assert_eq!(
        matched_sources(&g),
        [("labels".into(), 3), ("orders".into(), 103)]
    );
    assert_eq!(g["discovery"][0]["selects"], 3);
    assert_eq!(g["rejected"], 1);
}
#[test]
fn distinct_union_preserves_both_origins_even_for_null_peers() {
    let q = "WITH u(id,val) AS (
        SELECT id,NULL FROM orders WHERE id=103 UNION
        SELECT order_id AS val,NULL AS id FROM labels WHERE order_id=103)
        SELECT id,val FROM u";
    let g = focused_line(q, "[103]", "2");
    assert_eq!(
        matched_sources(&g),
        [("labels".into(), 3), ("orders".into(), 103)]
    );
    assert_eq!(g["discovery"][0]["unions"], 1);
    assert_eq!(g["cells"][0]["effects"][0], serde_json::json!([]));
}
#[test]
fn selected_window_is_scoped_across_renames() {
    let q="WITH w AS (SELECT id, SUM(amount) OVER alpha AS pick, SUM(amount) OVER (ORDER BY id) AS other
        FROM orders WINDOW alpha AS (PARTITION BY region ORDER BY id DESC ROWS 1 PRECEDING))
        SELECT id,pick AS val,other FROM w";
    let g = focused_line(q, "[102]", "2");
    assert_eq!(
        matched_sources(&g),
        [("orders".into(), 102), ("orders".into(), 103)]
    );
    assert_eq!(g["candidate_truncated"], false);
}
#[test]
fn offset_and_peer_frames_include_shifted_records() {
    for (window, target, ids) in [
        (
            "lag(amount,2) OVER (ORDER BY id)",
            "[103]",
            vec![101, 102, 103],
        ),
        ("lead(amount,1) OVER (ORDER BY id)", "[101]", vec![101, 102]),
        (
            "sum(amount) OVER (ORDER BY amount RANGE BETWEEN CURRENT ROW AND CURRENT ROW)",
            "[102]",
            vec![101, 102],
        ),
        (
            "sum(amount) OVER (ORDER BY id ROWS BETWEEN 1 FOLLOWING AND 1 FOLLOWING)",
            "[102]",
            vec![102, 103],
        ),
    ] {
        let g = focused_line(
            &format!("SELECT id,{window} AS val FROM orders"),
            target,
            "3",
        );
        assert_eq!(
            matched_sources(&g).iter().map(|x| x.1).collect::<Vec<_>>(),
            ids,
            "{window}"
        );
    }
}
#[test]
fn repeated_cte_uses_all_parent_links_and_deduplicates_ids() {
    let q = "WITH r AS (SELECT id,amount FROM orders)
        SELECT a.id,b.amount AS val FROM r a JOIN r b ON a.id+1=b.id";
    let g = focused_line(q, "[102]", "2");
    assert_eq!(
        matched_sources(&g),
        [("orders".into(), 102), ("orders".into(), 103)]
    );
    assert_eq!(g["prioritized"], 2);
}
#[test]
fn staged_candidates_never_publish_private_keys_without_opt_in() {
    let q = "WITH r AS (SELECT id,region,amount FROM orders) SELECT id, SUM(amount) OVER (PARTITION BY region ORDER BY id) AS val FROM r";
    let g = report(
        audit(
            q,
            q,
            &[
                "--key",
                "id",
                "--lineage",
                "--focus",
                "[102]",
                "--trace-rows",
                "2",
                "--worlds",
                "1",
            ],
        ),
        0,
    )["lineage"]
        .clone();
    assert_eq!(g["discovery"][0]["matched"], 2);
    assert!(g["discovery"][0].get("ids").is_none());
    assert!(!g.to_string().contains("102"));
}

#[test]
fn overlapping_frames_keep_rows_requested_by_more_than_one_target() {
    let sql="WITH running AS (
        SELECT region,id,SUM(amount) OVER (ORDER BY id ROWS UNBOUNDED PRECEDING) AS balance FROM orders)
        SELECT region AS id, SUM(balance) AS val FROM running WHERE id>=102 GROUP BY region";
    let g = focused_line(sql, r#"["TR"]"#, "3");
    assert_eq!(
        matched_sources(&g),
        [
            ("orders".into(), 101),
            ("orders".into(), 102),
            ("orders".into(), 103)
        ]
    );
}

#[test]
fn recursive_walk_reaches_ancestors_not_siblings() {
    let sql = "WITH RECURSIVE walk(id,val) AS (
        SELECT id,amount FROM orders WHERE id=101 UNION ALL
        SELECT o.id,w.val+o.amount FROM orders o JOIN walk w ON o.id=w.id+1
    ) SELECT id,val FROM walk";
    let g = focused_line(sql, "[102]", "2");
    assert_eq!(
        matched_sources(&g),
        [("orders".into(), 101), ("orders".into(), 102)]
    );
    assert_eq!(g["discovery"][0]["recursive_ctes"], 1);
    assert_eq!(g["cells"][0]["baseline"][0]["display"], "1000");
    let paths = &g["queries"][0]["formula"]["outputs"]["val"];
    assert!(paths.to_string().contains("RECURSIVE walk.val"));
    assert!(!g.to_string().contains("\\u0000"));
}
#[test]
fn recursive_distinct_cycle_terminates_with_all_predecessors() {
    let sql = "WITH RECURSIVE seen(id) AS (
        SELECT 101 UNION
        SELECT o.id FROM seen s JOIN orders o ON o.id=CASE WHEN s.id=103 THEN 101 ELSE s.id+1 END
    ) SELECT id,id AS val FROM seen";
    let g = focused_line(sql, "[103]", "3");
    assert_eq!(
        matched_sources(&g),
        [
            ("orders".into(), 101),
            ("orders".into(), 102),
            ("orders".into(), 103)
        ]
    );
    assert_eq!(g["discovery"][0]["recursive_ctes"], 1);
}
#[test]
fn grouping_filters_groups_before_window_membership() {
    let q = "SELECT id, CAST(SUM(SUM(amount)) OVER w AS BIGINT) AS val FROM orders
        GROUP BY id HAVING id<>102 WINDOW w AS (ORDER BY id ROWS 1 PRECEDING)";
    let g = focused_line(q, "[103]", "2");
    assert_eq!(g["discovery"][0]["grouped_windows"], 1);
    assert_eq!(
        matched_sources(&g),
        [("orders".into(), 101), ("orders".into(), 103)]
    );
    assert_eq!(g["cells"][0]["baseline"][0]["display"], "750");
}
#[test]
fn grouped_window_reaches_every_group_member_and_respects_partition() {
    let q = "SELECT order_id AS id, SUM(COUNT(*)) OVER (ORDER BY order_id ROWS 1 PRECEDING) AS val FROM labels GROUP BY order_id";
    let g = focused_line(q, "[103]", "3");
    assert_eq!(g["cells"][0]["baseline"][0]["display"], "3");
    assert_eq!(
        matched_sources(&g),
        [
            ("labels".into(), 1),
            ("labels".into(), 2),
            ("labels".into(), 3)
        ]
    );
    let q = "SELECT order_id AS id, SUM(COUNT(*)) OVER (PARTITION BY order_id ORDER BY order_id ROWS 1 PRECEDING) AS val FROM labels GROUP BY order_id";
    assert_eq!(
        matched_sources(&focused_line(q, "[103]", "1")),
        [("labels".into(), 3)]
    );
}

#[test]
fn partition_lookup_preserves_where_and_qualified_columns() {
    let q = "SELECT o.id, SUM(SUM(o.amount)) OVER (PARTITION BY o.region ORDER BY o.id ROWS 1 PRECEDING) AS val
        FROM orders AS o WHERE o.id=101 OR o.id=103 -- include both
        GROUP BY o.region,o.id HAVING SUM(o.amount)>0";
    let g = focused_line(q, "[103]", "2");
    assert_eq!(g["discovery"][0]["partition_filter"], "lookup");
    assert_eq!(
        matched_sources(&g),
        [("orders".into(), 101), ("orders".into(), 103)]
    );
    assert_eq!(g["cells"][0]["baseline"][0]["display"], "750");
}

#[test]
fn partition_key_retains_complete_frame_and_binds_composite_id() {
    let q = "SELECT id,region AS area,SUM(SUM(amount)) OVER w AS val FROM orders
       GROUP BY region,id WINDOW w AS (PARTITION BY region ORDER BY id ROWS 1 PRECEDING)";
    let g = report(
        audit(
            q,
            q,
            &[
                "--key",
                "id,area",
                "--lineage",
                "--column",
                "val",
                "--focus",
                r#"[103,"TR"]"#,
                "--focus-only",
                "--trace-rows",
                "2",
                "--depth",
                "1",
                "--worlds",
                "1",
                "--show-keys",
            ],
        ),
        0,
    );
    assert_eq!(g["lineage"]["discovery"][0]["partition_filter"], "key");
    assert_eq!(
        matched_sources(&g["lineage"]),
        [("orders".into(), 102), ("orders".into(), 103)]
    );
}

#[test]
fn incompatible_windows_cannot_discard_partitions() {
    let q = "SELECT id,SUM(SUM(amount)) OVER (PARTITION BY amount ORDER BY id) AS local_sum,
        SUM(SUM(amount)) OVER (ORDER BY id) AS val FROM orders GROUP BY amount,id";
    let g = focused_line(q, "[103]", "3");
    assert!(g["discovery"][0].get("partition_filter").is_none());
    assert_eq!(g["cells"][0]["baseline"][0]["display"], "1250");
    assert_eq!(matched_sources(&g).len(), 3);
}

#[test]
fn intersect_tracks_both_arms_and_matching_nulls() {
    let q = "SELECT id,NULL AS val FROM orders INTERSECT SELECT order_id,NULL FROM labels";
    let g = focused_line(q, "[101]", "3");
    assert_eq!(g["discovery"][0]["intersects"], 1);
    assert_eq!(
        matched_sources(&g),
        [
            ("labels".into(), 1),
            ("labels".into(), 2),
            ("orders".into(), 101)
        ]
    );
    assert!(g["queries"][0]["origins"]["id"].is_null());
    assert_eq!(g["cells"][0]["baseline"][0]["display"], "null");
}

#[test]
fn except_sees_both_blockers_of_an_absent_key() {
    let q = "SELECT id,1 AS val FROM orders EXCEPT SELECT order_id,1 FROM labels";
    let r = report(
        audit(
            q,
            q,
            &[
                "--key",
                "id",
                "--focus",
                "[101]",
                "--column",
                "val",
                "--lineage",
                "--all-effects",
                "--trace-rows",
                "3",
                "--depth",
                "2",
                "--show-keys",
                "--worlds",
                "1",
            ],
        ),
        0,
    );
    let g = &r["lineage"];
    assert_eq!(g["discovery"][0]["excepts"], 1);
    assert_eq!(g["prioritized"], 3);
    let effect = &g["cells"][0]["effects"][0][0];
    assert_eq!(effect["sources"].as_array().unwrap().len(), 2);
    assert_eq!(effect["result"]["display"], "1");
}

#[test]
fn sqlite_mixed_sets_follow_left_to_right_order() {
    let q = "SELECT id,1 AS val FROM orders UNION SELECT id,1 FROM orders WHERE id=102
           INTERSECT SELECT order_id,1 FROM labels";
    let g = focused_line(q, "[103]", "2");
    assert_eq!(
        matched_sources(&g),
        [("labels".into(), 3), ("orders".into(), 103)]
    );
    let paths = &g["queries"][0]["formula"]["outputs"]["id"];
    assert_eq!(
        paths[0]["steps"],
        serde_json::json!(["UNION [1]", "INTERSECT [1]"])
    );
    assert_eq!(paths[2]["input"], "labels.order_id");
    assert_eq!(paths[2]["role"], "membership");
}

#[test]
fn correlated_count_identifies_inner_and_outer_keys() {
    let q =
        "SELECT o.id,(SELECT count(*) FROM labels l WHERE l.order_id=o.id) AS val FROM orders o";
    let g = focused_line(q, "[101]", "3");
    assert_eq!(g["discovery"][0]["subqueries"], 1);
    assert_eq!(
        matched_sources(&g),
        [
            ("labels".into(), 1),
            ("labels".into(), 2),
            ("orders".into(), 101)
        ]
    );
    assert_eq!(g["cells"][0]["baseline"][0]["display"], "2");
}

#[test]
fn record_changes_cover_all_outputs_and_do_not_confuse_missing_with_null() {
    let q = "SELECT id,NULL AS x,amount, SUM(amount) OVER (ORDER BY id) AS balance FROM orders";
    let r = report(
        audit(
            q,
            q,
            &[
                "--lineage",
                "--key",
                "id",
                "--source",
                "orders=[102]",
                "--all-effects",
                "--vary",
                "orders.amount=700",
                "--show-keys",
                "--limit",
                "0",
                "--worlds",
                "1",
            ],
        ),
        0,
    );
    let g = &r["lineage"];
    assert_eq!(g["cells"].as_array().unwrap().len(), 0);
    let events = &g["record_effects"];
    let deleted = events[0]["changes"][0].as_array().unwrap();
    assert_eq!(deleted.len(), 4);
    assert!(deleted.iter().any(|c| c["column"] == "x"
        && c["before"]["display"] == "null"
        && c["after"]["present"] == false));
    assert_eq!(events[1]["changes"][0].as_array().unwrap().len(), 3);
    assert_eq!(events[1]["changes"][0][2]["after"]["display"], "1450");
}

#[test]
fn record_mode_rejects_mismatched_source_and_partial_output() {
    let q = "SELECT id,amount FROM orders";
    for arg in [
        "orders=[999]",
        "orders=[102,3]",
        "other=[102]",
        "orders=[null]",
    ] {
        assert_eq!(
            audit(
                q,
                q,
                &["--lineage", "--all-effects", "--key", "id", "--source", arg]
            )
            .status
            .code(),
            Some(2)
        );
    }
    assert_eq!(
        audit(
            q,
            q,
            &[
                "--lineage",
                "--all-effects",
                "--key",
                "id",
                "--focus",
                "[102]",
                "--focus-only"
            ]
        )
        .status
        .code(),
        Some(2)
    );
}

fn explained(a: &str, b: &str, target: &str, n: &str) -> Value {
    report(
        audit(
            a,
            b,
            &[
                "--key",
                "id",
                "--lineage",
                "--explain",
                "--focus",
                target,
                "--column",
                "val",
                "--trace-rows",
                n,
                "--depth",
                "1",
                "--worlds",
                "1",
                "--show-keys",
            ],
        ),
        0,
    )["lineage"]["explanation"]
        .clone()
}

#[test]
fn sampling_does_not_credit_invalid_or_missing_outcomes() {
    let flags = [
        "--lineage",
        "--focus",
        "[1]",
        "--key",
        "id",
        "--column",
        "val",
        "--explain",
        "--trace-rows",
        "3",
        "--depth",
        "1",
        "--explain-budget",
        "3",
        "--shapley-samples",
        "100",
        "--show-keys",
    ];
    for (sql, reason) in [
        (
            "SELECT 1 id,SUM(order_id) val FROM labels",
            "non_integer_or_missing",
        ),
        ("SELECT 1 id,COUNT(*) val FROM orders", "invalid_subsets"),
    ] {
        let data = report(audit(sql, sql, &flags), 0);
        let e = &data["lineage"]["explanation"];
        assert_eq!(e["attribution"], reason);
        assert_eq!(e["sampling"]["permutations"], 0);
        assert!(e["records"][0].get("estimate").is_none());
    }
}

#[test]
fn sampling_checks_bounds_and_keeps_column_uncertainty_separate() {
    let a = "SELECT 1 id,COUNT(*)*5 val,SUM(order_id) extra FROM labels";
    let b = "SELECT 1 id,COUNT(*)*4 val,SUM(order_id) extra FROM labels";
    let flags = [
        "--lineage",
        "--focus",
        "[1]",
        "--key",
        "id",
        "--column",
        "val",
        "--also-column",
        "extra",
        "--explain",
        "--trace-rows",
        "3",
        "--depth",
        "1",
        "--explain-budget",
        "3",
        "--shapley-samples",
        "128",
        "--show-keys",
    ];
    let data = report(audit(a, b, &flags), 0);
    let e = &data["lineage"]["explanation"];
    assert_eq!(e["attribution"], "sampled_shapley");
    assert_eq!(e["records"][0]["estimate"]["gap_share"]["mean"], -1.0);
    assert_eq!(e["additional"][0]["attribution"], "non_integer_or_missing");
    for extra in [
        ["--shapley-bound", "4"],
        ["--candidate-pool", "2"],
        ["--screen-budget", "30"],
    ] {
        let mut bad = flags.to_vec();
        bad.extend(extra);
        let p = audit(a, b, &bad);
        assert_eq!(p.status.code(), Some(2));
        assert!(p.stdout.is_empty());
    }
}

#[test]
fn grouped_candidates_never_expand_the_exact_universe() {
    let a = "SELECT 1 id,COUNT(*) val FROM labels";
    let b = "SELECT 1 id,COUNT(*)+COUNT(CASE WHEN label='c' THEN 1 END) val FROM labels";
    let flags = [
        "--lineage",
        "--focus",
        "[1]",
        "--key",
        "id",
        "--column",
        "val",
        "--explain",
        "--trace-rows",
        "1",
        "--candidate-pool",
        "3",
        "--screen-budget",
        "5",
        "--show-keys",
    ];
    let data = report(audit(a, b, &flags), 0);
    let graph = &data["lineage"];
    assert_eq!(graph["screening"]["pool"], 3);
    assert_eq!(graph["sources"].as_array().unwrap().len(), 1);
    assert_eq!(graph["sampled"], true);
    assert_eq!(graph["explanation"]["minimum_size"], 1);
    assert_eq!(graph["explanation"]["space"], 1);
    assert_eq!(graph["explanation"]["scope"], "selected_sources");
}

#[test]
fn joint_explanation_tests_all_goals_on_the_same_subset() {
    let a = "SELECT 1 AS id,COUNT(CASE WHEN label='a' THEN 1 END) AS x,COUNT(CASE WHEN label='b' THEN 1 END) AS y,COUNT(*) AS z FROM labels";
    let b = "SELECT 1 AS id,0 AS x,0 AS y,COUNT(*)+CASE WHEN COUNT(*)<2 THEN 1 ELSE 0 END AS z FROM labels";
    let mut options = vec![
        "--lineage",
        "--key",
        "id",
        "--trace-rows",
        "3",
        "--depth",
        "1",
        "--focus",
        "[1]",
        "--explain",
        "--column",
        "y",
        "--also-column",
        "x",
        "--also-column",
        "z",
    ];
    let masked = report(audit(a, b, &options), 0);
    let m = &masked["lineage"]["explanation"];
    assert_eq!(m["additional"][0]["attribution"], "redacted");
    assert!(!m.to_string().contains("\"display\""));
    options.push("--show-keys");
    let data = report(audit(a, b, &options), 0);
    let e = &data["lineage"]["explanation"];
    assert_eq!(e["column"], "y");
    assert_eq!(e["minimum_size"], 2);
    assert_eq!(e["minimum_count"], 1);
    assert_eq!(e["examined"], 7);
    assert_eq!(data["lineage"]["tested"], 3);
    assert_eq!(e["additional"][0]["column"], "x");
    assert_eq!(e["additional"][1]["goal"], "separate");
    for other in e["additional"].as_array().unwrap() {
        assert_eq!(other["replayed"], true);
        assert_eq!(
            other["solutions"][0]["sources"],
            e["solutions"][0]["sources"]
        );
    }
    let mut scores = e["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["responsibility"].as_str().unwrap())
        .collect::<Vec<_>>();
    scores.sort();
    assert_eq!(scores, ["0", "1/2", "1/2"]);
    options.extend(["--explain-budget", "3"]);
    let data = report(audit(a, b, &options), 0);
    let e = &data["lineage"]["explanation"];
    assert_eq!(e["status"], "budget_exhausted");
    assert_eq!(e["additional"][1]["attribution"], "incomplete");
}

#[test]
fn joint_explanation_rejects_missing_duplicate_or_truncated_targets() {
    let sql = "SELECT 1 AS id,COUNT(*) AS x,COUNT(*) AS y FROM labels";
    for (name, limit) in [("x", "2"), ("absent", "2"), ("id", "2"), ("y", "1")] {
        let p = audit(
            sql,
            sql,
            &[
                "--key",
                "id",
                "--lineage",
                "--focus",
                "[1]",
                "--column",
                "x",
                "--trace-rows",
                "3",
                "--explain",
                "--also-column",
                name,
                "--limit",
                limit,
            ],
        );
        assert_eq!(p.status.code(), Some(2));
        assert!(p.stdout.is_empty());
    }
}

#[test]
fn individually_solvable_cells_can_be_incompatible() {
    let a = "SELECT 1 AS id,COUNT(*) AS x,COUNT(*) AS y FROM labels";
    let b = "SELECT 1 AS id,2+COUNT(*)*0 AS x,1 AS y FROM labels";
    let data = report(
        audit(
            a,
            b,
            &[
                "--lineage",
                "--trace-rows",
                "3",
                "--focus",
                "[1]",
                "--column",
                "x",
                "--also-column",
                "y",
                "--key",
                "id",
                "--explain",
            ],
        ),
        0,
    );
    let e = &data["lineage"]["explanation"];
    assert_eq!(e["status"], "no_solution");
    assert_eq!(e["exhaustive"], true);
    assert_eq!(e["additional"][0]["minimum_count"], 0);
}

#[test]
fn explanation_separates_equal_values_beyond_the_forward_depth() {
    let a = "SELECT 1 id,COUNT(*) AS val FROM labels";
    let b = "SELECT 1 id,CASE WHEN COUNT(*)=0 THEN 1 ELSE COUNT(*) END AS val FROM labels";
    let e = explained(a, b, "[1]", "3");
    assert_eq!(e["goal"], "separate");
    assert_eq!(e["minimum_size"], 3);
    assert_eq!(e["examined"], 7);
    assert_eq!(e["residual_gap"], "1");
    assert_eq!(e["replayed"], true);
    for row in e["records"].as_array().unwrap() {
        assert_eq!(row["responsibility"], "1/3");
        assert_eq!(row["gap_share"], "-1/3");
    }
}

#[test]
fn disappearing_groups_do_not_resolve_discrepancies() {
    let a = "SELECT order_id id,COUNT(*) AS val FROM labels GROUP BY order_id";
    let b = "SELECT order_id id,COUNT(*)+1 AS val FROM labels GROUP BY order_id";
    let e = explained(a, b, "[101]", "2");
    assert_eq!(e["status"], "no_solution");
    assert_eq!(e["attribution"], "non_integer_or_missing");
    assert!(e["minimum_size"].is_null());
    assert_eq!(e["records"][0]["responsibility"], "0");
    let e = explained(
        "SELECT 1 id,SUM(order_id) AS val FROM labels",
        "SELECT 1 id,SUM(order_id)+1 AS val FROM labels",
        "[1]",
        "3",
    );
    assert_eq!(e["status"], "no_solution");
}

#[test]
fn invalid_deletions_do_not_receive_numeric_credit() {
    let a = "SELECT 1 id,SUM(amount) AS val FROM orders";
    let b = "SELECT 1 id,SUM(amount)+1 AS val FROM orders";
    let e = explained(a, b, "[1]", "3");
    assert_eq!(e["rejected"], 6);
    assert!(e["records"][0]["direct"].is_null());
    assert_eq!(e["attribution"], "invalid_subsets");
    assert!(e["records"][1].get("shapley").is_none());
}

#[test]
fn attribution_preserves_integer_range_and_constant_offsets() {
    let a = "SELECT 1 id,CASE WHEN COUNT(*)>0 THEN -9223372036854775808 ELSE 9223372036854775807 END AS val FROM labels WHERE order_id=103";
    let b =
        "SELECT 1 id,9223372036854775807 AS val FROM labels WHERE order_id=103 HAVING COUNT(*)>=0";
    let b = b.replace(
        "9223372036854775807 AS val",
        "9223372036854775807 - COUNT(*)*0 AS val",
    );
    let e = explained(a, &b, "[1]", "1");
    assert_eq!(e["baseline_gap"], "18446744073709551615");
    assert_eq!(
        e["records"][0]["direct"]["delta"][0],
        "18446744073709551615"
    );
    assert_eq!(e["records"][0]["gap_share"], "18446744073709551615");
    assert_eq!(e["minimum_size"], 1);
}

#[test]
fn explanation_requires_a_real_target_and_explicit_trial_budget() {
    let a = "SELECT 1 id,COUNT(*) AS val FROM labels";
    for opts in [
        vec!["--trace-rows", "0"],
        vec!["--limit", "0"],
        vec!["--explain-budget", "1", "--trace-rows", "3"],
    ] {
        let mut flags = vec![
            "--key",
            "id",
            "--lineage",
            "--focus",
            "[1]",
            "--column",
            "val",
            "--explain",
        ];
        flags.extend(opts);
        let output = audit(a, a, &flags);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn parallel_explanations_are_deterministic_and_keep_redaction() {
    let a = "SELECT 1 id,COUNT(*) val,COUNT(*) n FROM labels";
    let b = "SELECT 1 id,COUNT(*)+COUNT(CASE WHEN label='c' THEN 1 END) val,COUNT(CASE WHEN label!='c' THEN 1 END) n FROM labels";
    for show in [true, false] {
        let mut flags = vec![
            "--lineage",
            "--key",
            "id",
            "--focus",
            "[1]",
            "--explain",
            "--column",
            "val",
            "--also-column",
            "n",
            "--depth",
            "1",
            "--trace-rows",
            "3",
            "--explain-budget",
            "4",
            "--shapley-samples",
            "64",
            "--shapley-seed",
            "19",
        ];
        if show {
            flags.push("--show-keys");
        }
        let mut serial = report(audit(a, b, &flags), 0);
        assert_eq!(serial["lineage"]["explanation"]["minimum_size"], 1);
        assert_eq!(
            serial["lineage"]["explanation"]["additional"][0]["replayed"],
            true
        );
        for workers in ["2", "3", "4"] {
            let mut parallel = flags.clone();
            parallel.extend(["--scan-workers", workers]);
            let value = report(audit(a, b, &parallel), 0);
            serial["lineage"]["scan_workers"] =
                serde_json::json!(workers.parse::<usize>().unwrap());
            assert_eq!(value, serial);
            if !show {
                assert_eq!(value["lineage"]["explanation"]["attribution"], "redacted");
            }
        }
    }
}
#[test]
fn scan_workers_are_bounded_and_require_explanation() {
    let sql = "SELECT 1 id,COUNT(*) val FROM labels";
    for worker in ["0", "5", "1"] {
        let mut flags = vec![
            "--lineage",
            "--key",
            "id",
            "--focus",
            "[1]",
            "--column",
            "val",
            "--scan-workers",
            worker,
        ];
        if worker != "1" {
            flags.push("--explain")
        }
        let out = audit(sql, sql, &flags);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn wide_scan_prioritizes_filtered_keys_and_replays_with_full_results() {
    let left = "SELECT 1 id, count(*) n FROM orders WHERE id=102";
    let right = "SELECT 1 id, count(*)*2 n FROM orders WHERE id=102";
    let value = report(
        audit(
            left,
            right,
            &[
                "--lineage",
                "--key",
                "id",
                "--focus",
                "[1]",
                "--column",
                "n",
                "--explain",
                "--candidate-pool",
                "4194304",
                "--trace-rows",
                "1",
                "--scan-workers",
                "2",
                "--show-keys",
            ],
        ),
        0,
    );
    let graph = &value["lineage"];
    assert_eq!(graph["screening"]["pool"], 3);
    assert_eq!(graph["sources"][0]["id"][0], 102);
    assert_eq!(graph["explanation"]["minimum_size"], 1);
    assert_eq!(graph["explanation"]["replayed"], true);
}

#[test]
fn wide_scan_fails_closed_on_unsupported_pools() {
    let orders = "SELECT 1 id, count(*) n FROM orders";
    let labels = "SELECT 1 id, count(*) n FROM labels";
    for (a, b, cap) in [
        (labels, labels, "262145"),
        (orders, labels, "3000000"),
        (orders, orders, "4194305"),
    ] {
        let out = audit(
            a,
            b,
            &[
                "--lineage",
                "--key",
                "id",
                "--focus",
                "[1]",
                "--column",
                "n",
                "--explain",
                "--candidate-pool",
                cap,
            ],
        );
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn monitoring_subcommands_have_valid_argument_groups() {
    for command in ["pg-track", "pg-monitor", "pg-history"] {
        let help = cli().args([command, "--help"]).output().unwrap();
        assert!(
            help.status.success(),
            "{command}: {}",
            String::from_utf8_lossy(&help.stderr)
        );
    }
}

#[test]
fn history_is_half_open_sparse_and_read_only() {
    let path = std::env::temp_dir().join(format!(
        "sw-history-{}-{}.sqlite",
        std::process::id(),
        rand::random::<u64>()
    ));
    let summary = |start: &str, stop: &str, step: &str| {
        cli()
            .args(["pg-history", "--history"])
            .arg(&path)
            .args(["--from-ms", start, "--to-ms", stop, "--bucket-ms", step])
            .output()
            .unwrap()
    };
    assert!(!summary("1", "5", "1").status.success());
    assert!(!path.exists());
    {
        let db = Connection::open(&path).unwrap();
        db.execute_batch("PRAGMA application_id=0x53575131; CREATE TABLE measurements(time_ms INTEGER,kind TEXT,report TEXT)").unwrap();
        for (t, v) in [(99, 900), (100, 2), (105, 5), (130, 20), (140, 500)] {
            let r = serde_json::json!({"events":v,"transactions":1,"changed_cells":1,"poll_ms":v,"wal_distance_bytes":v*2});
            db.execute(
                "INSERT INTO measurements VALUES(?1,'impact',?2)",
                rusqlite::params![t, r.to_string()],
            )
            .unwrap();
        }
    }
    let before = fs::read(&path).unwrap();
    let report: Value = serde_json::from_slice(&summary("100", "140", "10").stdout).unwrap();
    assert_eq!(report["totals"]["events"], 27);
    assert_eq!(report["totals"]["samples"], 3);
    assert_eq!(report["totals"]["alerts"], 3);
    assert_eq!(report["totals"]["avg_poll_ms"], 9.0);
    assert_eq!(report["totals"]["max_wal_bytes"], 40);
    assert_eq!(report["buckets"].as_array().unwrap().len(), 2);
    assert_eq!(report["buckets"][1]["time_ms"], 130);
    let empty: Value = serde_json::from_slice(&summary("110", "120", "5").stdout).unwrap();
    assert_eq!(empty["totals"]["samples"], 0);
    assert!(empty["totals"]["avg_poll_ms"].is_null());
    for (from, to, step) in [("0", "241", "1"), ("5", "2", "2"), ("0", "1", "0")] {
        assert_eq!(summary(from, to, step).status.code(), Some(2));
    }
    assert_eq!(fs::read(&path).unwrap(), before);
    fs::remove_file(path).unwrap();
}
