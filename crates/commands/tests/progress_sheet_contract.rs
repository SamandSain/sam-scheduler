//! The Excel progress sheet (plan 0.4, section 3): export, the read-only import preview and the staged apply.
//! Written, compiled and run only in the end test pass.
//!
//! Run: `tools\cargo.ps1 test -p sam-commands --test progress_sheet_contract`
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};
use sam_commands::lan::ProjectRevision;
use sam_commands::progress_sheet::{ActivityChoice, ExportColumns, ExportOptions, ResultKind, apply, export, import};
use sam_commands::{Session, new_document};
use serde_json::{Value, json};

fn cmd(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}

/// Data date Friday 2027-01-15 08:00. A (16h) -> B (16h) -> C (8h) and an independent E (8h); nothing started.
fn project(id: &str) -> ProjectRevision {
    let mut s = Session::new(new_document(id, "Progress sheet test", "2027-01-15 08:00").unwrap()).unwrap();
    cmd(&mut s, json!({"command":"project_details","name":"Progress sheet test","planned_start":"2027-01-04 08:00","data_date":"2027-01-15 08:00"}));
    for (a, hours) in [("A", 16), ("B", 16), ("C", 8), ("E", 8)] {
        cmd(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":a,"name":format!("Activity {a}"),"wbs":"ROOT","duration_hours":hours}));
    }
    cmd(&mut s, json!({"command":"link","predecessor":"A","successor":"B"}));
    cmd(&mut s, json!({"command":"link","predecessor":"B","successor":"C"}));
    s.schedule().unwrap();
    ProjectRevision { revision: 1, state: s.state().clone() }
}

fn options(file: &str) -> ExportOptions {
    ExportOptions { activities: ActivityChoice::AllUnfinished, one_sheet_per_wbs: true, columns: ExportColumns::default(), file: file.into() }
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

fn read(p: &ProjectRevision, bytes: &[u8]) -> sam_commands::progress_sheet::ImportPreview {
    import::preview(&p.state, p.revision, bytes, "sheet.xlsx").unwrap()
}

#[test]
fn export_then_import_with_nothing_filled_gives_no_changes() {
    let p = project("UP");
    let (bytes, report) = export::build(&p.state, p.revision, &options("a.xlsx"), "2027-01-15 09:00").unwrap();
    assert_eq!(report.activities, 4);
    assert_eq!(report.sheets.len(), 1);
    let preview = read(&p, &bytes);
    assert!(preview.refused.is_none(), "{:?}", preview.refused);
    assert!(preview.belongs.this_project && preview.belongs.data_date_matches);
    assert_eq!(preview.counts.values_change, 0);
    assert_eq!(preview.counts.need_you, 0);
    assert!(preview.edits.is_empty() && preview.rows.is_empty());
    assert!(apply::changes(&p.state, &preview).is_err(), "nothing to apply");
    // The same export again gives the same bytes: the sheet depends only on the project and the time written into it.
    assert_eq!(bytes, export::build(&p.state, p.revision, &options("a.xlsx"), "2027-01-15 09:00").unwrap().0);
}

#[test]
fn another_projects_sheet_is_refused() {
    let p = project("UP");
    let other = project("OT");
    let (bytes, _) = export::build(&other.state, other.revision, &options("a.xlsx"), "2027-01-15 09:00").unwrap();
    let preview = read(&p, &bytes);
    let why = preview.refused.expect("refused");
    assert!(why.contains("belongs to project OT"), "{why}");
    assert!(preview.rows.is_empty() && preview.edits.is_empty());
    assert!(!preview.belongs.this_project);
}

#[test]
fn a_sheet_without_the_fingerprint_is_refused() {
    let p = project("UP");
    let mut book = Workbook::new();
    let ws = book.add_worksheet();
    ws.write_string(0, 0, "Activity").unwrap();
    ws.write_string(1, 0, "A").unwrap();
    let preview = read(&p, &book.save_to_buffer().unwrap());
    assert!(preview.refused.expect("refused").contains("no SAM fingerprint"));
    assert!(preview.rows.is_empty() && preview.edits.is_empty());
}

#[test]
fn a_different_data_date_is_a_note_and_the_rows_are_still_read() {
    let p = project("UP");
    let bytes = sheet("UP", "2027-01-08 08:00", 1, &[Row { start: Some((2027, 1, 5)), ..row("E") }]);
    let preview = read(&p, &bytes);
    assert!(preview.refused.is_none());
    assert!(!preview.belongs.data_date_matches);
    assert!(preview.notes.iter().any(|n| n.text.contains("data date")), "{:?}", preview.notes);
    assert_eq!(preview.counts.values_change, 1);
}

#[test]
fn an_actual_finish_sets_remaining_to_zero_and_completes_the_activity() {
    let p = project("UP");
    let bytes = sheet("UP", "2027-01-15 08:00", 1, &[Row { start: Some((2027, 1, 5)), finish: Some((2027, 1, 6)), ..row("A") }]);
    let preview = read(&p, &bytes);
    assert_eq!(preview.counts.values_change, 2, "{:?}", preview.rows);
    let finish = preview.rows.iter().find(|r| r.field == "Actual Finish").unwrap();
    assert_eq!(finish.kind, ResultKind::Changes);
    assert!(finish.result.contains("Remaining becomes 0"), "{}", finish.result);
    let progress = preview.edits[0].progress.as_ref().unwrap();
    assert_eq!(progress.status, "completed");
    assert_eq!(progress.remaining_duration_hours.minutes(), 0);
}

#[test]
fn an_actual_start_makes_the_activity_in_progress() {
    let p = project("UP");
    let preview = read(&p, &sheet("UP", "2027-01-15 08:00", 1, &[Row { start: Some((2027, 1, 5)), remaining: Some(1.0), ..row("A") }]));
    let progress = preview.edits[0].progress.as_ref().unwrap();
    assert_eq!(progress.status, "in_progress");
    assert!(preview.rows.iter().any(|r| r.field == "Actual Start" && r.result.contains("In Progress")));
}

#[test]
fn out_of_sequence_is_a_flagged_change() {
    let p = project("UP");
    // B starts although its predecessor A has not finished.
    let preview = read(&p, &sheet("UP", "2027-01-15 08:00", 1, &[Row { start: Some((2027, 1, 6)), ..row("B") }]));
    let r = preview.rows.iter().find(|r| r.activity == "B").unwrap();
    assert_eq!(r.kind, ResultKind::Changes);
    assert!(r.out_of_sequence && r.result.contains("out of sequence"), "{}", r.result);
    assert_eq!(preview.counts.values_change, 1);
    assert_eq!(preview.counts.need_you, 1);
    assert_eq!(preview.edits.len(), 1, "kept as reported");
}

#[test]
fn an_unknown_activity_is_not_read() {
    let p = project("UP");
    let preview = read(&p, &sheet("UP", "2027-01-15 08:00", 1, &[Row { start: Some((2027, 1, 12)), ..row("A9999") }]));
    let r = &preview.rows[0];
    assert_eq!(r.kind, ResultKind::NotRead);
    assert!(r.result.contains("Add it in Activities"));
    assert!(preview.edits.is_empty());
    assert_eq!(preview.counts.not_read, 1);
}

#[test]
fn the_values_that_need_you_are_named() {
    let p = project("UP");
    let preview = read(&p, &sheet("UP", "2027-01-15 08:00", 1, &[
        Row { finish: Some((2027, 1, 6)), ..row("A") },                                   // finish without a start
        Row { start: Some((2027, 1, 8)), finish: Some((2027, 1, 6)), ..row("E") },        // finish before the start
        Row { start: Some((2027, 1, 7)), remaining: Some(-1.0), ..row("C") },             // remaining below 0
        Row { start: Some((2027, 2, 1)), ..row("B") },                                    // after the data date
    ]));
    assert!(preview.edits.iter().all(|e| e.activity != "A" && e.activity != "B"), "{:?}", preview.edits);
    let need: Vec<_> = preview.rows.iter().filter(|r| r.kind == ResultKind::NeedsYou).map(|r| (r.activity.as_str(), r.field.as_str())).collect();
    assert!(need.contains(&("A", "Actual Finish")) && need.contains(&("E", "Actual Finish")) && need.contains(&("C", "Remaining")) && need.contains(&("B", "Actual Start")), "{need:?}");
}

#[test]
fn apply_stages_the_ordinary_edits_and_writes_nothing_before_commit() {
    let p = project("UP");
    let before = serde_json::to_value(&p.state).unwrap();
    let bytes = sheet("UP", "2027-01-15 08:00", 1, &[Row { start: Some((2027, 1, 5)), finish: Some((2027, 1, 6)), note: Some("Done early"), ..row("A") }]);
    let preview = read(&p, &bytes);
    let changes = apply::changes(&p.state, &preview).unwrap();
    assert_eq!(changes.len(), 2, "one progress edit and one note");
    let staged = apply::stage(p.clone(), &preview).unwrap();
    let a = staged.document().input.activities.iter().find(|a| a.id == "A").unwrap();
    assert_eq!(a.status, "completed");
    assert_eq!(a.remaining_duration_hours.map(|h| h.minutes()), Some(0));
    assert!(staged.document().activity_notes.iter().any(|n| n["topic_id"] == "progress" && n["text"] == "Done early"));
    // The stored project is the one it was: staging works on a copy.
    assert_eq!(serde_json::to_value(&p.state).unwrap(), before);
    let again = Session::from_persisted_state(p.state.clone(), p.revision).unwrap();
    assert!(again.document().activity_notes.is_empty());
    assert_eq!(again.document().input.activities.iter().find(|a| a.id == "A").unwrap().status, "not_started");
}

#[test]
fn the_workbook_is_unchanged_by_a_preview() {
    let p = project("UP");
    let dir = std::env::temp_dir().join(format!("sam-progress-sheet-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("sheet.xlsx");
    std::fs::write(&file, sheet("UP", "2027-01-15 08:00", 1, &[Row { start: Some((2027, 1, 5)), ..row("A") }])).unwrap();
    let before = sam_domain::sha256(&std::fs::read(&file).unwrap());
    let preview = import::preview_file(&p.state, p.revision, &file).unwrap();
    assert_eq!(preview.counts.values_change, 1);
    assert_eq!(before, sam_domain::sha256(&std::fs::read(&file).unwrap()));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn sheet_names_come_from_the_wbs_names_and_are_unique_and_short() {
    let p = project("UP");
    let (bytes, report) = export::build(&p.state, p.revision, &options("a.xlsx"), "2027-01-15 09:00").unwrap();
    for s in &report.sheets {
        assert!(s.name.chars().count() <= 31 && !s.name.contains(['[', ']', ':', '*', '?', '/', '\\']));
    }
    let names: std::collections::BTreeSet<_> = report.sheets.iter().map(|s| s.name.to_lowercase()).collect();
    assert_eq!(names.len(), report.sheets.len());
    // The hidden SAM sheet is in the file and no other sheet is called that.
    let text = sam_exchange::xlsx::sheets_text(&bytes).unwrap();
    assert!(text.iter().any(|(n, _)| n == "SAM"));
    assert_eq!(text.iter().filter(|(n, _)| n.eq_ignore_ascii_case("sam")).count(), 1);
}

fn late_actuals_sheet() -> Vec<u8> {
    // Actuals on 2027-01-20 and 2027-01-22, after the data date 2027-01-15.
    sheet("UP", "2027-01-15 08:00", 1, &[
        Row { start: Some((2027, 1, 20)), finish: Some((2027, 1, 22)), ..row("E") },
        Row { start: Some((2027, 1, 12)), ..row("A") },
    ])
}

#[test]
fn actuals_after_the_data_date_give_a_suggested_data_date() {
    let p = project("UP");
    let preview = read(&p, &late_actuals_sheet());
    assert!(preview.new_data_date.is_none());
    let suggested = preview.suggested_data_date.clone().expect("a suggestion");
    assert!(suggested.starts_with("2027-01-23"), "the day after the latest actual: {suggested}");
    // The two late rows need you; the one inside the data date is an ordinary change.
    assert_eq!(preview.rows.iter().filter(|r| r.kind == ResultKind::NeedsYou).count(), 2);
    assert!(read(&p, &sheet("UP", "2027-01-15 08:00", 1, &[Row { start: Some((2027, 1, 12)), ..row("A") }])).suggested_data_date.is_none());
}

#[test]
fn reading_at_the_suggested_data_date_turns_those_rows_into_changes() {
    let p = project("UP");
    let preview = read(&p, &late_actuals_sheet());
    let suggested = preview.suggested_data_date.clone().unwrap();
    let dir = std::env::temp_dir().join(format!("sam-progress-sheet-at-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("late.xlsx");
    std::fs::write(&file, late_actuals_sheet()).unwrap();
    let at = import::preview_file_at(&p.state, p.revision, &file, Some(&suggested)).unwrap();
    assert_eq!(at.new_data_date.as_deref(), Some(suggested.as_str()));
    assert_eq!(at.rows.iter().filter(|r| r.kind == ResultKind::NeedsYou).count(), 0, "{:?}", at.rows);
    assert_eq!(at.counts.values_change, 3);
    // A date after the NEW data date still needs you.
    let sooner = import::preview_file_at(&p.state, p.revision, &file, Some("2027-01-21")).unwrap();
    assert!(sooner.rows.iter().any(|r| r.field == "Actual Finish" && r.kind == ResultKind::NeedsYou), "{:?}", sooner.rows);
    // A new data date before the project's own is refused.
    assert!(import::preview_file_at(&p.state, p.revision, &file, Some("2027-01-10")).is_err());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn apply_starts_with_the_data_date_change_and_the_set_goes_through_in_order() {
    let p = project("UP");
    let suggested = read(&p, &late_actuals_sheet()).suggested_data_date.unwrap();
    let preview = import::preview_at(&p.state, p.revision, &late_actuals_sheet(), "late.xlsx", Some(&suggested)).unwrap();
    let changes = apply::changes(&p.state, &preview).unwrap();
    assert!(matches!(changes.first(), Some(sam_commands::activity_network::Change::ProjectDetails { data_date, .. }) if *data_date == suggested));
    let session = Session::from_persisted_state(p.state.clone(), p.revision).unwrap();
    let commands = sam_commands::progress_sheet::apply(&session, &preview).unwrap();
    assert!(matches!(commands.first(), Some(sam_commands::Command::ProjectDetails { .. })));
    // Staged in order: the data date moves, then the actuals after the old data date are accepted.
    let staged = apply::stage(p.clone(), &preview).unwrap();
    assert_eq!(staged.document().input.project.data_date, suggested);
    let e = staged.document().input.activities.iter().find(|a| a.id == "E").unwrap();
    assert_eq!(e.status, "completed");
    assert_eq!(p.state.document.input.project.data_date, "2027-01-15 08:00", "the stored project is untouched");
}

/// End test pass (4 Dec 2026, the month on the public airport sample): a milestone the crew marks done with the same day
/// as its Actual Start and Actual Finish is one date, so SAM takes it as written (it was refused: the start took the day's
/// start and the finish its end, two different moments).
#[test]
fn a_milestone_with_the_same_day_as_start_and_finish_is_taken() {
    let mut s = Session::new(project("UP").state.document.clone()).unwrap();
    cmd(&mut s, json!({"command":"upsert_typed_activity","previous_id":null,"id":"M","name":"Activity M","wbs":"ROOT","activity_type":"start_milestone","duration_hours":0}));
    s.schedule().unwrap();
    let p = ProjectRevision { revision: 1, state: s.state().clone() };
    let preview = read(&p, &sheet("UP", "2027-01-15 08:00", 1, &[Row { start: Some((2027, 1, 5)), finish: Some((2027, 1, 5)), ..row("M") }]));
    assert_eq!(preview.counts.need_you, 0, "{:?}", preview.rows);
    let progress = preview.edits[0].progress.as_ref().unwrap();
    assert_eq!(progress.status, "completed");
    assert_eq!(progress.actual_start, progress.actual_finish, "one moment");
}

/// The crew writes an activity's Actual Finish and leaves the remaining days the sheet came with: nothing remains once it
/// finishes, so that old figure is set aside, not a question for the planner (end test pass, 4 Dec 2026). A remaining
/// figure the crew changed beside a finish still needs the planner.
#[test]
fn a_finish_beside_the_remaining_days_the_sheet_came_with_is_taken() {
    let mut s = Session::new(project("UP").state.document.clone()).unwrap();
    cmd(&mut s, json!({"command":"activity_progress","id":"A","status":"in_progress","actual_start":"2027-01-05 08:00","actual_finish":null,"remaining_duration_hours":8}));
    s.schedule().unwrap();
    let p = ProjectRevision { revision: 1, state: s.state().clone() };
    let kept = read(&p, &sheet("UP", "2027-01-15 08:00", 1, &[Row { start: Some((2027, 1, 5)), finish: Some((2027, 1, 7)), remaining: Some(1.0), ..row("A") }]));
    assert_eq!(kept.counts.need_you, 0, "{:?}", kept.rows);
    assert_eq!(kept.edits[0].progress.as_ref().unwrap().status, "completed");
    let changed = read(&p, &sheet("UP", "2027-01-15 08:00", 1, &[Row { start: Some((2027, 1, 5)), finish: Some((2027, 1, 7)), remaining: Some(3.0), ..row("A") }]));
    assert_eq!(changed.counts.need_you, 1, "{:?}", changed.rows);
}
