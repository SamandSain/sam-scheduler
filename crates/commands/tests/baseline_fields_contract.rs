#[allow(dead_code)]
mod reviewed_seed {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-support/reviewed_seed.rs"
));
}
mod test_temp {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-support/temp_dir.rs"
));
}

use sam_commands::{
    Session,
    baseline_fields::{Cell, FIELDS, Report, Row, Subject, field_by_id},
    baseline_network,
    lan::ProjectRevision,
    new_document,
};
use sam_domain::baselines::BaselineSlot;
use serde_json::json;
use std::collections::BTreeSet;

fn task(s: &mut Session, id: &str, replace: bool, hours: u32) {
    reviewed_seed::run(
        s,
        json!({
            "command": "upsert_activity", "previous_id": replace.then_some(id),
            "id": id, "name": id, "wbs": "ROOT", "duration_hours": hours,
        }),
);
}

fn row<'a>(report: &'a Report, subject: Subject, id: &str) -> &'a Row {
    report
.rows
.iter()
.find(|r| r.subject == subject && r.id == id)
.unwrap()
}

fn cell<'a>(row: &'a Row, id: &str) -> Option<&'a Cell> {
    row.cell(field_by_id(id).unwrap())
}

#[test]
fn catalogue_has_distinct_labels_ids_and_formula_provenance() {
    // 287 at the item 3 merge base, 4 DD-01 Match fields (N14), 128 DD-05 to DD-12 fields
    // and 6 N12/N15/N16 current fields.
    assert_eq!(FIELDS.len(), 463);
    assert_eq!(
        FIELDS.iter().map(|f| f.id).collect::<BTreeSet<_>>().len(),
        // Every catalogue entry has its own id and label (463 with DD-08's 38 fields; 425 before).
        463
);
    assert_eq!(
        FIELDS
.iter()
.map(|f| f.label)
.collect::<BTreeSet<_>>()
.len(),
        463
);
    // DD-01 has 44 the database formula fields. N12 counted its 3 formula fields (Estimate Time to Complete, ETC Labor
    // Units, Duration % Complete) into an unfiltered 44 + 3 = 47 on a base without DD-02; the merge kept 47 under
    // DD-02's dd01 filter, where its fields (current.*) never count.
    assert_eq!(
        FIELDS
.iter()
.filter(|f| f.id.starts_with("dd01.") && f.definition_basis == "vendor_formula")
.count(),
        44
);
    assert_eq!(
        FIELDS
.iter()
.filter(|f| f.id.starts_with("current.") && f.definition_basis == "vendor_formula")
.count(),
        3
);
    let dd02 = FIELDS
.iter()
.filter(|f| f.id.starts_with("dd02."))
.collect::<Vec<_>>();
    assert_eq!(dd02.len(), 46);
    assert_eq!(
        dd02.iter()
.filter(|f| f.definition_basis == "vendor_formula")
.count(),
        40
);
    assert_eq!(
        dd02.iter()
.filter(|f| f.definition_basis == "unverified_description")
.count(),
        6
);
    assert!(
        field_by_id("dd02.planned_value_cost_eps")
.unwrap()
.applies(Subject::Eps, BaselineSlot::Project)
);
    assert!(
        !field_by_id("dd02.planned_value_cost_eps")
.unwrap()
.applies(Subject::Project, BaselineSlot::Project)
);
    let dd03 = FIELDS
.iter()
.filter(|f| f.id.starts_with("dd03."))
.collect::<Vec<_>>();
    assert_eq!(dd03.len(), 75);
    assert_eq!(
        dd03.iter()
.filter(|f| f.definition_basis == "vendor_formula")
.count(),
        28
);
    assert_eq!(
        dd03.iter()
.filter(|f| f.definition_basis == "unverified_description")
.count(),
        47
);
    assert!(
        field_by_id("dd03.actual_total_cost_eps")
.unwrap()
.applies(Subject::Eps, BaselineSlot::Primary)
);
    assert!(
        !field_by_id("dd03.actual_total_cost_activities")
.unwrap()
.applies(Subject::Eps, BaselineSlot::Primary)
);
    let dd04 = FIELDS
.iter()
.filter(|f| f.id.starts_with("dd04."))
.collect::<Vec<_>>();
    assert_eq!(dd04.len(), 54);
    assert_eq!(
        dd04.iter()
.filter(|f| f.definition_basis == "vendor_formula")
.count(),
        17
);
    assert_eq!(
        dd04.iter()
.filter(|f| f.definition_basis == "unverified_description")
.count(),
        37
);
    for (scope, other, id) in [
        (Subject::Issue, Subject::Risk, "dd04.identified_date_issue"),
        (Subject::Risk, Subject::Issue, "dd04.identified_date_risk"),
    ] {
        let field = field_by_id(id).unwrap();
        assert!(field.applies(scope, BaselineSlot::Project));
        assert!(!field.applies(other, BaselineSlot::Project));
    }
    let percent = field_by_id("dd04.duration_percent_complete").unwrap();
    assert!(percent.applies(Subject::Activity, BaselineSlot::Project));
    assert!(!percent.applies(Subject::Wbs, BaselineSlot::Project));
    assert!(!percent.applies(Subject::Project, BaselineSlot::Project));
    assert!(FIELDS.iter().all(|f| f.access == "read_only"));
}

#[test]
fn assignments_pair_by_activity_and_resource_with_signed_hours() {
    let mut s =
        Session::new(new_document("DDASSIGN", "Assignments", "2025-01-03 08:00").unwrap()).unwrap();
    task(&mut s, "A", false, 8);
    task(&mut s, "B", false, 8);
    reviewed_seed::run(
        &mut s,
        json!({
            "command": "add_resource", "id": "R", "name": "Labor", "resource_type": "labor",
        }),
);
    let mut state = s.state().clone();
    let hours = |remaining| {
        json!({
            "kind": "sam_resource_assignment_v1", "resource_id": "R",
            "planned_units_hours": "8", "remaining_units_hours": remaining, "actual_units_hours": "0",
        })
    };
    state
.document
.input
.activities
.iter_mut()
.find(|a| a.id == "A")
.unwrap()
.resources = vec![hours("8")];
    let (preview, _) = baseline_network::preview(
        ProjectRevision { revision: 1, state },
        &baseline_network::Request {
            expected_revision: 1,
            changes: vec![
                baseline_network::Change::Capture {
                    name: "Assignments baseline".into(),
                },
                baseline_network::Change::Assign {
                    slot: BaselineSlot::Primary,
                    selection: baseline_network::Selection::Captured,
                },
            ],
        },
)
.unwrap();
    let mut state = preview.project.state;
    for activity in &mut state.document.input.activities {
        activity.resources = vec![hours(if activity.id == "A" { "10" } else { "8" })];
    }
    let s = Session::from_persisted_state(state, 2).unwrap();
    let report = s.baseline_fields(BaselineSlot::Primary, None).unwrap();
    let assignment = |activity| {
        report
.rows
.iter()
.find(|r| {
                r.subject == Subject::Assignment
                    && r.activity_id.as_deref() == Some(activity)
                    && r.id == "R"
            })
.unwrap()
    };
    assert!(
        matches!(cell(assignment("A"), "dd01.variance_bl1_labor_units"), Some(Cell::Exact(value)) if value == "-2")
);
    assert!(assignment("B").baseline.is_none());
    assert!(cell(assignment("B"), "dd01.variance_bl1_labor_units").is_none());
}

#[test]
fn slot_projection_uses_visible_exact_ids_and_working_minutes() {
    let temp = test_temp::TempDir::new();
    let mut store =
        sam_storage::Workspace::create(&temp.path().join("baseline-fields.db")).unwrap();
    let mut s =
        Session::new(new_document("DD01", "Baseline fields", "2025-01-03 08:00").unwrap()).unwrap();
    task(&mut s, "A", false, 8);
    task(&mut s, "HIDDEN", false, 4);
    s.schedule().unwrap();
    s.save(&mut store).unwrap();
    let revision = s.revision();
    let request = baseline_network::Request {
        expected_revision: revision,
        changes: vec![
            baseline_network::Change::Capture {
                name: "Approved baseline".into(),
            },
            baseline_network::Change::Assign {
                slot: BaselineSlot::Primary,
                selection: baseline_network::Selection::Captured,
            },
        ],
    };
    let (preview, changed) = baseline_network::preview(
        ProjectRevision {
            revision,
            state: s.state().clone(),
        },
        &request,
)
.unwrap();
    assert!(changed);
    assert!(
        s.baseline_fields(BaselineSlot::Primary, None)
.unwrap()
.baseline_id
.is_none()
);
    assert!(
        Session::open(&store, "DD01")
.unwrap()
.state()
.baseline_assignments
.is_empty()
);
    store
.save_project_group([(revision, &preview.project.state, changed)])
.unwrap();
    let mut s = Session::open(&store, "DD01").unwrap();
    task(&mut s, "A", true, 24);
    task(&mut s, "ADDED", false, 18);
    s.schedule().unwrap();
    s.save(&mut store).unwrap();
    let live = s.baseline_fields(BaselineSlot::Secondary, None).unwrap();
    assert!(row(&live, Subject::Activity, "A").baseline.is_none());
    assert!(cell(row(&live, Subject::Activity, "A"), "dd01.variance_duration").is_none());
    let report = s.baseline_fields(BaselineSlot::Primary, None).unwrap();
    assert_eq!(report.baseline_name.as_deref(), Some("Approved baseline"));
    let changed = row(&report, Subject::Activity, "A");
    assert!(matches!(
        cell(changed, "dd01.variance_bl1_duration"),
        Some(Cell::Integer(-960))
));
    assert!(matches!(
        cell(changed, "dd01.variance_bl1_finish_date"),
        Some(Cell::Integer(960))
));
    let added = row(&report, Subject::Activity, "ADDED");
    assert!(added.baseline.is_none());
    assert!(cell(added, "dd01.variance_bl1_duration").is_none());
    let root = row(&report, Subject::Wbs, "ROOT");
    assert!(cell(root, "dd01.variance_bl1_finish_date").is_none());

    let visible = BTreeSet::from(["A".to_owned()]);
    let filtered = s
.baseline_fields(BaselineSlot::Primary, Some(&visible))
.unwrap();
    let root = row(&filtered, Subject::Wbs, "ROOT");
    assert!(matches!(
        cell(root, "dd01.bl1_not_started_activities"),
        Some(Cell::Integer(1))
));
    assert!(matches!(
        cell(root, "dd01.variance_bl1_finish_date"),
        Some(Cell::Integer(960))
));
    assert_eq!(
        filtered
.rows
.iter()
.filter(|r| r.subject == Subject::Activity)
.count(),
        1
);

    let path = temp.path().join("fields.json");
    let state = json!(s.state());
    s.export_baseline_fields(BaselineSlot::Primary, &path)
.unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap(),
        json!(report)
);
    assert!(
        s.export_baseline_fields(BaselineSlot::Primary, &path)
.is_err()
);
    assert_eq!(json!(Session::open(&store, "DD01").unwrap().state()), state);
}

#[test]
fn dd04_keeps_imported_dates_separate_from_rescheduling() {
    use sam_exchange::{TextEncoding, project_export, project_import};

    let mut session =
        Session::new(new_document("DD04", "Date fields", "2025-01-06 08:00").unwrap()).unwrap();
    task(&mut session, "A", false, 8);
    let xer = project_export::export(session.document(), "2025-01-06", "USD").unwrap();
    let source = String::from_utf8(xer.bytes).unwrap();
    let mut lines = source.lines().map(str::to_owned).collect::<Vec<_>>();
    let task = lines.iter().position(|line| line == "%T\tTASK").unwrap();
    for (field, stamp) in [
        ("target_start_date", "2025-01-06 08:00"),
        ("target_end_date", "2025-01-06 17:00"),
        ("reend_date", "2025-01-06 17:00"),
        ("late_end_date", "2025-01-08 17:00"),
    ] {
        let header = lines[task + 1].clone();
        let mut values = lines[task + 2]
.split('\t')
.map(str::to_owned)
.collect::<Vec<_>>();
        if let Some(index) = header.split('\t').position(|name| name == field) {
            values[index] = stamp.into();
        } else {
            lines[task + 1].push_str(&format!("\t{field}"));
            values.push(stamp.into());
        }
        lines[task + 2] = values.join("\t");
    }
    let bytes = (lines.join("\r\n") + "\r\n").into_bytes();
    let imported = project_import::preview_source(
        bytes.clone(),
        TextEncoding::Utf8,
        project_import::ImportContext::from_settings(&session.document().settings),
)
.unwrap();
    let mut imported = Session::new(imported.document).unwrap();

    let before = imported
.baseline_fields(BaselineSlot::Project, None)
.unwrap();
    let before = row(&before, Subject::Activity, "A");
    let id = "dd04.remaining_float";
    assert!(matches!(cell(before, id), Some(Cell::Integer(960))));
    assert_eq!(before.date_provenance[id], "retained_source");
    assert!(matches!(
        before.retained_date_inputs.get("target_end_date"),
        Some(Cell::DateTime(value)) if value == "2025-01-06 17:00"
));

    imported.schedule_at("2025-01-07 08:00").unwrap();
    let after = imported
.baseline_fields(BaselineSlot::Project, None)
.unwrap();
    let after = row(&after, Subject::Activity, "A");
    assert!(matches!(cell(after, id), Some(Cell::Integer(0))));
    assert_eq!(after.date_provenance[id], "calculated_schedule");
    assert!(matches!(
        after.retained_date_inputs.get("late_end_date"),
        Some(Cell::DateTime(value)) if value == "2025-01-08 17:00"
));
    assert_eq!(
        imported.document().source_xer.as_ref().unwrap().bytes,
        bytes
);
}

#[test]
fn dd05_through_dd07_keep_catalogue_scope_and_source_basis() {
    for (prefix, entries, documented) in [
        ("dd05.", 18, 1),
        ("dd06.", 13, 2),
        ("dd07.", 12, 2),
        ("dd08.", 38, 0),
        ("dd09.", 26, 2),
        ("dd10.", 18, 4),
        ("dd11.", 19, 0),
        ("dd12.", 22, 1),
    ] {
        let fields = FIELDS
.iter()
.filter(|f| f.id.starts_with(prefix))
.collect::<Vec<_>>();
        assert_eq!(fields.len(), entries);
        assert_eq!(
            fields
.iter()
.filter(|f| f.definition_basis == "vendor_formula")
.count(),
            documented
);
        assert_eq!(
            fields
.iter()
.filter(|f| f.definition_basis == "unverified_description")
.count(),
            entries - documented
);
        assert!(fields.iter().all(|f| f.access == "read_only"));
    }
    let applies = |id: &str, subject| {
        field_by_id(id)
.unwrap()
.applies(subject, BaselineSlot::Project)
    };
    assert!(applies(
        "dd05.allocation_percent",
        Subject::ProjectAssignment
));
    assert!(!applies("dd05.allocation_percent", Subject::Assignment));
    assert!(applies(
        "dd06.actual_not_started_activities_eps",
        Subject::Eps
));
    assert!(!applies(
        "dd06.actual_not_started_activities_eps",
        Subject::Activity
));
    assert!(applies("dd07.issue_code", Subject::Issue));
    assert!(!applies("dd07.issue_code", Subject::Risk));
}

#[test]
fn dd05_distinguishes_hourly_material_and_role_only_assignments() {
    let mut s =
        Session::new(new_document("DD05", "Assignment fields", "2025-01-07 08:00").unwrap())
.unwrap();
    task(&mut s, "A", false, 8);
    task(&mut s, "B", false, 8);
    let detail = |record| json!({"command":"edit_resource_details","edit":{"operation":"save","record":record,"replace":false}});
    for command in [
        json!({"command":"add_resource","id":"L","name":"Crew","resource_type":"labor"}),
        json!({"command":"add_resource","id":"M","name":"Cement","resource_type":"material"}),
        json!({"command":"set_resource_price","resource_id":"L","price":{"amount":"45","currency":"USD"}}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"8","remaining_units_hours":"8"}),
        detail(json!({"kind":"sam_resource_role_v1","id":"ENG","name":"Engineer"})),
        detail(
            json!({"kind":"sam_role_demand_v1","activity_id":"B","role_id":"ENG","planned_hours":"6","remaining_hours":"6"}),
),
        detail(
            json!({"kind":"sam_material_units_v1","resource_id":"M","base_unit":"kg","units":[{"id":"bag","base_quantity":"25"}],"price_per_base_unit":{"amount":"3","currency":"USD"}}),
),
        detail(
            json!({"kind":"sam_material_quantity_v1","activity_id":"B","resource_id":"M","unit":"bag","planned":"4","actual":"0","remaining":"4"}),
),
        // New projects use the rules, where an activity with assignments takes its progress with them
        // (engine progress.rs); half of L's 8 hours are done.
        json!({"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":"2025-01-06 08:00","actual_finish":null,"remaining_duration_hours":4,"assignments":[{"resource_id":"L","actual_units_hours":"4","remaining_units_hours":"4"}]}),
    ] {
        reviewed_seed::run(&mut s, command);
    }
    let report = s.baseline_fields(BaselineSlot::Project, None).unwrap();
    assert!(
        matches!(cell(row(&report, Subject::Assignment, "L"), "dd05.assignment_percent_complete"), Some(Cell::Exact(value)) if value == "50")
);
    assert!(
        cell(
            row(&report, Subject::Assignment, "ENG"),
            "dd05.assignment_percent_complete"
)
.is_none()
);
    assert!(
        cell(
            row(&report, Subject::Assignment, "M"),
            "dd05.assignment_percent_complete"
)
.is_none()
);
    assert!(cell(row(&report, Subject::Assignment, "L"), "dd05.assigned_by").is_none());
    assert!(
        matches!(cell(row(&report, Subject::Activity, "A"), "dd05.resource_ids"), Some(Cell::TextList(ids)) if ids == &["L"])
);
    assert!(
        matches!(cell(row(&report, Subject::Resource, "M"), "dd05.resource_unit_of_measure"), Some(Cell::Text(unit)) if unit == "kg")
);
    assert!(
        matches!(cell(row(&report, Subject::Role, "ENG"), "dd05.role_id_name"), Some(Cell::Text(text)) if text == "ENG - Engineer")
);
}

#[test]
fn dd06_count_drilldown_uses_actual_dates_and_preserves_empty_scope() {
    let mut s =
        Session::new(new_document("DD06", "Count fields", "2025-01-08 08:00").unwrap()).unwrap();
    for id in ["DONE", "STARTED", "WAITING"] {
        task(&mut s, id, false, 8);
    }
    for (id, status, finish, remaining) in [
        ("DONE", "completed", Some("2025-01-06 16:00"), 0),
        ("STARTED", "in_progress", None, 4),
    ] {
        reviewed_seed::run(
            &mut s,
            json!({"command":"activity_progress","id":id,"status":status,
            "actual_start":"2025-01-06 08:00","actual_finish":finish,"remaining_duration_hours":remaining}),
);
    }
    s.schedule().unwrap();
    let s = Session::from_persisted_state(s.state().clone(), 1).unwrap();
    let entire = s.baseline_fields(BaselineSlot::Project, None).unwrap();
    let project = row(&entire, Subject::Project, "DD06");
    for (id, expected) in [
        ("dd06.actual_completed_activities", "DONE"),
        ("dd06.actual_in_progress_activities", "STARTED"),
        ("dd06.actual_not_started_activities", "WAITING"),
    ] {
        let field = field_by_id(id).unwrap();
        assert!(matches!(project.cell(field), Some(Cell::Integer(1))));
        assert_eq!(
            project.count_members(field).unwrap().collect::<Vec<_>>(),
            [("DD06", expected)]
);
    }
    assert!(
        cell(
            row(&entire, Subject::Activity, "DONE"),
            "dd06.remaining_late_finish"
)
.is_none()
);
    assert!(matches!(
        cell(
            row(&entire, Subject::Activity, "WAITING"),
            "dd06.remaining_late_start"
),
        Some(Cell::DateTime(_))
));
    assert!(sam_commands::summaries::report(&s).unwrap()["stored"].is_null());

    let total = field_by_id("dd06.total_activities").unwrap();
    let allowed = BTreeSet::from(["STARTED".to_owned(), "WAITING".to_owned()]);
    for filter in [
        BTreeSet::from(["DONE".to_owned()]),
        BTreeSet::from(["WAITING".to_owned()]),
    ] {
        let admitted = allowed
.intersection(&filter)
.cloned()
.collect::<BTreeSet<_>>();
        let filtered = s
.baseline_fields(BaselineSlot::Project, Some(&admitted))
.unwrap();
        let project = row(&filtered, Subject::Project, "DD06");
        assert!(
            matches!(project.cell(total), Some(Cell::Integer(n)) if *n == admitted.len() as i64)
);
        let members = project
.count_members(total)
.unwrap()
.map(|(_, id)| id)
.collect::<Vec<_>>();
        assert_eq!(
            members,
            admitted.iter().map(String::as_str).collect::<Vec<_>>()
);
        assert!(Report::eps_row("EPS", &[&filtered]).is_err());
    }
    let eps = Report::eps_row("EPS", &[&entire]).unwrap();
    let eps_field = field_by_id("dd06.actual_not_started_activities_eps").unwrap();
    assert_eq!(
        eps.count_members(eps_field).unwrap().collect::<Vec<_>>(),
        [("DD06", "WAITING")]
);
}

#[test]
fn dd07_projects_saved_risk_score_text_and_authored_issue_links() {
    let mut s =
        Session::new(new_document("DD07", "Risk fields", "2025-01-07 08:00").unwrap()).unwrap();
    task(&mut s, "A", false, 8);
    for command in [
        json!({"command":"save_risk","replace":false,"risk":{"id":"R1","name":"Late permit","description":"",
            "status":"open","probability":"High","schedule_impact":"Very High","cost_exposure":"100","activity_ids":["A"]}}),
        json!({"command":"save_issue","replace":false,"issue":{"id":"IS1","title":"Permit","description":"",
            "status":"open","activity_ids":["A"]}}),
    ] {
        reviewed_seed::run(&mut s, command);
    }
    let report = s.baseline_fields(BaselineSlot::Project, None).unwrap();
    let risk = row(&report, Subject::Risk, "R1");
    assert!(
        matches!(cell(risk, "dd07.pre_response_score_text"), Some(Cell::Text(band)) if band == "High")
);
    let issue = row(&report, Subject::Issue, "IS1");
    assert!(matches!(cell(issue, "dd07.issue_code"), Some(Cell::Text(code)) if code == "IS1"));
    assert!(
        matches!(cell(issue, "dd07.issue_applies_to"), Some(Cell::TextList(scope)) if scope == &["Activity A"])
);
    assert!(matches!(
        &issue.issue_origin,
        Some(sam_commands::baseline_fields::IssueOrigin::Authored)
));
    let project = row(&report, Subject::Project, "DD07");
    assert!(cell(project, "dd07.project_risk_score").is_none());
    assert!(cell(project, "dd07.project_risk_exposure").is_none());
    let scoped = s
.baseline_fields(BaselineSlot::Project, Some(&BTreeSet::new()))
.unwrap();
    assert!(
        !scoped
.rows
.iter()
.any(|r| matches!(r.subject, Subject::Issue | Subject::Risk))
);
}

#[test]
fn dd09_steps_wbs_and_link_counts_keep_their_own_scope() {
    let doc = new_document("DETAILS", "Field details", "2025-01-06 08:00").unwrap();
    let mut session = Session::new(doc).unwrap();
    reviewed_seed::run(
        &mut session,
        json!({"command":"add_wbs","id":"NORTH","name":"North","parent":"ROOT"}),
);
    reviewed_seed::run(
        &mut session,
        json!({"command":"add_wbs","id":"CIVIL","name":"Civil","parent":"NORTH"}),
);
    task(&mut session, "A", false, 8);
    task(&mut session, "B", false, 8);
    reviewed_seed::run(
        &mut session,
        json!({"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":"FS","lag_hours":0}),
);
    for (activity, weight, percent) in [("A", 3, "12.5"), ("B", 12, "50")] {
        reviewed_seed::run(
            &mut session,
            json!({"command":"edit_activity_details","edit":{
                "operation":"save","replace":false,"record":{"kind":"sam_weighted_step_v1",
                    "activity_id":activity,"id":"CHECK","name":"Check","weight":weight,"completed":false,"percent_complete":percent}
            }}),
);
    }
    reviewed_seed::run(
        &mut session,
        json!({"command":"save_step","replace":false,
        "step":{"activity_id":"A","id":"OLD","name":"Legacy checklist","completed":true}}),
);
    let full = session
.baseline_fields(BaselineSlot::Project, None)
.unwrap();
    assert!(
        matches!(cell(row(&full, Subject::Wbs, "CIVIL"), "dd09.wbs_path"),
        Some(Cell::Text(path)) if path == "ROOT.NORTH.CIVIL")
);
    assert!(matches!(
        cell(row(&full, Subject::Project, "DETAILS"), "dd09.total_links"),
        Some(Cell::Integer(1))
));

    let visible = BTreeSet::from(["A".to_owned()]);
    let restricted = session
.baseline_fields(BaselineSlot::Project, Some(&visible))
.unwrap();
    assert!(
        cell(
            row(&restricted, Subject::Project, "DETAILS"),
            "dd09.total_links"
)
.is_none()
);
    let steps: Vec<_> = restricted
.rows
.iter()
.filter(|row| row.subject == Subject::Step)
.collect();
    assert_eq!(steps.len(), 2);
    assert!(
        steps
.iter()
.all(|row| row.activity_id.as_deref() == Some("A"))
);
    let weighted = steps.iter().find(|row| row.id == "CHECK").unwrap();
    assert!(
        matches!(cell(weighted, "dd09.step_weight_percent"), Some(Cell::Exact(value)) if value == "75")
);
    assert!(
        matches!(cell(weighted, "dd09.step_percent_complete"), Some(Cell::Exact(value)) if value == "12.5")
);
    assert!(matches!(
        cell(
            row(&restricted, Subject::Activity, "A"),
            "dd09.steps_in_progress"
),
        Some(Cell::Integer(1))
));
}

#[test]
fn dd12_document_metadata_and_visible_bar_types_keep_unset_fields() {
    let doc = new_document("DOCUMENTS", "Documents", "2025-01-06 08:00").unwrap();
    let mut session = Session::new(doc).unwrap();
    for (id, author, reference) in [
        ("D1", Some("Design office"), Some("R-12")),
        ("D2", None, None),
    ] {
        reviewed_seed::run(
            &mut session,
            json!({"command":"edit_activity_details","edit":{
                "operation":"save","replace":false,"record":{"kind":"sam_work_product_v1","id":id,"name":id,
                  "description":"","location":"private-example","media_type":"application/pdf",
                  "author":author,"reference_number":reference}
            }}),
);
    }
    let report = session
.baseline_fields(BaselineSlot::Project, None)
.unwrap();
    let d1 = row(&report, Subject::Document, "D1");
    assert!(
        matches!(cell(d1, "dd12.document_author"), Some(Cell::Text(value)) if value == "Design office")
);
    assert!(
        matches!(cell(d1, "dd12.document_reference_number"), Some(Cell::Text(value)) if value == "R-12")
);
    assert!(cell(d1, "dd12.private_location").is_none());
    assert!(
        cell(
            row(&report, Subject::Document, "D2"),
            "dd12.document_author"
)
.is_none()
);
    assert!(report.rows.iter().any(|row| row.subject == Subject::GanttBar
        && matches!(cell(row, "dd12.bar_type"), Some(Cell::Text(value)) if value == "Remaining work")));
    assert!(
        cell(
            row(&report, Subject::Project, "DOCUMENTS"),
            "dd12.last_published_on"
)
.is_none()
);
}
