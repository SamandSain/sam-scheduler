//! UN/CEFACT project schedule and cost report (EXCHANGE-010): a SAM project's schedule written as a
//! `CostScheduleReportDocument` XML file, and a structural checker for any such file. Built to SAM's own
//! specification from the field map in release 22 "UN/CEFACT Import/Export Data Map Guide" (export
//! section); the UN/CEFACT schema itself is not retained, so the namespace, wrapper element names and code
//! values are SAM's choices. No parity is claimed. See the project documentation.
use crate::xml::CompatXmlDocument;
use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};
use sam_domain::{
    assignments::ResourceAssignment,
    schedule::{Activity, Calendar, DatedCalendarOverride, Hours, SignedHours},
    workspace::{CalculatedSchedule, ProjectDocument, ResourceType},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

type Result<T> = std::result::Result<T, String>;

/// SAM's namespace for the document (the UN/CEFACT schema namespace is not retained).
pub const NAMESPACE: &str = "urn:sam-scheduler:uncefact:cost-schedule-report:1";
const ROOT: &str = "CostScheduleReportDocument";

/// What the guide marks "To be entered in the template": the planner supplies it (a JSON file); SAM keeps no
/// place for it, so nothing is guessed. Every field is optional and an absent field is not written.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Template {
    pub submission_date_time: Option<String>,
    pub description: Option<String>,
    pub security_type_code: Option<String>,
    pub schedule_type_code: Option<String>,
    pub base_period_start: Option<String>,
    pub base_period_end: Option<String>,
    pub owner_name: Option<String>,
    pub owner_business_type_code: Option<String>,
    pub owner_id: Option<String>,
    pub owner_job_title: Option<String>,
    pub owner_person_name: Option<String>,
    pub owner_telephone: Option<String>,
    pub owner_uri: Option<String>,
    pub owner_address: Option<String>,
    pub owner_location_name: Option<String>,
    pub project_description: Option<String>,
    pub reporting_period_start: Option<String>,
    pub reporting_period_end: Option<String>,
}
impl Template {
    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        let t: Self = serde_json::from_slice(bytes).map_err(|e| format!("UN/CEFACT template file: {e}"))?;
        for (name, v) in [
            ("submission_date_time", &t.submission_date_time),
            ("base_period_start", &t.base_period_start),
            ("base_period_end", &t.base_period_end),
            ("reporting_period_start", &t.reporting_period_start),
            ("reporting_period_end", &t.reporting_period_end),
        ] {
            if let Some(text) = v {
                dt(text).map_err(|e| format!("UN/CEFACT template {name}: {e}"))?;
            }
        }
        Ok(t)
    }
}

/// A frozen baseline: its document and, when it was scheduled, its calculated dates.
pub struct BaselineInput<'a> {
    pub document: &'a ProjectDocument,
    pub calculation: Option<&'a CalculatedSchedule>,
}
pub struct Request<'a> {
    pub document: &'a ProjectDocument,
    /// The current calculation of the project (the caller checks it is current).
    pub calculation: Option<&'a CalculatedSchedule>,
    pub baseline: Option<BaselineInput<'a>>,
    /// The CreationDateTime ("Calculated"): the caller supplies the moment, `yyyy-mm-dd hh:mm`.
    pub created_at: &'a str,
    pub template: &'a Template,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub rows: BTreeMap<String, usize>,
    pub notices: Vec<String>,
    pub bytes: usize,
    pub sha256: String,
}
pub struct Export {
    pub bytes: Vec<u8>,
    pub report: Report,
}
#[derive(Debug, Serialize)]
pub struct Summary {
    pub rows: BTreeMap<String, usize>,
}

// ---------------------------------------------------------------------------------------------
// Dates, calendars, numbers
// ---------------------------------------------------------------------------------------------

fn dt(text: &str) -> Result<NaiveDateTime> {
    let parsed = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M")
.ok()
.or_else(|| NaiveDate::parse_from_str(text, "%Y-%m-%d").ok().and_then(|d| d.and_hms_opt(0, 0, 0)));
    parsed.ok_or_else(|| format!("Invalid date {text:?} (use yyyy-mm-dd or yyyy-mm-dd hh:mm)"))
}
fn opt_dt(text: &Option<String>) -> Result<Option<NaiveDateTime>> {
    match text.as_deref() {
        Some(t) if !t.is_empty() => dt(t).map(Some),
        _ => Ok(None),
    }
}
fn iso(d: NaiveDateTime) -> String {
    d.format("%Y-%m-%dT%H:%M:%S").to_string()
}
fn hours_text(minutes: i64) -> String {
    let h = minutes as f64 / 60.0;
    let r = (h * 10_000.0).round() / 10_000.0;
    if r.fract() == 0.0 {
        format!("{}", r as i64)
    } else {
        format!("{r}").trim_end_matches('0').to_owned()
    }
}
fn val<'a>(values: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    values.get(key).map(String::as_str).filter(|s| !s.is_empty())
}
fn signed_minutes(text: &str) -> Result<i64> {
    SignedHours::parse(text).map(|h| i64::from(h.minutes()))
}

type Shifts = Vec<(i64, i64)>;
struct Cal {
    week: [Shifts; 7],
    exceptions: BTreeMap<NaiveDate, Shifts>,
}
fn minute_of(text: &str) -> Result<i64> {
    let bad = || format!("Invalid work interval time {text:?}");
    let (h, m) = text.split_once(':').ok_or_else(bad)?;
    let (h, m): (i64, i64) = (h.parse().map_err(|_| bad())?, m.parse().map_err(|_| bad())?);
    if !(0..=24).contains(&h) || !(0..60).contains(&m) {
        return Err(bad());
    }
    Ok(h * 60 + m)
}
fn shifts_of(list: &[[String; 2]]) -> Result<Shifts> {
    list.iter().map(|[a, b]| Ok((minute_of(a)?, minute_of(b)?))).collect()
}
impl Cal {
    fn new(c: &Calendar) -> Result<Self> {
        let base = shifts_of(&c.work_intervals)?;
        let mut week: [Shifts; 7] = Default::default();
        for weekday in 1..=7u32 {
            if c.working_weekdays.contains(&weekday) {
                week[(weekday - 1) as usize] = match c.weekday_intervals.get(&weekday) {
                    Some(list) => shifts_of(list)?,
                    None => base.clone(),
                };
            }
        }
        let mut exceptions = BTreeMap::new();
        for value in &c.exceptions {
            let item = DatedCalendarOverride::read(value)
.map_err(|_| format!("Calendar {}: an unrecognized exception is retained; the UN/CEFACT export is blocked", c.id))?;
            let day = NaiveDate::parse_from_str(&item.date, "%Y-%m-%d").map_err(|_| format!("Calendar {}: invalid exception date {:?}", c.id, item.date))?;
            exceptions.insert(day, shifts_of(&item.work_intervals)?);
        }
        Ok(Self { week, exceptions })
    }
    fn shifts(&self, day: NaiveDate) -> &[(i64, i64)] {
        match self.exceptions.get(&day) {
            Some(s) => s,
            None => &self.week[day.weekday().num_days_from_monday() as usize],
        }
    }
    /// Working minutes from `from` to `to` on this calendar (0 when `to` is not later).
    fn work(&self, from: NaiveDateTime, to: NaiveDateTime) -> Result<i64> {
        if to <= from {
            return Ok(0);
        }
        if (to.date() - from.date()).num_days() > 40_000 {
            return Err("A calendar span is longer than 40000 days".into());
        }
        let (mut total, mut day) = (0, from.date());
        loop {
            let low = if day == from.date() { i64::from(from.hour()) * 60 + i64::from(from.minute()) } else { 0 };
            let high = if day == to.date() { i64::from(to.hour()) * 60 + i64::from(to.minute()) } else { 1440 };
            for &(a, b) in self.shifts(day) {
                let (lo, hi) = (a.max(low), b.min(high));
                if hi > lo {
                    total += hi - lo;
                }
            }
            if day >= to.date() {
                break;
            }
            day = day.succ_opt().ok_or("Calendar date overflow")?;
        }
        Ok(total)
    }
}

// ---------------------------------------------------------------------------------------------
// XML writer
// ---------------------------------------------------------------------------------------------

struct W {
    out: String,
    depth: usize,
    rows: BTreeMap<String, usize>,
}
fn esc(text: &str) -> String {
    let mut s = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => s.push_str("&amp;"),
            '<' => s.push_str("&lt;"),
            '>' => s.push_str("&gt;"),
            '"' => s.push_str("&quot;"),
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => s.push(' '),
            c => s.push(c),
        }
    }
    s
}
impl W {
    fn pad(&mut self) {
        for _ in 0..self.depth {
            self.out.push_str("  ");
        }
    }
    fn open(&mut self, name: &str) {
        self.pad();
        self.out.push_str(&format!("<{name}>\n"));
        self.depth += 1;
    }
    fn close(&mut self, name: &str) {
        self.depth -= 1;
        self.pad();
        self.out.push_str(&format!("</{name}>\n"));
    }
    fn leaf(&mut self, name: &str, text: &str) {
        self.pad();
        self.out.push_str(&format!("<{name}>{}</{name}>\n", esc(text)));
    }
    fn leaf_opt(&mut self, name: &str, text: Option<&str>) {
        if let Some(t) = text.filter(|t| !t.is_empty()) {
            self.leaf(name, t);
        }
    }
    /// A duration written in hours (UN/ECE unit code HUR).
    fn hours(&mut self, name: &str, minutes: i64) {
        self.pad();
        self.out.push_str(&format!("<{name} unitCode=\"HUR\">{}</{name}>\n", hours_text(minutes)));
    }
    fn count(&mut self, key: &str) {
        *self.rows.entry(key.to_owned()).or_default() += 1;
    }
    fn period(&mut self, wrapper: &str, start: Option<NaiveDateTime>, end: Option<NaiveDateTime>, description: Option<&str>) {
        if start.is_none() && end.is_none() {
            return;
        }
        self.open(wrapper);
        if let Some(s) = start {
            self.leaf("StartDateTime", &iso(s));
        }
        if let Some(e) = end {
            self.leaf("EndDateTime", &iso(e));
        }
        self.leaf_opt("Description", description);
        self.close(wrapper);
    }
}

fn constraint_type(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "sam_mandatory_start_v1" => "MANDATORY_START",
        "sam_mandatory_finish_v1" => "MANDATORY_FINISH",
        "sam_as_late_as_possible_v1" => "AS_LATE_AS_POSSIBLE",
        "sam_start_on_v1" => "START_ON",
        "sam_finish_on_v1" => "FINISH_ON",
        "sam_start_on_or_after_v1" => "START_ON_OR_AFTER",
        "sam_start_on_or_before_v1" => "START_ON_OR_BEFORE",
        "sam_finish_on_or_after_v1" => "FINISH_ON_OR_AFTER",
        "sam_finish_on_or_before_v1" => "FINISH_ON_OR_BEFORE",
        _ => return None,
    })
}
fn percent(actual: i64, remaining: i64) -> f64 {
    if actual + remaining <= 0 { 0.0 } else { 100.0 * actual as f64 / (actual + remaining) as f64 }
}
fn percent_text(x: f64) -> String {
    let r = (x * 100.0).round() / 100.0;
    if r.fract() == 0.0 { format!("{}", r as i64) } else { format!("{r}") }
}
fn name_or(text: Option<&String>, fallback: &str) -> String {
    match text.map(|t| t.trim()) {
        Some(t) if !t.is_empty() => t.to_owned(),
        _ => fallback.to_owned(),
    }
}

struct Row {
    start: NaiveDateTime,
    finish: NaiveDateTime,
    early: (NaiveDateTime, NaiveDateTime),
    tf_min: i64,
    ff_min: i64,
    critical: bool,
    actual_start: Option<NaiveDateTime>,
    actual_finish: Option<NaiveDateTime>,
    remaining_min: i64,
    actual_min: i64,
    completed: bool,
    baseline: Option<(NaiveDateTime, NaiveDateTime, i64)>,
}

/// Write the report for the project and check it with `validate` before returning it.
pub fn export(req: &Request) -> Result<Export> {
    let doc = req.document;
    let calc = req.calculation.ok_or("Schedule the project before the UN/CEFACT export; the report carries calculated dates")?;
    let project = &doc.input.project;
    let data_date = dt(&project.data_date)?;
    if doc.input.activities.is_empty() {
        return Err("The project has no activities to report".into());
    }
    let created = dt(req.created_at)?;
    let mut notices: Vec<String> = Vec::new();
    let results: HashMap<&str, &BTreeMap<String, String>> =
        calc.activities.iter().filter(|r| r.key.project == project.id).map(|r| (r.key.activity.as_str(), &r.values)).collect();
    let cals: HashMap<&str, Cal> = doc.input.calendars().map(|c| Ok((c.id.as_str(), Cal::new(c)?))).collect::<Result<_>>()?;
    let primary = cals.get(doc.input.calendar.id.as_str()).ok_or("The project's primary calendar is missing")?;
    let _ = primary;

    let base_view = req.baseline.as_ref().map(|b| {
        let acts: HashMap<&str, &Activity> = b.document.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
        let res: HashMap<&str, &BTreeMap<String, String>> =
            b.calculation.map(|c| c.activities.iter().map(|r| (r.key.activity.as_str(), &r.values)).collect()).unwrap_or_default();
        (acts, res)
    });
    if req.baseline.is_none() {
        notices.push("No project baseline is assigned: baseline periods and durations are omitted.".into());
    }

    // Per-activity figures.
    let mut rows: HashMap<&str, Row> = HashMap::new();
    let mut baseline_missing = 0usize;
    for a in &doc.input.activities {
        let cal = cals.get(a.calendar.as_str()).ok_or_else(|| format!("Activity {} uses calendar {}, which the project does not hold", a.id, a.calendar))?;
        let r = results.get(a.id.as_str()).ok_or_else(|| format!("No calculated dates for activity {}; schedule again before the UN/CEFACT export", a.id))?;
        let completed = a.status == "completed";
        let (a_start, a_finish) = (opt_dt(&a.actual_start)?, opt_dt(&a.actual_finish)?);
        let pick = |k: &str| val(r, k).map(dt).transpose();
        let (es, ef) = (pick("early_start_date")?, pick("early_end_date")?);
        let start = a_start.or(es).ok_or_else(|| format!("Activity {} has no start date", a.id))?;
        let finish = a_finish.or(ef).ok_or_else(|| format!("Activity {} has no finish date", a.id))?;
        let early = (es.unwrap_or(start), ef.unwrap_or(finish));
        let tf_min = val(r, "total_float_hr_cnt").map(signed_minutes).transpose()?.unwrap_or(0);
        let ff_min = val(r, "free_float_hr_cnt").map(signed_minutes).transpose()?.unwrap_or(0);
        let remaining_min = if completed {
            0
        } else if let Some(t) = val(r, "remain_drtn_hr_cnt") {
            signed_minutes(t)?
        } else {
            i64::from(a.remaining_duration_hours.unwrap_or(a.duration_hours).minutes())
        };
        let critical = !completed
            && if doc.settings.critical_method == "longest_path" {
                val(r, "sam_longest_path_v1") == Some("Y")
            } else {
                tf_min <= i64::from(doc.settings.critical_threshold_hours) * 60
            };
        let actual_min = match a_start {
            None => 0,
            Some(s) => cal.work(s, a_finish.unwrap_or(if completed { finish } else { data_date }).max(s))?,
        };
        let baseline = match &base_view {
            None => None,
            Some((acts, res)) => {
                let found = acts.get(a.id.as_str()).and_then(|b| {
                    let br = res.get(a.id.as_str());
                    let s = opt_dt(&b.actual_start).ok().flatten().or_else(|| br.and_then(|r| val(r, "early_start_date")).and_then(|t| dt(t).ok()));
                    let f = opt_dt(&b.actual_finish).ok().flatten().or_else(|| br.and_then(|r| val(r, "early_end_date")).and_then(|t| dt(t).ok()));
                    Some((s?, f?, i64::from(b.duration_hours.minutes())))
                });
                if found.is_none() {
                    baseline_missing += 1;
                }
                found
            }
        };
        rows.insert(a.id.as_str(), Row { start, finish, early, tf_min, ff_min, critical, actual_start: a_start, actual_finish: a_finish, remaining_min, actual_min, completed, baseline });
    }
    if baseline_missing > 0 {
        notices.push(format!("{baseline_missing} activities are not in the baseline (or it has no dates for them); their baseline periods are omitted."));
    }

    // WBS outline: depth first, siblings in the project's order.
    let wbs_ids: HashSet<&str> = doc.input.wbs.iter().map(|w| w.id.as_str()).collect();
    let mut kids: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut roots: Vec<&str> = Vec::new();
    for w in &doc.input.wbs {
        match w.parent.as_deref() {
            Some(p) if wbs_ids.contains(p) => kids.entry(p).or_default().push(w.id.as_str()),
            Some(p) => return Err(format!("WBS {} has parent {p}, which the project does not hold", w.id)),
            None => roots.push(w.id.as_str()),
        }
    }
    if roots.is_empty() {
        return Err("The project has no root WBS node".into());
    }
    for a in &doc.input.activities {
        if !wbs_ids.contains(a.wbs.as_str()) {
            return Err(format!("Activity {} is under WBS {}, which the project does not hold", a.id, a.wbs));
        }
    }
    // (id, parent, level, sequence, root)
    let mut outline: Vec<(&str, Option<&str>, usize, usize, &str)> = Vec::new();
    fn walk<'a>(
        node: &'a str,
        parent: Option<&'a str>,
        level: usize,
        seq: usize,
        root: &'a str,
        kids: &HashMap<&'a str, Vec<&'a str>>,
        out: &mut Vec<(&'a str, Option<&'a str>, usize, usize, &'a str)>,
) -> Result<()> {
        if level > 10_000 || out.iter().any(|o| o.0 == node) {
            return Err(format!("WBS {node} is part of a cycle"));
        }
        out.push((node, parent, level, seq, root));
        for (i, &k) in kids.get(node).into_iter().flatten().enumerate() {
            walk(k, Some(node), level + 1, i + 1, root, kids, out)?;
        }
        Ok(())
    }
    for (i, &r) in roots.iter().enumerate() {
        walk(r, None, 1, i + 1, r, &kids, &mut outline)?;
    }
    if outline.len() != doc.input.wbs.len() {
        return Err("Some WBS nodes are not reachable from a root (a parent cycle)".into());
    }

    let mut w = W { out: String::new(), depth: 0, rows: BTreeMap::new() };
    w.out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    w.out.push_str(&format!("<{ROOT} xmlns=\"{NAMESPACE}\">\n"));
    w.depth = 1;

    // CostScheduleReportDocument header.
    let t = req.template;
    w.leaf("CreationDateTime", &iso(created));
    w.leaf_opt("SubmissionDateTime", t.submission_date_time.as_deref().map(|s| dt(s).map(iso)).transpose()?.as_deref());
    w.leaf_opt("Description", t.description.as_deref());
    w.leaf_opt("SecurityTypeCode", t.security_type_code.as_deref());
    w.leaf_opt("ScheduleTypeCode", t.schedule_type_code.as_deref());
    if t.base_period_start.is_some() || t.base_period_end.is_some() {
        w.open("EffectiveBasePeriod");
        w.leaf_opt("StartDateTime", t.base_period_start.as_deref().map(|s| dt(s).map(iso)).transpose()?.as_deref());
        w.leaf_opt("EndDateTime", t.base_period_end.as_deref().map(|s| dt(s).map(iso)).transpose()?.as_deref());
        w.close("EffectiveBasePeriod");
    }
    let owner_set = [&t.owner_name, &t.owner_business_type_code, &t.owner_id, &t.owner_job_title, &t.owner_person_name, &t.owner_telephone, &t.owner_uri, &t.owner_address, &t.owner_location_name]
.iter()
.any(|v| v.as_deref().is_some_and(|s| !s.is_empty()));
    if owner_set {
        w.open("OwnerProjectParty");
        w.leaf_opt("Name", t.owner_name.as_deref());
        w.open("SpecifiedProjectOrganization");
        w.leaf_opt("BusinessTypeCode", t.owner_business_type_code.as_deref());
        w.leaf_opt("ID", t.owner_id.as_deref());
        if [&t.owner_job_title, &t.owner_person_name, &t.owner_telephone, &t.owner_uri].iter().any(|v| v.as_deref().is_some_and(|s| !s.is_empty())) {
            w.open("DesignatedProjectContact");
            w.leaf_opt("JobTitle", t.owner_job_title.as_deref());
            w.leaf_opt("PersonName", t.owner_person_name.as_deref());
            w.leaf_opt("TelephoneTelecommunicationCommunication", t.owner_telephone.as_deref());
            w.leaf_opt("URIInternetCommunication", t.owner_uri.as_deref());
            w.close("DesignatedProjectContact");
        }
        if t.owner_address.is_some() || t.owner_location_name.is_some() {
            w.open("ProjectLocation");
            w.leaf_opt("PostalUnstructuredAddress", t.owner_address.as_deref());
            w.leaf_opt("Name", t.owner_location_name.as_deref());
            w.close("ProjectLocation");
        }
        w.close("SpecifiedProjectOrganization");
        w.close("OwnerProjectParty");
    }

    // ReportedHierarchicalStructure: the WBS (OBS and activity code structures are not written).
    w.open("ReportedHierarchicalStructure");
    w.leaf("ID", "WBS");
    w.leaf("Name", "WBS");
    w.leaf("Description", "Work breakdown structure");
    w.leaf("TypeCode", "WBS");
    for &(id, parent, level, seq, root) in &outline {
        w.open("ComponentReportingDataNode");
        w.leaf("ID", id);
        w.leaf_opt("ParentNodeID", parent);
        w.leaf("Name", &name_or(doc.wbs_names.get(id), id));
        w.leaf("Description", &format!("{id} {}", name_or(doc.wbs_names.get(id), id)).trim().to_owned());
        w.leaf("HierarchicalLevelNumeric", &level.to_string());
        w.leaf("SequenceNumeric", &seq.to_string());
        w.open("SubordinateReportingDataNode");
        w.leaf("ID", id);
        w.leaf_opt("ParentNodeID", parent);
        w.leaf("DataStructureID", root);
        w.leaf("Name", &name_or(doc.wbs_names.get(id), id));
        w.leaf("Description", &format!("{id} {}", name_or(doc.wbs_names.get(id), id)).trim().to_owned());
        w.leaf("HierarchicalLevelNumeric", &level.to_string());
        w.leaf("SequenceNumeric", &seq.to_string());
        w.close("SubordinateReportingDataNode");
        w.close("ComponentReportingDataNode");
        w.count("ReportingDataNode");
    }
    w.close("ReportedHierarchicalStructure");

    // Project Resources (the directory, then any resource that is only assigned).
    let mut known: BTreeSet<String> = BTreeSet::new();
    let mut resource_kind: HashMap<String, ResourceType> = HashMap::new();
    let mut resource_name: HashMap<String, String> = HashMap::new();
    let cost_category = |t: ResourceType| match t {
        ResourceType::Labor => "LABOR",
        ResourceType::Material => "MATERIAL",
        ResourceType::Nonlabor => "NONLABOR",
    };
    for r in &doc.resource_directory {
        w.open("ProjectResource");
        w.leaf("ID", &r.id);
        w.leaf("Name", &name_or(Some(&r.name), &r.id));
        w.leaf("CostCategoryCode", cost_category(r.resource_type));
        if let Some(c) = &r.calendar_id {
            if !cals.contains_key(c.as_str()) {
                return Err(format!("Resource {} uses calendar {c}, which the project does not hold", r.id));
            }
            w.open("ScheduleProjectScheduleCalendar");
            w.leaf("ID", c);
            w.close("ScheduleProjectScheduleCalendar");
        }
        w.close("ProjectResource");
        w.count("ProjectResource");
        known.insert(r.id.clone());
        resource_kind.insert(r.id.clone(), r.resource_type);
        resource_name.insert(r.id.clone(), name_or(Some(&r.name), &r.id));
    }
    // Assignments are read first so an assigned-only resource is listed before the tasks.
    struct Assign {
        resource: String,
        planned: i64,
        remaining: i64,
        actual: Option<i64>,
    }
    let mut assigns: HashMap<&str, Vec<Assign>> = HashMap::new();
    let mut unread = 0usize;
    for a in &doc.input.activities {
        for v in &a.resources {
            if !ResourceAssignment::recognized(v) {
                unread += 1;
                continue;
            }
            let row = ResourceAssignment::read(v)?;
            let mins = |t: &str| Hours::parse(t).map(|h| i64::from(h.minutes()));
            assigns.entry(a.id.as_str()).or_default().push(Assign {
                planned: mins(&row.planned_units_hours)?,
                remaining: mins(&row.remaining_units_hours)?,
                actual: row.actual_units_hours.as_deref().map(mins).transpose()?,
                resource: row.resource_id,
            });
        }
    }
    let mut extra: BTreeSet<String> = BTreeSet::new();
    for list in assigns.values() {
        for x in list {
            if !known.contains(&x.resource) {
                extra.insert(x.resource.clone());
            }
        }
    }
    for id in &extra {
        w.open("ProjectResource");
        w.leaf("ID", id);
        w.leaf("Name", id);
        w.close("ProjectResource");
        w.count("ProjectResource");
        resource_name.insert(id.clone(), id.clone());
        notices.push(format!("Resource {id} is assigned but not in the resource directory; it is listed with its ID as the name."));
    }
    if unread > 0 {
        notices.push(format!("{unread} retained assignments SAM does not read are not exported."));
    }

    // Project Schedule Tasks, each holding its assignments.
    let (mut all_start, mut all_finish): (Option<NaiveDateTime>, Option<NaiveDateTime>) = (None, None);
    let (mut act_start, mut act_finish, mut all_done): (Option<NaiveDateTime>, Option<NaiveDateTime>, bool) = (None, None, true);
    let (mut base_start, mut base_finish): (Option<NaiveDateTime>, Option<NaiveDateTime>) = (None, None);
    for a in &doc.input.activities {
        let g = &rows[a.id.as_str()];
        all_start = Some(all_start.map_or(g.start, |x: NaiveDateTime| x.min(g.start)));
        all_finish = Some(all_finish.map_or(g.finish, |x: NaiveDateTime| x.max(g.finish)));
        if let Some(s) = g.actual_start {
            act_start = Some(act_start.map_or(s, |x: NaiveDateTime| x.min(s)));
        }
        if let Some(f) = g.actual_finish {
            act_finish = Some(act_finish.map_or(f, |x: NaiveDateTime| x.max(f)));
        }
        all_done &= g.completed;
        if let Some((bs, bf, _)) = g.baseline {
            base_start = Some(base_start.map_or(bs, |x: NaiveDateTime| x.min(bs)));
            base_finish = Some(base_finish.map_or(bf, |x: NaiveDateTime| x.max(bf)));
        }
        w.open("ProjectScheduleTask");
        w.leaf("ID", &a.id);
        w.leaf("Name", &name_or(doc.activity_names.get(&a.id), &a.id));
        w.leaf("Description", &name_or(doc.activity_names.get(&a.id), &a.id));
        w.leaf("DataNodeID", &a.wbs);
        let pct = if g.completed { 100.0 } else if g.actual_start.is_none() { 0.0 } else { percent(g.actual_min, g.remaining_min) };
        w.leaf("CalculatedCompletionPercent", &percent_text(pct));
        w.hours("FreeFloatDurationMeasure", g.ff_min);
        w.hours("TotalFloatDurationMeasure", g.tf_min);
        w.leaf("TypeCode", &a.activity_type);
        w.hours("TotalDurationMeasure", g.actual_min);
        w.hours("RemainingDurationMeasure", g.remaining_min);
        w.leaf("CriticalPathIndicator", if g.critical { "true" } else { "false" });
        w.hours("OriginalDurationMeasure", i64::from(a.duration_hours.minutes()));
        if let Some((_, _, bd)) = g.baseline {
            w.hours("BaselineDurationMeasure", bd);
        }
        w.leaf("ProjectID", &project.id);
        w.leaf("SourceID", &a.id);
        w.open("ScheduleProjectScheduleCalendar");
        w.leaf("ID", &a.calendar);
        w.close("ScheduleProjectScheduleCalendar");
        w.period("CurrentScheduledBasePeriod", Some(g.early.0), Some(g.early.1), Some("early"));
        w.period("ActualScheduledBasePeriod", g.actual_start, g.actual_finish, None);
        w.period("TargetScheduledBasePeriod", Some(g.start), Some(g.finish), None);
        if let Some(e) = opt_dt(&a.expected_finish)? {
            w.period("EstimatedScheduledBasePeriod", None, Some(e), None);
        }
        if let Some((bs, bf, _)) = g.baseline {
            w.period("BaselineScheduledBasePeriod", Some(bs), Some(bf), None);
            w.count("BaselinePeriod");
        }
        for c in &a.constraints {
            let kind = c.get("kind").and_then(serde_json::Value::as_str).unwrap_or_default();
            let ty = constraint_type(kind).ok_or_else(|| format!("Activity {}: an opaque constraint is retained; the UN/CEFACT export is blocked", a.id))?;
            w.open("LimitingScheduleTaskTimingConstraint");
            if ty != "AS_LATE_AS_POSSIBLE" {
                let date = c.get("date").and_then(serde_json::Value::as_str).ok_or_else(|| format!("Activity {}: a constraint has no date", a.id))?;
                w.leaf("LimitDateTime", &iso(dt(date)?));
            }
            w.leaf("TypeCode", ty);
            w.close("LimitingScheduleTaskTimingConstraint");
            w.count("TimingConstraint");
        }
        // Resource Assignment: one row per quantity (ACP actual, BCP budgeted, EST remaining).
        let mut merged: BTreeMap<&str, [Option<i64>; 3]> = BTreeMap::new();
        for x in assigns.get(a.id.as_str()).into_iter().flatten() {
            let e = merged.entry(x.resource.as_str()).or_insert([None; 3]);
            e[0] = Some(e[0].unwrap_or(0) + x.actual.unwrap_or(0)).filter(|_| x.actual.is_some() || e[0].is_some());
            e[1] = Some(e[1].unwrap_or(0) + x.planned);
            e[2] = Some(e[2].unwrap_or(0) + x.remaining);
        }
        for (res, q) in &merged {
            let kind = resource_kind.get(*res).copied().unwrap_or(ResourceType::Labor);
            let (quantity, measure) = if kind == ResourceType::Material { ("MaterialResourceQuantity", "UN") } else { ("HourResourceQuantity", "HR") };
            for (slot, code) in [(0usize, "ACP"), (1, "BCP"), (2, "EST")] {
                let Some(minutes) = q[slot] else { continue };
                w.open("ProjectResourceAssignment");
                w.leaf("ID", &format!("RA_{}_{}_{code}_{measure}", a.id, res));
                w.leaf("CostManagementCode", code);
                w.pad();
                w.out.push_str(&format!("<{quantity}>{}</{quantity}>\n", hours_text(minutes)));
                w.leaf("DurationBasedIndicator", "false");
                w.open("AllocatedProjectResource");
                w.leaf("ID", res);
                w.leaf("Name", resource_name.get(*res).map_or(*res, String::as_str));
                w.leaf("PlanMeasureTypeCode", measure);
                w.leaf_opt("CostCategoryCode", resource_kind.get(*res).map(|k| cost_category(*k)));
                let (s, f) = match code {
                    "ACP" => (g.actual_start, g.actual_finish),
                    "BCP" => (Some(g.start), Some(g.finish)),
                    _ => (Some(data_date.max(g.start)), Some(g.finish)),
                };
                if s.is_some() || f.is_some() {
                    w.open("AvailabilityProjectPeriod");
                    if let (Some(s), Some(f)) = (s, f) {
                        let cal = &cals[a.calendar.as_str()];
                        w.hours("DurationMeasure", cal.work(s, f)?);
                    }
                    if let Some(s) = s {
                        w.leaf("StartDateTime", &iso(s));
                    }
                    if let Some(f) = f {
                        w.leaf("EndDateTime", &iso(f));
                    }
                    w.close("AvailabilityProjectPeriod");
                }
                w.close("AllocatedProjectResource");
                w.open("ScheduleProjectScheduleCalendar");
                w.leaf("ID", &a.calendar);
                w.close("ScheduleProjectScheduleCalendar");
                w.close("ProjectResourceAssignment");
                w.count("ProjectResourceAssignment");
            }
        }
        w.close("ProjectScheduleTask");
        w.count("ProjectScheduleTask");
    }

    // Relationships.
    let by_id: HashMap<&str, &Activity> = doc.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    for (n, rel) in doc.input.relationships.iter().enumerate() {
        let (Some(p), Some(s)) = (by_id.get(rel.predecessor.as_str()), by_id.get(rel.successor.as_str())) else {
            return Err(format!("Relationship {} to {} names an activity the project does not hold", rel.predecessor, rel.successor));
        };
        if !matches!(rel.relationship_type.as_str(), "FS" | "SS" | "FF" | "SF") {
            return Err(format!("Relationship type {:?} is not FS, SS, FF or SF", rel.relationship_type));
        }
        w.open("ProjectScheduleRelationship");
        w.leaf("ID", &(n + 1).to_string());
        w.hours("LagTimeMeasure", i64::from(rel.lag_hours.minutes()));
        for (tag, act) in [("SuccessorSpecifiedProjectScheduleTask", s), ("PredecessorSpecificProjectScheduleTask", p)] {
            w.open(tag);
            w.leaf("ID", &act.id);
            w.leaf("ProjectID", &project.id);
            w.leaf("SourceID", &act.id);
            w.leaf("CriticalPathIndicator", if rows[act.id.as_str()].critical { "true" } else { "false" });
            w.close(tag);
        }
        w.leaf("TypeCode", &rel.relationship_type);
        w.open("LagTimeProjectScheduleCalendar");
        w.leaf("ID", &s.calendar);
        w.close("LagTimeProjectScheduleCalendar");
        w.close("ProjectScheduleRelationship");
        w.count("ProjectScheduleRelationship");
    }
    if !doc.interproject_relationships.is_empty() {
        notices.push(format!("{} relationships to other projects are not part of this single-project report.", doc.interproject_relationships.len()));
    }

    // Progress Monitored Contract (project level).
    w.open("ContainedProgressMonitoredProject");
    w.leaf("ID", &project.id);
    w.leaf("Name", &name_or(Some(&doc.name), &project.id));
    w.leaf_opt("Description", t.project_description.as_deref());
    w.period(
        "ReportingPlanProjectPeriod",
        t.reporting_period_start.as_deref().map(dt).transpose()?,
        t.reporting_period_end.as_deref().map(dt).transpose()?,
        None,
);
    w.period("EstimatedPlanProjectPeriod", Some(dt(&project.planned_start)?), all_finish, None);
    w.period("ActualPlanProjectPeriod", act_start, if all_done { act_finish } else { None }, None);
    w.period("BaselinePlanProjectPeriod", base_start, base_finish, None);
    let pc = &doc.input.calendar;
    w.open("BaselineProjectScheduleCalendar");
    w.leaf("ID", &pc.id);
    w.leaf("Name", &pc.id);
    for day in 1..=7u32 {
        if !pc.working_weekdays.contains(&day) {
            continue;
        }
        let list = pc.weekday_intervals.get(&day).unwrap_or(&pc.work_intervals);
        let minutes: i64 = shifts_of(list)?.iter().map(|(a, b)| (b - a).max(0)).sum();
        w.open("AssociatedProjectWorkShift");
        w.leaf("ID", "1");
        w.leaf("StartDayCode", &day.to_string());
        w.leaf("WorkDayCode", "1");
        w.open("EffectiveProjectPeriod");
        w.hours("DurationMeasure", minutes);
        w.close("EffectiveProjectPeriod");
        w.close("AssociatedProjectWorkShift");
        w.count("ProjectWorkShift");
    }
    let mut holidays: BTreeSet<String> = BTreeSet::new();
    for value in &pc.exceptions {
        let item = DatedCalendarOverride::read(value).map_err(|_| format!("Calendar {}: an unrecognized exception is retained; the UN/CEFACT export is blocked", pc.id))?;
        if item.work_intervals.is_empty() {
            holidays.insert(item.date);
        }
    }
    for d in &holidays {
        w.leaf("HolidayDate", d);
        w.count("HolidayDate");
    }
    w.close("BaselineProjectScheduleCalendar");
    w.close("ContainedProgressMonitoredProject");

    notices.push("Not written: OBS and activity code structures, user-defined fields, resource curves, cost amounts and project notebook topics.".into());
    w.depth = 0;
    w.out.push_str(&format!("</{ROOT}>\n"));
    let bytes = w.out.into_bytes();
    let summary = validate(&bytes).map_err(|e| format!("The report failed its own check: {e}"))?;
    // The checker counts the structural rows; the writer's own counts add the rest (holidays, baseline periods).
    let mut rows = summary.rows;
    for (k, v) in w.rows {
        rows.entry(k).or_insert(v);
    }
    let report = Report { rows, notices, bytes: bytes.len(), sha256: sam_domain::sha256(&bytes) };
    Ok(Export { bytes, report })
}

// ---------------------------------------------------------------------------------------------
// Checker
// ---------------------------------------------------------------------------------------------

/// Structural check of a report: root and namespace, required header, unique IDs, references that resolve,
/// well-formed dates, durations and codes. Reads nothing outside `bytes`.
pub fn validate(bytes: &[u8]) -> Result<Summary> {
    let doc = CompatXmlDocument::parse_any_root(bytes.to_vec())?;
    if doc.local_name(0) != ROOT || doc.namespace_of(0) != NAMESPACE {
        return Err(format!("Expected a {ROOT} root in namespace {NAMESPACE}"));
    }
    let named = |at: usize, name: &str| -> Vec<usize> { doc.kids(at).iter().copied().filter(|&k| doc.local_name(k) == name).collect() };
    let one = |at: usize, name: &str| -> Result<usize> {
        match named(at, name).as_slice() {
            [k] => Ok(*k),
            [] => Err(format!("{} has no {name}", doc.local_name(at))),
            _ => Err(format!("{} has more than one {name}", doc.local_name(at))),
        }
    };
    let text = |at: usize, name: &str| -> Result<String> {
        let k = one(at, name)?;
        let t = doc.text_of(k).trim().to_owned();
        if t.is_empty() { Err(format!("{name} is empty")) } else { Ok(t) }
    };
    let date_time = |s: &str, what: &str| -> Result<()> {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").map(|_| ()).map_err(|_| format!("{what} {s:?} is not a yyyy-mm-ddThh:mm:ss date and time"))
    };
    let measure = |s: &str, what: &str| -> Result<()> {
        s.parse::<f64>().ok().filter(|v| v.is_finite()).map(|_| ()).ok_or_else(|| format!("{what} {s:?} is not a number"))
    };
    let mut rows: BTreeMap<String, usize> = BTreeMap::new();
    let mut bump = |k: &str| *rows.entry(k.to_owned()).or_default() += 1;

    date_time(&text(0, "CreationDateTime")?, "CreationDateTime")?;
    for tag in ["SubmissionDateTime"] {
        for k in named(0, tag) {
            date_time(doc.text_of(k).trim(), tag)?;
        }
    }
    let structure = one(0, "ReportedHierarchicalStructure")?;
    let mut nodes: HashSet<String> = HashSet::new();
    let mut parents: Vec<(String, String)> = Vec::new();
    for n in named(structure, "ComponentReportingDataNode") {
        let id = text(n, "ID")?;
        if !nodes.insert(id.clone()) {
            return Err(format!("Duplicate reporting data node {id:?}"));
        }
        if let Some(p) = named(n, "ParentNodeID").first() {
            parents.push((id.clone(), doc.text_of(*p).trim().to_owned()));
        }
        for tag in ["HierarchicalLevelNumeric", "SequenceNumeric"] {
            let v = text(n, tag)?;
            v.parse::<u32>().map_err(|_| format!("{tag} {v:?} of node {id:?} is not a whole number"))?;
        }
        bump("ReportingDataNode");
    }
    if nodes.is_empty() {
        return Err("ReportedHierarchicalStructure has no nodes".into());
    }
    for (id, p) in &parents {
        if !nodes.contains(p) {
            return Err(format!("Node {id:?} names parent {p:?}, which is not in the structure"));
        }
    }
    let mut resources: HashSet<String> = HashSet::new();
    for r in named(0, "ProjectResource") {
        let id = text(r, "ID")?;
        if !resources.insert(id.clone()) {
            return Err(format!("Duplicate project resource {id:?}"));
        }
        text(r, "Name")?;
        bump("ProjectResource");
    }
    let mut tasks: HashSet<String> = HashSet::new();
    let mut assignment_ids: HashSet<String> = HashSet::new();
    let task_nodes = named(0, "ProjectScheduleTask");
    if task_nodes.is_empty() {
        return Err("The report has no ProjectScheduleTask".into());
    }
    for t in &task_nodes {
        let id = text(*t, "ID")?;
        if !tasks.insert(id.clone()) {
            return Err(format!("Duplicate task {id:?}"));
        }
        let node = text(*t, "DataNodeID")?;
        if !nodes.contains(&node) {
            return Err(format!("Task {id:?} names data node {node:?}, which is not in the structure"));
        }
        let pct = text(*t, "CalculatedCompletionPercent")?;
        match pct.parse::<f64>() {
            Ok(v) if (0.0..=100.0).contains(&v) => {}
            _ => return Err(format!("Task {id:?} completion percent {pct:?} is not between 0 and 100")),
        }
        for tag in ["FreeFloatDurationMeasure", "TotalFloatDurationMeasure", "TotalDurationMeasure", "RemainingDurationMeasure", "OriginalDurationMeasure"] {
            measure(&text(*t, tag)?, tag)?;
        }
        for tag in ["TotalDurationMeasure", "RemainingDurationMeasure", "OriginalDurationMeasure"] {
            if text(*t, tag)?.parse::<f64>().unwrap_or(0.0) < 0.0 {
                return Err(format!("Task {id:?} has a negative {tag}"));
            }
        }
        if !matches!(text(*t, "CriticalPathIndicator")?.as_str(), "true" | "false") {
            return Err(format!("Task {id:?} CriticalPathIndicator is not true or false"));
        }
        for tag in ["CurrentScheduledBasePeriod", "ActualScheduledBasePeriod", "TargetScheduledBasePeriod", "EstimatedScheduledBasePeriod", "BaselineScheduledBasePeriod"] {
            for p in named(*t, tag) {
                let (s, e) = (named(p, "StartDateTime"), named(p, "EndDateTime"));
                if let Some(&k) = s.first() {
                    date_time(doc.text_of(k).trim(), tag)?;
                }
                if let Some(&k) = e.first() {
                    date_time(doc.text_of(k).trim(), tag)?;
                }
                if let (Some(&s), Some(&e)) = (s.first(), e.first()) {
                    if doc.text_of(e).trim() < doc.text_of(s).trim() {
                        return Err(format!("Task {id:?} {tag} ends before it starts"));
                    }
                }
            }
        }
        for c in named(*t, "LimitingScheduleTaskTimingConstraint") {
            text(c, "TypeCode")?;
            for k in named(c, "LimitDateTime") {
                date_time(doc.text_of(k).trim(), "LimitDateTime")?;
            }
            bump("TimingConstraint");
        }
        for a in named(*t, "ProjectResourceAssignment") {
            let aid = text(a, "ID")?;
            if !assignment_ids.insert(aid.clone()) {
                return Err(format!("Duplicate assignment {aid:?}"));
            }
            if !matches!(text(a, "CostManagementCode")?.as_str(), "ACP" | "BCP" | "EST") {
                return Err(format!("Assignment {aid:?} CostManagementCode is not ACP, BCP or EST"));
            }
            let q = named(a, "HourResourceQuantity").into_iter().chain(named(a, "MaterialResourceQuantity")).collect::<Vec<_>>();
            let [q] = q.as_slice() else { return Err(format!("Assignment {aid:?} needs exactly one resource quantity")) };
            measure(doc.text_of(*q).trim(), "resource quantity")?;
            let res = one(a, "AllocatedProjectResource")?;
            let rid = text(res, "ID")?;
            if !resources.contains(&rid) {
                return Err(format!("Assignment {aid:?} names resource {rid:?}, which is not listed"));
            }
            bump("ProjectResourceAssignment");
        }
        bump("ProjectScheduleTask");
    }
    for r in named(0, "ProjectScheduleRelationship") {
        for tag in ["SuccessorSpecifiedProjectScheduleTask", "PredecessorSpecificProjectScheduleTask"] {
            let end = one(r, tag)?;
            let id = text(end, "ID")?;
            if !tasks.contains(&id) {
                return Err(format!("A relationship names task {id:?}, which is not in the report"));
            }
        }
        if !matches!(text(r, "TypeCode")?.as_str(), "FS" | "SS" | "FF" | "SF") {
            return Err("A relationship TypeCode is not FS, SS, FF or SF".into());
        }
        measure(&text(r, "LagTimeMeasure")?, "LagTimeMeasure")?;
        bump("ProjectScheduleRelationship");
    }
    let project = one(0, "ContainedProgressMonitoredProject")?;
    text(project, "ID")?;
    text(project, "Name")?;
    for tag in ["ReportingPlanProjectPeriod", "EstimatedPlanProjectPeriod", "ActualPlanProjectPeriod", "BaselinePlanProjectPeriod"] {
        for p in named(project, tag) {
            for k in doc.kids(p) {
                date_time(doc.text_of(*k).trim(), tag)?;
            }
        }
    }
    Ok(Summary { rows })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn document() -> (ProjectDocument, CalculatedSchedule) {
        let calendar = json!({
            "id": "STD", "working_weekdays": [1, 2, 3, 4, 5], "work_intervals": [["08:00", "12:00"], ["13:00", "17:00"]],
            "exceptions": [{"kind": "sam_dated_override_v1", "date": "2026-01-07", "work_intervals": []}],
            "hours_per_day": 8, "hours_per_week": 40, "hours_per_month": 172, "hours_per_year": 2000
        });
        let activity = |id: &str, kind: &str, hours: u32, status: &str, start: Option<&str>, finish: Option<&str>, constraints: Value, resources: Value| {
            json!({"id": id, "wbs": "W1.1", "type": kind, "calendar": "STD", "duration_hours": hours, "status": status,
                "duration_type": "fixed_duration", "percent_complete_type": "duration", "actual_start": start, "actual_finish": finish,
                "constraints": constraints, "resources": resources, "expected_finish": null})
        };
        let doc: ProjectDocument = serde_json::from_value(json!({
            "schema_version": 1, "name": "Demo",
            "input": {
                "case_id": "c", "origin": "test",
                "project": {"id": "P1", "planned_start": "2026-01-05 08:00", "data_date": "2026-01-06 08:00", "must_finish_by": null},
                "calendar": calendar,
                "wbs": [{"id": "W1", "parent": null}, {"id": "W1.1", "parent": "W1"}],
                "activities": [
                    activity("A1", "task_dependent", 16, "completed", Some("2026-01-05 08:00"), Some("2026-01-06 17:00"), json!([]), json!([])),
                    activity("A2", "task_dependent", 8, "not_started", None, None, json!([{"kind": "sam_start_on_or_after_v1", "date": "2026-01-08 08:00"}]),
                        json!([{"kind": "sam_resource_assignment_v1", "resource_id": "ENG", "planned_units_hours": "16", "remaining_units_hours": "8"}])),
                ],
                "relationships": [{"predecessor": "A1", "successor": "A2", "type": "FS", "lag_hours": 8}]
            },
            "settings": {
                "origin": "test", "ignore_external_relationships": false, "make_open_ended_critical": false, "use_expected_finish": false,
                "automatic_scheduling": true, "level_during_scheduling": false, "recalculate_assignment_costs": false, "progress_mode": "retained_logic",
                "start_to_start_lag_from": "early_start", "critical_method": "total_float", "critical_threshold_hours": 0, "float_end_date": "",
                "total_float_method": "finish", "lag_calendar": "successor", "multiple_float_paths": false, "default_project": "P1",
                "admin_use_assigned_calendar_conversions": false, "forecast_start_during_scheduling": false
            },
            "activity_names": {"A1": "Design", "A2": "Build"},
            "wbs_names": {"W1": "Site <works> & more", "W1.1": "Frame"},
            "resource_directory": []
        }))
.expect("fixture document");
        let calc: CalculatedSchedule = serde_json::from_value(json!({
            "input_sha256": "x", "settings_sha256": "x", "engine_source_sha256": "x", "profile": "test",
            "activities": [
                {"key": {"project": "P1", "activity": "A1"}, "values": {"early_start_date": "2026-01-05 08:00", "early_end_date": "2026-01-06 17:00", "total_float_hr_cnt": "0", "free_float_hr_cnt": "0", "remain_drtn_hr_cnt": "0"}},
                {"key": {"project": "P1", "activity": "A2"}, "values": {"early_start_date": "2026-01-08 08:00", "early_end_date": "2026-01-08 17:00", "total_float_hr_cnt": "16", "free_float_hr_cnt": "16", "remain_drtn_hr_cnt": "8"}}
            ]
        }))
.expect("fixture calculation");
        (doc, calc)
    }
    fn export_of(doc: &ProjectDocument, calc: &CalculatedSchedule) -> Result<Export> {
        let template = Template { owner_name: Some("Owner & Co".into()), ..Template::default() };
        export(&Request { document: doc, calculation: Some(calc), baseline: None, created_at: "2026-01-06 09:30", template: &template })
    }

    #[test]
    fn the_report_carries_the_structure_tasks_relationships_and_assignments() {
        let (doc, calc) = document();
        let out = export_of(&doc, &calc).expect("export");
        let rows = &out.report.rows;
        assert_eq!(rows["ReportingDataNode"], 2);
        assert_eq!(rows["ProjectScheduleTask"], 2);
        assert_eq!(rows["ProjectScheduleRelationship"], 1);
        assert_eq!(rows["ProjectResourceAssignment"], 2, "planned (BCP) and remaining (EST) for ENG");
        assert_eq!(rows["TimingConstraint"], 1);
        assert_eq!(rows["HolidayDate"], 1);
        assert_eq!(rows["ProjectResource"], 1, "ENG is listed because it is assigned");
        let text = String::from_utf8(out.bytes.clone()).expect("utf-8");
        assert!(text.contains("<CreationDateTime>2026-01-06T09:30:00</CreationDateTime>"));
        assert!(text.contains("Site &lt;works&gt; &amp; more"), "markup characters are escaped");
        assert!(text.contains("<ID>RA_A2_ENG_BCP_HR</ID>") && text.contains("<ID>RA_A2_ENG_EST_HR</ID>"));
        assert!(text.contains("<LagTimeMeasure unitCode=\"HUR\">8</LagTimeMeasure>"));
        assert!(text.contains("<CalculatedCompletionPercent>100</CalculatedCompletionPercent>"));
        assert!(text.contains("<CriticalPathIndicator>false</CriticalPathIndicator>"));
        assert_eq!(export_of(&doc, &calc).expect("again").bytes, out.bytes, "output is deterministic");
    }

    #[test]
    fn an_unscheduled_project_and_an_opaque_constraint_are_refused() {
        let (doc, calc) = document();
        let template = Template::default();
        let err = export(&Request { document: &doc, calculation: None, baseline: None, created_at: "2026-01-06 09:30", template: &template }).err().expect("refused");
        assert!(err.contains("Schedule the project"));
        let mut bad = doc.clone();
        bad.input.activities[1].constraints = vec![json!({"kind": "opaque"})];
        assert!(export_of(&bad, &calc).err().expect("refused").contains("opaque constraint"));
    }

    #[test]
    fn the_checker_rejects_a_broken_reference_a_duplicate_and_a_wrong_root() {
        let (doc, calc) = document();
        let text = String::from_utf8(export_of(&doc, &calc).expect("export").bytes).expect("utf-8");
        let dangling = text.replacen("<ID>A1</ID>\n      <ProjectID>", "<ID>ZZ</ID>\n      <ProjectID>", 1);
        assert!(validate(dangling.as_bytes()).is_err(), "a relationship to a missing task");
        let dup = text.replacen("<ID>A2</ID>\n    <Name>", "<ID>A1</ID>\n    <Name>", 1);
        assert!(validate(dup.as_bytes()).err().expect("duplicate").contains("Duplicate task"));
        let wrong = text.replace(ROOT, "SomethingElse");
        assert!(validate(wrong.as_bytes()).is_err());
        let late = text.replacen("<CreationDateTime>2026-01-06T09:30:00", "<CreationDateTime>6 Jan 2026", 1);
        assert!(validate(late.as_bytes()).is_err());
    }

    #[test]
    fn the_template_rejects_unknown_fields_and_bad_dates() {
        assert!(Template::from_json(br#"{"owner_nam": "x"}"#).is_err());
        assert!(Template::from_json(br#"{"submission_date_time": "yesterday"}"#).is_err());
        assert!(Template::from_json(br#"{"submission_date_time": "2026-02-01 10:00", "owner_name": "x"}"#).is_ok());
    }

    #[test]
    fn a_baseline_adds_baseline_periods_and_durations() {
        let (doc, calc) = document();
        let template = Template::default();
        let out = export(&Request {
            document: &doc,
            calculation: Some(&calc),
            baseline: Some(BaselineInput { document: &doc, calculation: Some(&calc) }),
            created_at: "2026-01-06 09:30",
            template: &template,
        })
.expect("export");
        assert_eq!(out.report.rows["BaselinePeriod"], 2);
        assert!(String::from_utf8(out.bytes).expect("utf-8").contains("<BaselineDurationMeasure unitCode=\"HUR\">16</BaselineDurationMeasure>"));
    }
}
