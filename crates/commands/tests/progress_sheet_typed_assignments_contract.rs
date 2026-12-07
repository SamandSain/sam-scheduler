//! R27-TYPEDPROG: the weekly progress sheet on a project made in SAM whose activity carries a typed assignment. The sheet's
//! row for a resource-loaded Task Dependent activity is applied (it was refused with "entered with its assignments"), the
//! activity schedules, and the assignment's units follow by the duration type's rule: a type that holds the Units/Time moves
//! the units, a type that holds the units moves the Units/Time (`sam_domain::duration_types`). The import review lists the
//! units that move. Invented data only. Written for the end test phase; compiled, not run, when written.
//!
//! Run: `tools\cargo.ps1 test -p sam-commands --test progress_sheet_typed_assignments_contract`
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};
use sam_commands::lan::ProjectRevision;
use sam_commands::progress_sheet::{ResultKind, apply, import};
use sam_commands::{Session, new_document};
use serde_json::{Value, json};

/// (key stored on the activity, held quantity: true when the Units/Time is held, false when the units are)
const TYPES: [(&str, bool); 4] = [("fixed_units", false), ("fixed_duration_and_units", false), ("fixed_units_per_time", true), ("fixed_duration", true)];

/// A command through the route a project made in SAM takes (the resource screens' and activity screens' staged routes).
fn apply_command(s: &mut Session, mut v: Value) {
    if v["command"] == "link" { v["command"] = json!("add_relationship"); v["relationship_type"] = json!("FS"); v["lag_hours"] = json!(0); }
    if v["command"] == "upsert_activity" { v["command"] = json!("upsert_activity_precise"); }
    let current = ProjectRevision { revision: s.revision(), state: s.state().clone() };
    if let Ok(change) = serde_json::from_value(v.clone()) {
        *s = sam_commands::resource_network::stage(current, &sam_commands::resource_network::Request { expected_revision: s.revision(), changes: vec![change], schedule: false }).unwrap();
    } else if let Ok(change) = serde_json::from_value(v.clone()) {
        *s = sam_commands::activity_network::stage(current, &sam_commands::activity_network::Request { expected_revision: s.revision(), changes: vec![change], schedule: false }).unwrap();
    } else {
        s.execute(serde_json::from_value(v).unwrap()).unwrap();
    }
}

/// Data date Friday 2027-01-15 08:00. A (40 h, one resource at 1 an hour: 40 units, the given duration type) then B (8 h); nothing started.
fn project(duration_type: &str) -> ProjectRevision {
    let mut s = Session::new(new_document("TP", "Progress sheet test", "2027-01-15 08:00").unwrap()).unwrap();
    for v in [
        json!({"command":"project_details","name":"Progress sheet test","planned_start":"2027-01-04 08:00","data_date":"2027-01-15 08:00"}),
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Activity A","wbs":"ROOT","duration_hours":40}),
        json!({"command":"upsert_activity","previous_id":null,"id":"B","name":"Activity B","wbs":"ROOT","duration_hours":8}),
        json!({"command":"link","predecessor":"A","successor":"B"}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"40","remaining_units_hours":"40"}),
        json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"task_dependent","duration_type":duration_type}),
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"1"}),
    ] {
        apply_command(&mut s, v);
    }
    s.schedule().unwrap_or_else(|e| panic!("{duration_type}: the starting project must calculate: {e}"));
    ProjectRevision { revision: s.revision(), state: s.state().clone() }
}

type Day = (u16, u8, u8);

struct Row<'a> {
    id: &'a str,
    start: Option<Day>,
    finish: Option<Day>,
    remaining: Option<f64>,
    note: Option<&'a str>,
}

fn row<'a>(id: &'a str) -> Row<'a> {
    Row { id, start: None, finish: None, remaining: None, note: None }
}

/// A sheet written the way the export writes one (fingerprint on the hidden SAM sheet, headings above the table, the
/// project's name in the last row), with the cells a foreman would have filled in.
fn sheet(project_id: &str, data_date: &str, revision: i64, rows: &[Row]) -> Vec<u8> {
    let mut book = Workbook::new();
    let date = Format::new().set_num_format("dd-mmm-yy");
    let ws = book.add_worksheet();
    ws.set_name("ROOT").unwrap();
    for (c, title) in ["Activity", "Activity Name", "Planned Start", "Planned Finish", "Actual Start", "Actual Finish", "Remaining (days)", "Notes"].iter().enumerate() {
        ws.write_string(2, c as u16, *title).unwrap();
    }
    for (i, r) in rows.iter().enumerate() {
        let at = 3 + i as u32;
        ws.write_string(at, 0, r.id).unwrap();
        ws.write_string(at, 1, format!("Activity {}", r.id)).unwrap();
        for (c, d) in [(4u16, r.start), (5u16, r.finish)] {
            if let Some((y, m, day)) = d {
                ws.write_datetime_with_format(at, c, ExcelDateTime::from_ymd(y, m, day).unwrap(), &date).unwrap();
            }
        }
        if let Some(n) = r.remaining {
            ws.write_number(at, 6, n).unwrap();
        }
        if let Some(n) = r.note {
            ws.write_string(at, 7, n).unwrap();
        }
    }
    ws.write_string(4 + rows.len() as u32, 0, format!("This progress sheet belongs to project {project_id}: Progress sheet test.")).unwrap();
    let print = book.add_worksheet();
    print.set_name("SAM").unwrap();
    let columns = json!([
        {"key":"activity","column":0},{"key":"name","column":1},{"key":"planned_start","column":2},{"key":"planned_finish","column":3},
        {"key":"actual_start","column":4},{"key":"actual_finish","column":5},{"key":"remaining","column":6},{"key":"notes","column":7}
    ]);
    for (i, (k, v)) in [
        ("format", "sam-progress-sheet-v1".to_owned()),
        ("project_id", project_id.to_owned()),
        ("project_name", "Progress sheet test".to_owned()),
        ("data_date", data_date.to_owned()),
        ("revision", revision.to_string()),
        ("header_row", "3".to_owned()),
        ("columns", columns.to_string()),
        ("sheet", "ROOT".to_owned()),
    ]
.iter()
.enumerate()
    {
        print.write_string(i as u32, 0, *k).unwrap();
        print.write_string(i as u32, 1, v).unwrap();
    }
    print.set_hidden(true);
    book.save_to_buffer().unwrap()
}


fn assignment(s: &Session) -> Value {
    s.document().input.activities.iter().find(|a| a.id == "A").unwrap().resources[0].clone()
}

fn text(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_str).and_then(|t| t.parse().ok())
}

/// The sheet's row for A (Actual Start 5 Jan, 2 days remaining of 5) is applied on every duration type: A is In Progress with 16 h
/// remaining, the project schedules, and the assignment follows the type (units 16 at 1 an hour, or 40 units held at 2.5 an hour).
#[test]
fn a_sheet_row_for_a_resource_loaded_activity_is_applied_and_the_units_follow_the_type() {
    for (kind, rate_held) in TYPES {
        let p = project(kind);
        let bytes = sheet("TP", "2027-01-15 08:00", p.revision, &[Row { start: Some((2027, 1, 5)), remaining: Some(2.0), ..row("A") }]);
        let preview = import::preview(&p.state, p.revision, &bytes, "sheet.xlsx").unwrap();
        assert!(preview.refused.is_none(), "{kind}: {:?}", preview.refused);
        assert_eq!(preview.counts.need_you, 0, "{kind}: {:?}", preview.rows);
        assert!(preview.rows.iter().all(|r| r.kind != ResultKind::NeedsYou), "{kind}: {:?}", preview.rows);
        // The import review names the units that move, in plain words.
        let note = preview.assignment_dates.iter().find(|n| n.activity == "A").unwrap_or_else(|| panic!("{kind}: no line for A's assignment: {:?}", preview.assignment_dates));
        assert_eq!(note.units_changed, 1, "{kind}: {}", note.text);
        assert!(note.text.contains("remaining"), "{kind}: {}", note.text);
        let mut staged = apply::stage(p.clone(), &preview).unwrap_or_else(|e| panic!("{kind}: the sheet's row must be applied: {e}"));
        staged.schedule().unwrap_or_else(|e| panic!("{kind}: the project must calculate after the sheet is applied: {e}"));
        let a = staged.document().input.activities.iter().find(|a| a.id == "A").unwrap().clone();
        assert_eq!(a.status, "in_progress", "{kind}");
        assert_eq!(a.remaining_duration_hours.map(|h| h.minutes()), Some(16 * 60), "{kind}: 2 days remain");
        let row = assignment(&staged);
        assert_eq!(row["actual_start"], json!("2027-01-05 08:00"), "{kind}: the assignment takes the activity's actual start");
        if rate_held {
            assert_eq!(text(&row, "remaining_units_hours"), Some(16.0), "{kind}: units = 1 an hour x 16 h");
        } else {
            assert_eq!(text(&row, "remaining_units_hours"), Some(40.0), "{kind}: the units are held");
            assert_eq!(text(&row, "remaining_units_per_hour"), Some(2.5), "{kind}: 40 units over 16 h");
        }
        assert_eq!(text(&row, "planned_units_hours"), Some(40.0), "{kind}: the planned units stay");
    }
}

/// A finished row: the activity is completed, its assignment has both dates and no remaining units, and the project schedules.
#[test]
fn a_finished_sheet_row_finishes_the_assignment_too() {
    for (kind, _) in TYPES {
        let p = project(kind);
        let bytes = sheet("TP", "2027-01-15 08:00", p.revision, &[Row { start: Some((2027, 1, 5)), finish: Some((2027, 1, 11)), ..row("A") }]);
        let preview = import::preview(&p.state, p.revision, &bytes, "sheet.xlsx").unwrap();
        assert!(preview.refused.is_none() && preview.counts.need_you == 0, "{kind}: {:?} {:?}", preview.refused, preview.rows);
        let mut staged = apply::stage(p.clone(), &preview).unwrap_or_else(|e| panic!("{kind}: {e}"));
        staged.schedule().unwrap_or_else(|e| panic!("{kind}: {e}"));
        let row = assignment(&staged);
        assert_eq!(staged.document().input.activities.iter().find(|a| a.id == "A").unwrap().status, "completed", "{kind}");
        assert_eq!(text(&row, "remaining_units_hours"), Some(0.0), "{kind}: nothing remains");
        assert!(row["actual_start"].is_string() && row["actual_finish"].is_string(), "{kind}: both dates");
    }
}
