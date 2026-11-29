//! SCHEDULE-014 (MULTI-1): a shared group's options-only save is staged from clean saved heads and
//! changes nothing else; Must Finish By on one member of a group sets that member's backward pass
//! under either finish scope while the other member keeps the group finish (the 22.12 release MOM1/MOM3).
//! Written to be run at the end of the whole build.
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document, project_creation, project_group::{self, SavedOptions}};
use serde_json::json;

const DATA_DATE: &str = "2027-01-04 08:00";

/// A standard-rules project with a chain of activities (hours each), optionally with Must Finish By.
fn draft(id: &str, hours: &[i64], finish_scope: &str, must_finish_by: Option<&str>) -> Session {
    let mut doc = new_document(id, id, DATA_DATE).unwrap();
    doc.settings.calculation_rules = Some(sam_engine::compat::RULES.into());
    doc.settings.float_end_date = finish_scope.into();
    doc.input.project.must_finish_by = must_finish_by.map(str::to_owned);
    let mut s = Session::new(doc).unwrap();
    let mut previous: Option<String> = None;
    for (i, h) in hours.iter().enumerate() {
        let activity = format!("{id}{i}");
        reviewed_seed::run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":activity,"name":activity,"wbs":"ROOT","duration_hours":h}));
        if let Some(p) = previous {
            reviewed_seed::run(&mut s, json!({"command":"link","predecessor":p,"successor":activity}));
        }
        previous = Some(activity);
    }
    s
}

fn create(db: &mut sam_storage::Workspace, s: &mut Session) {
    let review = project_creation::preview(db, s).unwrap();
    project_creation::commit(db, s, &review.preview_sha256).unwrap();
}

fn member(id: &str, hours: &[i64], finish_scope: &str, must_finish_by: Option<&str>) -> Session {
    let mut s = draft(id, hours, finish_scope, must_finish_by);
    let temp = test_temp::TempDir::new();
    let mut db = sam_storage::Workspace::create(&temp.path().join(format!("{id}.db"))).unwrap();
    create(&mut db, &mut s);
    s
}

#[test]
fn reviewed_options_save_keeps_progress_mode_and_prior_results_without_publishing_drafts() {
    let temp = test_temp::TempDir::new();
    let mut db = sam_storage::Workspace::create(&temp.path().join("options.db")).unwrap();
    let mut a = draft("A", &[8], "all_projects", None);
    let mut doc = a.document().clone();
    doc.settings.progress_mode = "progress_override".into();
    doc.settings.lag_calendar = "successor".into();
    a = Session::new(doc).unwrap();
    let mut b = draft("B", &[8], "each_project", None);
    b.schedule().unwrap();
    let prior = json!(b.state().displayed_calculation());
    create(&mut db, &mut a);
    create(&mut db, &mut b);
    let preview = project_group::preview_local_options(&db, &[&mut a, &mut b], "A", SavedOptions::Selected).unwrap();
    reviewed_seed::run(&mut b, json!({"command":"upsert_activity","previous_id":null,"id":"NEW","name":"New","wbs":"ROOT","duration_hours":8}));
    assert!(project_group::persist_options(&mut db, &mut [&mut a, &mut b], "A", SavedOptions::Selected, &preview.preview_sha256).is_err());
    assert_eq!(db.history("B").unwrap(), vec![1]);

    let preview = project_group::preview_local_options(&db, &[&mut a, &mut b], "A", SavedOptions::Selected).unwrap();
    project_group::persist_options(&mut db, &mut [&mut a, &mut b], "A", SavedOptions::Selected, &preview.preview_sha256).unwrap();
    let reopened = Session::open(&db, "B").unwrap();
    assert_eq!(reopened.document().settings.progress_mode, "progress_override");
    assert_eq!(reopened.document().settings.lag_calendar, "successor");
    assert_eq!(json!(reopened.state().displayed_calculation()), prior);
    assert_eq!(reopened.document().input.activities.len(), 1);
    assert!(b.dirty());
    assert_eq!(b.document().input.activities.len(), 2);

    let request = project_group::OptionsRequest {
        projects: ["A", "B"].map(|id| project_group::ExpectedProject { id: id.into(), revision: 1 }).into(),
        options_from: "A".into(),
    };
    assert!(project_group::persist_saved_options(&mut db, request, SavedOptions::Selected, &preview.preview_sha256).is_err());
    assert_eq!(db.history("A").unwrap(), vec![1]);
    assert_eq!(db.history("B").unwrap(), vec![2, 1]);
}

#[test]
fn forecast_overrides_a_common_date_only_for_the_member_that_has_one() {
    let mut a = draft("A", &[8], "all_projects", None);
    let mut doc = a.document().clone();
    doc.settings.forecast_start_during_scheduling = true;
    doc.project_record = Some(sam_domain::project_record::ProjectRecord {
        forecast_start: Some("2027-01-08 08:00".into()), ..Default::default()
    });
    a = Session::new(doc).unwrap();
    let mut b = draft("B", &[8], "each_project", None);
    project_group::schedule_reviewed(&mut [&mut a, &mut b], "A", Some("2027-01-06 08:00")).unwrap();
    assert_eq!(a.document().input.project.data_date, "2027-01-08 08:00");
    assert_eq!(a.document().input.project.planned_start, DATA_DATE);
    assert!(sam_domain::project_record::effective(a.document()).forecast_start.is_none());
    assert_eq!(b.document().input.project.data_date, "2027-01-06 08:00");
    assert!(a.notices().iter().any(|line| line.contains("applied Forecast Start in 1 project")));
}

fn total_float(s: &Session, activity: &str) -> String {
    s.state().calculation.as_ref().unwrap().activities.iter()
.find(|a| a.key.activity == activity).unwrap()
.values["total_float_hr_cnt"].clone()
}

#[test]
fn shared_options_stage_carries_the_source_options_to_every_member() {
    let mut a = member("A", &[16, 8], "all_projects", None);
    let mut b = member("B", &[80], "each_project", None);
    let (a_state, b_state) = (a.state().clone(), b.state().clone());
    let staged = project_group::stage_options(&[&mut a, &mut b], "A", SavedOptions::Selected).unwrap();
    assert!(!staged[0].1, "the source's own options already agree");
    assert!(staged[1].1, "the other member takes the source's options");
    assert_eq!(json!(staged[0].0.document.settings), json!(a_state.document.settings));
    assert_eq!(staged[1].0.document.settings.float_end_date, "all_projects");
    // Options only: the member's own identity and dates stay, and nothing is saved by staging.
    assert_eq!(staged[1].0.document.input.project.id, "B");
    assert_eq!(staged[1].0.document.input.project.data_date, b_state.document.input.project.data_date);
    assert_eq!(json!(a.state().document.settings), json!(a_state.document.settings));
    assert_eq!(json!(b.state().document.settings), json!(b_state.document.settings));
}

#[test]
fn shared_options_stage_refuses_a_member_with_unsaved_changes_and_an_unknown_source() {
    let mut a = member("A", &[16], "all_projects", None);
    let mut b = member("B", &[8], "each_project", None);
    a.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":"EXTRA","name":"Extra","wbs":"ROOT","duration_hours":8})).unwrap()).unwrap();
    assert!(a.dirty());
    let error = project_group::stage_options(&[&mut a, &mut b], "A", SavedOptions::Selected).unwrap_err();
    assert!(error.contains("Project A") && error.contains("unsaved") || error.contains("save the working changes"), "{error}");
    let mut c = member("C", &[8], "each_project", None);
    let mut d = member("D", &[8], "each_project", None);
    let error = project_group::stage_options(&[&mut c, &mut d], "MISSING", SavedOptions::Selected).unwrap_err();
    assert!(error.contains("options source must be an open project"), "{error}");
}

#[test]
fn shared_options_default_choice_resets_the_source_options_for_every_member() {
    let mut a = member("A", &[16], "all_projects", None);
    let mut b = member("B", &[8], "all_projects", None);
    let staged = project_group::stage_options(&[&mut a, &mut b], "A", SavedOptions::Default).unwrap();
    assert!(staged.iter().all(|(_, changed)| *changed));
    assert!(staged.iter().all(|(state, _)| state.document.settings.float_end_date == staged[0].0.document.settings.float_end_date));
    assert_ne!(staged[0].0.document.settings.float_end_date, "all_projects");
}

#[test]
fn must_finish_by_sets_the_member_late_dates_under_either_finish_scope() {
    for scope in ["all_projects", "each_project"] {
        // P1 finishes after 3 working days; P2 is much longer, so the group finish is later.
        let mut open = [member("P1", &[16, 8], scope, None), member("P2", &[80], scope, None)];
        let mut members: Vec<_> = open.iter_mut().collect();
        project_group::schedule(&mut members, "P1", None).unwrap();
        let free = total_float(&open[0], "P10");
        let mut held = [member("P1", &[16, 8], scope, Some("2027-01-06 17:00")), member("P2", &[80], scope, None)];
        let mut members: Vec<_> = held.iter_mut().collect();
        project_group::schedule(&mut members, "P1", None).unwrap();
        assert_eq!(total_float(&held[0], "P10"), "0", "Must Finish By equals the early finish under {scope}");
        // The other member keeps the finish its scope gives it.
        assert_eq!(total_float(&held[1], "P20"), total_float(&open[1], "P20"));
        if scope == "all_projects" {
            assert_ne!(free, "0", "without Must Finish By the group finish gives P1 float");
        }
    }
}
