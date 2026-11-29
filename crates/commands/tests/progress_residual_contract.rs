//! Suspend and Resume, Expected Finish and Actual Duration entry (ACTIVITIES-012, PROGRESS-RESIDUAL).
use sam_commands::{Session, activity_network, lan::ProjectRevision, new_document};
use serde_json::{Value, json};

fn cmd(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
fn progress(id: &str, status: &str, start: Option<&str>, finish: Option<&str>, remaining: u32) -> Value {
    json!({"command":"activity_progress","id":id,"status":status,"actual_start":start,"actual_finish":finish,"remaining_duration_hours":remaining})
}
fn details(id: &str, suspend: Option<&str>, resume: Option<&str>, expected: Option<&str>, duration: Option<u32>) -> Value {
    json!({"command":"activity_progress_details","id":id,"suspend_date":suspend,"resume_date":resume,"expected_finish":expected,"actual_duration_hours":duration})
}
/// S (start milestone) -> A (16 h) -> B (16 h) -> M (finish milestone). Data date Tue 5 Jan 2027 08:00.
/// A new project, so it is on the rules (Run 7 E1).
fn native() -> ProjectRevision {
    let mut s = Session::new(new_document("PR", "Progress residual", "2027-01-04 08:00").unwrap()).unwrap();
    cmd(&mut s, json!({"command":"project_details","name":"Progress residual","planned_start":"2027-01-04 08:00","data_date":"2027-01-05 08:00"}));
    for (id, hours, kind) in [("S", 0, "start_milestone"), ("A", 16, "task_dependent"), ("B", 16, "task_dependent"), ("M", 0, "finish_milestone")] {
        cmd(&mut s, json!({"command":"upsert_typed_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours,"activity_type":kind}));
    }
    for (p, q) in [("S", "A"), ("A", "B"), ("B", "M")] {
        cmd(&mut s, json!({"command":"link","predecessor":p,"successor":q}));
    }
    s.schedule().unwrap();
    ProjectRevision { revision: 1, state: s.state().clone() }
}
fn stage(p: &ProjectRevision, changes: Vec<Value>) -> Result<Session, String> {
    let request: activity_network::Request = serde_json::from_value(json!({"expected_revision": p.revision, "changes": changes})).unwrap();
    activity_network::stage(p.clone(), &request)
}
/// The project on the rules. A new project starts on them (Run 7 E1); conversion is only for
/// legacy projects, so none is needed here.
fn converted() -> ProjectRevision {
    let p = native();
    assert!(sam_commands::uses_compat_rules(&p.state.document));
    ProjectRevision { revision: 2, state: p.state }
}
/// The same network as a legacy project saved on Sam's own rules by an earlier build.
fn legacy() -> ProjectRevision {
    let mut state = native().state;
    state.document.native_compat = None;
    state.document.settings = sam_commands::default_settings("PR");
    state.calculation = None;
    assert!(sam_commands::compat_conversion::is_legacy(&state.document));
    ProjectRevision { revision: 1, state }
}
fn the(s: &Session, id: &str) -> sam_domain::schedule::Activity {
    s.document().input.activities.iter().find(|a| a.id == id).unwrap().clone()
}
fn started_a() -> Value {
    progress("A", "in_progress", Some("2027-01-04 08:00"), None, 8)
}

#[test]
fn details_need_the_compat_rules_and_write_nothing_otherwise() {
    let p = legacy();
    let e = stage(&p, vec![started_a(), details("A", None, Some("2027-01-07 08:00"), None, None)]).err().unwrap();
    assert!(e.contains("source calculation rules") || e.contains("source rules"), "{e}");
}

#[test]
fn resume_date_is_kept_for_an_in_progress_task_and_the_schedule_resumes_there() {
    let p = converted();
    let mut s = stage(&p, vec![started_a(), details("A", Some("2027-01-05 08:00"), Some("2027-01-07 08:00"), None, None)]).unwrap();
    assert_eq!(the(&s, "A").resume_date.as_deref(), Some("2027-01-07 08:00"));
    s.schedule().unwrap();
    let row = s.state().displayed_calculation().unwrap().activities.iter().find(|r| r.key.activity == "A").unwrap().clone();
    assert_eq!(row.values["early_start_date"], "2027-01-07 08:00");
    // Blank clears it.
    let cleared = stage(&p, vec![started_a(), details("A", None, Some("2027-01-07 08:00"), None, None), details("A", None, None, None, None)]).unwrap();
    assert_eq!(the(&cleared, "A").resume_date, None);
}

#[test]
fn suspend_and_resume_rules_refuse_in_words() {
    let p = converted();
    for (suspend, resume, text) in [
        (Some("2027-01-06 08:00"), Some("2027-01-07 08:00"), "after the Data Date"),
        (Some("2027-01-03 08:00"), Some("2027-01-07 08:00"), "before the Actual Start"),
        (Some("2027-01-05 08:00"), Some("2027-01-05 08:00"), "after the Suspend Date"),
        (None, Some("2027-01-04 08:00"), "after the Actual Start"),
    ] {
        let e = stage(&p, vec![started_a(), details("A", suspend, resume, None, None)]).err().unwrap();
        assert!(e.contains(text), "{e}");
    }
    // A suspended activity may have no Resume Date yet as expected.
    let s = stage(&p, vec![started_a(), details("A", Some("2027-01-05 08:00"), None, None, None)]).unwrap();
    assert_eq!((the(&s, "A").suspend_date.as_deref(), the(&s, "A").resume_date.as_deref()), (Some("2027-01-05 08:00"), None));
    // Not Started, Finished and milestones hold none.
    let e = stage(&p, vec![details("A", None, Some("2027-01-07 08:00"), None, None)]).err().unwrap();
    assert!(e.contains("In Progress"), "{e}");
    let e = stage(&p, vec![progress("A", "completed", Some("2027-01-04 08:00"), Some("2027-01-04 17:00"), 0), details("A", None, Some("2027-01-07 08:00"), None, None)]).err().unwrap();
    assert!(e.contains("In Progress"), "{e}");
    let e = stage(&p, vec![details("S", None, Some("2027-01-07 08:00"), None, None)]).err().unwrap();
    assert!(e.contains("Task Dependent"), "{e}");
}

#[test]
fn expected_finish_is_entered_and_cleared_and_refused_where_it_has_no_meaning() {
    let p = converted();
    let s = stage(&p, vec![started_a(), details("A", None, None, Some("2027-01-06 17:00"), None)]).unwrap();
    assert_eq!(the(&s, "A").expected_finish.as_deref(), Some("2027-01-06 17:00"));
    let s = stage(&p, vec![details("B", None, None, Some("2027-01-12 17:00"), None)]).unwrap();
    assert_eq!(the(&s, "B").expected_finish.as_deref(), Some("2027-01-12 17:00"));
    let cleared = stage(&p, vec![details("B", None, None, Some("2027-01-12 17:00"), None), details("B", None, None, None, None)]).unwrap();
    assert_eq!(the(&cleared, "B").expected_finish, None);
    let e = stage(&p, vec![started_a(), details("A", None, None, Some("2027-01-01 17:00"), None)]).err().unwrap();
    assert!(e.contains("before the Actual Start"), "{e}");
    let e = stage(&p, vec![details("M", None, None, Some("2027-01-12 17:00"), None)]).err().unwrap();
    assert!(e.contains("Task Dependent"), "{e}");
    let e = stage(&p, vec![progress("A", "completed", Some("2027-01-04 08:00"), Some("2027-01-04 17:00"), 0), details("A", None, None, Some("2027-01-12 17:00"), None)]).err().unwrap();
    assert!(e.contains("Finished"), "{e}");
}

#[test]
fn actual_duration_moves_the_actual_date_that_carries_it_on_the_activity_calendar() {
    let p = converted();
    // Finished: Actual Finish is the Actual Start plus the working hours on the activity calendar. The Data
    // Date is Tue 08:00, so a finished activity started Mon 08:00 takes at most 8 h: 4 h ends Mon 12:00.
    let s = stage(&p, vec![progress("A", "completed", Some("2027-01-04 08:00"), Some("2027-01-04 17:00"), 0), details("A", None, None, None, Some(4))]).unwrap();
    assert_eq!(the(&s, "A").actual_finish.as_deref(), Some("2027-01-04 12:00"));
    assert_eq!(sam_commands::progress_residual::actual_duration_minutes(s.document(), "A"), Some(240));
    // In Progress: 8 working hours before the Data Date (Tue 08:00) is Mon 08:00.
    let s = stage(&p, vec![progress("A", "in_progress", Some("2027-01-04 09:00"), None, 8), details("A", None, None, None, Some(8))]).unwrap();
    assert_eq!(the(&s, "A").actual_start.as_deref(), Some("2027-01-04 08:00"));
    // Not Started has none; a finish past the Data Date is refused.
    let e = stage(&p, vec![details("B", None, None, None, Some(8))]).err().unwrap();
    assert!(e.contains("Not Started"), "{e}");
    let e = stage(&p, vec![progress("A", "completed", Some("2027-01-04 08:00"), Some("2027-01-04 17:00"), 0), details("A", None, None, None, Some(40))]).err().unwrap();
    assert!(e.contains("Data Date"), "{e}");
}

#[test]
fn leaving_in_progress_drops_the_resume_date() {
    let p = converted();
    let s = stage(&p, vec![started_a(), details("A", None, Some("2027-01-07 08:00"), None, None), progress("A", "completed", Some("2027-01-04 08:00"), Some("2027-01-04 17:00"), 0)]).unwrap();
    assert_eq!(the(&s, "A").resume_date, None);
    let s = stage(&p, vec![started_a(), details("A", None, Some("2027-01-07 08:00"), None, None), progress("A", "not_started", None, None, 16)]).unwrap();
    assert_eq!(the(&s, "A").resume_date, None);
}

#[test]
fn fractional_progress_and_suspend_details_reopen_and_reset_together() {
    let p = converted();
    let mut start = started_a();
    start["remaining_duration_hours"] = json!(7.5);
    let mut change = details("A", Some("2027-01-05 08:00"), Some("2027-01-06 08:00"), Some("2027-01-07 17:00"), None);
    change["actual_duration_hours"] = json!(7.5);
    let s = stage(&p, vec![start, change]).unwrap();
    let saved = Session::from_persisted_state(s.state().clone(), 3).unwrap();
    let a = the(&saved, "A");
    assert_eq!(a.remaining_duration_hours.unwrap().minutes(), 450);
    assert_eq!(a.actual_start.as_deref(), Some("2027-01-04 08:30"));
    assert_eq!(a.suspend_date.as_deref(), Some("2027-01-05 08:00"));
    let current = ProjectRevision { revision: 3, state: saved.state().clone() };
    let s = stage(&current, vec![progress("A", "completed", Some("2027-01-04 08:30"), Some("2027-01-04 17:00"), 0)]).unwrap();
    let a = the(&s, "A");
    assert_eq!((a.suspend_date, a.resume_date, a.expected_finish), (None, None, None));
    assert!(the(&saved, "A").resume_date.is_some());
}
