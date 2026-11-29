use sam_domain::workspace::ProjectDocument;
use sam_exchange::project_export;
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
        if let Some(t) = line.strip_prefix("%T\t") { inside = t == name; continue; }
        if inside {
            if let Some(f) = line.strip_prefix("%F\t") { fields = f.split('\t').map(str::to_owned).collect(); }
            else if let Some(r) = line.strip_prefix("%R\t") { rows.push(r.split('\t').map(str::to_owned).collect()); }
        }
    }
    (fields, rows)
}
fn value(text: &str, name: &str, column: &str) -> String {
    let (fields, rows) = table(text, name);
    rows[0][fields.iter().position(|f| f == column).unwrap()].clone()
}
fn exported(d: &ProjectDocument) -> String {
    String::from_utf8(project_export::export(d, "2026-11-07", "CAD").unwrap().bytes).unwrap()
}

#[test]
fn a_project_without_a_record_exports_compat_new_project_defaults() {
    let text = exported(&document());
    assert_eq!(value(&text, "PROJECT", "priority_num"), "10");
    assert_eq!(value(&text, "PROJECT", "fy_start_month_num"), "1");
    assert_eq!(value(&text, "PROJECT", "def_task_type"), "TT_Task");
    assert_eq!(value(&text, "PROJECT", "def_duration_type"), "DT_FixedDUR2");
    assert_eq!(value(&text, "PROJECT", "def_complete_pct_type"), "CP_Drtn");
    assert_eq!(value(&text, "PROJECT", "clndr_id"), "1001");
    assert_eq!(value(&text, "PROJECT", "acct_id"), "");
    assert_eq!(value(&text, "PROJWBS", "status_code"), "WS_Planned");
}

#[test]
fn the_project_record_is_written_to_project_and_the_root_wbs_node() {
    use sam_domain::project_record::{ProjectDefaults, ProjectRecord, ProjectStatus};
    let mut d = document();
    d.project_record = Some(ProjectRecord {
        status: ProjectStatus::Active,
        leveling_priority: 3,
        fiscal_start_month: 7,
        defaults: ProjectDefaults {
            activity_type: "level_of_effort".into(),
            duration_type: "fixed_duration".into(),
            duration_hours: 16,
..ProjectDefaults::default()
        },
        forecast_start: None,
        add_actual_to_remaining: false,
        responsible_managers: Default::default(),
        imported_responsible_managers: Default::default(),
        default_rate_type: None,
        web_site_url: None,
        options: Default::default(),
    });
    let text = exported(&d);
    assert_eq!(value(&text, "PROJECT", "priority_num"), "3");
    assert_eq!(value(&text, "PROJECT", "fy_start_month_num"), "7");
    assert_eq!(value(&text, "PROJECT", "def_task_type"), "TT_LOE");
    assert_eq!(value(&text, "PROJECT", "def_duration_type"), "DT_FixedDrtn");
    assert_eq!(value(&text, "PROJWBS", "status_code"), "WS_Open");
    d.project_record.as_mut().unwrap().status = ProjectStatus::Inactive;
    let (fields, rows) = table(&exported(&d), "PROJWBS");
    let status = fields.iter().position(|f| f == "status_code").unwrap();
    let root = fields.iter().position(|f| f == "proj_node_flag").unwrap();
    for row in rows {
        assert_eq!(row[status], if row[root] == "Y" { "WS_Close" } else { "WS_Open" });
    }
}

#[test]
fn the_default_calendar_and_cost_account_are_written_as_their_exported_ids() {
    use sam_domain::project_record::ProjectRecord;
    let mut d = document();
    let extra = d.input.additional_calendars.iter().map(|c| c.id.clone()).min();
    let mut record = ProjectRecord::default();
    if let Some(id) = &extra { record.defaults.calendar_id = Some(id.clone()); }
    d.project_record = Some(record);
    let text = exported(&d);
    let expected = if extra.is_some() { "1002" } else { "1001" };
    assert_eq!(value(&text, "PROJECT", "clndr_id"), expected);
    // A default naming a calendar the project does not have is refused before any file is written.
    d.project_record.as_mut().unwrap().defaults.calendar_id = Some("NO-SUCH".into());
    assert!(project_export::export(&d, "2026-11-07", "CAD").is_err());
}

fn changed_options() -> sam_domain::project_options::ProjectOptions {
    use sam_domain::project_options::{NotebookTopic, ProjectOptions};
    ProjectOptions {
        notebook: vec![
            NotebookTopic { topic: "Scope".into(), html: "<p>Whole <strong>site</strong></p>".into() },
            NotebookTopic { topic: "Risks".into(), html: "<p>Weather</p>".into() },
        ],
        wbs_notebook: Default::default(),
        code_separator: "-".into(),
        use_project_baseline: false,
        drive_dates_by_default: false,
        multi_assign: false,
        resources_self_assign: false,
        primary_can_complete: false,
        allow_negative_actuals: true,
        percent_from_steps: true,
        link_budget_at_completion: false,
        recalc_actuals_on_percent: false,
        update_units_on_cost: true,
        reset_original_to_remaining: true,
        link_actual_this_period: false,
        default_price_per_unit: "12.5".into(),
        default_price_time_unit: "Day".into(),
        id_from_selected: false,
        summarize_to_level: 3,
    }
}

#[test]
fn project_settings_columns_are_written_only_when_they_differ_from_reference_defaults() {
    let (fields, _) = table(&exported(&document()), "PROJECT");
    for column in ["name_sep_char", "step_complete_flag", "def_cost_per_qty", "def_qty_type", "rsrc_multi_assign_flag"] {
        assert!(!fields.iter().any(|f| f == column), "{column} is written for a default project");
    }
    assert!(!exported(&document()).contains("%T\tWBSMEMO"));
}

/// notebook to MEMOTYPE (proj_flag Y) and WBSMEMO on the root WBS element; import reads each back; the imported document
/// exports the same bytes; and an edit of one setting on the imported file changes only that column.
#[test]
fn project_settings_round_trip_through_xer_and_an_edit_changes_only_its_column() {
    use sam_domain::{project_options::ProjectOptions, project_record::ProjectRecord};
    use sam_exchange::{project_import, TextEncoding};
    let mut d = document();
    let options = changed_options();
    d.project_record = Some(ProjectRecord { options: options.clone(), ..Default::default() });
    let bytes = project_export::export(&d, "2026-11-07", "CAD").unwrap().bytes;
    let text = String::from_utf8(bytes.clone()).unwrap();
    for (column, expected) in [
        ("name_sep_char", "-"), ("use_project_baseline_flag", "N"), ("def_rollup_dates_flag", "N"), ("rsrc_multi_assign_flag", "N"),
        ("rsrc_self_add_flag", "N"), ("allow_complete_flag", "N"), ("allow_neg_act_flag", "Y"), ("step_complete_flag", "Y"),
        ("rem_target_link_flag", "N"), ("act_pct_link_flag", "N"), ("cost_qty_recalc_flag", "Y"), ("reset_planned_flag", "Y"),
        ("act_this_per_link_flag", "N"), ("def_cost_per_qty", "12.5"), ("def_qty_type", "QT_Day"),
    ] {
        assert_eq!(value(&text, "PROJECT", column), expected, "PROJECT.{column}");
    }
    let (fields, types) = table(&text, "MEMOTYPE");
    let (name, flag) = (fields.iter().position(|f| f == "memo_type").unwrap(), fields.iter().position(|f| f == "proj_flag").unwrap());
    assert_eq!(types.iter().map(|r| (r[name].as_str(), r[flag].as_str())).collect::<Vec<_>>(), [("Scope", "Y"), ("Risks", "Y")]);
    let (fields, memos) = table(&text, "WBSMEMO");
    assert_eq!(memos.len(), 2);
    let root = table(&text, "PROJWBS");
    let (id, node) = (root.0.iter().position(|f| f == "wbs_id").unwrap(), root.0.iter().position(|f| f == "proj_node_flag").unwrap());
    let root_id = root.1.iter().find(|r| r[node] == "Y").unwrap()[id].clone();
    assert!(memos.iter().all(|r| r[fields.iter().position(|f| f == "wbs_id").unwrap()] == root_id));

    let context = project_import::ImportContext::from_settings(&d.settings);
    let imported = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context.clone()).unwrap();
    assert_eq!(sam_domain::project_record::effective(&imported.document).options, options);
    assert_eq!(sam_exchange::source_names::export(&imported.document).unwrap().bytes, bytes, "a file carrying the settings round-trips byte-equal");

    // An edit of one setting on the imported file rewrites only that PROJECT cell.
    let mut edited = imported.document.clone();
    edited.project_record.as_mut().unwrap().options.percent_from_steps = false;
    let output = sam_exchange::source_schedule::export(&edited, None).unwrap();
    let after = String::from_utf8(output.bytes).unwrap();
    assert_eq!(value(&after, "PROJECT", "step_complete_flag"), "N");
    assert_eq!(value(&after, "PROJECT", "rem_target_link_flag"), "N");
    assert_eq!(value(&after, "PROJECT", "def_cost_per_qty"), "12.5");
    assert_ne!(ProjectOptions::default(), options);
}

/// A file's own values ("0.0000" price, "." separator, QT_Hour) read back as the new-project record.
#[test]
fn reference_default_values_in_a_file_leave_the_record_absent() {
    use sam_exchange::{project_import, TextEncoding};
    let d = document();
    let mut text = String::new();
    let mut in_project = false;
    for line in exported(&d).split_inclusive('\n') {
        if line.starts_with("%T\t") { in_project = line.trim_end() == "%T\tPROJECT"; }
        let content = line.trim_end_matches(['\r', '\n']);
        text.push_str(content);
        if in_project && line.starts_with("%F\t") { text.push_str("\tdef_cost_per_qty\tdef_qty_type\tname_sep_char"); }
        if in_project && line.starts_with("%R\t") { text.push_str("\t0.0000\tQT_Hour\t."); }
        text.push_str(&line[content.len()..]);
    }
    let imported = project_import::preview(text.into_bytes(), TextEncoding::Windows1252, project_import::ImportContext::from_settings(&d.settings)).unwrap();
    assert!(imported.document.project_record.is_none());
}
