//! Window Analysis (windows / time-slice analysis with the half-step split): a planner loads a project's schedule updates
//! and sees, for every period between two updates, how far the forecast finish moved, which activities on the longest path
//! moved it, and how much came from progress and how much from the planner's own revisions. See the project documentation.
//!
//! Read only: the updates are read (files through the existing import into memory, a workspace project's saved revisions
//! and baselines from the workspace) and never written. SAM recalculates each update at its own data date with its own
//! saved options, keeps the file's own dates beside, and measures exactly as the plan states.
pub mod export;
mod checks;
mod half_step;
pub(crate) mod measure;
pub(crate) mod paths;
mod progress;
pub mod report;
pub(crate) mod revisions;
pub mod saved;
pub(crate) mod updates;

use crate::Result;
use measure::{CalcView, Measure};
use report::*;
use sam_domain::workspace::ProjectDocument;
use sam_exchange::project_import::ImportContext;
#[cfg(feature = "local-store")]
use sam_storage::Workspace;
pub use updates::{FileReader, hold_open_project, set_file_reader};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

fn yes() -> bool {
    true
}
fn near_default() -> u32 {
    15
}
fn unit_default() -> Unit {
    Unit::WorkingDays
}
fn basis_default() -> Basis {
    Basis::SamRecalculation
}

/// One update the analyst names.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateRequest {
    pub source: Source,
    /// The name the windows use; left out, the file's name without its extension.
    #[serde(default)]
    pub label: Option<String>,
    /// False leaves the update out of the windows (it is still read, checked and listed); the reason is then required.
    #[serde(default = "yes")]
    pub included: bool,
    #[serde(default)]
    pub left_out_reason: Option<String>,
}

impl UpdateRequest {
    pub fn file(path: &str) -> Self {
        Self { source: Source::File { path: path.to_owned() }, label: None, included: true, left_out_reason: None }
    }
    pub fn of(source: Source) -> Self {
        Self { source, label: None, included: true, left_out_reason: None }
    }
}

/// What the wizard's page 1 names for one update before any window is built.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateRef {
    pub source: Source,
    #[serde(default)]
    pub label: Option<String>,
}

/// The settings of an analysis (the wizard's pages 2 and 3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestSettings {
    #[serde(default = "basis_default")]
    pub basis: Basis,
    #[serde(default = "unit_default")]
    pub unit: Unit,
    /// The calendar working days are counted on; left out, each window's earlier update's project default calendar.
    #[serde(default)]
    pub calendar: Option<String>,
    /// Split each window into the effect of progress and the effect of revisions.
    #[serde(default = "yes")]
    pub half_step: bool,
    /// Activities off the longest path with total float within this many days of it are listed.
    #[serde(default = "near_default")]
    pub near_days: u32,
    /// Activity IDs whose finish is measured besides the project finish.
    #[serde(default)]
    pub milestones: Vec<String>,
    /// "consecutive": between each pair of updates next to each other in time; "chosen": from the first update to each
    /// of `window_ends`, then on to the next.
    #[serde(default = "consecutive")]
    pub windows: String,
    /// For "chosen" windows: a date `YYYY-MM-DD` (the update in effect on it) or an activity ID (the first update in
    /// which that milestone is complete).
    #[serde(default)]
    pub window_ends: Vec<String>,
    /// The calculation choices an XER file cannot carry; left out, all off.
    #[serde(default)]
    pub import_context: Option<ImportContextUsed>,
}

fn consecutive() -> String {
    "consecutive".into()
}

impl Default for RequestSettings {
    fn default() -> Self {
        Self {
            basis: Basis::SamRecalculation,
            unit: Unit::WorkingDays,
            calendar: None,
            half_step: true,
            near_days: near_default(),
            milestones: vec![],
            windows: consecutive(),
            window_ends: vec![],
            import_context: None,
        }
    }
}

/// The analyst's own cause codes and notes ride on the request, keyed by window ID (W1, W2...).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    #[serde(default)]
    pub name: Option<String>,
    pub updates: Vec<UpdateRequest>,
    #[serde(default)]
    pub settings: RequestSettings,
    #[serde(default)]
    pub notes: Vec<(String, AnalystNote)>,
}

impl Request {
    pub fn new(updates: Vec<UpdateRequest>) -> Self {
        Self { name: None, updates, settings: RequestSettings::default(), notes: vec![] }
    }
}

/// A step of a running analysis with its real counts (the Running window and the command line's progress).
#[derive(Clone, Debug)]
pub struct Step {
    /// "read", "check", "calculate", "half_step" or "measure".
    pub stage: &'static str,
    pub done: usize,
    pub of: usize,
    pub label: String,
}

/// Run an analysis, reading a workspace (when the updates name one) from `workspace`. Nothing is written. `progress` is
/// told each step with its real counts; setting `cancel` stops the run between steps and nothing is saved.
/// "1 window", "3 windows", "1 update": the count and its word, so no line reads "1 windows" (r38: the report's
/// first line said "2 updates, 1 windows").
pub fn counted(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Without the local store (the browser) there is no workspace: this type has no value, so an update is a file the page
/// holds or the open project it keeps in memory (updates.rs).
#[cfg(not(feature = "local-store"))]
pub enum Workspace {}

pub fn run(request: &Request, workspace: Option<&Path>, progress: &mut dyn FnMut(Step), cancel: &AtomicBool) -> Result<Report> {
    let store = open_store(workspace)?;
    run_in(request, store.as_ref(), progress, cancel)
}

/// `run` on a workspace already open (the command line and the agent operation).
pub fn run_plain(request: &Request, store: Option<&Workspace>) -> Result<Report> {
    run_in(request, store, &mut |_| {}, &AtomicBool::new(false))
}

#[cfg(feature = "local-store")]
fn open_store(workspace: Option<&Path>) -> Result<Option<Workspace>> {
    workspace.map(Workspace::open).transpose()
}

#[cfg(not(feature = "local-store"))]
fn open_store(_workspace: Option<&Path>) -> Result<Option<Workspace>> {
    Ok(None)
}

pub const CANCELLED: &str = "Cancelled. Nothing was saved.";

fn import_context(settings: &RequestSettings) -> (ImportContextUsed, ImportContext) {
    let used = settings.import_context.clone().unwrap_or(ImportContextUsed {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: false,
    });
    let import = ImportContext {
        automatic_scheduling: used.automatic_scheduling,
        level_during_scheduling: used.level_during_scheduling,
        recalculate_assignment_costs: used.recalculate_assignment_costs,
        admin_use_assigned_calendar_conversions: used.admin_use_assigned_calendar_conversions,
    };
    (used, import)
}

/// What SAM and the file say about one update.
struct Calculated {
    sam: Option<CalcView>,
    own: Option<CalcView>,
    problem: Option<String>,
}

fn calculate(l: &updates::Loaded, recalculating: bool) -> Calculated {
    let own = l.own_dates.as_ref().map(|c| measure::own_view(&l.document, c));
    let (sam, problem) = if recalculating {
        match measure::recalculate(&l.document, &l.document.input.project.data_date) {
            Ok(v) => (Some(v), None),
            Err(e) => (None, Some(e)),
        }
    } else if own.is_none() {
        (None, Some("The source holds no dates of its own to use as they are".to_owned()))
    } else {
        (None, None)
    };
    Calculated { sam, own, problem }
}

fn make_row(label: &str, l: &updates::Loaded, c: &Calculated, settings: &RequestSettings, included: bool, reason: Option<String>) -> Result<UpdateRow> {
    let doc = &l.document;
    let recalculating = settings.basis == Basis::SamRecalculation;
    let own_measure = Measure::new(settings.unit, settings.calendar.as_deref(), doc, doc).map_err(|e| format!("{label}: {e}"))?;
    let checks = checks::run(&checks::Inputs {
        doc,
        sam: c.sam.as_ref(),
        own: c.own.as_ref(),
        recalculating,
        milestones: &settings.milestones,
        measure: &own_measure,
        problem: c.problem.as_deref(),
    });
    let warnings = checks.iter().filter(|k| matches!(k.result, CheckResult::Warning | CheckResult::Error)).count();
    let differences = checks.iter().filter(|k| k.result == CheckResult::Difference).count();
    let sam_finish = c.sam.as_ref().and_then(|v| v.finish.clone());
    let file_finish = c.own.as_ref().and_then(|v| v.finish.clone());
    let finish_difference = match (&file_finish, &sam_finish) {
        (Some(f), Some(s)) => own_measure.amount(f, s).ok(),
        _ => None,
    };
    Ok(UpdateRow {
        label: label.to_owned(),
        name: doc.name.clone(),
        project_id: doc.input.project.id.clone(),
        data_date: doc.input.project.data_date.clone(),
        source: l.source.clone(),
        source_sha256: l.sha256.clone(),
        source_bytes: l.bytes,
        source_version: doc.settings.compat_release.clone(),
        activity_count: doc.input.activities.len(),
        relationship_count: doc.input.relationships.len(),
        sam_finish,
        file_finish,
        finish_difference,
        milestones: checks::milestone_rows(doc, c.sam.as_ref(), c.own.as_ref(), &settings.milestones),
        calendar: own_measure.used(),
        options: OptionsUsed {
            critical_method: doc.settings.critical_method.clone(),
            progress_mode: doc.settings.progress_mode.clone(),
            total_float_method: doc.settings.total_float_method.clone(),
            calculation_rules: doc.settings.calculation_rules.clone(),
        },
        checks,
        warnings,
        differences,
        included,
        left_out_reason: reason,
        problem: c.problem.clone(),
    })
}

/// One update as the series check sees it: its name, project ID, data date and activity IDs.
pub(crate) struct SeriesItem {
    pub name: String,
    pub project_id: String,
    pub data_date: String,
    pub activities: std::collections::BTreeSet<String>,
}

impl SeriesItem {
    fn of(l: &updates::Loaded) -> Self {
        Self {
            name: display_name(l),
            project_id: l.document.input.project.id.clone(),
            data_date: l.document.input.project.data_date.clone(),
            activities: l.document.input.activities.iter().map(|a| a.id.clone()).collect(),
        }
    }
}

/// The share of activities two updates have in common, of the smaller one (0 to 1).
fn shared(a: &std::collections::BTreeSet<String>, b: &std::collections::BTreeSet<String>) -> f64 {
    let smaller = a.len().min(b.len());
    if smaller == 0 { return 0. }
    a.intersection(b).count() as f64 / smaller as f64
}

/// Per update (in the order given, which is data date order): why it cannot be used, or none. An update belongs to the
/// series when at least half of its activities (of the smaller of the two) are in the update before it: planners save
/// each monthly update as a new project with its own ID (the real-series check: "...-202511", "...-202512",
/// "...-202601"), so a project ID that differs is not a reason to refuse; a set of other activities is. A data date an
/// earlier update already has is refused too.
fn refusals(items: &[SeriesItem]) -> Vec<Option<String>> {
    let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
    let mut previous: Option<&SeriesItem> = None;
    items
.iter()
.map(|item| {
            if let Some(first) = seen.get(item.data_date.as_str()) {
                return Some(format!("{} has the same data date as {first} ({})", item.name, measure::day_part(&item.data_date)));
            }
            if let Some(prev) = previous {
                let share = shared(&prev.activities, &item.activities);
                if share < 0.5 {
                    return Some(format!(
                        "{} looks like another project ({}): only {:.0}% of its activities are in {}",
                        item.name, item.project_id, share * 100., prev.name
));
                }
            }
            seen.insert(&item.data_date, &item.name);
            previous = Some(item);
            None
        })
.collect()
}

/// The note a report carries when its updates have more than one project ID (and were kept as one series by their
/// activities).
fn project_ids_note(items: &[SeriesItem]) -> Option<String> {
    let mut ids: Vec<&str> = items.iter().map(|i| i.project_id.as_str()).collect();
    ids.dedup();
    (ids.len() > 1).then(|| format!(
        "The updates have different project IDs ({}); they are read as one project because consecutive updates share at least half of their activities.",
        ids.join(", ")
))
}
fn display_name(l: &updates::Loaded) -> String {
    if l.file_name.is_empty() { updates::default_label(&l.source) } else { l.file_name.clone() }
}

/// One update as the wizard's page 1 shows it: its row, or why it cannot be read, plus any refusal against the others.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UpdateRead {
    pub label: String,
    /// The row (data date, source, SAM finish, the file's finish, checks); absent when the file could not be read.
    pub row: Option<UpdateRow>,
    /// In plain words: unreadable, another project, the same data date as another update. The update is still listed.
    pub refusal: Option<String>,
}

/// Read and check updates without building windows (the wizard's page 1). One refusal per update, in its row, never an
/// error for the whole list. The list comes back in the order given.
pub fn read_updates(refs: &[UpdateRef], workspace: Option<&Path>) -> Vec<UpdateRead> {
    let settings = RequestSettings::default();
    let (_, import) = import_context(&settings);
    let store = open_store(workspace);
    let mut out: Vec<UpdateRead> = vec![];
    let mut loaded: Vec<(usize, updates::Loaded)> = vec![];
    for (n, r) in refs.iter().enumerate() {
        let label = r.label.clone().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| updates::default_label(&r.source));
        let result = match &store {
            Ok(store) => updates::load(&r.source, store.as_ref(), &import),
            Err(e) => Err(e.clone()),
        };
        match result {
            Ok(l) => {
                out.push(UpdateRead { label, row: None, refusal: None });
                loaded.push((n, l));
            }
            Err(e) => out.push(UpdateRead { label, row: None, refusal: Some(e) }),
        }
    }
    loaded.sort_by(|a, b| a.1.document.input.project.data_date.cmp(&b.1.document.input.project.data_date).then(a.0.cmp(&b.0)));
    let items: Vec<SeriesItem> = loaded.iter().map(|(_, l)| SeriesItem::of(l)).collect();
    let refused = refusals(&items);
    for ((n, l), refusal) in loaded.iter().zip(refused) {
        let calculated = calculate(l, true);
        let label = out[*n].label.clone();
        out[*n].row = make_row(&label, l, &calculated, &settings, true, None).ok();
        out[*n].refusal = refusal;
    }
    out
}

/// `run`, on a workspace already open.
pub fn run_in(request: &Request, store: Option<&Workspace>, progress: &mut dyn FnMut(Step), cancel: &AtomicBool) -> Result<Report> {
    let mut tell = |stage: &'static str, done: usize, of: usize, label: String| -> Result<()> {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.to_owned());
        }
        progress(Step { stage, done, of, label });
        Ok(())
    };
    let settings = &request.settings;
    if request.updates.len() < 2 {
        return Err("A window analysis needs at least two updates. Add the schedule files (MPP, XER or XML) or workspace revisions to compare.".into());
    }
    for u in &request.updates {
        if !u.included && u.left_out_reason.as_deref().is_none_or(|r| r.trim().is_empty()) {
            return Err("An update left out of the analysis needs a reason.".into());
        }
    }
    if let Some(name) = &request.name {
        sam_domain::safe_files::refuse_disguising("The analysis name", name)?;
    }
    for u in &request.updates {
        if let Some(label) = &u.label {
            sam_domain::safe_files::refuse_disguising("The update name", label)?;
        }
        if let Some(reason) = &u.left_out_reason {
            sam_domain::safe_files::refuse_disguising("The reason an update is left out", reason)?;
        }
    }
    let (context, import) = import_context(settings);

    // 1. Read the updates, read only.
    let total = request.updates.len();
    let mut loaded = vec![];
    let mut unreadable = vec![];
    for (n, u) in request.updates.iter().enumerate() {
        tell("read", n, total, updates::default_label(&u.source))?;
        match updates::load(&u.source, store, &import) {
            Ok(l) => loaded.push((n, u, l)),
            Err(e) => unreadable.push(e),
        }
    }
    tell("read", total, total, String::new())?;
    if !unreadable.is_empty() {
        return Err(format!("{} update(s) could not be read:\n{}", unreadable.len(), unreadable.join("\n")));
    }
    loaded.sort_by(|a, b| a.2.document.input.project.data_date.cmp(&b.2.document.input.project.data_date).then(a.0.cmp(&b.0)));

    // 2. Refusals in plain words: another project, the same data date.
    let items: Vec<SeriesItem> = loaded.iter().map(|(_, _, l)| SeriesItem::of(l)).collect();
    let ids_note = project_ids_note(&items);
    let problems: Vec<String> = refusals(&items).into_iter().flatten().collect();
    if !problems.is_empty() {
        return Err(format!("{} file(s) cannot be used: {}. Remove them, or add updates of the same project at other data dates.", problems.len(), problems.join("; ")));
    }

    // 3. Labels, then the calculation of each update.
    let recalculating = settings.basis == Basis::SamRecalculation;
    let mut labels: Vec<String> = vec![];
    for (_, u, l) in &loaded {
        let base = u.label.clone().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| updates::default_label(&l.source));
        let mut label = base.clone();
        let mut n = 2;
        while labels.contains(&label) {
            label = format!("{base} ({n})");
            n += 1;
        }
        labels.push(label);
    }
    let mut calculated: Vec<Calculated> = vec![];
    for (n, (_, _, l)) in loaded.iter().enumerate() {
        tell("calculate", n, total, format!("{} at {}", labels[n], l.document.input.project.data_date))?;
        calculated.push(calculate(l, recalculating));
    }
    tell("calculate", total, total, String::new())?;

    // The view each window reads: SAM's calculation, or the file's own dates when those are used as they are.
    let view = |n: usize| -> Option<&CalcView> {
        if recalculating { calculated[n].sam.as_ref() } else { calculated[n].own.as_ref() }
    };

    // 4. The update rows and their checks.
    let mut rows: Vec<UpdateRow> = vec![];
    for (n, (_, u, l)) in loaded.iter().enumerate() {
        tell("check", n, total, labels[n].clone())?;
        let reason = if u.included { None } else { u.left_out_reason.clone() };
        rows.push(make_row(&labels[n], l, &calculated[n], settings, u.included, reason)?);
    }
    tell("check", total, total, String::new())?;

    // 5. The windows.
    let included: Vec<usize> = (0..rows.len()).filter(|n| rows[*n].included).collect();
    if included.len() < 2 {
        return Err("Fewer than two updates are left in the analysis. Include at least two updates.".into());
    }
    let docs: Vec<&ProjectDocument> = loaded.iter().map(|(_, _, l)| &l.document).collect();
    // accepted and ignored). One that only some updates hold stays a warning on those updates.
    let unknown: Vec<&str> = settings
.milestones
.iter()
.map(String::as_str)
.filter(|id| !docs.iter().any(|d| d.input.activities.iter().any(|a| a.id == *id)))
.collect();
    if !unknown.is_empty() {
        return Err(format!(
            "The milestone {} is not in any of the updates, so there is nothing to measure. Check the activity ID, or leave --milestone out to measure none.",
            unknown.join(", ")
));
    }
    let pairs = window_pairs(settings, &included, &docs, &rows)?;
    let mut windows: Vec<Window> = vec![];
    let mut cumulative = Cumulative::default();
    let count = pairs.len();
    for (w, (a, b)) in pairs.iter().copied().enumerate() {
        tell("half_step", w, count, format!("{} to {}", rows[a].label, rows[b].label))?;
        let plan = Plan { request, id: format!("W{}", w + 1), from: a, to: b, rows: &rows, docs: &docs };
        windows.push(measure_window(&plan, view(a), view(b), recalculating, &mut cumulative)?);
        tell("measure", w + 1, count, String::new())?;
    }
    tell("half_step", count, count, String::new())?;

    // 6. The summary, the notes.
    let summary = summarize(&rows, &windows);
    let mut notes = vec![
        format!(
            "Every finish is {}. {}",
            measure::basis_label(request.settings.basis),
            if recalculating {
                "SAM recalculated each update at its own data date with its own saved schedule options; the file's own dates are listed beside SAM's and every difference is a row on Update Checks."
            } else {
                "The numbers are only as good as each file's last calculation; there is no half-step split."
            }
),
        format!(
            "Movement is counted in {}; positive is later, negative is earlier.",
            match request.settings.unit {
                Unit::WorkingDays => "working days of the window's calendar",
                Unit::CalendarDays => "calendar days",
            }
),
        "SAM measures where time went. Who caused it, and who is entitled to what, is the analyst's call: each window can carry the analyst's own cause code and note.".into(),
        "The updates were read and never changed.".into(),
    ];
    if request.settings.half_step && recalculating {
        notes.push("The half-step takes the earlier update's activities, relationships, durations, constraints and calendars with the later update's progress (status, actual dates, remaining duration, percent complete, suspend and resume) for every activity in both. Progress effect plus revision effect equals the movement exactly, in minutes. Assignment-level progress is not carried into the half-step.".into());
    }
    if windows.iter().any(|w| w.path_basis == Some(PathBasis::ZeroTotalFloat)) {
        notes.push("Where the longest path is not calculated for an update's network, the activities with no total float stand in for it; the window says so.".into());
    }
    if let Some(note) = ids_note {
        notes.push(note);
    }
    let first = included[0];
    Ok(Report {
        kind: REPORT_KIND.to_owned(),
        schema_version: REPORT_VERSION,
        name: request.name.clone().unwrap_or_default(),
        project_id: rows[first].project_id.clone(),
        project_name: rows[first].name.clone(),
        settings: Settings {
            basis: request.settings.basis,
            unit: request.settings.unit,
            calendar: request.settings.calendar.clone(),
            half_step: request.settings.half_step && recalculating,
            near_days: request.settings.near_days,
            milestones: request.settings.milestones.clone(),
            windows: request.settings.windows.clone(),
            import_context: context,
        },
        updates: rows,
        windows,
        summary,
        notes,
    })
}

/// The (earlier, later) update indexes of each window.
fn window_pairs(settings: &RequestSettings, included: &[usize], docs: &[&ProjectDocument], rows: &[UpdateRow]) -> Result<Vec<(usize, usize)>> {
    match settings.windows.as_str() {
        "consecutive" => Ok(included.windows(2).map(|p| (p[0], p[1])).collect()),
        "chosen" => {
            if settings.window_ends.is_empty() {
                return Err("Choose at least one date or milestone where a window ends.".into());
            }
            let mut bounds = vec![included[0]];
            for end in &settings.window_ends {
                // A date is YYYY-MM-DD; anything else is a milestone's Activity ID. Something shaped like a date that is not one
                // (2027-02-30) is said to be no date, not looked up as a milestone.
                let date_shaped = end.len() == 10
                    && end.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() });
                if date_shaped && measure::parse_day(end).is_err() {
                    return Err(format!("{end} is not a date. Write a window end as YYYY-MM-DD, for example 2027-03-01."));
                }
                let at = if end.len() == 10 && measure::parse_day(end).is_ok() {
                    included
.iter()
.copied()
.rfind(|n| measure::day_part(&rows[*n].data_date) <= end.as_str())
.ok_or_else(|| format!("No update has a data date on or before {end}."))?
                } else {
                    included
.iter()
.copied()
.find(|n| docs[*n].input.activities.iter().any(|a| &a.id == end && a.status == "completed"))
.ok_or_else(|| format!("{end} is not complete in any update, so no window can end at it."))?
                };
                bounds.push(at);
            }
            bounds.sort_unstable();
            bounds.dedup();
            if bounds.len() < 2 {
                return Err("The chosen ends fall on the first update; choose a later date or milestone.".into());
            }
            Ok(bounds.windows(2).map(|p| (p[0], p[1])).collect())
        }
        other => Err(format!("The windows are consecutive or chosen, not {other:?}.")),
    }
}

#[derive(Default)]
struct Cumulative {
    minutes: i64,
    days: f64,
    first_finish: Option<String>,
}

struct Plan<'a> {
    request: &'a Request,
    id: String,
    from: usize,
    to: usize,
    rows: &'a [UpdateRow],
    docs: &'a [&'a ProjectDocument],
}

fn add(x: &Amount, y: &Amount) -> Amount {
    Amount { minutes: x.minutes + y.minutes, days: ((x.days + y.days) * 100.0).round() / 100.0, calendar_days: x.calendar_days + y.calendar_days }
}

fn measure_window(plan: &Plan<'_>, va: Option<&CalcView>, vb: Option<&CalcView>, recalculating: bool, cumulative: &mut Cumulative) -> Result<Window> {
    let (ra, rb) = (&plan.rows[plan.from], &plan.rows[plan.to]);
    let (a, b) = (plan.docs[plan.from], plan.docs[plan.to]);
    let measure = Measure::new(plan.request.settings.unit, plan.request.settings.calendar.as_deref(), a, b)?;
    let mut window = Window {
        id: plan.id.clone(),
        from_update: ra.label.clone(),
        to_update: rb.label.clone(),
        from_data_date: ra.data_date.clone(),
        to_data_date: rb.data_date.clone(),
        calendar: measure.used(),
        finish_at_start: None,
        finish_at_end: None,
        movement: None,
        direction: Direction::Unchanged,
        cumulative: None,
        half_step_finish: None,
        progress_effect: None,
        revision_effect: None,
        split_adds_up: None,
        milestones: vec![],
        driving_activity: None,
        path_moved: false,
        path_moved_reason: None,
        path_basis: None,
        driving_path_start: vec![],
        driving_path_end: vec![],
        near_path: vec![],
        progress: vec![],
        progress_summary: ProgressSummary::default(),
        revisions: vec![],
        revision_counts: RevisionCounts::default(),
        schedules: vec![],
        note: plan.request.notes.iter().find(|(id, _)| *id == plan.id).map(|(_, n)| n.clone()),
        problems: vec![],
    };
    let (Some(va), Some(vb)) = (va, vb) else {
        for r in [ra, rb] {
            if let Some(p) = &r.problem {
                window.problems.push(format!("{} could not be calculated: {p}.", r.label));
            }
        }
        if window.problems.is_empty() {
            window.problems.push("An update of this window has no calculation to measure.".into());
        }
        return Ok(window);
    };
    window.path_basis = Some(vb.path_basis);
    window.finish_at_start = va.finish.clone();
    window.finish_at_end = vb.finish.clone();
    let mut half_view: Option<CalcView> = None;
    let mut built = None;
    if plan.request.settings.half_step && recalculating {
        match half_step::run(a, b) {
            Ok((v, bt)) => {
                half_view = Some(v);
                built = Some(bt);
            }
            Err(e) => window.problems.push(format!("The half-step could not be calculated: {e}.")),
        }
    }
    window.half_step_finish = half_view.as_ref().and_then(|v| v.finish.clone());
    if let (Some(fa), Some(fb)) = (&window.finish_at_start, &window.finish_at_end) {
        let movement = measure.amount(fa, fb)?;
        window.direction = match movement.minutes.cmp(&0) {
            std::cmp::Ordering::Greater => Direction::Later,
            std::cmp::Ordering::Less => Direction::Earlier,
            std::cmp::Ordering::Equal => Direction::Unchanged,
        };
        cumulative.minutes += movement.minutes;
        cumulative.days += movement.minutes as f64 / measure.per_day as f64;
        let first = cumulative.first_finish.get_or_insert_with(|| fa.clone()).clone();
        window.cumulative = Some(Amount {
            minutes: cumulative.minutes,
            days: (cumulative.days * 100.0).round() / 100.0,
            calendar_days: (measure::parse_day(fb)? - measure::parse_day(&first)?).num_days(),
        });
        if let Some(hf) = &window.half_step_finish {
            let progress = measure.amount(fa, hf)?;
            let revision = measure.amount(hf, fb)?;
            window.split_adds_up = Some(progress.minutes + revision.minutes == movement.minutes);
            window.progress_effect = Some(progress);
            window.revision_effect = Some(revision);
        }
        window.movement = Some(movement);
    } else {
        window.problems.push("An update of this window has no project finish to measure.".into());
    }
    for id in &plan.request.settings.milestones {
        let (fa, fb) = (va.acts.get(id).and_then(|c| c.finish.clone()), vb.acts.get(id).and_then(|c| c.finish.clone()));
        window.milestones.push(MilestoneMovement {
            activity_id: id.clone(),
            name: b.activity_names.get(id).or_else(|| a.activity_names.get(id)).cloned().unwrap_or_default(),
            moved: match (&fa, &fb) {
                (Some(x), Some(y)) => measure.amount(x, y).ok(),
                _ => None,
            },
            finish_at_start: fa,
            finish_at_end: fb,
        });
    }
    // The driving paths.
    let start_path = paths::ordered(va);
    let end_path = paths::ordered(vb);
    let ctx = paths::Ctx { a, b, va, vb, measure: &measure, to_label: &rb.label };
    window.driving_path_start = ctx.start_rows(&start_path);
    window.driving_path_end = ctx.end_rows(&end_path);
    window.near_path = ctx.near(plan.request.settings.near_days);
    if let Some(m) = &window.movement {
        window.driving_activity = ctx.driving_activity(&end_path, m.minutes);
    }
    let (moved, reason) = paths::path_moved(&start_path, &end_path, a);
    window.path_moved = moved;
    window.path_moved_reason = reason;
    // Progress and revisions.
    let (rows, summary) = progress::rows(a, b, va, vb, &measure);
    window.progress = rows;
    window.progress_summary = summary;
    match revisions::rows(a, b, vb, half_view.as_ref(), &measure) {
        Ok((rows, counts)) => {
            window.revisions = rows;
            window.revision_counts = counts;
        }
        Err(e) => window.problems.push(format!("The revisions could not be listed: {e}.")),
    }
    if plan.request.settings.half_step && recalculating {
        window.schedules = half_step::schedules(
            &ra.label,
            &rb.label,
            &ra.data_date,
            &rb.data_date,
            window.finish_at_start.as_deref(),
            window.half_step_finish.as_deref(),
            window.finish_at_end.as_deref(),
            built.as_ref(),
);
    }
    Ok(window)
}

fn summarize(rows: &[UpdateRow], windows: &[Window]) -> Summary {
    let mut s = Summary { updates: rows.iter().filter(|r| r.included).count(), windows: windows.len(), ..Default::default() };
    s.first_finish = windows.first().and_then(|w| w.finish_at_start.clone());
    s.last_finish = windows.last().and_then(|w| w.finish_at_end.clone());
    s.total_movement = windows.iter().rev().find_map(|w| w.cumulative);
    let sum = |pick: fn(&Window) -> Option<Amount>| windows.iter().filter_map(pick).reduce(|x, y| add(&x, &y));
    s.total_progress_effect = sum(|w| w.progress_effect);
    s.total_revision_effect = sum(|w| w.revision_effect);
    let mut largest = 0;
    for w in windows {
        if w.path_moved {
            s.path_moved_in.push(w.id.clone());
        }
        match w.direction {
            Direction::Later => s.windows_later += 1,
            Direction::Earlier => s.windows_earlier += 1,
            Direction::Unchanged => s.windows_unchanged += 1,
        }
        if let Some(m) = &w.movement
            && m.minutes.abs() > largest
        {
            largest = m.minutes.abs();
            s.largest_window = Some(w.id.clone());
        }
    }
    s.warnings = rows.iter().map(|r| r.warnings).sum();
    s.differences = rows.iter().map(|r| r.differences).sum();
    s
}

#[cfg(test)]
mod series_tests {
    use super::{refusals, project_ids_note, SeriesItem};

    fn item(name: &str, id: &str, date: &str, acts: &[&str]) -> SeriesItem {
        SeriesItem { name: name.into(), project_id: id.into(), data_date: date.into(), activities: acts.iter().map(|a| (*a).to_owned()).collect() }
    }

    #[test]
    fn monthly_updates_saved_under_new_project_ids_are_one_series() {
        // The real-series case: each monthly update is a project of its own ID, with the same activities.
        let items = [
            item("S13", "10840-202511", "2025-11-01 08:00", &["A1", "A2", "A3", "A4"]),
            item("S14", "10840-202512", "2025-12-01 08:00", &["A1", "A2", "A3", "A4", "A5"]),
            item("S15", "10840-202601", "2026-01-05 08:00", &["A1", "A2", "A3", "A5"]),
        ];
        assert_eq!(refusals(&items), vec![None, None, None]);
        assert!(project_ids_note(&items).is_some_and(|n| n.contains("10840-202511") && n.contains("one project")));
    }

    #[test]
    fn an_update_of_other_activities_or_a_repeated_data_date_is_refused() {
        let items = [
            item("UP1", "P", "2027-01-04 08:00", &["A1", "A2", "A3", "A4"]),
            item("Other", "Q", "2027-02-01 08:00", &["B1", "B2", "B3", "A1"]),
            item("UP2", "P", "2027-02-01 08:00", &["A1", "A2", "A3", "A4"]),
            item("UP2 copy", "P", "2027-02-01 08:00", &["A1", "A2", "A3", "A4"]),
        ];
        let r = refusals(&items);
        assert!(r[0].is_none());
        assert!(r[1].as_deref().is_some_and(|m| m.contains("looks like another project") && m.contains("25%")), "{r:?}");
        assert!(r[2].is_none(), "the next update of the series is compared with the last one kept: {r:?}");
        assert!(r[3].as_deref().is_some_and(|m| m.contains("same data date")), "{r:?}");
        assert!(project_ids_note(&[items[0].clone_item(), items[2].clone_item()]).is_none());
    }

    impl SeriesItem {
        fn clone_item(&self) -> SeriesItem {
            SeriesItem { name: self.name.clone(), project_id: self.project_id.clone(), data_date: self.data_date.clone(), activities: self.activities.clone() }
        }
    }
}