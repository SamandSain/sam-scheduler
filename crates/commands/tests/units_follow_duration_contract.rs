//! R26-UNITS: after any duration or remaining-duration change, every Task Dependent assignment's units, Units/Time and duration agree
//! by its duration type's rule, so the project always calculates and the exported TASKRSRC reads back the same remaining durations.
//! The rule (one table, `sam_domain::duration_types`): a type that holds the Units/Time (Fixed Units/Time, Fixed Duration and
//! Units/Time) takes units = Units/Time x duration; a type that holds the units (Fixed Units, Fixed Duration and Units) takes
//! Units/Time = units over the duration.
//! Invented data only. Written for the end test phase; compiled, not run, when written.
//!
//! Run: `tools\cargo.ps1 test -p sam-commands --test units_follow_duration_contract`
use sam_commands::schedule_health::{self, report::State};
use sam_commands::{Session, new_document};
use sam_exchange::{TextEncoding, XerDocument, project_import::ImportContext};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// (key stored on the activity, held quantity: true when the Units/Time is held, false when the units are)
const TYPES: [(&str, bool); 4] = [("fixed_units", false), ("fixed_duration_and_units", false), ("fixed_units_per_time", true), ("fixed_duration", true)];

fn apply(s: &mut Session, v: Value) {
    let mut v = v;
    if v["command"] == "link" { v["command"] = json!("add_relationship"); v["relationship_type"] = json!("FS"); v["lag_hours"] = json!(0); }
    if v["command"] == "upsert_activity" { v["command"] = json!("upsert_activity_precise"); }
    let current = sam_commands::lan::ProjectRevision { revision: s.revision(), state: s.state().clone() };
    if let Ok(change) = serde_json::from_value(v.clone()) {
        *s = sam_commands::resource_network::stage(current, &sam_commands::resource_network::Request { expected_revision: s.revision(), changes: vec![change], schedule: false }).unwrap();
    } else if let Ok(change) = serde_json::from_value(v.clone()) {
        *s = sam_commands::activity_network::stage(current, &sam_commands::activity_network::Request { expected_revision: s.revision(), changes: vec![change], schedule: false }).unwrap();
    } else {
        s.execute(serde_json::from_value(v).unwrap()).unwrap();
    }
}

/// A (40 h, one resource at 1 an hour: 40 units) then B (8 h), linked; A has the given duration type.
fn project(duration_type: &str) -> Session {
    let mut s = Session::new(new_document("UF", "Units follow", "2027-01-04 08:00").unwrap()).unwrap();
    for v in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Work","wbs":"ROOT","duration_hours":40}),
        json!({"command":"upsert_activity","previous_id":null,"id":"B","name":"After","wbs":"ROOT","duration_hours":8}),
        json!({"command":"link","predecessor":"A","successor":"B"}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"40","remaining_units_hours":"40"}),
        json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"task_dependent","duration_type":duration_type}),
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"1"}),
    ] {
        apply(&mut s, v);
    }
    s.schedule().unwrap_or_else(|e| panic!("{duration_type}: the starting project must calculate: {e}"));
    s
}

/// A started with 40 units still ahead, as the progress entry holds it (no hours burned yet).
fn started(duration_type: &str) -> Session {
    let mut s = project(duration_type);
    apply(&mut s, json!({"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":"2027-01-04 08:00","actual_finish":null,
        "remaining_duration_hours":40,"assignments":[{"resource_id":"R","actual_units_hours":"0","remaining_units_hours":"40","actual_start":null,"actual_finish":null}]}));
    s.schedule().unwrap_or_else(|e| panic!("{duration_type}: the started project must calculate: {e}"));
    s
}

fn assignment(s: &Session) -> Value {
    s.document().input.activities.iter().find(|a| a.id == "A").unwrap().resources[0].clone()
}

fn text(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_str).and_then(|t| t.parse().ok())
}

/// Not Started, the Duration typed to 24 h: the units follow a held Units/Time (24), the Units/Time follows held units (40 over 24 h:
/// not an exact decimal, so SAM holds none and the engine derives it).
#[test]
fn a_duration_change_on_a_not_started_activity_follows_the_type() {
    for (kind, rate_held) in TYPES {
        let mut s = project(kind);
        apply(&mut s, json!({"command":"upsert_activity","previous_id":"A","id":"A","name":"Work","wbs":"ROOT","duration_hours":24}));
        s.schedule().unwrap_or_else(|e| panic!("{kind}: the project must calculate after the Duration change: {e}"));
        let row = assignment(&s);
        if rate_held {
            assert_eq!(text(&row, "planned_units_hours"), Some(24.0), "{kind}: units = 1 an hour x 24 h");
            assert_eq!(text(&row, "remaining_units_hours"), Some(24.0), "{kind}: a Not Started activity's remaining units are its planned ones");
            assert_eq!(text(&row, "fixed_units_per_hour"), Some(1.0), "{kind}: the Units/Time is held");
        } else {
            assert_eq!(text(&row, "planned_units_hours"), Some(40.0), "{kind}: the units are held");
            assert_eq!(text(&row, "remaining_units_hours"), Some(40.0), "{kind}: the units are held");
        }
    }
}

/// In Progress, the Remaining Duration typed to 10 h: remaining units follow a held Units/Time (10 at 1), the remaining Units/Time follows
/// held units (40 over 10 h = 4 an hour).
#[test]
fn a_remaining_duration_change_on_an_in_progress_activity_follows_the_type() {
    for (kind, rate_held) in TYPES {
        let mut s = started(kind);
        apply(&mut s, json!({"command":"activity_progress","id":"A","status":"in_progress","actual_start":"2027-01-04 08:00","actual_finish":null,"remaining_duration_hours":10}));
        s.schedule().unwrap_or_else(|e| panic!("{kind}: the project must calculate after the Remaining Duration change: {e}"));
        let row = assignment(&s);
        if rate_held {
            assert_eq!(text(&row, "remaining_units_hours"), Some(10.0), "{kind}: units = 1 an hour x 10 h");
        } else {
            assert_eq!(text(&row, "remaining_units_hours"), Some(40.0), "{kind}: the units are held");
            assert_eq!(text(&row, "remaining_units_per_hour"), Some(4.0), "{kind}: 40 units over 10 h");
        }
    }
}

/// Back to Not Started after a Remaining Duration edit: the work is all ahead again, the units are the planned ones and the project calculates.
#[test]
fn an_activity_set_back_to_not_started_has_its_planned_units_again() {
    for (kind, _) in TYPES {
        let mut s = started(kind);
        apply(&mut s, json!({"command":"activity_progress","id":"A","status":"in_progress","actual_start":"2027-01-04 08:00","actual_finish":null,"remaining_duration_hours":10}));
        apply(&mut s, json!({"command":"activity_progress","id":"A","status":"not_started","actual_start":null,"actual_finish":null,"remaining_duration_hours":40}));
        let row = assignment(&s);
        assert_eq!(text(&row, "remaining_units_hours"), text(&row, "planned_units_hours"), "{kind}: remaining units are the planned ones again");
        assert!(row.get("remaining_units_per_hour").is_none_or(Value::is_null), "{kind}: no remaining Units/Time held apart");
        s.schedule().unwrap_or_else(|e| panic!("{kind}: the project must calculate after going back to Not Started: {e}"));
    }
}

/// The critical path test lengthens the first unfinished activity by 600 working days in a copy: the copy calculates for every type,
/// Not Started and In Progress, and the check is counted (not "the copy could not be calculated").
#[test]
fn the_critical_path_test_copy_calculates_for_every_type() {
    for (kind, _) in TYPES {
        for in_progress in [false, true] {
            let s = if in_progress { started(kind) } else { project(kind) };
            let report = schedule_health::run_state(s.state(), None, &[]).unwrap();
            let check = report.checks.iter().find(|c| c.number == 12).unwrap();
            assert_ne!(check.state, State::NotCounted, "{kind} (in progress: {in_progress}): {:?}", check.not_counted_reason);
        }
    }
}

// The calculated export of an imported project. The four invented inputs hold the same two activities (A1060 48 units at 2 an hour over
// 24 h; A1070 56 units at 1 an hour over 56 h, both Not Started), one per duration type.
fn input(dir: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/updprog-compat").join(dir).join("input.xer")
}

fn context() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}

type Row = BTreeMap<String, String>;

fn rows(x: &XerDocument, name: &str) -> Vec<Row> {
    x.table(name).map(|t| t.rows.iter().map(|r| t.fields.iter().cloned().zip(r.iter().cloned()).collect()).collect()).unwrap_or_default()
}

fn number(r: &Row, k: &str) -> f64 {
    r.get(k).and_then(|v| v.trim().parse().ok()).unwrap_or(f64::NAN)
}

fn exported(dir: &str, edits: &[(&str, &str, &str, u32)]) -> XerDocument {
    let preview = sam_commands::preview_workspace_xer(&input(dir), TextEncoding::Windows1252, context()).unwrap_or_else(|e| panic!("import: {e}")).remove(0);
    let mut s = Session::new(preview.document).unwrap();
    for (id, status, start, remaining) in edits {
        let command = json!({"command": "activity_progress", "id": id, "status": status, "actual_start": start, "actual_finish": null, "remaining_duration_hours": remaining});
        s.execute(serde_json::from_value(command).unwrap()).unwrap_or_else(|e| panic!("{id}: {e}"));
    }
    s.schedule().unwrap_or_else(|e| panic!("{dir}: schedule: {e}"));
    let out = std::env::temp_dir().join(format!("sam-units-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    // One file per test and input: the tests run side by side in one process.
    let path = out.join(format!("{dir}-{}.xer", edits.first().map_or("none", |e| e.0)));
    let _ = std::fs::remove_file(&path);
    let date = s.document().input.project.data_date[..10].to_string();
    let preview = s.preview_xer_export(&path, &date, "USD", None, sam_commands::xer_export::Mode::Calculated).unwrap_or_else(|e| panic!("export preview: {e}"));
    s.commit_xer_export(&path, &date, "USD", None, sam_commands::xer_export::Mode::Calculated, &preview.approval_sha256).unwrap_or_else(|e| panic!("export: {e}"));
    XerDocument::parse(std::fs::read(&path).unwrap(), TextEncoding::Windows1252).unwrap()
}

fn remaining_of(x: &XerDocument, code: &str) -> (f64, f64, f64) {
    let task = rows(x, "TASK").into_iter().find(|r| r.get("task_code").map(String::as_str) == Some(code)).unwrap_or_else(|| panic!("{code} is not exported"));
    let id = task["task_id"].clone();
    let own = rows(x, "TASKRSRC").into_iter().find(|r| r["task_id"] == id).unwrap();
    (number(&task, "remain_drtn_hr_cnt"), number(&own, "remain_qty"), number(&own, "remain_qty_per_hr"))
}

/// A1070 started with 70 h left (its units gave 56 h): nothing is burned. The reference program reads units over Units/Time back as the
/// Remaining Duration, so for every type the export has remaining units / Units/Time = 70 h; a type that holds the Units/Time keeps
/// 1 an hour with 70 units, a type that holds the units keeps 56 with 0.8 an hour.
#[test]
fn the_export_holds_the_types_rule_for_a_remaining_duration_above_the_units() {
    for (dir, rate_held) in [("fu", false), ("fdut", false), ("fut", true), ("fdu", true)] {
        let x = exported(dir, &[("A1070", "in_progress", "2027-04-08 08:00", 70)]);
        let (hours, units, rate) = remaining_of(&x, "A1070");
        assert_eq!(hours, 70.0, "{dir}: the Remaining Duration entered stays");
        assert!((units / rate - hours).abs() < 1.0 / 120.0, "{dir}: {units} units over {rate} an hour is {} h, not {hours} h", units / rate);
        if rate_held {
            assert!((rate - 1.0).abs() < 1e-9 && (units - 70.0).abs() < 1e-6, "{dir}: Units/Time held, units follow: {units} at {rate}");
        } else {
            assert!((units - 56.0).abs() < 1e-6 && (rate - 0.8).abs() < 1e-9, "{dir}: units held, Units/Time follows: {units} at {rate}");
        }
    }
}

/// A1060 (48 units, 24 h, 2 an hour) started with 6 h left: a quarter of the time left, so 12 units at the 2 an hour it always had,
/// for every type.
#[test]
fn the_export_agrees_for_time_burned_on_every_type() {
    for dir in ["fu", "fdut", "fut", "fdu"] {
        let x = exported(dir, &[("A1060", "in_progress", "2027-04-08 08:00", 6)]);
        let (hours, units, rate) = remaining_of(&x, "A1060");
        assert_eq!(hours, 6.0, "{dir}");
        assert!((units - 12.0).abs() < 1e-6 && (rate - 2.0).abs() < 1e-9, "{dir}: {units} units at {rate} an hour");
    }
}
