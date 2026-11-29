//! Schedule Options saved on their own (no calculation) go through a reviewed Preview and
//! Commit. A generic route refuses and writes nothing; the last results are kept for the options
//! that produced them; a native project refuses the options its rules cannot calculate.
use sam_commands::{Command, ReviewRoute, Session, activity_network, lan::ProjectRevision, new_document};
use sam_domain::schedule::ScheduleSettings;
use serde_json::{Value, json};

/// A stored project with a saved Schedule: two linked activities, scheduled.
fn stored(compat: bool) -> ProjectRevision {
    let mut doc = new_document("OPT", "Options", "2027-01-04 08:00").unwrap();
    if compat {
        doc.settings.calculation_rules = Some(sam_engine::compat::RULES.into());
    }
    let mut s = Session::new(doc).unwrap();
    for (id, hours) in [("A", 16), ("B", 8)] {
        s.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours})).unwrap()).unwrap();
    }
    s.execute(serde_json::from_value(json!({"command":"link","predecessor":"A","successor":"B"})).unwrap()).unwrap();
    s.schedule().unwrap();
    ProjectRevision { revision: 1, state: s.state().clone() }
}
fn reopened(p: &ProjectRevision) -> Session {
    Session::from_persisted_state(p.state.clone(), p.revision).unwrap()
}
fn settings(p: &ProjectRevision) -> ScheduleSettings {
    p.state.document.settings.clone()
}
fn change(settings: &ScheduleSettings) -> Value {
    json!({"command":"save_schedule_options","settings":settings})
}
fn stage(p: &ProjectRevision, changes: Vec<Value>, schedule: bool) -> Result<Session, String> {
    let request: activity_network::Request =
        serde_json::from_value(json!({"expected_revision": p.revision, "changes": changes, "schedule": schedule})).unwrap();
    activity_network::stage(p.clone(), &request)
}
fn with(p: &ProjectRevision, edit: impl FnOnce(&mut ScheduleSettings)) -> ScheduleSettings {
    let mut s = settings(p);
    edit(&mut s);
    s
}

#[test]
fn a_generic_route_refuses_to_change_options_and_writes_nothing() {
    for compat in [false, true] {
        let p = stored(compat);
        let changed = with(&p, |s| s.make_open_ended_critical = true);
        for command in [Command::Settings { settings: changed.clone() }, Command::SaveScheduleOptions { settings: changed.clone() }] {
            let mut s = reopened(&p);
            let before = json!(s.state());
            let error = s.execute(command).unwrap_err();
            // New projects use the rules since E1, so both stored projects refuse the generic route the same way
            // and name the reviewed one.
            assert!(error.contains("schedule-options") && error.contains("Nothing was written"), "compat {compat}: {error}");
            assert_eq!(json!(s.state()), before);
            assert!(!s.dirty());
        }
    }
}

#[test]
fn a_compat_project_saves_options_only_and_keeps_the_last_results() {
    let p = stored(true);
    let old = p.state.calculation.clone().unwrap();
    let changed = with(&p, |s| { s.progress_mode = "progress_override".into(); s.make_open_ended_critical = true; s.critical_threshold_hours = 8; });
    let staged = stage(&p, vec![change(&changed)], false).unwrap();
    let state = staged.state();
    // Only the options changed: every input, and the document's other roots, are as they were.
    assert_eq!(json!(state.document.input), json!(p.state.document.input));
    assert_eq!(json!(state.document.settings), json!(changed));
    let mut expected = p.state.document.clone();
    expected.settings = changed.clone();
    assert_eq!(json!(state.document), json!(expected));
    // The last calculation is kept, whole, as the results of the earlier options; nothing recalculated.
    assert!(state.calculation.is_none());
    let prior = state.prior_options_schedule_v1.as_ref().unwrap();
    assert_eq!(json!(prior.calculation), json!(old));
    assert_eq!(json!(prior.settings), json!(settings(&p)));
    assert_eq!(json!(state.displayed_calculation().unwrap()), json!(old));
    // The Preview wrote nothing.
    assert_eq!(json!(reopened(&p).state()), json!(p.state));
    // A fresh process reads the saved state back unchanged.
    let replay = Session::from_persisted_state(state.clone(), 2).unwrap();
    assert_eq!(json!(replay.state()), json!(state));
    // The next Schedule uses the saved options and clears the kept results.
    let mut next = replay;
    next.schedule().unwrap();
    let calculation = next.state().calculation.as_ref().unwrap();
    assert_eq!(calculation.settings_sha256, sam_domain::sha256(&serde_json::to_vec(&changed).unwrap()));
    assert!(next.state().prior_options_schedule_v1.is_none());
}

#[test]
fn returning_to_the_earlier_options_shows_the_earlier_results_again() {
    let p = stored(true);
    let first = with(&p, |s| s.make_open_ended_critical = true);
    let a = stage(&p, vec![change(&first)], false).unwrap();
    let p2 = ProjectRevision { revision: 2, state: a.state().clone() };
    // A third value keeps the results of the first options as they were.
    let second = with(&p, |s| s.critical_threshold_hours = 4);
    let b = stage(&p2, vec![change(&second)], false).unwrap();
    assert_eq!(json!(b.state().prior_options_schedule_v1.as_ref().unwrap().calculation), json!(p.state.calculation.clone().unwrap()));
    // Restoring the options that produced the kept results brings those results back.
    let p3 = ProjectRevision { revision: 3, state: b.state().clone() };
    let restored = stage(&p3, vec![change(&settings(&p))], false).unwrap();
    assert_eq!(json!(restored.state().calculation), json!(p.state.calculation));
    assert!(restored.state().prior_options_schedule_v1.is_none());
}

#[test]
fn a_native_project_saves_the_standard_options_and_refuses_the_rest_in_plain_words() {
    let p = stored(false);
    // The standard options are admitted (a no-change save keeps the project as it is).
    let same = stage(&p, vec![change(&settings(&p))], false).unwrap();
    assert!(!same.dirty());
    // New projects use the rules since E1: they take ignored external relationships and Progress Override,
    // and refuse only what the rules cannot calculate yet.
    let changed = with(&p, |s| { s.ignore_external_relationships = true; s.progress_mode = "progress_override".into(); s.multiple_float_paths = true; });
    let error = stage(&p, vec![change(&changed)], false).err().unwrap();
    assert!(error.contains("Calculate multiple float paths"), "{error}");
    for label in ["Ignore relationships to and from other projects", "When scheduling progressed activities use"] {
        assert!(!error.contains(label), "{error}");
    }
    let admitted = with(&p, |s| { s.ignore_external_relationships = true; s.progress_mode = "progress_override".into(); });
    assert!(stage(&p, vec![change(&admitted)], false).is_ok());
    assert!(error.contains("Nothing was saved"), "{error}");
    assert!(!error.contains('_') && !error.contains("true") && !error.contains("false"), "{error}");
    assert_eq!(json!(reopened(&p).state()), json!(p.state));
}

#[test]
fn options_the_compat_rules_cannot_calculate_and_a_change_of_rules_are_refused() {
    let p = stored(true);
    let refusals: Vec<(ScheduleSettings, &str)> = vec![
        (with(&p, |s| s.multiple_float_paths = true), "Calculate multiple float paths"),
        (with(&p, |s| s.critical_method = "unknown".into()), "Define critical activities as"),
        (with(&p, |s| s.progress_mode = "unknown".into()), "When scheduling progressed activities use"),
        (with(&p, |s| s.start_to_start_lag_from = "unknown".into()), "Calculate start-to-start lag from"),
        (with(&p, |s| s.total_float_method = "unknown".into()), "Compute Total Float as"),
        (with(&p, |s| s.lag_calendar = "unknown".into()), "Calendar for scheduling Relationship Lag"),
        (with(&p, |s| s.float_end_date = "unknown".into()), "Calculate float based on end date of"),
        (with(&p, |s| s.calculation_rules = None), "does not change how this project is calculated"),
        (with(&p, |s| s.default_project = "OTHER".into()), "default project"),
    ];
    for (settings, words) in refusals {
        let error = stage(&p, vec![change(&settings)], false).err().unwrap_or_else(|| panic!("accepted {words}"));
        assert!(error.contains(words) && error.contains("Nothing was saved"), "{error}");
    }
    assert_eq!(json!(reopened(&p).state()), json!(p.state));
    // Level resources during scheduling is calculated on the rules since Run 7 E2 (BUILT-03:
    // inline leveling after the CPM pass), so it saves; the refusal predates that.
    let level = stage(&p, vec![change(&with(&p, |s| s.level_during_scheduling = true))], false).unwrap();
    assert!(level.document().settings.level_during_scheduling);
}

#[test]
fn the_admission_agrees_with_what_the_engine_calculates() {
    // For each variant, the save admits the options exactly when the engine's own option checks
    // let a calculation run (other refusals are about the network, which these variants keep).
    for compat in [false, true] {
        let p = stored(compat);
        let input = p.state.document.input.clone();
        let variants: Vec<(&str, ScheduleSettings)> = vec![
            ("ignore", with(&p, |s| s.ignore_external_relationships = true)),
            ("open ended", with(&p, |s| s.make_open_ended_critical = true)),
            ("expected finish", with(&p, |s| s.use_expected_finish = false)),
            ("automatic", with(&p, |s| s.automatic_scheduling = true)),
            ("level", with(&p, |s| s.level_during_scheduling = true)),
            ("recalculate costs", with(&p, |s| s.recalculate_assignment_costs = true)),
            ("override", with(&p, |s| s.progress_mode = "progress_override".into())),
            ("actual dates", with(&p, |s| s.progress_mode = "actual_dates".into())),
            ("bad progress", with(&p, |s| s.progress_mode = "bad".into())),
            ("early start lag", with(&p, |s| s.start_to_start_lag_from = "early_start".into())),
            ("bad lag", with(&p, |s| s.start_to_start_lag_from = "bad".into())),
            ("threshold", with(&p, |s| s.critical_threshold_hours = 8)),
            ("finish float", with(&p, |s| s.total_float_method = "finish_float".into())),
            ("start float", with(&p, |s| s.total_float_method = "start_float".into())),
            ("bad float", with(&p, |s| s.total_float_method = "bad".into())),
            ("successor calendar", with(&p, |s| s.lag_calendar = "successor".into())),
            ("24 hour calendar", with(&p, |s| s.lag_calendar = "twenty_four_hour".into())),
            ("bad calendar", with(&p, |s| s.lag_calendar = "bad".into())),
            ("paths", with(&p, |s| s.multiple_float_paths = true)),
            ("conversion", with(&p, |s| s.admin_use_assigned_calendar_conversions = false)),
            ("forecast", with(&p, |s| s.forecast_start_during_scheduling = true)),
            ("bad critical", with(&p, |s| s.critical_method = "bad".into())),
            ("each project", with(&p, |s| s.float_end_date = "each_project".into())),
        ];
        for (name, candidate) in variants {
            let admitted = stage(&p, vec![change(&candidate)], false).is_ok();
            let calculated = sam_engine::calculate(&input, &candidate);
            let option_refusal = calculated.as_ref().err().is_some_and(|e| {
                e.contains("outside supported profile") || e.contains("not covered") || e.contains("not supported")
                    || e.contains("Unknown critical") || e.contains("not part of the original scheduling rules")
                    || e.contains("chosen first")
            });
            assert_eq!(admitted, !option_refusal, "{name} (compat {compat}): admitted {admitted}, engine {calculated:?}");
        }
    }
}

#[test]
fn saved_options_stand_alone_and_a_stale_revision_is_refused() {
    let p = stored(true);
    let changed = with(&p, |s| s.make_open_ended_critical = true);
    for (changes, schedule) in [
        (vec![change(&changed), json!({"command":"delete_activity","id":"B"})], false),
        (vec![change(&changed)], true),
    ] {
        let error = stage(&p, changes, schedule).err().unwrap();
        assert!(error.contains("saved on their own") && error.contains("Nothing was saved"), "{error}");
    }
    let request: activity_network::Request = serde_json::from_value(json!({"expected_revision": 9, "changes": [change(&changed)]})).unwrap();
    assert!(activity_network::stage(p.clone(), &request).err().unwrap().contains("Revision conflict"));
}

#[test]
fn the_desktop_review_lists_options_in_the_dialogs_words_and_keeps_the_results() {
    let p = stored(true);
    let changed = with(&p, |s| { s.make_open_ended_critical = true; s.progress_mode = "progress_override".into(); s.critical_threshold_hours = 8; });
    // A working copy that edits directly still reviews an options save first.
    let mut working = Session::new(p.state.document.clone()).unwrap();
    working.schedule().unwrap();
    let before = json!(working.state());
    let ReviewRoute::Review(preview) = working.route_for_review(Command::SaveScheduleOptions { settings: changed.clone() }).unwrap() else {
        panic!("an options save is always reviewed");
    };
    assert_eq!(json!(working.state()), before, "a Preview changes nothing");
    assert!(!preview.clears_calculation(), "the last results are kept");
    let rows: Vec<(String, String, String, String)> = preview.lines().iter().map(|l| (l.subject.clone(), l.field.clone(), l.before.clone(), l.after.clone())).collect();
    for expected in [
        ("Schedule Options", "Make open-ended activities critical", "Not selected", "Selected"),
        ("Schedule Options", "When scheduling progressed activities use", "Retained Logic", "Progress Override"),
        ("Schedule Options", "Total Float threshold", "0h", "8h"),
    ] {
        assert!(rows.iter().any(|r| (r.0.as_str(), r.1.as_str(), r.2.as_str(), r.3.as_str()) == expected), "{expected:?} in {rows:#?}");
    }
    assert!(rows.iter().any(|r| r.0 == "Calculated Dates" && r.1 == "Results" && r.2 == "Shown from the last Schedule" && r.3 == "Kept; not recalculated"), "{rows:#?}");
    for (subject, field, b, a) in &rows {
        for text in [subject, field, b, a] {
            assert!(!text.contains('_') && text != "true" && text != "false", "{text}");
        }
    }
    working.apply_review_preview(preview).unwrap();
    assert_eq!(json!(working.document().settings), json!(changed));
    assert_eq!(json!(working.state().displayed_calculation().unwrap()), json!(p.state.calculation.clone().unwrap()));
    // Undo is one step and restores the options and the results.
    assert!(working.undo());
    assert_eq!(json!(working.state()), before);
}

#[test]
fn schedule_with_options_still_works_through_its_own_reviewed_route() {
    let p = stored(true);
    let changed = with(&p, |s| s.progress_mode = "progress_override".into());
    let mut session = reopened(&p);
    session.stage_schedule_options(changed.clone()).unwrap();
    session.schedule().unwrap();
    assert_eq!(json!(session.document().settings), json!(changed));
    assert!(session.state().calculation.is_some() && session.state().prior_options_schedule_v1.is_none());
}
