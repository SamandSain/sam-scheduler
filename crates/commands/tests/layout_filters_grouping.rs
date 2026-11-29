//! Layout schema v3: named AND/OR filters with exact units and blanks, multi-level grouping with totals.
use sam_commands::{ActivityReport, Session, new_document};
use sam_domain::layouts::{
    ActivityColumn as C, ActivityGrouping as G, ActivityLayout, ActivityLayouts, BASE_VERSION,
    FilterCombine, FilterOperator as Op, FilterRule, GroupBy, GroupLevel, FILTER_VERSION,
    NamedFilter,
};
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
/// A (completed, W1, 8h), B (in progress, W1, 16h, 8 remaining), C (W2, 4h), D (W2, 12h),
/// E (ROOT, 24h). Code ZONE: A=NORTH, B=NORTH, C=SOUTH; D and E have no value.
fn fixture() -> Session {
    let mut d = new_document("LFG", "Filters and grouping", "2116-01-06 08:00").unwrap();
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
    apply(&mut s, json!({"command":"save_activity_code_definition","id":"ZONE","name":"Zone","max_length":8,"replace":false}));
    for v in ["NORTH", "SOUTH"] {
        apply(&mut s, json!({"command":"save_activity_code_value","code_id":"ZONE","value":{"id":v,"name":v,"description":""},"replace":false}));
    }
    for (a, v) in [("A", "NORTH"), ("B", "NORTH"), ("C", "SOUTH")] {
        apply(&mut s, json!({"command":"assign_activity_code","activity_id":a,"code_id":"ZONE","value_id":v,"replace":false}));
    }
    s.schedule().unwrap();
    s
}
fn rule(column: C, operator: Op, value: &str) -> FilterRule {
    FilterRule::new(column, operator, value)
}
fn flat(columns: &[C]) -> ActivityLayout {
    ActivityLayout { columns: columns.to_vec(), grouping: G::None, ..Default::default() }
}
fn with_filter(combine: FilterCombine, rules: Vec<FilterRule>) -> ActivityLayout {
    let mut l = flat(&[C::Id, C::Status, C::OriginalDurationHours, C::TotalFloatHours, C::Start]);
    l.filters.insert("F".into(), NamedFilter { combine, rules, ..Default::default() });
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
fn saved_version_1_and_2_layouts_read_unchanged_and_reading_writes_nothing() {
    let old: ActivityLayout = serde_json::from_str(
        r#"{"columns":["id","name","early_start"],"grouping":"wbs","filter":"a","widths":{"name":200},"version":2}"#,
)
.unwrap();
    assert_eq!(old.version, 2);
    assert!(!old.uses_version_3());
    let mut s = fixture();
    s.save_activity_layout("Old", old.clone(), false).unwrap();
    let saved = s.state().activity_layouts.saved["Old"].clone();
    assert_eq!(saved.version, BASE_VERSION, "a layout without filters or groups is still written as version 2");
    assert_eq!(saved.columns, old.columns);
    let before = serde_json::to_vec(s.state()).unwrap();
    let a = s.activity_report().unwrap();
    let b = s.activity_report().unwrap();
    assert_eq!(serde_json::to_vec(&a).unwrap(), serde_json::to_vec(&b).unwrap());
    assert!(a.group_rows.is_empty() && a.group_total_rules.is_empty());
    assert_eq!(serde_json::to_vec(s.state()).unwrap(), before, "reading writes nothing");
}

#[test]
fn version_3_round_trips_and_older_versions_cannot_carry_it() {
    let mut l = with_filter(FilterCombine::Or, vec![rule(C::Status, Op::Equals, "completed")]);
    l.grouping = G::None;
    l.group_by = vec![GroupLevel::new(GroupBy::Status, None)];
    let mut s = fixture();
    s.save_activity_layout("New", l.clone(), false).unwrap();
    let saved = s.state().activity_layouts.saved["New"].clone();
    assert_eq!(saved.version, FILTER_VERSION);
    let text = serde_json::to_string(&saved).unwrap();
    assert_eq!(serde_json::from_str::<ActivityLayout>(&text).unwrap(), saved);
    // JSON that says version 2 (or says nothing) but carries version 3 settings is refused.
    for head in [r#""version":2,"#, ""] {
        let e = serde_json::from_str::<ActivityLayout>(&format!(
            r#"{{{head}"columns":["id"],"grouping":"none","filter":"","group_by":[{{"by":"status"}}]}}"#
))
.unwrap_err()
.to_string();
        assert!(e.contains("cannot carry named filters or group levels"), "{e}");
    }
    // A layout built in memory is stamped with the version its content needs.
    let mut two = l.clone();
    two.version = 2;
    s.save_activity_layout("Two", two, false).unwrap();
    assert_eq!(s.state().activity_layouts.saved["Two"].version, FILTER_VERSION);
    // Stored layouts keep their version through the state's own validation.
    let state: ActivityLayouts = serde_json::from_value(json!({"saved":{"New":saved},"active":"New"})).unwrap();
    state.validate().unwrap();
}

#[test]
fn unknown_and_out_of_range_settings_are_refused_in_plain_words_with_zero_writes() {
    let parse = |t: &str| serde_json::from_str::<ActivityLayout>(t).unwrap_err().to_string();
    let head = r#"{"version":3,"columns":["id"],"grouping":"none","filter":""#;
    let e = parse(&format!(r#"{head}","filters":{{"F":{{"rules":[{{"column":"id","operator":"sounds_like","value":"x"}}]}}}}}}"#));
    assert!(e.contains("filter operator SAM does not offer") && e.contains("sounds_like") && e.contains("equals"), "{e}");
    let e = parse(&format!(r#"{head}","filters":{{"F":{{"rules":[{{"column":"colour","operator":"equals","value":"x"}}]}}}}}}"#));
    assert!(e.contains("column SAM does not offer") && e.contains("colour"), "{e}");
    let e = parse(&format!(r#"{head}","filters":{{"F":{{"combine":"xor","rules":[]}}}}}}"#));
    assert!(e.contains("Use and, or"), "{e}");
    let e = parse(&format!(r#"{head}","group_by":[{{"by":"colour"}}]}}"#));
    assert!(e.contains("groups by something SAM does not offer") && e.contains("Status"), "{e}");
    let e = parse(&format!(r#"{head}","tint":1}}"#));
    assert!(e.contains("setting SAM does not offer"), "{e}");
    // A rule's column may be left out since custom-field rules; its operator may not.
    let e = parse(&format!(r#"{head}","filters":{{"F":{{"rules":[{{"column":"id"}}]}}}}}}"#));
    assert!(e.contains("leaves out a required setting"), "{e}");

    let mut s = fixture();
    let before = serde_json::to_vec(s.state()).unwrap();
    let mut bad = |f: &dyn Fn(&mut ActivityLayout), words: &str| {
        let mut l = with_filter(FilterCombine::And, vec![rule(C::Status, Op::Equals, "completed")]);
        f(&mut l);
        let e = s.save_activity_layout("Bad", l, false).unwrap_err().to_string();
        assert!(e.contains(words), "{e}");
    };
    let set = |l: &mut ActivityLayout, r: FilterRule| l.filters.get_mut("F").unwrap().rules = vec![r];
    bad(&|l| set(l, rule(C::OriginalDurationHours, Op::Equals, "0.01")), "compares whole minutes");
    bad(&|l| set(l, rule(C::OriginalDurationHours, Op::Equals, "eight")), "compares whole minutes");
    bad(&|l| set(l, rule(C::OriginalDurationHours, Op::Contains, "8")), "cannot be filtered with \"contains\"");
    bad(&|l| set(l, rule(C::Name, Op::LessThan, "8")), "cannot be filtered with \"is less than\"");
    bad(&|l| set(l, rule(C::Start, Op::Equals, "2116-01-06 08:00:30")), "compares dates at the minute");
    bad(&|l| set(l, rule(C::Start, Op::Equals, "2116-13-06")), "not a valid date");
    bad(&|l| set(l, rule(C::Name, Op::Equals, "")), "Give a value");
    bad(&|l| set(l, rule(C::Wbs, Op::Equals, "W9")), "is not a WBS of this project");
    bad(&|l| set(l, rule(C::Status, Op::NotEquals, "done")), "is not a status");
    bad(&|l| set(l, rule(C::Name, Op::IsBlank, "x")), "takes no value");
    bad(&|l| l.filters.get_mut("F").unwrap().rules.clear(), "needs at least one rule");
    bad(&|l| l.active_filter = Some("Missing".into()), "which it does not hold");
    bad(&|l| { l.grouping = G::Wbs; l.group_by = vec![GroupLevel::new(GroupBy::Status, None)]; }, "set grouping to none");
    bad(&|l| { l.grouping = G::None; l.group_by = vec![GroupLevel::new(GroupBy::Code, None)]; }, "needs the code ID");
    bad(&|l| { l.grouping = G::None; l.group_by = vec![GroupLevel::new(GroupBy::Code, Some("NOPE".into()))]; }, "which this project does not have");
    bad(&|l| { l.grouping = G::None; l.group_by = vec![GroupLevel::new(GroupBy::Status, None); 2]; }, "repeats an earlier level");
    assert_eq!(serde_json::to_vec(s.state()).unwrap(), before, "every refusal wrote nothing");
}

#[test]
fn limits_are_accepted_at_the_edge_and_refused_just_past_it() {
    let mut s = fixture();
    let many = |n: usize| {
        let mut l = flat(&[C::Id]);
        for i in 0..n {
            l.filters.insert(format!("F{i:02}"), NamedFilter { combine: FilterCombine::And, rules: vec![rule(C::Id, Op::Contains, "A")], ..Default::default() });
        }
        l
    };
    s.save_activity_layout("Max", many(16), false).unwrap();
    let e = s.save_activity_layout("Over", many(17), false).unwrap_err().to_string();
    assert!(e.contains("at most 16 named filters"), "{e}");
    let rules = |n: usize| {
        let mut l = flat(&[C::Id]);
        l.filters.insert("F".into(), NamedFilter { combine: FilterCombine::Or, rules: vec![rule(C::Id, Op::Contains, "A"); n], ..Default::default() });
        l
    };
    s.save_activity_layout("Rules", rules(16), false).unwrap();
    assert!(s.save_activity_layout("Rules2", rules(17), false).unwrap_err().to_string().contains("at most 16 rules"));
    let levels = |n: usize| {
        let mut l = flat(&[C::Id]);
        l.group_by = [GroupBy::Wbs, GroupBy::Status, GroupBy::Calendar, GroupBy::ActivityType, GroupBy::Code][..n]
.iter()
.map(|by| GroupLevel::new(*by, (*by == GroupBy::Code).then(|| "ZONE".to_owned())))
.collect();
        l
    };
    s.save_activity_layout("Levels", levels(4), false).unwrap();
    assert!(s.save_activity_layout("Levels2", levels(5), false).unwrap_err().to_string().contains("at most 4 levels"));
    let mut long = flat(&[C::Id]);
    long.filters.insert("F".into(), NamedFilter { combine: FilterCombine::And, rules: vec![rule(C::Name, Op::Contains, &"x".repeat(128))], ..Default::default() });
    s.save_activity_layout("Long", long.clone(), false).unwrap();
    long.filters.get_mut("F").unwrap().rules[0].value = "x".repeat(129);
    assert!(s.save_activity_layout("Long2", long, false).unwrap_err().to_string().contains("at most 128 bytes"));
}

#[test]
fn operators_units_blanks_and_and_or_select_the_expected_rows() {
    let s = fixture();
    let one = |r: FilterRule| matching(&s, &with_filter(FilterCombine::And, vec![r]));
    // Text: as typed, case-insensitive.
    assert_eq!(one(rule(C::Name, Op::Equals, "ALPHA SLAB")), ["A"]);
    assert_eq!(one(rule(C::Name, Op::Equals, "Alpha")), Vec::<String>::new());
    assert_eq!(one(rule(C::Name, Op::Contains, "a")).len(), 4);
    assert_eq!(one(rule(C::Name, Op::StartsWith, "cH")), ["C"]);
    assert_eq!(one(rule(C::Status, Op::NotEquals, "not_started")), ["A", "B"]);
    assert_eq!(one(rule(C::Wbs, Op::Equals, "w2")), ["C", "D"]);
    // Hours: whole minutes, 7.5 h is 450 minutes.
    assert_eq!(one(rule(C::OriginalDurationHours, Op::Equals, "8")), ["A"]);
    assert_eq!(one(rule(C::OriginalDurationHours, Op::Equals, "8.0")), ["A"]);
    assert_eq!(one(rule(C::OriginalDurationHours, Op::GreaterThan, "12")), ["B", "E"]);
    assert_eq!(one(rule(C::OriginalDurationHours, Op::GreaterOrEqual, "12")), ["B", "D", "E"]);
    assert_eq!(one(rule(C::OriginalDurationHours, Op::LessOrEqual, "4")), ["C"]);
    assert_eq!(one(rule(C::OriginalDurationHours, Op::LessThan, "4")), Vec::<String>::new());
    assert_eq!(one(rule(C::OriginalDurationHours, Op::Equals, "7.95")).len(), 0);
    assert_eq!(one(rule(C::OriginalDurationHours, Op::NotEquals, "8")), ["B", "C", "D", "E"]);
    // Dates at the minute; a bare date is that day at 00:00.
    assert_eq!(one(rule(C::ActualStart, Op::Equals, "2116-01-05 08:00")), ["A"]);
    assert_eq!(one(rule(C::ActualStart, Op::Equals, "2116-01-05")), Vec::<String>::new());
    assert_eq!(one(rule(C::ActualStart, Op::GreaterOrEqual, "2116-01-05")), ["A", "B"]);
    assert_eq!(one(rule(C::ActualStart, Op::GreaterThan, "2116-01-05 08:00")), ["B"]);
    // Blanks: only "is blank" selects them; comparisons and "does not equal" never do.
    assert_eq!(one(rule(C::ActualStart, Op::IsBlank, "")), ["C", "D", "E"]);
    assert_eq!(one(rule(C::ActualStart, Op::IsNotBlank, "")), ["A", "B"]);
    assert_eq!(one(rule(C::ActualStart, Op::NotEquals, "2116-01-05 08:00")), ["B"]);
    assert_eq!(one(rule(C::ActualFinish, Op::LessThan, "2999-01-01")), ["A"]);
    assert_eq!(one(rule(C::TotalFloatHours, Op::IsBlank, "")), ["A"], "a completed activity's float is N/A, which is blank");
    assert_eq!(one(rule(C::TotalFloatHours, Op::GreaterThan, "-100000")).len(), 4);
    assert_eq!(one(rule(C::ExpectedFinish, Op::IsBlank, "")).len(), 5);
    // AND narrows, OR widens, and the literal filter and Quick Find still apply on top.
    let and = with_filter(FilterCombine::And, vec![rule(C::Wbs, Op::Equals, "W2"), rule(C::OriginalDurationHours, Op::GreaterThan, "4")]);
    assert_eq!(matching(&s, &and), ["D"]);
    let or = with_filter(FilterCombine::Or, vec![rule(C::Status, Op::Equals, "completed"), rule(C::OriginalDurationHours, Op::GreaterThan, "20")]);
    assert_eq!(matching(&s, &or), ["A", "E"]);
    let mut literal = or.clone();
    literal.filter = "echo".into();
    assert_eq!(matching(&s, &literal), ["E"]);
    let r = s.activity_report_for_view(Some(&or), "alpha").unwrap();
    assert_eq!(ids(&r), ["A"]);
    assert_eq!((r.total_activity_count, r.matched_activity_count), (5, 1));
    // No active filter means every activity.
    let mut idle = or.clone();
    idle.active_filter = None;
    assert_eq!(matching(&s, &idle).len(), 5);
}

#[test]
fn two_level_grouping_orders_groups_counts_rows_and_totals_by_stated_rules() {
    let s = fixture();
    let mut l = flat(&[C::Id, C::OriginalDurationHours, C::RemainingDurationHours, C::TotalFloatHours, C::Start, C::Finish, C::Name]);
    l.group_by = vec![
        GroupLevel::new(GroupBy::Status, None),
        GroupLevel::new(GroupBy::Wbs, None),
    ];
    l.sort = Some(sam_domain::layouts::ActivitySort { field: C::OriginalDurationHours, descending: true, custom: None });
    let r = s.activity_report_for_layout(Some(&l)).unwrap();
    // Rows: groups by status (completed, in_progress, not_started) then by WBS path inside each.
    let order: Vec<_> = r.group_rows.iter().map(|g| (g.level, g.label.as_str(), g.count)).collect();
    let expected = vec![
        (0, "Completed", 1), (1, "Civil (W1)", 1),
        (0, "In Progress", 1), (1, "Civil (W1)", 1),
        (0, "Not Started", 3), (1, order[5].1, 1), (1, "Electrical (W2)", 2),
    ];
    assert_eq!(order, expected);
    assert!(order[5].1.ends_with("(ROOT)"), "the shallower WBS path sorts first");
    assert_eq!(ids(&r), ["A", "B", "E", "D", "C"], "sort stays within groups: duration descending inside Electrical");
    // first_row is the index of the group's first activity row.
    let firsts: Vec<_> = r.group_rows.iter().map(|g| g.first_row).collect();
    assert_eq!(firsts, [0, 0, 1, 1, 2, 2, 3]);
    // Totals as summarises a band (printlane): Original Duration is the working time from the band's earliest
    // Start to its latest Finish on the project calendar, Total Float its latest Late Finish less its latest Finish;
    // earliest start and latest finish as before.
    let cols = &r.layout.columns;
    let total = |g: usize, c: C| r.group_rows[g].totals[cols.iter().position(|x| *x == c).unwrap()].clone();
    let calendar = &s.document().input.calendar;
    let span = |from: &str, to: &str| sam_domain::work_time::format_minutes(sam_engine::compat::working_minutes_between(calendar, from, to).unwrap().max(0));
    for g in [4, 5, 6] {
        let (start, finish) = (total(g, C::Start).unwrap(), total(g, C::Finish).unwrap());
        assert_eq!(total(g, C::OriginalDurationHours).unwrap(), span(&start, &finish), "band {g} duration is its span");
    }
    assert!(total(2, C::RemainingDurationHours).is_some(), "an unfinished band has a remaining span");
    assert_eq!(total(0, C::RemainingDurationHours).as_deref(), Some("0"), "a finished band has nothing remaining");
    assert_eq!(total(0, C::TotalFloatHours), None, "completed float is blank, so the group has no float total");
    assert_eq!(total(0, C::Name), None, "a column without a total rule has none");
    let late = |id: &str| s.activity_report_for_layout(Some(&{
        let mut l = flat(&[C::Id, C::LateFinish]);
        l.grouping = sam_domain::layouts::ActivityGrouping::None;
        l
    })).unwrap().rows.iter().find(|x| x.activity_id == id).and_then(|x| x.cells[1].value.clone());
    let band_late = ["C", "D", "E"].iter().filter_map(|id| late(id)).max().unwrap();
    let band_finish = total(4, C::Finish).unwrap();
    assert_eq!(total(4, C::TotalFloatHours).unwrap(), sam_domain::work_time::format_minutes(sam_engine::compat::working_minutes_between(calendar, &band_finish, &band_late).unwrap()));
    let start_i = cols.iter().position(|x| *x == C::Start).unwrap();
    let starts: Vec<_> = r.rows[2..].iter().map(|x| x.cells[start_i].value.clone().unwrap()).collect();
    assert_eq!(total(4, C::Start).as_deref(), starts.iter().min().map(String::as_str));
    let finish_i = cols.iter().position(|x| *x == C::Finish).unwrap();
    let finishes: Vec<_> = r.rows[2..].iter().map(|x| x.cells[finish_i].value.clone().unwrap()).collect();
    assert_eq!(total(4, C::Finish).as_deref(), finishes.iter().max().map(String::as_str));
    assert_eq!(total(0, C::Start).as_deref(), Some("2116-01-05 08:00"), "the actual date wins in Start");
    let rules: Vec<_> = r.group_total_rules.iter().map(|x| x.unwrap_or("none")).collect();
    assert_eq!(rules, ["none", "span", "remaining", "float", "earliest", "latest", "none"]);
    // A group's count equals the rows it covers, and sub-group counts add up.
    for g in &r.group_rows {
        assert!(g.first_row + g.count <= r.rows.len());
    }
    assert_eq!(r.group_rows[4].count, r.group_rows[5].count + r.group_rows[6].count);
}

#[test]
fn code_grouping_puts_unassigned_activities_under_one_last_label_and_a_missing_code_is_refused() {
    let mut s = fixture();
    let mut l = flat(&[C::Id, C::OriginalDurationHours, C::Start, C::Finish]);
    l.group_by = vec![GroupLevel::new(GroupBy::Code, Some("ZONE".into()))];
    s.save_activity_layout("By zone", l.clone(), false).unwrap();
    let r = s.activity_report().unwrap();
    let g: Vec<_> = r.group_rows.iter().map(|g| (g.label.as_str(), g.count, g.key.clone())).collect();
    assert_eq!(g, [("NORTH", 2, vec!["NORTH".to_owned()]), ("SOUTH", 1, vec!["SOUTH".to_owned()]), ("No value", 2, vec![String::new()])]);
    assert_eq!(ids(&r), ["A", "B", "C", "D", "E"]);
    // tfR2: a band's Original Duration is the standard span, the working time from the band's earliest Start to its latest Finish
    // (printlane), not the sum of its activities (36 h for D and E): the rule this line predates.
    let band = &r.group_rows[2].totals;
    let calendar = &s.document().input.calendar;
    let span = sam_engine::compat::working_minutes_between(calendar, band[2].as_deref().unwrap(), band[3].as_deref().unwrap()).unwrap().max(0);
    assert_eq!(band[1].as_deref(), Some(sam_domain::work_time::format_minutes(span).as_str()));
    // Calendar and Activity Type group too.
    let mut cal = flat(&[C::Id]);
    cal.group_by = vec![GroupLevel::new(GroupBy::Calendar, None), GroupLevel::new(GroupBy::ActivityType, None)];
    let r = s.activity_report_for_layout(Some(&cal)).unwrap();
    assert_eq!(r.group_rows.len(), 2);
    assert_eq!(r.group_rows[1].label, "Task Dependent");
    // A preview that names a code the project lacks is refused in plain words, writing nothing.
    let mut bad = l.clone();
    bad.group_by[0].code = Some("GONE".into());
    let before = serde_json::to_vec(s.state()).unwrap();
    let e = s.activity_report_for_layout(Some(&bad)).unwrap_err().to_string();
    assert!(e.contains("which this project does not have"), "{e}");
    assert_eq!(serde_json::to_vec(s.state()).unwrap(), before);
}

#[test]
fn filters_and_groups_work_together_and_survive_a_save_and_reopen() {
    let mut s = fixture();
    let mut l = with_filter(FilterCombine::And, vec![rule(C::Status, Op::NotEquals, "completed")]);
    l.group_by = vec![GroupLevel::new(GroupBy::Status, None)];
    s.save_activity_layout("Open work", l, false).unwrap();
    let r = s.activity_report().unwrap();
    assert_eq!(ids(&r), ["B", "C", "D", "E"]);
    assert_eq!(r.group_rows.iter().map(|g| (g.label.as_str(), g.count)).collect::<Vec<_>>(), [("In Progress", 1), ("Not Started", 3)]);
    assert_eq!((r.total_activity_count, r.matched_activity_count), (5, 4));
    let json: Value = serde_json::to_value(&r).unwrap();
    assert_eq!(json["group_rows"][1]["by"], "Status");
    let again = serde_json::to_value(s.activity_report().unwrap()).unwrap();
    assert_eq!(json, again);
}

#[test]
fn out_of_range_numbers_get_a_plain_range_message() {
    for body in [
        r#""widths":{"name":-5}"#,
        r#""widths":{"name":70000}"#,
        r#""frozen_columns":300"#,
        r#""frozen_columns":-1"#,
    ] {
        let e = serde_json::from_str::<ActivityLayout>(&format!(
            r#"{{"version":2,"columns":["id","name"],"grouping":"none","filter":"",{body}}}"#
))
.unwrap_err()
.to_string();
        assert!(e.contains("Column widths run from 40 to 600") && e.contains("not changed"), "{body}: {e}");
        assert!(!e.contains("expected u16") && !e.contains("expected u8"), "{body}: {e}");
    }
}

/// printlane: the single WBS grouping's bands carry the standard band summaries in the report (one source for the screen's WBS
/// rows and the printout): every WBS on an activity's path, ancestors included, its Original Duration the working time
/// from its earliest Start to its latest Finish on the project calendar.
#[test]
fn wbs_bands_carry_compat_band_summaries_for_screen_and_print() {
    let s = fixture();
    let mut l = flat(&[C::Id, C::OriginalDurationHours, C::Start, C::Finish, C::TotalFloatHours]);
    l.grouping = G::Wbs;
    let r = s.activity_report_for_layout(Some(&l)).unwrap();
    assert!(r.group_rows.is_empty());
    for g in &r.groups {
        for wbs in &g.path {
            assert!(r.wbs_bands.contains_key(wbs), "band of {wbs}");
        }
    }
    let calendar = &s.document().input.calendar;
    for (wbs, band) in &r.wbs_bands {
        let (Some(start), Some(finish)) = (band.totals[2].clone(), band.totals[3].clone()) else { continue };
        let span = sam_engine::compat::working_minutes_between(calendar, &start, &finish).unwrap().max(0);
        assert_eq!(band.totals[1].as_deref(), Some(sam_domain::work_time::format_minutes(span).as_str()), "{wbs}");
    }
    // Without the WBS grouping there are no WBS bands.
    assert!(s.activity_report_for_layout(Some(&flat(&[C::Id]))).unwrap().wbs_bands.is_empty());
}
