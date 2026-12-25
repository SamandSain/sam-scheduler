//! The Revisions tab: every non-progress change between two updates, from the stored-input comparison
//! (`sam_compare::project_changes`), each marked when it is on the later update's driving path.
use super::measure::{CalcView, Measure};
use super::report::{Amount, RevisionCounts, RevisionKind, RevisionRow};
use crate::Result;
use sam_compare::project_changes::{ChangeKind, compare_documents};
use sam_domain::workspace::ProjectDocument;

/// The activity fields a status update changes: progress, not revision.
const PROGRESS_FIELDS: &[&str] = &["status", "actual_start", "actual_finish", "remaining_duration_hours", "physical_percent_complete", "suspend_date", "resume_date"];
/// Entities that differ between any two files and say nothing about the plan.
const SKIPPED_ENTITIES: &[&str] = &["source_xer", "activity_provenance", "document"];

/// A stored value in plain words for the Revisions tab (the desktop walk showed a calendar's raw JSON and a bare lag):
/// hours carry their unit, an empty list is "None", a calendar's dated exception is "Holiday on 2027-02-02" or
/// "Working on 2027-02-02, 08:00-12:00", a code word is spaced ("start_on_or_after" reads "Start on or after").
fn show(field: Option<&str>, v: &Option<serde_json::Value>) -> Option<String> {
    v.as_ref().map(|v| words(field, v))
}

pub(crate) fn words(field: Option<&str>, v: &serde_json::Value) -> String {
    use serde_json::Value;
    match v {
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "Yes" } else { "No" }.into(),
        Value::Number(n) => {
            let text = n.as_f64().map(|f| if f.fract() == 0.0 { format!("{f:.0}") } else { format!("{f}") }).unwrap_or_else(|| n.to_string());
            if field.is_some_and(|f| f.ends_with("_hours")) { format!("{text}h") } else { text }
        }
        Value::String(s) => code_words(s),
        Value::Array(items) if items.is_empty() => "None".into(),
        Value::Array(items) => items.iter().map(|x| words(None, x)).collect::<Vec<_>>().join("; "),
        Value::Object(map) => {
            let text = |k: &str| map.get(k).and_then(Value::as_str).map(str::to_owned);
            if let Some(date) = text("date")
                && let Some(Value::Array(intervals)) = map.get("work_intervals")
            {
                if intervals.is_empty() {
                    return format!("Holiday on {date}");
                }
                let spans: Vec<String> = intervals.iter().filter_map(|i| i.as_array()).map(|p| p.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("-")).collect();
                return format!("Working on {date}, {}", spans.join(", "));
            }
            if let (Some(kind), Some(date)) = (text("type").or_else(|| text("kind")), text("date")) {
                return format!("{} {date}", constraint_word(&kind));
            }
            // An empty field inside a record is left out, not printed as "None" (an added activity read "Actual finish: None").
            map.iter().filter(|(k, x)| k.as_str() != "kind" && !x.is_null() && !matches!(x, Value::Array(items) if items.is_empty())).map(|(k, x)| format!("{}: {}", code_words(k), words(Some(k), x))).collect::<Vec<_>>().join(", ")
        }
    }
}

/// "start_on_or_after" reads "Start on or after"; any other text is kept as it is.
/// A field's name in words: "Lag" for lag_hours.
pub(crate) fn field_words(field: &str) -> String {
    let base = field.strip_suffix("_hours").unwrap_or(field);
    let text = match base {
        "duration" => "Duration".to_owned(),
        "remaining_duration" => "Remaining duration".to_owned(),
        "lag" => "Lag".to_owned(),
        "constraints" => "Constraint".to_owned(),
        "physical_percent_complete" => "Physical % complete".to_owned(),
        other => code_words(other),
    };
    text
}

/// A constraint's name as the windows write it; what SAM keeps without calculating it keeps its own name.
fn constraint_word(kind: &str) -> String {
    match kind {
        "sam_mandatory_start_v1" => "Mandatory Start".into(),
        "sam_mandatory_finish_v1" => "Mandatory Finish".into(),
        other => code_words(other),
    }
}

pub(crate) fn code_words(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
        let spaced = s.replace('_', " ");
        let mut chars = spaced.chars();
        chars.next().map(|first| first.to_ascii_uppercase().to_string() + chars.as_str()).unwrap_or_default()
    } else {
        s.to_owned()
    }
}

/// The later update as the earlier one names things, for the comparison only (in memory; the update is never written).
/// A series saved as one project per update (the real-series check) carries, besides its own project ID, WBS codes that
/// start with that ID ("10840-24207-202511.1.3" then "...202512.1.3") and new numbers for the same calendars ("Calendar
/// 41: Day Shift" then "Calendar 57: Day Shift"): read so, every activity's WBS and calendar looked revised.
pub(crate) fn as_earlier(a: &ProjectDocument, b: &ProjectDocument) -> ProjectDocument {
    let mut d = b.clone();
    let (pa, pb) = (a.input.project.id.clone(), b.input.project.id.clone());
    d.input.project.id = pa.clone();
    if pa != pb {
        let wbs = |s: &str| -> String {
            if s == pb || s.starts_with(&format!("{pb}.")) { format!("{pa}{}", &s[pb.len()..]) } else { s.to_owned() }
        };
        for w in &mut d.input.wbs {
            w.id = wbs(&w.id);
            if let Some(p) = w.parent.as_mut() {
                *p = wbs(p);
            }
        }
        for act in &mut d.input.activities {
            act.wbs = wbs(&act.wbs);
        }
        let rekey = |m: &std::collections::BTreeMap<String, String>| m.iter().map(|(k, v)| (wbs(k), v.clone())).collect();
        d.wbs_names = rekey(&d.wbs_names);
        d.wbs_categories = rekey(&d.wbs_categories);
        d.wbs_source_codes = rekey(&d.wbs_source_codes);
    }
    // The same calendar name is the same calendar.
    let name_of = |id: &str| id.split_once(": ").map_or_else(|| id.to_owned(), |(_, n)| n.to_owned());
    let earlier: std::collections::BTreeMap<String, String> =
        std::iter::once(&a.input.calendar).chain(&a.input.additional_calendars).map(|c| (name_of(&c.id), c.id.clone())).collect();
    let map: std::collections::BTreeMap<String, String> = std::iter::once(&d.input.calendar)
.chain(&d.input.additional_calendars)
.filter_map(|c| earlier.get(&name_of(&c.id)).filter(|e| **e != c.id).map(|e| (c.id.clone(), e.clone())))
.collect();
    if !map.is_empty() {
        let fix = |s: &mut String| {
            if let Some(e) = map.get(s.as_str()) {
                *s = e.clone();
            }
        };
        fix(&mut d.input.calendar.id);
        for c in &mut d.input.additional_calendars {
            fix(&mut c.id);
        }
        for act in &mut d.input.activities {
            fix(&mut act.calendar);
        }
    }
    d
}

fn plain(kind: RevisionKind, name: String, field: Option<String>, before: Option<String>, after: Option<String>) -> RevisionRow {
    RevisionRow { kind, activity_id: String::new(), name, related_activity_id: None, field, in_start: before, in_end: after, on_path: false, effect: None, effect_note: String::new() }
}

pub(super) fn rows(a: &ProjectDocument, b_in: &ProjectDocument, vb: &CalcView, half: Option<&CalcView>, measure: &Measure) -> Result<(Vec<RevisionRow>, RevisionCounts)> {
    // The updates of one series often carry project IDs of their own ("...-202511", "...-202512"): the comparison matches
    // records within a project, so the later update is compared under the earlier one's ID (in memory only), else every
    // activity read as deleted and added (the real-series check).
    let renamed = as_earlier(a, b_in);
    let b = &renamed;
    let report = compare_documents(a, b)?;
    let name = |id: &str| b.activity_names.get(id).or_else(|| a.activity_names.get(id)).cloned().unwrap_or_default();
    let status_b = |id: &str| b.input.activities.iter().find(|x| x.id == id).map(|x| x.status.clone());
    let on_end = |id: &str| vb.acts.get(id).is_some_and(|c| c.on_path);
    let effect = |id: &str| -> (Option<Amount>, String) {
        let (Some(h), Some(end)) = (half, vb.acts.get(id)) else { return (None, String::new()) };
        match (h.acts.get(id).and_then(|c| c.finish.as_deref()), end.finish.as_deref()) {
            (Some(x), Some(y)) => match measure.amount(x, y) {
                Ok(m) => (Some(m), "The activity's finish moved this much between the half-step and the later update.".into()),
                Err(_) => (None, String::new()),
            },
            _ => (None, String::new()),
        }
    };
    let mut out = vec![];
    for change in report.changes {
        let kind_name = change.entity.kind.as_str();
        if SKIPPED_ENTITIES.contains(&kind_name) {
            continue;
        }
        let field = change.field.clone();
        let (before, after) = (show(field.as_deref(), &change.before), show(field.as_deref(), &change.after));
        let ids = &change.entity.ids;
        let row = match kind_name {
            "activity" => {
                let id = ids.get(1).cloned().unwrap_or_default();
                let kind = match (&change.kind, field.as_deref()) {
                    (ChangeKind::Added, _) => RevisionKind::ActivityAdded,
                    (ChangeKind::Removed, _) => RevisionKind::ActivityDeleted,
                    (_, Some(f)) if PROGRESS_FIELDS.contains(&f) => {
                        // A not-started activity's remaining duration is a planning value, kept by the half-step.
                        if f == "remaining_duration_hours" && status_b(&id).as_deref() == Some("not_started") {
                            RevisionKind::Duration
                        } else {
                            continue;
                        }
                    }
                    (_, Some("duration_hours")) => RevisionKind::Duration,
                    (_, Some("constraints")) => RevisionKind::Constraint,
                    (_, Some("calendar")) => RevisionKind::Calendar,
                    (_, Some("wbs")) => RevisionKind::Wbs,
                    (_, Some("type")) => RevisionKind::ActivityType,
                    _ => RevisionKind::Other,
                };
                let on_path = kind != RevisionKind::ActivityDeleted && on_end(&id);
                let (effect, note) = if on_path { effect(&id) } else { (None, String::new()) };
                RevisionRow { kind, name: name(&id), activity_id: id, related_activity_id: None, field, in_start: before, in_end: after, on_path, effect, effect_note: note }
            }
            "relationship" => {
                let pred = ids.get(1).cloned().unwrap_or_default();
                let succ = ids.get(2).cloned().unwrap_or_default();
                let kind = if matches!(field.as_deref(), Some("lag_hours")) { RevisionKind::Lag } else { RevisionKind::Relationship };
                let on_path = on_end(&succ) && on_end(&pred);
                let (effect, note) = if on_path { effect(&succ) } else { (None, String::new()) };
                RevisionRow { kind, name: name(&succ), activity_id: succ, related_activity_id: Some(pred), field, in_start: before, in_end: after, on_path, effect, effect_note: note }
            }
            "calendar" | "additional_calendar" => plain(RevisionKind::Calendar, ids.first().cloned().unwrap_or_else(|| "Default calendar".into()), field, before, after),
            "wbs" => plain(RevisionKind::Wbs, ids.get(1).cloned().unwrap_or_default(), field, before, after),
            "settings" => plain(RevisionKind::Settings, "Schedule options".into(), field, before, after),
            "project" => {
                // The data date is the update's own and is not a revision.
                if matches!(field.as_deref(), Some("data_date")) {
                    continue;
                }
                plain(RevisionKind::Other, "Project".into(), field, before, after)
            }
            other => plain(RevisionKind::Other, other.to_owned(), field, before, after),
        };
        out.push(row);
    }
    out.sort_by(|x, y| y.on_path.cmp(&x.on_path).then_with(|| (x.kind as u8).cmp(&(y.kind as u8))).then_with(|| x.activity_id.cmp(&y.activity_id)));
    let mut counts = RevisionCounts { total: out.len(), ..Default::default() };
    for r in &out {
        match r.kind {
            RevisionKind::ActivityAdded => counts.added += 1,
            RevisionKind::ActivityDeleted => counts.deleted += 1,
            RevisionKind::Duration => counts.duration += 1,
            RevisionKind::Relationship | RevisionKind::Lag => counts.relationship += 1,
            RevisionKind::Constraint => counts.constraint += 1,
            RevisionKind::Calendar => counts.calendar += 1,
            _ => counts.other += 1,
        }
        if r.on_path {
            counts.on_path += 1;
        }
    }
    Ok((out, counts))
}
