//! Project issues (PROJISSU) of an imported project.
//! Each issue is typed as `XER-<issue_id>` (the XER export then writes it under the file's own number), with its name,
//! notes, status, priority, activity, Identified By and Date Identified and its Lower / Upper Threshold and Actual Value
//! boxes. The XER export finds an issue's row by that number and writes only the cells an edit changed
//! element, the threshold link, the resolution date and Tracking layout. An issue SAM cannot hold (no name, a name over
//! 100 characters, which the export refuses) stays in the file only.
use super::{Family, Patch};
use sam_domain::project_issues::{IssuePriority, IssueStatus, IssueTracking, ProjectIssue};
use sam_domain::workspace::ProjectDocument;
use std::collections::BTreeMap;
use std::sync::Arc;

pub const FAMILY: Family = Family { name: "project issues", held, type_from_file };

fn held(doc: &ProjectDocument) -> bool {
    !doc.project_issues.is_empty()
}

fn box_value(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty() && text.len() <= 64 && !text.chars().any(char::is_control)).then(|| text.to_owned())
}

fn type_from_file(doc: &ProjectDocument) -> Option<Patch> {
    use sam_exchange::source_families::{cell, read};
    let source = doc.source_xer.as_ref()?;
    let file = read(source, doc.source_project_code(), &["TASK", "PROJISSU"]).ok()?;
    let current_of: BTreeMap<String, String> = doc.input.activities.iter()
.map(|a| (doc.activity_source_codes.get(&a.id).cloned().unwrap_or_else(|| a.id.clone()), a.id.clone()))
.collect();
    let activity_of: BTreeMap<String, String> = file.rows("TASK").iter()
.filter_map(|t| Some((cell(t, "task_id").to_owned(), current_of.get(cell(t, "task_code"))?.clone())))
.collect();
    let mut issues = Vec::new();
    for row in file.rows("PROJISSU") {
        let number = cell(row, "issue_id").trim();
        let title = cell(row, "issue_name").trim().to_owned();
        if number.is_empty() || number.parse::<usize>().is_err() || title.is_empty() || title.chars().count() > 100 || title.chars().any(char::is_control) {
            continue;
        }
        let status = cell(row, "status_code").to_ascii_lowercase();
        let priority = cell(row, "priority_type").to_ascii_lowercase();
        let task = cell(row, "task_id").trim();
        let date = cell(row, "add_date").get(..10).filter(|d| sam_domain::risk::check_civil_date("Date identified", d).is_ok()).map(str::to_owned);
        let identified_by = Some(cell(row, "add_by_name").trim().to_owned())
.filter(|n| !n.is_empty() && n.chars().count() <= 255 && !n.chars().any(char::is_control));
        let description: String = crate::resource_copy::accounts::description_from_xer(cell(row, "issue_notes"))
.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        issues.push(ProjectIssue {
            id: format!("XER-{number}"),
            title,
            description,
            status: if status.contains("closed") { IssueStatus::Closed } else if status.contains("hold") { IssueStatus::OnHold } else { IssueStatus::Open },
            owner_resource_id: None,
            priority: if priority.contains("high") || priority.contains("top") { IssuePriority::High } else if priority.contains("low") { IssuePriority::Low } else { IssuePriority::Normal },
            activity_ids: activity_of.get(task).cloned().into_iter().collect(),
            identified_by,
            date_identified: date,
            tracking: IssueTracking {
                lower_value: box_value(cell(row, "lo_parm_value")),
                upper_value: box_value(cell(row, "hi_parm_value")),
                actual_value: box_value(cell(row, "issue_value")),
..IssueTracking::default()
            },
        });
    }
    let records: Vec<serde_json::Value> = issues.iter().filter_map(|i| sam_domain::project_issues::write_record(i).ok()).collect();
    if records.is_empty() {
        return None;
    }
    Some(Arc::new(move |doc: &mut ProjectDocument| doc.project_issues = records.clone()))
}
