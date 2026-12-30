//! STRUCTURE-016 and STRUCTURE-017 (part 1): the Project Details form saves status, priority, fiscal start and
//! the Defaults tab through one command; the reviewed request previews and commits the same change; a stale
//! revision and a bad value write nothing; a new activity and a new expense take the project's defaults.
use sam_commands::{Command, Session, lan::ProjectRevision, new_document, project_record as pr};
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_domain::project_record::{ProjectStatus, effective};
use serde_json::json;
use sam_storage::Workspace;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn store() -> Workspace {
    Workspace::create(&std::env::temp_dir().join(format!("prec-{}-{}.db", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))).unwrap()
}

fn session() -> Session {
    Session::new(new_document("REC", "Record", "2170-02-05 08:00").unwrap()).unwrap()
}

// Setup: cost accounts and expenses are reviewed data, seeded through Preview and Confirm.
fn run(s: &mut Session, command: serde_json::Value) {
    reviewed_seed::run(s, command);
}

fn edit(s: &Session, change: impl FnOnce(&mut pr::Details)) -> Command {
    let mut details = pr::Details::of(s.document());
    change(&mut details);
    Command::EditProjectRecord { details }
}

#[test]
fn the_form_saves_and_undo_restores_the_previous_record() {
    let mut s = session();
    assert_eq!(effective(s.document()).status, ProjectStatus::Planned);
    let command = edit(&s, |d| {
        d.name = "Record Phase 2".into();
        d.must_finish_by = Some("2171-01-05 17:00".into());
        d.record.status = ProjectStatus::Active;
        d.record.leveling_priority = 2;
        d.record.fiscal_start_month = 10;
    });
    s.execute(command).unwrap();
    let record = effective(s.document());
    assert_eq!((record.status, record.leveling_priority, record.fiscal_start_month), (ProjectStatus::Active, 2, 10));
    assert_eq!(s.document().name, "Record Phase 2");
    assert_eq!(s.document().input.project.must_finish_by.as_deref(), Some("2171-01-05 17:00"));
    assert!(s.undo());
    assert!(s.document().project_record.is_none());
    assert_eq!(s.document().name, "Record");
}

#[test]
fn a_bad_value_is_refused_whole_and_writes_nothing() {
    let mut s = session();
    let before = serde_json::to_value(s.document()).unwrap();
    for change in [
        (|d: &mut pr::Details| d.record.leveling_priority = 0) as fn(&mut pr::Details),
        |d| d.record.fiscal_start_month = 0,
        |d| d.planned_start = "2170-13-40 08:00".into(),
        // Physical is a valid default since B34 PCT-COMPLETE-TYPES.
        |d| d.record.defaults.calendar_id = Some("MISSING".into()),
        |d| d.record.defaults.cost_account_id = Some("MISSING".into()),
    ] {
        let command = edit(&s, change);
        assert!(s.execute(command).is_err());
        assert_eq!(serde_json::to_value(s.document()).unwrap(), before);
    }
}

#[test]
fn the_reviewed_request_previews_then_commits_the_same_record_and_a_stale_revision_writes_nothing() {
    let mut w = store();
    let mut s = session();
    s.save(&mut w).unwrap();
    let s = Session::open(&mut w, "REC").unwrap();
    let current = || ProjectRevision { revision: s.revision(), state: s.state().clone() };
    let mut details = pr::Details::of(s.document());
    details.record.status = ProjectStatus::WhatIf;
    details.record.defaults.duration_hours = 80;
    let request = |revision, details: &pr::Details| -> pr::Request {
        serde_json::from_value(json!({"expected_revision": revision, "changes": [{"command":"edit_project_record","details": details}]})).unwrap()
    };
    let staged = pr::stage(current(), &request(s.revision(), &details)).unwrap();
    let preview = pr::preview(&staged).unwrap();
    assert_eq!(preview.details.record.status, ProjectStatus::WhatIf);
    assert_eq!(preview.new_activity.unwrap().duration_hours, 80);
    // The stored project is unchanged until a Commit saves the staged state.
    assert_eq!(effective(s.document()).status, ProjectStatus::Planned);
    assert!(pr::stage(current(), &request(s.revision() + 1, &details)).is_err());
    assert!(pr::stage(current(), &serde_json::from_value(json!({"expected_revision": s.revision(), "changes": []})).unwrap()).is_err());
}

/// Must Finish By, Auto-numbering and Define Critical Activities on the shared route (0.5.5): each does what the same command does
/// in a project of one's own, together or alone, and the other schedule settings stay as they are.
#[test]
fn the_shared_route_takes_must_finish_by_numbering_and_the_critical_settings() {
    let mut w = store();
    session().save(&mut w).unwrap();
    let s = Session::open(&mut w, "REC").unwrap();
    let stage = |changes: serde_json::Value| {
        let request: pr::Request = serde_json::from_value(json!({"expected_revision": s.revision(), "changes": changes})).unwrap();
        pr::stage(ProjectRevision { revision: s.revision(), state: s.state().clone() }, &request)
    };
    let staged = stage(json!([
        {"command":"set_critical_activities","method":"longest_path","threshold_hours":16},
        {"command":"set_activity_numbering","numbering":{"prefix":"JOB-","base":"0100","step":"5"}},
        {"command":"set_project_must_finish_by","date":"2170-06-30 17:00"},
    ])).unwrap();
    let (now, before) = (staged.document(), s.document());
    assert_eq!((now.settings.critical_method.as_str(), now.settings.critical_threshold_hours), ("longest_path", 16));
    assert_eq!(serde_json::to_value(&now.settings).unwrap(), {
        let mut settings = before.settings.clone();
        settings.critical_method = "longest_path".into();
        settings.critical_threshold_hours = 16;
        serde_json::to_value(settings).unwrap()
    });
    assert_eq!(pr::preview(&staged).unwrap().new_activity.unwrap().id, "JOB-0100");
    assert_eq!(now.input.project.must_finish_by.as_deref(), Some("2170-06-30 17:00"));
    let cleared = stage(json!([{"command":"set_project_must_finish_by","date":null}])).unwrap();
    assert_eq!(cleared.document().input.project.must_finish_by, None);
    // A value the command refuses is refused here, whole.
    for bad in [
        json!({"command":"set_critical_activities","method":"by_feel","threshold_hours":0}),
        json!({"command":"set_activity_numbering","numbering":{"prefix":"","base":"x","step":"5"}}),
        json!({"command":"set_project_must_finish_by","date":"2170-13-40 17:00"}),
    ] {
        assert!(stage(json!([bad.clone()])).is_err(), "{bad}");
    }
}

/// the desktop opens it) used to refuse that with "wbs changes require their reviewed Preview and Commit" on both
/// the desktop's Review step and the shared project-record route. Both now carry the rename, with one Undo.
#[test]
fn renaming_a_stored_project_renames_its_root_wbs_through_review_and_through_the_shared_route() {
    use sam_commands::ReviewRoute;
    let mut w = store();
    session().save(&mut w).unwrap();
    let mut s = Session::open(&mut w, "REC").unwrap();
    let root = s.document().input.wbs.iter().find(|n| n.parent.is_none()).unwrap().id.clone();
    let rename = edit(&s, |d| d.name = "Record renamed".into());
    // The ordinary route alone still refuses an unreviewed WBS change.
    let refused = s.execute(rename.clone()).unwrap_err();
    assert!(refused.contains("wbs changes require their reviewed Preview and Commit"), "{refused}");
    // The desktop's Review step stages it and Confirm applies it.
    let preview = match s.route_for_review(rename.clone()).unwrap() {
        ReviewRoute::Review(preview) => preview,
        ReviewRoute::Direct => panic!("a project rename changes the root WBS name, so it is reviewed"),
    };
    s.apply_review_preview(preview).unwrap();
    assert_eq!(s.document().name, "Record renamed");
    assert_eq!(s.document().wbs_names[&root], "Record renamed");
    assert!(s.undo());
    assert_eq!((s.document().name.as_str(), s.document().wbs_names[&root].as_str()), ("Record", "Record"), "one Undo takes both back");
    // A form that keeps the name (status only) changes no WBS and stays a direct edit.
    let status_only = edit(&s, |d| d.record.status = ProjectStatus::Active);
    assert!(matches!(s.route_for_review(status_only).unwrap(), ReviewRoute::Direct));
    // The shared project-record route stages the same rename.
    let current = ProjectRevision { revision: s.revision(), state: s.state().clone() };
    let mut details = pr::Details::of(s.document());
    details.name = "Record renamed".into();
    let request: pr::Request = serde_json::from_value(json!({"expected_revision": s.revision(), "changes": [{"command":"edit_project_record","details": details}]})).unwrap();
    let staged = pr::stage(current, &request).unwrap();
    assert_eq!(pr::preview(&staged).unwrap().details.name, "Record renamed");
    assert_eq!(staged.document().wbs_names[&root], "Record renamed");
}

#[test]
fn a_new_activity_and_a_new_expense_take_the_defaults_and_an_existing_one_keeps_its_values() {
    let mut s = session();
    run(&mut s, json!({"command":"save_cost_account","replace":false,"account":{"kind":"sam_cost_account_v1","id":"CA1","name":"Civil","description":"","parent_id":null}}));
    let command = edit(&s, |d| {
        d.record.defaults.duration_type = "fixed_duration".into();
        d.record.defaults.cost_account_id = Some("CA1".into());
        d.record.defaults.duration_hours = 24;
    });
    s.execute(command).unwrap();
    run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A1","name":"First","wbs":"ROOT","duration_hours":16}));
    let a = s.document().input.activities.iter().find(|a| a.id == "A1").unwrap();
    assert_eq!((a.duration_type.as_str(), a.activity_type.as_str(), a.percent_complete_type.as_str()), ("fixed_duration", "task_dependent", "duration"));
    assert_eq!(a.calendar, s.document().input.calendar.id);

    run(&mut s, json!({"command":"save_expense","replace":false,"expense":{"kind":"sam_activity_expense_v1","id":"E1","activity_id":"A1","name":"Permit","vendor":"V","planned_units":"1","price_per_unit":{"currency":"USD","amount":"5"},"actual_cost":null,"remaining_cost":null}}));
    assert!(serde_json::to_string(&s.document().activity_expenses).unwrap().contains("\"CA1\""));

    // Changing the default later does not rewrite the activity that already exists.
    let command = edit(&s, |d| d.record.defaults.duration_type = "fixed_duration_and_units".into());
    s.execute(command).unwrap();
    let a = s.document().input.activities.iter().find(|a| a.id == "A1").unwrap();
    assert_eq!(a.duration_type, "fixed_duration");
    assert_eq!(pr::new_activity_defaults(s.document()).unwrap().duration_hours, 24);
}

/// a bad value writes nothing, Undo restores the standard new-project values, and the Resources tab's "Drive activity dates by
/// default" decides whether a new assignment drives its activity's dates.
#[test]
fn the_settings_tabs_save_through_the_record_command_and_drive_dates_sets_new_assignments() {
    use sam_domain::project_options::NotebookTopic;
    let mut s = session();
    assert!(effective(s.document()).options.is_default());
    let command = edit(&s, |d| {
        let o = &mut d.record.options;
        o.notebook = vec![NotebookTopic { topic: "Scope".into(), html: "<p>Whole site</p>".into() }];
        o.code_separator = "-".into();
        o.use_project_baseline = false;
        o.drive_dates_by_default = false;
        o.multi_assign = false;
        o.percent_from_steps = true;
        o.link_budget_at_completion = false;
        o.recalc_actuals_on_percent = false;
        o.update_units_on_cost = true;
        o.reset_original_to_remaining = true;
        o.link_actual_this_period = false;
        o.default_price_per_unit = "7.5".into();
        o.default_price_time_unit = "Week".into();
    });
    s.execute(command).unwrap();
    let o = effective(s.document()).options;
    assert_eq!((o.code_separator.as_str(), o.default_price_per_unit.as_str(), o.default_price_time_unit.as_str()), ("-", "7.5", "Week"));
    assert!(o.percent_from_steps && o.update_units_on_cost && !o.use_project_baseline && o.notebook.len() == 1);

    // A new assignment is nondriving while the project does not drive dates by default, except the first one of a
    // Resource Dependent activity (it keeps one driving assignment).
    run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}));
    run(&mut s, json!({"command":"add_resource","id":"L","name":"Crew","resource_type":"labor"}));
    run(&mut s, json!({"command":"add_resource","id":"M","name":"Mixer","resource_type":"nonlabor"}));
    for r in ["L", "M"] {
        run(&mut s, json!({"command":"add_resource_assignment","activity_id":"A","resource_id":r,"planned_units_hours":"8","remaining_units_hours":"8"}));
    }
    let drives = |s: &Session, r: &str| {
        let a = s.document().input.activities.iter().find(|a| a.id == "A").unwrap();
        a.resources.iter().map(|v| sam_domain::assignments::ResourceAssignment::read(v).unwrap()).find(|x| x.resource_id == r).unwrap().drives_activity
    };
    assert!(!drives(&s, "L") && !drives(&s, "M"));
    let on = edit(&s, |d| d.record.options.drive_dates_by_default = true);
    s.execute(on).unwrap();
    run(&mut s, json!({"command":"add_resource","id":"K","name":"Kit","resource_type":"labor"}));
    run(&mut s, json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"K","planned_units_hours":"8","remaining_units_hours":"8"}));
    assert!(drives(&s, "K"));

    // A bad value is refused whole.
    let before = serde_json::to_value(s.document()).unwrap();
    for change in [
        (|d: &mut pr::Details| d.record.options.code_separator = "ab".into()) as fn(&mut pr::Details),
        |d| d.record.options.default_price_per_unit = "-3".into(),
        |d| d.record.options.default_price_time_unit = "Decade".into(),
        |d| d.record.options.notebook = vec![NotebookTopic { topic: String::new(), html: String::new() }],
    ] {
        let command = edit(&s, change);
        assert!(s.execute(command).is_err());
        assert_eq!(serde_json::to_value(s.document()).unwrap(), before);
    }
}
