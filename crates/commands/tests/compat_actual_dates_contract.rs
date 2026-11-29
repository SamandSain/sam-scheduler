//! Actual Dates on a project made in Sam and converted to the rules (SCHEDULE-010, PROG-MODES),
//! and the start-to-start lag origin under it (SCHEDULE-011). Sam's own bounded rule applied by the
//! existing engine's Actual Dates branch, not results. Expected values are worked by hand from
//! the project documentation and the engine's Actual Dates rules (crates/engine/src/compat/progress.rs);
//! they were not run when written, so the end-of-build testing runs them first.
//! Calendar: Monday to Friday, 08:00-12:00 and 13:00-17:00. Data Date: Tuesday 5 January 2027 08:00.
use sam_commands::{Session, activity_network, lan::ProjectRevision, new_document};
use sam_domain::schedule::ScheduleSettings;
use serde_json::{Value, json};

#[allow(dead_code)]
mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }

fn cmd(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn progress(id: &str, status: &str, start: Option<&str>, finish: Option<&str>, remaining: u32) -> Value {
    json!({"command":"activity_progress","id":id,"status":status,"actual_start":start,"actual_finish":finish,"remaining_duration_hours":remaining})
}
fn started(id: &str, start: &str, remaining: u32) -> Value {
    progress(id, "in_progress", Some(start), None, remaining)
}
fn stage(p: &ProjectRevision, changes: Vec<Value>) -> Result<Session, String> {
    let request: activity_network::Request = serde_json::from_value(json!({"expected_revision": p.revision, "changes": changes})).unwrap();
    activity_network::stage(p.clone(), &request)
}
fn converted(tasks: &[(&str, u32)], links: &[(&str, &str, &str, i32)]) -> ProjectRevision {
    let mut s = Session::new(new_document("AD", "Actual dates", "2027-01-04 08:00").unwrap()).unwrap();
    cmd(&mut s, json!({"command":"project_details","name":"Actual dates","planned_start":"2027-01-04 08:00","data_date":"2027-01-05 08:00"}));
    for (id, hours) in tasks {
        cmd(&mut s, json!({"command":"upsert_typed_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours,"activity_type":"task_dependent"}));
    }
    for (p, q, kind, lag) in links {
        cmd(&mut s, json!({"command":"add_relationship","predecessor":p,"successor":q,"relationship_type":kind,"lag_hours":lag}));
    }
    let mut legacy = s.state().clone();
    legacy.document.native_compat = None;
    legacy.document.settings = sam_commands::default_settings("AD");
    let native = ProjectRevision { revision: 1, state: legacy };
    let c = stage(&native, vec![json!({"command":"convert_to_source_rules"})]).unwrap();
    ProjectRevision { revision: 2, state: c.state().clone() }
}

#[test]
fn reviewed_options_keep_all_three_progress_modes_and_lag_origins_on_compat_rules() {
    let p = converted(&[("A", 16), ("B", 16)], &[("A", "B", "SS", 24)]);
    let p = stage(&p, vec![started("A", "2027-01-04 08:00", 8)]).unwrap();
    for (mode, origin, lag_calendar) in [
        ("retained_logic", "early_start", "project_default"),
        ("progress_override", "actual_start", "successor"),
        ("actual_dates", "early_start", "twenty_four_hour"),
    ] {
        let base = ProjectRevision { revision: 3, state: p.state().clone() };
        let mut options = base.state.document.settings.clone();
        options.progress_mode = mode.into();
        options.start_to_start_lag_from = origin.into();
        options.lag_calendar = lag_calendar.into();
        let run = stage(&base, vec![json!({"command":"save_schedule_options","settings":options})]).unwrap();
        let mut run = Session::from_persisted_state(run.state().clone(), 4).unwrap();
        run.schedule().unwrap();
        let reopened = Session::from_persisted_state(run.state().clone(), 5).unwrap();
        assert_eq!(reopened.document().settings.progress_mode, mode);
        assert_eq!(reopened.document().settings.start_to_start_lag_from, origin);
        assert_eq!(reopened.document().settings.lag_calendar, lag_calendar);
        assert_eq!(reopened.document().input.activities[0].actual_start.as_deref(), Some("2027-01-04 08:00"));
        assert_eq!(span(&reopened, "B"), span(&run, "B"));
    }
}
/// The converted project with Actual Dates saved through the reviewed options save.
fn actual_dates(p: &ProjectRevision, lag_from: Option<&str>) -> ProjectRevision {
    let mut options: ScheduleSettings = p.state.document.settings.clone();
    options.progress_mode = "actual_dates".into();
    if let Some(origin) = lag_from {
        options.start_to_start_lag_from = origin.into();
    }
    let set = stage(p, vec![json!({"command":"save_schedule_options","settings":options})]).expect("Actual Dates is admitted for a converted project");
    assert_eq!(set.document().settings.progress_mode, "actual_dates");
    ProjectRevision { revision: p.revision + 1, state: set.state().clone() }
}
fn scheduled(p: &ProjectRevision, changes: Vec<Value>) -> Session {
    let mut s = stage(p, changes).unwrap();
    s.schedule().unwrap();
    s
}
fn row(s: &Session, id: &str, field: &str) -> String {
    s.state().displayed_calculation().unwrap().activities.iter().find(|r| r.key.activity == id).unwrap().values.get(field).cloned().unwrap_or_default()
}
fn span(s: &Session, id: &str) -> (String, String) {
    (row(s, id, "early_start_date"), row(s, id, "early_end_date"))
}
fn at(a: &str, b: &str) -> (String, String) {
    (a.to_string(), b.to_string())
}

#[test]
fn actual_dates_saves_on_a_converted_project_and_an_unknown_progress_option_is_still_refused() {
    let p = converted(&[("A", 16), ("B", 16)], &[("A", "B", "FS", 0)]);
    let a = actual_dates(&p, None);
    // Back to Retained Logic, and Actual Dates saves beside the Actual Start lag origin.
    let mut options = a.state.document.settings.clone();
    options.progress_mode = "retained_logic".into();
    assert!(stage(&a, vec![json!({"command":"save_schedule_options","settings":options})]).is_ok());
    let both = actual_dates(&p, Some("actual_start"));
    assert_eq!(both.state.document.settings.start_to_start_lag_from, "actual_start");
    let mut options = p.state.document.settings.clone();
    options.progress_mode = "bad_mode".into();
    let error = stage(&p, vec![json!({"command":"save_schedule_options","settings":options})]).err().unwrap();
    assert!(error.contains("When scheduling progressed activities use") && error.contains("Nothing was saved"), "{error}");
}

#[test]
fn a_finished_predecessor_releases_a_not_started_successor_from_the_data_date() {
    // A finished Monday 4 January (no forecast dates under Actual Dates). B (16 h) is not started
    // and FS-linked with no lag: it starts at the Data Date and runs Tuesday and Wednesday.
    let p = actual_dates(&converted(&[("A", 8), ("B", 16)], &[("A", "B", "FS", 0)]), None);
    let s = scheduled(&p, vec![progress("A", "completed", Some("2027-01-04 08:00"), Some("2027-01-04 17:00"), 0)]);
    assert_eq!(span(&s, "B"), at("2027-01-05 08:00", "2027-01-06 17:00"));
}

#[test]
fn an_in_progress_successor_still_waits_for_its_unfinished_predecessor_and_the_float_goes_negative() {
    // A (16 h) started Monday with 8 h left (finishes Tuesday 17:00). B (16 h) started Tuesday
    // 08:00 with 8 h left, out of sequence. Unlike Progress Override, Actual Dates keeps B's FS
    // link, so B runs Wednesday; the backward pass holds A to B's actual start, so A has -8 h.
    let p = actual_dates(&converted(&[("A", 16), ("B", 16)], &[("A", "B", "FS", 0)]), None);
    let s = scheduled(&p, vec![started("A", "2027-01-04 08:00", 8), started("B", "2027-01-05 08:00", 8)]);
    assert_eq!(span(&s, "A"), at("2027-01-05 08:00", "2027-01-05 17:00"));
    assert_eq!(span(&s, "B"), at("2027-01-06 08:00", "2027-01-06 17:00"));
    assert_eq!(row(&s, "A", "total_float_hr_cnt"), "-8");
}

#[test]
fn the_unelapsed_start_to_start_lag_runs_from_the_data_date_when_the_predecessor_is_held_back() {
    // X (32 h) -> A (16 h) -SS 24 h-> B (16 h). X has 24 h left from Tuesday, so A's remaining
    // 8 h cannot start before Friday. A started Monday: 8 h of the 24 h lag have passed, 16 h are
    // left, and under Actual Dates they count from the Data Date (the engine's rule from the
    // retained q6-sf25, q6-ch25 and q8-backlag-succact), not from A's delayed remaining start:
    // Tuesday 08:00 plus 16 h is Wednesday 17:00, so B starts Thursday 7 January 08:00 and runs
    // to Friday 17:00. (Retained Logic gives Tuesday 12 January 08:00 for the same network.)
    let p = actual_dates(&converted(&[("X", 32), ("A", 16), ("B", 16)], &[("X", "A", "FS", 0), ("A", "B", "SS", 24)]), None);
    let s = scheduled(&p, vec![started("X", "2027-01-04 08:00", 24), started("A", "2027-01-04 08:00", 8)]);
    assert_eq!(span(&s, "A"), at("2027-01-08 08:00", "2027-01-08 17:00"));
    assert_eq!(span(&s, "B"), at("2027-01-07 08:00", "2027-01-08 17:00"));
}
