//! ACTIVITIES-010 (Fixed Units, the duration-type edit table) and RES-13 (driving and
//! expected values come from SAM's own rules inferred from the 22.12 release help and
use sam_commands::{Session, new_document};
use serde_json::{Value, json};

fn stage(s: &Session, v: Value, schedule: bool) -> Result<Session, String> {
    let mut v = v;
    if v["command"] == "upsert_activity" {
        v["command"] = json!("upsert_activity_precise");
    }
    let current = sam_commands::lan::ProjectRevision { revision: s.revision(), state: s.state().clone() };
    let changes = if v.is_null() { vec![] } else { vec![serde_json::from_value(v).map_err(|e| e.to_string())?] };
    sam_commands::resource_network::stage(
        current,
        &sam_commands::resource_network::Request { expected_revision: s.revision(), changes, schedule },
)
}
fn apply(s: &mut Session, v: Value) {
    *s = stage(s, v, false).unwrap();
}

fn base(duration: u32, units: &str) -> Session {
    let mut s = Session::new(new_document("DT", "Duration types", "2026-11-09 08:00").unwrap()).unwrap();
    for v in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Crew","wbs":"ROOT","duration_hours":duration}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":units,"remaining_units_hours":units}),
    ] {
        apply(&mut s, v);
    }
    s
}
fn duration(s: &Session) -> u32 {
    s.document().input.activities[0].duration_hours.whole().unwrap()
}
fn set_pair(s: &mut Session, kind: &str, duration_type: &str) {
    apply(s, json!({"command":"set_activity_work_type","activity_id":"A","activity_type":kind,"duration_type":duration_type}));
}

#[test]
fn fixed_units_is_a_supported_pair_and_dates_match_fixed_duration_and_units() {
    let mut units = base(8, "8");
    set_pair(&mut units, "task_dependent", "fixed_units");
    assert_eq!(units.document().input.activities[0].duration_type, "fixed_units");
    let mut plain = base(8, "8");
    set_pair(&mut plain, "task_dependent", "fixed_duration_and_units");
    let dates = |s: &Session| {
        let s = stage(s, Value::Null, true).unwrap();
        let row = s.state().calculation.as_ref().unwrap().activities[0].values.clone();
        (row["early_start_date"].clone(), row["early_end_date"].clone(), row["sam_resource_calculation_v1"].clone())
    };
    assert_eq!(dates(&units), dates(&plain), "a Task Dependent activity's dates come from its Duration under every type");
}

#[test]
fn fixed_units_units_edit_recalculates_duration_exactly_or_refuses_atomically() {
    let mut s = base(8, "8");
    set_pair(&mut s, "task_dependent", "fixed_units");
    apply(&mut s, json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"16","remaining_units_hours":"16"}));
    assert_eq!(duration(&s), 16, "units/time stays 1, so doubling units doubles duration");
    // 6 units over 16 h is 3/8 h/h; 5 units would be 13 1/3 h, which SAM never rounds.
    let mut odd = base(16, "6");
    set_pair(&mut odd, "task_dependent", "fixed_units");
    let before = serde_json::to_value(odd.document()).unwrap();
    let err = stage(&odd, json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"5","remaining_units_hours":"5"}), false).err().unwrap();
    assert!(err.contains("whole-hour"), "{err}");
    assert_eq!(serde_json::to_value(odd.document()).unwrap(), before);
    // Other duration types keep the duration when Units change (they hold Duration fixed or do not recalculate it).
    let mut other = base(8, "8");
    apply(&mut other, json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"16","remaining_units_hours":"16"}));
    assert_eq!(duration(&other), 8);
}

#[test]
fn fixed_units_with_several_assignments_refuses_a_units_edit() {
    let mut s = base(8, "8");
    for v in [
        json!({"command":"add_resource","id":"N","name":"Other","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"N","planned_units_hours":"8","remaining_units_hours":"8"}),
    ] {
        apply(&mut s, v);
    }
    set_pair(&mut s, "task_dependent", "fixed_units");
    let err = stage(&s, json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"16","remaining_units_hours":"16"}), false).err().unwrap();
    assert!(err.contains("several assignments"), "{err}");
}

fn resource_dependent_with_nondriving() -> Session {
    let mut s = base(8, "6");
    // The duration type is set before the rates: under the standard table (B05) a Units/Time edit on
    // Fixed Duration & Units recalculates Units, on Fixed Units/Time it recalculates Duration.
    for v in [
        json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"resource_dependent","duration_type":"fixed_units_per_time"}),
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"1.5"}),
        json!({"command":"add_resource","id":"N","name":"Rider","resource_type":"labor"}),
        json!({"command":"assign_resource_calendar","resource_id":"N","calendar_id":"STANDARD-5D"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"N","planned_units_hours":"6","remaining_units_hours":"6"}),
        json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"N","units_per_hour":"2"}),
        json!({"command":"set_assignment_driving","activity_id":"A","resource_id":"N","drives_activity":false}),
    ] {
        apply(&mut s, v);
    }
    s
}

#[test]
fn nondriving_assignment_takes_the_activity_dates_and_a_derived_rate() {
    let mut s = resource_dependent_with_nondriving();
    s.schedule().unwrap();
    let row = &s.state().calculation.as_ref().unwrap().activities[0].values;
    // R drives: 6 units at 1.5 h/h is 4 working hours from the Data Date.
    assert_eq!(row["early_start_date"], "2026-11-09 08:00");
    assert_eq!(row["early_end_date"], "2026-11-09 12:00");
    let rows: Vec<Value> = serde_json::from_str(&row["sam_resource_calculation_v1"]).unwrap();
    assert_eq!(rows.len(), 2);
    // N (sorted first) does not use its saved rate 2: 6 units over the 4 working hours is 3/2.
    assert_eq!(rows[0]["resource_id"], "N");
    assert_eq!(rows[0]["planned_units_per_hour"], "3/2");
    assert_eq!(rows[0]["start"], "2026-11-09 08:00");
    assert_eq!(rows[0]["finish"], "2026-11-09 12:00");
    assert_eq!(rows[1]["resource_id"], "R");
    assert_eq!(rows[1]["planned_units_per_hour"], "1.5");
}

#[test]
fn the_last_driving_assignment_cannot_be_made_nondriving_and_the_flag_is_reversible() {
    let s = resource_dependent_with_nondriving();
    let err = stage(&s, json!({"command":"set_assignment_driving","activity_id":"A","resource_id":"R","drives_activity":false}), false).err().unwrap();
    assert!(err.contains("at least one driving"), "{err}");
    let back = stage(&s, json!({"command":"set_assignment_driving","activity_id":"A","resource_id":"N","drives_activity":true}), false).unwrap();
    let flags: Vec<bool> = back.document().input.activities[0]
.resources
.iter()
.map(|v| v.get("drives_activity").is_none())
.collect();
    assert_eq!(flags, vec![true, true], "driving is the default and is not saved");
}

#[test]
fn preview_dates_report_a_nondriving_window_inside_the_driving_envelope() {
    let s = resource_dependent_with_nondriving();
    let bytes = serde_json::to_vec(s.document()).unwrap();
    let report = sam_commands::preview_saved_resource_rates(&bytes, "A").unwrap();
    let windows = &report.preview.assignment_windows;
    let n = windows.iter().find(|w| w.resource_id == "N").unwrap();
    let r = windows.iter().find(|w| w.resource_id == "R").unwrap();
    assert!(!n.drives_activity && r.drives_activity);
    assert_eq!((&n.start, &n.planned_finish), (&r.start, &r.planned_finish));
    assert_eq!(n.units_per_hour, "3/2");
    assert_eq!(report.preview.profile, "isolated-fixed-units-time-preview-with-nondriving-v1");
}
