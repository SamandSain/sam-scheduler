// CURVES-LEVEL (RESOURCES-007 part 2): Level uses a saved curve or manual plan's per-hour units, and
// the profile moves with the activity when Level delays it. Every date below is written by hand from
// the STANDARD-5D calendar (Monday to Friday, 08:00 to 12:00 and 13:00 to 17:00); none comes from
// the product. The side: spreads units over
// the activity's own working time and respreads when the activity moves (the T1020 constraint case:
// the same values shifted to the new start). SAM's exact-fraction values differ from the standard displayed
// whole-unit rounding and its curve slices; that is recorded in docs/COMPAT-DIFFERENCES proposals.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::leveling::LevelingReport;
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn staged(s: &Session, v: Value) -> Result<Session, String> {
    let request = serde_json::from_value(json!({"expected_revision": s.revision(), "changes": [v]})).unwrap();
    sam_commands::resource_network::stage_distribution(sam_commands::lan::ProjectRevision { revision: s.revision(), state: s.state().clone() }, &request)
}

// Mon 2026-11-09. Crew R has capacity `capacity` units per hour. A and B are 16-hour activities with no
// predecessor; A carries 16 units (1 per hour), B carries 32 units (2 per hour flat).
fn setup(capacity: &str) -> Session {
    let mut s = Session::new(new_document("CL", "Curves level", "2026-11-09 08:00").unwrap()).unwrap();
    apply(&mut s, json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}));
    apply(&mut s, json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}));
    apply(&mut s, json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":capacity}));
    for id in ["A", "B"] {
        apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":16}));
    }
    apply(&mut s, json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"16","remaining_units_hours":"16"}));
    apply(&mut s, json!({"command":"add_resource_assignment","activity_id":"B","resource_id":"R","planned_units_hours":"32","remaining_units_hours":"32"}));
    s.schedule().unwrap();
    s
}
fn run(s: &Session) -> Result<LevelingReport, String> {
    let document = serde_json::to_vec(s.document()).unwrap();
    let request = json!({"kind":"sam_serial_leveling_v1","document_sha256":sam_domain::sha256(&document),
        "priorities":[{"activity_id":"A","priority":0},{"activity_id":"B","priority":1}]});
    sam_commands::preview_leveling(&document, &serde_json::to_vec(&request).unwrap())
}
fn row<'a>(r: &'a LevelingReport, id: &str) -> &'a sam_domain::leveling::LevelingActivity {
    r.activities.iter().find(|a| a.activity_id == id).unwrap()
}
/// One bucket per working hour of B's unleveled window (Mon 08-12, 13-17 and Tue 08-12, 13-17).
fn hour_grid(values: &[&str]) -> Vec<Value> {
    let mut out = vec![];
    for day in ["2026-11-09", "2026-11-10"] {
        for from in [8, 9, 10, 11, 13, 14, 15, 16] {
            let i = out.len();
            out.push(json!({"start":format!("{day} {from:02}:00"),"finish":format!("{day} {:02}:00", from + 1),
                "planned_units_hours":values[i],"remaining_units_hours":values[i]}));
        }
    }
    out
}
fn set_manual(s: &mut Session, values: &[&str]) {
    let v = json!({"command":"edit_resource_distribution","edit":{"operation":"set_manual","activity_id":"B","resource_id":"R","buckets":hour_grid(values),"replace":false}});
    *s = staged(s, v).unwrap();
    s.allow_direct_family_editing();
}

#[test]
fn a_manual_profile_is_leveled_by_its_hours_and_moves_with_the_activity() {
    // Capacity 3. A uses 1 per hour for its first 16 working hours (Mon and Tue).
    let flat = run(&setup("3")).unwrap();
    // Flat B needs 2 per hour: 1 + 2 = 3 fits, so B starts with A on Monday.
    assert_eq!(row(&flat, "B").proposed_start, "2026-11-09 08:00");
    assert!(row(&flat, "B").curve_spread_resource_ids.is_empty());

    // B back-loaded: 1 unit in each of its first 8 hours, 3 in each of its last 8 (sum 32).
    let mut s = setup("3");
    set_manual(&mut s, &["1", "1", "1", "1", "1", "1", "1", "1", "3", "3", "3", "3", "3", "3", "3", "3"]);
    let r = run(&s).unwrap();
    // A keeps Monday. B's 3-unit hours cannot sit on A's hours (1 + 3 = 4 > 3), so B's hour 9 must fall
    // at or after A's finish: B starts at working hour 8 of the calendar, Tue 08:00, and ends Wed 17:00.
    assert_eq!((row(&r, "A").proposed_start.as_str(), row(&r, "A").proposed_finish.as_str()), ("2026-11-09 08:00", "2026-11-10 17:00"));
    assert_eq!((row(&r, "B").proposed_start.as_str(), row(&r, "B").proposed_finish.as_str()), ("2026-11-10 08:00", "2026-11-11 17:00"));
    assert_eq!(row(&r, "B").delay_elapsed_hours, 24);
    assert_eq!(row(&r, "B").curve_spread_resource_ids, ["R"]);
    assert!(r.unable_to_level.is_empty());

    // Front-loaded the other way round (3 first, 1 last): the 3-unit hours need A's hours free, so B waits
    // for A to finish (Wed 08:00).
    let mut s = setup("3");
    set_manual(&mut s, &["3", "3", "3", "3", "3", "3", "3", "3", "1", "1", "1", "1", "1", "1", "1", "1"]);
    let r = run(&s).unwrap();
    assert_eq!(row(&r, "B").proposed_start, "2026-11-11 08:00");
    assert_eq!(row(&r, "B").proposed_finish, "2026-11-12 17:00");
}

#[test]
fn a_profile_whose_peak_exceeds_capacity_is_infeasible_for_whole_task_leveling() {
    // Capacity 2: the 3-unit hours exceed it on their own, flat B (2 per hour) did not.
    let mut s = setup("2");
    assert!(run(&s).is_ok());
    set_manual(&mut s, &["1", "1", "1", "1", "1", "1", "1", "1", "3", "3", "3", "3", "3", "3", "3", "3"]);
    let error = run(&s).unwrap_err();
    assert!(error.contains("remaining rate exceeds"), "{error}");
}

#[test]
fn a_uniform_curve_levels_exactly_like_the_unplanned_assignment() {
    let plain = run(&setup("2")).unwrap();
    let mut s = setup("2");
    // The standard rule (reference cases): point 0 is a first-day lump, so a uniform curve has point 0 at zero.
    let mut flat = vec![1; 21];
    flat[0] = 0;
    let save = json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_resource_curve_v1","id":"FLAT","name":"Flat","weights":flat},"replace":false}});
    s = staged(&s, save).unwrap();
    s.allow_direct_family_editing();
    let set = json!({"command":"edit_resource_distribution","edit":{"operation":"set_curve","activity_id":"B","resource_id":"R","curve_id":"FLAT","replace":false}});
    s = staged(&s, set).unwrap();
    s.allow_direct_family_editing();
    let planned = run(&s).unwrap();
    assert_eq!(row(&planned, "B").curve_spread_resource_ids, ["R"]);
    // Same dates, delays and rates; only the new marker differs.
    let strip = |r: &LevelingReport| {
        let mut rows = r.activities.clone();
        for a in &mut rows {
            a.curve_spread_resource_ids.clear();
        }
        rows
    };
    assert_eq!(strip(&planned), strip(&plain));
    assert_eq!(planned.unable_to_level, plain.unable_to_level);
}

#[test]
fn level_refuses_a_stale_plan_and_a_plan_on_started_work_and_leaves_the_document_alone() {
    let mut s = setup("3");
    set_manual(&mut s, &["1", "1", "1", "1", "1", "1", "1", "1", "3", "3", "3", "3", "3", "3", "3", "3"]);
    let before = serde_json::to_vec(s.document()).unwrap();
    // A changed assignment input makes the pinned basis stale: no silent respread, no partial report.
    let mut stale = s.document().clone();
    stale.input.activities[0].duration_hours = sam_domain::schedule::Hours::from_whole(8);
    let document = serde_json::to_vec(&stale).unwrap();
    let request = json!({"kind":"sam_serial_leveling_v1","document_sha256":sam_domain::sha256(&document),
        "priorities":[{"activity_id":"A","priority":0},{"activity_id":"B","priority":1}]});
    assert!(sam_commands::preview_leveling(&document, &serde_json::to_vec(&request).unwrap()).is_err());
    // A started activity cannot carry a plan.
    let mut started = s.document().clone();
    started.input.activities[1].status = "in_progress".into();
    let document = serde_json::to_vec(&started).unwrap();
    let request = json!({"kind":"sam_serial_leveling_v1","document_sha256":sam_domain::sha256(&document),
        "priorities":[{"activity_id":"A","priority":0},{"activity_id":"B","priority":1}]});
    assert!(sam_commands::preview_leveling(&document, &serde_json::to_vec(&request).unwrap()).is_err());
    assert_eq!(serde_json::to_vec(s.document()).unwrap(), before);
}
