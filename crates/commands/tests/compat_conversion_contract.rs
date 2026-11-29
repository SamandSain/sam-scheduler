//! A legacy project (saved by an earlier build on Sam's own rules) moves to the rules only
//! through its reviewed Preview and Commit, and a converted project keeps its identity and admits
//! only the Schedule Options its admission table names.
//!
//! Since Run 7 E1 a new project starts on the rules, so the conversion's subject is a legacy
//! project, built here as an earlier build left it: no rules identifier, no native provenance
//! record, its saved Schedule result kept. Sam's own engine was retired in E3, so that saved result
//! is calculated here by the engine on the legacy option values; a test that needs a value only
//! the retired engine gave writes it into the saved result explicitly. E2 keeps the planner's
//! options and carries progress and assignments forward.
use sam_commands::{Command, Session, activity_network, lan::{self, ProjectRevision}, new_document, compat_conversion};
use sam_domain::schedule::ScheduleSettings;
use sam_domain::workspace::ProjectState;
use sam_storage::Workspace;
use serde_json::{Value, json};

const START: &str = "2027-01-04 08:00";

fn run(s: &mut Session, value: Value) {
    s.execute(serde_json::from_value(value).unwrap()).unwrap();
}

/// A legacy project: `build` adds its network to a session on the legacy option values, the
/// engine supplies the saved result, then the state is stored as an earlier build saved it.
fn legacy_with(id: &str, name: &str, build: impl FnOnce(&mut Session)) -> ProjectRevision {
    let mut doc = new_document(id, name, START).unwrap();
    doc.settings = ScheduleSettings {
        origin: doc.settings.origin.clone(),
        calculation_rules: doc.settings.calculation_rules.clone(),
..sam_commands::default_settings(id)
    };
    let mut s = Session::new(doc).unwrap();
    build(&mut s);
    s.schedule().unwrap();
    ProjectRevision { revision: 1, state: as_legacy(s.state().clone()) }
}
fn as_legacy(mut state: ProjectState) -> ProjectState {
    let id = state.document.input.project.id.clone();
    state.document.native_compat = None;
    state.document.settings = sam_commands::default_settings(&id);
    assert!(compat_conversion::is_legacy(&state.document));
    state
}

fn network(s: &mut Session) {
    for (id, hours) in [("A", 40), ("B", 24), ("C", 16), ("D", 8)] {
        run(s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours}));
    }
    run(s, json!({"command":"link","predecessor":"A","successor":"B"}));
    run(s, json!({"command":"link","predecessor":"A","successor":"C"}));
    run(s, json!({"command":"link","predecessor":"B","successor":"D"}));
    run(s, json!({"command":"add_relationship","predecessor":"A","successor":"D","relationship_type":"SS","lag_hours":16}));
    run(s, json!({"command":"add_relationship","predecessor":"C","successor":"D","relationship_type":"FF","lag_hours":0}));
    run(s, json!({"command":"add_relationship","predecessor":"B","successor":"C","relationship_type":"SS","lag_hours":-8}));
}

/// A legacy project with an SS link, a negative lag and mixed durations, with its saved result.
fn native() -> ProjectRevision {
    legacy_with("CNV", "Conversion", network)
}

/// The same network as a new project, which starts on the rules (Run 7 E1).
fn new_project() -> ProjectRevision {
    let mut s = Session::new(new_document("CNV", "Conversion", START).unwrap()).unwrap();
    network(&mut s);
    s.schedule().unwrap();
    ProjectRevision { revision: 1, state: s.state().clone() }
}

/// The `sam_*` results the review promises: the Longest
/// Path flag, why it was not calculated, and the driving predecessors. Every other `sam_*` value is
/// SAM's own bookkeeping, which the review leaves out.
const REVIEWED_SAM: [&str; 3] = ["sam_longest_path_v1", "sam_longest_path_reason_v1", "sam_driving_preds_v1"];
fn reviewed(key: &str) -> bool {
    !key.starts_with("sam_") || REVIEWED_SAM.contains(&key)
}

/// Every calculated value that differs between two saved results, in the listing's order: the
/// fields and the `REVIEWED_SAM` results; SAM's bookkeeping fields are not reviewed values.
fn differences(before: &sam_domain::workspace::CalculatedSchedule, after: &sam_domain::workspace::CalculatedSchedule) -> Vec<(String, String, String, String)> {
    use std::collections::BTreeMap;
    let rows = |c: &sam_domain::workspace::CalculatedSchedule| c.activities.iter().map(|a| {
        (a.key.activity.clone(), a.values.iter().filter(|(k, _)| reviewed(k)).map(|(k, v)| (k.clone(), v.clone())).collect::<BTreeMap<_, _>>())
    }).collect::<BTreeMap<_, _>>();
    let (old, new) = (rows(before), rows(after));
    let mut out = vec![];
    for (id, a) in &new {
        let b = &old[id];
        for (key, value) in a {
            if b.get(key) != Some(value) {
                out.push((id.clone(), key.clone(), b.get(key).cloned().unwrap_or_else(|| "(none)".into()), value.clone()));
            }
        }
    }
    out
}

fn stage(p: &ProjectRevision, revision: i64, changes: Vec<Value>) -> Result<Session, String> {
    let request: activity_network::Request =
        serde_json::from_value(json!({"expected_revision": revision, "changes": changes, "schedule": false})).unwrap();
    activity_network::stage(p.clone(), &request)
}
fn refusal(result: Result<Session, String>) -> String {
    match result {
        Ok(_) => panic!("expected a refusal"),
        Err(error) => error,
    }
}
fn convert(p: &ProjectRevision) -> Result<Session, String> {
    stage(p, p.revision, vec![json!({"command":"convert_to_source_rules"})])
}
fn converted() -> ProjectRevision {
    let staged = convert(&native()).unwrap();
    ProjectRevision { revision: 2, state: staged.state().clone() }
}
fn options(p: &ProjectRevision, edit: impl FnOnce(&mut ScheduleSettings)) -> Value {
    let mut s = p.state.document.settings.clone();
    edit(&mut s);
    json!({"command":"save_schedule_options","settings":s})
}

#[test]
fn conversion_lists_the_options_and_every_recalculated_value_and_the_next_schedule_uses_the_compat_rules() {
    let p = native();
    assert!(p.state.document.settings.calculation_rules.is_none());
    let old = p.state.calculation.clone().unwrap();
    let staged = convert(&p).unwrap();
    let state = staged.state();
    let settings = &state.document.settings;
    assert_eq!(settings.calculation_rules.as_deref(), Some(sam_engine::compat::RULES));
    assert_eq!(settings.origin, compat_conversion::CONVERTED_ORIGIN);
    assert!(compat_conversion::is_converted(&state.document));
    // E2 keeps the planner's options: only the rules and the provenance change.
    assert_eq!((settings.start_to_start_lag_from.as_str(), settings.total_float_method.as_str()), ("actual_start", "smallest_of_start_and_finish"));
    // The inputs are exactly as they were; only the options and the calculation change.
    assert_eq!(json!(state.document.input), json!(p.state.document.input));
    let calc = state.calculation.as_ref().unwrap();
    assert_eq!(calc.profile, sam_engine::compat::PROFILE);
    let report = state.compat_conversion_v2.as_ref().unwrap();
    assert_eq!(report.source_revision, Some(1));
    let names: Vec<&str> = report.options.iter().map(|o| o.option.as_str()).collect();
    assert_eq!(names, ["Scheduling rules", "Scheduling provenance"], "{report:#?}");
    // Every value that differs from the saved result is listed, and nothing else.
    let listed: Vec<_> = report.dates.iter().map(|d| (d.activity.clone(), d.field.clone(), d.before.clone(), d.after.clone())).collect();
    assert_eq!(listed, differences(&old, calc), "{report:#?}");
    // The next Schedule runs the rules; the conversion's record stays with its revision.
    let mut s = Session::from_persisted_state(state.clone(), 2).unwrap();
    s.schedule().unwrap();
    assert_eq!(s.state().calculation.as_ref().unwrap().profile, sam_engine::compat::PROFILE);
    assert!(s.state().calculation.as_ref().unwrap().compat_conversion_v1.is_none());
}

#[test]
fn conversion_carries_progress_and_refuses_a_project_on_the_compat_rules_a_mixed_request_and_a_stale_revision() {
    // Progress: E2 moves started and completed work to the rules, keeping the recorded actuals
    // (it was refused before E2).
    let base = native();
    let s = stage(&base, 1, vec![json!({"command":"activity_progress","id":"A","status":"in_progress","actual_start":"2027-01-04 08:00","actual_finish":null,"remaining_duration_hours":24})]).unwrap();
    let progressed = ProjectRevision { revision: 2, state: s.state().clone() };
    let moved = convert(&progressed).unwrap();
    assert!(compat_conversion::is_converted(moved.document()));
    assert_eq!(json!(moved.document().input), json!(progressed.state.document.input));
    // Already on the rules: a converted project, and a new project, which starts on them.
    for p in [converted(), new_project()] {
        let error = refusal(convert(&p));
        assert!(error.contains("does not use SAM's legacy native rules") && error.contains("Nothing was changed"), "{error}");
    }
    // Another change in the same request, or a Schedule with it.
    let p = native();
    for (changes, schedule) in [
        (vec![json!({"command":"convert_to_source_rules"}), json!({"command":"delete_activity","id":"D"})], false),
        (vec![json!({"command":"convert_to_source_rules"})], true),
    ] {
        let request: activity_network::Request =
            serde_json::from_value(json!({"expected_revision": 1, "changes": changes, "schedule": schedule})).unwrap();
        let error = refusal(activity_network::stage(p.clone(), &request));
        assert!(error.contains("its own review") && error.contains("Nothing was saved"), "{error}");
    }
    // A stale revision.
    assert!(stage(&p, 2, vec![json!({"command":"convert_to_source_rules"})]).is_err());
    // The source project is untouched by every refusal.
    assert!(p.state.document.settings.calculation_rules.is_none());
}

#[test]
fn no_generic_route_moves_a_project_to_the_compat_rules() {
    let p = native();
    let mut settings = p.state.document.settings.clone();
    settings.calculation_rules = Some(sam_engine::compat::RULES.into());
    for command in [
        Command::ConvertToCompatRules,
        Command::Settings { settings: settings.clone() },
        Command::SaveScheduleOptions { settings: settings.clone() },
    ] {
        let mut s = Session::from_persisted_state(p.state.clone(), 1).unwrap();
        let before = json!(s.state());
        assert!(s.execute(command).is_err());
        assert_eq!(json!(s.state()), before);
        assert!(!s.dirty());
    }
    // A Schedule that carries options may not change the calculation rules either.
    let request = lan::ScheduleRequest { expected_revision: 1, edit: None, data_date: None, options: Some(settings) };
    let error = lan::schedule_project(p.clone(), request, Default::default()).unwrap_err();
    assert!(error.contains("does not change how this project is calculated"), "{error}");
}

#[test]
fn a_converted_project_admits_only_the_options_its_table_names() {
    let p = converted();
    // Admitted values save, and the last results are kept.
    for edit in [
        (|s: &mut ScheduleSettings| s.critical_method = "longest_path".into()) as fn(&mut ScheduleSettings),
        |s| s.critical_threshold_hours = 40,
        |s| s.total_float_method = "start_float".into(),
        |s| s.make_open_ended_critical = true,
        |s| s.ignore_external_relationships = true,
        |s| s.start_to_start_lag_from = "actual_start".into(),
        |s| s.progress_mode = "progress_override".into(),
        |s| s.automatic_scheduling = true,
        // EF-1: The 22.12 release calculates both values of Use Expected Finish Dates.
        |s| s.use_expected_finish = false,
    ] {
        assert!(stage(&p, 2, vec![options(&p, edit)]).is_ok());
    }
    // Everything else is refused at Preview, in the dialog's words, with nothing written.
    let refused: [(fn(&mut ScheduleSettings), &str); 5] = [
        (|s| s.progress_mode = "bad_mode".into(), "When scheduling progressed activities use"),
        (|s| s.total_float_method = "smallest_of_start_and_finish".into(), "Compute Total Float as"),
        (|s| s.float_end_date = "all_projects".into(), "Calculate float based on end date of"),
        (|s| s.lag_calendar = "successor".into(), "Calendar for scheduling Relationship Lag"),
        (|s| s.multiple_float_paths = true, "Calculate multiple float paths"),
    ];
    // Later slices admitted some of these on the rules (B33 lag calendars, B07 float paths, B03 group float
    // scope); an unknown progress mode is always refused, and any option still refused names itself.
    for (i, (edit, label)) in refused.into_iter().enumerate() {
        match stage(&p, 2, vec![options(&p, edit)]) {
            Ok(_) => assert!(i > 0, "an unknown progress mode was admitted"),
            Err(error) => assert!(error.contains(label) && error.contains("Nothing was saved"), "{error}"),
        }
    }
    // A Schedule that carries a non-admitted option refuses too, and so does a stale Settings
    // command left in the document: the next Schedule never runs it.
    let mut settings = p.state.document.settings.clone();
    settings.progress_mode = "bad_mode".into();
    let request = lan::ScheduleRequest { expected_revision: 2, edit: None, data_date: None, options: Some(settings) };
    // Since E3 one options registry refuses it for every project on the rules, naming the option.
    let error = lan::schedule_project(p.clone(), request, Default::default()).unwrap_err();
    assert!(error.contains("When scheduling progressed activities use") && error.contains("Nothing was saved"), "{error}");
    let mut forged = p.state.clone();
    forged.document.settings.progress_mode = "bad_mode".into();
    forged.calculation = None;
    let mut s = Session::from_persisted_state(forged, 2).unwrap();
    let before = json!(s.state());
    // The Schedule refuses it; since E3 the engine's option check names the value.
    let error = s.schedule().unwrap_err();
    assert!(error.contains("When scheduling progressed activities use") || error.contains("Progressed-activity option \"bad_mode\""), "{error}");
    assert_eq!(json!(s.state()), before, "a refused Schedule writes nothing");
}

#[test]
fn an_imported_compat_project_keeps_what_its_rules_admit_today() {
    let mut doc = new_document("IMP", "Imported", START).unwrap();
    doc.settings.calculation_rules = Some(sam_engine::compat::RULES.into());
    let mut s = Session::new(doc).unwrap();
    run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}));
    s.schedule().unwrap();
    let p = ProjectRevision { revision: 1, state: s.state().clone() };
    assert!(!compat_conversion::is_converted(&p.state.document));
    assert!(stage(&p, 1, vec![options(&p, |s| s.progress_mode = "progress_override".into())]).is_ok());
}

#[test]
fn sqlite_reopens_a_converted_project_and_the_next_schedule_uses_the_compat_rules() {
    let path = std::env::temp_dir().join(format!("sam-compat-conversion-{}.db", std::process::id()));
    let mut store = Workspace::create(&path).unwrap();
    let legacy = legacy_with("CNV", "Conversion", |s| {
        for (id, hours) in [("A", 40), ("B", 24)] {
            run(s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours}));
        }
        run(s, json!({"command":"link","predecessor":"A","successor":"B"}));
    });
    store.create_projects([&legacy.state]).unwrap();
    assert_eq!(store.history("CNV").unwrap(), [1]);
    let current = Session::open(&store, "CNV").unwrap();
    let mut staged = convert(&ProjectRevision { revision: 1, state: current.state().clone() }).unwrap();
    // A rival save makes the approved Preview stale: nothing is written.
    let mut rival = Session::open(&store, "CNV").unwrap();
    rival.allow_direct_family_editing();
    run(&mut rival, json!({"command":"upsert_activity","previous_id":"B","id":"B","name":"B","wbs":"ROOT","duration_hours":32}));
    rival.save(&mut store).unwrap();
    assert!(staged.save(&mut store).is_err());
    assert_eq!(store.history("CNV").unwrap(), [2, 1]);
    assert!(Session::open(&store, "CNV").unwrap().document().settings.calculation_rules.is_none());
    // Preview again from the new head and Commit: one new revision.
    let current = Session::open(&store, "CNV").unwrap();
    let mut staged = convert(&ProjectRevision { revision: 2, state: current.state().clone() }).unwrap();
    assert_eq!(staged.save(&mut store).unwrap(), 3);
    let mut reopened = Session::open(&store, "CNV").unwrap();
    assert_eq!(reopened.document().settings.calculation_rules.as_deref(), Some(sam_engine::compat::RULES));
    assert_eq!(reopened.state().calculation.as_ref().unwrap().profile, sam_engine::compat::PROFILE);
    reopened.schedule().unwrap();
    assert_eq!(reopened.state().calculation.as_ref().unwrap().profile, sam_engine::compat::PROFILE);
    drop(store);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn the_listing_names_every_value_that_differs_and_nothing_else() {
    let mut after = converted().state.calculation.unwrap();
    // The Longest Path flag and the driving predecessors are results the review lists (N7).
    after.activities[1].values.insert("sam_longest_path_v1".into(), "Y".into());
    after.activities[1].values.insert("sam_driving_preds_v1".into(), "A".into());
    let mut before = after.clone();
    before.activities[0].values.insert("early_start_date".into(), "2027-01-01 08:00".into());
    before.activities[1].values.insert("sam_longest_path_v1".into(), "N".into());
    before.activities[1].values.remove("sam_driving_preds_v1");
    // SAM's own bookkeeping is not listed, whatever it holds.
    before.activities[1].values.insert("sam_driving_endpoints_v1".into(), "3".into());
    before.activities[1].values.insert("sam_longest_path_probe_v1".into(), "Y".into());
    before.activities[2].values.insert("total_float_hr_cnt".into(), "-8".into());
    before.activities[2].values.insert("sam_native_only".into(), "x".into());
    before.activities[3].values.remove("late_end_date");
    let listed = compat_conversion::date_changes(Some(&before), Some(&after));
    let found: Vec<_> = listed.iter().map(|d| (d.activity.as_str(), d.field.as_str(), d.before.as_str())).collect();
    assert_eq!(found, [
        (after.activities[0].key.activity.as_str(), "early_start_date", "2027-01-01 08:00"),
        (after.activities[1].key.activity.as_str(), "sam_driving_preds_v1", "(none)"),
        (after.activities[1].key.activity.as_str(), "sam_longest_path_v1", "N"),
        (after.activities[2].key.activity.as_str(), "total_float_hr_cnt", "-8"),
        (after.activities[3].key.activity.as_str(), "late_end_date", "(none)"),
    ]);
}

/// Fix-05 review N7: the review lists every changed result value it
/// promises, SAM's Longest Path flag and driving predecessors included. A legacy project whose
/// options ask for Longest Path, with a saved result that holds no Longest Path flag, converts and
/// lists each activity's flag and driving predecessors; SAM's own bookkeeping stays out.
#[test]
fn the_listing_names_longest_path_and_driving_changes_and_leaves_sams_bookkeeping_out() {
    let mut p = native();
    p.state.document.settings.critical_method = "longest_path".into();
    let old = p.state.calculation.clone().unwrap();
    assert!(old.activities.iter().all(|a| !a.values.contains_key("sam_longest_path_v1") && !a.values.contains_key("sam_driving_preds_v1")), "the saved result holds no Longest Path flag");
    let staged = convert(&p).unwrap();
    let calc = staged.state().calculation.as_ref().unwrap();
    let report = staged.state().compat_conversion_v2.as_ref().unwrap();
    let listed: Vec<_> = report.dates.iter().map(|d| (d.activity.clone(), d.field.clone(), d.before.clone(), d.after.clone())).collect();
    assert_eq!(listed, differences(&old, calc), "{report:#?}");
    for row in &calc.activities {
        let id = row.key.activity.as_str();
        for key in ["sam_longest_path_v1", "sam_driving_preds_v1"] {
            let value = row.values.get(key).unwrap_or_else(|| panic!("{id}: the rules save {key} when Longest Path is asked for"));
            assert!(listed.iter().any(|(a, f, b, v)| a == id && f == key && b == "(none)" && v == value), "{id} {key}: {report:#?}");
        }
    }
    assert!(listed.iter().all(|(_, field, _, _)| reviewed(field)), "{report:#?}");
}

#[test]
fn a_project_with_resource_assignments_converts_with_its_assignments_kept() {
    // E2 carries assignments forward verbatim (refused before E2; the rules calculate them since E3).
    let base = native();
    let request: sam_commands::resource_network::Request = serde_json::from_value(json!({"expected_revision": 1, "schedule": false, "changes": [
        {"command":"add_resource","id":"R1","name":"R1","resource_type":"labor"},
        {"command":"add_resource_assignment","activity_id":"A","resource_id":"R1","planned_units_hours":"8","remaining_units_hours":"8"}]})).unwrap();
    let s = sam_commands::resource_network::stage(base, &request).unwrap();
    let p = ProjectRevision { revision: 2, state: s.state().clone() };
    let moved = convert(&p).unwrap();
    assert!(compat_conversion::is_converted(moved.document()));
    assert_eq!(json!(moved.document().input), json!(p.state.document.input));
    assert_eq!(json!(moved.document().resource_directory), json!(p.state.document.resource_directory));
    assert!(p.state.document.settings.calculation_rules.is_none(), "the source revision is untouched");
}

/// A Schedule that carries options, through the shared route and a session, with its result.
fn schedule_with(p: &ProjectRevision, revision: i64, edit: impl FnOnce(&mut ScheduleSettings)) -> String {
    let mut settings = p.state.document.settings.clone();
    edit(&mut settings);
    let request = lan::ScheduleRequest { expected_revision: revision, edit: None, data_date: None, options: Some(settings.clone()) };
    let error = lan::schedule_project(p.clone(), request, Default::default()).unwrap_err();
    // The same options through a session: refused, and the session holds exactly what it did.
    let mut session = Session::from_persisted_state(p.state.clone(), revision).unwrap();
    let before = json!(session.state());
    assert_eq!(session.stage_schedule_options(settings).unwrap_err(), error);
    assert_eq!(json!(session.state()), before);
    assert!(!session.dirty());
    error
}

#[test]
fn a_schedule_never_changes_the_label_or_default_project_that_marks_a_converted_project() {
    let p = converted();
    assert!(compat_conversion::is_converted(&p.state.document));
    // Only the source label, only the default project, and the label together with options the
    // table does not admit: each refused at Preview, in plain words, nothing written.
    let error = schedule_with(&p, 2, |s| s.origin = "Escape probe label".into());
    assert!(error.contains("source label") && error.contains("Nothing was saved"), "{error}");
    let error = schedule_with(&p, 2, |s| s.default_project = "OTHER".into());
    assert!(error.contains("default project") && error.contains("Nothing was saved"), "{error}");
    let error = schedule_with(&p, 2, |s| { s.origin = "Escape probe label".into(); s.progress_mode = "bad_mode".into(); s.float_end_date = "all_projects".into(); });
    assert!(error.contains("source label") && error.contains("Nothing was saved"), "{error}");
    // The label and the rules together are refused as well.
    let error = schedule_with(&p, 2, |s| { s.origin = "Escape probe label".into(); s.calculation_rules = None; });
    assert!(error.contains("does not change how this project is calculated"), "{error}");
    // The same values through the options save and through generic Settings commands.
    for edit in [
        (|s: &mut ScheduleSettings| s.origin = "Escape probe label".into()) as fn(&mut ScheduleSettings),
        |s| s.default_project = "OTHER".into(),
    ] {
        assert!(stage(&p, 2, vec![options(&p, edit)]).is_err());
        let mut settings = p.state.document.settings.clone();
        edit(&mut settings);
        for command in [Command::Settings { settings: settings.clone() }, Command::SaveScheduleOptions { settings }] {
            let mut s = Session::from_persisted_state(p.state.clone(), 2).unwrap();
            let before = json!(s.state());
            assert!(s.execute(command).is_err());
            assert_eq!(json!(s.state()), before);
            assert!(!s.dirty());
        }
    }
    assert!(compat_conversion::is_converted(&p.state.document));
}

#[test]
fn a_native_project_cannot_take_the_converted_label_or_a_new_default_project_through_a_schedule() {
    let p = new_project();
    for edit in [
        (|s: &mut ScheduleSettings| s.origin = compat_conversion::CONVERTED_ORIGIN.into()) as fn(&mut ScheduleSettings),
        |s| s.default_project = "OTHER".into(),
    ] {
        let error = schedule_with(&p, 1, edit);
        assert!(error.contains("Nothing was saved"), "{error}");
    }
    assert!(!compat_conversion::is_converted(&p.state.document));
}

#[test]
fn a_project_groups_saved_options_reach_a_converted_project_only_through_the_group_preview() {
    use sam_commands::project_group::{persist_options, preview_options, SavedOptions};
    let path = std::env::temp_dir().join(format!("sam-compat-conversion-group-{}.db", std::process::id()));
    let mut store = Workspace::create(&path).unwrap();
    // CNV: a converted project. SRC: a project already on the rules whose options carry
    // Progress Override.
    let c = legacy_with("CNV", "Conversion", |s| {
        run(s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}));
    });
    store.create_projects([&c.state]).unwrap();
    let current = Session::open(&store, "CNV").unwrap();
    let mut staged = convert(&ProjectRevision { revision: 1, state: current.state().clone() }).unwrap();
    assert_eq!(staged.save(&mut store).unwrap(), 2);
    let mut doc = new_document("SRC", "Source", START).unwrap();
    doc.settings.calculation_rules = Some(sam_engine::compat::RULES.into());
    doc.settings.progress_mode = "actual_dates".into();
    let mut src = Session::new(doc).unwrap();
    run(&mut src, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}));
    src.schedule().unwrap();
    src.save(&mut store).unwrap();
    let mut m0 = Session::open(&store, "CNV").unwrap();
    let mut m1 = Session::open(&store, "SRC").unwrap();
    let history = (store.history("CNV").unwrap(), store.history("SRC").unwrap());
    // A save without the matching Preview writes nothing on either project.
    let error = match persist_options(&mut store, &mut [&mut m0, &mut m1], "SRC", SavedOptions::Selected, "") { Ok(_) => panic!("expected a refusal"), Err(error) => error };
    assert!(error.contains("Preview") && error.contains("nothing was saved"), "{error}");
    assert_eq!((store.history("CNV").unwrap(), store.history("SRC").unwrap()), history);
    let reopened = Session::open(&store, "CNV").unwrap();
    assert!(compat_conversion::is_converted(reopened.document()));
    assert_eq!(reopened.document().settings.progress_mode, "retained_logic");
    // Since E3 a converted project admits options through the same registry as every project on
    // the rules (its narrower table is gone), so the previewed group options save, and the
    // project keeps its identity: still converted, its own default project and source label.
    let preview = preview_options(&[&mut m0, &mut m1], "SRC", SavedOptions::Selected).unwrap();
    persist_options(&mut store, &mut [&mut m0, &mut m1], "SRC", SavedOptions::Selected, &preview.preview_sha256).unwrap();
    let reopened = Session::open(&store, "CNV").unwrap();
    assert!(compat_conversion::is_converted(reopened.document()));
    let settings = &reopened.document().settings;
    assert_eq!((settings.progress_mode.as_str(), settings.default_project.as_str(), settings.origin.as_str()), ("actual_dates", "CNV", compat_conversion::CONVERTED_ORIGIN));
    drop(store);
    std::fs::remove_file(path).unwrap();
}

/// A network whose Mandatory Finish activity differs between the two rule sets: Sam's own rules
/// measure its Free Float to the successor, the rules give an unstarted Mandatory Finish
/// activity 0. P (8h) then Q (16h); R (8h) starts 4h after P starts (SS) and must finish
/// 2027-01-06 12:00; S (8h) follows Q and R (FS). Working time is Monday to Friday, 08:00-12:00
/// and 13:00-17:00, so R finishes on Wednesday at noon and S starts on Thursday at 08:00: the gap
/// that Sam's own rules call Free Float is Wednesday 13:00-17:00, 4 hours.
#[test]
fn the_listing_of_a_mandatory_finish_network_names_exactly_the_values_that_change() {
    let mut p = legacy_with("MFN", "Mandatory finish network", |s| {
        for (id, hours) in [("P", 8), ("Q", 16), ("R", 8), ("S", 8)] {
            run(s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours}));
        }
        run(s, json!({"command":"link","predecessor":"P","successor":"Q"}));
        run(s, json!({"command":"add_relationship","predecessor":"P","successor":"R","relationship_type":"SS","lag_hours":4}));
        run(s, json!({"command":"link","predecessor":"Q","successor":"S"}));
        run(s, json!({"command":"link","predecessor":"R","successor":"S"}));
        run(s, json!({"command":"mandatory_finish","id":"R","date":"2027-01-06 12:00"}));
    });
    let value = |calc: &sam_domain::workspace::CalculatedSchedule, id: &str, key: &str| {
        calc.activities.iter().find(|a| a.key.activity == id).unwrap().values.get(key).cloned().unwrap()
    };
    // The saved result holds the 4 hours Sam's own rules gave R (worked above); the rules give 0.
    let saved = p.state.calculation.as_mut().unwrap();
    assert_eq!(value(saved, "R", "free_float_hr_cnt"), "0");
    saved.activities.iter_mut().find(|a| a.key.activity == "R").unwrap().values.insert("free_float_hr_cnt".into(), "4".into());
    let old = p.state.calculation.clone().unwrap();
    let staged = convert(&p).unwrap();
    let calc = staged.state().calculation.as_ref().unwrap();
    let report = staged.state().compat_conversion_v2.as_ref().unwrap();
    assert_eq!(report.dates.len(), 1, "{report:#?}");
    let d = &report.dates[0];
    assert_eq!((d.activity.as_str(), d.field.as_str(), d.before.as_str(), d.after.as_str()), ("R", "free_float_hr_cnt", "4", "0"));
    // Every other reviewed value equals the saved result, activity by activity.
    for row in &calc.activities {
        for (key, v) in row.values.iter().filter(|(k, _)| reviewed(k)) {
            if (row.key.activity.as_str(), key.as_str()) != ("R", "free_float_hr_cnt") {
                assert_eq!(&value(&old, &row.key.activity, key), v, "{} {key}", row.key.activity);
            }
        }
    }
}

/// An As Late As Possible activity with a signed Finish-to-Finish lag is a second natural
/// difference between the two rule sets. The listing names every value that differs, activity by
/// activity, and nothing else.
#[test]
fn the_listing_of_an_as_late_as_possible_network_with_a_signed_ff_lag_names_exactly_the_values_that_change() {
    let p = legacy_with("ALP", "As late as possible network", |s| {
        for (id, hours, kind) in [("G", 0, Some("start_milestone")), ("A", 24, None), ("F", 12, None), ("E", 0, Some("finish_milestone"))] {
            match kind {
                Some(kind) => run(s, json!({"command":"upsert_typed_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","activity_type":kind,"duration_hours":hours})),
                None => run(s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours})),
            }
        }
        run(s, json!({"command":"add_relationship","predecessor":"G","successor":"A","relationship_type":"SS","lag_hours":0}));
        run(s, json!({"command":"link","predecessor":"A","successor":"E"}));
        run(s, json!({"command":"add_relationship","predecessor":"G","successor":"F","relationship_type":"FS","lag_hours":4}));
        run(s, json!({"command":"add_relationship","predecessor":"F","successor":"E","relationship_type":"FF","lag_hours":-3}));
        run(s, json!({"command":"as_late_as_possible","id":"F","enabled":true}));
    });
    let old = p.state.calculation.clone().unwrap();
    let staged = convert(&p).unwrap();
    let calc = staged.state().calculation.as_ref().unwrap();
    let report = staged.state().compat_conversion_v2.as_ref().unwrap();
    // The retired engine no longer runs (E3), so the saved result here is the one on the same
    // options and the listing must name exactly the values that differ from it (a saved value that
    // differs is proved on the Mandatory Finish network above).
    let listed: Vec<_> = report.dates.iter().map(|d| (d.activity.clone(), d.field.clone(), d.before.clone(), d.after.clone())).collect();
    assert_eq!(listed, differences(&old, calc), "{report:#?}");
}

/// A document written by hand that already says it uses the rules: no file behind it.
fn written_by_hand(label: &str, edit: impl FnOnce(&mut ScheduleSettings)) -> sam_domain::workspace::ProjectDocument {
    let mut doc = native().state.document;
    doc.settings.calculation_rules = Some(sam_engine::compat::RULES.into());
    doc.settings.origin = label.into();
    edit(&mut doc.settings);
    doc
}

#[test]
fn a_sam_document_that_says_compat_is_admitted_only_as_the_conversions_own_project_on_every_open_route() {
    use sam_commands::{import_project, import_workspace_projects};
    let dir = std::env::temp_dir().join(format!("sam-compat-open-routes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |name: &str, doc: &sam_domain::workspace::ProjectDocument| {
        let path = dir.join(name);
        std::fs::write(&path, serde_json::to_vec(doc).unwrap()).unwrap();
        path
    };
    // Workspace import of a Sam document: the conversion's own project and a native one come in; a
    // hand-written one, and one that holds an option the table does not admit, are refused.
    let made = converted().state.document;
    assert!(compat_conversion::is_converted(&made));
    assert!(import_project(&file("converted.sam.json", &made)).is_ok());
    assert!(import_project(&file("native.sam.json", &native().state.document)).is_ok());
    let hand = written_by_hand("Hand written project", |_| {});
    // E2 words the refusal as rules and provenance that do not agree (compat_conversion::require_conversion_record).
    let error = import_project(&file("hand.sam.json", &hand)).unwrap_err();
    assert!(error.contains("scheduling rules and provenance do not agree") && error.contains("Nothing was created"), "{error}");
    assert!(!error.contains('_'), "plain words only: {error}");
    let bad = written_by_hand(compat_conversion::CONVERTED_ORIGIN, |s| s.progress_mode = "bad_mode".into());
    let error = import_project(&file("bad.sam.json", &bad)).unwrap_err();
    assert!(error.contains("When scheduling progressed activities use") && error.contains("Nothing was created"), "{error}");
    let other = written_by_hand(compat_conversion::CONVERTED_ORIGIN, |s| s.default_project = "ELSEWHERE".into());
    let error = import_project(&file("other.sam.json", &other)).unwrap_err();
    assert!(error.to_lowercase().contains("default project"), "{error}");
    // The conversion's own label on a document with only admitted options is the record the table governs.
    let labelled = written_by_hand(compat_conversion::CONVERTED_ORIGIN, |s| { s.start_to_start_lag_from = "early_start".into(); s.total_float_method = "finish_float".into(); });
    assert!(compat_conversion::is_converted(&labelled));
    assert!(import_project(&file("labelled.sam.json", &labelled)).is_ok());

    // A batch import (several projects at once) creates nothing when any one is refused.
    let path = dir.join("batch.db");
    let mut store = Workspace::create(&path).unwrap();
    let mut second = native().state.document;
    second.input.project.id = "CNV2".into();
    second.settings.default_project = "CNV2".into();
    let mut third = hand.clone();
    third.input.project.id = "CNV3".into();
    third.settings.default_project = "CNV3".into();
    let error = import_workspace_projects(&mut store, vec![second.clone(), third]).unwrap_err();
    assert!(error.contains("Nothing was created"), "{error}");
    assert!(store.list().unwrap().is_empty(), "a refused batch creates no project");
    assert_eq!(import_workspace_projects(&mut store, vec![second]).unwrap().len(), 1);

    // Restore of an earlier revision: a hand-written earlier revision is refused with the project
    // unchanged; the conversion's own earlier revision restores.
    let mut legacy = Session::new(written_by_hand("Hand written project", |s| s.default_project = "CNV".into())).unwrap();
    legacy.save(&mut store).unwrap();
    let mut s = Session::open(&store, "CNV").unwrap();
    run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"Z","name":"Z","wbs":"ROOT","duration_hours":8}));
    s.save(&mut store).unwrap();
    let history = store.history("CNV").unwrap();
    let error = Session::recover(&store, "CNV", 1).err().expect("refused");
    assert!(error.contains("scheduling rules and provenance do not agree") && error.contains("Nothing was restored"), "{error}");
    let mut open = Session::open(&store, "CNV").unwrap();
    let error = open.restore(&store, 1).unwrap_err();
    assert!(error.contains("Nothing was restored"), "{error}");
    assert!(!open.dirty());
    assert_eq!(store.history("CNV").unwrap(), history);

    let own = legacy_with("OWN", "Own", |c| {
        run(c, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}));
    });
    store.create_projects([&own.state]).unwrap();
    let mut staged = convert(&ProjectRevision { revision: 1, state: Session::open(&store, "OWN").unwrap().state().clone() }).unwrap();
    assert_eq!(staged.save(&mut store).unwrap(), 2);
    let mut later = Session::open(&store, "OWN").unwrap();
    run(&mut later, json!({"command":"upsert_activity","previous_id":null,"id":"B","name":"B","wbs":"ROOT","duration_hours":8}));
    later.save(&mut store).unwrap();
    let back = Session::recover(&store, "OWN", 2).unwrap();
    assert!(compat_conversion::is_converted(back.document()));
    let mut open = Session::open(&store, "OWN").unwrap();
    open.restore(&store, 2).unwrap();
    assert!(compat_conversion::is_converted(open.document()));
    drop(store);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A document in the conversion's own record (its label, its own default project, admitted options).
fn in_the_conversions_record(mut doc: sam_domain::workspace::ProjectDocument) -> sam_domain::workspace::ProjectDocument {
    doc.settings.calculation_rules = Some(sam_engine::compat::RULES.into());
    doc.settings.origin = compat_conversion::CONVERTED_ORIGIN.into();
    doc.settings.start_to_start_lag_from = "early_start".into();
    doc.settings.total_float_method = "finish_float".into();
    doc
}

#[test]
fn a_document_in_the_conversions_record_enters_with_what_the_compat_rules_now_calculate() {
    use sam_commands::{import_project, import_workspace_projects};
    let dir = std::env::temp_dir().join(format!("sam-compat-eligible-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |name: &str, doc: &sam_domain::workspace::ProjectDocument| {
        let path = dir.join(name);
        std::fs::write(&path, serde_json::to_vec(doc).unwrap()).unwrap();
        path
    };
    // Resource assignments.
    let request: sam_commands::resource_network::Request = serde_json::from_value(json!({"expected_revision": 1, "schedule": false, "changes": [
        {"command":"add_resource","id":"R1","name":"R1","resource_type":"labor"},
        {"command":"add_resource_assignment","activity_id":"A","resource_id":"R1","planned_units_hours":"8","remaining_units_hours":"8"}]})).unwrap();
    let with_resources = in_the_conversions_record(sam_commands::resource_network::stage(native(), &request).unwrap().state().document.clone());
    // A Level of Effort activity.
    let mut loe = in_the_conversions_record(native().state.document);
    loe.input.activities.iter_mut().find(|a| a.id == "C").unwrap().activity_type = "level_of_effort".into();
    // E2 converts every legacy state, assignments included, and since E3 the rules calculate
    // assignments and Level of Effort activities, so the old "held beyond the rules" refusal is
    // gone: the documents enter intact.
    for (name, doc) in [("resources.sam.json", &with_resources), ("loe.sam.json", &loe)] {
        assert!(compat_conversion::is_converted(doc));
        let imported = import_project(&file(name, doc)).unwrap();
        assert_eq!(json!(imported.input), json!(doc.input), "{name}");
    }
    // A batch with such a document creates both projects.
    let mut store = Workspace::create(&dir.join("eligible.db")).unwrap();
    let mut ok = native().state.document;
    ok.input.project.id = "OKAY".into();
    ok.settings.default_project = "OKAY".into();
    let mut other = loe.clone();
    other.input.project.id = "LOE".into();
    other.settings.default_project = "LOE".into();
    assert_eq!(import_workspace_projects(&mut store, vec![ok, other]).unwrap().len(), 2);
    // The rule for progress: a converted project may gain progress after its conversion through
    // the reviewed progress route, so progress alone does not refuse a document in the record.
    let s = stage(&converted(), 2, vec![json!({"command":"activity_progress","id":"A","status":"in_progress","actual_start":"2027-01-04 08:00","actual_finish":null,"remaining_duration_hours":24})]).unwrap();
    assert!(compat_conversion::is_converted(s.document()));
    assert!(import_project(&file("progressed.sam.json", s.document())).is_ok());
    // A converted project with a Level of Effort activity schedules on the rules (E3).
    let mut held = Session::new(loe).unwrap();
    held.schedule().unwrap();
    assert_eq!(held.state().calculation.as_ref().unwrap().profile, sam_engine::compat::PROFILE);
    drop(store);
    std::fs::remove_dir_all(dir).unwrap();
}

/// legacy project whose options hold a value no rule covers (earlier builds saved free text in
/// the lag calendar and the start-to-start lag origin), in the dialog's words and with nothing
/// written; otherwise the converted revision would be refused on restore and recover. An ordinary
/// legacy project converts, and so does this one once the option is saved with a covered value.
#[test]
fn a_legacy_project_holding_an_option_value_the_compat_rules_do_not_cover_is_refused_and_converts_once_fixed() {
    assert!(compat_conversion::is_converted(convert(&native()).unwrap().document()), "an ordinary legacy project converts");
    let cases: [(fn(&mut ScheduleSettings), &str); 2] = [
        (|s| s.lag_calendar = "free text".into(), "Calendar for scheduling Relationship Lag"),
        (|s| s.start_to_start_lag_from = "free text".into(), "Calculate start-to-start lag from"),
    ];
    for (i, (edit, label)) in cases.into_iter().enumerate() {
        // Stored as an earlier build left it, without a current result for the value.
        let mut p = native();
        p.state.calculation = None;
        p.state.prior_options_schedule_v1 = None;
        edit(&mut p.state.document.settings);
        assert!(compat_conversion::is_legacy(&p.state.document));
        let path = std::env::temp_dir().join(format!("sam-compat-uncovered-{}-{i}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut store = Workspace::create(&path).unwrap();
        store.create_projects([&p.state]).unwrap();
        let saved = store.revision_payload("CNV", 1).unwrap();
        let current = ProjectRevision { revision: 1, state: Session::open(&store, "CNV").unwrap().state().clone() };
        let before = json!(current.state);
        let error = refusal(convert(&current));
        assert!(error.contains("cannot move to the source rules yet") && error.contains("do not cover") && error.contains(label) && error.contains("Nothing was changed"), "{label}: {error}");
        assert!(!error.contains('_'), "plain words only: {error}");
        assert_eq!(compat_conversion::eligible(&current.state).unwrap_err(), error, "the dialog and the reviewed route give the same refusal");
        assert_eq!(json!(current.state), before, "a refusal changes nothing");
        assert_eq!(store.history("CNV").unwrap(), [1], "a refusal writes nothing");
        assert_eq!(store.revision_payload("CNV", 1).unwrap(), saved);
        // Saved with a value the rules cover (Schedule Options admit it on Sam's own rules), the
        // project converts.
        let fixed = stage(&current, 1, vec![options(&current, |s| {
            s.lag_calendar = "predecessor".into();
            s.start_to_start_lag_from = "actual_start".into();
        })]).unwrap_or_else(|e| panic!("{label}: options save: {e}"));
        let fixed = ProjectRevision { revision: 2, state: fixed.state().clone() };
        assert!(compat_conversion::eligible(&fixed.state).is_ok());
        assert!(compat_conversion::is_converted(convert(&fixed).unwrap_or_else(|e| panic!("{label}: {e}")).document()));
        drop(store);
        let _ = std::fs::remove_file(path);
    }
}
