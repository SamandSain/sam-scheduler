//! Layout schema v5: nested filter groups, highlight, between and within rules, group level order,
//! titles, bands and totals switch, and summary rules per column.
use sam_commands::{ActivityReport, Session, new_document};
use sam_domain::layouts::{
    ActivityColumn as C, ActivityGrouping as G, ActivityLayout, FilterCombine, FilterOperator as Op,
    FilterRule, GroupBy, GroupLevel, GroupTotal, NamedFilter, FILTER_VERSION, LAYOUT_VERSION,
    MAX_FILTER_DEPTH,
};
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
/// A (completed, W1, 8h), B (in progress, W1, 16h), C (W2, 4h), D (W2, 12h), E (ROOT, 24h).
/// W1 and W2 are children of ROOT.
fn fixture() -> Session {
    let mut d = new_document("LV5", "Filters and grouping v5", "2116-01-06 08:00").unwrap();
    d.input.calendar.working_weekdays = vec![1, 2, 3, 4, 5, 6, 7];
    let mut s = Session::new(d).unwrap();
    for (id, name) in [("W1", "Civil"), ("W2", "Electrical")] {
        apply(&mut s, json!({"command":"add_wbs","id":id,"name":name,"parent":"ROOT"}));
    }
    for (id, name, wbs, h) in [
        ("A", "Alpha slab", "W1", 8),
        ("B", "Bravo wall", "W1", 16),
        ("C", "Charlie cable", "W2", 4),
        ("D", "Delta panel", "W2", 12),
        ("E", "Echo review", "ROOT", 24),
    ] {
        apply(
            &mut s,
            json!({"command":"upsert_activity","previous_id":null,"id":id,"name":name,"wbs":wbs,"duration_hours":h}),
);
    }
    apply(
        &mut s,
        json!({"command":"activity_progress","id":"A","status":"completed","actual_start":"2116-01-05 08:00","actual_finish":"2116-01-05 16:00","remaining_duration_hours":0}),
);
    apply(
        &mut s,
        json!({"command":"activity_progress","id":"B","status":"in_progress","actual_start":"2116-01-06 08:00","actual_finish":null,"remaining_duration_hours":8}),
);
    s.schedule().unwrap();
    s
}
fn rule(column: C, operator: Op, value: &str) -> FilterRule {
    FilterRule::new(column, operator, value)
}
fn flat(columns: &[C]) -> ActivityLayout {
    ActivityLayout { columns: columns.to_vec(), grouping: G::None, ..Default::default() }
}
fn with_filter(filter: NamedFilter) -> ActivityLayout {
    let mut l = flat(&[C::Id, C::Status, C::OriginalDurationHours, C::Start]);
    l.filters.insert("F".into(), filter);
    l.active_filter = Some("F".into());
    l
}
fn ids(r: &ActivityReport) -> Vec<&str> {
    r.rows.iter().map(|x| x.activity_id.as_str()).collect()
}
fn matching(s: &Session, l: &ActivityLayout) -> Vec<String> {
    let r = s.activity_report_for_layout(Some(l)).unwrap();
    let mut v: Vec<String> = ids(&r).iter().map(|x| x.to_string()).collect();
    v.sort();
    v
}

#[test]
fn nested_groups_join_to_the_rules_by_the_outer_word() {
    let s = fixture();
    // W1 OR (not started AND longer than 10h): A and B by WBS, D and E by the nested group.
    let f = NamedFilter {
        combine: FilterCombine::Or,
        rules: vec![rule(C::Wbs, Op::Equals, "W1")],
        groups: vec![NamedFilter {
            combine: FilterCombine::And,
            rules: vec![rule(C::Status, Op::Equals, "not_started"), rule(C::OriginalDurationHours, Op::GreaterThan, "10")],
..Default::default()
        }],
..Default::default()
    };
    assert_eq!(matching(&s, &with_filter(f)), ["A", "B", "D", "E"]);
    // Both sides must hold when the outer word is AND: W2 and (not started and longer than 10h).
    let f = NamedFilter {
        combine: FilterCombine::And,
        rules: vec![rule(C::Wbs, Op::Equals, "W2")],
        groups: vec![NamedFilter {
            combine: FilterCombine::Or,
            rules: vec![rule(C::OriginalDurationHours, Op::LessThan, "5"), rule(C::OriginalDurationHours, Op::GreaterOrEqual, "12")],
..Default::default()
        }],
..Default::default()
    };
    assert_eq!(matching(&s, &with_filter(f)), ["C", "D"]);
    // A group alone, with no rules at the top, is a filter.
    let f = NamedFilter {
        groups: vec![NamedFilter { rules: vec![rule(C::Id, Op::Equals, "e")], ..Default::default() }],
..Default::default()
    };
    assert_eq!(matching(&s, &with_filter(f)), ["E"]);
}

#[test]
fn between_includes_both_ends_and_within_takes_the_wbs_subtree() {
    let s = fixture();
    let between = NamedFilter { rules: vec![FilterRule { high_value: "16".into(), ..rule(C::OriginalDurationHours, Op::IsBetween, "8") }], ..Default::default() };
    assert_eq!(matching(&s, &with_filter(between)), ["A", "B", "D"]);
    let dates = NamedFilter { rules: vec![FilterRule { high_value: "2116-01-05 23:59".into(), ..rule(C::Start, Op::IsBetween, "2116-01-05") }], ..Default::default() };
    assert_eq!(matching(&s, &with_filter(dates)), ["A"]);
    let within = |w: &str| NamedFilter { rules: vec![rule(C::Wbs, Op::IsWithin, w)], ..Default::default() };
    assert_eq!(matching(&s, &with_filter(within("ROOT"))), ["A", "B", "C", "D", "E"]);
    assert_eq!(matching(&s, &with_filter(within("w1"))), ["A", "B"]);
    assert_eq!(matching(&s, &with_filter(within("W2"))), ["C", "D"]);
}

#[test]
fn highlight_keeps_every_row_and_marks_the_ones_that_pass() {
    let s = fixture();
    let f = NamedFilter {
        rules: vec![rule(C::Wbs, Op::IsWithin, "W1")],
        highlight: true,
        highlight_color: Some("#ffee00".into()),
..Default::default()
    };
    let r = s.activity_report_for_layout(Some(&with_filter(f.clone()))).unwrap();
    assert_eq!(r.rows.len(), 5, "highlight mode hides nothing");
    assert_eq!(r.matched_activity_count, 5);
    assert_eq!(r.highlighted_activity_count, Some(2));
    let marked: Vec<_> = r.rows.iter().filter(|x| x.highlighted).map(|x| x.activity_id.as_str()).collect();
    assert_eq!(marked, ["A", "B"]);
    // The literal filter still narrows, and without highlight the rest are hidden again.
    let mut literal = with_filter(f.clone());
    literal.filter = "alpha".into();
    let r = s.activity_report_for_layout(Some(&literal)).unwrap();
    assert_eq!((ids(&r), r.highlighted_activity_count), (vec!["A"], Some(1)));
    let plain = NamedFilter { highlight: false, highlight_color: None, ..f };
    let r = s.activity_report_for_layout(Some(&with_filter(plain))).unwrap();
    assert_eq!((r.rows.len(), r.highlighted_activity_count), (2, None));
    assert!(r.rows.iter().all(|x| !x.highlighted));
}

#[test]
fn group_levels_run_descending_with_titles_bands_and_no_totals() {
    let s = fixture();
    let mut l = flat(&[C::Id, C::OriginalDurationHours, C::Start]);
    l.group_by = vec![GroupLevel {
        descending: true,
        title: Some("Stage".into()),
        band_color: Some("#336699".into()),
..GroupLevel::new(GroupBy::Status, None)
    }];
    let r = s.activity_report_for_layout(Some(&l)).unwrap();
    let order: Vec<_> = r.group_rows.iter().map(|g| (g.by.as_str(), g.label.as_str(), g.band.as_deref())).collect();
    assert_eq!(
        order,
        [("Stage", "Not Started", Some("#336699")), ("Stage", "In Progress", Some("#336699")), ("Stage", "Completed", Some("#336699"))]
);
    assert!(r.group_rows.iter().any(|g| g.totals.iter().any(Option::is_some)));
    l.group_by[0].no_totals = true;
    let r = s.activity_report_for_layout(Some(&l)).unwrap();
    assert!(r.group_rows.iter().all(|g| g.totals.iter().all(Option::is_none)), "a level without totals shows counts only");
    assert_eq!(r.group_rows.iter().map(|g| g.count).sum::<usize>(), 5);
}

#[test]
fn summary_rules_replace_a_columns_default_and_are_reported() {
    let s = fixture();
    let mut l = flat(&[C::Id, C::OriginalDurationHours, C::Start, C::Name]);
    l.group_by = vec![GroupLevel::new(GroupBy::Wbs, None)];
    l.summary_rules.insert(C::OriginalDurationHours, GroupTotal::Highest);
    l.summary_rules.insert(C::Start, GroupTotal::Count);
    l.summary_rules.insert(C::Name, GroupTotal::Count);
    let r = s.activity_report_for_layout(Some(&l)).unwrap();
    assert_eq!(r.group_total_rules, [None, Some("highest"), Some("count"), Some("count")]);
    let w2 = r.group_rows.iter().find(|g| g.label.ends_with("(W2)")).unwrap();
    assert_eq!(w2.totals[1].as_deref(), Some("12"));
    assert_eq!(w2.totals[3].as_deref(), Some("2"));
    // A rule the column's kind does not offer is refused.
    let mut bad = l.clone();
    bad.summary_rules.insert(C::Name, GroupTotal::Sum);
    assert!(s.activity_report_for_layout(Some(&bad)).unwrap_err().to_string().contains("cannot be summarised by sum"));
}

#[test]
fn version_5_is_written_only_when_used_and_older_versions_refuse_it() {
    let nested = with_filter(NamedFilter {
        groups: vec![NamedFilter { rules: vec![rule(C::Id, Op::Contains, "A")], ..Default::default() }],
..Default::default()
    });
    assert!(nested.uses_version_5());
    assert_eq!(nested.migrated().version, LAYOUT_VERSION);
    let plain = with_filter(NamedFilter { rules: vec![rule(C::Id, Op::Contains, "A")], ..Default::default() });
    assert!(!plain.uses_version_5());
    assert_eq!(plain.migrated().version, FILTER_VERSION, "a version 3 layout stays version 3");
    // JSON round trip keeps every version 5 setting.
    let mut full = nested.clone();
    full.group_by = vec![GroupLevel { descending: true, title: Some("T".into()), band_color: Some("#000000".into()), no_totals: true, ..GroupLevel::new(GroupBy::Status, None) }];
    full.summary_rules.insert(C::OriginalDurationHours, GroupTotal::Lowest);
    let full = full.migrated();
    let back: ActivityLayout = serde_json::from_value(serde_json::to_value(&full).unwrap()).unwrap();
    assert_eq!(back, full);
    // Saying version 4 (or leaving it out) while using version 5 settings is refused in plain words.
    let mut value = serde_json::to_value(&full).unwrap();
    value["version"] = json!(4);
    let e = serde_json::from_value::<ActivityLayout>(value).unwrap_err().to_string();
    assert!(e.contains("\"version\": 5"), "{e}");
    // A newer version is still refused untouched.
    let mut value = serde_json::to_value(&full).unwrap();
    value["version"] = json!(6);
    assert!(serde_json::from_value::<ActivityLayout>(value).unwrap_err().to_string().contains("newer SAM Scheduler"));
}

#[test]
fn refusals_name_the_problem_and_write_nothing() {
    let mut s = fixture();
    let check = |f: NamedFilter, want: &str| {
        let e = with_filter(f).validate().unwrap_err();
        assert!(e.contains(want), "{e}");
    };
    check(
        NamedFilter { rules: vec![FilterRule { high_value: "4".into(), ..rule(C::OriginalDurationHours, Op::IsBetween, "8") }], ..Default::default() },
        "must not be above",
);
    check(NamedFilter { rules: vec![rule(C::OriginalDurationHours, Op::IsBetween, "8")], ..Default::default() }, "is between needs");
    check(NamedFilter { rules: vec![FilterRule { high_value: "4".into(), ..rule(C::Id, Op::Equals, "A") }], ..Default::default() }, "Only \"is between\" and \"is not between\" take a high value");
    check(NamedFilter { rules: vec![rule(C::Status, Op::IsWithin, "W1")], ..Default::default() }, "cannot be filtered with \"is within\"");
    check(NamedFilter { rules: vec![rule(C::Id, Op::Equals, "A")], highlight_color: Some("#fff".into()), ..Default::default() }, "not #RRGGBB");
    check(NamedFilter { rules: vec![rule(C::Id, Op::Equals, "A")], highlight_color: Some("#112233".into()), ..Default::default() }, "needs highlight");
    check(
        NamedFilter { rules: vec![rule(C::Id, Op::Equals, "A")], groups: vec![NamedFilter { rules: vec![rule(C::Id, Op::Equals, "B")], highlight: true, ..Default::default() }], ..Default::default() },
        "belongs to the whole filter",
);
    let mut deep = NamedFilter { rules: vec![rule(C::Id, Op::Equals, "A")], ..Default::default() };
    for _ in 0..MAX_FILTER_DEPTH {
        deep = NamedFilter { rules: vec![rule(C::Id, Op::Equals, "A")], groups: vec![deep], ..Default::default() };
    }
    check(deep, "nests groups at most");
    check(NamedFilter::default(), "at least one rule");
    let mut l = flat(&[C::Id]);
    l.group_by = vec![GroupLevel { title: Some(" x".into()), ..GroupLevel::new(GroupBy::Status, None) }];
    assert!(l.validate().unwrap_err().contains("title of group level 1"));
    l.group_by = vec![GroupLevel { band_color: Some("red".into()), ..GroupLevel::new(GroupBy::Status, None) }];
    assert!(l.validate().unwrap_err().contains("band colour of group level 1"));
    // An unknown WBS in an "is within" rule is refused at save, as for equals; nothing is written.
    let mut saved = with_filter(NamedFilter { rules: vec![rule(C::Wbs, Op::IsWithin, "NOPE")], ..Default::default() });
    saved.version = LAYOUT_VERSION;
    let before = s.state().activity_layouts.clone();
    let e = s.save_activity_layout("X", saved, false).unwrap_err().to_string();
    assert!(e.contains("is not a WBS of this project"), "{e}");
    assert_eq!(s.state().activity_layouts, before);
    // A valid version 5 layout saves as version 5 and reads back equal.
    let good = with_filter(NamedFilter { rules: vec![rule(C::Wbs, Op::IsWithin, "W1")], highlight: true, ..Default::default() });
    s.save_activity_layout("Hi", good.clone(), false).unwrap();
    assert_eq!(s.state().activity_layouts.saved["Hi"].version, LAYOUT_VERSION);
    assert_eq!(s.state().activity_layouts.saved["Hi"].filters, good.filters);
}
