//! The Calendar column shows the calendar's name (r35); a filter saved before then, which compared the internal ID
//! ("Calendar 1001: STANDARD-5D"), still matches, and a filter typed from what people see matches too (r36).
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::layouts::{
    ActivityColumn as C, ActivityGrouping as G, ActivityLayout, FilterCombine, FilterOperator as Op, FilterRule, NamedFilter,
};
use serde_json::{Value, json};

const IMPORTED: &str = "Calendar 1001: NIGHT-SHIFT";
/// The project's own default calendar is STANDARD-5D, so the imported one has a name of its own (a shared name would
/// add the ID in brackets: `display_label`).
const SHOWN: &str = "NIGHT-SHIFT";

fn apply(s: &mut Session, v: Value) {
    s.allow_direct_family_editing();
    reviewed_seed::run(s, v);
}

/// A on the project calendar, B on an imported calendar whose internal ID carries the source number.
fn setup() -> Session {
    let mut s = Session::new(new_document("CF", "Calendar filters", "2026-11-09 08:00").unwrap()).unwrap();
    for id in ["A", "B"] {
        apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8}));
    }
    let mut c = s.document().input.calendar.clone();
    c.id = IMPORTED.into();
    apply(&mut s, json!({"command":"add_calendar","calendar":c}));
    apply(&mut s, json!({"command":"assign_activity_calendar","activity_id":"B","calendar_id":IMPORTED}));
    s
}

fn layout(rule: Option<FilterRule>) -> ActivityLayout {
    let mut l = ActivityLayout { columns: vec![C::Id, C::Calendar], grouping: G::None, ..Default::default() };
    if let Some(rule) = rule {
        l.filters.insert("F".into(), NamedFilter { combine: FilterCombine::And, rules: vec![rule], ..Default::default() });
        l.active_filter = Some("F".into());
    }
    l
}

fn matching(s: &Session, rule: FilterRule) -> Vec<String> {
    let r = s.activity_report_for_layout(Some(&layout(Some(rule)))).unwrap();
    let mut v: Vec<String> = r.rows.iter().map(|x| x.activity_id.clone()).collect();
    v.sort();
    v
}

#[test]
fn the_calendar_column_shows_the_name_and_old_and_new_filters_both_match() {
    let s = setup();
    let all = s.activity_report_for_layout(Some(&layout(None))).unwrap();
    let b = all.rows.iter().find(|r| r.activity_id == "B").unwrap();
    assert_eq!(b.cells[1].value.as_deref(), Some(SHOWN), "the column shows the name, not the internal ID");

    // Saved before r35: the internal ID, in any letter case.
    assert_eq!(matching(&s, FilterRule::new(C::Calendar, Op::Equals, IMPORTED)), ["B"]);
    assert_eq!(matching(&s, FilterRule::new(C::Calendar, Op::Equals, &IMPORTED.to_lowercase())), ["B"]);
    assert_eq!(matching(&s, FilterRule::new(C::Calendar, Op::NotEquals, IMPORTED)), ["A"]);
    // Typed from what people see now.
    assert_eq!(matching(&s, FilterRule::new(C::Calendar, Op::Equals, SHOWN)), ["B"]);
    assert_eq!(matching(&s, FilterRule::new(C::Calendar, Op::Contains, "SHIFT")), ["B"]);
    assert_eq!(matching(&s, FilterRule::new(C::Calendar, Op::NotEquals, SHOWN)), ["A"]);
}
