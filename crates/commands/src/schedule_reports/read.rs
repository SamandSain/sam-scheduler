//! What every report reads: the project as saved with its current calculation, the project baseline, the default calendar's
//! working days, Schedule Health's marks and the recorded submissions. Nothing here writes.
use super::{BaselineUsed, Header};
use crate::Result;
use super::Group;
use chrono::{Duration, NaiveDate};
use sam_domain::{
    baselines::BaselineSlot,
    schedule::Calendar,
    work_time::parse_minutes,
    workspace::{CalculatedSchedule, ProjectDocument, ProjectState},
};
use std::collections::BTreeMap;
use std::path::Path;

const LONGEST: &str = "sam_longest_path_v1";
const DRIVING_FLAG: &str = "sam_driving_path_v1";
const FILE_FLAG: &str = "driving_path_flag";

/// One activity as the reports read it.
#[derive(Clone, Debug)]
pub(super) struct Act {
    pub id: String,
    pub name: String,
    pub wbs: String,
    pub ty: String,
    pub status: String,
    /// "YYYY-MM-DD HH:MM": the actual start, else the calculated early start.
    pub start: String,
    pub finish: String,
    /// The early start of the last Schedule (for an activity under way, where it remains to start, not its actual
    /// start); the start when there is none. The longest path's order uses it.
    pub remaining_start: String,
    /// Total float in minutes; none for a completed activity or one without float.
    pub total_float: Option<i64>,
    pub on_path: bool,
    pub remaining_minutes: i64,
    /// 0 to 100.
    pub percent: f64,
}

impl Act {
    pub fn completed(&self) -> bool {
        self.status == "completed"
    }
    pub fn milestone(&self) -> bool {
        self.ty == "start_milestone" || self.ty == "finish_milestone"
    }
    /// A task or milestone: not a WBS summary and not level of effort.
    pub fn ordinary(&self) -> bool {
        self.ty != "wbs_summary" && self.ty != "level_of_effort"
    }
}

/// One calculated update (the project, or its baseline).
pub(super) struct View {
    pub acts: Vec<Act>,
    pub finish: Option<String>,
}

impl View {
    pub fn get(&self, id: &str) -> Option<&Act> {
        self.acts.iter().find(|a| a.id == id)
    }
}

fn text(v: &str) -> Option<String> {
    let v = v.trim();
    (!v.is_empty()).then(|| v.to_owned())
}

pub(super) fn view_of(doc: &ProjectDocument, calc: &CalculatedSchedule) -> View {
    let results: BTreeMap<&str, &BTreeMap<String, String>> = calc.activities.iter().map(|r| (r.key.activity.as_str(), &r.values)).collect();
    let membership = |key: &str| {
        let flags: Vec<Option<bool>> = doc
.input
.activities
.iter()
.map(|a| {
                results.get(a.id.as_str()).and_then(|v| v.get(key)).map(String::as_str).and_then(|v| match v {
                    "Y" => Some(true),
                    "N" => Some(false),
                    _ => None,
                })
            })
.collect();
        (!flags.is_empty() && flags.iter().all(Option::is_some)).then(|| flags.into_iter().map(|f| f == Some(true)).collect::<Vec<bool>>())
    };
    let flags = membership(LONGEST).or_else(|| membership(DRIVING_FLAG)).or_else(|| membership(FILE_FLAG));
    let mut acts = vec![];
    for (i, a) in doc.input.activities.iter().enumerate() {
        let values = results.get(a.id.as_str());
        let get = |k: &str| values.and_then(|v| v.get(k)).and_then(|v| text(v));
        let completed = a.status == "completed";
        let start = a.actual_start.as_deref().and_then(text).or_else(|| get("early_start_date")).unwrap_or_default();
        let remaining_start = get("early_start_date").unwrap_or_else(|| start.clone());
        let finish = a.actual_finish.as_deref().and_then(text).or_else(|| get("early_end_date")).or_else(|| get("act_end_date")).unwrap_or_default();
        let total_float = if completed { None } else { get("total_float_hr_cnt").and_then(|v| parse_minutes(&v).ok()) };
        let on_path = match &flags {
            Some(f) => f[i],
            None => !completed && total_float.is_some_and(|t| t <= 0),
        };
        let remaining_minutes = if completed { 0 } else { i64::from(a.remaining_duration_hours.unwrap_or(a.duration_hours).minutes()) };
        let percent = sam_domain::percent_complete::activity_percent(a).ok().flatten().and_then(|p| p.parse::<f64>().ok()).unwrap_or(0.0).clamp(0.0, 100.0);
        acts.push(Act {
            id: a.id.clone(),
            name: doc.activity_names.get(&a.id).cloned().unwrap_or_default(),
            wbs: a.wbs.clone(),
            ty: a.activity_type.clone(),
            status: a.status.clone(),
            start,
            finish,
            remaining_start,
            total_float,
            on_path,
            remaining_minutes,
            percent: if completed { 100.0 } else { percent },
        });
    }
    let finish = calc.project_finish_v1.clone().and_then(|f| text(&f)).or_else(|| acts.iter().filter(|a| a.ordinary() && !a.finish.is_empty()).map(|a| a.finish.clone()).max());
    View { acts, finish }
}

/// The baseline a report measures against.
pub(super) struct Base {
    pub used: BaselineUsed,
    pub view: View,
    pub document: ProjectDocument,
    pub calculation: CalculatedSchedule,
}

pub(super) struct Ctx<'a> {
    pub doc: &'a ProjectDocument,
    pub calendar: &'a Calendar,
    pub per_day: i64,
    pub now: View,
    pub base: Option<Base>,
    /// The workspace file: Health's marks and the recorded submissions are read from its database when `records` is none.
    pub workspace: Option<&'a Path>,
    /// Where the project's records (Health's marks, the recorded submissions) are read from when they are not the local
    /// workspace's: a shared project's server records.
    pub records: Option<&'a crate::shared_records::RecordStore>,
}

pub(super) fn day(s: &str) -> &str {
    s.get(..10).unwrap_or(s)
}

pub(super) fn clip(s: &str) -> &str {
    s.get(..16).unwrap_or(s)
}

pub(super) fn parse_day(s: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(day(s), "%Y-%m-%d").map_err(|_| format!("The date \"{s}\" is not a day written YYYY-MM-DD."))
}

/// "03-May-27".
pub(super) fn show(s: &str) -> String {
    parse_day(s).map(|d| d.format("%d-%b-%y").to_string()).unwrap_or_else(|_| s.to_owned())
}

/// A date as `show` writes it, with the schedulers' "A" when it is an actual date ("05-Apr-27 A"), as the Activities
/// table writes it.
pub(super) fn show_actual(s: &str, actual: bool) -> String {
    let shown = show(s);
    if actual && !shown.is_empty() { format!("{shown} A") } else { shown }
}

/// `show` and `show_actual` for a printed page: the month in the language SAM speaks. The report's data keeps the English one.
pub(super) fn said(s: &str) -> String {
    sam_lang::day(show(s))
}
pub(super) fn said_actual(s: &str, actual: bool) -> String {
    let shown = said(s);
    if actual && !shown.is_empty() { format!("{shown} A") } else { shown }
}

/// Whether an activity of this status has an actual start (in progress or complete).
pub(super) fn started(status: &str) -> bool {
    status == "in_progress" || status == "completed"
}

/// Days as the screens write them: "-5d", "+3d", "0d", "-2.5d".
pub(super) fn days_text(d: f64) -> String {
    let r = (d * 10.0).round() / 10.0;
    if r == 0.0 {
        "0d".into()
    } else if r.fract() == 0.0 {
        format!("{:+}d", r as i64)
    } else {
        format!("{r:+.1}d")
    }
}

/// A length in days without a sign: "12d".
pub(super) fn length_text(d: f64) -> String {
    let r = (d * 10.0).round() / 10.0;
    if r.fract() == 0.0 { format!("{}d", r as i64) } else { format!("{r:.1}d") }
}

pub(super) fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

impl<'a> Ctx<'a> {
    /// The activities of the longest path in path order (see `crate::path_order`).
    pub fn in_path_order<'b>(&self, acts: Vec<&'b Act>) -> Vec<&'b Act> {
        let items: Vec<crate::path_order::PathItem> = acts
.iter()
.map(|a| crate::path_order::PathItem { id: a.id.clone(), remaining_start: a.remaining_start.clone(), finish: a.finish.clone() })
.collect();
        crate::path_order::order_path(&items, &self.doc.input.relationships).into_iter().map(|i| acts[i]).collect()
    }

    pub fn new(state: &'a ProjectState, workspace: Option<&'a Path>, records: Option<&'a crate::shared_records::RecordStore>, want_base: bool) -> Result<Self> {
        let doc = &state.document;
        let calc = state
.calculation
.as_ref()
.filter(|c| crate::current(doc, c).unwrap_or(false))
.ok_or("The project has no current calculation. Schedule it (Tools > Schedule) and run the report again.")?;
        let calendar = &doc.input.calendar;
        let minutes = i64::from(calendar.hours_per_day.minutes());
        let per_day = if minutes > 0 { minutes } else { 8 * 60 };
        let now = view_of(doc, calc);
        let mut base = None;
        if want_base && let Some(id) = state.baseline_assignments.get(&BaselineSlot::Project) {
            let stored = state.baselines.get(id).ok_or("The project baseline is missing from the project.")?;
            let content = crate::baselines::dated_content(stored.read(id, &doc.input.project.id)?)?;
            let calculation = content.calculation.ok_or("The project baseline has no calculated dates, so there is nothing to measure against.")?;
            base = Some(Base { used: BaselineUsed { name: content.name.clone(), date: day(&content.document.input.project.data_date).to_owned() }, view: view_of(&content.document, &calculation), document: content.document, calculation });
        }
        Ok(Self { doc, calendar, per_day, now, base, workspace, records })
    }

    pub fn data_date(&self) -> &str {
        &self.doc.input.project.data_date
    }

    pub fn header(&self, title: &str) -> Header {
        Header {
            title: title.to_owned(),
            project_id: self.doc.input.project.id.clone(),
            project_name: self.doc.name.clone(),
            data_date: day(self.data_date()).to_owned(),
            period: None,
            baseline: self.base.as_ref().map(|b| b.used.clone()),
            calendar: self.calendar.id.clone(),
            hours_per_day: round2(self.per_day as f64 / 60.0),
        }
    }

    /// Working days from `from` to `to` of the default calendar; negative when `to` is earlier.
    pub fn working_days(&self, from: &str, to: &str) -> Result<f64> {
        let minutes = sam_engine::compat::working_minutes_between(self.calendar, clip(from), clip(to))?;
        Ok(round2(minutes as f64 / self.per_day as f64))
    }

    pub fn days_of(&self, minutes: i64) -> f64 {
        round2(minutes as f64 / self.per_day as f64)
    }

    /// The days of `from..=to` the default calendar works.
    pub fn working_day_list(&self, from: NaiveDate, to: NaiveDate) -> Result<Vec<NaiveDate>> {
        let mut out = vec![];
        let mut d = from;
        while d <= to {
            let a = format!("{} 00:00", d.format("%Y-%m-%d"));
            let b = format!("{} 00:00", (d + Duration::days(1)).format("%Y-%m-%d"));
            if sam_engine::compat::working_minutes_between(self.calendar, &a, &b)? > 0 {
                out.push(d);
            }
            d += Duration::days(1);
        }
        Ok(out)
    }

    pub fn wbs_label(&self, id: &str) -> (String, String) {
        (id.to_owned(), self.doc.wbs_names.get(id).cloned().unwrap_or_default())
    }

    /// The position of a WBS in the project's own WBS list, for ordering bands as the project does.
    pub fn wbs_rank(&self, id: &str) -> usize {
        self.doc.input.wbs.iter().position(|w| w.id == id).unwrap_or(usize::MAX)
    }
}

/// Rows (each with its WBS id) as WBS groups in the project's own WBS order, or one unnamed group. The rows keep their
/// order inside a group.
pub(super) fn group_rows<T>(ctx: &Ctx, rows: Vec<(String, T)>, grouped: bool) -> Vec<Group<T>> {
    if !grouped {
        return vec![Group { wbs_code: String::new(), wbs_name: String::new(), rows: rows.into_iter().map(|(_, r)| r).collect() }];
    }
    let mut groups: Vec<(String, Vec<T>)> = vec![];
    for (wbs, row) in rows {
        match groups.iter_mut().find(|g| g.0 == wbs) {
            Some(g) => g.1.push(row),
            None => groups.push((wbs, vec![row])),
        }
    }
    groups.sort_by_key(|g| ctx.wbs_rank(&g.0));
    groups
.into_iter()
.map(|(wbs, rows)| {
            let (wbs_code, wbs_name) = ctx.wbs_label(&wbs);
            Group { wbs_code, wbs_name, rows }
        })
.collect()
}

/// The records a report reads: the shared project's when it has them, else the local workspace's own database.
fn store_of(workspace: Option<&Path>, records: Option<&crate::shared_records::RecordStore>) -> Option<crate::shared_records::RecordStore> {
    records.cloned().or_else(|| workspace.map(crate::shared_records::RecordStore::local))
}

/// Schedule Health's marks: (check, subject, reason). A missing or unreadable record gives none; the second value says
/// whether the record was read.
pub(super) fn deliberate_marks(workspace: Option<&Path>, records: Option<&crate::shared_records::RecordStore>, project_id: &str) -> (Vec<(String, String, String)>, bool) {
    use crate::shared_records::{Kind, MARKS_NAME};
    let Some(store) = store_of(workspace, records) else { return (vec![], false) };
    let Ok(Some(stored)) = store.records(project_id).read(Kind::HealthMarks, MARKS_NAME) else { return (vec![], false) };
    marks_of(&stored.body)
}

fn marks_of(value: &serde_json::Value) -> (Vec<(String, String, String)>, bool) {
    if let Some(v) = value.get("version").and_then(|v| v.as_i64()) && v != 1 {
        return (vec![], false);
    }
    // The file Schedule Health writes (schedule_health::marks): {"version": 1, "project":..., "marks": [{"check": 5,
    // "subject": {"kind": "activity", "activity": "M200"}, "reason":..., "by":..., "at":...}]}. A relationship's mark
    // names no single activity, so it is not one of this report's rows. The check's number becomes its name, which the
    // report matches by keyword (1 Logic for open ends, 5 Hard constraints for constraints) (0.4 end-of-build fix: the
    // first reader looked for text fields the file does not have and found nothing).
    let mut out = Vec::new();
    for item in value.get("marks").and_then(|m| m.as_array()).into_iter().flatten() {
        let check = match item.get("check").and_then(|c| c.as_u64()) {
            Some(1) => "Logic",
            Some(2) => "Leads",
            Some(3) => "Lags",
            Some(4) => "Relationship types",
            Some(5) => "Hard constraints",
            Some(6) => "High float",
            Some(7) => "Negative float",
            Some(8) => "High duration",
            Some(9) => "Invalid dates",
            Some(10) => "Resources",
            Some(11) => "Missed activities",
            Some(14) => "Baseline execution index",
            _ => "",
        };
        let subject = item.get("subject");
        let activity = subject.filter(|s| s.get("kind").and_then(|k| k.as_str()) == Some("activity")).and_then(|s| s.get("activity")).and_then(|a| a.as_str());
        let reason = item.get("reason").and_then(|r| r.as_str()).unwrap_or("");
        if let Some(activity) = activity
            && !reason.trim().is_empty()
        {
            out.push((check.to_owned(), activity.to_owned(), reason.to_owned()));
        }
    }
    (out, true)
}

/// The last recorded submission's data date (YYYY-MM-DD) and the pack it came from, from the project's submission
/// records (the local workspace's database, or a shared project's server records).
pub(super) fn last_submission(workspace: Option<&Path>, records: Option<&crate::shared_records::RecordStore>, project_id: &str) -> Option<(String, String)> {
    use crate::shared_records::Kind;
    let store = store_of(workspace, records)?;
    let mut best: Option<(String, String)> = None;
    for stored in store.records(project_id).list(Kind::Submission).ok()? {
        consider_submission(&stored.body, &stored.name, &mut best);
    }
    best
}

fn consider_submission(value: &serde_json::Value, pack: &str, best: &mut Option<(String, String)>) {
    if value.get("version").and_then(|v| v.as_i64()).is_some_and(|v| v != 1) {
        return;
    }
    let Some(date) = value.get("data_date").and_then(|d| d.as_str()) else { return };
    if parse_day(date).is_err() {
        return;
    }
    let date = day(date).to_owned();
    if best.as_ref().is_none_or(|(b, _)| date > *b) {
        *best = Some((date, pack.to_owned()));
    }
}
