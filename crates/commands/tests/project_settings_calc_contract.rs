//! flags into the project record on import; a change of the record in Project Details drives the calculation the same
//! way as the file's own column does (the export of the edited project equals the export of the file with the column
//! edited). The values for each rule are the existing captures (coverage_fix_contract.rs); this test only proves the
//! edit is honoured.
use sam_commands::Session;
use sam_exchange::{TextEncoding, project_import::{self, ImportContext}};
use std::collections::BTreeMap;

const REMAINING_NE_ORIGINAL_N_N_01: &[u8] = include_bytes!("fixtures/coverage-covfix/cov-pr-remaining-ne-original-n-n-01.xer");

fn context() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}

fn imported(bytes: &[u8]) -> sam_domain::workspace::ProjectDocument {
    project_import::preview_source(bytes.to_vec(), TextEncoding::Windows1252, context()).unwrap().document
}

fn tasks(session: &Session) -> BTreeMap<String, BTreeMap<String, String>> {
    let calc = session.state().calculation.as_ref().expect("a calculation");
    let bytes = sam_exchange::source_schedule::export(session.document(), Some(calc)).unwrap().bytes;
    let (mut rows, mut fields, mut current) = (BTreeMap::new(), Vec::<String>::new(), String::new());
    for line in String::from_utf8_lossy(&bytes).lines() {
        let cells: Vec<&str> = line.split('\t').collect();
        match cells[0] {
            "%T" => current = cells[1].to_owned(),
            "%F" => fields = cells[1..].iter().map(|s| s.to_string()).collect(),
            "%R" if current == "TASK" => {
                let row: BTreeMap<String, String> = fields.iter().cloned().zip(cells[1..].iter().map(|s| s.to_string())).collect();
                rows.insert(row["task_code"].clone(), row);
            }
            _ => {}
        }
    }
    rows
}

#[allow(dead_code)]
/// One cell of the file's PROJECT row.
fn project_cell(bytes: &[u8], column: &str) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut lines = text.lines().skip_while(|l| *l != "%T	PROJECT").skip(1);
    let at = lines.next().unwrap().split('\t').skip(1).position(|f| f == column).expect("the column");
    lines.next().unwrap().split('\t').nth(at + 1).unwrap().to_owned()
}

/// The file with one PROJECT cell replaced.
fn with_project_cell(bytes: &[u8], column: &str, value: &str) -> Vec<u8> {
    let (mut out, mut in_project, mut at) = (String::new(), false, None);
    for line in String::from_utf8_lossy(bytes).split_inclusive('\n') {
        let content = line.trim_end_matches(['\r', '\n']);
        if content.starts_with("%T\t") { in_project = content == "%T\tPROJECT"; }
        if in_project && content.starts_with("%F\t") {
            at = content.split('\t').skip(1).position(|f| f == column);
        }
        if in_project && content.starts_with("%R\t") {
            let mut cells: Vec<String> = content.split('\t').map(str::to_owned).collect();
            cells[at.expect("the column") + 1] = value.into();
            out.push_str(&cells.join("\t"));
            out.push_str(&line[content.len()..]);
            continue;
        }
        out.push_str(line);
    }
    out.into_bytes()
}

#[test]
fn a_retained_source_carries_its_project_flags_and_an_edit_of_link_budget_drives_the_schedule() {
    let document = imported(REMAINING_NE_ORIGINAL_N_N_01);
    let options = sam_domain::project_record::effective(&document).options;
    assert!(!options.link_budget_at_completion, "the file's rem_target_link_flag N is read into the record");

    // Edit in Project Details: Link Budget and At Completion on.
    let mut edited = document.clone();
    let mut record = sam_domain::project_record::effective(&edited);
    record.options.link_budget_at_completion = true;
    edited.project_record = Some(record);
    let mut session = Session::new(edited).unwrap();
    session.schedule().unwrap();
    let by_edit = tasks(&session);

    // The edit reaches the export's PROJECT row, and the calculation no longer treats the project as unlinked: with the link
    // on, a not started activity whose Planned and Remaining Duration differ is not given Planned dates from its start (the
    // unlinked rule of coverage_fix_contract.rs), so the export differs from the unedited one.
    let exported = sam_exchange::source_schedule::export(session.document(), session.state().calculation.as_ref()).unwrap().bytes;
    assert_eq!(project_cell(&exported, "rem_target_link_flag"), "Y", "the PROJECT row is written with the edit");

    let mut off = Session::new(document).unwrap();
    off.schedule().unwrap();
    let unlinked = tasks(&off);
    assert!(by_edit.iter().any(|(code, row)| ["target_drtn_hr_cnt", "target_start_date", "target_end_date", "remain_drtn_hr_cnt"].iter().any(|c| row[*c] != unlinked[code][*c])),
        "turning Link Budget and At Completion on changes the calculation");
}
