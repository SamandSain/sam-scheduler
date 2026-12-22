//! Leveling a project made in SAM that has Start-to-Start and Finish-to-Finish links with lags and an activity
//! constraint (asked for by a university course: it levels with every relationship type, leads, lags
//! and constraints). Such a project is leveled on the general rules, as an imported project is, and keeps its logic.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::leveling::LevelingActivity;
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}

#[test]
fn ss_ff_lags_and_a_start_constraint_are_leveled_without_breaking_the_logic() {
    let mut s = Session::new(new_document("LEV-ALL", "Leveling every link type", "2102-01-02 08:00").unwrap()).unwrap();
    apply(&mut s, json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}));
    apply(&mut s, json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}));
    apply(&mut s, json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":"1"}));
    for (id, hours, crew) in [("A", 8, Some("8")), ("B", 8, Some("8")), ("C", 4, None), ("D", 4, Some("4"))] {
        apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours}));
        if let Some(units) = crew {
            apply(&mut s, json!({"command":"add_resource_assignment","activity_id":id,"resource_id":"R","planned_units_hours":units,"remaining_units_hours":units}));
        }
    }
    apply(&mut s, json!({"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":"SS","lag_hours":2}));
    apply(&mut s, json!({"command":"add_relationship","predecessor":"A","successor":"C","relationship_type":"FF","lag_hours":4}));
    apply(&mut s, json!({"command":"set_activity_constraints","id":"D","primary":{"kind":"start_on_or_after","date":"2102-01-09 08:00"},"secondary":null}));

    let document = serde_json::to_vec(s.document()).unwrap();
    let priorities: Vec<Value> = ["A", "B", "C", "D"].iter().map(|id| json!({"activity_id":id,"priority":0})).collect();
    let request = json!({"kind":"sam_serial_leveling_v1","document_sha256":sam_domain::sha256(&document),"priorities":priorities});
    let report = sam_commands::preview_leveling(&document, &serde_json::to_vec(&request).unwrap())
.unwrap_or_else(|e| panic!("a project with SS/FF links, lags and a constraint must level: {e}"));
    assert_eq!(serde_json::to_vec(s.document()).unwrap(), document, "leveling only proposes");
    let row = |id: &str| -> &LevelingActivity { report.activities.iter().find(|r| r.activity_id == id).unwrap() };
    let (a, b, c, d) = (row("A"), row("B"), row("C"), row("D"));
    // Unleveled, B starts 2 h into A and the one-person crew is booked twice; leveled, B waits for A's crew.
    assert!(b.baseline_start < a.baseline_finish, "B overlaps A before leveling: {b:?}");
    assert!(b.proposed_start >= a.proposed_finish, "B waits for the crew: A {a:?} B {b:?}");
    assert!(b.delay_elapsed_hours > 0);
    // The FF lag holds on the leveled dates: C finishes after A does.
    assert!(c.proposed_finish > a.proposed_finish, "FF+4h kept: A {a:?} C {c:?}");
    // The Start On or After constraint holds on the leveled dates.
    assert!(d.proposed_start.as_str() >= "2102-01-09 08:00", "constraint kept: {d:?}");
}
