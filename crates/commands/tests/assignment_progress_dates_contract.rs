//! R25-RESPROG: a resource assignment's actual start, actual finish and remaining units follow its activity's progress
//! (`assignments::follow_activity_progress`, called from the activity progress command and the assigned progress
//! command, so the progress sheet, Apply Actuals, Update Progress, the desktop, the command line and MCP all get it).
//! Invented data only. Written in the build phase; compiled, run only in the end test pass.
//!
//! Run: `tools\cargo.ps1 test -p sam-commands --test assignment_progress_dates_contract`
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};
use sam_commands::lan::ProjectRevision;
use sam_commands::progress_sheet::{import};
use sam_commands::{Session, new_document};
use sam_domain::assignments::ResourceAssignment;
use serde_json::{Value, json};

const START: &str = "2095-02-08 08:00";
const FINISH: &str = "2095-02-09 17:00";

/// The desktop's own path: a reviewed change is shown as a Preview and then applied exactly.
fn apply(s: &mut Session, v: Value) -> Result<(), String> {
    let command: sam_commands::Command = serde_json::from_value(v).unwrap();
    match s.route_for_review(command.clone())? {
        sam_commands::ReviewRoute::Review(preview) => s.apply_review_preview(preview),
        sam_commands::ReviewRoute::Direct => s.execute(command),
    }
}

/// Activity A (16 h) with `resources` assignments (R1, R2,...) of 8 units each; data date 2095-02-10 17:00.
/// `resource_dependent` makes it a Resource Dependent activity (the progress sheet reads those). The activity progress
/// command is refused for a Task Dependent activity with assignments typed in SAM (their hours are entered with them:
/// assigned progress, `step`).
fn setup(resources: usize, resource_dependent: bool) -> Session {
    let mut s = Session::new(new_document("ASG-DATES", "Assignment dates", "2095-02-10 17:00").unwrap()).unwrap();
    apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":16})).unwrap();
    let mut changes = vec![];
    for n in 1..=resources {
        let id = format!("R{n}");
        changes.push(json!({"command":"add_resource","id":id,"name":id,"resource_type":"labor"}));
        changes.push(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":id,"planned_units_hours":"8","remaining_units_hours":"8"}));
    }
    let request: sam_commands::resource_network::Request = serde_json::from_value(json!({"expected_revision":1,"changes":changes})).unwrap();
    let staged = sam_commands::resource_network::stage(ProjectRevision { revision: 1, state: s.state().clone() }, &request).unwrap();
    let mut d = staged.document().clone();
    for r in &mut d.input.activities[0].resources {
        r["fixed_units_per_hour"] = json!("0.500");
    }
    if resource_dependent {
        d.input.activities[0].activity_type = "resource_dependent".into();
    }
    Session::new(d).unwrap()
}

fn rows(s: &Session) -> Vec<ResourceAssignment> {
    s.document().input.activities[0].resources.iter().map(|v| ResourceAssignment::read(v).unwrap()).collect()
}

/// One progress step as SAM takes it for an activity with assignments typed in SAM: the activity's status and dates with
/// each assignment's hours (assigned progress; the activity-only progress command is refused for them: "Progressed local
/// assignments require explicit Actual units and Remaining Duration"). Each assignment has 8 units: 2 worked and 6 left
/// while in progress, all 8 worked when finished, none when not started. No assignment date is given, so every date the
/// assignments get comes from `follow_activity_progress` (end test pass, 4 Dec 2026).
fn step(s: &mut Session, status: &str, start: Option<&str>, finish: Option<&str>, remaining: u32) -> Result<(), String> {
    let (actual, left) = match status {
        "completed" => ("8", "0"),
        "not_started" => ("0", "8"),
        _ => ("2", "6"),
    };
    let assignments: Vec<Value> = rows(s).iter().map(|r| json!({"resource_id": r.resource_id, "actual_units_hours": actual, "remaining_units_hours": left})).collect();
    apply(s, json!({"command":"assigned_activity_progress","id":"A","status":status,"actual_start":start,"actual_finish":finish,"remaining_duration_hours":remaining,"assignments":assignments}))
}

#[test]
fn starting_an_activity_gives_its_one_assignment_the_actual_start() {
    let mut s = setup(1, false);
    step(&mut s, "in_progress", Some(START), None, 16).unwrap();
    let r = rows(&s);
    assert_eq!(r[0].actual_start.as_deref(), Some(START));
    assert_eq!(r[0].actual_finish, None);
    assert_eq!(r[0].remaining_units_hours, "6", "a started activity keeps the remaining units entered");
}

#[test]
fn starting_an_activity_gives_both_assignments_the_actual_start() {
    let mut s = setup(2, false);
    step(&mut s, "in_progress", Some(START), None, 16).unwrap();
    for r in rows(&s) {
        assert_eq!((r.actual_start.as_deref(), r.actual_finish.as_deref()), (Some(START), None), "{}", r.resource_id);
    }
}

#[test]
fn an_assignment_lag_is_not_added_to_the_actual_start() {
    let mut s = setup(1, false);
    let mut d = s.document().clone();
    d.input.activities[0].resources[0]["lag_hours"] = json!("8");
    s = Session::new(d).unwrap();
    step(&mut s, "in_progress", Some(START), None, 16).unwrap();
    // 205 of 220 lagged assignments in the reference program's own exports start with their activity.
    assert_eq!(rows(&s)[0].actual_start.as_deref(), Some(START));
}

#[test]
fn finishing_an_activity_gives_its_assignments_both_dates_and_no_remaining_units() {
    let mut s = setup(2, false);
    step(&mut s, "completed", Some(START), Some(FINISH), 0).unwrap();
    for r in rows(&s) {
        assert_eq!((r.actual_start.as_deref(), r.actual_finish.as_deref()), (Some(START), Some(FINISH)), "{}", r.resource_id);
        assert!(sam_domain::assignments::zero_hours(&r.remaining_units_hours), "{}", r.resource_id);
    }
}

#[test]
fn going_back_to_not_started_removes_the_assignments_actual_dates() {
    let mut s = setup(2, false);
    step(&mut s, "in_progress", Some(START), None, 16).unwrap();
    step(&mut s, "not_started", None, None, 16).unwrap();
    for r in rows(&s) {
        assert_eq!((r.actual_start, r.actual_finish), (None, None));
    }
}

#[test]
fn reopening_a_finished_activity_removes_the_assignments_actual_finishes() {
    let mut s = setup(2, false);
    step(&mut s, "completed", Some(START), Some(FINISH), 0).unwrap();
    step(&mut s, "in_progress", Some(START), None, 16).unwrap();
    for r in rows(&s) {
        assert_eq!((r.actual_start.as_deref(), r.actual_finish.as_deref()), (Some(START), None), "{}", r.resource_id);
    }
}

#[test]
fn an_assignments_own_later_actual_start_is_kept() {
    // Started, then R2's own actual start set later (a Not Started activity's assignments hold no actual dates, so the
    // own date is entered once the activity has started); a further progress edit keeps it.
    let mut s = setup(2, false);
    step(&mut s, "in_progress", Some(START), None, 16).unwrap();
    let mut d = s.document().clone();
    d.input.activities[0].resources[1]["actual_start"] = json!("2095-02-09 08:00");
    s = Session::new(d).unwrap();
    step(&mut s, "in_progress", Some(START), None, 8).unwrap();
    let r = rows(&s);
    assert_eq!(r[0].actual_start.as_deref(), Some(START), "the one without a date takes the activity's");
    assert_eq!(r[1].actual_start.as_deref(), Some("2095-02-09 08:00"), "its own later start stays");
}

#[test]
fn the_assigned_progress_command_gives_assignments_without_dates_the_activity_dates_too() {
    let mut s = setup(2, false);
    apply(&mut s, json!({"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":START,"actual_finish":null,"remaining_duration_hours":16,
        "assignments":[{"resource_id":"R1","actual_units_hours":"2","remaining_units_hours":"6"},{"resource_id":"R2","actual_units_hours":"2","remaining_units_hours":"6"}]})).unwrap();
    for r in rows(&s) {
        assert_eq!(r.actual_start.as_deref(), Some(START), "{}", r.resource_id);
    }
}

fn sheet(revision: i64) -> Vec<u8> {
    let mut book = Workbook::new();
    let date = Format::new().set_num_format("dd-mmm-yy");
    let ws = book.add_worksheet();
    ws.set_name("ROOT").unwrap();
    for (c, title) in ["Activity", "Activity Name", "Planned Start", "Planned Finish", "Actual Start", "Actual Finish", "Remaining (days)", "Notes"].iter().enumerate() {
        ws.write_string(2, c as u16, *title).unwrap();
    }
    ws.write_string(3, 0, "A").unwrap();
    ws.write_string(3, 1, "Activity A").unwrap();
    ws.write_datetime_with_format(3, 4, ExcelDateTime::from_ymd(2095, 2, 8).unwrap(), &date).unwrap();
    ws.write_string(5, 0, "This progress sheet belongs to project ASG-DATES: Assignment dates.").unwrap();
    let print = book.add_worksheet();
    print.set_name("SAM").unwrap();
    let columns = json!([
        {"key":"activity","column":0},{"key":"name","column":1},{"key":"planned_start","column":2},{"key":"planned_finish","column":3},
        {"key":"actual_start","column":4},{"key":"actual_finish","column":5},{"key":"remaining","column":6},{"key":"notes","column":7}
    ]);
    for (i, (k, v)) in [
        ("format", "sam-progress-sheet-v1".to_owned()),
        ("project_id", "ASG-DATES".to_owned()),
        ("project_name", "Assignment dates".to_owned()),
        ("data_date", "2095-02-10 17:00".to_owned()),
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

#[test]
fn the_progress_sheet_preview_says_the_assignment_takes_the_activitys_actual_start() {
    let s = setup(1, true);
    let p = ProjectRevision { revision: 1, state: s.state().clone() };
    let preview = import::preview(&p.state, p.revision, &sheet(p.revision), "sheet.xlsx").unwrap();
    assert!(preview.refused.is_none(), "{:?}", preview.refused);
    assert_eq!(preview.assignment_dates.len(), 1, "{:?}", preview.assignment_dates);
    let note = &preview.assignment_dates[0];
    assert_eq!((note.activity.as_str(), note.assignments, note.take_start, note.take_finish), ("A", 1, 1, 0));
    assert_eq!(note.text, "A: 1 resource assignment takes the activity's actual start, 08-Feb-95.");
}

#[test]
fn the_xer_export_carries_the_assignments_actual_start_after_a_start() {
    let mut s = setup(1, false);
    step(&mut s, "in_progress", Some(START), None, 16).unwrap();
    let written = sam_exchange::project_export::export(s.document(), "2095-02-10", "CAD").unwrap_or_else(|e| panic!("export: {e}"));
    let text = String::from_utf8(written.bytes).unwrap();
    let mut lines = text.lines().skip_while(|l| *l != "%T\tTASKRSRC");
    lines.next();
    let fields: Vec<&str> = lines.next().unwrap().split('\t').skip(1).collect();
    let rows: Vec<Vec<&str>> = lines.take_while(|l| l.starts_with("%R")).map(|l| l.split('\t').skip(1).collect()).collect();
    let col = |name: &str| fields.iter().position(|f| *f == name).unwrap_or_else(|| panic!("no column {name}"));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][col("act_start_date")], START);
    assert_eq!(rows[0][col("act_end_date")], "");
}
