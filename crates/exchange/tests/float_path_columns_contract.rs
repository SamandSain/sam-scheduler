use sam_domain::workspace::ProjectDocument;
use sam_domain::schedule::{FloatPathSettings, FLOAT_PATH_FREE_FLOAT};
use sam_exchange::{project_export, TextEncoding};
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


fn table(text: &str, name: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let mut fields = vec![];
    let mut rows = vec![];
    let mut inside = false;
    for line in text.lines() {
        if let Some(t) = line.strip_prefix("%T	") { inside = t == name; continue; }
        if inside {
            if let Some(f) = line.strip_prefix("%F	") { fields = f.split('\t').map(str::to_owned).collect(); }
            else if let Some(r) = line.strip_prefix("%R	") { rows.push(r.split('\t').map(str::to_owned).collect()); }
        }
    }
    (fields, rows)
}
fn cells(text: &str, name: &str, column: &str) -> Vec<String> {
    let (fields, rows) = table(text, name);
    let at = fields.iter().position(|f| f == column).unwrap_or_else(|| panic!("{name}.{column} missing"));
    rows.iter().map(|r| r[at].clone()).collect()
}
fn with_paths(endpoint: Option<&str>, limit: bool, free: bool) -> ProjectDocument {
    let mut d = document();
    d.settings.multiple_float_paths = true;
    d.settings.float_paths = Some(FloatPathSettings {
        method: if free { FLOAT_PATH_FREE_FLOAT } else { "total_float" }.into(),
        limit_paths: limit,
        max_paths: 2,
        endpoint: endpoint.map(str::to_owned),
    });
    d
}
fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}

#[test]
fn the_saved_settings_are_written_to_schedoptions() {
    let out = text(project_export::export(&with_paths(Some("A1010"), true, true), "2026-11-19", "CAD").unwrap().bytes);
    let one = |c: &str| cells(&out, "SCHEDOPTIONS", c)[0].clone();
    assert_eq!(one("enable_multiple_longest_path_calc"), "Y");
    assert_eq!(one("limit_multiple_longest_path_calc"), "Y");
    assert_eq!(one("max_multiple_longest_path"), "2");
    assert_eq!(one("use_total_float_multiple_longest_paths"), "N");
    // A1010 is the second activity by ID: task IDs start at 10001.
    assert_eq!(one("key_activity_for_multiple_longest_paths"), "10002");
    let automatic = text(project_export::export(&with_paths(None, false, false), "2026-11-19", "CAD").unwrap().bytes);
    assert_eq!(cells(&automatic, "SCHEDOPTIONS", "key_activity_for_multiple_longest_paths")[0], "");
    assert_eq!(cells(&automatic, "SCHEDOPTIONS", "limit_multiple_longest_path_calc")[0], "N");
    assert_eq!(cells(&automatic, "SCHEDOPTIONS", "use_total_float_multiple_longest_paths")[0], "Y");
}

#[test]
fn a_project_with_no_saved_settings_writes_the_columns_as_before() {
    let out = text(project_export::export(&document(), "2026-11-19", "CAD").unwrap().bytes);
    let (fields, _) = table(&out, "SCHEDOPTIONS");
    assert_eq!(cells(&out, "SCHEDOPTIONS", "enable_multiple_longest_path_calc")[0], "N");
    assert!(!fields.iter().any(|f| f == "max_multiple_longest_path"));
}

#[test]
fn the_option_on_needs_complete_settings() {
    let mut d = document();
    d.settings.multiple_float_paths = true;
    assert!(project_export::export(&d, "2026-11-19", "CAD").err().unwrap().contains("never chosen"));
    let missing = with_paths(Some("NOPE"), true, true);
    assert!(project_export::export(&missing, "2026-11-19", "CAD").err().unwrap().contains("not in the project"));
    let mut off = with_paths(Some("NOPE"), true, true);
    off.settings.multiple_float_paths = false;
    let out = text(project_export::export(&off, "2026-11-19", "CAD").unwrap().bytes);
    assert_eq!(cells(&out, "SCHEDOPTIONS", "key_activity_for_multiple_longest_paths")[0], "");
}

#[test]
fn the_saved_paths_are_written_as_task_and_relationship_columns() {
    let d = with_paths(None, true, true);
    let paths = BTreeMap::from([("A1000".to_string(), (1, 1)), ("A1010".to_string(), (1, 2))]);
    let out = project_export::export_with_float_paths(&d, "2026-11-19", "CAD", &paths).unwrap();
    let body = text(out.bytes);
    assert_eq!(cells(&body, "TASK", "task_code"), ["A1000", "A1010"]);
    assert_eq!(cells(&body, "TASK", "float_path"), ["1", "1"]);
    assert_eq!(cells(&body, "TASK", "float_path_order"), ["1", "2"]);
    assert_eq!(cells(&body, "TASKPRED", "float_path"), ["1"]);
    // An activity on no path is blank, and a link between different paths is blank.
    let split = BTreeMap::from([("A1000".to_string(), (1, 1)), ("A1010".to_string(), (2, 1))]);
    let body = text(project_export::export_with_float_paths(&d, "2026-11-19", "CAD", &split).unwrap().bytes);
    assert_eq!(cells(&body, "TASKPRED", "float_path"), [""]);
    let one = BTreeMap::from([("A1000".to_string(), (1, 1))]);
    let body = text(project_export::export_with_float_paths(&d, "2026-11-19", "CAD", &one).unwrap().bytes);
    assert_eq!(cells(&body, "TASK", "float_path"), ["1", ""]);
    assert_eq!(cells(&body, "TASK", "float_path_order"), ["1", ""]);
    // No paths: the same bytes as the plain export.
    let plain = project_export::export(&d, "2026-11-19", "CAD").unwrap().bytes;
    let none = project_export::export_with_float_paths(&d, "2026-11-19", "CAD", &BTreeMap::new()).unwrap().bytes;
    assert_eq!(plain, none);
}

#[test]
fn bad_path_cells_refuse() {
    let d = with_paths(None, true, true);
    let unknown = BTreeMap::from([("Z9".to_string(), (1, 1))]);
    assert!(project_export::export_with_float_paths(&d, "2026-11-19", "CAD", &unknown).is_err());
    let zero = BTreeMap::from([("A1000".to_string(), (0, 1))]);
    assert!(project_export::export_with_float_paths(&d, "2026-11-19", "CAD", &zero).is_err());
}

/// The settings survive an export and an import; the ending activity does not, as in the standard behaviour. renumbers activities when
/// it imports an XER and keeps the ending activity's number as written, which then names none of them, so it numbers
/// (a): The 25.12 release in 5 of 5 development cases that name one, a reference case and -02, a reference case
/// that was SAM's rule, changed deliberately to the standard. The retained source still carries the key, byte for byte.
#[test]
fn the_settings_and_the_ending_activity_survive_an_export_and_an_import() {
    let d = with_paths(Some("A1010"), true, true);
    let paths = BTreeMap::from([("A1000".to_string(), (1, 1)), ("A1010".to_string(), (1, 2))]);
    let bytes = project_export::export_with_float_paths(&d, "2026-11-19", "CAD", &paths).unwrap().bytes;
    let imported = sam_exchange::project_import::preview(
        bytes.clone(), TextEncoding::Windows1252, sam_exchange::project_import::ImportContext::from_settings(&d.settings),
).unwrap();
    assert!(imported.document.settings.multiple_float_paths);
    let mut automatic = d.settings.float_paths.clone().unwrap();
    automatic.endpoint = None;
    assert_eq!(imported.document.settings.float_paths, Some(automatic));
    assert!(cells(&text(bytes.clone()), "SCHEDOPTIONS", "key_activity_for_multiple_longest_paths")[0].len() > 0);
    // The calculated path columns stay in the retained source, byte for byte.
    assert_eq!(sam_exchange::source_names::export(&imported.document).unwrap().bytes, bytes);
    // A file with the option off and no saved choice imports with none.
    let plain = project_export::export(&document(), "2026-11-19", "CAD").unwrap().bytes;
    let off = sam_exchange::project_import::preview(
        plain, TextEncoding::Windows1252, sam_exchange::project_import::ImportContext::from_settings(&document().settings),
).unwrap();
    assert_eq!(off.document.settings.float_paths, None);
}

#[test]
fn edited_retained_export_adds_path_columns_and_keeps_the_original_source() {
    let d = document();
    let bytes = project_export::export(&d, "2026-11-19", "CAD").unwrap().bytes;
    let context = sam_exchange::project_import::ImportContext::from_settings(&d.settings);
    let mut doc = sam_exchange::project_import::preview(bytes.clone(), TextEncoding::Windows1252, context).unwrap().document;
    doc.settings.multiple_float_paths = true;
    doc.settings.float_paths = Some(FloatPathSettings {
        method: FLOAT_PATH_FREE_FLOAT.into(), limit_paths: true, max_paths: 2, endpoint: Some("A1010".into()),
    });
    let activities = sam_engine::compat::calculate(&doc.input, &doc.settings).unwrap();
    let calculated = sam_domain::workspace::CalculatedSchedule {
        input_sha256: String::new(), settings_sha256: String::new(), engine_source_sha256: sam_engine::source_hash(),
        profile: sam_engine::profile(&doc.settings).into(), activities, transition_v1: None,
        open_project_finishes_v1: None, linked_schedule_v1: None, closed_links_v1: None, compat_conversion_v1: None, project_finish_v1: None, leveled_v1: false,
    };
    let updated = sam_exchange::source_schedule::export(&doc, Some(&calculated)).unwrap().bytes;
    let body = text(updated.clone());
    assert_eq!(cells(&body, "TASK", "float_path"), ["1", "1"]);
    assert_eq!(cells(&body, "TASK", "float_path_order"), ["1", "2"]);
    assert_eq!(cells(&body, "TASKPRED", "float_path"), ["1"]);
    let reread = sam_exchange::project_import::preview(updated, TextEncoding::Windows1252,
        sam_exchange::project_import::ImportContext::from_settings(&doc.settings)).unwrap().document;
    // expected A1010 back; that was SAM's rule, changed deliberately to the standard.
    let mut automatic = doc.settings.float_paths.clone().unwrap();
    automatic.endpoint = None;
    assert_eq!(reread.settings.float_paths, Some(automatic));
    assert_eq!(doc.source_xer.as_ref().unwrap().bytes, bytes);
}
