//! Progress by phone: the planner sends the site a link, somebody there taps Started or Finished, and the answers come back as the
//! same preview a progress sheet gives, for the planner to look over and accept. The page is served by SAM's server
//! (apps/server/src/progress_links.rs), and only what `tasks` returns leaves the project: names and dates, no costs.
use super::{common::*, export, import, types::*};
use sam_domain::workspace::ProjectState;
use serde::{Deserialize, Serialize};

/// The most activities one link asks about: more than this is no list for a phone.
pub const MOST_TASKS: usize = 200;
/// The longest note.
pub const MOST_NOTE: usize = 1000;

/// One activity as the page shows it. Dates are days, "YYYY-MM-DD".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub activity: String,
    pub name: String,
    /// The WBS element it stands in.
    pub place: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<String>,
    /// It has started already, on this day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<String>,
    /// The site has said that it is done, and a planner has looked at it (`carried`): the page no longer asks about it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished: Option<String>,
    /// Working days left, as the project has it.
    pub left: f64,
    /// A milestone has one date and nothing left.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub milestone: bool,
}

/// What somebody tapped for one activity.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub activity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished: Option<String>,
    /// Working days left; only for one that has started and not finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// What was asked and what was answered, as the server keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sent {
    /// Who answered, as the planner named them.
    pub from: String,
    pub data_date: String,
    pub revision: i64,
    pub tasks: Vec<Task>,
    pub answers: Vec<Answer>,
}

/// The activities to ask about, the earliest first. Those whose progress SAM takes only in Activities are left out; how many
/// is the second value.
pub fn tasks(state: &ProjectState, choice: &ActivityChoice) -> Result<(Vec<Task>, usize)> {
    let doc = &state.document;
    let (day, dates) = (day_minutes(doc)?, current_dates(state));
    let picked = export::select(state, choice)?;
    let mut found: Vec<Task> = picked.iter().map(|&n| &doc.input.activities[n]).filter(|a| import::takes_progress(a)).map(|a| {
        let own = dates.get(&a.id);
        let only_day = |text: Option<&str>| text.and_then(iso_date).map(|d| d.to_string());
        let left = a.remaining_duration_hours.unwrap_or(a.duration_hours).minutes();
        Task {
            activity: a.id.clone(), name: doc.activity_names.get(&a.id).cloned().unwrap_or_default(), place: wbs_label(doc, &a.wbs),
            start: only_day(own.and_then(|d| d.start.as_deref())), finish: only_day(own.and_then(|d| d.finish.as_deref())), started: only_day(a.actual_start.as_deref()), finished: None,
            left: (f64::from(left) * 100. / day as f64).round() / 100., milestone: matches!(a.activity_type.as_str(), "start_milestone" | "finish_milestone"),
        }
    }).collect();
    let left_out = picked.len() - found.len();
    if found.is_empty() { return Err("There is nothing to ask about: no unfinished activity whose progress can be given on a phone.".into()); }
    if found.len() > MOST_TASKS { return Err(format!("That is {} activities, too many for a phone. Choose at most {MOST_TASKS}.", found.len())); }
    found.sort_by(|a, b| (a.start.is_none(), &a.start, &a.activity).cmp(&(b.start.is_none(), &b.start, &b.activity)));
    Ok((found, left_out))
}

/// The list as it stands once a planner has looked `answers` over: one link serves for more than one report, and the page does not
/// ask again what it was told.
pub fn carried(mut tasks: Vec<Task>, answers: &[Answer]) -> Vec<Task> {
    for a in answers {
        let Some(task) = tasks.iter_mut().find(|t| t.activity == a.activity) else { continue };
        if a.started.is_some() { task.started.clone_from(&a.started); }
        if a.finished.is_some() { task.finished.clone_from(&a.finished); }
        if let Some(left) = a.left { task.left = left; }
    }
    tasks
}

/// Refuses answers that no page of ours sends.
pub fn check(tasks: &[Task], answers: &[Answer]) -> Result<()> {
    let wrong = || Err("These answers do not belong to this list.".to_owned());
    if answers.len() > tasks.len() { return wrong(); }
    for (n, a) in answers.iter().enumerate() {
        if !tasks.iter().any(|t| t.activity == a.activity) || answers[..n].iter().any(|b| b.activity == a.activity) { return wrong(); }
        if [&a.started, &a.finished].into_iter().flatten().any(|d| d.len() != 10 || iso_date(d).is_none()) || a.left.is_some_and(|left| !(0. ..=10_000.).contains(&left)) { return wrong(); }
        if a.note.as_ref().is_some_and(|note| note.chars().count() > MOST_NOTE) { return Err(format!("A note is at most {MOST_NOTE} letters long.")); }
    }
    Ok(())
}

/// What the answers would do to the project as it is now; changes nothing. The planner's window and Review Changes take it from
/// here as they take a progress sheet.
pub fn preview(state: &ProjectState, revision: i64, sent: &Sent, new_data_date: Option<&str>) -> Result<ImportPreview> {
    import::preview_answers(state, revision, sent, new_data_date)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Session, new_document};
    use serde_json::{Value, json};

    fn run(s: &mut Session, command: Value) { s.execute(serde_json::from_value(command).unwrap()).unwrap(); }
    fn project() -> Session {
        let mut s = Session::new(new_document("P", "Harbour Street", "2027-01-04 08:00").unwrap()).unwrap();
        for (id, name, hours) in [("A1000", "Excavate foundations", 40), ("A1010", "Form footings", 24), ("A1020", "Pour footings", 16)] {
            run(&mut s, json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": name, "wbs": "ROOT", "duration_hours": hours}));
        }
        for (a, b) in [("A1000", "A1010"), ("A1010", "A1020")] { run(&mut s, json!({"command": "link", "predecessor": a, "successor": b})); }
        s.schedule().unwrap();
        s
    }
    fn sent(s: &Session, answers: Vec<Answer>) -> Sent {
        Sent { from: "Marco".into(), data_date: s.document().input.project.data_date.clone(), revision: 1, tasks: tasks(s.state(), &ActivityChoice::AllUnfinished).unwrap().0, answers }
    }
    fn answer(id: &str) -> Answer { Answer { activity: id.into(), ..Answer::default() } }

    #[test]
    fn a_link_asks_for_names_and_days_and_nothing_else() {
        let s = project();
        let (all, left_out) = tasks(s.state(), &ActivityChoice::AllUnfinished).unwrap();
        assert_eq!((all.len(), left_out), (3, 0));
        assert_eq!(all[1], Task { activity: "A1010".into(), name: "Form footings".into(), place: all[1].place.clone(), start: Some("2027-01-11".into()), finish: Some("2027-01-13".into()), started: None, finished: None, left: 3., milestone: false });
        assert_eq!(tasks(s.state(), &ActivityChoice::StartingBy { date: "2027-01-05".into() }).unwrap().0.len(), 1);
        assert!(tasks(s.state(), &ActivityChoice::Given { ids: vec!["NONE".into()] }).is_err());
    }

    #[test]
    fn what_was_tapped_is_looked_over_and_accepted_like_a_sheet() {
        let mut s = project();
        let answers = vec![Answer { started: Some("2027-01-04".into()), finished: Some("2027-01-07".into()), ..answer("A1000") }, Answer { started: Some("2027-01-08".into()), left: Some(2.), note: Some("Waiting for ties".into()), ..answer("A1010") }, answer("A1020")];
        let all = sent(&s, answers);
        check(&all.tasks, &all.answers).unwrap();
        // The days are after the data date, so SAM proposes to move it there.
        let first = preview(s.state(), 1, &all, None).unwrap();
        assert_eq!((first.refused.is_none(), first.counts.need_you), (true, 3), "{:?}", first.rows);
        let to = first.suggested_data_date.clone().unwrap();
        assert_eq!(&to[..10], "2027-01-09");
        let ready = preview(s.state(), 1, &all, Some(&to)).unwrap();
        assert_eq!((ready.edits.len(), ready.activity_notes.len(), ready.counts.need_you), (2, 1, 0), "{:?}", ready.rows);
        assert!(ready.belongs.text.starts_with("Marco answered on a phone"));
        for command in super::super::apply(&s, &ready).unwrap() { s.execute(command).unwrap(); }
        s.schedule().unwrap();
        let activity = |id: &str| s.document().input.activities.iter().find(|a| a.id == id).unwrap();
        assert_eq!((activity("A1000").status.as_str(), activity("A1010").status.as_str(), activity("A1010").remaining_duration_hours.unwrap().minutes()), ("completed", "in_progress", 960));
        // What is done is not asked again, and what was accepted changes nothing a second time.
        assert_eq!(tasks(s.state(), &ActivityChoice::AllUnfinished).unwrap().0.iter().map(|t| (t.activity.as_str(), t.started.as_deref(), t.left)).collect::<Vec<_>>(), [("A1010", Some("2027-01-08"), 2.), ("A1020", None, 2.)]);
        assert!(preview(s.state(), 2, &all, None).unwrap().edits.iter().all(|e| e.progress.is_none()));
        // The same link asks on from there.
        assert_eq!(carried(all.tasks.clone(), &all.answers).iter().map(|t| (t.started.as_deref(), t.finished.as_deref(), t.left)).collect::<Vec<_>>(), [(Some("2027-01-04"), Some("2027-01-07"), 5.), (Some("2027-01-08"), None, 2.), (None, None, 2.)]);
    }

    #[test]
    fn only_answers_to_what_was_asked_are_taken() {
        let s = project();
        let all = sent(&s, vec![]).tasks;
        for bad in [vec![answer("X")], vec![answer("A1000"), answer("A1000")], vec![Answer { started: Some("tomorrow".into()), ..answer("A1000") }], vec![Answer { left: Some(-1.), ..answer("A1000") }], vec![Answer { left: Some(f64::NAN), ..answer("A1000") }], vec![Answer { note: Some("x".repeat(1001)), ..answer("A1000") }]] {
            assert!(check(&all, &bad).is_err(), "{bad:?}");
        }
        assert!(check(&all, &[Answer { left: Some(0.5), started: Some("2027-01-04".into()), ..answer("A1000") }]).is_ok());
    }
}
