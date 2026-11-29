//! Update Checks: what a planner reads before trusting an update. Open ends, mandatory constraints, out-of-sequence
//! progress, actual dates after the data date, SAM's recalculation against the file's own dates, and the measured
//! milestones being present. A check that finds something is a warning; the update stays in the analysis.
use super::measure::{CalcView, Measure};
use super::report::{CHECK_ACTIVITY_LIMIT, Check, CheckResult, MilestoneFinish};
use sam_domain::workspace::ProjectDocument;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Inputs<'a> {
    pub doc: &'a ProjectDocument,
    /// SAM's calculation of the update, when it was made.
    pub sam: Option<&'a CalcView>,
    /// The dates the source itself holds.
    pub own: Option<&'a CalcView>,
    /// Whether SAM recalculated this update (false: the file's own dates are used as they are).
    pub recalculating: bool,
    pub milestones: &'a [String],
    pub measure: &'a Measure,
    /// Why the calculation failed, when it did.
    pub problem: Option<&'a str>,
}

fn names(doc: &ProjectDocument, ids: &[String], limit: usize) -> String {
    let shown: Vec<String> = ids.iter().take(limit).map(|id| id.to_string()).collect();
    let more = ids.len().saturating_sub(limit);
    let _ = doc;
    if more > 0 { format!("{} and {more} more", shown.join(", ")) } else { shown.join(", ") }
}

fn row(check: &str, title: &str, result: CheckResult, what: String, ids: Vec<String>) -> Check {
    let count = ids.len();
    Check { check: check.into(), title: title.into(), result, what, count, activities: ids.into_iter().take(CHECK_ACTIVITY_LIMIT).collect() }
}

fn is_work(a: &sam_domain::schedule::Activity) -> bool {
    a.status != "completed" && !matches!(a.activity_type.as_str(), "level_of_effort" | "wbs_summary")
}

pub(super) fn run(i: &Inputs<'_>) -> Vec<Check> {
    let doc = i.doc;
    let mut out = vec![];
    // The calculation.
    out.push(match (i.problem, i.recalculating) {
        (Some(problem), _) => Check { check: "calculation".into(), title: "Calculated by SAM".into(), result: CheckResult::Error, what: format!("SAM could not calculate this update: {problem}. It is kept in the list; the windows it touches carry no numbers."), count: 1, activities: vec![] },
        (None, true) => Check { check: "calculation".into(), title: "Calculated by SAM".into(), result: CheckResult::Pass, what: "Calculated at its own data date with its own saved schedule options.".into(), count: 0, activities: vec![] },
        (None, false) => Check { check: "calculation".into(), title: "Calculated by SAM".into(), result: CheckResult::NotChecked, what: "Not recalculated: the file's own dates are used as they are.".into(), count: 0, activities: vec![] },
    });
    let preds: BTreeSet<&str> = doc.input.relationships.iter().map(|r| r.successor.as_str()).collect();
    let succs: BTreeSet<&str> = doc.input.relationships.iter().map(|r| r.predecessor.as_str()).collect();
    // Open ends: the project's own first and last activity are expected, so one is not a finding.
    let open_starts: Vec<String> = doc.input.activities.iter().filter(|a| is_work(a) && !preds.contains(a.id.as_str())).map(|a| a.id.clone()).collect();
    out.push(row(
        "open_starts",
        "Open starts",
        if open_starts.len() > 1 { CheckResult::Warning } else { CheckResult::Pass },
        if open_starts.len() > 1 { format!("{} unfinished activities have no predecessor ({}); a schedule has one start.", open_starts.len(), names(doc, &open_starts, 8)) } else { "At most one unfinished activity has no predecessor.".into() },
        open_starts,
));
    let open_finishes: Vec<String> = doc.input.activities.iter().filter(|a| is_work(a) && !succs.contains(a.id.as_str())).map(|a| a.id.clone()).collect();
    out.push(row(
        "open_finishes",
        "Open finishes",
        if open_finishes.len() > 1 { CheckResult::Warning } else { CheckResult::Pass },
        if open_finishes.len() > 1 { format!("{} unfinished activities have no successor ({}); a schedule has one finish.", open_finishes.len(), names(doc, &open_finishes, 8)) } else { "At most one unfinished activity has no successor.".into() },
        open_finishes,
));
    let mandatory: Vec<String> = doc
.input
.activities
.iter()
.filter(|a| a.constraints.iter().any(|c| c.get("kind").and_then(|k| k.as_str()).is_some_and(|k| k.contains("mandatory"))))
.map(|a| a.id.clone())
.collect();
    out.push(row(
        "mandatory_constraints",
        "Mandatory constraints",
        if mandatory.is_empty() { CheckResult::Pass } else { CheckResult::Warning },
        if mandatory.is_empty() { "No activity holds a Mandatory Start or Mandatory Finish.".into() } else { format!("{} activities hold a Mandatory Start or Finish, which overrides the logic ({}).", mandatory.len(), names(doc, &mandatory, 8)) },
        mandatory,
));
    // Out-of-sequence progress.
    let acts: BTreeMap<&str, &sam_domain::schedule::Activity> = doc.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    let mut out_of_sequence = BTreeSet::new();
    for r in &doc.input.relationships {
        let (Some(p), Some(s)) = (acts.get(r.predecessor.as_str()), acts.get(r.successor.as_str())) else { continue };
        let bad = match r.relationship_type.as_str() {
            "FS" => s.actual_start.is_some() && p.status != "completed",
            "SS" => s.actual_start.is_some() && p.actual_start.is_none(),
            "FF" => s.actual_finish.is_some() && p.status != "completed",
            "SF" => s.actual_finish.is_some() && p.actual_start.is_none(),
            _ => false,
        };
        if bad {
            out_of_sequence.insert(s.id.clone());
        }
    }
    let out_of_sequence: Vec<String> = out_of_sequence.into_iter().collect();
    out.push(row(
        "out_of_sequence",
        "Out-of-sequence progress",
        if out_of_sequence.is_empty() { CheckResult::Pass } else { CheckResult::Warning },
        if out_of_sequence.is_empty() { "No activity progressed ahead of its logic.".into() } else { format!("{} activities have progress their predecessors do not allow yet ({}).", out_of_sequence.len(), names(doc, &out_of_sequence, 8)) },
        out_of_sequence,
));
    let data_date = doc.input.project.data_date.as_str();
    let after: Vec<String> = doc
.input
.activities
.iter()
.filter(|a| [&a.actual_start, &a.actual_finish].iter().any(|d| d.as_deref().is_some_and(|d| d > data_date)))
.map(|a| a.id.clone())
.collect();
    out.push(row(
        "actuals_after_data_date",
        "Actual dates after the data date",
        if after.is_empty() { CheckResult::Pass } else { CheckResult::Warning },
        if after.is_empty() { "No actual date is after the data date.".into() } else { format!("{} activities hold an actual date after the data date {data_date} ({}).", after.len(), names(doc, &after, 8)) },
        after,
));
    // SAM against the file's own dates.
    out.push(match (i.sam, i.own) {
        (Some(sam), Some(own)) if i.recalculating => {
            let mut found: Vec<String> = vec![];
            let mut words = vec![];
            if sam.finish != own.finish {
                found.push("project finish".into());
                words.push(match (&sam.finish, &own.finish) {
                    (Some(a), Some(b)) => match i.measure.amount(b, a) {
                        Ok(d) => format!("the project finish is {a} in SAM and {b} in the file ({:+} {})", d.days, unit_word(i.measure)),
                        Err(_) => format!("the project finish is {a} in SAM and {b} in the file"),
                    },
                    (Some(a), None) => format!("SAM finishes {a}; the file states no finish"),
                    (None, Some(b)) => format!("the file finishes {b}; SAM calculated none"),
                    (None, None) => String::new(),
                });
            }
            for id in i.milestones {
                let (a, b) = (sam.acts.get(id).and_then(|c| c.finish.clone()), own.acts.get(id).and_then(|c| c.finish.clone()));
                if a != b {
                    found.push(id.clone());
                    words.push(format!("{id} is {} in SAM and {} in the file", a.as_deref().unwrap_or("absent"), b.as_deref().unwrap_or("absent")));
                }
            }
            if found.is_empty() {
                row("sam_against_file", "SAM against the file", CheckResult::Pass, "SAM's recalculated finish equals the file's own.".into(), vec![])
            } else {
                row("sam_against_file", "SAM against the file", CheckResult::Difference, format!("{}.", words.join("; ")), found)
            }
        }
        _ => row(
            "sam_against_file",
            "SAM against the file",
            CheckResult::NotChecked,
            if i.recalculating { "The source holds no dates of its own to compare with.".into() } else { "Not recalculated, so there is nothing to compare.".into() },
            vec![],
),
    });
    let missing: Vec<String> = i.milestones.iter().filter(|id| !acts.contains_key(id.as_str())).cloned().collect();
    if !i.milestones.is_empty() {
        out.push(row(
            "milestones_present",
            "Measured milestones present",
            if missing.is_empty() { CheckResult::Pass } else { CheckResult::Warning },
            if missing.is_empty() { "Every measured milestone is in this update.".into() } else { format!("{} is not in this update, so its movement is not measured across it.", missing.join(", ")) },
            missing,
));
    }
    out
}

fn unit_word(measure: &Measure) -> &'static str {
    match measure.unit {
        super::report::Unit::WorkingDays => "working days",
        super::report::Unit::CalendarDays => "calendar days",
    }
}

/// The measured milestones of one update: SAM's finish and the file's own.
pub(super) fn milestone_rows(doc: &ProjectDocument, sam: Option<&CalcView>, own: Option<&CalcView>, ids: &[String]) -> Vec<MilestoneFinish> {
    ids.iter()
.map(|id| MilestoneFinish {
            activity_id: id.clone(),
            name: doc.activity_names.get(id).cloned().unwrap_or_default(),
            sam_finish: sam.and_then(|v| v.acts.get(id)).and_then(|c| c.finish.clone()),
            file_finish: own.and_then(|v| v.acts.get(id)).and_then(|c| c.finish.clone()),
            present: doc.input.activities.iter().any(|a| &a.id == id),
        })
.collect()
}
