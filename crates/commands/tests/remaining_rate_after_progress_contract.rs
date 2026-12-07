//! R25-REMRATE: an In Progress Fixed Duration and Units assignment of an imported schedule holds, after progress is entered and
//! the project is scheduled, Remaining Units/Time = remaining units over the activity's Remaining Duration. The reference
//! program reads the file that way and gives the activity the Remaining Duration units / rate (a month of progress on two public
//! samples: 13 activities went from 72 h to 21.6 h and the like), so SAM must write the two in agreement.
//! Invented data: the updprog-compat "fdut" input (every activity Fixed Duration and Units; A1060 48 units at 2 an hour over 24 h,
//! A1070 56 units at 1 an hour over 56 h, both Not Started). Written in the end test phase.
//!
//! Run: `tools\cargo.ps1 test -p sam-commands --test remaining_rate_after_progress_contract`
use sam_commands::{Session, xer_export::Mode};
use sam_exchange::{TextEncoding, XerDocument, project_import::ImportContext};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn input() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/updprog-compat/fdut/input.xer")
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

/// The imported project with `edits` (activity, status, actual start, remaining hours) entered, scheduled and exported as a calculated file.
fn exported(label: &str, edits: &[(&str, &str, &str, u32)]) -> XerDocument {
    let preview = sam_commands::preview_workspace_xer(&input(), TextEncoding::Windows1252, context()).unwrap_or_else(|e| panic!("import: {e}")).remove(0);
    let mut s = Session::new(preview.document).unwrap();
    for (id, status, start, remaining) in edits {
        let command = json!({"command": "activity_progress", "id": id, "status": status, "actual_start": start, "actual_finish": null, "remaining_duration_hours": remaining});
        s.execute(serde_json::from_value(command).unwrap()).unwrap_or_else(|e| panic!("{id}: {e}"));
    }
    s.schedule().unwrap_or_else(|e| panic!("schedule: {e}"));
    let dir = std::env::temp_dir().join(format!("sam-remrate-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{label}.xer"));
    let _ = std::fs::remove_file(&path);
    let date = s.document().input.project.data_date[..10].to_string();
    let preview = s.preview_xer_export(&path, &date, "USD", None, Mode::Calculated).unwrap_or_else(|e| panic!("export preview: {e}"));
    s.commit_xer_export(&path, &date, "USD", None, Mode::Calculated, &preview.approval_sha256).unwrap_or_else(|e| panic!("export: {e}"));
    XerDocument::parse(std::fs::read(&path).unwrap(), TextEncoding::Windows1252).unwrap()
}

/// (the activity's Remaining Duration, each assignment's remaining units and Remaining Units/Time) of `code` in the exported file.
fn remaining_of(x: &XerDocument, code: &str) -> (f64, Vec<(f64, f64)>) {
    let task = rows(x, "TASK").into_iter().find(|r| r.get("task_code").map(String::as_str) == Some(code)).unwrap_or_else(|| panic!("{code} is not exported"));
    let id = task["task_id"].clone();
    let own: Vec<(f64, f64)> = rows(x, "TASKRSRC").iter().filter(|r| r["task_id"] == id).map(|r| (number(r, "remain_qty"), number(r, "remain_qty_per_hr"))).collect();
    (number(&task, "remain_drtn_hr_cnt"), own)
}

/// Units burned by progress: A1060 (48 units, 24 h) started with 6 h left has 36 of 48 units worked and 12 left, at the 2 an hour it
/// always had; the calculation alone would write the 48 it held at the import over the 6 h (8 an hour), which the reference
/// program turns into a 1.5 h Remaining Duration.
#[test]
fn started_with_time_burned_the_units_per_time_are_the_remaining_units_over_the_remaining_duration() {
    let x = exported("burned", &[("A1060", "in_progress", "2027-04-08 08:00", 6)]);
    let (hours, assignments) = remaining_of(&x, "A1060");
    assert_eq!(hours, 6.0, "the Remaining Duration entered stays");
    assert_eq!(assignments.len(), 1);
    let (units, rate) = assignments[0];
    assert!((units - 12.0).abs() < 1e-6, "three quarters of 48 units worked, 12 remain: {units}");
    assert!((units / rate - hours).abs() < 1.0 / 120.0, "remaining units {units} over {rate} an hour is {} h, not the activity's {hours} h", units / rate);
}

/// A Remaining Duration entered above the units' (A1070 56 units at 1 an hour = 56 h, started with 70 h left): nothing is burned
/// and the Units/Time falls to 0.8, so the file's units over rate is the 70 h (the reference program cut such a file to 56 h).
#[test]
fn a_remaining_duration_longer_than_the_units_gives_the_units_per_time_that_fits_it() {
    let x = exported("longer", &[("A1070", "in_progress", "2027-04-08 08:00", 70)]);
    let (hours, assignments) = remaining_of(&x, "A1070");
    assert_eq!(hours, 70.0);
    let (units, rate) = assignments[0];
    assert!((units - 56.0).abs() < 1e-6, "nothing burned: {units}");
    assert!((rate - 0.8).abs() < 1e-9, "56 units over 70 h: {rate}");
}

/// What the rule must not touch: an activity left Not Started keeps the rate the file holds, and one the progress did not move keeps it too.
#[test]
fn an_activity_left_alone_keeps_its_units_per_time() {
    let x = exported("alone", &[("A1060", "in_progress", "2027-04-08 08:00", 6)]);
    let (hours, assignments) = remaining_of(&x, "A1070");
    assert_eq!(hours, 56.0);
    assert_eq!(assignments[0], (56.0, 1.0));
}
