use sam_commands::{Command, Session, new_document, compat_conversion, project_creation, project_group::ExpectedProject};
use sam_domain::{schedule::Hours, workspace::{NativeCompat, ProjectState}};
use sam_storage::Workspace;
use serde_json::json;

mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }

const START: &str = "2027-01-04 08:00";
const DATA_DATE: &str = "2027-01-06 08:00";

fn draft(id: &str) -> Session {
    Session::new(sam_commands::new_document_at_dates(id, id, START, DATA_DATE).unwrap()).unwrap()
}

fn activity(session: &mut Session, id: &str) {
    session.execute(Command::UpsertActivity {
        previous_id: None, id: id.into(), name: id.into(), wbs: "ROOT".into(), duration_hours: 8,
    }).unwrap();
}

fn legacy_state(id: &str) -> ProjectState {
    let mut draft = draft(id);
    activity(&mut draft, "Open");
    activity(&mut draft, "Active");
    activity(&mut draft, "Done");
    draft.execute(Command::Link { predecessor: "Open".into(), successor: "Active".into() }).unwrap();
    let mut state = draft.state().clone();
    state.document.native_compat = None;
    state.document.settings = sam_commands::default_settings(id);
    state.document.resource_directory.push(serde_json::from_value(json!({
        "id": "CREW", "name": "Crew", "resource_type": "labor",
    })).unwrap());
    let inputs = &mut state.document.input.activities;
    let active = inputs.iter_mut().find(|a| a.id == "Active").unwrap();
    active.status = "in_progress".into();
    active.actual_start = Some("2027-01-05 08:00".into());
    active.remaining_duration_hours = Some(Hours::from_whole(4));
    active.resources.push(json!({
        "kind": "sam_resource_assignment_v1", "resource_id": "CREW",
        "planned_units_hours": "8", "remaining_units_hours": "4", "actual_units_hours": "3",
    }));
    let done = inputs.iter_mut().find(|a| a.id == "Done").unwrap();
    done.status = "completed".into();
    done.actual_start = Some(START.into());
    done.actual_finish = Some("2027-01-04 17:00".into());
    done.remaining_duration_hours = Some(Hours::ZERO);
    use sam_domain::baselines::{Baseline, BaselineContent, BaselineKind, BaselineSlot};
    let baseline = Baseline::capture(&BaselineContent {
        kind: BaselineKind::Snapshot, name: "Original inputs".into(), source_revision: 1,
        document: state.document.clone(), calculation: None, leveled: None,
    }).unwrap();
    let baseline_id = baseline.id();
    state.baselines.insert(baseline_id.clone(), baseline);
    state.baseline_assignments.insert(BaselineSlot::Project, baseline_id);
    state
}

fn request(ids: &[&str]) -> compat_conversion::Request {
    compat_conversion::Request { projects: ids.iter().map(|id|
        ExpectedProject { id: (*id).into(), revision: 1 }
).collect() }
}

#[test]
fn native_first_save_pins_the_state_destination_and_create_only_revision() {
    let temp = test_temp::TempDir::new();
    let mut west = Workspace::create(&temp.path().join("west.db")).unwrap();
    let mut east = Workspace::create(&temp.path().join("east.db")).unwrap();
    let mut new = draft("NATIVE");
    let doc = new.document();
    assert_eq!(doc.native_compat, Some(NativeCompat::Created));
    assert_eq!(doc.settings.calculation_rules.as_deref(), Some(sam_engine::compat::RULES));
    assert_eq!(doc.settings.start_to_start_lag_from, "early_start");
    assert_eq!(doc.settings.total_float_method, "finish_float");
    assert_eq!(doc.input.project.data_date, DATA_DATE);
    assert_eq!(doc.input.calendar.id, "STANDARD-5D");

    let empty = project_creation::preview(&west, &new).unwrap();
    activity(&mut new, "A");
    activity(&mut new, "B");
    new.execute(Command::Link { predecessor: "A".into(), successor: "B".into() }).unwrap();
    new.schedule().unwrap();
    assert!(project_creation::commit(&mut west, &mut new, &empty.preview_sha256).is_err());
    let scheduled = project_creation::preview(&west, &new).unwrap();
    assert!(project_creation::commit(&mut east, &mut new, &scheduled.preview_sha256).is_err());
    assert!(west.list().unwrap().is_empty() && east.list().unwrap().is_empty());
    assert_eq!(project_creation::commit(&mut west, &mut new, &scheduled.preview_sha256).unwrap(), 1);
    assert_eq!(west.history("NATIVE").unwrap(), vec![1]);
    let reopened = Session::open(&west, "NATIVE").unwrap();
    assert_eq!(json!(reopened.state()), json!(new.state()));
    assert!(project_creation::commit(&mut west, &mut draft("NATIVE"), &scheduled.preview_sha256).is_err());
    assert_eq!(west.history("NATIVE").unwrap(), vec![1]);
}

#[test]
fn progressed_group_conversion_preserves_original_inputs_and_retries_the_approved_result() {
    let temp = test_temp::TempDir::new();
    let mut store = Workspace::create(&temp.path().join("convert.db")).unwrap();
    let a = legacy_state("A");
    let b = legacy_state("B");
    store.create_projects([&a, &b]).unwrap();
    let request = request(&["B", "A"]);
    let preview = compat_conversion::preview_workspace(&store, &request).unwrap();
    assert_eq!(preview.projects.iter().map(|record| record.id.as_str()).collect::<Vec<_>>(), ["A", "B"]);
    assert!(preview.projects.iter().all(|record| record.report.options.len() == 2
        && record.report.dates.iter().any(|row| row.activity == "Active")));
    assert!(compat_conversion::commit_workspace(&mut store, &request, "different-result").is_err());
    assert_eq!(store.history("A").unwrap(), vec![1]);
    assert_eq!(store.history("B").unwrap(), vec![1]);
    assert!(Session::open(&store, "A").unwrap().schedule().unwrap_err().contains("Convert to Source Rules"));

    let approved = &preview.preview_sha256;
    assert!(compat_conversion::commit_workspace(&mut store, &request, approved).unwrap()
.iter().all(|saved| saved.revision == 2));
    assert!(compat_conversion::commit_workspace(&mut store, &request, approved).unwrap()
.iter().all(|saved| saved.revision == 2));
    for original in [&a, &b] {
        let id = original.document.input.project.id.as_str();
        let reopened = Session::open(&store, id).unwrap();
        assert_eq!(reopened.document().native_compat, Some(NativeCompat::Converted));
        assert_eq!(json!(reopened.document().input), json!(original.document.input));
        assert_eq!(reopened.state().baselines, original.baselines);
        assert_eq!(reopened.state().baseline_assignments, original.baseline_assignments);
        assert_eq!(reopened.document().settings.total_float_method, "smallest_of_start_and_finish");
        assert_eq!(json!(store.load_revision(id, 1).unwrap()), json!(original));
        assert_eq!(store.history(id).unwrap(), vec![2, 1]);
    }
}

#[test]
fn one_stale_member_prevents_every_conversion_write() {
    let temp = test_temp::TempDir::new();
    let mut store = Workspace::create(&temp.path().join("stale.db")).unwrap();
    let a = legacy_state("A");
    let mut b = legacy_state("B");
    store.create_projects([&a, &b]).unwrap();
    let request = request(&["A", "B"]);
    let preview = compat_conversion::preview_workspace(&store, &request).unwrap();
    b.document.name = "Changed since Preview".into();
    store.save(1, &b).unwrap();
    assert!(compat_conversion::commit_workspace(&mut store, &request, &preview.preview_sha256).is_err());
    assert_eq!(store.history("A").unwrap(), vec![1]);
    assert_eq!(store.history("B").unwrap(), vec![2, 1]);
    assert!(compat_conversion::is_legacy(&store.load("A").unwrap().state.document));
    assert!(compat_conversion::is_legacy(&store.load("B").unwrap().state.document));
}

#[test]
fn an_accepted_leveling_group_is_reviewed_together_and_kept_in_history() {
    use sam_commands::leveling_group::{accepted_states, prepare_from_heads, stage_options, OptionsRequest};
    use sam_domain::leveling::{GroupLevelingMember, GroupLevelingRequest};

    let temp = test_temp::TempDir::new();
    let mut store = Workspace::create(&temp.path().join("level.db")).unwrap();
    let make_member = |id| {
        let mut session = draft(id);
        activity(&mut session, "Task");
        session.state().clone()
    };
    // A legacy head takes no calculation since E3 (compat_conversion::require_scheduling), so the
    // accepted scenario is the historical record an earlier build saved: it is prepared and
    // accepted on the rules, then member A is stored as that build left it, on Sam's own rules,
    // and both members carry that build's source identity, so this build sets the scenario aside
    // on open (leveling::reconcile_saved) while the conversion still reviews the group together.
    let a = make_member("A");
    let b = make_member("B");
    let request = request(&["A", "B"]);
    let options = OptionsRequest { projects: request.projects.clone(), options_from: "A".into(), minimum_preserved_float_hours: None };
    let (_, states) = stage_options(&options, &[(1, &a), (1, &b)]).unwrap();
    let heads: Vec<_> = states.iter().map(|state| (1, state)).collect();
    let level = GroupLevelingRequest {
        // Leveling ranks every Activity ID exactly once (engine leveling.rs); each member holds "Task".
        projects: ["A", "B"].into_iter().map(|id| GroupLevelingMember {
            project_id: id.into(), revision: 1, shared_resource_ids: Default::default(),
            priorities: vec![sam_domain::leveling::ActivityPriority { activity_id: "Task".into(), priority: 1 }],
        }).collect(),
    };
    let proposal = prepare_from_heads(level, &heads).unwrap();
    let mut accepted = accepted_states(&proposal, &heads).unwrap();
    assert_eq!(accepted[0].document.input.project.id, "A");
    accepted[0].document.native_compat = None;
    accepted[0].document.settings = sam_commands::default_settings("A");
    for state in &mut accepted {
        state.accepted_leveling.as_mut().unwrap().proposal.guard_source_sha256 = "0".repeat(64);
    }
    assert!(compat_conversion::is_legacy(&accepted[0].document) && accepted[0].accepted_leveling.is_some());
    store.create_projects(accepted.iter()).unwrap();
    let one = compat_conversion::Request { projects: vec![ExpectedProject { id: "A".into(), revision: 1 }] };
    assert!(compat_conversion::preview_workspace(&store, &one).is_err());
    let preview = compat_conversion::preview_workspace(&store, &request).unwrap();
    assert!(preview.projects.iter().all(|member| member.report.disposition.iter()
.any(|line| line.contains("accepted leveling scenario becomes historical"))));
    compat_conversion::commit_workspace(&mut store, &request, &preview.preview_sha256).unwrap();
    for (id, before) in ["A", "B"].into_iter().zip(accepted) {
        assert!(store.load(id).unwrap().state.accepted_leveling.is_none());
        let history = store.load_revision(id, 1).unwrap();
        assert_eq!(history.accepted_leveling, before.accepted_leveling);
        assert_eq!(json!(history.leveling_options), json!(before.leveling_options));
    }
}

#[test]
fn an_opaque_constraint_remains_available_without_publishing_current_dates() {
    let temp = test_temp::TempDir::new();
    let mut store = Workspace::create(&temp.path().join("opaque.db")).unwrap();
    let mut original = legacy_state("OPAQUE");
    original.document.input.activities[0].constraints = vec![json!({"kind":"future_constraint","payload":17})];
    store.create_projects([&original]).unwrap();
    let request = request(&["OPAQUE"]);
    let preview = compat_conversion::preview_workspace(&store, &request).unwrap();
    assert!(preview.projects[0].report.disposition.iter().any(|line| line.contains("No current calculation")));
    compat_conversion::commit_workspace(&mut store, &request, &preview.preview_sha256).unwrap();
    let saved = Session::open(&store, "OPAQUE").unwrap();
    assert!(saved.state().calculation.is_none());
    assert_eq!(json!(saved.document().input), json!(original.document.input));
}

#[test]
fn the_compat_activity_limit_is_not_the_legacy_ten_thousand() {
    let mut doc = new_document("LARGE", "Large", START).unwrap();
    let mut seed = Session::new(doc.clone()).unwrap();
    activity(&mut seed, "A");
    let seed = &seed.document().input.activities[0];
    for i in 0..10_001 {
        let mut row = seed.clone();
        row.id = format!("A{i:05}");
        doc.activity_names.insert(row.id.clone(), row.id.clone());
        doc.input.activities.push(row);
    }
    let mut session = Session::new(doc).unwrap();
    session.schedule().unwrap();
    assert_eq!(session.state().calculation.as_ref().unwrap().activities.len(), 10_001);
}

#[test]
fn conversion_admits_progressed_finish_links_and_constraints_on_alternate_calendars() {
    let temp = test_temp::TempDir::new();
    let mut store = Workspace::create(&temp.path().join("shapes.db")).unwrap();
    let mut original = legacy_state("SHAPES");
    let input = &mut original.document.input;
    input.project.must_finish_by = Some("2027-01-19 17:00".into());
    let mut alternate = input.calendar.clone();
    alternate.id = "ALT".into();
    alternate.work_intervals = vec![["09:00".into(), "15:00".into()]];
    input.additional_calendars.push(alternate);
    let active = input.activities.iter_mut().find(|activity| activity.id == "Active").unwrap();
    active.calendar = "ALT".into();
    let open = input.activities.iter_mut().find(|activity| activity.id == "Open").unwrap();
    open.constraints = vec![
        json!({"kind":"sam_start_on_or_after_v1","date":"2027-01-07 08:00"}),
        json!({"kind":"sam_finish_on_or_before_v1","date":"2027-01-18 17:00"}),
    ];
    input.relationships[0].relationship_type = "FF".into();
    input.relationships[0].lag_hours = sam_domain::schedule::SignedHours::parse("2").unwrap();
    input.relationships.push(sam_domain::schedule::Relationship {
        predecessor: "Done".into(), successor: "Active".into(), relationship_type: "SF".into(),
        lag_hours: sam_domain::schedule::SignedHours::parse("-1").unwrap(),
    });
    store.create_projects([&original]).unwrap();
    let request = request(&["SHAPES"]);
    let preview = compat_conversion::preview_workspace(&store, &request).unwrap();
    compat_conversion::commit_workspace(&mut store, &request, &preview.preview_sha256).unwrap();
    let saved = Session::open(&store, "SHAPES").unwrap();
    assert_eq!(json!(saved.document().input), json!(original.document.input));
    assert_eq!(saved.state().calculation.as_ref().unwrap().activities.len(), 3);
}

#[test]
fn mandatory_and_alap_schedule_together_and_keep_bounded_relationship_warnings() {
    let mut draft = draft("MANDATORY");
    for id in ["A", "B", "C"] {
        activity(&mut draft, id);
    }
    draft.execute(Command::Link { predecessor: "A".into(), successor: "B".into() }).unwrap();
    let mut doc = draft.document().clone();
    let b = doc.input.activities.iter_mut().find(|activity| activity.id == "B").unwrap();
    b.constraints = vec![json!({"kind":"sam_mandatory_start_v1","date":DATA_DATE})];
    let c = doc.input.activities.iter_mut().find(|activity| activity.id == "C").unwrap();
    c.constraints = vec![json!({"kind":"sam_as_late_as_possible_v1"})];
    let mut session = Session::new(doc).unwrap();
    session.schedule().unwrap();
    let result = session.state().calculation.as_ref().unwrap().activities.iter()
.find(|row| row.key.activity == "B").unwrap();
    assert_eq!(result.values["early_start_date"], DATA_DATE);
    assert!(result.relationship_conflicts().unwrap().iter().any(|warning| warning.predecessor == "A" && warning.successor == "B"));
}

#[test]
fn progressed_resource_dependent_windows_feed_reviewed_group_schedule_and_costs() {
    use sam_commands::{group_schedule_review as review, project_group};
    use sam_domain::assignments::{LATE_WINDOW_FIELD, RESULT_FIELD, ResourceCalculation, ResourceLateWindow};
    let temp = test_temp::TempDir::new();
    let mut store = Workspace::create(&temp.path().join("rd-group.db")).unwrap();
    let mut rd = draft("RD");
    activity(&mut rd, "A");
    let mut state = rd.state().clone();
    let doc = &mut state.document;
    doc.settings.float_end_date = "all_projects".into();
    let mut resource_calendar = doc.input.calendar.clone();
    resource_calendar.id = "CREW".into();
    resource_calendar.work_intervals = vec![["09:00".into(), "15:00".into()]];
    doc.input.additional_calendars.push(resource_calendar);
    doc.resource_directory.push(serde_json::from_value(json!({
        "id": "R", "name": "Crew", "resource_type": "labor", "calendar_id": "CREW",
        "flat_price_per_hour": {"currency": "CAD", "amount": "20"}
    })).unwrap());
    let a = &mut doc.input.activities[0];
    a.activity_type = "resource_dependent".into();
    a.duration_type = "fixed_units_per_time".into();
    a.status = "in_progress".into();
    a.actual_start = Some(START.into());
    a.remaining_duration_hours = Some(Hours::from_whole(4));
    a.resources.push(json!({
        "kind": "sam_resource_assignment_v1", "resource_id": "R",
        "planned_units_hours": "8", "remaining_units_hours": "4", "actual_units_hours": "3",
        "actual_cost": {"currency": "CAD", "amount": "60"},
        "fixed_units_per_hour": "2", "drives_activity": true,
    }));
    let mut other = draft("OTHER");
    activity(&mut other, "B");
    store.create_projects([&state, other.state()]).unwrap();
    let request = project_group::Request {
        projects: ["RD", "OTHER"].into_iter().map(|id| ExpectedProject { id: id.into(), revision: 1 }).collect(),
        options_from: "RD".into(),
        data_date: None,
    };
    let preview = review::preview_saved(&store, request.clone()).unwrap();
    assert!(review::commit_saved(&mut store, request.clone(), "different-result").is_err());
    assert_eq!(store.history("RD").unwrap(), [1]);
    assert_eq!(store.history("OTHER").unwrap(), [1]);
    let report = sam_commands::cost_recalc::report(&state.document, None).unwrap();
    assert_eq!(report.assignments[0].remaining.as_ref().unwrap().amount, "80");
    review::commit_saved(&mut store, request.clone(), preview.preview_sha256()).unwrap();
    assert!(review::commit_saved(&mut store, request, preview.preview_sha256()).is_err());
    assert_eq!(store.history("RD").unwrap(), [2, 1]);
    assert_eq!(store.history("OTHER").unwrap(), [2, 1]);

    let reopened = Session::open(&store, "RD").unwrap();
    assert_eq!(json!(reopened.document().input), json!(state.document.input));
    let result = &reopened.state().calculation.as_ref().unwrap().activities[0];
    assert_eq!(result.values["remain_drtn_hr_cnt"], "2");
    let allocations: Vec<ResourceCalculation> = serde_json::from_str(&result.values[RESULT_FIELD]).unwrap();
    assert_eq!(allocations[0].start, "2027-01-06 09:00");
    assert_eq!(allocations[0].finish, "2027-01-06 11:00");
    assert_eq!(allocations[0].remaining_units_per_hour, "2");
    let late: Vec<ResourceLateWindow> = serde_json::from_str(&result.values[LATE_WINDOW_FIELD]).unwrap();
    assert_eq!(late[0].work_hours, 2);
}

#[test]
fn ordinary_schedule_preview_checks_stale_working_copy_and_keeps_legacy_heads() {
    let temp = test_temp::TempDir::new();
    let mut store = Workspace::create(&temp.path().join("schedule.db")).unwrap();
    let mut doc = draft("LIVE");
    activity(&mut doc, "A");
    let mut historical = legacy_state("LEGACY");
    doc.schedule().unwrap();
    historical.calculation = doc.state().calculation.clone();
    store.create_projects([&historical, doc.state()]).unwrap();
    let mut legacy = Session::open(&store, "LEGACY").unwrap();
    assert!(legacy.preview_schedule(Some(&store), None).unwrap_err().contains("Convert to Source Rules"));
    assert_eq!(legacy.save(&mut store).unwrap(), 1);
    assert_eq!(json!(store.load("LEGACY").unwrap().state), json!(historical));

    let mut opened = Session::open(&store, "LIVE").unwrap();
    let preview = opened.preview_schedule(Some(&store), Some("2027-01-07 08:00")).unwrap();
    assert_eq!(store.history("LIVE").unwrap(), [1]);
    activity(&mut opened, "B");
    assert!(opened.apply_review_preview(preview).is_err());
    assert_eq!(store.history("LIVE").unwrap(), [1]);
    let preview = opened.preview_schedule(Some(&store), Some("2027-01-07 08:00")).unwrap();
    opened.apply_review_preview(preview).unwrap();
    assert_eq!(opened.save(&mut store).unwrap(), 2);
    assert_eq!(Session::open(&store, "LIVE").unwrap().document().input.project.data_date, "2027-01-07 08:00");
}
