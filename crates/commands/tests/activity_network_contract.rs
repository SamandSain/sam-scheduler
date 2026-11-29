use sam_commands::{Session, new_document, activity_network::{self, Request}, lan::{ProjectRevision, preview_identity}};
use serde_json::{json, Value};

fn base(compat: bool) -> ProjectRevision {
    let mut doc = new_document("NETWORK", "Network", "2025-01-06 08:00").unwrap();
    if compat { doc.settings.calculation_rules = Some("source_22_12".into()); }
    let s = Session::new(doc).unwrap();
    ProjectRevision { revision: 1, state: s.state().clone() }
}
fn request(changes: Value, schedule: bool) -> Request {
    serde_json::from_value(json!({"expected_revision":1,"changes":changes,"schedule":schedule})).unwrap()
}
fn activity(id: &str, kind: &str, hours: f64) -> Value {
    json!({"command":"upsert_activity_precise","previous_id":null,"id":id,"name":id,"wbs":"ROOT",
        "activity_type":kind,"duration_hours":hours})
}

#[test]
fn both_profiles_replay_full_state_and_preserve_exact_signed_lag() {
    for compat in [false, true] {
        for kind in ["FS", "SS", "FF", "SF"] {
            for lag in [-2.0, 0.0, 2.0] {
                let input = base(compat);
                let r = request(json!([activity("A","task_dependent",8.0), activity("B","task_dependent",4.0),
                    activity("S","start_milestone",0.0), activity("F","finish_milestone",0.0),
                    {"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":kind,"lag_hours":lag},
                    {"command":"add_relationship","predecessor":"S","successor":"A","relationship_type":"FS","lag_hours":0},
                    {"command":"add_relationship","predecessor":"B","successor":"F","relationship_type":"FS","lag_hours":0}]), true);
                let s = activity_network::stage(input.clone(), &r).unwrap();
                assert!(s.state().calculation.is_some());
                assert!(input.state.document.input.activities.is_empty());
                let replay = Session::from_persisted_state(s.state().clone(), 2).unwrap();
                assert_eq!(json!(replay.state()), json!(s.state()));
                assert_eq!(preview_identity([(1,s.state())]).unwrap(), preview_identity([(1,replay.state())]).unwrap());
                assert_eq!(s.document().input.relationships[0].lag_hours.minutes(), (lag*60.0) as i32);
            }
        }
    }
    let r=request(json!([activity("A","task_dependent",8.5),activity("B","task_dependent",4.0),
        {"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":"FS","lag_hours":-0.5}]),true);
    let s=activity_network::stage(base(true),&r).unwrap();
    assert_eq!(s.document().input.relationships[0].lag_hours.minutes(),-30);
    // Since Run 7 E1 a new project (base(false)) is on the rules too, which schedule part hours;
    // the whole-hour Schedule refusal belonged to Sam's retired engine (E3). A legacy project saved
    // on Sam's own rules still keeps its whole-hour inputs, and takes no Schedule at all until its
    // reviewed conversion; both refusals write nothing.
    assert_eq!(activity_network::stage(base(false),&r).unwrap().document().input.relationships[0].lag_hours.minutes(),-30);
    let mut legacy=base(false);
    legacy.state.document.native_compat=None;
    legacy.state.document.settings=sam_commands::default_settings("NETWORK");
    let error=activity_network::stage(legacy.clone(),&r).err().unwrap();
    assert!(error.contains("whole hours"),"{error}");
    let whole=request(json!([activity("A","task_dependent",8.0),activity("B","task_dependent",4.0),
        {"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":"FS","lag_hours":-1.0}]),true);
    let error=activity_network::stage(legacy.clone(),&whole).err().unwrap();
    assert!(error.contains("Convert to Source Rules"),"{error}");
    assert!(legacy.state.document.input.activities.is_empty());
}

#[test]
fn primary_lifecycle_and_late_invalid_batch_leave_inputs_intact() {
    for command in ["start_on","finish_on","start_on_or_after","start_on_or_before","finish_on_or_after",
        "finish_on_or_before","mandatory_start","mandatory_finish","as_late_as_possible"] {
        let mut c=json!({"command":command,"id":"A","date":"2025-01-07 13:00"});
        if command=="as_late_as_possible" { c=json!({"command":command,"id":"A","enabled":true}); }
        let input=base(false);
        let s=activity_network::stage(input.clone(),&request(json!([activity("A","task_dependent",4.0),c]),true)).unwrap();
        let old=json!(s.state());
        let mut clear=json!({"command":command,"id":"A","date":null});
        if command=="as_late_as_possible" { clear=json!({"command":command,"id":"A","enabled":false}); }
        let current=ProjectRevision {revision:1,state:s.state().clone()};
        let clean=activity_network::stage(current.clone(),&request(json!([clear]),true)).unwrap();
        assert!(clean.document().input.activities[0].constraints.is_empty());
        assert_eq!(json!(current.state),old);
        // Since Run 7 E1/E3 the project is on the rules, which take a constraint on a milestone
        // beside A's (the one-constraint, task-only profile belonged to Sam's retired engine).
        let both=activity_network::stage(current.clone(),&request(json!([activity("X","start_milestone",0.0),
            {"command":"start_on","id":"X","date":"2025-01-07 08:00"}]),true)).unwrap();
        assert_eq!(both.document().input.activities[0].constraints,s.document().input.activities[0].constraints);
        assert_eq!(both.document().input.activities[1].constraints.len(),1);
        // A batch whose late change is invalid (an unknown activity) still writes nothing.
        assert!(activity_network::stage(current.clone(),&request(json!([activity("X","start_milestone",0.0),
            {"command":"start_on","id":"MISSING","date":"2025-01-07 08:00"}]),true)).is_err());
        assert_eq!(json!(current.state),old);
    }
    let input=base(false);
    for invalid in [json!([activity("A","task_dependent",8.0),activity("A","task_dependent",4.0)]),
        json!([activity("A","start_milestone",1.0)]),
        json!([activity("A","task_dependent",4.0),{"command":"add_relationship","predecessor":"A","successor":"A","relationship_type":"FS","lag_hours":0}]) ] {
        assert!(activity_network::stage(input.clone(),&request(invalid,true)).is_err());
        assert!(input.state.document.input.activities.is_empty());
    }
}

#[test]
fn strict_network_boundary_excludes_settings_and_other_commands() {
    for c in [json!({"command":"settings","settings":{}}),json!({"command":"delete_wbs","id":"ROOT"}),
        json!({"command":"delete_activity","id":"A","extra":true})] {
        assert!(serde_json::from_value::<Request>(json!({"expected_revision":1,"changes":[c]})).is_err());
    }
    let mut r=request(json!([activity("A","task_dependent",4.0)]),true); r.expected_revision=2;
    assert!(activity_network::stage(base(false),&r).is_err());
}

#[test]
fn precise_lag_bounds_and_subminute_inputs_refuse_atomically() {
    let input=base(true);
    for lag in [-87840.5,87840.5] {
        let r=request(json!([activity("A","task_dependent",8.0),activity("B","task_dependent",4.0),
            {"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":"FS","lag_hours":lag}]),false);
        assert!(activity_network::stage(input.clone(),&r).is_err());
        assert!(input.state.document.input.activities.is_empty());
    }
    assert!(serde_json::from_value::<Request>(json!({"expected_revision":1,"changes":[
        {"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":"FS","lag_hours":0.001}]})).is_err());
}

fn chain(a_to_b: (&str, f64), b_to_c: (&str, f64)) -> Request {
    request(json!([activity("A","task_dependent",8.0), activity("B","task_dependent",8.0), activity("C","task_dependent",8.0),
        {"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":a_to_b.0,"lag_hours":a_to_b.1},
        {"command":"add_relationship","predecessor":"B","successor":"C","relationship_type":b_to_c.0,"lag_hours":b_to_c.1}]), false)
}

#[test]
fn unlink_activities_removes_only_links_with_two_selected_endpoints() {
    let setup = activity_network::stage(base(true), &chain(("FF", -1.5), ("SF", 2.0))).unwrap();
    let current = ProjectRevision { revision: 1, state: setup.state().clone() };
    let a = json!({"project":"NETWORK", "activity":"A"});
    let b = json!({"project":"NETWORK", "activity":"B"});
    let c = json!({"project":"NETWORK", "activity":"C"});
    let unlink = |activities| request(json!([{"command":"unlink_activities", "activities":activities}]), false);
    let before = json!(current.state);
    let selected = unlink(json!([b, a, a]));
    let after = activity_network::stage(current.clone(), &selected).unwrap();
    assert_eq!(json!(after.document().input.relationships), json!(&setup.document().input.relationships[1..]));
    assert_eq!(json!(current.state), before);
    let reopened = Session::from_persisted_state(after.state().clone(), 2).unwrap();
    assert_eq!(json!(reopened.state()), json!(after.state()));

    let no_link = activity_network::stage(current.clone(), &unlink(json!([a, c]))).unwrap();
    assert!(!no_link.dirty());
    assert_eq!(json!(no_link.state()), before);
    assert!(activity_network::stage(current.clone(), &unlink(json!([a, {"project":"OTHER", "activity":"B"}]))).is_err());
    let mut stale = selected;
    stale.expected_revision += 1;
    assert!(activity_network::stage(current, &stale).is_err());
}

#[test]
fn unlink_confirmation_reopens_the_same_sqlite_state() {
    let path = std::env::temp_dir().join(format!("sam-unlink-activities-{}.db", std::process::id()));
    let mut db = sam_storage::Workspace::create(&path).unwrap();
    let setup = activity_network::stage(base(true), &chain(("FF", -1.5), ("SF", 2.0))).unwrap();
    // Seed a new workspace, then stage from the revision it actually holds.
    let mut source = Session::new(setup.document().clone()).unwrap();
    assert_eq!(source.save(&mut db).unwrap(), 1);
    let mut saved = Session::open(&db, "NETWORK").unwrap();
    let command = serde_json::from_value(json!({"command":"unlink_activities", "activities":[
        {"project":"NETWORK", "activity":"A"}, {"project":"NETWORK", "activity":"B"}]})).unwrap();
    let sam_commands::ReviewRoute::Review(preview) = saved.route_for_review(command).unwrap() else { panic!("Review Changes is required"); };
    assert_eq!(preview.lines()[0].after, "(none)");
    assert_eq!(db.history("NETWORK").unwrap(), [1]);
    saved.apply_review_preview(preview).unwrap();
    assert_eq!(saved.save(&mut db).unwrap(), 2);
    drop(db);
    let reopened = sam_storage::Workspace::open(&path).unwrap();
    let checked = Session::open(&reopened, "NETWORK").unwrap();
    assert_eq!(json!(checked.state()), json!(saved.state()));
    drop(reopened);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn milestone_relationship_omission_defaults_to_fs_and_explicit_types_keep_their_lag() {
    for milestone in ["start_milestone", "finish_milestone"] {
        for (pred, succ) in [("M", "A"), ("A", "M")] {
            let setup = request(json!([activity("M",milestone,0.0), activity("A","task_dependent",8.0),
                {"command":"add_relationship","predecessor":pred,"successor":succ,"lag_hours":0}]), false);
            let omitted = activity_network::stage(base(true), &setup).unwrap();
            assert_eq!(omitted.document().input.relationships[0].relationship_type, "FS");
            let current = ProjectRevision { revision: 1, state: omitted.state().clone() };
            for kind in ["FS", "SS", "FF", "SF"] {
                let edit = request(json!([{"command":"set_relationship","predecessor":pred,"successor":succ,
                    "relationship_type":kind,"lag_hours":-1.5}]), false);
                let preview = activity_network::stage(current.clone(), &edit).unwrap();
                let check = Session::from_persisted_state(preview.state().clone(), 2).unwrap();
                let link = &check.document().input.relationships[0];
                assert_eq!((link.relationship_type.as_str(), link.lag_hours.minutes()), (kind, -90));
                let pre_schedule = json!(check.document().input.relationships);
                let mut scheduled = check;
                scheduled.schedule().unwrap();
                assert_eq!(json!(scheduled.document().input.relationships), pre_schedule);
                let dates = scheduled.state().calculation.as_ref().unwrap().activities.iter()
.find(|row| row.key.activity == "M").unwrap();
                assert_eq!(dates.values["early_start_date"], dates.values["early_end_date"]);
            }
        }
    }
}

#[test]
fn converting_and_copying_a_milestone_preserves_its_explicit_link_and_lag() {
    let mut milestone = activity("A", "finish_milestone", 0.0);
    milestone["previous_id"] = json!("A");
    let initial = request(json!([activity("A","task_dependent",8.0),activity("B","start_milestone",0.0),
        {"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":"FF","lag_hours":2.5}]), false);
    let initial = activity_network::stage(base(true), &initial).unwrap();
    let current = ProjectRevision { revision: 1, state: initial.state().clone() };
    let edit = request(json!([milestone, {"command":"paste_activities","ids":["A","B"],"cut":false,"wbs":"ROOT",
        "rows":[{"original":"A","proposed":"C"},{"original":"B","proposed":"D"}],
        "options":{"relationships":true,"only_between":true}}]), false);
    let preview = activity_network::stage(current, &edit).unwrap();
    let reopened = Session::from_persisted_state(preview.state().clone(), 2).unwrap();
    let doc = reopened.document();
    assert_eq!(doc.input.relationships.iter().map(|link| (link.predecessor.as_str(), link.successor.as_str(),
        link.relationship_type.as_str(), link.lag_hours.minutes())).collect::<Vec<_>>(), [("A", "B", "FF", 150), ("C", "D", "FF", 150)]);
    for a in &doc.input.activities {
        assert_eq!(a.duration_hours.minutes(), 0);
        assert!(a.resources.is_empty());
    }
    let log = sam_commands::schedule_log::report(doc, &[], "2027-01-06 08:00");
    assert!(log.contains("Milestone Activities with atypical relationships"));
    assert!(log.contains("\tActivity:\tB\t") && log.contains("\tActivity:\tD\t"));
    assert!(log.contains("Finish milestone and predecessors have different calendars"));
}
fn dissolve(current: ProjectRevision, id: &str, retain_lag: bool) -> Result<Session, String> {
    activity_network::stage(current, &request(json!([{"command":"dissolve_activity","id":id,"retain_lag":retain_lag}]), false))
}

#[test]
fn dissolve_reconnects_with_zero_lag_or_the_retained_sum_and_refuses_without_both_sides() {
    let staged = activity_network::stage(base(false), &chain(("FS", 2.0), ("FS", 3.0))).unwrap();
    let current = ProjectRevision { revision: 1, state: staged.state().clone() };
    // Preference off: the new link has no lag, the activity and its two links are gone.
    let s = dissolve(current.clone(), "B", false).unwrap();
    let doc = s.document();
    assert!(doc.input.activities.iter().all(|a| a.id != "B"));
    assert_eq!(doc.input.relationships.len(), 1);
    let r = &doc.input.relationships[0];
    assert_eq!((r.predecessor.as_str(), r.successor.as_str(), r.relationship_type.as_str()), ("A", "C", "FS"));
    assert_eq!(r.lag_hours.minutes(), 0);
    // Preference on: the two lags add.
    let s = dissolve(current.clone(), "B", true).unwrap();
    assert_eq!(s.document().input.relationships[0].lag_hours.minutes(), 5 * 60);
    // The new link keeps the incoming link's start end and the outgoing link's finish end.
    let mixed = activity_network::stage(base(false), &chain(("SS", 0.0), ("FF", 0.0))).unwrap();
    let s = dissolve(ProjectRevision { revision: 1, state: mixed.state().clone() }, "B", false).unwrap();
    assert_eq!(s.document().input.relationships[0].relationship_type, "SF");
    // An end activity, or one with no link, is refused and nothing changes.
    for id in ["A", "C"] {
        let error = dissolve(current.clone(), id, false).err().unwrap();
        assert!(error.contains("cannot be dissolved"), "{error}");
    }
    assert!(dissolve(current.clone(), "MISSING", false).is_err());
    assert_eq!(json!(current.state), json!(staged.state()));
}

#[test]
fn dissolve_joins_every_predecessor_to_every_successor_and_keeps_an_existing_link() {
    let r = request(json!([activity("P1","task_dependent",8.0), activity("P2","task_dependent",8.0), activity("M","task_dependent",8.0),
        activity("S1","task_dependent",8.0), activity("S2","task_dependent",8.0),
        {"command":"add_relationship","predecessor":"P1","successor":"M","relationship_type":"FS","lag_hours":1},
        {"command":"add_relationship","predecessor":"P2","successor":"M","relationship_type":"FS","lag_hours":0},
        {"command":"add_relationship","predecessor":"M","successor":"S1","relationship_type":"FS","lag_hours":0},
        {"command":"add_relationship","predecessor":"M","successor":"S2","relationship_type":"FS","lag_hours":0},
        {"command":"add_relationship","predecessor":"P1","successor":"S1","relationship_type":"SS","lag_hours":4}]), false);
    let staged = activity_network::stage(base(false), &r).unwrap();
    let s = dissolve(ProjectRevision { revision: 1, state: staged.state().clone() }, "M", true).unwrap();
    let links: Vec<(String, String, String, i32)> = s.document().input.relationships.iter()
.map(|r| (r.predecessor.clone(), r.successor.clone(), r.relationship_type.clone(), r.lag_hours.minutes())).collect();
    assert_eq!(links.len(), 4, "P1-S1 kept, P1-S2, P2-S1 and P2-S2 added: {links:?}");
    assert!(links.contains(&("P1".into(), "S1".into(), "SS".into(), 240)), "the existing P1-S1 link is not replaced");
    assert!(links.contains(&("P1".into(), "S2".into(), "FS".into(), 60)));
    assert!(links.contains(&("P2".into(), "S1".into(), "FS".into(), 0)));
    assert!(links.contains(&("P2".into(), "S2".into(), "FS".into(), 0)));
}
