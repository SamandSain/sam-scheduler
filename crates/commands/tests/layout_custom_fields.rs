//! Custom Activities table fields (INTERFACE-007, INTERFACE-014, INTERFACE-015): activity code,
//! activity field and project code columns, filter rules on them (numbers, dates, text, "is
//! within" on a code hierarchy), group levels by activity field, project code and primary
//! resource, refusals for a field the project lacks, and the layout version rules.
use sam_commands::{ActivityReport, Session, new_document};
use sam_domain::{
    activity_codes::CodeValue,
    layout_fields::{CustomField, FieldCompare, FieldSource},
    layouts::{
        ActivityColumn as C, ActivityGrouping as G, ActivityLayout, FilterOperator as Op, FilterRule,
        GroupBy, GroupLevel, NamedFilter, LAYOUT_VERSION,
    },
    structure_codes::{Assignment, CodeType, Codes, Subject},
};
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
/// A..E on ROOT. Code ZONE: N (North) with child NE (North East); A=N, B=NE, C=NE.
/// Integer field BUDGET: A=100, B=2500, C=-5. Text field OWNER: A=Dana, B=Lee. Start date field
/// KICKOFF: A=2116-02-03 08:00, B=2116-03-01 08:00. Project code PHASE = P1 (Phase 1).
fn fixture() -> Session {
    let mut d = new_document("CF", "Custom fields", "2116-01-06 08:00").unwrap();
    d.input.calendar.working_weekdays = vec![1, 2, 3, 4, 5, 6, 7];
    let value = |id: &str, name: &str| CodeValue { id: id.into(), name: name.into(), description: String::new(), parent_id: None, color: None };
    let codes = Codes {
        types: vec![CodeType { subject: Subject::Project, id: "PHASE".into(), name: "Phase".into(), max_length: 8, values: vec![value("P1", "Phase 1")], secure: false, default_value_id: None }],
        assignments: vec![Assignment { subject: Subject::Project, subject_id: "CF".into(), code_id: "PHASE".into(), value_id: "P1".into() }],
        undo: None,
    };
    d.structure_codes = codes.records().unwrap();
    let mut s = Session::new(d).unwrap();
    for (id, h) in [("A", 8), ("B", 16), ("C", 4), ("D", 12), ("E", 24)] {
        apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":h}));
    }
    apply(&mut s, json!({"command":"save_activity_code_definition","id":"ZONE","name":"Zone","max_length":12,"replace":false}));
    apply(&mut s, json!({"command":"save_activity_code_value","code_id":"ZONE","value":{"id":"N","name":"North","description":""},"replace":false}));
    apply(&mut s, json!({"command":"save_activity_code_value","code_id":"ZONE","value":{"id":"NE","name":"North East","description":"","parent_id":"N"},"replace":false}));
    for (a, v) in [("A", "N"), ("B", "NE"), ("C", "NE")] {
        apply(&mut s, json!({"command":"assign_activity_code","activity_id":a,"code_id":"ZONE","value_id":v,"replace":false}));
    }
    apply(&mut s, json!({"command":"save_activity_integer_field","id":"BUDGET","name":"Budget","replace":false}));
    for (a, n) in [("A", "100"), ("B", "2500"), ("C", "-5")] {
        apply(&mut s, json!({"command":"set_activity_field_integer","activity_id":a,"field_id":"BUDGET","integer":n,"replace":false}));
    }
    apply(&mut s, json!({"command":"save_activity_text_field","id":"OWNER","name":"Owner","replace":false}));
    for (a, t) in [("A", "Dana"), ("B", "Lee")] {
        apply(&mut s, json!({"command":"set_activity_field_text","activity_id":a,"field_id":"OWNER","text":t,"replace":false}));
    }
    apply(&mut s, json!({"command":"save_activity_exact_field","id":"KICKOFF","name":"Kickoff","replace":false,"data_type":"start_date"}));
    for (a, t) in [("A", "2116-02-03 08:00"), ("B", "2116-03-01 08:00")] {
        apply(&mut s, json!({"command":"set_activity_field_exact","activity_id":a,"field_id":"KICKOFF","value":t,"replace":false}));
    }
    s.schedule().unwrap();
    s
}
fn zone() -> CustomField {
    CustomField::new(FieldSource::ActivityCode, "ZONE", FieldCompare::Text)
}
fn budget() -> CustomField {
    CustomField::new(FieldSource::ActivityUdf, "BUDGET", FieldCompare::Number)
}
fn owner() -> CustomField {
    CustomField::new(FieldSource::ActivityUdf, "OWNER", FieldCompare::Text)
}
fn kickoff() -> CustomField {
    CustomField::new(FieldSource::ActivityUdf, "KICKOFF", FieldCompare::Date)
}
fn phase() -> CustomField {
    CustomField::new(FieldSource::ProjectCode, "PHASE", FieldCompare::Text)
}
fn flat() -> ActivityLayout {
    ActivityLayout { columns: vec![C::Id, C::Status], grouping: G::None, ..Default::default() }
}
fn filtered(rule: FilterRule) -> ActivityLayout {
    let mut l = flat();
    l.filters.insert("F".into(), NamedFilter { rules: vec![rule], ..Default::default() });
    l.active_filter = Some("F".into());
    l
}
fn ids(r: &ActivityReport) -> Vec<String> {
    let mut v: Vec<String> = r.rows.iter().map(|x| x.activity_id.clone()).collect();
    v.sort();
    v
}
fn matching(s: &Session, rule: FilterRule) -> Vec<String> {
    ids(&s.activity_report_for_layout(Some(&filtered(rule))).unwrap())
}
fn on(field: CustomField, op: Op, value: &str) -> FilterRule {
    FilterRule::on_field(field, op, value)
}

#[test]
fn custom_columns_show_each_activitys_value_with_the_field_name_as_heading() {
    let s = fixture();
    let mut l = flat();
    l.custom_columns = vec![zone(), budget(), phase(), owner()];
    let r = s.activity_report_for_layout(Some(&l)).unwrap();
    assert_eq!(r.custom_column_labels, ["Zone (ZONE)", "Budget (BUDGET)", "Phase (PHASE)", "Owner (OWNER)"]);
    let cells = |id: &str| -> Vec<Option<String>> {
        r.rows.iter().find(|x| x.activity_id == id).unwrap().custom_cells.iter().map(|c| c.value.clone()).collect()
    };
    let some = |s: &str| Some(s.to_owned());
    assert_eq!(cells("A"), [some("N"), some("100"), some("P1"), some("Dana")]);
    assert_eq!(cells("C"), [some("NE"), some("-5"), some("P1"), None]);
    // No value stays blank, never zero or a placeholder; the project code is the project's.
    assert_eq!(cells("D"), [None, None, some("P1"), None]);
    // Catalog cells are unchanged and a layout with none has no custom cells in the report.
    assert_eq!(r.rows[0].cells.len(), 2);
    assert!(s.activity_report_for_layout(Some(&flat())).unwrap().rows[0].custom_cells.is_empty());
}

#[test]
fn filter_rules_read_codes_and_fields_by_their_type() {
    let s = fixture();
    // Exact signed numbers: greater than, between (both ends inclusive), blank.
    assert_eq!(matching(&s, on(budget(), Op::GreaterThan, "99")), ["A", "B"]);
    assert_eq!(matching(&s, on(budget(), Op::GreaterThan, "-6")), ["A", "B", "C"]);
    let mut between = on(budget(), Op::IsBetween, "-5");
    between.high_value = "100".into();
    assert_eq!(matching(&s, between), ["A", "C"]);
    assert_eq!(matching(&s, on(budget(), Op::IsBlank, "")), ["D", "E"]);
    // Text: contains and starts with, ignoring capitalisation; a blank never matches a value.
    assert_eq!(matching(&s, on(owner(), Op::Contains, "AN")), ["A"]);
    assert_eq!(matching(&s, on(owner(), Op::NotEquals, "dana")), ["B"]);
    // Dates compare at the minute.
    assert_eq!(matching(&s, on(kickoff(), Op::LessThan, "2116-02-03 08:01")), ["A"]);
    assert_eq!(matching(&s, on(kickoff(), Op::GreaterOrEqual, "2116-02-03")), ["A", "B"]);
    // A code: equals compares the value ID; "is within" takes the value and every value below it.
    assert_eq!(matching(&s, on(zone(), Op::Equals, "ne")), ["B", "C"]);
    assert_eq!(matching(&s, on(zone(), Op::IsWithin, "N")), ["A", "B", "C"]);
    assert_eq!(matching(&s, on(zone(), Op::IsWithin, "NE")), ["B", "C"]);
    assert_eq!(matching(&s, on(phase(), Op::Equals, "P1")).len(), 5);
}

#[test]
fn group_levels_order_numbers_as_numbers_and_name_project_code_and_primary_resource() {
    let s = fixture();
    let grouped = |level: GroupLevel| {
        let mut l = flat();
        l.group_by = vec![level];
        s.activity_report_for_layout(Some(&l)).unwrap()
    };
    let r = grouped(GroupLevel::new(GroupBy::Udf, Some("BUDGET".into())));
    let labels: Vec<_> = r.group_rows.iter().map(|g| (g.label.as_str(), g.count)).collect();
    assert_eq!(labels, [("-5", 1), ("100", 1), ("2500", 1), ("No value", 2)]);
    assert_eq!(r.group_rows[0].by, "Activity Field");
    let r = grouped(GroupLevel::new(GroupBy::ProjectCode, Some("PHASE".into())));
    assert_eq!(r.group_rows.len(), 1);
    assert_eq!((r.group_rows[0].label.as_str(), r.group_rows[0].count), ("Phase 1", 5));
    // No activity has a primary resource: one No value group.
    let r = grouped(GroupLevel::new(GroupBy::PrimaryResource, None));
    assert_eq!(r.group_rows.len(), 1);
    assert_eq!(r.group_rows[0].label, "No value");
    // Descending runs the numbers from the highest down; No value stays last.
    let mut level = GroupLevel::new(GroupBy::Udf, Some("BUDGET".into()));
    level.descending = true;
    let labels: Vec<_> = grouped(level).group_rows.iter().map(|g| g.label.clone()).collect();
    assert_eq!(labels, ["2500", "100", "-5", "No value"]);
}

#[test]
fn a_layout_naming_what_the_project_lacks_or_the_wrong_type_is_refused_in_plain_words() {
    let s = fixture();
    let refused = |l: ActivityLayout| s.activity_report_for_layout(Some(&l)).err().unwrap().to_string();
    let mut l = flat();
    l.custom_columns = vec![CustomField::new(FieldSource::ActivityUdf, "NOPE", FieldCompare::Text)];
    assert!(refused(l).contains("which this project does not have"));
    let mut l = flat();
    l.custom_columns = vec![CustomField::new(FieldSource::ProjectCode, "GONE", FieldCompare::Text)];
    assert!(refused(l).contains("project code type"));
    // BUDGET is a number here: a rule built as text is refused rather than compared as words.
    let text_budget = CustomField::new(FieldSource::ActivityUdf, "BUDGET", FieldCompare::Text);
    assert!(refused(filtered(on(text_budget, Op::Equals, "100"))).contains("compares as"));
    let mut l = flat();
    l.group_by = vec![GroupLevel::new(GroupBy::Udf, Some("NOPE".into()))];
    assert!(refused(l).contains("which this project does not have"));
    // Domain rules: a duplicate column, an operator the field does not offer, a bad number.
    let mut l = flat();
    l.custom_columns = vec![zone(), zone()];
    assert!(l.validate().unwrap_err().contains("shown twice"));
    assert!(on(owner(), Op::IsBetween, "a").validate().is_err());
    assert!(on(budget(), Op::Equals, "12x").validate().is_err());
    assert!(on(budget(), Op::Equals, "9223372036854775807").validate().is_ok());
    assert!(GroupLevel::new(GroupBy::Udf, None).by.takes_id());
    let mut l = flat();
    l.group_by = vec![GroupLevel::new(GroupBy::Udf, None)];
    assert!(l.validate().is_err());
    let mut l = flat();
    l.group_by = vec![GroupLevel::new(GroupBy::PrimaryResource, Some("X".into()))];
    assert!(l.validate().is_err());
}

#[test]
fn custom_settings_are_version_5_and_round_trip_and_an_older_version_cannot_carry_them() {
    let mut l = flat();
    l.custom_columns = vec![zone(), budget()];
    l.filters.insert("F".into(), NamedFilter { rules: vec![on(owner(), Op::Contains, "d")], ..Default::default() });
    let m = l.migrated();
    assert_eq!(m.version, LAYOUT_VERSION);
    let text = serde_json::to_string(&m).unwrap();
    assert!(text.contains("\"custom_columns\"") && text.contains("\"activity_udf\""));
    let back: ActivityLayout = serde_json::from_str(&text).unwrap();
    assert_eq!(back, m);
    // The same JSON that says version 2 is refused, writing nothing.
    let old = text.replace(&format!("\"version\":{LAYOUT_VERSION}"), "\"version\":2");
    assert!(serde_json::from_str::<ActivityLayout>(&old).unwrap_err().to_string().contains("\"version\": 5"));
    // A layout without any of it keeps the version it had, so older builds still open it.
    assert!(flat().migrated().version < LAYOUT_VERSION);
}

#[test]
fn csv_carries_the_custom_columns_and_writes_signed_numbers_like_compat() {
    let s = fixture();
    let path = std::env::temp_dir().join(format!("sam-custom-fields-{}.csv", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut l = flat();
    l.custom_columns = vec![owner(), budget()];
    // C's -5 is a signed number: written, as the standard outputs write negative values; a formula prefix is
    // still refused (layout_contract csv_refusal_identifies_unsafe_activity_and_column_without_creating_file).
    s.export_activity_layout_csv_for_view(&path, Some(&l), "").unwrap();
    let signed = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(signed.contains("\"-5"), "{signed}");
    l.filters.insert("F".into(), NamedFilter { rules: vec![on(budget(), Op::GreaterOrEqual, "0")], ..Default::default() });
    l.active_filter = Some("F".into());
    s.export_activity_layout_csv_for_view(&path, Some(&l), "").unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(text.starts_with("\"Activity ID\",\"Status\",\"Owner (OWNER)\",\"Budget (BUDGET)\"\r\n"), "{text}");
    assert!(text.contains("\"A\",\"not_started\",\"Dana\",\"100\"\r\n"), "{text}");
}
