//! Tracking layouts (CONTROLS-007): a read-only table built from a saved Tracking layout and the
//! project's stored summary (CONTROLS-011). Nothing here writes; the table is as current as the
//! stored summary, and `stale_reasons` repeats the summarization report's verdict.
use crate::{Result, Session, summaries};
use sam_domain::{
    summaries as sm,
    tracking_layout::{TrackingField, TrackingSubject},
};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct TrackingRow {
    pub id: String,
    pub name: String,
    /// WBS level (root is 1) for a WBS table, else 1.
    pub depth: u8,
    pub cells: Vec<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct TrackingReport {
    pub layout: String,
    pub subject: TrackingSubject,
    /// The stored summary's period ("totals", "week",... or "financial_period:<calendar>").
    pub period: String,
    pub data_date: Option<String>,
    pub current: bool,
    pub stale_reasons: Vec<String>,
    /// Column titles after the ID and Name columns.
    pub columns: Vec<String>,
    pub rows: Vec<TrackingRow>,
    pub notes: Vec<String>,
}

fn count(v: &Value, key: &str) -> Option<u64> {
    v.get("activities")?.get(key)?.as_u64()
}
fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_owned()
}
fn hours_text(minutes: i64) -> String {
    if minutes % 60 == 0 {
        return (minutes / 60).to_string();
    }
    let t = format!("{:.2}", minutes as f64 / 60.0);
    t.trim_end_matches('0').trim_end_matches('.').to_owned()
}
fn scalar(v: &Value) -> String {
    match v {
        Value::Null => "n/a".into(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}
fn percent(v: &Value) -> String {
    match (count(v, "completed"), count(v, "total")) {
        (Some(c), Some(t)) if t > 0 => {
            let tenths = c * 1000 / t;
            format!("{}.{}%", tenths / 10, tenths % 10)
        }
        _ => String::new(),
    }
}

/// One cell of a Project or WBS row (`v` is the summary row's values object).
pub fn cell(field: TrackingField, v: &Value) -> String {
    let n = |key: &str| count(v, key).map(|c| c.to_string()).unwrap_or_default();
    let date = |key: &str| text(v, key);
    let minutes = |key: &str| v.get(key).and_then(Value::as_i64).map(hours_text).unwrap_or_default();
    match field {
        TrackingField::ActivityCount => n("total"),
        TrackingField::NotStarted => n("not_started"),
        TrackingField::InProgress => n("in_progress"),
        TrackingField::Completed => n("completed"),
        TrackingField::PercentComplete => percent(v),
        TrackingField::Start => date("start"),
        TrackingField::Finish => date("finish"),
        TrackingField::ActualStart => date("actual_start"),
        TrackingField::ActualFinish => date("actual_finish"),
        TrackingField::LowestTotalFloat => text(v, "lowest_total_float_hours"),
        TrackingField::PlannedDuration => minutes("planned_duration_sum_minutes"),
        TrackingField::RemainingDuration => minutes("remaining_duration_sum_minutes"),
        TrackingField::LaborHours => v.get("labor_hours").map(|h| scalar(h.get("planned").unwrap_or(h))).unwrap_or_default(),
        TrackingField::NonlaborHours => v.get("nonlabor_hours").map(|h| scalar(h.get("planned").unwrap_or(h))).unwrap_or_default(),
    }
}

/// Sort key of a displayed cell: numbers by value, anything else as text, blanks always last.
fn key(cell: &str) -> Option<(Option<f64>, String)> {
    if cell.is_empty() || cell == "n/a" {
        return None;
    }
    let num = cell.trim_end_matches('%').parse::<f64>().ok();
    Some((num, cell.to_owned()))
}

fn period_cells(row: &Value, buckets: &[Value]) -> Vec<String> {
    let series = |kind: &str, which: &str| -> Vec<String> {
        row.get("spreads")
.and_then(|s| s.get(kind))
.and_then(|k| k.get(which))
.and_then(Value::as_array)
.map(|a| a.iter().map(|t| t.as_str().unwrap_or("").to_owned()).collect())
.unwrap_or_default()
    };
    let (lp, lr, np, nr) = (series("labor", "planned"), series("labor", "remaining"), series("nonlabor", "planned"), series("nonlabor", "remaining"));
    let at = |v: &Vec<String>, i: usize| v.get(i).cloned().unwrap_or_default();
    let mut out = vec![];
    for i in 0..buckets.len() {
        out.push(at(&lp, i));
        out.push(at(&lr, i));
        out.push(at(&np, i));
        out.push(at(&nr, i));
    }
    out
}

fn bucket_label(b: &Value) -> String {
    b.get("label").and_then(Value::as_str).unwrap_or("period").to_owned()
}

/// The table of one saved Tracking layout.
pub fn report(s: &Session, layout_name: &str) -> Result<TrackingReport> {
    let layout = s
.state()
.activity_layouts
.saved
.get(layout_name)
.ok_or_else(|| format!("There is no saved layout named {layout_name:?}"))?;
    layout.validate()?;
    let t = &layout.tracking;
    let subject = t.subject.ok_or_else(|| format!("The layout {layout_name:?} is not a Tracking layout (it has no Tracking settings)"))?;
    let stored = sm::edit_state(&s.state().summaries)?
.ok_or("This project has no stored summary. Summarize the project first; a Tracking layout reads the stored summary")?;
    let status = summaries::report(s)?;
    let current = status.get("current").and_then(Value::as_bool).unwrap_or(false);
    let stale_reasons: Vec<String> = status
.get("stale_reasons")
.and_then(Value::as_array)
.map(|a| a.iter().filter_map(|r| r.as_str().map(str::to_owned)).collect())
.unwrap_or_default();
    let values = &stored.values;
    let buckets: Vec<Value> = if t.period_columns { values.get("buckets").and_then(Value::as_array).cloned().unwrap_or_default() } else { vec![] };
    let mut notes = vec![];
    if t.period_columns && buckets.is_empty() {
        notes.push("Period columns were asked for but the stored summary has no periods; summarize by week, month, quarter, year or financial period".into());
    }
    let mut columns: Vec<String> = vec![];
    let fields = t.shown_fields();
    let mut rows: Vec<TrackingRow> = vec![];
    let push_periods = |columns: &mut Vec<String>| {
        for b in &buckets {
            let l = bucket_label(b);
            for what in ["Labor planned", "Labor remaining", "Nonlabor planned", "Nonlabor remaining"] {
                columns.push(format!("{l}: {what} (h)"));
            }
        }
    };
    match subject {
        TrackingSubject::Project => {
            let p = values.get("project").ok_or("The stored summary has no project row")?;
            columns.extend(fields.iter().map(|f| f.label().to_owned()));
            push_periods(&mut columns);
            let mut cells: Vec<String> = fields.iter().map(|f| cell(*f, p)).collect();
            cells.extend(period_cells(p, &buckets));
            rows.push(TrackingRow { id: text(values, "project_id"), name: text(values, "project_name"), depth: 1, cells });
        }
        TrackingSubject::Wbs => {
            columns.extend(fields.iter().map(|f| f.label().to_owned()));
            push_periods(&mut columns);
            let list = values.get("wbs").and_then(Value::as_array).cloned().unwrap_or_default();
            // Tree order: children follow their parent in document order.
            let id_of = |r: &Value| text(r, "wbs_id");
            let mut children: BTreeMap<String, Vec<usize>> = BTreeMap::new();
            let ids: Vec<String> = list.iter().map(id_of).collect();
            let mut roots = vec![];
            for (i, r) in list.iter().enumerate() {
                match r.get("parent").and_then(Value::as_str) {
                    Some(p) if ids.iter().any(|x| x == p) => children.entry(p.to_owned()).or_default().push(i),
                    _ => roots.push(i),
                }
            }
            let mut order: Vec<(usize, u8)> = vec![];
            let mut stack: Vec<(usize, u8)> = roots.iter().rev().map(|i| (*i, 1)).collect();
            while let Some((i, depth)) = stack.pop() {
                order.push((i, depth));
                if let Some(kids) = children.get(&ids[i]) {
                    for k in kids.iter().rev() {
                        stack.push((*k, depth.saturating_add(1)));
                    }
                }
            }
            for (i, depth) in order {
                let r = &list[i];
                let v = r.get("values").cloned().unwrap_or(Value::Null);
                if t.wbs_depth.is_some_and(|d| depth > d) {
                    continue;
                }
                let finished = count(&v, "total").is_some_and(|total| total > 0 && count(&v, "completed") == Some(total));
                if t.hide_finished && finished {
                    continue;
                }
                let mut cells: Vec<String> = fields.iter().map(|f| cell(*f, &v)).collect();
                let wrapped = serde_json::json!({"spreads": v.get("spreads").cloned().unwrap_or(Value::Null)});
                cells.extend(period_cells(&wrapped, &buckets));
                rows.push(TrackingRow { id: id_of(r), name: text(r, "name"), depth, cells });
            }
            if let Some(sort) = t.sort {
                let col = fields.iter().position(|f| *f == sort.field).unwrap_or(0);
                rows.sort_by(|a, b| {
                    let (ka, kb) = (key(&a.cells[col]), key(&b.cells[col]));
                    match (ka, kb) {
                        (None, None) => std::cmp::Ordering::Equal,
                        (None, Some(_)) => std::cmp::Ordering::Greater,
                        (Some(_), None) => std::cmp::Ordering::Less,
                        (Some(x), Some(y)) => {
                            let o = match (x.0, y.0) {
                                (Some(p), Some(q)) => p.partial_cmp(&q).unwrap_or(std::cmp::Ordering::Equal),
                                _ => x.1.cmp(&y.1),
                            };
                            if sort.descending { o.reverse() } else { o }
                        }
                    }
                });
                notes.push("Sorted rows are listed flat; the WBS level is still shown in each row".into());
            }
        }
        TrackingSubject::Resources => {
            columns.extend(["Type", "Assignments", "Planned Hours"].map(String::from));
            push_periods(&mut columns);
            for r in values.get("resources").and_then(Value::as_array).into_iter().flatten() {
                let assignments = r.get("assignments").and_then(Value::as_u64);
                if t.hide_finished && assignments == Some(0) {
                    continue;
                }
                let kind = r.get("resource_type").map(|k| scalar(k)).unwrap_or_default();
                let hours = r.get("hours").map(|h| scalar(h.get("planned").unwrap_or(h))).unwrap_or_default();
                let mut cells = vec![kind, assignments.map(|a| a.to_string()).unwrap_or_default(), hours];
                cells.extend(period_cells(r, &buckets));
                rows.push(TrackingRow { id: text(r, "resource_id"), name: text(r, "name"), depth: 1, cells });
            }
        }
    }
    Ok(TrackingReport {
        layout: layout_name.into(),
        subject,
        period: stored.period.clone(),
        data_date: values.get("data_date").and_then(Value::as_str).map(str::to_owned),
        current,
        stale_reasons,
        columns,
        rows,
        notes,
    })
}

/// A plain-text table of the report, one line per row.
pub fn to_text(r: &TrackingReport) -> String {
    let mut out = format!(
        "Tracking layout {} ({}), summary period {}, data date {}{}\n",
        r.layout,
        r.subject.label(),
        r.period,
        r.data_date.as_deref().unwrap_or("none"),
        if r.current { "" } else { " (stored summary is stale: see reasons)" }
);
    for reason in &r.stale_reasons {
        out.push_str(&format!("  stale: {reason}\n"));
    }
    out.push_str(&format!("ID\tName\t{}\n", r.columns.join("\t")));
    for row in &r.rows {
        out.push_str(&format!("{}{}\t{}\t{}\n", "  ".repeat(usize::from(row.depth.saturating_sub(1))), row.id, row.name, row.cells.join("\t")));
    }
    for n in &r.notes {
        out.push_str(&format!("note: {n}\n"));
    }
    out
}

impl Session {
    /// Read-only: the table of the saved Tracking layout `name` from the stored summary.
    pub fn tracking_report(&self, name: &str) -> Result<TrackingReport> {
        report(self, name)
    }
    /// Names of the saved layouts that are Tracking layouts.
    pub fn tracking_layout_names(&self) -> Vec<String> {
        self.state().activity_layouts.saved.iter().filter(|(_, l)| l.tracking.is_tracking()).map(|(n, _)| n.clone()).collect()
    }
}
