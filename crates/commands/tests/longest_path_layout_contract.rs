//! last Schedule's longest path, saved with the layout and carried in layout files. Written with the work; run once
//! at the end of the whole build.
use sam_commands::{Command, ReportCellBasis as B, Session, new_document};
use sam_domain::layouts::{
    ActivityColumn as C, ActivityGrouping, ActivityLayout, DEFAULT_FILTERS, EXTERNAL_RELATIONSHIPS_FILTER_KEY,
    FILTER_VERSION, LONGEST_PATH_FILTER_KEY, LONGEST_PATH_FILTER_NAME, default_filter,
};

/// A -> B (16h) -> END and A -> C (8h) -> END, plus ISOLATED: the longest path is A, B, END.
fn project(method: &str) -> Session {
    let mut s = Session::new(new_document("LPL", "Longest path layout", "2036-03-03 08:00").unwrap()).unwrap();
    for (id, h) in [("A", 8), ("B", 16), ("C", 8), ("END", 8), ("ISOLATED", 8)] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: id.into(), wbs: "ROOT".into(), duration_hours: h }).unwrap();
    }
    for (p, q) in [("A", "B"), ("A", "C"), ("B", "END"), ("C", "END")] {
        s.execute(Command::Link { predecessor: p.into(), successor: q.into() }).unwrap();
    }
    let mut d = s.document().clone();
    d.settings.calculation_rules = Some("source_22_12".into());
    d.settings.critical_method = method.into();
    Session::new(d).unwrap()
}

fn layout() -> ActivityLayout {
    ActivityLayout { columns: vec![C::Id, C::LongestPath], grouping: ActivityGrouping::None, ..Default::default() }
}

fn cell(r: &sam_commands::ActivityReport, id: &str) -> (Option<String>, B) {
    let i = r.layout.columns.iter().position(|c| *c == C::LongestPath).unwrap();
    let row = r.rows.iter().find(|row| row.activity_id == id).unwrap();
    (row.cells[i].value.clone(), row.cells[i].basis.clone())
}

#[test]
fn the_longest_path_column_reads_yes_or_no_from_the_last_schedule() {
    let mut s = project("longest_path");
    let before = s.activity_report_for_layout(Some(&layout())).unwrap();
    assert_eq!(cell(&before, "A"), (None, B::NotCalculated), "no Schedule yet");
    s.schedule().unwrap();
    let r = s.activity_report_for_layout(Some(&layout())).unwrap();
    for id in ["A", "B", "END"] {
        assert_eq!(cell(&r, id).0.as_deref(), Some("Yes"), "{id}");
    }
    for id in ["C", "ISOLATED"] {
        assert_eq!(cell(&r, id).0.as_deref(), Some("No"), "{id}");
    }
    assert_eq!(C::LongestPath.label(), "Longest Path");
    assert!(C::ALL.contains(&C::LongestPath));
}

#[test]
fn the_default_longest_path_filter_keeps_the_path_and_is_saved_with_the_layout() {
    let mut s = project("longest_path");
    s.schedule().unwrap();
    let mut filtered = layout();
    filtered.active_filter = Some(LONGEST_PATH_FILTER_KEY.into());
    // tfR2: a layout that names an active filter is version 3 (the file form refuses it as version 2).
    filtered.version = FILTER_VERSION;
    assert!(filtered.validate().is_ok(), "a Default filter needs no saved filter of its own");
    assert_eq!(filtered.applied_filter_name(), Some(LONGEST_PATH_FILTER_NAME));
    assert!(filtered.uses_longest_path());
    let r = s.activity_report_for_layout(Some(&filtered)).unwrap();
    let ids: Vec<&str> = r.rows.iter().map(|row| row.activity_id.as_str()).collect();
    assert_eq!(ids, ["A", "B", "END"]);
    // Saved with the layout and read back the same.
    let text = serde_json::to_string(&filtered).unwrap();
    let back: ActivityLayout = serde_json::from_str(&text).unwrap();
    assert_eq!(back, filtered);
    let change = sam_commands::LayoutChange::Save { name: "Path".into(), layout: Box::new(filtered.clone()), replace: false };
    s.apply_layout_change(&change, None).unwrap();
    assert_eq!(s.state().activity_layouts.saved["Path"].active_filter.as_deref(), Some(LONGEST_PATH_FILTER_KEY));
}

#[test]
fn the_default_filters_list_keeps_reference_names_behind_reserved_keys() {
    let names: Vec<&str> = DEFAULT_FILTERS.iter().map(|(_, name, _)| *name).collect();
    assert!(names.contains(&"Longest Path") && names.contains(&"Has External Relationships"), "{names:?}");
    for (key, name, _) in DEFAULT_FILTERS {
        assert!(key.starts_with('\u{1f}'), "{name}: a key no saved filter name can hold");
        assert_eq!(default_filter(key).map(|(shown, _)| shown), Some(name));
    }
    assert!(default_filter("Longest Path").is_none(), "a saved filter named like a Default one stays the layout's own");
    assert!(default_filter(EXTERNAL_RELATIONSHIPS_FILTER_KEY).is_some());
}

#[test]
fn a_schedule_without_the_longest_path_leaves_the_column_blank() {
    let mut s = project("total_float");
    s.schedule().unwrap();
    let calculated = s.state().calculation.as_ref().unwrap().activities.iter()
.any(|a| matches!(a.values.get("sam_longest_path_v1").or_else(|| a.values.get(sam_engine::compat::DRIVING_PATH_FLAG_KEY)).map(String::as_str), Some("Y" | "N"))); // r19: every Schedule saves the flag (r17)
    let r = s.activity_report_for_layout(Some(&layout())).unwrap();
    if calculated {
        assert!(cell(&r, "A").0.is_some(), "a calculated longest path is shown whatever the critical method");
    } else {
        assert_eq!(cell(&r, "A"), (None, B::NotCalculated), "the desktop then says the last Schedule did not calculate it");
    }
}

#[test]
fn compat_layout_files_carry_the_longest_path_column_both_ways() {
    assert_eq!(sam_domain::compat_layout::field_of(C::LongestPath), Some("driving_path_flag"));
    assert_eq!(sam_domain::compat_layout::column_of("driving_path_flag"), Some(C::LongestPath));
    let text = sam_domain::compat_layout::write("Longest", &layout());
    assert!(text.contains("driving_path_flag"), "{text}");
    let facts = sam_domain::compat_layout::facts(&text).unwrap();
    let (read, _) = sam_domain::compat_layout::to_layout(&facts);
    assert!(read.columns.contains(&C::LongestPath), "{:?}", read.columns);
}
