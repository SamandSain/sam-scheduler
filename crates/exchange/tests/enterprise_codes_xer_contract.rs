use sam_domain::workspace::ProjectDocument;
use sam_domain::{enterprise_codes::Saved, structure_codes::{CodeType, Subject}};
use sam_exchange::{TextEncoding, XerDocument, enterprise_codes_xer, project_export};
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


// CODES-ENT-2 (STRUCTURE-005/006/007, part 2 of 3): the enterprise code dictionary in the XER code tables, and an XER's
use sam_domain::activity_codes::CodeValue;

fn value(id: &str, name: &str, description: &str, parent: Option<&str>) -> CodeValue {
    CodeValue { id: id.into(), name: name.into(), description: description.into(), parent_id: parent.map(str::to_string), color: None }
}
fn code(subject: Subject, id: &str, name: &str, max_length: u16, secure: bool, values: Vec<CodeValue>) -> CodeType {
    CodeType { subject, id: id.into(), name: name.into(), max_length, values, secure, default_value_id: None }
}
fn dictionary() -> Saved {
    Saved {
        revision: 3,
        types: vec![
            code(Subject::Project, "REGION", "Region", 12, false, vec![
                value("EAST", "East", "Eastern region", None),
                value("EAST-1", "East One", "", Some("EAST")),
                value("WEST", "West", "", None),
            ]),
            code(Subject::Resource, "TRADE", "Trade", 10, true, vec![value("ELEC", "Electrical", "Electricians", None)]),
            code(Subject::Role, "LEVEL", "Level", 8, false, vec![value("SR", "Senior", "", None), value("JR", "Junior", "", None)]),
        ],
    }
}
fn exported_with(d: &ProjectDocument, enterprise: &Saved) -> XerDocument {
    let x = project_export::export_with_enterprise_codes(d, "2026-11-19", "CAD", enterprise).unwrap();
    XerDocument::parse(x.bytes, TextEncoding::Windows1252).unwrap()
}
fn cell(x: &XerDocument, table: &str, row: usize, field: &str) -> String {
    let t = x.table(table).unwrap();
    t.rows[row][t.field(field).unwrap()].clone()
}
fn refused_with(d: &ProjectDocument, enterprise: &Saved, needle: &str) {
    let e = project_export::export_with_enterprise_codes(d, "2026-11-19", "CAD", enterprise).err().expect("refused");
    assert!(e.contains(needle), "{e}");
}
fn project_id(d: &ProjectDocument) -> String {
    d.input.project.id.clone()
}
fn own_type(row: &CodeType) -> serde_json::Value {
    let mut v = serde_json::to_value(row).unwrap();
    v["kind"] = "sam_structure_code_type_v1".into();
    v
}

#[test]
fn enterprise_dictionary_is_written_in_the_three_code_table_families() {
    let x = exported_with(&document(), &dictionary());
    assert_eq!(cell(&x, "PCATTYPE", 0, "proj_catg_type"), "Region");
    assert_eq!(cell(&x, "PCATTYPE", 0, "proj_catg_short_len"), "12");
    assert_eq!(cell(&x, "PCATTYPE", 0, "super_flag"), "N");
    let values = x.table("PCATVAL").unwrap();
    let names: Vec<_> = values.rows.iter().map(|r| r[values.field("proj_catg_short_name").unwrap()].clone()).collect();
    assert_eq!(names, ["East", "East One", "West"]);
    assert_eq!(cell(&x, "PCATVAL", 1, "parent_proj_catg_id"), cell(&x, "PCATVAL", 0, "proj_catg_id"));
    assert_eq!(cell(&x, "PCATVAL", 0, "proj_catg_name"), "Eastern region");
    assert_eq!(cell(&x, "PCATVAL", 2, "seq_num"), "1");
    assert_eq!(cell(&x, "RCATTYPE", 0, "rsrc_catg_type"), "Trade");
    assert_eq!(cell(&x, "RCATTYPE", 0, "super_flag"), "Y");
    assert_eq!(cell(&x, "RCATVAL", 0, "rsrc_catg_short_name"), "Electrical");
    assert_eq!(cell(&x, "ROLECATTYPE", 0, "role_catg_type"), "Level");
    assert_eq!(x.table("ROLECATVAL").unwrap().rows.len(), 2);
    // No assignments, so no assignment tables.
    for t in ["PROJPCAT", "RSRCRCAT", "ROLERCAT"] {
        assert!(x.table(t).is_err(), "{t}");
    }
}

#[test]
fn a_project_without_codes_and_an_empty_dictionary_writes_no_code_tables() {
    let plain = exported_with(&document(), &Saved::default());
    for t in ["PCATTYPE", "PCATVAL", "PROJPCAT", "RCATTYPE", "RCATVAL", "RSRCRCAT", "ROLECATTYPE", "ROLECATVAL", "ROLERCAT"] {
        assert!(plain.table(t).is_err(), "{t}");
    }
    let before = project_export::export(&document(), "2026-11-19", "CAD").unwrap().bytes;
    let after = project_export::export_with_enterprise_codes(&document(), "2026-11-19", "CAD", &Saved::default()).unwrap().bytes;
    assert_eq!(before, after);
}

#[test]
fn project_codes_and_their_assignment_are_written_with_the_enterprise_types() {
    let mut d = document();
    let enterprise = dictionary();
    let own = code(Subject::Project, "PHASE", "Phase", 6, false, vec![value("DES", "Design", "", None)]);
    d.structure_codes = vec![
        own_type(&enterprise.types[0]), // an exact copy of the enterprise type is not written twice
        own_type(&own),
        serde_json::json!({"kind":"sam_structure_code_assignment_v1","subject":"project","subject_id":project_id(&d),"code_id":"PHASE","value_id":"DES"}),
        serde_json::json!({"kind":"sam_structure_code_assignment_v1","subject":"project","subject_id":project_id(&d),"code_id":"REGION","value_id":"WEST"}),
    ];
    let x = exported_with(&d, &enterprise);
    // Enterprise types in the dictionary's order, then the project's own (CODES-3): REGION, then PHASE.
    assert_eq!(x.table("PCATTYPE").unwrap().rows.len(), 2);
    assert_eq!(cell(&x, "PCATTYPE", 0, "proj_catg_type"), "Region");
    assert_eq!(cell(&x, "PCATTYPE", 1, "proj_catg_type"), "Phase");
    assert_eq!(x.table("PCATVAL").unwrap().rows.len(), 4);
    let assigned = x.table("PROJPCAT").unwrap();
    assert_eq!(assigned.rows.len(), 2);
    assert_eq!(cell(&x, "PROJPCAT", 0, "proj_id"), cell(&x, "PROJECT", 0, "proj_id"));
    let design = (0..4).find(|i| cell(&x, "PCATVAL", *i, "proj_catg_short_name") == "Design").unwrap();
    let phase_row = (0..2).find(|i| cell(&x, "PROJPCAT", *i, "proj_catg_type_id") == cell(&x, "PCATTYPE", 1, "proj_catg_type_id")).unwrap();
    assert_eq!(cell(&x, "PROJPCAT", phase_row, "proj_catg_id"), cell(&x, "PCATVAL", design, "proj_catg_id"));
}

#[test]
fn resource_and_role_code_assignments_name_the_exported_resource_and_role() {
    let mut d = document();
    d.resource_directory = vec![serde_json::from_value(serde_json::json!({"id":"EL1","name":"Electrician","resource_type":"labor"})).unwrap()];
    d.resource_details = vec![serde_json::json!({"kind":"sam_resource_role_v1","id":"FORE","name":"Foreman"})];
    let enterprise = dictionary();
    d.structure_codes = vec![
        serde_json::json!({"kind":"sam_structure_code_assignment_v1","subject":"resource","subject_id":"EL1","code_id":"TRADE","value_id":"ELEC"}),
        serde_json::json!({"kind":"sam_structure_code_assignment_v1","subject":"role","subject_id":"FORE","code_id":"LEVEL","value_id":"SR"}),
    ];
    let x = exported_with(&d, &enterprise);
    assert_eq!(cell(&x, "RSRCRCAT", 0, "rsrc_id"), cell(&x, "RSRC", 0, "rsrc_id"));
    assert_eq!(cell(&x, "RSRCRCAT", 0, "rsrc_catg_id"), cell(&x, "RCATVAL", 0, "rsrc_catg_id"));
    assert_eq!(cell(&x, "ROLERCAT", 0, "role_id"), cell(&x, "ROLES", 0, "role_id"));
    let senior = (0..2).find(|i| cell(&x, "ROLECATVAL", *i, "role_catg_short_name") == "Senior").unwrap();
    assert_eq!(cell(&x, "ROLERCAT", 0, "role_catg_id"), cell(&x, "ROLECATVAL", senior, "role_catg_id"));
}

#[test]
fn export_refuses_what_one_xer_dictionary_cannot_hold() {
    let enterprise = dictionary();
    // A project copy that drifted from the enterprise type of the same ID.
    let mut drifted = document();
    let mut copy = enterprise.types[0].clone();
    copy.name = "Regions".into();
    drifted.structure_codes = vec![own_type(&copy)];
    refused_with(&drifted, &enterprise, "differs from the enterprise dictionary");
    // A project type with another ID but an enterprise type's name.
    let mut same_name = document();
    same_name.structure_codes = vec![own_type(&code(Subject::Project, "AREA", "region", 5, false, vec![]))];
    refused_with(&same_name, &enterprise, "Duplicate");
    // A name over the standard length for a resource code type (40).
    let mut long = dictionary();
    long.types[1].name = "T".repeat(41);
    refused_with(&document(), &long, "Resource Code Type name");
    // A resource code value longer than the standard 32 characters.
    let mut wide = dictionary();
    wide.types[1].max_length = 33;
    refused_with(&document(), &wide, "32 characters");
    // A colored value is refused, not dropped.
    let mut colored = document();
    let mut with_color = code(Subject::Project, "PHASE", "Phase", 6, false, vec![value("DES", "Design", "", None)]);
    with_color.values[0].color = Some("#FF0000".into());
    colored.structure_codes = vec![own_type(&with_color)];
    refused_with(&colored, &Saved::default(), "color");
    // A code record SAM does not recognize.
    let mut opaque = document();
    opaque.structure_codes = vec![serde_json::json!({"kind":"future_code_v9"})];
    assert!(project_export::export(&opaque, "2026-11-19", "CAD").is_err());
}

#[test]
fn code_tables_read_back_as_the_same_dictionary() {
    let enterprise = dictionary();
    let xer = exported_with(&document(), &enterprise);
    let read = enterprise_codes_xer::read(&xer).unwrap();
    assert!(read.warnings.is_empty() || read.warnings.iter().all(|w| w.contains("kept as ID")), "{:?}", read.warnings);
    // IDs are rebuilt from the names (the XER holds no SAM IDs): REGION becomes Region, EAST-1 becomes East_One.
    assert_eq!(read.types.len(), enterprise.types.len());
    let region = read.types.iter().find(|t| t.subject == Subject::Project).unwrap();
    assert_eq!(region.name, "Region");
    assert_eq!(region.max_length, 12);
    let names: Vec<_> = region.values.iter().map(|v| (v.name.as_str(), v.parent_id.is_some())).collect();
    assert_eq!(names, [("East", false), ("East One", true), ("West", false)]);
    assert!(read.types.iter().find(|t| t.subject == Subject::Resource).unwrap().secure);
}

fn xer_text(tables: &str) -> XerDocument {
    let text = format!("ERMHDR\t22.12\t2026-11-19\tProject\tadmin\tadmin\tdb\tProject Management\tCAD\r\n{tables}%E\r\n");
    XerDocument::parse(text.into_bytes(), TextEncoding::Windows1252).unwrap()
}

const TYPE_HEAD: &str = "%T\tPCATTYPE\r\n%F\tproj_catg_type_id\tseq_num\tproj_catg_short_len\tproj_catg_type\tsuper_flag\r\n";
const VALUE_HEAD: &str = "%T\tPCATVAL\r\n%F\tproj_catg_id\tproj_catg_type_id\tseq_num\tproj_catg_short_name\tparent_proj_catg_id\tproj_catg_name\r\n";

#[test]
fn an_xer_with_compat_names_becomes_a_reviewed_change_that_keeps_other_types() {
    let xer = xer_text(&format!(
        "{TYPE_HEAD}%R\t11\t1\t8\tCost Class\tN\r\n%R\t12\t0\t6\tRegion\tY\r\n{VALUE_HEAD}%R\t101\t11\t0\tA 1\t\tFirst\r\n%R\t102\t11\t1\tA 2\t101\t\r\n%R\t103\t12\t0\tNorth\t\t\r\n"
));
    let saved = dictionary();
    let (change, imported) = enterprise_codes_xer::change_from_xer(&xer, &saved).unwrap();
    assert_eq!(change.expected_revision, 3);
    assert_eq!(imported.types.len(), 2);
    // The file's types come in seq_num order; names that are not IDs are mapped and reported.
    assert_eq!(imported.types[0].name, "Region");
    assert!(imported.types[0].secure);
    assert_eq!(imported.types[1].id, "Cost_Class");
    assert!(imported.warnings.iter().any(|w| w.contains("Cost_Class")));
    let cost = &imported.types[1];
    assert_eq!(cost.values[0].id, "A_1");
    assert_eq!(cost.values[1].parent_id.as_deref(), Some("A_1"));
    // The file's Region replaces the saved type of that name and keeps its ID REGION; Cost Class is added.
    assert_eq!(change.types.len(), saved.types.len() + 1);
    let region = change.types.iter().find(|t| t.id == "REGION").unwrap();
    assert!(region.secure);
    assert_eq!(region.values.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["North"]);
    // The reviewed Preview accepts it.
    assert!(!saved.plan(&change).unwrap().lines.is_empty());
}

#[test]
fn xer_code_tables_that_cannot_be_read_are_refused() {
    let no_types = xer_text("%T\tCURRTYPE\r\n%F\tcurr_id\r\n%R\t1\r\n");
    assert!(enterprise_codes_xer::change_from_xer(&no_types, &dictionary()).is_err());
    let bad_parent = xer_text(&format!("{TYPE_HEAD}%R\t11\t0\t8\tCost\tN\r\n{VALUE_HEAD}%R\t101\t11\t0\tA\t999\t\r\n"));
    assert!(enterprise_codes_xer::read(&bad_parent).unwrap_err().contains("parent"));
    let unknown_type = xer_text(&format!("{TYPE_HEAD}%R\t11\t0\t8\tCost\tN\r\n{VALUE_HEAD}%R\t101\t77\t0\tA\t\t\r\n"));
    assert!(enterprise_codes_xer::read(&unknown_type).is_err());
    let too_long = xer_text(&format!("{TYPE_HEAD}%R\t11\t0\t2\tCost\tN\r\n{VALUE_HEAD}%R\t101\t11\t0\tLong value\t\t\r\n"));
    assert!(enterprise_codes_xer::read(&too_long).unwrap_err().contains("maximum length"));
}
