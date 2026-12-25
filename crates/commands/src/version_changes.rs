//! What changed between two saved versions of one project, for the history of a project that several people work on. The rows
//! are those of the Schedule Comparison (schedule_comparison.rs), without what only a calculation changed: new dates are counted
//! and the project finish is named, because one change can move a thousand dates. Parts of the project that the comparison has
//! no rows for are named, so a version never looks as if nothing happened in it.
use crate::{Result, schedule_comparison::{self as comparison, Request, Side, SideRef}};
use sam_domain::{privileges::{ResourceRoots, Visibility}, schedule::Activity, workspace::{CalculatedSchedule, ProjectState}};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Raised when the rows below change, so that what was worked out before is worked out again (apps/server/src/history.rs).
pub const FORMAT: i32 = 1;
/// The most rows kept of one version. `total` says how many there were.
pub const MOST_ROWS: usize = 500;

/// What people set themselves, as the comparison names it. A relationship is shown once, with the activity it leads to.
const ACTIVITY: [&str; 16] = ["Activity Name", "WBS", "Activity Type", "Activity Status", "Calendar", "Duration Type", "Percent Complete Type", "Physical % Complete",
    "Original Duration", "Remaining Duration", "Actual Start", "Actual Finish", "Expected Finish", "Constraints", "Predecessors", ASSIGNMENTS];
const PROJECT: [&str; 5] = ["Project Name", "Planned Start", "Data Date", "Must Finish By", "Critical Method"];
const EXPENSES: &str = "Expenses";
const ASSIGNMENTS: &str = "Resource Assignments";

/// What not everybody on a project may see.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum About { Costs, Resources }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    /// Empty for a change of the project itself.
    pub activity: String,
    pub name: String,
    /// "Added", "Deleted" or the field.
    pub what: String,
    pub before: String,
    pub after: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<About>,
}

/// A part of the project that changed and has no rows, in words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<About>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionChanges {
    pub rows: Vec<Row>,
    pub total: usize,
    /// This version was scheduled: it holds calculated dates that the version before it did not have.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scheduled: bool,
    /// Activities whose calculated dates are others than when the project was last scheduled.
    pub moved: usize,
    /// The project finish before and after, when it moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<(String, String)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Part>,
}

impl VersionChanges {
    /// As somebody sees it who may see `sees` of the project. Somebody who has only a part of the resources sees none of
    /// them here, because a row names every resource of an activity.
    pub fn seen_by(mut self, sees: &Visibility) -> Self {
        let shown = |about: &Option<About>| match about {
            None => true,
            Some(About::Costs) => sees.costs,
            Some(About::Resources) => sees.resources && sees.roots == ResourceRoots::All,
        };
        let before = self.rows.len();
        self.rows.retain(|row| shown(&row.about));
        self.total -= before - self.rows.len();
        self.parts.retain(|part| shown(&part.about));
        self
    }

    pub fn is_empty(&self) -> bool { self.rows.is_empty() && !self.scheduled && self.moved == 0 && self.finish.is_none() && self.parts.is_empty() }
}

/// The resources and codes of an imported file are read from it until the first change of them, which is no change by
/// itself, so both versions are compared as the screens show them.
fn viewed(mut state: ProjectState) -> ProjectState {
    if let std::borrow::Cow::Owned(shown) = crate::resource_copy::view_document(&state.document) { state.document = shown; }
    state
}

/// What an activity holds that the comparison does not list.
fn details(a: &Activity) -> [(&'static str, String); 6] {
    let or_empty = |date: &Option<String>| date.clone().unwrap_or_default();
    [("Leveling Priority", format!("{:?}", a.leveling_priority)), ("Suspend Date", or_empty(&a.suspend_date)), ("Resume Date", or_empty(&a.resume_date)),
     ("External Early Start", or_empty(&a.external_early_start)), ("External Late Finish", or_empty(&a.external_late_finish)),
     ("Auto Compute Actuals", if a.auto_compute_actuals { "Yes" } else { "No" }.into())]
}

/// Compared as it is saved, one part at a time, because a project can take as much memory as a small server has.
fn differ<T: Serialize + ?Sized>(a: &T, b: &T) -> bool { serde_json::to_vec(a).ok() != serde_json::to_vec(b).ok() }

/// What `after` changed. Both are versions of the same project. `earlier` is the calculation of the last version before
/// `after` that had one, when `before` has none: a change takes the dates away until the next Schedule.
pub fn between(before: ProjectState, after: ProjectState, earlier: Option<&CalculatedSchedule>) -> Result<VersionChanges> {
    let (old, new) = (viewed(before), viewed(after));
    let scheduled = new.calculation.is_some() && differ(&old.calculation, &new.calculation);
    let (moved, finish) = if scheduled { dates(old.calculation.as_ref().or(earlier), new.calculation.as_ref()) } else { (0, None) };
    let mut parts = parts(&old, &new);

    let (old_id, id) = (old.document.input.project.id.clone(), new.document.input.project.id.clone());
    // The two sides are the same project, which the comparison takes for a mistake; the names are not shown anywhere.
    let request = Request {
        project_fields: PROJECT.iter().map(ToString::to_string).collect(),
        activity_fields: ACTIVITY.iter().chain(&[EXPENSES]).map(ToString::to_string).collect(),
..Request::all(SideRef::Baseline { project_id: id.clone(), baseline_id: String::new() }, SideRef::Project { project_id: id.clone() })
    };
    let side = |state: ProjectState| Side { label: String::new(), document: state.document, calculation: None };
    let (old, new) = (side(old), side(new));
    let report = comparison::compare(&old, &new, &request)?;
    let row = |activity: &str, name: &str, what: &str, old: &str, new: &str| Row {
        activity: activity.into(), name: name.into(), what: what.into(), before: old.into(), after: new.into(),
        about: match what { EXPENSES => Some(About::Costs), ASSIGNMENTS => Some(About::Resources), _ => None },
    };
    let mut rows: Vec<Row> = report.project_changes.iter().map(|c| row("", "", &c.data_type, &c.original, &c.revised)).collect();
    if old_id != id { rows.insert(0, row("", "", "Project ID", &old_id, &id)); }
    for a in &report.activities {
        match a.kind {
            "added" => rows.push(row(&a.activity_id, &a.activity_name, "Added", "", "")),
            "deleted" => rows.push(row(&a.activity_id, &a.activity_name, "Deleted", "", "")),
            _ => {
                // Before an activity starts, its remaining duration is its original duration: one change, said once.
                let same = |field: &str| a.changes.iter().find(|c| c.data_type == field).map(|c| (&c.original, &c.revised));
                let once = same("Original Duration") == same("Remaining Duration");
                rows.extend(a.changes.iter().filter(|c| !(once && c.data_type == "Remaining Duration"))
.map(|c| row(&a.activity_id, &a.activity_name, &c.data_type, &c.original, &c.revised)));
            }
        }
    }
    let was: BTreeMap<&str, &Activity> = old.document.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    for a in &new.document.input.activities {
        let Some(earlier) = was.get(a.id.as_str()) else { continue };
        let name = new.document.activity_names.get(&a.id).map_or("", String::as_str);
        rows.extend(details(earlier).into_iter().zip(details(a)).filter(|(x, y)| x != y).map(|(x, y)| row(&a.id, name, x.0, &x.1, &y.1)));
    }
    rows.sort_by(|a, b| a.activity.cmp(&b.activity));
    // What the rows leave out of an assignment or an expense. A Schedule writes dates into the assignments by itself.
    let now: BTreeMap<&str, &Activity> = new.document.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    let assignments = !scheduled && now.iter().any(|(id, a)| was.get(id).is_some_and(|earlier| earlier.resources != a.resources));
    let stayed = |expense: &&serde_json::Value| expense["activity_id"].as_str().is_some_and(|id| was.contains_key(id) && now.contains_key(id));
    let expenses = !old.document.activity_expenses.iter().filter(stayed).eq(new.document.activity_expenses.iter().filter(stayed));
    for (what, name, about, changed) in [(ASSIGNMENTS, "Resource assignments", About::Resources, assignments), (EXPENSES, EXPENSES, About::Costs, expenses)] {
        if changed && !rows.iter().any(|row| row.what == what) { parts.push(Part { name: name.into(), about: Some(about) }); }
    }
    let total = rows.len();
    rows.truncate(MOST_ROWS);
    Ok(VersionChanges { rows, total, scheduled, moved, finish, parts })
}

/// The parts that differ and have no rows, each named once.
fn parts(old: &ProjectState, new: &ProjectState) -> Vec<Part> {
    use About::{Costs, Resources};
    let (a, b) = (&old.document, &new.document);
    let mut parts: Vec<Part> = Vec::new();
    let mut part = |name: &str, about: Option<About>, changed: bool| {
        if changed && !parts.iter().any(|one| one.name == name) { parts.push(Part { name: name.into(), about }); }
    };
    part("WBS", None, differ(&a.input.wbs, &b.input.wbs) || a.wbs_names != b.wbs_names || a.wbs_categories != b.wbs_categories || differ(&a.wbs_details, &b.wbs_details));
    part("Calendars", None, a.input.calendar != b.input.calendar || a.input.additional_calendars != b.input.additional_calendars);
    part("Schedule options", None, a.settings != b.settings);
    part("Project details", None, a.project_record != b.project_record || a.activity_numbering != b.activity_numbering);
    part("Links to other projects", None, differ(&a.interproject_relationships, &b.interproject_relationships));
    part("Activity codes", None, a.activity_code_directory != b.activity_code_directory || a.activity_code_assignments != b.activity_code_assignments);
    part("Project, WBS and resource codes", None, a.structure_codes != b.structure_codes);
    part("User defined fields", None, a.activity_udf_definitions != b.activity_udf_definitions || a.activity_udf_values != b.activity_udf_values || a.subject_udfs != b.subject_udfs);
    part("Notebook", None, a.activity_notes != b.activity_notes);
    part("Steps", None, a.activity_steps != b.activity_steps || a.activity_details != b.activity_details);
    part("Issues", None, a.project_issues != b.project_issues);
    part("Risks", None, a.project_risks != b.project_risks);
    part("Thresholds", None, a.thresholds != b.thresholds);
    part("Resources", Some(Resources), differ(&a.resource_directory, &b.resource_directory) || a.resource_details != b.resource_details);
    part("Leveling", None, differ(&old.accepted_leveling, &new.accepted_leveling) || differ(&old.leveling_options, &new.leveling_options));
    part("Baselines", None, old.baselines != new.baselines || old.baseline_assignments != new.baseline_assignments);
    part("Layouts", None, differ(&old.activity_layouts, &new.activity_layouts));
    part("Schedule check settings", None, differ(&old.check_schedule, &new.check_schedule));
    part("Reflections", None, old.reflections != new.reflections);
    part("Cost accounts", Some(Costs), a.cost_accounts != b.cost_accounts || a.resource_cost_accounts != b.resource_cost_accounts || a.expense_categories != b.expense_categories);
    part("Budget and funding", Some(Costs), a.finance != b.finance);
    part("Prices", Some(Costs), differ(&a.assignment_pricing, &b.assignment_pricing));
    part("Top-down estimates", Some(Costs), a.top_down != b.top_down);
    part("Earned value", Some(Costs), differ(&old.performance_inputs, &new.performance_inputs));
    part("Summaries", Some(Costs), old.summaries != new.summaries);
    parts
}

/// How many activities have other calculated dates, and the project finish when it moved.
fn dates(old: Option<&CalculatedSchedule>, new: Option<&CalculatedSchedule>) -> (usize, Option<(String, String)>) {
    let (Some(old), Some(new)) = (old, new) else { return (0, None) };
    let span = |values: &BTreeMap<String, String>| ["early_start_date", "early_finish", "early_start", "early_end_date"].map(|key| values.get(key).cloned());
    let was: BTreeMap<_, _> = old.activities.iter().map(|a| (a.key.activity.as_str(), span(&a.values))).collect();
    let moved = new.activities.iter().filter(|a| was.get(a.key.activity.as_str()).is_some_and(|w| *w != span(&a.values))).count();
    let finish = match (old.scheduled_finish(), new.scheduled_finish()) { (Some(o), Some(n)) if o != n => Some((o.to_owned(), n.to_owned())), _ => None };
    (moved, finish)
}
