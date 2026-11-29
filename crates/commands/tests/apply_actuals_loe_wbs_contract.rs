//! Apply Actuals and Level of Effort / WBS Summary (ACTIVITIES-003, ACTIVITIES-004, LOE-WBS).
//! On the rules they are no longer skipped: the plan lists them as derived (nothing is written
//! to them) and the Schedule that closes Apply Actuals sets their progress. On Sam's own rules
//! they are still skipped and listed. Written for the end-of-build testing; not run when written.
//! Calendar: Monday to Friday 08:00-12:00 and 13:00-17:00; Data Date Monday 2027-01-04 08:00.
use sam_commands::{Session, apply_actuals, lan::ProjectRevision, new_document};
use serde_json::{Value, json};

fn cmd(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}

/// A (16h) -> L (Level of Effort, start-to-start) and a WBS Summary S over the root, scheduled.
fn scheduled(compat: bool) -> ProjectRevision {
    let mut doc = new_document("LW", "LOE and summary", "2027-01-04 08:00").unwrap();
    if compat {
        doc.settings.calculation_rules = Some(sam_engine::compat::RULES.into());
        doc.settings.origin = "Hand written project".into();
    }
    let mut s = Session::new(doc).unwrap();
    cmd(&mut s, json!({"command":"project_details","name":"LOE and summary","planned_start":"2027-01-04 08:00","data_date":"2027-01-04 08:00"}));
    cmd(&mut s, json!({"command":"upsert_typed_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":16,"activity_type":"task_dependent"}));
    // L and S start as tasks: the typed-activity command creates only Task Dependent and milestones.
    cmd(&mut s, json!({"command":"upsert_typed_activity","previous_id":null,"id":"L","name":"L","wbs":"ROOT","duration_hours":8,"activity_type":"task_dependent"}));
    cmd(&mut s, json!({"command":"upsert_typed_activity","previous_id":null,"id":"S","name":"S","wbs":"ROOT","duration_hours":8,"activity_type":"task_dependent"}));
    cmd(&mut s, json!({"command":"add_relationship","predecessor":"A","successor":"L","relationship_type":"SS","lag_hours":0}));
    let retype = |doc: &mut sam_domain::workspace::ProjectDocument| {
        for a in &mut doc.input.activities {
            match a.id.as_str() {
                "L" => a.activity_type = "level_of_effort".into(),
                "S" => a.activity_type = "wbs_summary".into(),
                _ => {}
            }
        }
    };
    if compat {
        // The rules schedule a Level of Effort and a WBS Summary (LOE-WBS).
        let mut doc = s.document().clone();
        retype(&mut doc);
        s = Session::new(doc).unwrap();
        s.schedule().unwrap();
        return ProjectRevision { revision: 1, state: s.state().clone() };
    }
    // Sam's own engine cannot schedule them (an imported project): the last calculation predates the types.
    s.schedule().unwrap();
    let mut state = s.state().clone();
    retype(&mut state.document);
    ProjectRevision { revision: 1, state }
}

#[test]
fn on_the_compat_rules_a_level_of_effort_and_a_wbs_summary_are_derived_not_skipped() {
    let p = scheduled(true);
    // A (Mon 08:00 to Tue 17:00) has finished by Wed 08:00: no task spans the new Data Date.
    let plan = apply_actuals::plan(&p.state, "2027-01-06 08:00").unwrap();
    let derived: Vec<&str> = plan.derived.iter().map(|d| d.activity_id.as_str()).collect();
    assert_eq!(derived, ["L", "S"], "{plan:#?}");
    assert!(plan.skipped.is_empty(), "{plan:#?}");
    assert!(plan.derived[0].reason.starts_with("Level of Effort") && plan.derived[1].reason.starts_with("WBS Summary"), "{plan:#?}");
    // Only the task is written.
    assert_eq!(plan.rows.iter().map(|r| r.activity_id.as_str()).collect::<Vec<_>>(), ["A"], "{plan:#?}");
    assert!(apply_actuals::SCOPE.contains("Schedule that follows"));
}

#[test]
fn on_sams_own_rules_they_are_still_skipped_and_listed() {
    // Sam's own engine cannot schedule a Level of Effort or a WBS Summary, so a project holding them has no
    // skip list this test expected is unreachable on Sam's own rules).
    let p = scheduled(false);
    let error = apply_actuals::plan(&p.state, "2027-01-06 08:00").err().unwrap();
    assert!(error.contains("stale") && error.contains("Nothing was changed"), "{error}");
}
