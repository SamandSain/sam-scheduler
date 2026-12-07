//! Progress entry on a project that uses the rules: milestones, constrained activities and
//! actual dates to the minute are entered through the reviewed route. New projects start on the
//! rules (Run 7 E1), and since E3 a legacy project still on Sam's own rules takes progress through
//! the same checks until its reviewed conversion. Every refusal writes nothing.
use sam_commands::{Session, activity_network, lan::ProjectRevision, new_document};
use sam_storage::Workspace;
use serde_json::{Value, json};

fn cmd(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
fn progress(id: &str, status: &str, start: Option<&str>, finish: Option<&str>, remaining: u32) -> Value {
    json!({"command":"activity_progress","id":id,"status":status,"actual_start":start,"actual_finish":finish,"remaining_duration_hours":remaining})
}
/// FS chain S (start milestone) -> A (16 h) -> B (16 h) -> M (finish milestone). Data date Tue 5 Jan 2027.
fn native() -> ProjectRevision {
    let mut s = Session::new(new_document("PW", "Progress widening", "2027-01-04 08:00").unwrap()).unwrap();
    cmd(&mut s, json!({"command":"project_details","name":"Progress widening","planned_start":"2027-01-04 08:00","data_date":"2027-01-05 08:00"}));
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
    state.document.settings = sam_commands::default_settings("PW");
    state.calculation = None;
    assert!(sam_commands::compat_conversion::is_legacy(&state.document));
    ProjectRevision { revision: 1, state }
}
fn the(s: &Session, id: &str) -> sam_domain::schedule::Activity {
    s.document().input.activities.iter().find(|a| a.id == id).unwrap().clone()
}
fn dates(s: &Session, id: &str) -> (String, String) {
    let row = s.state().displayed_calculation().unwrap().activities.iter().find(|r| r.key.activity == id).unwrap();
    (row.values["early_start_date"].clone(), row.values["early_end_date"].clone())
}

#[test]
fn minute_actuals_are_kept_exactly_and_the_next_schedule_follows_the_compat_rules() {
    let p = converted();
    let mut s = stage(&p, vec![progress("A", "in_progress", Some("2027-01-04 08:30"), None, 8)]).unwrap();
    assert_eq!(the(&s, "A").actual_start.as_deref(), Some("2027-01-04 08:30"));
    s.schedule().unwrap();
    // Remaining 8 h restart at the data date (Tue 08:00) and end Tue 17:00; B (16 h) follows Wed 08:00 to Thu 17:00.
    assert_eq!(dates(&s, "A"), ("2027-01-05 08:00".into(), "2027-01-05 17:00".into()));
    assert_eq!(dates(&s, "B"), ("2027-01-06 08:00".into(), "2027-01-07 17:00".into()));
    // A finished activity with minute dates on both ends.
    let done = stage(&p, vec![progress("A", "completed", Some("2027-01-04 08:30"), Some("2027-01-04 16:45"), 0)]).unwrap();
    assert_eq!(the(&done, "A").actual_finish.as_deref(), Some("2027-01-04 16:45"));
    // Whole minutes survive SQLite exactly.
    let dir = std::env::temp_dir().join(format!("sam-pw-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut store = Workspace::create(&dir.join("pw.db")).unwrap();
    let mut first = Session::new(native().state.document).unwrap();
    first.schedule().unwrap();
    first.save(&mut store).unwrap();
    let open = Session::open(&store, "PW").unwrap();
    let mut with = stage(&ProjectRevision { revision: 1, state: open.state().clone() }, vec![progress("A", "completed", Some("2027-01-04 08:30"), Some("2027-01-04 16:45"), 0)]).unwrap();
    with.save(&mut store).unwrap();
    let back = Session::open(&store, "PW").unwrap();
    assert_eq!((the(&back, "A").actual_start.as_deref(), the(&back, "A").actual_finish.as_deref()), (Some("2027-01-04 08:30"), Some("2027-01-04 16:45")));
    drop(store);
    std::fs::remove_dir_all(dir).unwrap();
    // Run 7 E3: progress entry uses the checks on every project, a legacy one included (its
    // whole-hour profile went with Sam's retired engine), so the minute is kept for its conversion.
    let kept = stage(&legacy(), vec![progress("A", "in_progress", Some("2027-01-04 08:30"), None, 8)]).unwrap();
    assert_eq!(the(&kept, "A").actual_start.as_deref(), Some("2027-01-04 08:30"));
}

#[test]
fn milestones_finish_with_one_date_and_never_run() {
    let p = converted();
    let s = stage(&p, vec![progress("S", "completed", Some("2027-01-04 08:00"), Some("2027-01-04 08:00"), 0)]).unwrap();
    assert_eq!(the(&s, "S").status, "completed");
    for (change, why) in [
        (progress("S", "in_progress", Some("2027-01-04 08:00"), None, 1), "no In Progress state"),
        (progress("M", "completed", Some("2027-01-04 08:00"), Some("2027-01-04 09:00"), 0), "same"),
        (progress("M", "completed", Some("2027-01-06 08:00"), Some("2027-01-06 08:00"), 0), "Data Date"),
    ] {
        let error = stage(&p, vec![change]).err().unwrap();
        assert!(error.contains(why), "{error}");
    }
    // Run 7 E3: a legacy project takes the same milestone progress and refuses the same invalid
    // states (its task-dependent-only profile went with Sam's retired engine).
    assert!(stage(&legacy(), vec![progress("S", "completed", Some("2027-01-04 08:00"), Some("2027-01-04 08:00"), 0)]).is_ok());
    let error = stage(&legacy(), vec![progress("S", "in_progress", Some("2027-01-04 08:00"), None, 1)]).err().unwrap();
    assert!(error.contains("no In Progress state"), "{error}");
}

#[test]
fn a_constrained_activity_takes_progress_and_a_started_project_takes_a_constraint() {
    let p = converted();
    let c = stage(&p, vec![json!({"command":"start_on_or_after","id":"B","date":"2027-01-08 08:00"})]).unwrap();
    let p2 = ProjectRevision { revision: 3, state: c.state().clone() };
    let mut s = stage(&p2, vec![progress("A", "completed", Some("2027-01-04 08:00"), Some("2027-01-04 17:00"), 0)]).unwrap();
    s.schedule().unwrap();
    // B waits for its Start On or After date: Fri 8 Jan 08:00 for 16 h ends Mon 11 Jan 17:00.
    assert_eq!(dates(&s, "B"), ("2027-01-08 08:00".into(), "2027-01-11 17:00".into()));
    // A constraint on a project that already holds progress is set under the rules.
    let started = stage(&p, vec![progress("A", "in_progress", Some("2027-01-04 08:00"), None, 8)]).unwrap();
    let p3 = ProjectRevision { revision: 3, state: started.state().clone() };
    assert!(stage(&p3, vec![json!({"command":"start_on_or_after","id":"B","date":"2027-01-08 08:00"})]).is_ok());
    // Run 7 E3: a legacy project takes progress beside a constraint too (the constrained-progress
    // refusal went with Sam's retired engine); the constraint is kept for its conversion.
    let n = stage(&legacy(), vec![json!({"command":"start_on_or_after","id":"B","date":"2027-01-08 08:00"})]).unwrap();
    let np = ProjectRevision { revision: 2, state: n.state().clone() };
    let s = stage(&np, vec![progress("A", "in_progress", Some("2027-01-04 08:00"), None, 8)]).unwrap();
    assert_eq!(the(&s, "A").status, "in_progress");
    assert!(!the(&s, "B").constraints.is_empty());
}

#[test]
fn activities_the_compat_rules_take_their_dates_for_refuse_progress_in_plain_words() {
    let mut a = converted().state.document.input.activities[1].clone();
    assert!(sam_engine::validate_progress_edit_for(&a, true).is_ok());
    // and sets Level of Effort and WBS Summary actual dates itself; those two are refused with the standard reason.
    a.activity_type = "resource_dependent".into();
    assert!(sam_engine::validate_progress_edit_for(&a, true).is_ok(), "Resource Dependent progress is entered like a task's");
    a.resources.push(json!({"resource_id": "CREW"}));
    assert!(sam_engine::validate_progress_edit_for(&a, true).is_ok(), "a Resource Dependent activity's assignments do not block it");
    // R27-TYPEDPROG: a Task Dependent activity with typed assignments takes its own status, dates and Remaining Duration (its
    // assignments follow in the commands); the kinds without a duration of their own still go through their assignments.
    a.activity_type = "task_dependent".into();
    assert!(sam_engine::validate_progress_edit_for(&a, true).is_ok(), "a Task Dependent activity's assignments follow its progress");
    a.activity_type = "level_of_effort".into();
    let error = sam_engine::validate_progress_edit_for(&a, true).unwrap_err();
    assert!(error.contains("entered with its assignments"), "{error}");
    a.resources.clear();
    // The 25.12 release accepts progress entered on a Level of Effort and a WBS Summary activity: not refused.
    for kind in ["level_of_effort", "wbs_summary"] {
        a.activity_type = kind.into();
        assert!(sam_engine::validate_progress_edit_for(&a, true).is_ok(), "{kind} progress is entered like a task's");
    }
    // Every percent complete type takes progress since B34 PCT-COMPLETE-TYPES.
    a.activity_type = "task_dependent".into();
    a.percent_complete_type = "units".into();
    assert!(sam_engine::validate_progress_edit_for(&a, true).is_ok());
}
