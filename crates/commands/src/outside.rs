//! What leaves a company's server through a link that needs no account: the page an owner looks at, and the tables a spreadsheet or a
//! dashboard reads (apps/server/src/outside.rs). Names, dates and progress only; no costs, no resources, no logic.
use crate::schedule_reports::read::{Act, view_of};
use sam_domain::workspace::ProjectState;
use serde::Serialize;
use std::fmt::Write;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Milestone {
    pub id: String,
    pub name: String,
    /// "YYYY-MM-DD".
    pub date: String,
    pub done: bool,
}

/// What an owner sees of one version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Shown {
    pub project: String,
    pub data_date: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub must_finish: Option<String>,
    /// How much of the planned work time is behind, 0 to 100.
    pub done: u32,
    pub milestones: Vec<Milestone>,
}

fn day(text: &str) -> &str { text.get(..10).unwrap_or(text) }

fn milestone(a: &Act) -> Milestone {
    let date = if a.ty == "start_milestone" || a.finish.is_empty() { &a.start } else { &a.finish };
    Milestone { id: a.id.clone(), name: a.name.clone(), date: day(date).to_owned(), done: a.completed() }
}

/// None for a version that is not scheduled: it has no dates to show.
pub fn shown(state: &ProjectState) -> Option<Shown> {
    let doc = &state.document;
    let view = view_of(doc, state.calculation.as_ref()?);
    let (mut behind, mut all) = (0.0, 0.0);
    for (a, activity) in view.acts.iter().zip(&doc.input.activities) {
        if !a.ordinary() || a.milestone() { continue; }
        let long = f64::from(activity.duration_hours.minutes() as i32);
        all += long;
        behind += long * a.percent / 100.0;
    }
    let mut milestones: Vec<Milestone> = view.acts.iter().filter(|a| a.milestone()).map(milestone).filter(|m| !m.date.is_empty()).collect();
    milestones.sort_by(|a, b| (&a.date, &a.name).cmp(&(&b.date, &b.name)));
    Some(Shown {
        project: doc.name.clone(), data_date: day(&doc.input.project.data_date).to_owned(), finish: view.finish.as_deref().map(|f| day(f).to_owned()),
        must_finish: doc.input.project.must_finish_by.as_deref().map(|f| day(f).to_owned()), done: if all > 0.0 { (behind / all * 100.0).floor() as u32 } else { 0 }, milestones,
    })
}

/// One line of a table: a text that a spreadsheet would take for a formula begins with an apostrophe.
pub fn line(out: &mut String, cells: &[&str]) {
    for (n, cell) in cells.iter().enumerate() {
        if n > 0 { out.push(','); }
        let number = cell.parse::<f64>().is_ok();
        let formula = !number && cell.starts_with(['=', '+', '-', '@', '\t', '\r']);
        if formula || cell.contains([',', '"', '\n', '\r']) {
            let _ = write!(out, "\"{}{}\"", if formula { "'" } else { "" }, cell.replace('"', "\"\""));
        } else { out.push_str(cell); }
    }
    out.push_str("\r\n");
}

pub const ACTIVITIES: &[&str] = &["Project ID", "Project", "Activity ID", "Activity", "WBS", "Type", "Status", "Start", "Finish", "Percent complete", "Remaining days", "Total float days", "Critical"];
pub const MILESTONES: &[&str] = &["Project ID", "Project", "Activity ID", "Milestone", "Date", "Done"];

/// The lines of one project in the table of all activities, and in the one of milestones.
pub fn tables(state: &ProjectState, activities: &mut String, milestones: &mut String) {
    let doc = &state.document;
    let Some(calc) = &state.calculation else { return };
    let (id, name) = (doc.input.project.id.as_str(), doc.name.as_str());
    let hours = f64::from(doc.input.calendar.hours_per_day.minutes() as i32).max(1.0);
    let days = |minutes: i64| format!("{}", (minutes as f64 / hours * 10.0).round() / 10.0);
    for a in &view_of(doc, calc).acts {
        let status = match a.status.as_str() { "completed" => "Completed", "in_progress" | "active" => "In progress", _ => "Not started" };
        let kind = match a.ty.as_str() { "start_milestone" => "Start milestone", "finish_milestone" => "Finish milestone", "level_of_effort" => "Level of effort", "wbs_summary" => "WBS summary", _ => "Task" };
        line(activities, &[id, name, &a.id, &a.name, &a.wbs, kind, status, day(&a.start), day(&a.finish), &format!("{}", a.percent), &days(a.remaining_minutes), &a.total_float.map(days).unwrap_or_default(), if a.on_path && !a.completed() { "Yes" } else { "No" }]);
        if a.milestone() { let m = milestone(a); line(milestones, &[id, name, &m.id, &m.name, &m.date, if m.done { "Yes" } else { "No" }]); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Session, new_document};
    use serde_json::json;

    #[test]
    fn an_owner_sees_dates_and_milestones_and_a_table_never_becomes_a_formula() {
        let mut s = Session::new(new_document("P", "Harbour Street", "2027-01-04 08:00").unwrap()).unwrap();
        assert_eq!(shown(s.state()), None);
        let run = |s: &mut Session, v: serde_json::Value| s.execute(serde_json::from_value(v).unwrap()).unwrap();
        for (id, name, hours) in [("A", "=Excavate, \"deep\"", 40), ("B", "Pour", 40)] { run(&mut s, json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": name, "wbs": "ROOT", "duration_hours": hours})); }
        run(&mut s, json!({"command": "upsert_typed_activity", "previous_id": null, "id": "M", "name": "Roof closed", "wbs": "ROOT", "duration_hours": 0, "activity_type": "finish_milestone"}));
        for (a, b) in [("A", "B"), ("B", "M")] { run(&mut s, json!({"command": "link", "predecessor": a, "successor": b})); }
        s.schedule().unwrap();
        let seen = shown(s.state()).unwrap();
        assert_eq!((seen.project.as_str(), seen.finish.as_deref(), seen.done), ("Harbour Street", Some("2027-01-15"), 0));
        assert_eq!(seen.milestones, [Milestone { id: "M".into(), name: "Roof closed".into(), date: "2027-01-15".into(), done: false }]);
        let (mut activities, mut milestones) = (String::new(), String::new());
        tables(s.state(), &mut activities, &mut milestones);
        assert!(activities.starts_with("P,Harbour Street,A,\"'=Excavate, \"\"deep\"\"\",ROOT,Task,Not started,2027-01-04,2027-01-08,0,5,0,Yes\r\n"), "{activities}");
        assert_eq!(milestones, "P,Harbour Street,M,Roof closed,2027-01-15,No\r\n");
        let mut out = String::new();
        line(&mut out, &["-5", "-5 days", "@x"]);
        assert_eq!(out, "-5,\"'-5 days\",\"'@x\"\r\n");
    }
}
