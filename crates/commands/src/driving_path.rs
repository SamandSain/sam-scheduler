//! Trace Driving Path: from any activity, back to what drives it and forward to what it drives, read from the last Schedule.
//!
//! - Relative float: the working time an activity can slip before it moves the traced activity (back), or that the traced activity can slip
//!   before it moves the other (forward). It is the least total of the relationships' own gaps on the way between the two; 0 is driving.
//! - A relationship's gap is the successor's working time between the date the relationship asks for (its lag on the project's lag
//!   calendar) and the date the successor has. The Schedule's own driving mark makes it 0.
//! - The trace back stops at work under way (what came before no longer drives it) and leaves completed work out.
//! Reads only.
use crate::{Result, current};
use sam_domain::{
    schedule::{Activity, Calendar, Relationship},
    workspace::ProjectState,
};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub activity_id: String,
    #[serde(default = "yes")]
    pub back: bool,
    #[serde(default = "yes")]
    pub forward: bool,
    /// Working minutes: activities whose relative float is no more than this are listed too.
    #[serde(default)]
    pub near_minutes: i64,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Step {
    pub id: String,
    pub name: String,
    /// 1 beside the traced activity, 2 one relationship further, and so on.
    pub level: u32,
    /// The activity it ties to on the way to the traced activity, and how.
    pub tied_to: String,
    pub relationship_type: String,
    pub lag_hours: sam_domain::work_time::SignedHours,
    pub start: String,
    pub finish: String,
    pub relative_float_minutes: i64,
    /// Why the path ends here, or what the activity is ("under way since...", "the project finish").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl Step {
    pub fn driving(&self) -> bool {
        self.relative_float_minutes == 0
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Trace {
    pub kind: &'static str,
    pub project_id: String,
    pub activity_id: String,
    pub activity_name: String,
    pub start: String,
    pub finish: String,
    /// The driving chain first, each activity under the one it ties to.
    pub back: Vec<Step>,
    pub forward: Vec<Step>,
    /// What the trace says, in plain words.
    pub in_short: String,
}

struct Net<'a> {
    state: &'a ProjectState,
    acts: BTreeMap<&'a str, &'a Activity>,
    preds: BTreeMap<&'a str, Vec<&'a Relationship>>,
    succs: BTreeMap<&'a str, Vec<&'a Relationship>>,
    values: BTreeMap<&'a str, &'a BTreeMap<String, String>>,
}

impl<'a> Net<'a> {
    fn value(&self, id: &str, key: &str) -> Option<&'a str> {
        self.values.get(id).and_then(|v| v.get(key)).map(|v| v.get(..16).unwrap_or(v)).filter(|v| !v.is_empty())
    }
    fn start(&self, id: &str) -> Option<&'a str> {
        self.acts.get(id).and_then(|a| a.actual_start.as_deref()).map(|d| d.get(..16).unwrap_or(d)).or_else(|| self.value(id, "early_start_date"))
    }
    fn finish(&self, id: &str) -> Option<&'a str> {
        self.acts.get(id).and_then(|a| a.actual_finish.as_deref()).map(|d| d.get(..16).unwrap_or(d)).or_else(|| self.value(id, "early_end_date"))
    }
    fn name(&self, id: &str) -> String {
        self.state.document.activity_names.get(id).cloned().unwrap_or_default()
    }
    fn calendar(&self, id: &str) -> Option<Calendar> {
        let input = &self.state.document.input;
        input.resolved(input.calendar_by_id(&self.acts.get(id)?.calendar)?).ok()
    }

    /// The relationship's own gap in working minutes; none when either end has no date.
    fn gap(&self, r: &Relationship) -> Result<Option<i64>> {
        let (p, s) = (r.predecessor.as_str(), r.successor.as_str());
        if self.value_driving(s).contains(&p) {
            return Ok(Some(0));
        }
        let kind = r.relationship_type.as_str();
        let from = if kind.starts_with('F') { self.finish(p) } else { self.start(p) };
        let to = if kind.ends_with('S') { self.value(s, "early_start_date").or_else(|| self.start(s)) } else { self.finish(s) };
        let (Some(from), Some(to), Some(own)) = (from, to, self.calendar(s)) else { return Ok(None) };
        let lag = i64::from(r.lag_hours.minutes());
        let asked = if lag == 0 { from.to_owned() } else { self.lagged(r, from, lag, &own)? };
        Ok(Some(sam_engine::compat::working_minutes_between(&own, &asked, to)?.max(0)))
    }

    fn value_driving(&self, id: &str) -> Vec<&'a str> {
        self.values.get(id).and_then(|v| v.get(sam_engine::compat::driving_flag::DRIVING_PREDS_KEY)).map(|v| sam_engine::compat::driving_flag::driving_predecessors(v)).unwrap_or_default()
    }

    fn lagged(&self, r: &Relationship, from: &str, lag: i64, successor: &Calendar) -> Result<String> {
        let input = &self.state.document.input;
        let calendar = match self.state.document.settings.lag_calendar.as_str() {
            "twenty_four_hour" => {
                let at = chrono::NaiveDateTime::parse_from_str(from, "%Y-%m-%d %H:%M").map_err(crate::error)?;
                return Ok((at + chrono::Duration::minutes(lag)).format("%Y-%m-%d %H:%M").to_string());
            }
            "successor" => successor.clone(),
            "project_default" => input.resolved(&input.calendar)?,
            _ => self.calendar(&r.predecessor).ok_or("Missing relationship lag calendar")?,
        };
        if lag > 0 { sam_engine::compat::finish_after(&calendar, from, lag) } else { sam_engine::compat::start_before(&calendar, from, -lag) }
    }

    /// Every activity within `near` minutes of driving, one way: its least relative float and the relationship it comes by.
    fn reach(&self, from: &'a str, forward: bool, near: i64) -> Result<BTreeMap<&'a str, (i64, &'a Relationship)>> {
        let mut found: BTreeMap<&'a str, (i64, &'a Relationship)> = BTreeMap::new();
        let mut done: BTreeSet<&'a str> = BTreeSet::new();
        let mut queue = BinaryHeap::from([Reverse((0i64, from))]);
        while let Some(Reverse((float, at))) = queue.pop() {
            if !done.insert(at) {
                continue;
            }
            // Work under way is where a trace back starts from: what came before it no longer drives it.
            if !forward && self.acts[at].status != "not_started" {
                continue;
            }
            let links = if forward { &self.succs } else { &self.preds };
            for &r in links.get(at).into_iter().flatten() {
                let next = if forward { r.successor.as_str() } else { r.predecessor.as_str() };
                let Some((&next, activity)) = self.acts.get_key_value(next) else { continue };
                if done.contains(next) || activity.status == "completed" || activity.activity_type == "wbs_summary" || activity.activity_type == "level_of_effort" {
                    continue;
                }
                let Some(gap) = self.gap(r)? else { continue };
                let total = float + gap;
                if total <= near && found.get(next).is_none_or(|(held, _)| total < *held) {
                    found.insert(next, (total, r));
                    queue.push(Reverse((total, next)));
                }
            }
        }
        found.remove(from);
        Ok(found)
    }

    /// The reached activities, each under the one it ties to: the driving chain first, then the rest by relative float.
    fn steps(&self, from: &'a str, forward: bool, reached: &BTreeMap<&'a str, (i64, &'a Relationship)>, end: Option<&str>) -> Vec<Step> {
        let mut under: BTreeMap<&str, Vec<&'a str>> = BTreeMap::new();
        for (&id, (_, r)) in reached {
            under.entry(if forward { r.predecessor.as_str() } else { r.successor.as_str() }).or_default().push(id);
        }
        for list in under.values_mut() {
            // Last on the stack is taken first: the least relative float, then the latest finish, then the ID.
            list.sort_by(|a, b| (reached[b].0, Reverse(self.finish(b)), *b).cmp(&(reached[a].0, Reverse(self.finish(a)), *a)));
        }
        let mut out = vec![];
        let mut stack: Vec<(&'a str, u32)> = under.get(from).into_iter().flatten().map(|id| (*id, 1)).collect();
        while let Some((id, level)) = stack.pop() {
            let (float, r) = reached[id];
            let last = !under.contains_key(id);
            out.push(Step {
                id: id.to_owned(),
                name: self.name(id),
                level,
                tied_to: if forward { r.predecessor.clone() } else { r.successor.clone() },
                relationship_type: r.relationship_type.clone(),
                lag_hours: r.lag_hours,
                start: self.start(id).unwrap_or_default().to_owned(),
                finish: self.finish(id).unwrap_or_default().to_owned(),
                relative_float_minutes: float,
                note: if forward { self.end_note(id, last, end) } else { self.begin_note(id, reached) },
            });
            stack.extend(under.get(id).into_iter().flatten().map(|next| (*next, level + 1)));
        }
        out
    }

    /// Why nothing further back drives the activity; none when something does.
    fn begin_note(&self, id: &str, reached: &BTreeMap<&'a str, (i64, &'a Relationship)>) -> Option<String> {
        let activity = self.acts.get(id)?;
        if activity.status != "not_started" {
            return Some(format!("under way since {}: the path starts here", self.start(id).unwrap_or_default()));
        }
        let own = reached.get(id).map_or(0, |(float, _)| *float);
        let driven = self.preds.get(id).into_iter().flatten().any(|r| reached.get(r.predecessor.as_str()).is_some_and(|(float, by)| *float == own && by.successor == id))
            || self.preds.get(id).into_iter().flatten().any(|r| self.acts.get(r.predecessor.as_str()).is_some_and(|p| p.status != "completed") && self.gap(r).ok().flatten() == Some(0));
        (!driven).then(|| self.held_by(activity))
    }

    /// What sets the start of an activity no relationship drives.
    fn held_by(&self, activity: &Activity) -> String {
        let finished = self.preds.get(activity.id.as_str()).into_iter().flatten().any(|r| self.acts.get(r.predecessor.as_str()).is_some_and(|p| p.status == "completed"));
        let start = self.start(&activity.id).unwrap_or_default();
        let data_date = self.state.document.input.project.data_date.as_str();
        if !activity.constraints.is_empty() {
            "a constraint sets its date".into()
        } else if start.get(..10) == data_date.get(..10) {
            "it starts at the data date".into()
        } else if finished {
            "the work before it is done".into()
        } else {
            "nothing before it sets its date".into()
        }
    }

    fn end_note(&self, id: &str, last: bool, end: Option<&str>) -> Option<String> {
        (last && end.is_some() && self.finish(id) == end).then(|| "the project finish".to_owned())
    }
}

/// The trace from an activity that is not completed, on a project that is scheduled.
pub fn trace(state: &ProjectState, request: &Request) -> Result<Trace> {
    let doc = &state.document;
    let acts: BTreeMap<&str, &Activity> = doc.input.activities.iter().map(|a| (a.id.as_str(), a)).collect();
    let (&from, activity) = acts.get_key_value(request.activity_id.as_str()).ok_or_else(|| format!("Activity {} is not in project {}.", request.activity_id, doc.input.project.id))?;
    if activity.status == "completed" {
        return Err(format!("{from} is complete, so nothing drives it now. Choose an activity that is not finished."));
    }
    if activity.activity_type == "wbs_summary" || activity.activity_type == "level_of_effort" {
        return Err(format!("{from} takes its dates from other activities, so it has no driving path. Choose a task or a milestone."));
    }
    let calc = state.calculation.as_ref().filter(|c| current(doc, c).unwrap_or(false)).ok_or("Schedule the project first (F9): the driving path is read from its dates.")?;
    let mut net = Net {
        state,
        acts: acts.clone(),
        preds: BTreeMap::new(),
        succs: BTreeMap::new(),
        values: calc.activities.iter().filter(|a| a.key.project == doc.input.project.id).map(|a| (a.key.activity.as_str(), &a.values)).collect(),
    };
    for r in &doc.input.relationships {
        net.preds.entry(r.successor.as_str()).or_default().push(r);
        net.succs.entry(r.predecessor.as_str()).or_default().push(r);
    }
    let end = acts.values().filter(|a| a.activity_type != "wbs_summary" && a.activity_type != "level_of_effort").filter_map(|a| net.finish(&a.id)).max();
    let near = request.near_minutes.max(0);
    let one_way = |forward: bool, asked: bool| -> Result<Vec<Step>> {
        if !asked {
            return Ok(vec![]);
        }
        Ok(net.steps(from, forward, &net.reach(from, forward, near)?, end))
    };
    let (back, forward) = (one_way(false, request.back)?, one_way(true, request.forward)?);
    let in_short = in_short(&net, from, request, &back, &forward, end);
    Ok(Trace {
        kind: "sam_driving_path_v1",
        project_id: doc.input.project.id.clone(),
        activity_id: from.to_owned(),
        activity_name: net.name(from),
        start: net.start(from).unwrap_or_default().to_owned(),
        finish: net.finish(from).unwrap_or_default().to_owned(),
        back,
        forward,
        in_short,
    })
}

fn in_short(net: &Net, from: &str, request: &Request, back: &[Step], forward: &[Step], end: Option<&str>) -> String {
    let named = |s: &Step| if s.name.is_empty() { s.id.clone() } else { format!("{} {}", s.id, s.name) };
    // The first chain of driving steps, from the traced activity out.
    let chain = |steps: &[Step]| -> Vec<Step> {
        let mut out: Vec<Step> = vec![];
        for s in steps {
            if s.level as usize != out.len() + 1 || !s.driving() {
                break;
            }
            out.push(s.clone());
        }
        out
    };
    let mut text = String::new();
    if request.back {
        let path = chain(back);
        text = match path.as_slice() {
            [] if net.acts[from].status != "not_started" => format!("{from} is under way, so nothing before it drives it now"),
            [] => format!("No relationship drives {from}: {}", net.held_by(net.acts[from])),
            [only] => format!("{from} is driven by {}", named(only)),
            [first, .., last] => format!("{from} is driven by {} through {}", named(last), if path.len() == 2 { first.id.clone() } else { format!("{} and {} more", first.id, path.len() - 2) }),
        };
    }
    if request.forward {
        let path = chain(forward);
        let to_finish = end.is_some() && (net.finish(from) == end || forward.iter().any(|s| s.driving() && s.note.is_some()));
        let drives = match path.last() {
            _ if to_finish => "drives the project finish".to_owned(),
            Some(last) if path.len() == 1 => format!("drives {}", named(last)),
            Some(last) => format!("drives {} activities, as far as {}", path.len(), named(last)),
            None => "drives nothing after it".to_owned(),
        };
        text = if text.is_empty() { format!("{from} {drives}") } else { format!("{text}, and it {drives}") };
    }
    format!("{text}.")
}

/// The trace in short, in the language SAM speaks: what drives the activity, and what it drives, a sentence each.
pub fn in_short_said(trace: &Trace) -> String {
    use sam_lang::{spoken, trs};
    if spoken() == "en" { return trace.in_short.clone(); }
    let end = if ["ja", "zh-CN"].contains(&spoken()) { "\u{3002}" } else { "." };
    let text = trace.in_short.trim_end_matches('.');
    let (driven, drives) = text.split_once(", and it ").map_or((text, None), |(driven, drives)| (driven, Some(drives)));
    let first = format!("{}{end}", trs(driven.to_owned()));
    // The second one names the activity again: "it" has no one word for an activity elsewhere.
    match drives {
        Some(drives) => format!("{first} {}{end}", trs(format!("{} {drives}", trace.activity_id))),
        None => first,
    }
}

/// How a step is tied to the one before it: "FS to B1200", "SS +2d from B1200". In every other language an arrow says it, whatever
/// the order of its words.
pub fn tie(step: &Step, lag: &str, forward: bool) -> String {
    let word = match (sam_lang::spoken() == "en", forward) { (true, true) => "from", (true, false) => "to", (false, true) => "\u{2190}", (false, false) => "\u{2192}" };
    format!("{}{lag} {word} {}", step.relationship_type, step.tied_to)
}

/// The trace as a page for PDF, HTML and Excel; `days` writes a working time in the reader's unit.
pub fn page(trace: &Trace, project_name: &str, data_date: &str, printed: &str, days: &dyn Fn(i64) -> String, date: &dyn Fn(&str) -> String) -> crate::report_page::Page {
    use crate::report_page::{Align, Cell, Column, Page, Row, Tone};
    use sam_lang::{told, tr, trs};
    let mut page = Page::new("Driving Path", &format!("{project_name} \u{00B7} {}", trace.project_id), printed);
    page.meta.push(trs(format!("Data date {}", date(data_date))));
    page.meta.push(trs(format!("From {} {}", trace.activity_id, trace.activity_name)));
    page.notes.push(in_short_said(trace));
    page.notes.push(tr("Relative float: the working time an activity can slip before it moves the other. 0 is driving.").into());
    let col = |t: &str, share: f32, align: Align| Column { title: tr(t).into(), share, align, ticks: vec![] };
    page.table.columns = vec![
        col("Activity", 6.0, Align::Left), col("Name", 16.0, Align::Left), col("Tie", 9.0, Align::Left), col("Start", 6.0, Align::Left),
        col("Finish", 6.0, Align::Left), col("Relative float", 6.0, Align::Right), col("Note", 12.0, Align::Left),
    ];
    for (label, steps, word) in [(format!("What drives {}", trace.activity_id), &trace.back, "to"), (format!("What {} drives", trace.activity_id), &trace.forward, "from")] {
        if steps.is_empty() {
            continue;
        }
        page.table.rows.push(Row::Band { label: trs(label) });
        for s in steps {
            let lag = if s.lag_hours.minutes() == 0 { String::new() } else { format!(" {}{}", if s.lag_hours.minutes() > 0 { "+" } else { "" }, days(i64::from(s.lag_hours.minutes()))) };
            let float = days(s.relative_float_minutes);
            page.table.rows.push(Row::Cells { cells: vec![
                Cell::Text(s.id.clone()),
                Cell::Text(s.name.clone()),
                Cell::Text(tie(s, &lag, word == "from")),
                Cell::Date(date(&s.start)),
                Cell::Date(date(&s.finish)),
                if s.driving() { Cell::Mark { text: float, tone: Tone::Red } } else { Cell::Number(float) },
                s.note.as_deref().map_or(Cell::Empty, |note| Cell::Text(told(note).into())),
            ] });
        }
    }
    page
}
