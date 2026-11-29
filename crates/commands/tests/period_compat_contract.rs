//! Store Period Performance against the 25.12 release's own captures: the six cases of
//! retained input on the Session routes the CLI uses (import, Schedule, Update Progress / Apply Actuals through
//! preview-network, Store Period Performance through preview-finance, calculated XER export), and FINTMPL, FINDATES,
//! TASKFIN and TRSRCFIN after each store must equal the standard (names, not the standard database IDs). Written for the end-of-build
//! equal the current plan's). `known_differences` in expected.json lists the one value SAM still does not give.
use sam_commands::{Session, activity_network, finance_network, lan::ProjectRevision, xer_export::Mode};
use sam_exchange::{TextEncoding, XerDocument, project_import::ImportContext};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;

const CASES: [&str; 6] = ["period-cyc1-rl", "period-cyc3-ad", "period-dated-rates", "period-ev", "period-expenses", "period-rates2"];

fn fixture(case: &str, name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/period-compat").join(case).join(name)
}

fn scratch(case: &str, label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sam-period-compat-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{case}-{label}.xer"));
    let _ = std::fs::remove_file(&path);
    path
}

fn context() -> ImportContext {
    ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

fn revision(s: &Session) -> ProjectRevision {
    ProjectRevision { revision: s.revision(), state: s.state().clone() }
}

fn finance(s: Session, edit: Value) -> Session {
    let request = json!({"expected_revision": s.revision(), "changes": [{"command": "edit_finance", "edit": edit}]});
    finance_network::stage(revision(&s), &serde_json::from_value(request).unwrap()).unwrap_or_else(|e| panic!("finance: {e}"))
}

fn network(s: Session, change: Value) -> Session {
    let request = json!({"expected_revision": s.revision(), "changes": [change], "schedule": false});
    activity_network::stage(revision(&s), &serde_json::from_value(request).unwrap()).unwrap_or_else(|e| panic!("network: {e}"))
}

fn export(s: &Session, case: &str, label: &str, date: &str) -> XerDocument {
    let path = scratch(case, label);
    let preview = s.preview_xer_export(&path, date, "USD", None, Mode::Calculated).unwrap_or_else(|e| panic!("export preview: {e}"));
    s.commit_xer_export(&path, date, "USD", None, Mode::Calculated, &preview.approval_sha256).unwrap_or_else(|e| panic!("export: {e}"));
    XerDocument::parse(std::fs::read(&path).unwrap(), TextEncoding::Windows1252).unwrap()
}

type Rows = Vec<BTreeMap<String, String>>;
fn rows(x: &XerDocument, name: &str) -> Rows {
    x.table(name)
.map(|t| t.rows.iter().map(|r| t.fields.iter().cloned().zip(r.iter().cloned()).collect()).collect())
.unwrap_or_default()
}
fn cell<'a>(r: &'a BTreeMap<String, String>, k: &str) -> &'a str {
    r.get(k).map_or("", String::as_str)
}

/// The period tables by name, as expected.json holds the standard.
fn period_tables(x: &XerDocument) -> BTreeMap<String, Vec<String>> {
    let tasks: BTreeMap<String, String> = rows(x, "TASK").iter().map(|r| (cell(r, "task_id").into(), cell(r, "task_code").into())).collect();
    let resources: BTreeMap<String, String> = rows(x, "RSRC").iter().map(|r| (cell(r, "rsrc_id").into(), cell(r, "rsrc_short_name").into())).collect();
    let assignments: BTreeMap<String, (String, String)> = rows(x, "TASKRSRC")
.iter()
.map(|r| (cell(r, "taskrsrc_id").into(), (tasks[cell(r, "task_id")].clone(), resources.get(cell(r, "rsrc_id")).cloned().unwrap_or_default())))
.collect();
    let periods: BTreeMap<String, String> = rows(x, "FINDATES").iter().map(|r| (cell(r, "fin_dates_id").into(), cell(r, "fin_dates_name").into())).collect();
    let mut out = BTreeMap::new();
    for r in rows(x, "FINTMPL") {
        out.insert(format!("FINTMPL|{}", cell(&r, "fintmpl_name")), vec![cell(&r, "default_flag").into()]);
    }
    for r in rows(x, "FINDATES") {
        out.insert(format!("FINDATES|{}", cell(&r, "fin_dates_name")), vec![cell(&r, "start_date").into(), cell(&r, "end_date").into()]);
    }
    for r in rows(x, "TASKFIN") {
        let key = format!("TASKFIN|{}|{}", periods[cell(&r, "fin_dates_id")], tasks[cell(&r, "task_id")]);
        let values = ["act_work_qty", "act_work_cost", "act_equip_qty", "act_equip_cost", "act_mat_cost", "act_expense_cost", "bcwp", "perfm_work_qty", "bcws", "sched_work_qty"];
        out.insert(key, values.iter().map(|k| cell(&r, k).to_string()).collect());
    }
    for r in rows(x, "TRSRCFIN") {
        let (task, resource) = &assignments[cell(&r, "taskrsrc_id")];
        out.insert(format!("TRSRCFIN|{}|{task}|{resource}", periods[cell(&r, "fin_dates_id")]), vec![cell(&r, "act_qty").into(), cell(&r, "act_cost").into()]);
    }
    out
}

fn same(a: &str, b: &str) -> bool {
    match (a.parse::<f64>(), b.parse::<f64>()) {
        (Ok(x), Ok(y)) => (x - y).abs() < 1e-9,
        _ => a == b,
    }
}

fn replay(case: &str) {
    let expected: Value = serde_json::from_slice(&std::fs::read(fixture(case, "expected.json")).unwrap()).unwrap();
    let known: Vec<String> = expected["known_differences"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    let preview = sam_commands::preview_workspace_xer(&fixture(case, "input.xer"), TextEncoding::Windows1252, context())
.unwrap_or_else(|e| panic!("{case}: import: {e}"))
.remove(0);
    let mut s = Session::new(preview.document).unwrap();
    let date = expected["data_date"].as_str().unwrap()[..10].to_string();
    for step in expected["steps"].as_array().unwrap() {
        match step["step"].as_str().unwrap() {
            "periods" => {
                s = finance(s, json!({"operation": "save", "record": {"kind": "sam_financial_calendar_v1", "id": "Calendar", "name": "Calendar", "default": true}, "replace": false}));
                let mut day = chrono::NaiveDate::parse_from_str(step["start"].as_str().unwrap(), "%d-%b-%y").unwrap();
                let end = chrono::NaiveDate::parse_from_str(step["end"].as_str().unwrap(), "%d-%b-%y").unwrap();
                while day + chrono::Duration::days(6) <= end {
                    let name = day.to_string();
                    s = finance(s, json!({"operation": "save", "replace": false, "record": {"kind": "sam_financial_period_v1", "id": name, "calendar_id": "Calendar",
                        "name": name, "start": name, "end": (day + chrono::Duration::days(6)).to_string()}}));
                    day += chrono::Duration::days(7);
                }
            }
            "schedule" => s.schedule().unwrap_or_else(|e| panic!("{case}: schedule: {e}")),
            "store" => s = finance(s, json!({"operation": "store_period", "period_id": step["period"], "replace": false})),
            "update_progress" => s = network(s, json!({"command": "update_progress", "data_date": step["data_date"], "activity_ids": null})),
            "apply_actuals" => s = network(s, json!({"command": "apply_actuals", "data_date": step["data_date"]})),
            "export" => {
                let label = step["label"].as_str().unwrap();
                let actual = period_tables(&export(&s, case, label, &date));
                let compat: BTreeMap<String, Vec<String>> = serde_json::from_value(expected["compat"][label].clone()).unwrap();
                for (key, want) in &compat {
                    let got = actual.get(key).unwrap_or_else(|| panic!("{case} {label}: SAM has no {key}"));
                    for (i, (w, g)) in want.iter().zip(got).enumerate() {
                        let allowed = known.iter().any(|k| k == &format!("{label}|{key}|{i}"));
                        assert!(same(w, g) || allowed, "{case} {label} {key} value {i}: The standard behaviour {w}, SAM {g}");
                    }
                }
                let extra: Vec<_> = actual.keys().filter(|k| !compat.contains_key(*k)).collect();
                assert!(extra.is_empty(), "{case} {label}: SAM writes rows the standard behaviour does not: {extra:?}");
            }
            other => panic!("unknown step {other}"),
        }
    }
}

#[test]
fn the_four_cases_with_stored_periods_give_reference_period_tables() {
    for case in ["period-dated-rates", "period-ev", "period-expenses", "period-rates2"] {
        replay(case);
    }
}

#[test]
fn the_two_cases_where_compat_stores_nothing_write_no_period_rows() {
    for case in ["period-cyc1-rl", "period-cyc3-ad"] {
        replay(case);
    }
}

#[test]
fn every_case_has_its_fixture() {
    for case in CASES {
        assert!(fixture(case, "input.xer").exists() && fixture(case, "expected.json").exists(), "{case}");
    }
}
