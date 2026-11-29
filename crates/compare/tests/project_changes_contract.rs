use sam_compare::project_changes::{ChangeKind, ChangeStatus, compare_documents, parse_document};
use sam_domain::{
    sha256,
    workspace::{ProjectDocument, XerSource},
};
use serde_json::{Value, json};

#[test]
fn activity_code_directory_compare_preserves_opaque_and_known_values() {
    let before = document();
    let mut after = before.clone();
    after.activity_code_directory = vec![json!({"kind":"future_code","references":["X"]})];
    let report = compare_documents(&before, &after).unwrap();
    assert!(matches!(report.status, ChangeStatus::Changed));
    assert_eq!(report.changes[0].entity.kind, "activity_code_directory");
    let mut changed = after.clone();
    changed.activity_code_directory[0]["references"] = json!(["Y"]);
    assert!(matches!(compare_documents(&after, &changed).unwrap().status, ChangeStatus::Changed));
    after.activity_code_directory = vec![json!({"kind":"sam_project_activity_code_v1","id":"ZONE","name":"Zone","max_length":3,"values":[{"id":"N","name":"N-2","description":"North"}]})];
    changed = after.clone();
    changed.activity_code_directory[0]["values"][0]["description"] = json!("North side");
    assert!(matches!(compare_documents(&after, &changed).unwrap().status, ChangeStatus::Changed));
    changed.activity_code_directory[0]["max_length"] = json!(2);
    assert!(compare_documents(&after, &changed).is_err());
}

#[test]
fn activity_steps_compare_opaque_fields_and_order() {
    let before = document();
    let mut after = before.clone();
    after.activity_steps = vec![
        json!({"kind":"future","refs":["A"]}),
        json!({"kind":"future","refs":["B"]}),
    ];
    let report = compare_documents(&before, &after).unwrap();
    assert!(matches!(report.status, ChangeStatus::Changed));
    assert_eq!(report.changes[0].entity.kind, "activity_steps");
    let mut changed = after.clone();
    changed.activity_steps.swap(0, 1);
    assert!(matches!(
        compare_documents(&after, &changed).unwrap().status,
        ChangeStatus::Changed
));
    changed = after.clone();
    changed.activity_steps[0]["refs"] = json!(["C"]);
    assert!(matches!(
        compare_documents(&after, &changed).unwrap().status,
        ChangeStatus::Changed
));
    assert!(matches!(
        compare_documents(&after, &after).unwrap().status,
        ChangeStatus::Unchanged
));
}

#[test]
fn cost_accounts_compare_opaque_directory_and_order() {
    let before = document();
    let mut after = before.clone();
    after.cost_accounts = vec![
        json!({"kind":"future_account","id":"X","refs":["A","B"]}),
        json!({"kind":"future_account","id":"Y","refs":[]}),
    ];
    let report = compare_documents(&before, &after).unwrap();
    assert_eq!(report.changes[0].entity.kind, "cost_accounts");
    let mut reordered = after.clone();
    reordered.cost_accounts.swap(0, 1);
    let reordered_report = compare_documents(&after, &reordered).unwrap();
    assert!(matches!(reordered_report.status, ChangeStatus::Changed));
    assert_eq!(reordered_report.changes[0].entity.kind, "cost_accounts");
    let mut reordered = after.clone();
    reordered.cost_accounts[0]["refs"] = json!(["B", "A"]);
    assert!(matches!(
        compare_documents(&after, &reordered).unwrap().status,
        ChangeStatus::Changed
));
}
#[test]
fn expense_categories_compare_opaque_directory_and_order() {
    let before = document();
    let mut after = before.clone();
    after.expense_categories = vec![json!({"kind":"future_category","refs":["A","B"]})];
    let report = compare_documents(&before, &after).unwrap();
    assert_eq!(report.changes[0].entity.kind, "expense_categories");
    let mut reordered = after.clone();
    reordered.expense_categories[0]["refs"] = json!(["B", "A"]);
    assert!(matches!(
        compare_documents(&after, &reordered).unwrap().status,
        ChangeStatus::Changed
));
}
#[test]
fn expense_records_are_compared_without_ignoring_opaque_fields_or_order() {
    let before = document();
    let mut after = before.clone();
    after.activity_expenses =
        vec![json!({"kind":"future_expense","refs":["A","B"],"money":"001.2300"})];
    let report = compare_documents(&before, &after).unwrap();
    assert!(matches!(report.status, ChangeStatus::Changed));
    assert_eq!(report.changes[0].entity.kind, "activity_expenses");
    let mut reordered = after.clone();
    reordered.activity_expenses[0]["refs"] = json!(["B", "A"]);
    assert!(matches!(
        compare_documents(&after, &reordered).unwrap().status,
        ChangeStatus::Changed
));
    assert!(matches!(
        compare_documents(&after, &after).unwrap().status,
        ChangeStatus::Unchanged
));
}

#[test]
fn additional_calendar_changes_and_duplicate_references_are_visible() {
    let before = document();
    let mut after = before.clone();
    let mut c = after.input.calendar.clone();
    c.id = "EXTRA".into();
    after.input.additional_calendars.push(c.clone());
    let report = compare_documents(&before, &after).unwrap();
    assert!(
        report
.changes
.iter()
.any(|v| v.entity.kind == "additional_calendar" && matches!(v.kind, ChangeKind::Added))
);
    let mut changed = after.clone();
    changed.input.additional_calendars[0].hours_per_day = sam_domain::schedule::Hours::from_whole(9);
    let report = compare_documents(&after, &changed).unwrap();
    assert!(
        report
.changes
.iter()
.any(|v| v.entity.kind == "additional_calendar"
                && v.field.as_deref() == Some("hours_per_day"))
);
    after.input.additional_calendars.push(c);
    assert!(parse_document(&serde_json::to_vec(&after).unwrap()).is_err());
    let mut missing = before;
    missing.input.activities[0].calendar = "MISSING".into();
    assert!(parse_document(&serde_json::to_vec(&missing).unwrap()).is_err());
}

// Lift the original harness tasks/link into explicit current-schema inputs.
// The original fixture is unchanged; none of these values is evidence.
fn document() -> ProjectDocument {
    let original: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/synthetic/input.json")).unwrap();
    let toy: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/synthetic/settings.json"
))
.unwrap();
    let activities: Vec<_> = original["activities"].as_array().unwrap().iter().map(|a| json!({
        "id":a["id"],"wbs":"WORK","type":"task","calendar":"CAL","duration_hours":a["duration_hours"],
        "status":"not_started","duration_type":"fixed_duration_units","percent_complete_type":"duration",
        "actual_start":null,"actual_finish":null,"constraints":[],"resources":[],"expected_finish":null
    })).collect();
    serde_json::from_value(json!({
        "schema_version":1,"name":"Original synthetic comparison fixture",
        "input":{"case_id":"synthetic-document-changes","origin":original["origin"],
            "project":{"id":original["project"],"planned_start":original["data_date"],"data_date":original["data_date"],"must_finish_by":null},
            "calendar":{"id":"CAL","working_weekdays":toy["calendar"]["weekdays"],"work_intervals":toy["calendar"]["intervals"],
                "exceptions":[],"hours_per_day":8,"hours_per_week":40,"hours_per_month":160,"hours_per_year":1920},
            "wbs":[{"id":"ROOT","parent":null},{"id":"WORK","parent":"ROOT"}],
            "activities":activities,"relationships":original["relationships"]},
        "activity_names":{"A1000":"Excavate","A1010":"Place concrete"},"wbs_names":{"ROOT":"Project","WORK":"Work"},
        "settings":{"origin":toy["origin"],"ignore_external_relationships":false,"make_open_ended_critical":false,
            "use_expected_finish":true,"automatic_scheduling":false,"level_during_scheduling":false,"recalculate_assignment_costs":false,
            "progress_mode":"retained_logic","start_to_start_lag_from":"early_start","critical_method":"total_float","critical_threshold_hours":0,
            "float_end_date":"each_project","total_float_method":"smallest","lag_calendar":"predecessor","multiple_float_paths":false,
            "default_project":original["project"],"admin_use_assigned_calendar_conversions":true,"forecast_start_during_scheduling":false}
    })).unwrap()
}

fn source(doc: &mut ProjectDocument, bytes: &[u8]) {
    doc.source_xer = Some(XerSource {
        encoding: "utf8".into(),
        sha256: sha256(bytes),
        bytes: bytes.to_vec(),
    });
}

#[test]
fn deterministic_order_independence_and_read_only_inputs() {
    let before = document();
    let mut after = before.clone();
    after.input.activities.reverse();
    after.input.wbs.reverse();
    let first = serde_json::to_vec(&before).unwrap();
    let second = serde_json::to_vec(&after).unwrap();
    let report = compare_documents(&before, &after).unwrap();
    assert_eq!(report.status, ChangeStatus::Unchanged);
    assert_eq!(report.counts.total_changes, 0);
    assert_ne!(
        report.before.representation_sha256,
        report.after.representation_sha256
);
    assert_eq!(
        serde_json::to_vec(&report).unwrap(),
        serde_json::to_vec(&compare_documents(&before, &after).unwrap()).unwrap()
);
    assert_eq!(first, serde_json::to_vec(&before).unwrap());
    assert_eq!(second, serde_json::to_vec(&after).unwrap());
    assert!(!report.compat_parity_verified);
    assert!(!report.delay_causation_assessed);
}

#[test]
fn reports_names_dates_wbs_settings_and_opaque_payloads_without_interpretation() {
    let before = document();
    let mut after = before.clone();
    after.name = "Update".into();
    after.input.project.data_date = "2026-11-10 08:00".into();
    after.input.activities[0].actual_start = Some("2026-11-09 09:00".into());
    after.input.activities[0].wbs = "ROOT".into();
    after.input.activities[0].constraints =
        vec![json!({"unknown":{"id":"c","value":null,"nested":[1,true,"x"]}})];
    after.input.activities[0].resources =
        vec![json!({"unrecognized_resource":[null,{"units":2.5}]})];
    after.input.calendar.exceptions = vec![json!({"unknown_exception":["day",{"opaque":true}]})];
    after.input.calendar.hours_per_day = sam_domain::schedule::Hours::from_whole(10);
    after
.activity_names
.insert("A1000".into(), "Excavation renamed".into());
    after.wbs_names.insert("WORK".into(), "Updated work".into());
    after.settings.progress_mode = "unsupported_mode".into();
    let report = compare_documents(&before, &after).unwrap();
    assert_eq!(report.status, ChangeStatus::Changed);
    assert_eq!(report.counts.total_changes, 11);
    assert_eq!(report.counts.modified_fields, 11);
    assert_eq!(report.counts.changed_entities, 6);
    let change = |kind: &str, field: &str| {
        report
.changes
.iter()
.find(|c| c.entity.kind == kind && c.field.as_deref() == Some(field))
.unwrap()
    };
    let start = serde_json::to_value(change("activity", "actual_start")).unwrap();
    assert!(start.as_object().unwrap().contains_key("before"));
    assert_eq!(start["before"], Value::Null);
    assert_eq!(start["after"], "2026-11-09 09:00");
    assert_eq!(
        change("activity", "constraints").after,
        Some(json!(after.input.activities[0].constraints))
);
    assert_eq!(
        change("activity", "resources").after,
        Some(json!(after.input.activities[0].resources))
);
    assert_eq!(
        change("calendar", "exceptions").after,
        Some(json!(after.input.calendar.exceptions))
);
    assert_eq!(change("wbs", "name").before, Some(json!("Work")));
    // Reversing reports keeps values and exact entity keys, without a causal label.
    let reverse = compare_documents(&after, &before).unwrap();
    for (a, b) in report.changes.iter().zip(&reverse.changes) {
        assert_eq!(a.entity, b.entity);
        assert_eq!(a.before, b.after);
        assert_eq!(a.after, b.before);
    }
}

#[test]
fn id_edit_with_source_provenance_stays_removal_and_addition() {
    let mut before = document();
    source(
        &mut before,
        include_bytes!("../../../tests/fixtures/synthetic/original.xer"),
);
    let mut after = before.clone();
    after.input.activities[0].id = "RENAMED".into();
    let name = after.activity_names.remove("A1000").unwrap();
    after.activity_names.insert("RENAMED".into(), name);
    after
.activity_source_codes
.insert("RENAMED".into(), "A1000".into());
    after.input.relationships[0].predecessor = "RENAMED".into();
    let report = compare_documents(&before, &after).unwrap();
    assert_eq!(report.counts.removed_entities, 2);
    assert_eq!(report.counts.added_entities, 3);
    assert_eq!(report.counts.modified_fields, 0);
    let old = report
.changes
.iter()
.find(|c| c.entity.kind == "activity" && c.kind == ChangeKind::Removed)
.unwrap();
    let new = report
.changes
.iter()
.find(|c| c.entity.kind == "activity" && c.kind == ChangeKind::Added)
.unwrap();
    assert_eq!(old.entity.ids, vec!["SYNTHETIC", "A1000"]);
    assert_eq!(new.entity.ids, vec!["SYNTHETIC", "RENAMED"]);
    let json = serde_json::to_value(new).unwrap();
    assert!(!json.as_object().unwrap().contains_key("before"));
    assert_eq!(json["after"]["id"], "RENAMED");
}

#[test]
fn project_ids_scope_activity_wbs_relationship_and_provenance_matches() {
    let before = document();
    let mut after = before.clone();
    after.input.project.id = "OTHER".into();
    after.settings.default_project = "OTHER".into();
    let report = compare_documents(&before, &after).unwrap();
    assert_eq!(report.counts.removed_entities, 5);
    assert_eq!(report.counts.added_entities, 5);
    assert_eq!(report.counts.modified_fields, 2);
    assert!(
        report
.changes
.iter()
.filter(|c| c.entity.kind == "activity")
.all(|c| c.kind != ChangeKind::Modified)
);
}

#[test]
fn relationship_type_lag_and_opaque_array_order_remain_visible() {
    let before = document();
    let mut after = before.clone();
    after.input.relationships[0].relationship_type = "SS".into();
    after.input.relationships[0].lag_hours = sam_domain::schedule::SignedHours::from_whole(-2);
    let report = compare_documents(&before, &after).unwrap();
    assert_eq!(report.counts.modified_fields, 2);
    assert!(
        report
.changes
.iter()
.all(|c| c.entity.kind == "relationship")
);
    let mut before = before;
    before.input.activities[0].resources = vec![json!({"a":1}), json!({"b":2})];
    let mut after = before.clone();
    after.input.activities[0].resources.reverse();
    assert_eq!(
        compare_documents(&before, &after)
.unwrap()
.counts
.modified_fields,
        1
);
}

#[test]
fn two_relationship_types_between_one_pair_are_both_kept() {
    // Real schedules link one pair by a start-to-start and a finish-to-finish (the real-series check of Window Analysis,
    //): the comparison keeps both, each by its type, and a pair linked once keeps its two-ID key.
    let before = document();
    let mut after = before.clone();
    let mut r = after.input.relationships[0].clone();
    r.relationship_type = if r.relationship_type == "SS" { "FF".into() } else { "SS".into() };
    after.input.relationships.push(r);
    let report = compare_documents(&before, &after).expect("two types between one pair compare");
    let relationship_ids: Vec<&Vec<String>> = report.changes.iter().filter(|c| c.entity.kind.as_str() == "relationship").map(|c| &c.entity.ids).collect();
    // The once-linked pair's key goes, and each of its two links now has a key of its own with its type.
    assert_eq!(relationship_ids.iter().filter(|ids| ids.len() == 4).count(), 2, "{relationship_ids:?}");
}

#[test]
fn duplicate_or_orphan_identity_never_silently_disappears() {
    let before = document();
    for failure in 0..6 {
        let mut after = before.clone();
        match failure {
            0 => after
.input
.activities
.push(after.input.activities[0].clone()),
            1 => after.input.wbs.push(after.input.wbs[0].clone()),
            2 => {
                // The same type twice between one pair. (Two types between one pair are real schedules' own: see
                // two_relationship_types_between_one_pair_are_both_kept.)
                let r = after.input.relationships[0].clone();
                after.input.relationships.push(r);
            }
            3 => {
                after
.activity_names
.insert("ABSENT".into(), "orphan".into());
            }
            4 => {
                after
.activity_source_codes
.insert("A1000".into(), "original".into());
            }
            _ => after.input.relationships[0].successor = "ABSENT".into(),
        }
        assert!(
            compare_documents(&before, &after).is_err(),
            "failure {failure}"
);
    }
}

#[test]
fn source_integrity_and_byte_only_changes_are_visible_without_source_content() {
    let mut before = document();
    source(&mut before, b"private original source");
    let mut after = before.clone();
    after.source_xer.as_mut().unwrap().bytes.push(b'!');
    assert!(
        compare_documents(&before, &after)
.unwrap_err()
.contains("checksum")
);
    source(&mut after, b"private original source!");
    let report = compare_documents(&before, &after).unwrap();
    assert_eq!(report.counts.modified_fields, 2);
    assert!(report.changes.iter().all(|c| c.entity.kind == "source_xer"));
    let serialized = serde_json::to_string(&report).unwrap();
    assert!(!serialized.contains("private original source"));
    assert!(!serialized.contains("bytes\":"));
    after.source_xer = None;
    let removed = compare_documents(&before, &after).unwrap();
    assert_eq!(removed.counts.removed_entities, 1);
}

#[test]
fn parser_rejects_duplicate_fields_even_inside_opaque_payloads_and_preserves_values() {
    let doc = document();
    let original = serde_json::to_string(&doc).unwrap();
    assert_eq!(
        serde_json::to_value(parse_document(original.as_bytes()).unwrap()).unwrap(),
        serde_json::to_value(&doc).unwrap()
);
    for replacement in [
        r#""resources":[{"x":1,"x":2}]"#,
        r#""resources":[{"deep":[{"x":null,"x":false}]}]"#,
    ] {
        let invalid = original.replacen("\"resources\":[]", replacement, 1);
        assert!(
            parse_document(invalid.as_bytes())
.unwrap_err()
.contains("Duplicate JSON object key")
);
    }
    let invalid = original.replacen(
        "\"schema_version\":1",
        "\"schema_version\":1,\"schema_version\":1",
        1,
);
    assert!(
        parse_document(invalid.as_bytes())
.unwrap_err()
.contains("Duplicate JSON object key")
);
    let mut with_values = doc;
    with_values.input.activities[0].resources = vec![
        json!({"unsigned":u64::MAX,"signed":i64::MIN,"fraction":0.25,"null":null,"text":"α","array":[true,false]}),
    ];
    let parsed = parse_document(&serde_json::to_vec(&with_values).unwrap()).unwrap();
    assert_eq!(
        parsed.input.activities[0].resources,
        with_values.input.activities[0].resources
);
}

#[test]
fn directory_resource_entities_are_never_silently_omitted() {
    use sam_domain::workspace::{LocalResource, ResourceType};
    let before = document();
    let mut after = before.clone();
    after.resource_directory.push(LocalResource {
        contact: None,
        active: None,
        dated_capacities: vec![],
        capacity_units_per_hour: None,
        flat_price_per_hour: None,
        dated_prices: vec![],
        mspdi_rates: None,
        overtime_factor: None,
        shift: None,
        parent_id: None,
        id: "R.1".into(),
        name: "Crew".into(),
        resource_type: ResourceType::Labor,
        calendar_id: None,
        notes: None,
    });
    let added = compare_documents(&before, &after).unwrap();
    assert_eq!(added.counts.added_entities, 1);
    assert_eq!(added.changes[0].entity.kind, "resource");
    assert_eq!(
        added.changes[0].entity.ids,
        vec![before.input.project.id.clone(), "R.1".into()]
);
    let mut changed = after.clone();
    changed.resource_directory[0].calendar_id = Some(changed.input.calendar.id.clone());
    let reference = compare_documents(&after, &changed).unwrap();
    assert_eq!(reference.counts.modified_fields, 1);
    assert_eq!(reference.changes[0].field.as_deref(), Some("calendar_id"));
    assert_eq!(reference.changes[0].before, None);
    assert_eq!(
        reference.changes[0].after,
        Some(serde_json::json!(changed.input.calendar.id))
);
    changed.resource_directory[0].calendar_id = None;
    changed.resource_directory[0].resource_type = ResourceType::Material;
    let result = compare_documents(&after, &changed).unwrap();
    assert_eq!(result.counts.modified_fields, 1);
    assert_eq!(result.changes[0].field.as_deref(), Some("resource_type"));
    assert_eq!(
        compare_documents(&changed, &before)
.unwrap()
.counts
.removed_entities,
        1
);
    after
.resource_directory
.push(after.resource_directory[0].clone());
    assert!(compare_documents(&after, &before).is_err());
}
#[test]
fn activity_code_assignments_are_retained_in_comparison() {
    let before = document();
    let mut after = before.clone();
    let unknown = serde_json::json!({"kind":"future_assignment","refs":["A"],"payload":{"x":7}});
    after.activity_code_assignments.push(unknown);
    let result = compare_documents(&before, &after).unwrap();
    assert_eq!(result.counts.added_entities, 1);
    assert_eq!(result.changes[0].entity.kind, "activity_code_assignments");
    let removed = compare_documents(&after, &before).unwrap();
    assert_eq!(removed.counts.removed_entities, 1);
    let mut changed = after.clone();
    changed.activity_code_assignments[0]["payload"]["x"] = serde_json::json!(9);
    let modified = compare_documents(&after, &changed).unwrap();
    assert_eq!(modified.changes.len(), 1);
    assert_eq!(modified.changes[0].field.as_deref(), Some("records"));
    assert_eq!(modified.changes[0].before, Some(serde_json::json!(after.activity_code_assignments)));
    assert_eq!(modified.changes[0].after, Some(serde_json::json!(changed.activity_code_assignments)));
    changed.activity_code_assignments.push(serde_json::json!({"kind":"future_other","keep":true}));
    let mut reordered = changed.clone();
    reordered.activity_code_assignments.reverse();
    let order = compare_documents(&changed, &reordered).unwrap();
    assert_eq!(order.changes.len(), 1);
    assert_eq!(order.changes[0].before, Some(serde_json::json!(changed.activity_code_assignments)));
    assert_eq!(order.changes[0].after, Some(serde_json::json!(reordered.activity_code_assignments)));
}

#[test]
fn activity_udf_values_are_retained_in_comparison() {
    let before = document();
    let mut after = before.clone();
    let unknown = serde_json::json!({"kind":"future_assignment","refs":["A"],"payload":{"x":7}});
    after.activity_udf_values.push(unknown);
    let result = compare_documents(&before, &after).unwrap();
    assert_eq!(result.counts.added_entities, 1);
    assert_eq!(result.changes[0].entity.kind, "activity_udf_values");
    let removed = compare_documents(&after, &before).unwrap();
    assert_eq!(removed.counts.removed_entities, 1);
    let mut changed = after.clone();
    changed.activity_udf_values[0]["payload"]["x"] = serde_json::json!(9);
    let modified = compare_documents(&after, &changed).unwrap();
    assert_eq!(modified.changes.len(), 1);
    assert_eq!(modified.changes[0].field.as_deref(), Some("records"));
    assert_eq!(modified.changes[0].before, Some(serde_json::json!(after.activity_udf_values)));
    assert_eq!(modified.changes[0].after, Some(serde_json::json!(changed.activity_udf_values)));
    changed.activity_udf_values.push(serde_json::json!({"kind":"future_other","keep":true}));
    let mut reordered = changed.clone();
    reordered.activity_udf_values.reverse();
    let order = compare_documents(&changed, &reordered).unwrap();
    assert_eq!(order.changes.len(), 1);
    assert_eq!(order.changes[0].before, Some(serde_json::json!(changed.activity_udf_values)));
    assert_eq!(order.changes[0].after, Some(serde_json::json!(reordered.activity_udf_values)));
}

#[test]
fn activity_udf_definitions_are_retained_in_comparison() {
    let before = document();
    let mut after = before.clone();
    let unknown = serde_json::json!({"kind":"future_assignment","refs":["A"],"payload":{"x":7}});
    after.activity_udf_definitions.push(unknown);
    let result = compare_documents(&before, &after).unwrap();
    assert_eq!(result.counts.added_entities, 1);
    assert_eq!(result.changes[0].entity.kind, "activity_udf_definitions");
    let removed = compare_documents(&after, &before).unwrap();
    assert_eq!(removed.counts.removed_entities, 1);
    let mut changed = after.clone();
    changed.activity_udf_definitions[0]["payload"]["x"] = serde_json::json!(9);
    let modified = compare_documents(&after, &changed).unwrap();
    assert_eq!(modified.changes.len(), 1);
    assert_eq!(modified.changes[0].field.as_deref(), Some("records"));
    assert_eq!(modified.changes[0].before, Some(serde_json::json!(after.activity_udf_definitions)));
    assert_eq!(modified.changes[0].after, Some(serde_json::json!(changed.activity_udf_definitions)));
    changed.activity_udf_definitions.push(serde_json::json!({"kind":"future_other","keep":true}));
    let mut reordered = changed.clone();
    reordered.activity_udf_definitions.reverse();
    let order = compare_documents(&changed, &reordered).unwrap();
    assert_eq!(order.changes.len(), 1);
    assert_eq!(order.changes[0].before, Some(serde_json::json!(changed.activity_udf_definitions)));
    assert_eq!(order.changes[0].after, Some(serde_json::json!(reordered.activity_udf_definitions)));
}
