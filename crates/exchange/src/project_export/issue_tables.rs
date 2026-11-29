//! Project issue table (PROJISSU): SAM's local project issues.
//! Edited by: ISSUES and any later issue bundle (ISSUHIST history, dates, thresholds).
//!
//! Source of the mapping: The 22.12 release database schema retained under
//! reference-setup (PROJISSU columns, lengths and not-null rules) and the standard
//! 22.12 help (an issue belongs to one WBS element and may name one resource and
//! one activity). The status and priority code spellings (`TS_*`, `PT_*`) follow
//! The standard activity-priority convention and are NOT confirmed against an export:
//! reference cases must confirm them. Written columns: issue_id, proj_id, obs_id
//! (blank, as WBS rows do), priority_type, status_code, issue_name, wbs_id,
//! task_id, rsrc_id, issue_notes, add_by_name (Identified By) and add_date (Date
//! Identified, at 00:00), plus the threshold link and responsible manager when present.
//! SAM has no resolution date, history or tracking layout, so those columns are
//! written empty and ISSUHIST is not written.
//!
//! Refusals (before any byte is written): an unrecognized issue record, a title
//! longer than 100 characters (PROJISSU.issue_name), a description holding a tab,
//! line break or control character, an issue linking more than one activity
//! (an issue names one), and an owner that is not an exported resource.
use super::{threshold_tables, Ctx, Record};
use sam_domain::project_issues::{self, IssuePriority, IssueStatus, ProjectIssue};

/// PROJISSU.issue_name is varchar(100).
const MAX_NAME: usize = 100;
const FIRST_ISSUE_ID: usize = 6001;

pub(super) fn status_code(status: IssueStatus) -> &'static str {
    match status {
        IssueStatus::Open => "TS_Open",
        IssueStatus::OnHold => "TS_OnHold",
        IssueStatus::Closed => "TS_Closed",
    }
}

pub(super) fn priority_type(priority: IssuePriority) -> &'static str {
    match priority {
        IssuePriority::Low => "PT_Low",
        IssuePriority::Normal => "PT_Normal",
        IssuePriority::High => "PT_High",
    }
}

/// The number an imported project's record keeps: a record typed from the file is named `XER-<its ID>` and is
/// written under the file's own number, so the export finds its row; the others are numbered above every kept one.
pub(super) fn file_number(id: &str) -> Option<usize> {
    sam_domain::legacy_names::imported_number(id, "XER-").and_then(|n| n.parse().ok())
}

/// Each record's number, in order: its file number, else the next one above every file number (from `first`).
pub(super) fn numbers<'a>(ids: impl Iterator<Item = &'a str> + Clone, first: usize) -> Vec<usize> {
    let mut next = ids.clone().filter_map(file_number).max().map_or(first, |m| m.max(first - 1) + 1);
    ids.map(|id| file_number(id).unwrap_or_else(|| { let n = next; next += 1; n })).collect()
}

/// The issues in the order the file writes them: Issue ID without letter case.
/// The PROJISSU ID of every written issue, keyed by issue ID, in the order `projissu` numbers them.
pub(super) fn issue_ids(ctx: &Ctx) -> Result<std::collections::BTreeMap<String, usize>, String> {
    let issues = ordered(ctx)?;
    let numbers = numbers(issues.iter().map(|i| i.id.as_str()), FIRST_ISSUE_ID);
    Ok(issues.into_iter().zip(numbers).map(|(issue, n)| (issue.id, n)).collect())
}

fn ordered(ctx: &Ctx) -> Result<Vec<ProjectIssue>, String> {
    if ctx.doc.project_issues.is_empty() {
        return Ok(Vec::new());
    }
    let mut issues = project_issues::edit_document(ctx.doc).map_err(|e| {
        format!("XER export cannot carry the project issues: {e}. Use SAM project (.sam.json) to keep them")
    })?;
    issues.sort_by_key(|i| i.id.to_ascii_lowercase());
    Ok(issues)
}

/// The number of issues the XER will carry, for the export report.
pub(super) fn count(ctx: &Ctx) -> usize {
    ctx.doc.project_issues.len()
}

pub(super) fn projissu(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let issues = ordered(ctx)?;
    if issues.is_empty() {
        return Ok(Vec::new());
    }
    let root = ctx
.ordered_wbs
.iter()
.find(|(_, w)| w.parent.is_none())
.map(|(_, w)| ctx.wbs_ids[w.id.as_str()])
.ok_or("XER export needs exactly one root WBS")?;
    let mut rows = Vec::with_capacity(issues.len());
    let issue_numbers = numbers(issues.iter().map(|i| i.id.as_str()), FIRST_ISSUE_ID);
    for (issue, number) in issues.iter().zip(issue_numbers) {
        if issue.title.chars().count() > MAX_NAME {
            return Err(format!(
                "Issue {}: source issue names hold at most {MAX_NAME} characters; shorten the title or keep the project as SAM JSON",
                issue.id
));
        }
        if issue.description.chars().any(char::is_control) {
            return Err(format!(
                "Issue {}: a description with tabs, line breaks or control characters cannot be written to XER; keep the project as SAM JSON",
                issue.id
));
        }
        if issue.activity_ids.len() > 1 {
            return Err(format!(
                "Issue {}: it links {} activities but a source issue names one; keep one link or keep the project as SAM JSON",
                issue.id,
                issue.activity_ids.len()
));
        }
        // An issue a threshold check generated names its threshold, parameter and the value that tripped it.
        let link = threshold_tables::issue_link(ctx, &issue.id)?;
        // An activity-linked issue sits on that activity's WBS; a WBS-level threshold's issue on its
        // element; a project issue on the root.
        let (wbs, task) = match issue.activity_ids.first() {
            Some(id) => {
                let activity = ctx
.tasks
.iter()
.find(|a| &a.id == id)
.ok_or_else(|| format!("Issue {}: its activity {id} is not in the project", issue.id))?;
                (ctx.wbs_ids[activity.wbs.as_str()], ctx.task_ids[id.as_str()].to_string())
            }
            None => match link.as_ref().and_then(|l| l.wbs.as_deref()) {
                Some(element) => (
                    *ctx.wbs_ids.get(element).ok_or_else(|| format!("Issue {}: its WBS {element} is not in the project", issue.id))?,
                    String::new(),
),
                None => (root, String::new()),
            },
        };
        let rsrc = match &issue.owner_resource_id {
            Some(owner) => ctx
.resources
.resources
.iter()
.find(|r| r.iter().any(|(k, v)| *k == "rsrc_short_name" && v == owner))
.and_then(|r| r.iter().find(|(k, _)| *k == "rsrc_id").map(|(_, v)| v.clone()))
.ok_or_else(|| format!("Issue {}: its owner {owner} is not an exported resource", issue.id))?,
            None => String::new(),
        };
        let (thresh, parm, value, lower, upper) = match &link {
            Some(l) => (l.thresh_id.to_string(), l.parm_id.to_string(), l.value.clone(), l.lower.clone(), l.upper.clone()),
            // A planner's own Lower / Upper Threshold and Actual Value boxes (the standard PROJISSU lo_parm_value / hi_parm_value / issue_value).
            None => (String::new(), String::new(), issue.tracking.actual_value.clone().unwrap_or_default(), issue.tracking.lower_value.clone().unwrap_or_default(), issue.tracking.upper_value.clone().unwrap_or_default()),
        };
        // Identified By and Date Identified (CONTROLS-009/010); the date is written at midnight like other
        // date-only values. Unverified against an export of an issue carrying them (reference cases).
        let identified_by = issue.identified_by.clone().unwrap_or_default();
        let identified_on = issue.date_identified.as_deref().map(|d| format!("{d} 00:00")).unwrap_or_default();
        rows.push(row![
            "issue_id"=>number,"proj_id"=>1000,"obs_id"=>super::obs_table::of_or_project(ctx, &format!("issue:{}", issue.id)),
            "priority_type"=>priority_type(issue.priority),"status_code"=>status_code(issue.status),
            "issue_name"=>issue.title,"thresh_id"=>thresh,"track_view_id"=>"","wbs_id"=>wbs,
            "task_id"=>task,"rsrc_id"=>rsrc,"thresh_parm_id"=>parm,"base_proj_id"=>"",
            "issue_value"=>value,"lo_parm_value"=>lower,"hi_parm_value"=>upper,"add_by_name"=>identified_by,
            "resolv_date"=>"","add_date"=>identified_on,"issue_notes"=>issue.description
        ]);
    }
    Ok(rows)
}
