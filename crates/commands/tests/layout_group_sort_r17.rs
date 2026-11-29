//! r17 Group and Sort: the layout keeps the window's Display Options and each level's Group By Options (version 5), and the
//! report honours them: bands sorted alphabetically, no totals when Show Group Totals is cleared, a grand total over every row
//! when Show Grand Totals is on, and a band heading of the level's title, the value's ID and its name as chosen.
use sam_commands::{Session, new_document};
use sam_domain::layouts::{ActivityColumn as C, ActivityGrouping as G, ActivityLayout, GroupBy, GroupDisplay, GroupLevel, LAYOUT_VERSION};
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}

/// A (completed), B (in progress), C, D and E (not started).
fn fixture() -> Session {
    let mut d = new_document("GS17", "Group and Sort", "2116-01-06 08:00").unwrap();
    d.input.calendar.working_weekdays = vec![1, 2, 3, 4, 5, 6, 7];
    let mut s = Session::new(d).unwrap();
    for (id, h) in [("A", 8), ("B", 16), ("C", 4), ("D", 12), ("E", 24)] {
        apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":h}));
    }
    apply(&mut s, json!({"command":"activity_progress","id":"A","status":"completed","actual_start":"2116-01-05 08:00","actual_finish":"2116-01-05 16:00","remaining_duration_hours":0}));
    apply(&mut s, json!({"command":"activity_progress","id":"B","status":"in_progress","actual_start":"2116-01-06 08:00","actual_finish":null,"remaining_duration_hours":8}));
    s.schedule().unwrap();
    s
}

fn by_status(level: GroupLevel) -> ActivityLayout {
    ActivityLayout { version: LAYOUT_VERSION, columns: vec![C::Id, C::OriginalDurationHours, C::Start], grouping: G::None, group_by: vec![level], ..Default::default() }
}

#[test]
fn group_and_sort_options_shape_the_report() {
    let s = fixture();
    let mut l = by_status(GroupLevel { sort_alphabetically: true, ..GroupLevel::new(GroupBy::Status, None) });
    let r = s.activity_report_for_layout(Some(&l)).unwrap();
    let labels: Vec<&str> = r.group_rows.iter().map(|g| g.label.as_str()).collect();
    let mut sorted = labels.clone();
    sorted.sort_by_key(|x| x.to_lowercase());
    assert_eq!(labels, sorted, "Sort bands alphabetically puts the bands in the order of their headings");
    assert_eq!(labels.len(), 3);
    assert!(r.group_rows.iter().any(|g| g.totals.iter().any(Option::is_some)), "bands carry totals by default");
    assert!(r.grand_totals.is_none(), "no grand total unless asked");

    l.group_display.grand_totals = true;
    let r = s.activity_report_for_layout(Some(&l)).unwrap();
    assert!(r.grand_totals.as_ref().is_some_and(|g| g.totals.iter().any(Option::is_some)), "Show Grand Totals totals every row");

    l.group_display.hide_group_totals = true;
    let r = s.activity_report_for_layout(Some(&l)).unwrap();
    assert!(r.group_rows.iter().all(|g| g.totals.iter().all(Option::is_none)), "Show Group Totals cleared: no band totals");
    assert!(r.grand_totals.is_none(), "and no grand total either");
    assert_eq!(r.rows.len(), 5, "every activity is still listed");
}

#[test]
fn group_and_sort_settings_round_trip_and_need_version_5() {
    let mut l = by_status(GroupLevel { show_title: true, show_id: true, hide_name: true, sort_alphabetically: true, page_break: true, ..GroupLevel::new(GroupBy::Status, None) });
    l.group_display = GroupDisplay { hide_group_totals: false, grand_totals: true, summaries_only: true, shrink_bands: true, hide_empty: true };
    let text = serde_json::to_string(&l).unwrap();
    let back: ActivityLayout = serde_json::from_str(&text).unwrap();
    assert_eq!(back, l, "every Group and Sort setting is kept with the layout");
    let mut v: Value = serde_json::from_str(&text).unwrap();
    v["version"] = json!(4);
    assert!(serde_json::from_value::<ActivityLayout>(v).is_err(), "a version 4 layout cannot carry them");

    assert_eq!(l.group_by[0].band_caption("NS", "Not Started"), "Status: NS", "title and ID, name hidden");
    assert_eq!(GroupLevel::new(GroupBy::Status, None).band_caption("NS", "Not Started"), "Not Started", "the reference's default: the name alone");
    let plain = ActivityLayout::default();
    let text = serde_json::to_string(&plain).unwrap();
    assert!(!text.contains("group_display"), "a layout with the default display options writes nothing new");
}

#[test]
fn longest_path_is_marked_after_every_schedule_whatever_defines_critical() {
    // The fixture keeps the default (critical by Total Float) and links A -> C -> E so one chain is longest.
    let mut s = fixture();
    for (pred, succ) in [("C", "E"), ("D", "E")] {
        apply(&mut s, json!({"command":"add_relationship","predecessor":pred,"successor":succ,"relationship_type":"FS","lag_hours":0}));
    }
    s.schedule().unwrap();
    let mut l = by_status(GroupLevel::new(GroupBy::Status, None));
    l.columns = vec![C::Id, C::LongestPath];
    l.group_by.clear();
    let r = s.activity_report_for_layout(Some(&l)).unwrap();
    let marks: Vec<(String, Option<String>)> = r.rows.iter().map(|row| (row.activity_id.clone(), row.cells[1].value.clone())).collect();
    assert!(marks.iter().all(|(_, v)| v.is_some()), "every activity is marked Yes or No after a Schedule: {marks:?}");
    assert!(marks.iter().any(|(_, v)| v.as_deref() == Some("Yes")), "some activity is on the longest path: {marks:?}");
    // The Default Longest Path filter now lets those activities through.
    l.selection.keys = vec![sam_domain::layouts::LONGEST_PATH_FILTER_KEY.to_owned()];
    let r = s.activity_report_for_layout(Some(&l)).unwrap();
    assert!(!r.rows.is_empty(), "the Longest Path filter shows the longest path after F9");
}
