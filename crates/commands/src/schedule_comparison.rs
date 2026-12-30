//! Schedule Comparison (INTERFACE-023): The standard Visualizer report (earlier Claim Digger) comparing an
//! original and a revised schedule — two projects, two baselines, or a project and a baseline — on
//! the project and activity data types the user picks, grouped by activity or by data type, sent to
//! an HTML, CSV or ASCII text file (the database Visualizer help 92140 to 92144). Read-only: both sides are
//! read from saved state and nothing is written to either store.
use sam_lang::{told, tr, trs};
use crate::{Result, Session, current};
use sam_domain::{
    schedule::Activity,
    workspace::{CalculatedSchedule, ProjectDocument},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Project Information data types (Advanced tab).
pub const PROJECT_FIELDS: &[&str] = &[
    "Project Name",
    "Planned Start",
    "Data Date",
    "Must Finish By",
    "Finish",
    "Activities",
    "Relationships",
    "WBS",
    "Critical Method",
];
/// Activity Information data types (Advanced tab).
pub const ACTIVITY_FIELDS: &[&str] = &[
    "Activity Name",
    "WBS",
    "Activity Type",
    "Activity Status",
    "Calendar",
    "Duration Type",
    "Percent Complete Type",
    "Physical % Complete",
    "Original Duration",
    "Remaining Duration",
    "Start",
    "Finish",
    "Actual Start",
    "Actual Finish",
    "Early Start",
    "Early Finish",
    "Late Start",
    "Late Finish",
    "Total Float",
    "Free Float",
    "Expected Finish",
    "Constraints",
    "Predecessors",
    "Successors",
    "Resource Assignments",
    "Expenses",
];
/// Data types read from a Schedule result; a side without a current one cannot compare them.
const CALCULATED: &[&str] = &["Early Start", "Early Finish", "Late Start", "Late Finish", "Total Float", "Free Float", "Finish"];

/// What the report is written as (General tab, Send Report To).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Output {
    Html,
    Csv,
    /// ASCII text file with a File delimiter and a Text qualifier.
    Ascii { delimiter: Delimiter, qualifier: Qualifier },
    Json,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delimiter {
    Tab,
    Comma,
    Semicolon,
    Space,
    Pipe,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Qualifier {
    DoubleQuote,
    SingleQuote,
    None,
}
impl Qualifier {
    /// The name the export options list.
    pub fn label(self) -> &'static str {
        match self {
            Self::DoubleQuote => "Double quote ( \" )",
            Self::SingleQuote => "Single quote ( ' )",
            Self::None => "None",
        }
    }
}
impl Delimiter {
    /// The name the export options list.
    pub fn label(self) -> &'static str {
        match self {
            Self::Tab => "Tab",
            Self::Comma => "Comma ( , )",
            Self::Semicolon => "Semicolon ( ; )",
            Self::Space => "Space",
            Self::Pipe => "Pipe ( | )",
        }
    }
    fn ch(self) -> char {
        match self {
            Self::Tab => '\t',
            Self::Comma => ',',
            Self::Semicolon => ';',
            Self::Space => ' ',
            Self::Pipe => '|',
        }
    }
}

/// One side of the comparison as named in a request (Project tab).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SideRef {
    Project { project_id: String },
    Baseline { project_id: String, baseline_id: String },
    /// A submission recorded by the Submission Pack, by its name: the copy of the schedule file kept with it.
    Submission { project_id: String, name: String },
}
impl SideRef {
    pub fn project_id(&self) -> &str {
        match self {
            Self::Project { project_id } | Self::Baseline { project_id, .. } | Self::Submission { project_id, .. } => project_id,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub original: SideRef,
    pub revised: SideRef,
    /// "Group report by activity"; otherwise the report is grouped by data type.
    pub group_by_activity: bool,
    pub project_fields: Vec<String>,
    pub activity_fields: Vec<String>,
    pub output: Output,
}
impl Request {
    /// Every data type, grouped by activity, HTML.
    pub fn all(original: SideRef, revised: SideRef) -> Self {
        Self {
            original,
            revised,
            group_by_activity: true,
            project_fields: PROJECT_FIELDS.iter().map(|s| s.to_string()).collect(),
            activity_fields: ACTIVITY_FIELDS.iter().map(|s| s.to_string()).collect(),
            output: Output::Html,
        }
    }
    pub fn validate(&self) -> Result<()> {
        if self.original == self.revised {
            return Err("Choose a different original and revised schedule".into());
        }
        for f in &self.project_fields {
            if !PROJECT_FIELDS.contains(&f.as_str()) {
                return Err(format!("Unknown project data type {f:?}").into());
            }
        }
        for f in &self.activity_fields {
            if !ACTIVITY_FIELDS.contains(&f.as_str()) {
                return Err(format!("Unknown activity data type {f:?}").into());
            }
        }
        if self.project_fields.is_empty() && self.activity_fields.is_empty() {
            return Err("Select at least one data type to compare".into());
        }
        Ok(())
    }
}

/// A resolved side: its saved document and its Schedule result when that result is current for it.
pub struct Side {
    pub label: String,
    pub document: ProjectDocument,
    pub calculation: Option<CalculatedSchedule>,
}

/// As [`side`], a recorded submission read from the project's records.
pub fn side_with(session: &Session, which: &SideRef, records: Option<&crate::shared_records::RecordStore>) -> Result<Side> {
    let SideRef::Submission { project_id, name } = which else { return side(session, which) };
    let records = records.ok_or("The recorded submissions of this project cannot be read here.")?;
    let record = crate::submission_pack::record::list_in(records, project_id)?
.into_iter()
.find(|r| r.name == *name)
.ok_or_else(|| format!("The submission {name} is not recorded for project {project_id}."))?;
    let read = crate::submission_pack::submitted(&record, session, records)?;
    Ok(Side {
        label: format!("Submission {} of {project_id} (data date {})", record.name, record.data_date),
        document: crate::resource_copy::view_document(&read.0).into_owned(),
        calculation: read.1,
    })
}

/// Resolve a side from an opened project session (its project, or one of its baselines).
pub fn side(session: &Session, which: &SideRef) -> Result<Side> {
    let doc = session.document();
    if doc.input.project.id != which.project_id() {
        return Err(format!("Project {} is not the opened project {}", which.project_id(), doc.input.project.id).into());
    }
    match which {
        SideRef::Project { .. } => {
            let calc = session.state().calculation.as_ref().filter(|c| current(doc, c).unwrap_or(false)).cloned();
            // An imported project compares on the assignments its file holds (resource_copy::view_document).
            Ok(Side { label: format!("Project {} ({})", doc.input.project.id, doc.name), document: crate::resource_copy::view_document(doc).into_owned(), calculation: calc })
        }
        SideRef::Baseline { baseline_id, .. } => {
            let b = session.baseline(baseline_id)?;
            Ok(Side {
                label: format!("Baseline {} of {} (revision {})", b.name, doc.input.project.id, b.source_revision),
                document: crate::resource_copy::view_document(&b.document).into_owned(),
                calculation: b.calculation,
            })
        }
        SideRef::Submission { name, .. } => Err(format!("The submission {name} is read from the project's records.").into()),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    pub data_type: String,
    pub original: String,
    pub revised: String,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ActivityChange {
    pub activity_id: String,
    pub activity_name: String,
    /// "added" (only in the revised schedule), "deleted" (only in the original) or "changed".
    pub kind: &'static str,
    pub changes: Vec<Change>,
}
/// One row of the comparison chart: an activity's start and finish in each schedule.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Bar {
    pub activity_id: String,
    pub activity_name: String,
    pub kind: &'static str,
    pub original: Option<(String, String)>,
    pub revised: Option<(String, String)>,
}
/// A milestone's date in each schedule, and how far it moved in calendar days (later is positive).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MilestoneMove {
    pub activity_id: String,
    pub activity_name: String,
    /// Empty where that schedule has no such milestone, or no date for it.
    pub original: String,
    pub revised: String,
    pub moved_days: Option<i64>,
}
impl MilestoneMove {
    pub fn moved(&self) -> bool {
        self.original != self.revised
    }
    /// The movement in words: "12 days later", "1 day earlier", "Later the same day", "Not in the original schedule".
    pub fn words(&self) -> String {
        if self.original == self.revised {
            return "Did not move".into();
        }
        match self.moved_days {
            Some(days) => moved_words(days, self.revised > self.original),
            None if self.original.is_empty() => "No date in the original schedule".into(),
            None => "No date in the revised schedule".into(),
        }
    }
}
/// Calendar days between two dates in words; `later` tells a move within one day apart.
pub fn moved_words(days: i64, later: bool) -> String {
    let way = if later { "later" } else { "earlier" };
    match days.unsigned_abs() {
        0 if later => "Later the same day".into(),
        0 => "Earlier the same day".into(),
        1 => format!("1 day {way}"),
        n => format!("{n} days {way}"),
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Summary {
    pub added: usize,
    pub deleted: usize,
    pub changed: usize,
    pub unchanged: usize,
}
#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub kind: &'static str,
    pub original: String,
    pub revised: String,
    pub group_by_activity: bool,
    pub project_fields: Vec<String>,
    pub activity_fields: Vec<String>,
    pub project_changes: Vec<Change>,
    pub activities: Vec<ActivityChange>,
    pub summary: Summary,
    /// Data types that could not be compared, with the reason (named, never skipped silently).
    pub not_compared: Vec<String>,
    /// Start and finish of each listed activity in both schedules, for the chart.
    pub bars: Vec<Bar>,
    /// The project finish in each schedule, named as a milestone is.
    pub finish: MilestoneMove,
    /// Every start and finish milestone of either schedule, the ones that moved most first.
    pub milestones: Vec<MilestoneMove>,
}

fn results(calc: Option<&CalculatedSchedule>) -> BTreeMap<&str, &BTreeMap<String, String>> {
    calc.iter().flat_map(|c| c.activities.iter()).map(|a| (a.key.activity.as_str(), &a.values)).collect()
}

fn hours(v: &str) -> String {
    format!("{v} h")
}

/// "Start On or After 2027-01-04 08:00"; a constraint SAM keeps without reading it stays as it is stored.
fn constraint_words(a: &Activity) -> String {
    let words = |stored: &serde_json::Value| {
        let one = Activity { constraints: vec![stored.clone()], resources: Vec::new(), ..a.clone() };
        match sam_engine::primary_constraint(&one) {
            Ok(Some((kind, Some(date)))) => format!("{} {date}", kind.label()),
            Ok(Some((kind, None))) => kind.label().to_owned(),
            _ => stored.to_string(),
        }
    };
    a.constraints.iter().map(words).collect::<Vec<_>>().join("; ")
}

/// "E1 Permit, 2.5 units at 4.08 CAD, actual 1 CAD": what is not filled in is left out.
fn expense_words(e: &serde_json::Value) -> String {
    let money = |v: &serde_json::Value| match (&v["amount"], &v["currency"]) {
        (serde_json::Value::Null, _) => text_of(v),
        (amount, currency) => format!("{} {}", text_of(amount), text_of(currency)),
    };
    let mut words = format!("{} {}", text_of(&e["id"]), text_of(&e["name"]));
    let units = text_of(&e["planned_units"]);
    let parts = [
        (", ", units.clone(), " units"), (if units.is_empty() { ", " } else { " at " }, money(&e["price_per_unit"]), if units.is_empty() { " a unit" } else { "" }),
        (", actual ", money(&e["actual_cost"]), ""), (", remaining ", money(&e["remaining_cost"]), ""),
    ];
    for (lead, text, tail) in parts.iter().filter(|(_, text, _)| !text.is_empty()) { words.extend([lead, text.as_str(), tail]); }
    words
}

fn text_of(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

struct Indexed<'a> {
    doc: &'a ProjectDocument,
    acts: BTreeMap<&'a str, &'a Activity>,
    values: BTreeMap<&'a str, &'a BTreeMap<String, String>>,
    preds: BTreeMap<&'a str, Vec<String>>,
    succs: BTreeMap<&'a str, Vec<String>>,
    expenses: BTreeMap<String, Vec<String>>,
}
impl<'a> Indexed<'a> {
    fn new(side: &'a Side) -> Self {
        let doc = &side.document;
        let mut preds: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        let mut succs: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for r in &doc.input.relationships {
            let lag = format!("{:+}", r.lag_hours);
            preds.entry(r.successor.as_str()).or_default().push(format!("{} {} {lag}", r.predecessor, r.relationship_type));
            succs.entry(r.predecessor.as_str()).or_default().push(format!("{} {} {lag}", r.successor, r.relationship_type));
        }
        for v in preds.values_mut().chain(succs.values_mut()) {
            v.sort();
        }
        let mut expenses: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for e in &doc.activity_expenses {
            let id = text_of(&e["activity_id"]);
            expenses.entry(id).or_default().push(expense_words(e));
        }
        for v in expenses.values_mut() {
            v.sort();
        }
        Self {
            doc,
            acts: doc.input.activities.iter().map(|a| (a.id.as_str(), a)).collect(),
            values: results(side.calculation.as_ref()),
            preds,
            succs,
            expenses,
        }
    }
    fn calc(&self, id: &str, key: &str) -> String {
        self.values.get(id).and_then(|v| v.get(key)).cloned().unwrap_or_default()
    }
    fn activity(&self, a: &Activity, field: &str) -> String {
        let id = a.id.as_str();
        match field {
            "Activity Name" => self.doc.activity_names.get(id).cloned().unwrap_or_default(),
            "WBS" => a.wbs.clone(),
            "Activity Type" => crate::window_analysis::revisions::code_words(&a.activity_type),
            "Activity Status" => crate::window_analysis::revisions::code_words(&a.status),
            "Calendar" => a.calendar.clone(),
            "Duration Type" => crate::window_analysis::revisions::code_words(&a.duration_type),
            "Percent Complete Type" => crate::window_analysis::revisions::code_words(&a.percent_complete_type),
            "Physical % Complete" => a.physical_percent_complete.clone().unwrap_or_default(),
            "Original Duration" => hours(&a.duration_hours.to_string()),
            "Remaining Duration" => match &a.remaining_duration_hours {
                Some(v) => hours(&v.to_string()),
                None if a.status == "completed" => String::new(),
                None => hours(&a.duration_hours.to_string()),
            },
            "Start" => a.actual_start.clone().unwrap_or_else(|| self.calc(id, "early_start_date")),
            "Finish" => a.actual_finish.clone().unwrap_or_else(|| self.calc(id, "early_end_date")),
            "Actual Start" => a.actual_start.clone().unwrap_or_default(),
            "Actual Finish" => a.actual_finish.clone().unwrap_or_default(),
            "Early Start" => self.calc(id, "early_start_date"),
            "Early Finish" => self.calc(id, "early_end_date"),
            "Late Start" => self.calc(id, "late_start_date"),
            "Late Finish" => self.calc(id, "late_end_date"),
            "Total Float" if a.status == "completed" => String::new(),
            "Total Float" => {
                let v = self.calc(id, "total_float_hr_cnt");
                if v.is_empty() { v } else { hours(&v) }
            }
            "Free Float" => {
                let v = self.calc(id, "free_float_hr_cnt");
                if v.is_empty() { v } else { hours(&v) }
            }
            "Expected Finish" => a.expected_finish.clone().unwrap_or_default(),
            "Constraints" => constraint_words(a),
            "Predecessors" => self.preds.get(id).map(|v| v.join("; ")).unwrap_or_default(),
            "Successors" => self.succs.get(id).map(|v| v.join("; ")).unwrap_or_default(),
            "Resource Assignments" => {
                let mut v: Vec<String> = a
.resources
.iter()
.map(|r| {
                        format!(
                            "{} planned {} remaining {} actual {}",
                            text_of(&r["resource_id"]),
                            text_of(&r["planned_units_hours"]),
                            text_of(&r["remaining_units_hours"]),
                            text_of(&r["actual_units_hours"])
)
                    })
.collect();
                v.sort();
                v.join("; ")
            }
            "Expenses" => self.expenses.get(id).map(|v| v.join("; ")).unwrap_or_default(),
            _ => String::new(),
        }
    }
    fn project(&self, field: &str) -> String {
        let p = &self.doc.input.project;
        match field {
            "Project Name" => self.doc.name.clone(),
            "Planned Start" => p.planned_start.clone(),
            "Data Date" => p.data_date.clone(),
            "Must Finish By" => p.must_finish_by.clone().unwrap_or_default(),
            "Finish" => self
.doc
.input
.activities
.iter()
.map(|a| self.activity(a, "Finish"))
.filter(|s| !s.is_empty())
.max()
.unwrap_or_default(),
            "Activities" => self.doc.input.activities.len().to_string(),
            "Relationships" => self.doc.input.relationships.len().to_string(),
            "WBS" => self.doc.input.wbs.len().to_string(),
            "Critical Method" => crate::window_analysis::revisions::code_words(&self.doc.settings.critical_method),
            _ => String::new(),
        }
    }
}

/// Compare two resolved sides. Activities match only by exact Activity ID.
pub fn compare(original: &Side, revised: &Side, request: &Request) -> Result<Report> {
    request.validate()?;
    let a = Indexed::new(original);
    let b = Indexed::new(revised);
    let mut not_compared = Vec::new();
    let usable = |f: &str| -> bool { !CALCULATED.contains(&f) || (original.calculation.is_some() && revised.calculation.is_some()) };
    for f in request.activity_fields.iter().chain(&request.project_fields) {
        if !usable(f) && !not_compared.iter().any(|s: &String| s.starts_with(&format!("{f}:"))) {
            let who = match (original.calculation.is_some(), revised.calculation.is_some()) {
                (false, false) => "neither schedule has",
                (false, true) => "the original schedule has no",
                _ => "the revised schedule has no",
            };
            not_compared.push(format!("{f}: {who} current Schedule result"));
        }
    }
    let project_changes = request
.project_fields
.iter()
.filter(|f| usable(f))
.filter_map(|f| {
            let (x, y) = (a.project(f), b.project(f));
            (x != y).then(|| Change { data_type: f.clone(), original: x, revised: y })
        })
.collect();
    let ids: BTreeSet<&str> = a.acts.keys().chain(b.acts.keys()).copied().collect();
    let mut activities = Vec::new();
    let mut summary = Summary::default();
    for id in ids {
        match (a.acts.get(id), b.acts.get(id)) {
            (Some(x), Some(y)) => {
                let changes: Vec<Change> = request
.activity_fields
.iter()
.filter(|f| usable(f))
.filter_map(|f| {
                        let (o, r) = (a.activity(x, f), b.activity(y, f));
                        (o != r).then(|| Change { data_type: f.clone(), original: o, revised: r })
                    })
.collect();
                if changes.is_empty() {
                    summary.unchanged += 1;
                } else {
                    summary.changed += 1;
                    activities.push(ActivityChange {
                        activity_id: id.into(),
                        activity_name: b.activity(y, "Activity Name"),
                        kind: "changed",
                        changes,
                    });
                }
            }
            (Some(x), None) => {
                summary.deleted += 1;
                activities.push(ActivityChange { activity_id: id.into(), activity_name: a.activity(x, "Activity Name"), kind: "deleted", changes: vec![] });
            }
            (None, Some(y)) => {
                summary.added += 1;
                activities.push(ActivityChange { activity_id: id.into(), activity_name: b.activity(y, "Activity Name"), kind: "added", changes: vec![] });
            }
            (None, None) => {}
        }
    }
    let span = |x: &Indexed<'_>, id: &str| -> Option<(String, String)> {
        let a = x.acts.get(id)?;
        let (s, f) = (x.activity(a, "Start"), x.activity(a, "Finish"));
        (!s.is_empty() && !f.is_empty()).then_some((s, f))
    };
    let bars = activities
.iter()
.map(|c| Bar {
            activity_id: c.activity_id.clone(),
            activity_name: c.activity_name.clone(),
            kind: c.kind,
            original: span(&a, &c.activity_id),
            revised: span(&b, &c.activity_id),
        })
.collect();
    let moved_days = |o: &str, r: &str| Some((day_of(r)? - day_of(o)?).num_days());
    let dated = |x: &Indexed<'_>, id: &str| -> Option<String> {
        let a = x.acts.get(id)?;
        match a.activity_type.as_str() {
            "start_milestone" => Some(x.activity(a, "Start")),
            "finish_milestone" => Some(x.activity(a, "Finish")),
            _ => None,
        }
    };
    let mut milestones: Vec<MilestoneMove> = a.acts.keys().chain(b.acts.keys()).copied().collect::<BTreeSet<&str>>().into_iter()
.filter_map(|id| {
            let (o, r) = (dated(&a, id), dated(&b, id));
            if o.is_none() && r.is_none() {
                return None;
            }
            let (o, r) = (o.unwrap_or_default(), r.unwrap_or_default());
            let named = b.acts.get(id).map(|y| b.activity(y, "Activity Name")).or_else(|| a.acts.get(id).map(|x| a.activity(x, "Activity Name")));
            Some(MilestoneMove { activity_id: id.into(), activity_name: named.unwrap_or_default(), moved_days: moved_days(&o, &r), original: o, revised: r })
        })
.collect();
    // Moved most first, then those with a date on one side only, then the ones that stayed; the Activity ID settles equal ones.
    milestones.sort_by_key(|m| (!m.moved(), m.moved_days.is_none(), std::cmp::Reverse(m.moved_days.map_or(0, i64::abs))));
    let (o, r) = if usable("Finish") { (a.project("Finish"), b.project("Finish")) } else { Default::default() };
    let finish = MilestoneMove { activity_id: String::new(), activity_name: "Project finish".into(), moved_days: moved_days(&o, &r), original: o, revised: r };
    Ok(Report {
        kind: "sam_schedule_comparison_v1",
        bars,
        finish,
        milestones,
        original: original.label.clone(),
        revised: revised.label.clone(),
        group_by_activity: request.group_by_activity,
        project_fields: request.project_fields.clone(),
        activity_fields: request.activity_fields.clone(),
        project_changes,
        activities,
        summary,
        not_compared,
    })
}

/// The report's table rows in its grouping, with headings (the report file and the Results tab show the same rows).
pub fn table(report: &Report) -> (Vec<&'static str>, Vec<[String; 6]>) {
    let mut rows: Vec<[String; 6]> = Vec::new();
    for c in &report.project_changes {
        rows.push(["Project".into(), String::new(), String::new(), c.data_type.clone(), c.original.clone(), c.revised.clone()]);
    }
    let mut activity_rows: Vec<[String; 6]> = Vec::new();
    for a in &report.activities {
        if a.changes.is_empty() {
            let what = if a.kind == "added" { "Added" } else { "Deleted" };
            activity_rows.push([what.into(), a.activity_id.clone(), a.activity_name.clone(), String::new(), String::new(), String::new()]);
        }
        for c in &a.changes {
            activity_rows.push(["Changed".into(), a.activity_id.clone(), a.activity_name.clone(), c.data_type.clone(), c.original.clone(), c.revised.clone()]);
        }
    }
    if !report.group_by_activity {
        // Grouped by data type: data type order as selected, then activity; added and deleted last.
        let order: BTreeMap<&str, usize> = report.activity_fields.iter().enumerate().map(|(i, f)| (f.as_str(), i)).collect();
        activity_rows.sort_by(|x, y| {
            let k = |r: &[String; 6]| (r[3].is_empty(), order.get(r[3].as_str()).copied().unwrap_or(usize::MAX), r[0].clone(), r[1].clone());
            k(x).cmp(&k(y))
        });
        rows.extend(activity_rows);
        let rows = rows.into_iter().map(|[change, id, name, data_type, o, r]| [data_type, id, name, change, o, r]).collect();
        return (vec!["Data Type", "Activity ID", "Activity Name", "Change", "Original", "Revised"], rows);
    }
    rows.extend(activity_rows);
    (vec!["Change", "Activity ID", "Activity Name", "Data Type", "Original", "Revised"], rows)
}

/// A cell a spreadsheet could read as a formula is prefixed with an apostrophe.
fn neutral(v: &str) -> String {
    let lead = v.trim_start_matches([' ']);
    if lead.starts_with(['=', '+', '-', '@', '\t', '\r', '\n']) {
        format!("'{v}")
    } else {
        v.to_owned()
    }
}

fn delimited(report: &Report, delimiter: char, qualifier: Option<char>) -> String {
    let (head, rows) = table(report);
    let cell = |v: &str| -> String {
        let v = neutral(v);
        match qualifier {
            Some(q) => {
                let doubled: String = v.chars().flat_map(|c| if c == q { vec![q, q] } else { vec![c] }).collect();
                format!("{q}{doubled}{q}")
            }
            None => v.replace([delimiter, '\r', '\n'], " "),
        }
    };
    let mut out = String::new();
    let line = |out: &mut String, cells: Vec<String>| {
        out.push_str(&cells.join(&delimiter.to_string()));
        out.push_str("\r\n");
    };
    line(&mut out, vec![cell("Schedule Comparison"), cell(&format!("Original: {}", report.original)), cell(&format!("Revised: {}", report.revised))]);
    line(
        &mut out,
        vec![cell(&format!(
            "Added {}  Deleted {}  Changed {}  Unchanged {}",
            report.summary.added, report.summary.deleted, report.summary.changed, report.summary.unchanged
))],
);
    for n in &report.not_compared {
        line(&mut out, vec![cell(&format!("Not compared: {n}"))]);
    }
    line(&mut out, head.iter().map(|h| cell(h)).collect());
    for r in rows {
        line(&mut out, r.iter().map(|c| cell(c)).collect());
    }
    out
}

fn html(report: &Report) -> String {
    let e = crate::website::escape;
    let (head, rows) = table(report);
    let title = e(tr("Schedule Comparison"));
    let mut out = format!("<!doctype html><html {}><head><meta charset=\"utf-8\"><title>{title}</title>", sam_lang::html_language());
    out.push_str("<style>body{font-family:Arial,sans-serif;font-size:13px}table{border-collapse:collapse}td,th{border:1px solid #999;padding:3px 6px;vertical-align:top}th{background:#dde6ee}h2{margin-top:18px}.finish{font-size:16px;font-weight:bold}thead{display:table-header-group}tr{break-inside:avoid}svg{direction:ltr;max-width:100%;height:auto}@page{size:landscape;margin:12mm}@media print{body{font-size:11px}h2{break-after:avoid}th{print-color-adjust:exact;-webkit-print-color-adjust:exact}svg{print-color-adjust:exact;-webkit-print-color-adjust:exact}}</style></head><body>");
    out.push_str(&format!("<h1>{title}</h1>"));
    out.push_str(&format!(
        "<p>{}<br>{}<br>{}</p>",
        e(&trs(format!("Original: {}", trs(report.original.clone())))),
        e(&trs(format!("Revised: {}", trs(report.revised.clone())))),
        e(tr(if report.group_by_activity { "Grouped by activity" } else { "Grouped by data type" }))
));
    out.push_str(&format!("<p>{}</p>", e(&trs(format!("Added {} \u{B7} Deleted {} \u{B7} Changed {} \u{B7} Unchanged {}", report.summary.added, report.summary.deleted, report.summary.changed, report.summary.unchanged)))));
    if !report.not_compared.is_empty() {
        out.push_str(&format!("<p>{}</p><ul>", e(tr("Not compared:"))));
        for n in &report.not_compared {
            out.push_str(&format!("<li>{}</li>", e(&told(n))));
        }
        out.push_str("</ul>");
    }
    // What a reader looks for first: the project finish, the milestones and the chart; every change follows.
    out.push_str(&finish_and_milestones(report));
    out.push_str(&chart_svg(report));
    out.push_str(&format!("<h2>{}</h2><table><thead><tr>", e(tr("Every change"))));
    for h in head {
        out.push_str(&format!("<th>{}</th>", e(tr(h))));
    }
    out.push_str("</tr></thead>");
    for r in rows {
        out.push_str("<tr>");
        // The change and the data type are SAM's words; so are the values of the types that are a choice of SAM's list.
        let said = [&r[0], &r[3]].iter().any(|t| ["Activity Status", "Activity Type", "Percent Complete Type", "Duration Type", "Constraints"].contains(&t.as_str()));
        for (n, c) in r.iter().enumerate() {
            let c = if n == 0 || n == 3 || said && n > 3 { sam_lang::with_date(c) } else { sam_lang::stored(c) };
            out.push_str(&format!("<td>{}</td>", e(&c)));
        }
        out.push_str("</tr>");
    }
    out.push_str("</table>");
    out.push_str("</body></html>\n");
    sam_lang::signed_html(out)
}

/// The project finish in one sentence and the milestones that moved, for the HTML report.
fn finish_and_milestones(report: &Report) -> String {
    let e = crate::website::escape;
    let mut out = String::new();
    let f = &report.finish;
    if !f.original.is_empty() && !f.revised.is_empty() {
        out.push_str(&format!("<p class=\"finish\">{} {}.</p>", e(&trs(format!("Project finish: {} to {}.", f.original, f.revised))), e(&trs(f.words()))));
    }
    if report.milestones.is_empty() {
        return out;
    }
    let moved = report.milestones.iter().filter(|m| m.moved()).count();
    out.push_str(&format!("<h2>{}</h2><p>{}</p>", e(tr("Milestones")), e(&trs(format!("{moved} of {} moved.", report.milestones.len())))));
    if moved > 0 {
        out.push_str("<table><thead><tr>");
        for h in ["Activity ID", "Milestone", "Original", "Revised", "Movement"] {
            out.push_str(&format!("<th>{}</th>", e(tr(h))));
        }
        out.push_str("</tr></thead>");
        for m in report.milestones.iter().filter(|m| m.moved()) {
            out.push_str(&format!("<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                e(&m.activity_id), e(&m.activity_name), e(&sam_lang::stored(&m.original)), e(&sam_lang::stored(&m.revised)), e(&trs(m.words()))));
        }
        out.push_str("</table>");
    }
    out
}

fn day_of(stored: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(stored.get(..10)?, "%Y-%m-%d").ok()
}

/// The dates to mark on a time axis from `first` to `last`, with their labels: days, weeks, months, quarters or years, whichever
/// gives at most `most` marks, so a long schedule's labels never run into each other.
pub fn axis_marks(first: chrono::NaiveDate, last: chrono::NaiveDate, most: usize) -> Vec<(chrono::NaiveDate, String)> {
    use chrono::Datelike;
    // Months and years begin where they do in the calendar the reader has chosen.
    let shown = sam_domain::persian::Shown { persian: sam_lang::persian_days() };
    let name = |day: chrono::NaiveDate, pattern: &str| shown.format(day.and_time(chrono::NaiveTime::MIN), pattern);
    let most = most.max(2) as i64;
    let days = (last - first).num_days().max(1);
    let mut marks = Vec::new();
    if let Some(step) = [1, 2, 7, 14].into_iter().find(|step| days / step < most) {
        // Weeks are marked on Mondays.
        let mut day = if step >= 7 { first + chrono::Days::new(u64::from((7 - first.weekday().num_days_from_monday()) % 7)) } else { first };
        while day <= last {
            marks.push((day, name(day, "%-d %b %Y")));
            day = day + chrono::Days::new(step as u64);
        }
        return marks;
    }
    let months = days / 28 + 1;
    let step = [1, 3, 6, 12, 24, 60, 120, 240].into_iter().find(|step| months / step < most).unwrap_or(600) as u32;
    // The first whole step at or after the start, counted from January.
    let (year, month, day) = shown.parts(first);
    let index = year * 12 + month as i32 - 1 + i32::from(day > 1);
    let mut index = index.div_euclid(step as i32) * step as i32 + if index.rem_euclid(step as i32) > 0 { step as i32 } else { 0 };
    while let Some(day) = shown.day(index.div_euclid(12), index.rem_euclid(12) as u32 + 1, 1).filter(|d| *d <= last) {
        marks.push((day, name(day, if step >= 12 { "%Y" } else { "%b %Y" })));
        index += step as i32;
    }
    marks
}

/// Minutes since 2000-01-01 of a `YYYY-MM-DD HH:MM` date.
fn minutes_of(t: &str) -> Option<i64> {
    let d = chrono::NaiveDateTime::parse_from_str(t.get(..16)?, "%Y-%m-%d %H:%M").ok()?;
    let base = chrono::NaiveDate::from_ymd_opt(2000, 1, 1)?.and_hms_opt(0, 0, 0)?;
    Some((d - base).num_minutes())
}

/// The comparison chart as SVG: per listed activity, the original bar in grey above the revised
/// bar in blue on one time axis, as the standard Visualizer draws a schedule comparison.
pub fn chart_svg(report: &Report) -> String {
    let e = crate::website::escape;
    let spans: Vec<(i64, i64)> = report.bars.iter().flat_map(|b| [b.original.as_ref(), b.revised.as_ref()]).flatten()
.filter_map(|(s, f)| Some((minutes_of(s)?, minutes_of(f)?))).collect();
    let (Some(lo), Some(hi)) = (spans.iter().map(|s| s.0).min(), spans.iter().map(|s| s.1).max()) else { return String::new() };
    let width = 640.0;
    let label = 200.0;
    let scale = |m: i64| label + (m - lo) as f64 / ((hi - lo).max(1) as f64) * width;
    let rows = report.bars.len().min(500);
    let (wide, high) = (label + width + 40.0, rows as f64 * 26.0 + 48.0);
    let mut out = format!("<h2>{}</h2>", e(tr("Comparison chart")));
    if rows < report.bars.len() {
        out.push_str(&format!("<p>{}</p>", e(&trs(format!("The first {rows} of {} listed activities.", report.bars.len())))));
    }
    out.push_str(&format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{wide}\" height=\"{high}\" viewBox=\"0 0 {wide} {high}\" font-family=\"Arial\" font-size=\"11\">"));
    // The dates along the top, each with its line down the chart.
    let base = chrono::NaiveDate::from_ymd_opt(2000, 1, 1).unwrap_or_default();
    let date = |minutes: i64| base + chrono::Duration::minutes(minutes);
    for (day, name) in axis_marks(date(lo), date(hi), 8) {
        let name = sam_lang::dated(name);
        let at = scale((day - base).num_minutes().max(lo));
        out.push_str(&format!("<line x1=\"{at:.1}\" y1=\"34\" x2=\"{at:.1}\" y2=\"{high}\" stroke=\"#d5dbe1\"/><text x=\"{at:.1}\" y=\"30\" text-anchor=\"middle\" fill=\"#555\">{name}</text>"));
    }
    out.push_str(&format!("<rect x=\"0\" y=\"0\" width=\"12\" height=\"8\" fill=\"#9a9a9a\"/><text x=\"16\" y=\"8\">{}</text><rect x=\"100\" y=\"0\" width=\"12\" height=\"8\" fill=\"#1e6382\"/><text x=\"116\" y=\"8\">{}</text>", e(tr("Original")), e(tr("Revised"))));
    for (i, b) in report.bars.iter().take(rows).enumerate() {
        let y = 42.0 + i as f64 * 26.0;
        out.push_str(&format!("<text x=\"0\" y=\"{}\">{} {}</text>", y + 12.0, e(&b.activity_id), e(&b.activity_name.chars().take(24).collect::<String>())));
        for (k, (span, colour)) in [(b.original.as_ref(), "#9a9a9a"), (b.revised.as_ref(), "#1e6382")].into_iter().enumerate() {
            if let Some((s, f)) = span.and_then(|(s, f)| Some((minutes_of(s)?, minutes_of(f)?))) {
                let (x1, x2) = (scale(s), scale(f).max(scale(s) + 2.0));
                out.push_str(&format!("<rect x=\"{x1:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"9\" fill=\"{colour}\"/>", y + k as f64 * 11.0, x2 - x1));
            }
        }
    }
    out.push_str("</svg>");
    out
}

/// The report in the requested output type.
pub fn render(report: &Report, output: &Output) -> Result<Vec<u8>> {
    Ok(match output {
        Output::Html => html(report).into_bytes(),
        Output::Csv => delimited(report, ',', Some('"')).into_bytes(),
        Output::Ascii { delimiter, qualifier } => delimited(
            report,
            delimiter.ch(),
            match qualifier {
                Qualifier::DoubleQuote => Some('"'),
                Qualifier::SingleQuote => Some('\''),
                Qualifier::None => None,
            },
)
.into_bytes(),
        Output::Json => serde_json::to_vec_pretty(report).map_err(|e| e.to_string())?,
    })
}

/// Resolve both sides from their sessions (the same session twice when one project and its
/// baseline are compared), compare and render.
pub fn run(original: &Session, revised: &Session, request: &Request) -> Result<(Report, Vec<u8>)> {
    let report = report(original, revised, request, None)?;
    let bytes = render(&report, &request.output)?;
    Ok((report, bytes))
}

/// The comparison itself, without writing it out. `records` holds the recorded submissions, when a side is one.
pub fn report(original: &Session, revised: &Session, request: &Request, records: Option<&crate::shared_records::RecordStore>) -> Result<Report> {
    request.validate()?;
    let o = side_with(original, &request.original, records)?;
    let r = side_with(revised, &request.revised, records)?;
    compare(&o, &r, request)
}

/// The data types in the groups a planner thinks of, for a window that offers a few choices: (group, project data types, activity data
/// types). The rest (names, WBS, activity types) are in none of them and stay compared.
pub const GROUPS: &[(&str, &[&str], &[&str])] = &[
    ("Dates, float and the finish", &["Planned Start", "Data Date", "Must Finish By", "Finish"], &["Start", "Finish", "Early Start", "Early Finish", "Late Start", "Late Finish", "Total Float", "Free Float", "Expected Finish"]),
    ("Logic: relationships, types and lags", &["Relationships"], &["Predecessors", "Successors"]),
    ("Durations and calendars", &[], &["Original Duration", "Duration Type", "Calendar"]),
    ("Progress: actual dates, remaining, % complete", &[], &["Activity Status", "Percent Complete Type", "Physical % Complete", "Remaining Duration", "Actual Start", "Actual Finish"]),
    ("Constraints", &[], &["Constraints"]),
    ("Resources and costs", &[], &["Resource Assignments", "Expenses"]),
];
