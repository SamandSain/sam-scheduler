//! A saved state whose dates were compared with a fresh calculation is not compared again while the program runs. One that
//! differs from it anywhere is, and is refused when its dates are not what a calculation gives.
use sam_commands::{Session, new_document};
use sam_domain::workspace::ProjectState;
use serde_json::json;

fn scheduled(activities: usize) -> ProjectState {
    let mut session = Session::new(new_document("CHECKED", "Checked", "2027-01-04 08:00").unwrap()).unwrap();
    for n in 0..activities {
        let id = format!("A{n:05}");
        session.execute(serde_json::from_value(json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": id, "wbs": "ROOT", "duration_hours": 8 + n % 40})).unwrap()).unwrap();
        if n > 0 { session.execute(serde_json::from_value(json!({"command": "link", "predecessor": format!("A{:05}", n - 1), "successor": id})).unwrap()).unwrap(); }
    }
    session.schedule().unwrap();
    session.state().clone()
}

#[test]
fn only_a_state_that_passed_to_the_letter_is_not_calculated_again() {
    let state = scheduled(60);
    for _ in 0..3 {
        let opened = Session::from_persisted_state(state.clone(), 1).unwrap();
        assert!(opened.notices().is_empty() && !opened.dirty() && opened.state().calculation.is_some());
    }
    // One date moved by a day, after the right one was let through: refused, and refused again.
    let mut moved = state.clone();
    let values = &mut moved.calculation.as_mut().unwrap().activities[30].values;
    let value = values.values_mut().find(|value| value.starts_with("2027-")).expect("a calculated date");
    *value = value.replace("2027-", "2028-");
    for _ in 0..2 { assert!(Session::from_persisted_state(moved.clone(), 1).err().unwrap().contains("Stored calculated values do not match the project")); }
    // A duration changed under the same dates: the dates are no longer the project's, so they are set aside as before.
    let mut other = state.clone();
    other.document.input.activities[10].duration_hours = serde_json::from_value(json!(80)).unwrap();
    assert!(Session::from_persisted_state(other, 1).unwrap().state().calculation.is_none());
    assert!(Session::from_persisted_state(state, 1).unwrap().state().calculation.is_some());
}
