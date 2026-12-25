//! Open Ends and Constraints: activities missing a predecessor or a successor, and every constraint (type, date), with the
//! deliberate reasons Schedule Health's marks hold (the project's `health-marks` record in the workspace database).
use super::Header;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpenEndRow {
    pub activity_id: String,
    pub name: String,
    /// "predecessor", "successor" or "predecessor and successor".
    pub missing: String,
    /// The planner's reason when the activity is marked deliberate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deliberate_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConstraintRow {
    pub activity_id: String,
    pub name: String,
    /// "Mandatory Finish", "Start On or After",...
    pub constraint: String,
    /// YYYY-MM-DD; none for As Late As Possible.
    pub date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deliberate_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpenEndsReport {
    pub header: Header,
    pub open_ends: Vec<OpenEndRow>,
    pub constraints: Vec<ConstraintRow>,
    /// Whether Schedule Health's marks file was found and read.
    pub marks_read: bool,
}

use super::read::{Ctx, day, deliberate_marks, said, show};
use sam_lang::{tr, trs};
use crate::Result;
use crate::report_page::{Align, Cell, Column, Page, Row};
use std::collections::BTreeSet;

const OPEN_END_WORDS: [&str; 8] = ["logic", "dangl", "open", "predecessor", "successor", "start-driven", "finish", "end"];
const CONSTRAINT_WORDS: [&str; 5] = ["constraint", "hard", "soft", "mandatory", "date"];

fn reason_for(marks: &[(String, String, String)], activity: &str, words: &[&str]) -> Option<String> {
    marks
.iter()
.find(|(check, subject, _)| subject == activity && (check.is_empty() || words.iter().any(|w| check.to_ascii_lowercase().contains(w))))
.map(|(_, _, reason)| reason.clone())
}

pub(super) fn build(ctx: &Ctx) -> Result<OpenEndsReport> {
    let (marks, marks_read) = deliberate_marks(ctx.workspace, ctx.records, &ctx.doc.input.project.id);
    let has_pred: BTreeSet<&str> = ctx.doc.input.relationships.iter().map(|r| r.successor.as_str()).collect();
    let has_succ: BTreeSet<&str> = ctx.doc.input.relationships.iter().map(|r| r.predecessor.as_str()).collect();
    let mut open_ends = vec![];
    let mut constraints = vec![];
    for act in &ctx.doc.input.activities {
        let Some(a) = ctx.now.get(&act.id) else { continue };
        if !a.ordinary() || a.completed() {
            continue;
        }
        let no_pred = !has_pred.contains(a.id.as_str()) && a.status == "not_started" && a.ty != "start_milestone";
        let no_succ = !has_succ.contains(a.id.as_str()) && a.ty != "finish_milestone";
        if no_pred || no_succ {
            open_ends.push(OpenEndRow {
                activity_id: a.id.clone(),
                name: a.name.clone(),
                missing: match (no_pred, no_succ) {
                    (true, true) => "predecessor and successor",
                    (true, false) => "predecessor",
                    _ => "successor",
                }
.into(),
                deliberate_reason: reason_for(&marks, &a.id, &OPEN_END_WORDS),
            });
        }
        for constraint in &act.constraints {
            let mut one = act.clone();
            one.constraints = vec![constraint.clone()];
            let (label, date) = match sam_engine::primary_constraint(&one) {
                Ok(Some((kind, date))) => (kind.label().to_owned(), date.map(|d| day(d).to_owned())),
                _ => ("Constraint SAM keeps but does not calculate".to_owned(), None),
            };
            constraints.push(ConstraintRow { activity_id: a.id.clone(), name: a.name.clone(), constraint: label, date, deliberate_reason: reason_for(&marks, &a.id, &CONSTRAINT_WORDS) });
        }
    }
    open_ends.sort_by(|a, b| a.activity_id.cmp(&b.activity_id));
    constraints.sort_by(|a, b| (a.date.as_deref().unwrap_or(""), a.activity_id.as_str()).cmp(&(b.date.as_deref().unwrap_or(""), b.activity_id.as_str())));
    Ok(OpenEndsReport { header: ctx.header("Open Ends and Constraints"), open_ends, constraints, marks_read })
}

fn no_words(missing: &str) -> &'static str {
    match missing {
        "predecessor" => "No predecessor",
        "successor" => "No successor",
        _ => "No predecessor and successor",
    }
}

pub(super) fn page(report: &OpenEndsReport, printed: &str) -> Page {
    let h = &report.header;
    let mut page = Page::new(&h.title, &format!("{} \u{00B7} {}", h.project_name, h.project_id), printed);
    page.meta.push(trs(format!("Data date {}", show(&h.data_date))));
    page.meta.push(trs(format!("{} activities missing logic, {} constraints", report.open_ends.len(), report.constraints.len())));
    if report.marks_read {
        page.meta.push(tr("Reasons are the ones marked deliberate in Schedule Health").into());
    }
    let col = |t: &str, share: f32, align: Align| Column { title: tr(t).into(), share, align, ticks: vec![] };
    page.table.columns = vec![
        col("Activity", 5.0, Align::Left),
        col("Name", 15.0, Align::Left),
        col("Finding", 9.0, Align::Left),
        col("Date", 5.5, Align::Left),
        col("Deliberate: the reason", 18.0, Align::Left),
    ];
    let reason = |r: &Option<String>| r.as_ref().map_or(Cell::Empty, |t| Cell::Text(t.clone()));
    page.table.rows.push(Row::Band { label: trs(format!("Missing a predecessor or a successor ({})", report.open_ends.len())) });
    if report.open_ends.is_empty() {
        page.table.rows.push(Row::Cells { cells: vec![Cell::Empty, Cell::Note(tr("Every activity has the logic it needs.").into())] });
    }
    for r in &report.open_ends {
        page.table.rows.push(Row::Cells { cells: vec![Cell::Text(r.activity_id.clone()), Cell::Text(r.name.clone()), Cell::Text(tr(no_words(&r.missing)).into()), Cell::Empty, reason(&r.deliberate_reason)] });
    }
    page.table.rows.push(Row::Band { label: trs(format!("Constraints ({})", report.constraints.len())) });
    if report.constraints.is_empty() {
        page.table.rows.push(Row::Cells { cells: vec![Cell::Empty, Cell::Note(tr("No activity has a constraint.").into())] });
    }
    for r in &report.constraints {
        page.table.rows.push(Row::Cells {
            cells: vec![Cell::Text(r.activity_id.clone()), Cell::Text(r.name.clone()), Cell::Text(tr(&r.constraint).into()), r.date.as_deref().map_or(Cell::Empty, |d| Cell::Date(said(d))), reason(&r.deliberate_reason)],
        });
    }
    page
}
