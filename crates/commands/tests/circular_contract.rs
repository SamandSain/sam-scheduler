//! Circular Relationships: each loop in order, the relationship the last dates break is the one to delete, deleting every suggestion
//! leaves no loop, and an edit that would make a loop says which.
use sam_commands::{Session, circular, new_document};
use sam_domain::{schedule::Relationship, work_time::SignedHours, workspace::ProjectState};
use serde_json::json;

fn exec(s: &mut Session, v: serde_json::Value) -> Result<(), String> {
    s.execute(serde_json::from_value(v).unwrap()).map_err(|e| e.to_string())
}

/// Two chains, scheduled: A1300, A1310, A1320 and A1420 to A1450.
fn scheduled() -> Session {
    let mut s = Session::new(new_document("NYPS", "Pump station", "2027-05-31 08:00").unwrap()).unwrap();
    for id in ["A1300", "A1310", "A1320", "A1420", "A1430", "A1440", "A1450"] {
        exec(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":format!("Work {id}"),"wbs":"ROOT","duration_hours":16})).unwrap();
    }
    for (a, b) in [("A1300", "A1310"), ("A1310", "A1320"), ("A1420", "A1430"), ("A1430", "A1440"), ("A1440", "A1450")] {
        exec(&mut s, json!({"command":"add_relationship","predecessor":a,"successor":b,"relationship_type":"FS","lag_hours":0})).unwrap();
    }
    s.schedule().unwrap();
    s
}

fn add(state: &mut ProjectState, a: &str, b: &str, kind: &str, lag: &str) {
    let lag_hours: SignedHours = serde_json::from_value(json!(lag.parse::<i32>().unwrap())).unwrap();
    // First in the list, so "the one added last" would be the wrong answer.
    state.document.input.relationships.insert(0, Relationship { predecessor: a.into(), successor: b.into(), relationship_type: kind.into(), lag_hours });
}

#[test]
fn every_loop_is_listed_shortest_first_with_the_relationship_that_closed_it() {
    let s = scheduled();
    assert!(circular::find(s.state()).loops.is_empty());
    let mut state = s.state().clone();
    add(&mut state, "A1450", "A1420", "FS", "0");
    add(&mut state, "A1320", "A1300", "SS", "16");
    let found = circular::find(&state);
    assert_eq!(found.loops.len(), 2);
    let orders: Vec<String> = found.loops.iter().map(|l| l.in_order(6)).collect();
    assert_eq!(orders, ["A1300 \u{2192} A1310 \u{2192} A1320 \u{2192} A1300", "A1420 \u{2192} A1430 \u{2192} A1440 \u{2192} A1450 \u{2192} A1420"]);
    let words: Vec<String> = found.loops.iter().map(|l| l.links[l.suggested].words()).collect();
    assert_eq!(words, ["A1320 \u{2192} A1300 SS +16h", "A1450 \u{2192} A1420 FS"]);
    for l in &found.loops {
        assert!(l.why.contains("closed the loop"), "{}", l.why);
        for (i, link) in l.links.iter().enumerate() {
            assert_eq!(link.fits_last_dates, Some(i != l.suggested), "{}", link.words());
            assert_eq!(link.successor, l.links[(i + 1) % l.links.len()].predecessor);
        }
    }
    // Deleting the two suggestions leaves no loop.
    state.document.input.relationships.drain(..2);
    assert!(circular::find(&state).loops.is_empty());
}

#[test]
fn a_tangle_of_loops_is_undone_by_its_suggestions_and_dates_are_not_needed() {
    let mut state = scheduled().state().clone();
    for (a, b) in [("A1320", "A1300"), ("A1310", "A1300"), ("A1320", "A1310"), ("A1450", "A1300"), ("A1320", "A1420")] {
        add(&mut state, a, b, "FS", "0");
    }
    state.calculation = None;
    let found = circular::find(&state);
    assert!(!found.loops.is_empty() && !found.more, "{}", found.loops.len());
    assert!(found.loops.windows(2).all(|w| w[0].links.len() <= w[1].links.len()));
    for l in &found.loops {
        let gone = &l.links[l.suggested];
        state.document.input.relationships.retain(|r| !(r.predecessor == gone.predecessor && r.successor == gone.successor));
    }
    assert!(circular::find(&state).loops.is_empty());
}

#[test]
fn an_edit_that_would_make_a_loop_says_which() {
    let mut s = scheduled();
    let before = serde_json::to_vec(s.state()).unwrap();
    let error = exec(&mut s, json!({"command":"add_relationship","predecessor":"A1320","successor":"A1300","relationship_type":"FS","lag_hours":0})).unwrap_err();
    assert!(error.contains("A1300 \u{2192} A1310 \u{2192} A1320 \u{2192} A1300"), "{error}");
    assert_eq!(serde_json::to_vec(s.state()).unwrap(), before);
}
