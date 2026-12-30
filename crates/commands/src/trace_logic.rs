//! Trace Logic (INTERFACE-010): the predecessors and successors of one activity, level by level,
//! as the standard behaviour shows them in the bottom layout (View > Show on Bottom > Trace Logic).
//! draws each activity as a box with a red border when it is critical and a line for each
//! relationship; the Trace Logic Options dialog sets the "Number of predecessor levels" and the
//! "Number of successor levels". Read-only over the saved project: it never writes, and it reads
//! the last saved Schedule result for dates, float, criticality and driving relationships.
use crate::{Result, current};
use sam_domain::{schedule::Activity, work_time::parse_minutes, workspace::ProjectState};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The largest level count either way. The standard spin box range is not documented; SAM's bound keeps
/// a report readable and is recorded.
pub const MAX_LEVELS: u8 = 99;

/// Trace Logic Options (the standard behaviour: "Number of predecessor levels", "Number of successor levels").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options {
    pub predecessor_levels: u8,
    pub successor_levels: u8,
}
impl Default for Options {
    fn default() -> Self {
        Self { predecessor_levels: 1, successor_levels: 1 }
    }
}
impl Options {
    pub fn validate(&self) -> Result<()> {
        if self.predecessor_levels > MAX_LEVELS || self.successor_levels > MAX_LEVELS {
            return Err(format!("Trace Logic shows 0 to {MAX_LEVELS} levels each way").into());
        }
        Ok(())
    }
}

/// One activity box.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Node {
    pub id: String,
    pub name: String,
    /// 0 for the traced activity, -1, -2, … for predecessor levels and 1, 2, … for successor levels.
    /// An activity reached both ways keeps the level nearest the traced activity (predecessor side first).
    pub level: i32,
    pub status: String,
    pub activity_type: String,
    pub original_duration_hours: String,
    pub remaining_duration_hours: Option<String>,
    /// Actual start, otherwise the calculated early start; None before Schedule.
    pub start: Option<String>,
    /// Actual finish, otherwise the calculated early finish; None before Schedule.
    pub finish: Option<String>,
    pub total_float_hours: Option<String>,
    /// None when the saved result has no float or Longest Path membership for the activity.
    pub critical: Option<bool>,
}

/// One relationship line between two boxes of the trace.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Link {
    pub predecessor: String,
    pub successor: String,
    pub relationship_type: String,
    pub lag_hours: String,
    /// From the saved driving flags (Gantt driving lines); None when the result holds none.
    pub driving: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub kind: &'static str,
    pub project_id: String,
    pub activity_id: String,
    pub options: Options,
    /// Boxes ordered by level, then activity ID.
    pub nodes: Vec<Node>,
    /// Every relationship whose two ends are both boxes of the trace, ordered by predecessor and successor.
    pub links: Vec<Link>,
    /// "current", "stale" (the project changed after the last Schedule; dates are the last saved ones)
    /// or "not_scheduled".
    pub results: &'static str,
    pub critical_rule: String,
}

/// Activity type names the standard behaviour shows, from SAM's stored type.
fn type_label(t: &str) -> &str {
    match t {
        "task_dependent" => "Task Dependent",
        "resource_dependent" => "Resource Dependent",
        "level_of_effort" => "Level of Effort",
        "start_milestone" => "Start Milestone",
        "finish_milestone" => "Finish Milestone",
        "wbs_summary" => "WBS Summary",
        other => other,
    }
}

/// Visit up to `depth` levels from `from` along `edges` (predecessor edges, or successor edges when `forward`).
fn walk<'a>(
    relationships: &'a [sam_domain::schedule::Relationship],
    edges: &BTreeMap<&'a str, Vec<usize>>,
    from: &'a str,
    forward: bool,
    depth: u8,
    level: &mut BTreeMap<&'a str, i32>,
) {
    let mut queue = VecDeque::from([(from, 0i32)]);
    let mut seen = BTreeSet::from([from]);
    while let Some((at, d)) = queue.pop_front() {
        if d.unsigned_abs() >= u32::from(depth) {
            continue;
        }
        for &e in edges.get(at).into_iter().flatten() {
            let r = &relationships[e];
            let next = if forward { r.successor.as_str() } else { r.predecessor.as_str() };
            if seen.insert(next) {
                let l = if forward { d + 1 } else { d - 1 };
                level.entry(next).or_insert(l);
                queue.push_back((next, l));
            }
        }
    }
}

/// The trace for `activity_id` in the project's saved state.
pub fn trace(state: &ProjectState, activity_id: &str, options: &Options) -> Result<Report> {
    options.validate()?;
    let doc = &state.document;
    let acts: BTreeMap<&str, &Activity> = doc.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    if !acts.contains_key(activity_id) {
        return Err(format!("Activity {activity_id} is not in project {}", doc.input.project.id).into());
    }
    let mut preds: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    let mut succs: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, r) in doc.input.relationships.iter().enumerate() {
        if acts.contains_key(r.predecessor.as_str()) && acts.contains_key(r.successor.as_str()) {
            preds.entry(r.successor.as_str()).or_default().push(i);
            succs.entry(r.predecessor.as_str()).or_default().push(i);
        }
    }
    // Breadth-first each way; every activity is listed once, so a loop cannot repeat.
    let mut level: BTreeMap<&str, i32> = BTreeMap::from([(activity_id, 0)]);
    walk(&doc.input.relationships, &preds, activity_id, false, options.predecessor_levels, &mut level);
    walk(&doc.input.relationships, &succs, activity_id, true, options.successor_levels, &mut level);

    let calc = state.displayed_calculation();
    let results = match calc {
        None => "not_scheduled",
        Some(c) if current(doc, c)? => "current",
        Some(_) => "stale",
    };
    let values: BTreeMap<&str, &BTreeMap<String, String>> =
        calc.iter().flat_map(|c| c.activities.iter()).map(|a| (a.key.activity.as_str(), &a.values)).collect();
    let value = |id: &str, key: &str| values.get(id).and_then(|v| v.get(key)).filter(|s| !s.is_empty()).cloned();
    let longest = doc.settings.critical_method == "longest_path";
    let threshold = i64::from(doc.settings.critical_threshold_hours) * 60;
    let mut nodes = Vec::with_capacity(level.len());
    for (&id, &l) in &level {
        let a = acts[id];
        let float = if a.status == "completed" { None } else { value(id, "total_float_hr_cnt") };
        let critical = if a.status == "completed" {
            Some(false)
        } else if longest {
            value(id, "sam_longest_path_v1").and_then(|m| match m.as_str() {
                "Y" => Some(true),
                "N" => Some(false),
                _ => None,
            })
        } else {
            float.as_deref().map(parse_minutes).transpose()?.map(|m| m <= threshold)
        };
        nodes.push(Node {
            id: id.into(),
            name: doc.activity_names.get(id).cloned().unwrap_or_default(),
            level: l,
            status: a.status.clone(),
            activity_type: type_label(&a.activity_type).into(),
            original_duration_hours: a.duration_hours.to_string(),
            remaining_duration_hours: match &a.remaining_duration_hours {
                Some(v) => Some(v.to_string()),
                None if a.status == "completed" => None,
                None => Some(a.duration_hours.to_string()),
            },
            start: a.actual_start.clone().or_else(|| value(id, "early_start_date")),
            finish: a.actual_finish.clone().or_else(|| value(id, "early_end_date")),
            total_float_hours: float,
            critical,
        });
    }
    nodes.sort_by(|a, b| a.level.cmp(&b.level).then_with(|| a.id.cmp(&b.id)));

    let driving_known = values.values().any(|v| v.contains_key(sam_engine::compat::driving_flag::DRIVING_PREDS_KEY));
    let mut links = Vec::new();
    for r in &doc.input.relationships {
        if !(level.contains_key(r.predecessor.as_str()) && level.contains_key(r.successor.as_str())) {
            continue;
        }
        let driving = driving_known.then(|| {
            values
.get(r.successor.as_str())
.and_then(|v| v.get(sam_engine::compat::driving_flag::DRIVING_PREDS_KEY))
.is_some_and(|v| sam_engine::compat::driving_flag::driving_predecessors(v).contains(&r.predecessor.as_str()))
        });
        links.push(Link {
            predecessor: r.predecessor.clone(),
            successor: r.successor.clone(),
            relationship_type: r.relationship_type.clone(),
            lag_hours: r.lag_hours.to_string(),
            driving,
        });
    }
    links.sort_by(|a, b| (&a.predecessor, &a.successor).cmp(&(&b.predecessor, &b.successor)));
    Ok(Report {
        kind: "sam_trace_logic_v1",
        project_id: doc.input.project.id.clone(),
        activity_id: activity_id.into(),
        options: *options,
        nodes,
        links,
        results,
        critical_rule: if longest {
            "Longest Path".into()
        } else {
            format!("Total Float <= {} h", doc.settings.critical_threshold_hours)
        },
    })
}

/// The report as a printable HTML page: one column of boxes per level, critical boxes with a
/// red border, then the relationships with type, lag and driving.
pub fn html(report: &Report) -> String {
    let e = crate::website::escape;
    let (tr, trs) = (|text: &'static str| e(sam_lang::tr(text)), |text: String| e(&sam_lang::trs(text)));
    let mut out = format!("<!doctype html><html {}><head><meta charset=\"utf-8\"><title>{}</title>", sam_lang::html_language(), tr("Trace Logic"));
    out.push_str("<style>body{font-family:Arial,sans-serif;font-size:12px}.lv{display:inline-block;vertical-align:top;margin-inline-end:18px}.b{border:1px solid #1e6382;border-radius:3px;padding:4px 6px;margin:6px 0;width:190px}.c{border:2px solid #b84237}.s{background:#dde6ee}table{border-collapse:collapse;margin-top:12px}td,th{border:1px solid #999;padding:2px 6px}</style></head><body>");
    out.push_str(&format!("<h1>{}</h1><p>{} \u{00B7} {} \u{00B7} {} \u{00B7} {}</p>", trs(format!("Trace Logic: {}", report.activity_id)), trs(format!("Project: {}", report.project_id)),
        trs(format!("{} predecessor levels, {} successor levels", report.options.predecessor_levels, report.options.successor_levels)),
        trs(format!("Critical: {}", sam_lang::told(report.critical_rule.as_str()))), trs(format!("Results: {}", sam_lang::told(report.results.replace('_', " "))))));
    let mut levels: std::collections::BTreeMap<i32, Vec<&Node>> = Default::default();
    for n in &report.nodes {
        levels.entry(n.level).or_default().push(n);
    }
    for (level, nodes) in levels {
        out.push_str(&format!("<div class=\"lv\"><b>{}</b>", if level < 0 { trs(format!("Predecessors, level {}", -level)) } else if level > 0 { trs(format!("Successors, level {level}")) } else { tr("Selected") }));
        for n in nodes {
            let class = format!("b{}{}", if n.critical == Some(true) { " c" } else { "" }, if n.level == 0 { " s" } else { "" });
            let day = |date: &Option<String>| date.as_deref().map_or_else(|| "-".to_owned(), |date| e(&sam_lang::stored(date)));
            out.push_str(&format!("<div class=\"{class}\"><b>{}</b> {}<br>{} – {}<br>OD {} h · RD {} · TF {}</div>",
                e(&n.id), e(&n.name), day(&n.start), day(&n.finish),
                e(&n.original_duration_hours), e(n.remaining_duration_hours.as_deref().unwrap_or("-")), e(n.total_float_hours.as_deref().unwrap_or("-"))));
        }
        out.push_str("</div>");
    }
    out.push_str(&format!("<table><tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr>", tr("Predecessor"), tr("Successor"), tr("Type"), tr("Lag (h)"), tr("Driving")));
    for l in &report.links {
        out.push_str(&format!("<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>", e(&l.predecessor), e(&l.successor), e(&l.relationship_type), e(&l.lag_hours),
            match l.driving { Some(true) => tr("Yes"), Some(false) => tr("No"), None => "-".into() }));
    }
    out.push_str("</table></body></html>\n");
    sam_lang::signed_html(out)
}

/// The report as plain text lines (CLI and printing): one line per box by level, then the links.
pub fn text(report: &Report) -> String {
    let mut out = format!(
        "Trace Logic for {} in {} ({} predecessor and {} successor levels; critical: {}; results {})\n",
        report.activity_id,
        report.project_id,
        report.options.predecessor_levels,
        report.options.successor_levels,
        report.critical_rule,
        report.results.replace('_', " ")
);
    for n in &report.nodes {
        out.push_str(&format!(
            "{:>4}  {}{}  {}  {} - {}  TF {}\n",
            n.level,
            n.id,
            if n.critical == Some(true) { " [critical]" } else { "" },
            n.name,
            n.start.as_deref().unwrap_or("-"),
            n.finish.as_deref().unwrap_or("-"),
            n.total_float_hours.as_deref().unwrap_or("-"),
));
    }
    for l in &report.links {
        out.push_str(&format!(
            "      {} -> {}  {} lag {}{}\n",
            l.predecessor,
            l.successor,
            l.relationship_type,
            l.lag_hours,
            match l.driving {
                Some(true) => "  driving",
                Some(false) => "  non-driving",
                None => "",
            }
));
    }
    out
}
