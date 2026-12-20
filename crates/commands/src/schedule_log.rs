//! Scheduling log (SCHEDULE-019): the Scheduling/Leveling Report the standard behaviour writes when Log to file is on, built
//! from a scheduled SAM project; and the same report the standard behaviour writes after Level Resources (`leveling_report`).
//!
//! the projects (ID and name), the General and Advanced settings, Statistics, Errors, Warnings, Results and
//! Exceptions, each line a label padded with dots to column 66 (a tab counts one column) and its value, and
//! per-activity lines `Project:<tab>ID<tab>Activity:<tab>ID<tab>Name` in Activity ID order (sorts them ignoring
//! case). Written as UTF-8 with a byte-order mark and CRLF line ends as expected.
//!
//! The warning and exception rules were checked against every log on disk with the export beside it (outputs
//! on other calendars and the constrained activities match all 1,037; atypical milestone relationships match all 4,405
//! milestones; out-of-sequence activities 1,025 of 1,037 (the rest are Level of Effort activities marks from their
//! links); unsatisfied constraints all 1,047. Unsatisfied relationships follow no rule found yet in the standard logs, so that
//! count still says it is not evaluated.
use sam_domain::{schedule::Activity, schedule::ProjectSnapshot, workspace::ProjectDocument, ActivityResult};
use std::collections::{BTreeMap, BTreeSet};

/// The label the standard Schedule Log gives relationship loops in its Errors section (the database EPPM 26 help, "Errors Section
/// of the Schedule Project Log": "Activities that have invalid relationship loops", listed by project and activity).
pub const LOOP_LABEL: &str = "Activities that have invalid relationship loops";

/// The relationship loops of a project (`sam_domain::schedule::relationship_loops`).
pub fn relationship_loops(input: &ProjectSnapshot) -> Vec<Vec<String>> {
    sam_domain::schedule::relationship_loops(input)
}

/// Schedule's refusal for a project whose relationships loop: The standard behaviour stops and its Schedule Log lists the activities
/// under Errors; SAM changes no date and names them the same way.
pub fn loop_refusal(doc: &ProjectDocument) -> Option<String> {
    let loops = relationship_loops(&doc.input);
    if loops.is_empty() {
        return None;
    }
    let project = doc.input.project.id.as_str();
    let count: usize = loops.iter().map(Vec::len).sum();
    let listed: Vec<String> = loops.iter().map(|group| {
        group.iter().map(|id| format!("{project} {id}")).collect::<Vec<_>>().join(", ")
    }).collect();
    Some(format!(
        "Scheduling stopped: {LOOP_LABEL}: {count} in {} loop(s), no dates changed. Remove a relationship of each loop and Schedule again. Loops: {}",
        loops.len(),
        listed.join("; ")
))
}

const WIDTH: usize = 66;

fn line(out: &mut String, depth: usize, label: &str, value: &str) {
    let tabs = "\t".repeat(depth);
    // The standard dotted lines hold label + dots = 65 characters at every depth (measured on 60 of its 25.12 logs: the project line
    // under "Projects:" at two tabs is 65 as well); the tabs do not count.
    let used = label.chars().count();
    let dots = (WIDTH - 1).saturating_sub(used).max(1);
    out.push_str(&format!("{tabs}{label}{}{value}\n", ".".repeat(dots)));
}

fn yes(b: bool) -> &'static str {
    if b { "Yes" } else { "No" }
}

fn words(value: &str) -> String {
    match value {
        "retained_logic" => "Retained Logic",
        "progress_override" => "Progress Override",
        "actual_dates" => "Actual Dates",
        "early_start" => "Early Start",
        "actual_start" => "Actual Start",
        "finish_float" => "Finish Float",
        "start_float" => "Start Float",
        "smallest_of_start_and_finish" => "Smallest of Start Float and Finish Float",
        "each_project" => "Each project",
        "opened_projects" | "open_projects" => "Opened projects",
        "predecessor" => "Predecessor Activity Calendar",
        "successor" => "Successor Activity Calendar",
        "twenty_four_hour" => "24 Hour Calendar",
        "project_default" => "Project Default Calendar",
        "total_float" => "Total Float",
        "free_float" => "Free Float",
        other => return other.to_string(),
    }
.to_string()
}

/// "2025-01-01 08:00" or "2025-01-01" as the standard "01-Jan-25".
fn compat_date(text: &str) -> String {
    let d = &text[..text.len().min(10)];
    let parts: Vec<&str> = d.split('-').collect();
    if parts.len() != 3 || parts[0].len() != 4 {
        return text.to_string();
    }
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let month = parts[1].parse::<usize>().ok().and_then(|m| MONTHS.get(m.wrapping_sub(1))).copied();
    match month {
        Some(m) => format!("{}-{m}-{}", parts[2], &parts[0][2..]),
        None => text.to_string(),
    }
}

/// "P19.ER"), then exactly, without repeats.
fn compat_order(ids: &mut Vec<&str>) {
    ids.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b)));
    ids.dedup();
}

fn activity_lines(out: &mut String, project: &str, names: &BTreeMap<String, String>, ids: &[&str]) {
    for id in ids {
        let name = names.get(*id).map(String::as_str).unwrap_or("");
        out.push_str(&format!("\t\tProject:\t{project}\tActivity:\t{id}\t{name}\n"));
    }
}

fn counted(out: &mut String, label: &str, project: &str, names: &BTreeMap<String, String>, ids: &[&str]) {
    let mut ids = ids.to_vec();
    compat_order(&mut ids);
    line(out, 1, label, &ids.len().to_string());
    activity_lines(out, project, names, &ids);
    out.push('\n');
}

/// The program the standard header names: the file name of the running program in capitals, as the standard behaviour writes "PM.EXE".
pub fn program_name() -> String {
    std::env::current_exe()
.ok()
.and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_uppercase()))
.filter(|n| !n.is_empty())
.unwrap_or_else(|| "SAM.EXE".into())
}

/// Whether one end of a relationship is the activity's finish: (predecessor end, successor end) for FS, SS, FF, SF.
fn ends(kind: &str) -> Option<(bool, bool)> {
    match kind {
        "FS" => Some((true, false)),
        "SS" => Some((false, false)),
        "FF" => Some((true, true)),
        "SF" => Some((false, true)),
        _ => None,
    }
}

/// Milestones whose relationships tie the end a milestone does not have, the 25.12 release's rule (matches all 4,405
/// milestones in the standard logs): a start milestone that drives a Finish-to-Finish successor, or is driven at its finish
/// (FF, SF); a finish milestone that drives from its start (SS, SF), or is driven at its start by Start-to-Start. A
/// start milestone driving Finish-to-Start, and a finish milestone driven Start-to-Finish, are typical.
pub fn atypical_milestones(input: &ProjectSnapshot) -> Vec<&str> {
    let kind: BTreeMap<&str, &str> = input.activities.iter().map(|a| (a.id.as_str(), a.activity_type.as_str())).collect();
    let mut out = Vec::new();
    for r in &input.relationships {
        let t = r.relationship_type.as_str();
        match kind.get(r.predecessor.as_str()) {
            Some(&"start_milestone") if t == "FF" => out.push(r.predecessor.as_str()),
            Some(&"finish_milestone") if matches!(t, "SS" | "SF") => out.push(r.predecessor.as_str()),
            _ => {}
        }
        match kind.get(r.successor.as_str()) {
            Some(&"start_milestone") if matches!(t, "FF" | "SF") => out.push(r.successor.as_str()),
            Some(&"finish_milestone") if t == "SS" => out.push(r.successor.as_str()),
            _ => {}
        }
    }
    compat_order(&mut out);
    out
}

/// Out-of-sequence activities, the 25.12 release's rule (1,025 of 1,037 logs; the others are Level of Effort activities):
/// a successor whose driven end has an actual date while its predecessor's driving end has none, for every
/// relationship type (a Finish-to-Start successor started before its predecessor finished, a Start-to-Start successor
/// started before its predecessor started, and the finish forms likewise).
pub fn out_of_sequence(input: &ProjectSnapshot) -> Vec<&str> {
    let by_id: BTreeMap<&str, &Activity> = input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    let actual = |a: &Activity, finish: bool| if finish { a.actual_finish.is_some() } else { a.actual_start.is_some() };
    let mut out: Vec<&str> = input
.relationships
.iter()
.filter(|r| {
            let (Some(p), Some(q), Some((pf, qf))) = (by_id.get(r.predecessor.as_str()), by_id.get(r.successor.as_str()), ends(&r.relationship_type)) else {
                return false;
            };
            actual(q, qf) && !actual(p, pf)
        })
.map(|r| r.successor.as_str())
.collect();
    compat_order(&mut out);
    out
}

/// Minutes-precise "YYYY-MM-DD HH:MM" of a stored date, for comparing a constraint date with a scheduled one.
fn minute(text: &str) -> &str {
    &text[..text.len().min(16)]
}

/// Activities whose primary constraint the schedule does not meet, the 25.12 release's rule (matches all 1,047 logs with
/// their exports): completed activities and secondary constraints are not checked; the start is the actual start of a
/// started activity, else the early start; the finish is the early (remaining) finish. Start On and Mandatory Start
/// are unmet when the start differs from the date, Start On or Before when it is later, Start On or After when it is
/// earlier; the finish constraints likewise with the finish. As Late As Possible has no date and is never unmet.
pub fn unsatisfied_constraints<'a>(input: &'a ProjectSnapshot, results: &[ActivityResult]) -> Vec<&'a str> {
    use sam_engine::PrimaryKind as K;
    let values: BTreeMap<&str, &BTreeMap<String, String>> = results.iter().map(|r| (r.key.activity.as_str(), &r.values)).collect();
    let mut out = Vec::new();
    for a in &input.activities {
        if a.status == "completed" || a.actual_finish.is_some() {
            continue;
        }
        let Ok((Some((kind, Some(date))), _)) = sam_engine::constraint_pair(a) else { continue };
        let Some(v) = values.get(a.id.as_str()) else { continue };
        let start = a.actual_start.as_deref().or_else(|| v.get("early_start_date").map(String::as_str)).filter(|d| !d.is_empty());
        let finish = v.get("early_end_date").map(String::as_str).filter(|d| !d.is_empty());
        let date = minute(date);
        let unmet = match kind {
            K::StartOn | K::MandatoryStart => start.is_some_and(|s| minute(s) != date),
            K::StartOnOrBefore => start.is_some_and(|s| minute(s) > date),
            K::StartOnOrAfter => start.is_some_and(|s| minute(s) < date),
            K::FinishOn | K::MandatoryFinish => finish.is_some_and(|f| minute(f) != date),
            K::FinishOnOrBefore => finish.is_some_and(|f| minute(f) > date),
            K::FinishOnOrAfter => finish.is_some_and(|f| minute(f) < date),
            K::AsLateAsPossible => false,
        };
        if unmet {
            out.push(a.id.as_str());
        }
    }
    compat_order(&mut out);
    out
}

/// What Level Resources adds to the Scheduling/Leveling Report, in the 25.12 release's words (its Level logs): the leveling
/// options under General, and the leveling exceptions after the schedule's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LevelingLog {
    pub preserve_scheduled_dates: bool,
    pub within_total_float: bool,
    /// Preserve minimum float when leveling, in hours as the standard behaviour writes it ("0").
    pub minimum_float: String,
    /// Max percent to over-allocate resources ("0").
    pub over_allocate_percent: String,
    /// Leveling priorities in order: the field's name and whether it sorts descending.
    pub priorities: Vec<(String, bool)>,
    pub level_all: bool,
    /// Resources to be leveled when not all are: ID and name.
    pub resources: Vec<(String, String)>,
    pub delayed_by_predecessors: Vec<String>,
    pub delayed_by_leveling: Vec<String>,
    pub cannot_level: Vec<String>,
    pub overallocated_within_float: Vec<String>,
}

impl LevelingLog {
    /// The exceptions of one leveling result: an activity is delayed by its predecessors when Level moved its
    /// predecessors' release later, and by leveling when it waited for resources after that.
    pub fn from_report(report: &sam_domain::leveling::LevelingReport) -> Self {
        let mut log = Self {
            within_total_float: report.within_total_float,
            minimum_float: report.minimum_preserved_float_hours.map(|h| h.to_string()).unwrap_or_else(|| "0".into()),
            over_allocate_percent: report.overallocation_percent.clone().unwrap_or_else(|| "0".into()),
            level_all: report.selected_resource_ids.is_none(),
            resources: report.selected_resource_ids.iter().flatten().map(|id| (id.clone(), String::new())).collect(),
            cannot_level: report.unable_to_level.clone(),
            overallocated_within_float: report.overallocated_within_float.clone(),
            preserve_scheduled_dates: report.compat_schedule.as_ref().is_none_or(|s| s.preserve_scheduled_dates),
..Self::default()
        };
        for a in &report.activities {
            match &a.delay {
                Some(d) => {
                    if d.predecessor_elapsed_hours > 0 {
                        log.delayed_by_predecessors.push(a.activity_id.clone());
                    }
                    if d.resource_elapsed_hours > 0 {
                        log.delayed_by_leveling.push(a.activity_id.clone());
                    }
                }
                None if a.delay_elapsed_hours > 0 => log.delayed_by_leveling.push(a.activity_id.clone()),
                None => {}
            }
        }
        log
    }
}

/// The report text (LF line ends; `to_file_bytes` converts it to the standard file form). `stamp` is the time the log is
/// written, as the caller formats it (the standard behaviour writes the local time, "2026-11-19 12:36:39").
pub fn report(doc: &ProjectDocument, results: &[ActivityResult], stamp: &str) -> String {
    build(doc, results, stamp, None)
}

/// The report the standard behaviour writes after Level Resources: the Scheduling/Leveling Report with Leveling Yes, the leveling options
/// under General and the leveling exceptions (the 25.12 release's level.log).
pub fn leveling_report(doc: &ProjectDocument, results: &[ActivityResult], stamp: &str, leveling: &LevelingLog) -> String {
    build(doc, results, stamp, Some(leveling))
}

fn build(doc: &ProjectDocument, results: &[ActivityResult], stamp: &str, leveling: Option<&LevelingLog>) -> String {
    let input = &doc.input;
    let s = &doc.settings;
    let project = input.project.id.as_str();
    let names = &doc.activity_names;
    let mut out = String::new();
    let title = format!("Scheduling/Leveling Report - {stamp} - {}", program_name());
    out.push_str(&format!("{title}\n{}\n\n", "=".repeat(title.chars().count())));
    let default_project = if s.default_project.trim().is_empty() { project } else { s.default_project.as_str() };
    line(&mut out, 1, "Default Project", default_project);
    line(&mut out, 1, "Use scheduling options from", default_project);
    out.push_str("\n\tProjects: \n");
    // names each project by ID and then its name.
    let project_name = if doc.name.trim().is_empty() { project } else { doc.name.as_str() };
    line(&mut out, 2, project, project_name);
    out.push('\n');

    out.push_str("Scheduling/Leveling Settings:\n-----------------------------\n\tGeneral\n\t-------\n");
    line(&mut out, 1, "Scheduling ", "Yes");
    line(&mut out, 1, "Leveling ", yes(leveling.is_some()));
    line(&mut out, 1, "Ignore relationships to and from other projects ", yes(s.ignore_external_relationships));
    line(&mut out, 1, "Make open-ended activities critical ", yes(s.make_open_ended_critical));
    line(&mut out, 1, "Use Expected Finish Dates ", yes(s.use_expected_finish));
    line(&mut out, 1, "Schedule automatically when a change affects dates ", yes(s.automatic_scheduling));
    line(&mut out, 1, "Level resources during scheduling ", yes(s.level_during_scheduling));
    line(&mut out, 1, "Recalculate assignment costs after scheduling ", yes(s.recalculate_assignment_costs));
    line(&mut out, 1, "When scheduling progressed activities use ", &words(&s.progress_mode));
    line(&mut out, 1, "Calculate start-to-start lag from ", &words(&s.start_to_start_lag_from));
    if s.critical_method == "longest_path" {
        line(&mut out, 1, "Define critical activities as ", "Longest Path");
    } else {
        line(&mut out, 1, "Define critical activities as Total Float less than or equal to ", &s.critical_threshold_hours.to_string());
    }
    line(&mut out, 1, "Compute Total Float As ", &words(&s.total_float_method));
    line(&mut out, 1, "Calculate float based on finish date of ", &words(&s.float_end_date));
    line(&mut out, 1, "Calendar for scheduling Relationship Lag ", &words(&s.lag_calendar));
    if let Some(l) = leveling {
        line(&mut out, 1, "Preserve scheduled early and late dates", yes(l.preserve_scheduled_dates));
        line(&mut out, 1, "Level resources only within activity Total Float", yes(l.within_total_float));
        if l.within_total_float {
            line(&mut out, 1, "Preserve minimum float when leveling", &l.minimum_float);
            line(&mut out, 1, "Max percent to over-allocate resources", &l.over_allocate_percent);
        }
        for (i, (field, descending)) in l.priorities.iter().enumerate() {
            let order = if *descending { "Descending" } else { "Ascending" };
            line(&mut out, 1, &format!("Level Priority {}", i + 1), &format!("{field} - {order}"));
        }
        line(&mut out, 1, "Level all resources", yes(l.level_all));
        if !l.level_all {
            line(&mut out, 1, "Resources to be leveled", &l.resources.len().to_string());
            for (id, name) in &l.resources {
                out.push_str(&format!("\t\tResource:\t{id}\t{name}\n"));
            }
        }
    }
    out.push_str("\n\tAdvanced\n\t--------\n");
    let paths = s.multiple_float_paths || s.float_paths.is_some();
    line(&mut out, 1, "Calculate multiple float paths", yes(paths));
    if let Some(fp) = &s.float_paths {
        line(&mut out, 1, "Calculate multiple float paths using", &words(&fp.method));
        if fp.limit_paths {
            line(&mut out, 1, "Number of paths to calculate", &fp.max_paths.to_string());
        }
        if let Some(end) = &fp.endpoint {
            line(&mut out, 1, "Display multiple float paths ending with activity", end);
        }
    }
    out.push('\n');

    let acts = &input.activities;
    out.push_str("Statistics:\n-----------\n");
    line(&mut out, 1, "# Projects", "1");
    line(&mut out, 1, "# Activities", &acts.len().to_string());
    for (label, status) in [("# Not Started", "not_started"), ("# In Progress", "in_progress"), ("# Completed", "completed")] {
        line(&mut out, 1, label, &acts.iter().filter(|a| a.status == status).count().to_string());
    }
    line(&mut out, 1, "# Relationships", &input.relationships.len().to_string());
    // lists the constrained activities under their count (its logs: every activity with a primary constraint,
    // As Late As Possible included).
    let constrained: Vec<&str> = acts.iter().filter(|a| !a.constraints.is_empty()).map(|a| a.id.as_str()).collect();
    counted(&mut out, "# Activities with Constraint", project, names, &constrained);

    out.push_str("Errors:\n-------\n");
    let loops: Vec<String> = relationship_loops(input).into_iter().flatten().collect();
    if !loops.is_empty() {
        let ids: Vec<&str> = loops.iter().map(String::as_str).collect();
        counted(&mut out, LOOP_LABEL, project, names, &ids);
    }
    out.push_str("Warnings:\n---------\n");
    let preds: BTreeSet<&str> = input.relationships.iter().map(|r| r.successor.as_str()).collect();
    let succs: BTreeSet<&str> = input.relationships.iter().map(|r| r.predecessor.as_str()).collect();
    let no_pred: Vec<&str> = acts.iter().map(|a| a.id.as_str()).filter(|id| !preds.contains(id)).collect();
    let no_succ: Vec<&str> = acts.iter().map(|a| a.id.as_str()).filter(|id| !succs.contains(id)).collect();
    counted(&mut out, "Activities without predecessors", project, names, &no_pred);
    counted(&mut out, "Activities without successors", project, names, &no_succ);
    counted(&mut out, "Out-of-sequence activities", project, names, &out_of_sequence(input));
    let data_date = input.project.data_date.as_str();
    let late: Vec<&str> = acts
.iter()
.filter(|a| [&a.actual_start, &a.actual_finish].iter().any(|d| d.as_deref().is_some_and(|d| d > data_date)))
.map(|a| a.id.as_str())
.collect();
    counted(&mut out, "Activities with Actual Dates > Data Date", project, names, &late);
    counted(&mut out, "Milestone Activities with atypical relationships", project, names, &atypical_milestones(input));
    let by_id: BTreeMap<&str, &Activity> = acts.iter().map(|a| (a.id.as_str(), a)).collect();
    let cal_ms: Vec<&str> = acts
.iter()
.filter(|a| a.activity_type == "finish_milestone")
.filter(|a| {
            input.relationships.iter().any(|r| r.successor == a.id && by_id.get(r.predecessor.as_str()).is_some_and(|p| p.calendar != a.calendar))
        })
.map(|a| a.id.as_str())
.collect();
    counted(&mut out, "Finish milestone and predecessors have different calendars", project, names, &cal_ms);

    out.push_str("Scheduling/Leveling Results:\n----------------------------\n");
    line(&mut out, 1, "# Projects Scheduled/Leveled", "1");
    line(&mut out, 1, "# Activities Scheduled/Leveled", &results.len().to_string());
    line(&mut out, 1, "# Relationships with other projects", &doc.interproject_relationships.len().to_string());
    line(&mut out, 1, "Data Date", &compat_date(data_date));
    let starts = results.iter().filter_map(|r| r.values.get("early_start_date")).filter(|v| !v.is_empty());
    let finishes = results.iter().filter_map(|r| r.values.get("early_end_date")).filter(|v| !v.is_empty());
    line(&mut out, 1, "Earliest Early Start Date", &starts.min().map(|d| compat_date(d)).unwrap_or_default());
    line(&mut out, 1, "Latest Early Finish Date", &finishes.max().map(|d| compat_date(d)).unwrap_or_default());
    let path_ids: BTreeSet<&str> = results.iter().filter_map(|r| r.values.get("float_path")).map(String::as_str).collect();
    if paths {
        line(&mut out, 1, "Number of float paths", &path_ids.len().to_string());
    }

    out.push_str("Exceptions:\n-----------\n");
    let threshold = f64::from(s.critical_threshold_hours);
    let critical: Vec<&str> = results
.iter()
.filter(|r| {
            // The standard logs never list a completed activity or a hammock (level of effort, WBS summary) as critical
            //.
            if acts.iter().any(|a| a.id == r.key.activity && (a.status == "completed" || matches!(a.activity_type.as_str(), "level_of_effort" | "wbs_summary"))) {
                return false;
            }
            if s.critical_method == "longest_path" {
                r.values.get("sam_longest_path_v1").is_some_and(|v| v == "Y")
            } else {
                r.values.get("total_float_hr_cnt").and_then(|v| v.parse::<f64>().ok()).is_some_and(|f| f <= threshold)
            }
        })
.map(|r| r.key.activity.as_str())
.collect();
    counted(&mut out, "Critical Activities", project, names, &critical);
    counted(&mut out, "Activities with unsatisfied constraints", project, names, &unsatisfied_constraints(input, results));
    line(&mut out, 1, "Activities with unsatisfied relationships", "not evaluated by SAM");
    out.push('\n');
    let external: Vec<&str> = acts
.iter()
.filter(|a| a.external_early_start.is_some() || a.external_late_finish.is_some())
.map(|a| a.id.as_str())
.collect();
    counted(&mut out, "Activities with external dates", project, names, &external);
    if let Some(l) = leveling {
        fn refs(ids: &[String]) -> Vec<&str> {
            ids.iter().map(String::as_str).collect()
        }
        counted(&mut out, "Activities delayed due to predecessor delay", project, names, &refs(&l.delayed_by_predecessors));
        counted(&mut out, "Activities delayed due to resource leveling", project, names, &refs(&l.delayed_by_leveling));
        counted(&mut out, "Activities that cannot be leveled", project, names, &refs(&l.cannot_level));
        if l.within_total_float {
            counted(&mut out, "Activities overallocated within float", project, names, &refs(&l.overallocated_within_float));
        }
    }
    if paths {
        let off: Vec<&str> = results.iter().filter(|r| !r.values.contains_key("float_path")).map(|r| r.key.activity.as_str()).collect();
        counted(&mut out, "Activities that are not on any float paths", project, names, &off);
    }
    out
}

/// The report as the standard behaviour writes the file: UTF-8 with a byte-order mark and CRLF line ends.
pub fn to_file_bytes(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(text.replace('\n', "\r\n").as_bytes());
    bytes
}

/// A time in the standard header form, "2026-11-23 19:32:41" (the standard behaviour writes the computer's local time; the desktop passes its
/// local clock here).
pub fn stamp_of(time: chrono::NaiveDateTime) -> String {
    time.format("%Y-%m-%d %H:%M:%S").to_string()
}

/// The time a log is written, in the standard header form, for callers without the computer's local clock (the command line):
/// UTC, said so, because chrono is built without its clock here and the crate forbids the unsafe call to read the
/// local zone.
pub fn now_stamp() -> String {
    let secs = sam_domain::clock::system_time_now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    chrono::DateTime::from_timestamp(i64::try_from(secs).unwrap_or(0), 0)
.map_or_else(String::new, |t| format!("{} UTC", stamp_of(t.naive_utc())))
}

/// The report of a Session's current calculation; refused when the project has not been scheduled.
pub fn session_report(session: &crate::Session, stamp: &str) -> Result<String, String> {
    session_report_with(session, stamp, None)
}

/// `session_report` after Level Resources: the report with the leveling options and exceptions (the standard level.log).
pub fn session_leveling_report(session: &crate::Session, stamp: &str, leveling: &LevelingLog) -> Result<String, String> {
    session_report_with(session, stamp, Some(leveling))
}

fn session_report_with(session: &crate::Session, stamp: &str, leveling: Option<&LevelingLog>) -> Result<String, String> {
    // A project whose relationships loop is not scheduled (the standard behaviour stops); its log still lists the loops under Errors.
    if session.state().calculation.is_none() && !relationship_loops(&session.document().input).is_empty() {
        return Ok(build(session.document(), &[], stamp, leveling));
    }
    let calc = session.state().calculation.as_ref().ok_or("Schedule (F9) the project before writing its scheduling log.")?;
    let mut text = build(session.document(), &calc.activities, stamp, leveling);
    let compatibility: std::collections::BTreeSet<_> = calc.activities.iter()
.filter_map(|row| row.values.get(sam_engine::SCHEDULE_COMPATIBILITY_FIELD)).collect();
    for compatibility in compatibility {
        text.push_str(compatibility);
        text.push('\n');
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_pad_to_column_sixty_six_like_compat() {
        let mut out = String::new();
        line(&mut out, 1, "Default Project", "MOC3");
        assert_eq!(out, "\tDefault Project..................................................MOC3\n");
        let mut out = String::new();
        line(&mut out, 1, "Scheduling ", "Yes");
        assert_eq!(out, "\tScheduling ......................................................Yes\n");
        let mut out = String::new();
        // r19: label plus dots is 65 characters at every depth, the tabs not counted (measured on 60 logs; the product's own rule).
        line(&mut out, 2, "MOC3", "CAP-COSTS");
        assert_eq!(out, "\t\tMOC3.............................................................CAP-COSTS\n");
        // The 25.12 release level.log lines, byte for byte.
        let mut out = String::new();
        line(&mut out, 1, "Preserve scheduled early and late dates", "Yes");
        line(&mut out, 1, "Level Priority 1", "Activity Leveling Priority - Ascending");
        assert_eq!(out, "\tPreserve scheduled early and late dates..........................Yes\n\tLevel Priority 1.................................................Activity Leveling Priority - Ascending\n");
    }

    #[test]
    fn dates_read_like_compat() {
        assert_eq!(compat_date("2025-01-01 08:00"), "01-Jan-25");
        assert_eq!(compat_date("2025-01-17"), "17-Jan-25");
    }

    #[test]
    fn the_file_has_a_bom_and_crlf() {
        assert_eq!(to_file_bytes("a\nb\n"), b"\xEF\xBB\xBFa\r\nb\r\n".to_vec());
    }

    #[test]
    fn activities_are_listed_by_id_ignoring_case_like_compat() {
        let mut ids = vec!["Z9.ER.R010", "Z9.EaW.S010", "A1010", "A1000", "A1000"];
        compat_order(&mut ids);
        assert_eq!(ids, ["A1000", "A1010", "Z9.EaW.S010", "Z9.ER.R010"]);
    }

    #[test]
    fn the_header_names_the_program_in_capitals() {
        let name = program_name();
        assert_eq!(name, name.to_uppercase());
        assert!(!name.is_empty());
    }

    #[test]
    fn stamps_are_reference_form() {
        let t = chrono::NaiveDate::from_ymd_opt(2026, 11, 23).unwrap().and_hms_opt(19, 32, 41).unwrap();
        assert_eq!(stamp_of(t), "2026-11-23 19:32:41");
    }
}
