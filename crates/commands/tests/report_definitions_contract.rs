//! Saved report definitions (INTERFACE-020, part 1): save, replace, delete, run into a sheet with
//! the report's own fields, filter, grouping and sorting, CSV, persistence through the project state.
use sam_commands::{new_document, Session, SheetRow};
use sam_domain::layouts::{
    ActivityColumn as C, ActivityGrouping as G, ActivityLayout, FilterCombine, FilterOperator as Op, FilterRule,
    GroupBy, GroupLevel, NamedFilter,
};
use sam_domain::reports::ReportDefinition;
use serde_json::{json, Value};

fn apply(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
/// A (completed, W1, 8h), B (in progress, W1, 16h), C (W2, 4h), D (W2, 12h).
fn fixture() -> Session {
    let mut d = new_document("RP1", "Reports", "2116-01-06 08:00").unwrap();
    d.input.calendar.working_weekdays = vec![1, 2, 3, 4, 5, 6, 7];
    let mut s = Session::new(d).unwrap();
    for (id, name) in [("W1", "Civil"), ("W2", "Electrical")] {
        apply(&mut s, json!({"command":"add_wbs","id":id,"name":name,"parent":"ROOT"}));
    }
    for (id, name, wbs, h) in [("A", "Alpha slab", "W1", 8), ("B", "Bravo wall", "W1", 16), ("C", "Charlie cable", "W2", 4), ("D", "Delta panel", "W2", 12)] {
        apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":name,"wbs":wbs,"duration_hours":h}));
    }
    apply(&mut s, json!({"command":"activity_progress","id":"A","status":"completed","actual_start":"2116-01-05 08:00","actual_finish":"2116-01-05 16:00","remaining_duration_hours":0}));
    s.schedule().unwrap();
    s
}
fn layout(columns: &[C]) -> ActivityLayout {
    ActivityLayout { columns: columns.to_vec(), grouping: G::None, ..Default::default() }
}
fn ids(rows: &[SheetRow]) -> Vec<String> {
    rows.iter()
.filter_map(|r| match r {
            SheetRow::Activity { id, .. } => Some(id.clone()),
            _ => None,
        })
.collect()
}

#[test]
fn a_saved_report_runs_with_its_own_fields_not_the_active_layout() {
    let mut s = fixture();
    let mut active = layout(&[C::Id, C::Name]);
    active.filter = "Alpha".into();
    s.save_activity_layout("Narrow", active, false).unwrap();
    let def = ReportDefinition::new("Durations", layout(&[C::Id, C::OriginalDurationHours]));
    s.save_report_definition("Durations", def, false).unwrap();
    let sheet = s.run_report("Durations").unwrap();
    assert_eq!(sheet.headings, vec!["Activity ID".to_string(), C::OriginalDurationHours.label().to_string()]);
    assert_eq!(ids(&sheet.rows), vec!["A", "B", "C", "D"]);
    assert_eq!(sheet.title, "Durations");
    assert!(sheet.data_date.is_some());
    assert_eq!(sheet.activity_count, 4);
}

#[test]
fn filter_and_sort_of_the_report_layout_apply() {
    let mut s = fixture();
    let mut l = layout(&[C::Id, C::Wbs]);
    l.filters.insert(
        "W2 only".into(),
        NamedFilter { combine: FilterCombine::And, rules: vec![FilterRule::new(C::Wbs, Op::Equals, "W2")], ..Default::default() },
);
    l.active_filter = Some("W2 only".into());
    l.sort = Some(sam_domain::layouts::ActivitySort { field: C::Id, descending: true, custom: None });
    s.save_report_definition("W2", ReportDefinition::new("W2 work", l), false).unwrap();
    let sheet = s.run_report("W2").unwrap();
    assert_eq!(ids(&sheet.rows), vec!["D", "C"]);
    assert_eq!((sheet.activity_count, sheet.total_activity_count), (2, 4));
}

#[test]
fn grouped_reports_put_a_heading_before_each_group() {
    let mut s = fixture();
    let mut l = layout(&[C::Id, C::OriginalDurationHours]);
    l.group_by = vec![GroupLevel::new(GroupBy::Wbs, None)];
    s.save_report_definition("By WBS", ReportDefinition::new("By WBS", l), false).unwrap();
    let sheet = s.run_report("By WBS").unwrap();
    let groups = sheet.rows.iter().filter(|r| matches!(r, SheetRow::Group { .. })).count();
    assert!(groups >= 2, "one heading per WBS group");
    assert!(matches!(sheet.rows[0], SheetRow::Group { level: 0, .. }));
    assert_eq!(ids(&sheet.rows).len(), 4);
}

#[test]
fn create_replace_and_delete_are_explicit() {
    let mut s = fixture();
    let def = ReportDefinition::new("One", layout(&[C::Id]));
    assert!(s.save_report_definition("One", def.clone(), true).unwrap_err().contains("no saved report named"));
    s.save_report_definition("One", def.clone(), false).unwrap();
    assert!(s.save_report_definition("One", def.clone(), false).unwrap_err().contains("already exists"));
    let mut changed = def.clone();
    changed.title = "One again".into();
    s.save_report_definition("One", changed, true).unwrap();
    assert_eq!(s.report_definitions()["One"].title, "One again");
    s.delete_report_definition("One").unwrap();
    assert!(s.delete_report_definition("One").is_err());
    assert!(s.run_report("One").is_err());
}

#[test]
fn a_report_that_is_invalid_or_names_a_missing_code_is_refused() {
    let mut s = fixture();
    let mut bad = ReportDefinition::new("Bad", layout(&[C::Id]));
    bad.footer = "{unknown}".into();
    assert!(s.save_report_definition("Bad", bad, false).is_err());
    let mut l = layout(&[C::Id]);
    l.group_by = vec![GroupLevel::new(GroupBy::Code, Some("NO-SUCH-CODE".into()))];
    assert!(s.save_report_definition("Code", ReportDefinition::new("Code", l), false).is_err());
    let mut named = layout(&[C::Id]);
    named.version = 2;
    assert!(s.save_report_definition(" padded", ReportDefinition::new("x", named), false).is_err());
    assert!(s.report_definitions().is_empty());
}

#[test]
fn saving_a_report_changes_the_working_copy_and_survives_the_state_round_trip() {
    let mut s = fixture();
    s.save_report_definition("Keep", ReportDefinition::new("Keep", layout(&[C::Id, C::Name])), false).unwrap();
    assert!(s.dirty());
    let text = serde_json::to_string(s.state()).unwrap();
    let back: sam_domain::workspace::ProjectState = serde_json::from_str(&text).unwrap();
    assert_eq!(back.activity_layouts.reports.len(), 1);
    assert_eq!(back.activity_layouts.reports["Keep"].layout.columns, vec![C::Id, C::Name]);
}

#[test]
fn csv_has_headings_group_rows_and_refuses_formula_prefixes() {
    let mut s = fixture();
    let mut l = layout(&[C::Id, C::Name]);
    l.group_by = vec![GroupLevel::new(GroupBy::Wbs, None)];
    s.save_report_definition("Csv", ReportDefinition::new("Csv", l), false).unwrap();
    let csv = s.run_report("Csv").unwrap().csv().unwrap();
    assert!(csv.starts_with("\"Activity ID\",\"Activity Name\"\r\n"));
    assert!(csv.contains("\"Alpha slab\""));
    apply(&mut s, json!({"command":"upsert_activity","previous_id":"A","id":"A","name":"=SUM(1)","wbs":"W1","duration_hours":8}));
    s.schedule().unwrap();
    let refused = s.run_report("Csv").unwrap().csv().unwrap_err();
    assert!(refused.contains("spreadsheet"));
}
