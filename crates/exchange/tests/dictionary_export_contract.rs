//! File > Export > Resource Only and Role Only: the dictionary export writes the resource or role tables and no project rows.
use sam_domain::workspace::ProjectDocument;
use sam_exchange::{TextEncoding, XerDocument, project_export::{self, Dictionary}};
use std::collections::BTreeMap;

fn document() -> ProjectDocument {
    let input = serde_json::from_str(include_str!(
        "../../../tests/fixtures/first-schedule/input-before.json"
))
.unwrap();
    let settings = serde_json::from_str(include_str!(
        "../../../tests/fixtures/first-schedule/settings.json"
))
.unwrap();
    let mut d = ProjectDocument {
        native_compat: None,
        original_source_xer: None,
        assignment_pricing: None,
        interproject_relationships: vec![],
        activity_planned_finishes: BTreeMap::new(),
        activity_numbering: None,
        activity_expenses: vec![],
        activity_steps: vec![],
        activity_notes: vec![],
        activity_details: vec![],
        finance: vec![],
        global_changes: vec![],
        thresholds: vec![],
        resource_cost_accounts: vec![],
        resource_details: vec![],
        project_issues: vec![],
        project_risks: vec![],
        top_down: vec![],
        project_record: None,
        expense_categories: vec![],
        cost_accounts: vec![],
        activity_udf_definitions: vec![],
        activity_udf_values: vec![],
        activity_code_directory: vec![],
        structure_codes: vec![],
        subject_udfs: vec![],
        activity_code_assignments: vec![],
        resource_directory: vec![],
        schema_version: 1,
        source_xer: None,
        activity_source_codes: BTreeMap::new(),
        wbs_source_codes: Default::default(),
        adopted_families: Default::default(),
        source_project_ids: Default::default(),
        activity_guids: BTreeMap::new(),
        name: "Original exchange project".into(),
        input,
        settings,
        activity_names: BTreeMap::new(),
        wbs_names: BTreeMap::new(),
        wbs_categories: BTreeMap::new(),
        wbs_details: None,
    };
    for a in &d.input.activities {
        d.activity_names
.insert(a.id.clone(), format!("Work {}", a.id));
    }
    for w in &d.input.wbs {
        d.wbs_names.insert(
            w.id.clone(),
            if w.parent.is_none() {
                d.name.clone()
            } else {
                "Work package".into()
            },
);
    }
    d
}

fn read(d: &ProjectDocument, which: Dictionary) -> XerDocument {
    let x = project_export::export_dictionary(d, "2026-11-23", "CAD", which).unwrap();
    XerDocument::parse(x.bytes, TextEncoding::Windows1252).unwrap()
}

fn with_resources() -> ProjectDocument {
    let mut d = document();
    d.resource_directory = vec![serde_json::from_value(serde_json::json!({"id":"EL1","name":"Electrician","resource_type":"labor"})).unwrap()];
    d.resource_details = vec![serde_json::json!({"kind":"sam_resource_role_v1","id":"FORE","name":"Foreman"})];
    d
}

#[test]
fn resource_only_export_has_the_resource_tables_and_no_project_rows() {
    let x = read(&with_resources(), Dictionary::Resources);
    assert_eq!(x.table("RSRC").unwrap().rows.len(), 1);
    assert!(x.table("CURRTYPE").is_ok(), "Source writes CURRTYPE, RSRC, CALENDAR, RSRCRATE");
    // names none (it works the activity's calendar), so CALENDAR is written when a resource row names a calendar.
    let rsrc = x.table("RSRC").unwrap();
    let names_a_calendar = rsrc.rows.iter().any(|r| !r[rsrc.field("clndr_id").unwrap()].is_empty());
    assert_eq!(x.table("CALENDAR").is_ok(), names_a_calendar, "CALENDAR follows the calendars the resources name");
    for gone in ["PROJECT", "PROJWBS", "TASK", "TASKPRED", "TASKRSRC", "ROLES", "ROLERATE"] {
        assert!(x.table(gone).is_err(), "{gone} must not be in a resource-only file");
    }
}

#[test]
fn role_only_export_has_the_role_tables_and_no_resource_or_project_rows() {
    let x = read(&with_resources(), Dictionary::Roles);
    assert_eq!(x.table("ROLES").unwrap().rows.len(), 1);
    for gone in ["PROJECT", "PROJWBS", "TASK", "RSRC", "RSRCRATE", "TASKRSRC"] {
        assert!(x.table(gone).is_err(), "{gone} must not be in a role-only file");
    }
}

#[test]
fn a_dictionary_export_refuses_what_the_project_export_refuses() {
    assert!(project_export::export_dictionary(&with_resources(), "2026-11-23", "cad", Dictionary::Resources).is_err());
    assert!(project_export::export_dictionary(&with_resources(), "bad", "CAD", Dictionary::Roles).is_err());
}
