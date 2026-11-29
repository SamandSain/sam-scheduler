//! RSRC.shift_id, RSRCRATE.shift_period_id), against the 25.12 release's own values for the R12 development
//! SHA-256 with the export it is compared against; values SAM still differs on are listed under
//! excluded_still_different, not asserted). The standard behaviour 25.x help, Define resource shifts: "The resource calendar is used to
//! determine when the resource can work; the limits for that period are determined from the shift definition for
//! that resource." The cases: a crew (personal Mon-Sat calendar) on four parallel Resource Dependent activities,
//! - target: the crew has a two-period shift (07:00, 12:00) and one rate row without a shift period, leveled;
//! - no_shift: the same without SHIFT / SHIFTPER, leveled (the control);
//! - not_leveled: the target scheduled only (a shift moves no date unless resources are leveled);
//! - shift_rates: the target with one rate row per shift period (1/h morning, 0.5/h afternoon), leveled.
use sam_exchange::{TextEncoding, XerDocument, project_import};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn dir() -> String {
    format!("{}/tests/fixtures/level-shift", env!("CARGO_MANIFEST_DIR"))
}

fn expected() -> Value {
    serde_json::from_slice(&std::fs::read(format!("{}/expected.json", dir())).unwrap()).unwrap()
}

fn context(level_during_scheduling: bool) -> project_import::ImportContext {
    project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

fn import(name: &str, e: &Value, level_during_scheduling: bool) -> sam_commands::Session {
    let bytes = std::fs::read(format!("{}/{name}.xer", dir())).unwrap();
    assert_eq!(sam_domain::sha256(&bytes).to_uppercase(), e["input_sha256"].as_str().unwrap(), "{name} input pin");
    let preview = project_import::preview_source(bytes, TextEncoding::Windows1252, context(level_during_scheduling))
.unwrap_or_else(|why| panic!("{name} import: {why}"));
    assert!(preview.report.calculation_blockers.is_empty(), "{name}: {:?}", preview.report.calculation_blockers);
    let mut session = sam_commands::Session::new(preview.document).unwrap();
    session.schedule().unwrap_or_else(|why| panic!("{name} schedule: {why}"));
    session
}

fn rows_of(xer: &XerDocument, table: &str) -> Vec<BTreeMap<String, String>> {
    xer.table(table).map(|t| t.rows.iter().map(|r| t.fields.iter().cloned().zip(r.iter().cloned()).collect()).collect()).unwrap_or_default()
}

/// Every value of `xer` keyed as the fixture keys them: TASK by Activity ID, TASKRSRC by "activity|resource",
/// PROJECT by "$project".
fn keyed(xer: &XerDocument) -> BTreeMap<(String, String), BTreeMap<String, String>> {
    let tasks = rows_of(xer, "TASK");
    let codes: BTreeMap<String, String> = tasks.iter().map(|r| (r["task_id"].clone(), r["task_code"].clone())).collect();
    let resources: BTreeMap<String, String> = rows_of(xer, "RSRC").iter().map(|r| (r["rsrc_id"].clone(), r["rsrc_short_name"].clone())).collect();
    let mut out = BTreeMap::new();
    for r in tasks {
        out.insert(("TASK".to_owned(), r["task_code"].clone()), r);
    }
    for r in rows_of(xer, "TASKRSRC") {
        let key = format!("{}|{}", codes.get(&r["task_id"]).cloned().unwrap_or_default(), resources.get(&r["rsrc_id"]).cloned().unwrap_or_default());
        out.insert(("TASKRSRC".to_owned(), key), r);
    }
    for r in rows_of(xer, "PROJECT") {
        out.insert(("PROJECT".to_owned(), "$project".to_owned()), r);
    }
    out
}

/// The XER SAM writes for the case: its Schedule, and for a leveled case the leveling scenario's results.
fn calculated(name: &str, e: &Value) -> (XerDocument, Option<sam_domain::leveling::LevelingReport>) {
    let session = import(name, e, false);
    let mut calc = session.state().calculation.clone().unwrap();
    let mut report = None;
    if e["level"].as_bool() == Some(true) {
        let document = serde_json::to_vec(session.document()).unwrap();
        let mut request = e["request"].clone();
        request["document_sha256"] = json!(sam_domain::sha256(&document));
        let leveled = sam_commands::preview_leveling(&document, &serde_json::to_vec(&request).unwrap())
.unwrap_or_else(|why| panic!("{name} level: {why}"));
        let schedule = leveled.compat_schedule.as_ref().expect("an imported project levels on the standard rules");
        calc.activities.clone_from(&schedule.activities);
        calc.project_finish_v1.clone_from(&schedule.scheduled_finish);
        report = Some(leveled);
    }
    let export = sam_exchange::source_schedule::export(session.document(), Some(&calc)).unwrap();
    (XerDocument::parse_as_compat_loads(export.bytes, TextEncoding::Windows1252).unwrap().0, report)
}

fn check(only: &[&str]) {
    let expected = expected();
    for name in only {
        let e = &expected[*name];
        assert!(e.is_object(), "{name} is in expected.json");
        let (xer, report) = calculated(name, e);
        let values = keyed(&xer);
        let mut compared = 0;
        for (table, table_rows) in e["tables"].as_object().unwrap() {
            for (key, fields) in table_rows.as_object().unwrap() {
                let row = values.get(&(table.clone(), key.clone())).unwrap_or_else(|| panic!("{name} {table} {key}"));
                for (field, value) in fields.as_object().unwrap() {
                    let (sam, compat) = (row.get(field).map(String::as_str).unwrap_or(""), value.as_str().unwrap());
                    let numeric = ["_cost", "_qty", "_hr_cnt", "_per_hr"].iter().any(|s| field.ends_with(s));
                    match (numeric, sam.parse::<f64>(), compat.parse::<f64>()) {
                        (true, Ok(a), Ok(b)) => assert!((a - b).abs() < 1e-9, "{name} {table} {key} {field}: SAM {sam}, the standard behaviour {compat}"),
                        _ => assert_eq!(sam, compat, "{name} {table} {key} {field}"),
                    }
                    compared += 1;
                }
            }
        }
        assert!(compared > 0, "{name}");
        // The standard Level log names the activities it could not level; SAM's report names the same.
        if let (Some(report), Some(unable)) = (&report, e.get("unable_to_level").filter(|v| !v.is_null())) {
            let unable: Vec<String> = serde_json::from_value(unable.clone()).unwrap();
            assert_eq!(report.unable_to_level, unable, "{name} unable to level");
        }
    }
}

/// A shift moves no date when nothing is leveled: the shifted file schedules as expected.
#[test]
fn a_shifted_resource_schedules_without_leveling_as_compat() {
    check(&["not_leveled"]);
}

/// The control: the same crew without a shift, leveled.
#[test]
fn the_crew_without_a_shift_levels_as_compat() {
    check(&["no_shift"]);
}

/// A shifted crew whose only rate row names no shift period: The standard behaviour ignores the row for its limits ("Limits defined
/// outside the boundaries of the shift definition are ignored"), so nothing is leveled and nothing is reported.
#[test]
fn a_shifted_crew_with_rates_only_outside_its_shift_is_not_limited() {
    check(&["target"]);
}

/// One rate row per shift period (1/h morning, 0.5/h afternoon) beside a row without one: each working hour is limited
/// by its period, the 0.94/h activities never fit the afternoon, and all four stay in place reported as not leveled.
#[test]
fn a_period_limit_below_the_crew_rate_leaves_its_activities_unleveled() {
    check(&["shift_rates"]);
}

/// Leveling while scheduling admits a file with shifts (no "Unmodeled table SHIFT") and levels it on the shift limits:
/// the Schedule's saved scenario holds the standard leveled remaining dates and names the activities the standard behaviour could not level.
#[test]
fn level_during_scheduling_admits_a_shifted_file_and_levels_it() {
    let expected = expected();
    for name in ["target", "shift_rates"] {
        let e = &expected[name];
        let session = import(name, e, true);
        let scenario = session.state().accepted_leveling.as_ref().expect("Schedule saved a leveling scenario");
        let report = &scenario.proposal.report;
        let schedule = report.compat_schedule.as_ref().expect("on the standard rules");
        let by_id: BTreeMap<&str, &sam_domain::ActivityResult> = schedule.activities.iter().map(|r| (r.key.activity.as_str(), r)).collect();
        let mut compared = 0;
        for (key, fields) in e["tables"]["TASK"].as_object().unwrap() {
            for field in ["restart_date", "reend_date"] {
                if let Some(compat) = fields.get(field) {
                    assert_eq!(by_id[key.as_str()].values.get(field).map(String::as_str).unwrap_or(""), compat.as_str().unwrap(), "{name} {key} {field}");
                    compared += 1;
                }
            }
        }
        assert!(compared > 0, "{name}");
        let unable: Vec<String> = serde_json::from_value(e["unable_to_level"].clone()).unwrap();
        assert_eq!(report.unable_to_level, unable, "{name} unable to level");
    }
}
