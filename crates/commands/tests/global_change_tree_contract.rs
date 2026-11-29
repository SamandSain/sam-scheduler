//! gapsF2c: The standard If tree in SAM's Global Change rules (nested All / Any groups, ranges with a High Value, "does not
//! contain") through the reviewed route: save, apply with the exact rows the tree selects, and Else for the rest.
use sam_commands::{Session, global_change as gc, lan::ProjectRevision, new_document};
use serde_json::{Value, json};

fn session() -> Session {
    let mut s = Session::new(new_document("TREE", "If tree", "2027-02-01 08:00").unwrap()).unwrap();
    s.allow_direct_family_editing();
    for (id, name, hours) in [("A", "Pour slab", 8), ("B", "Pour test", 16), ("C", "Dig", 40), ("D", "Dig trench", 4)] {
        s.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":id,"name":name,"wbs":"ROOT","duration_hours":hours})).unwrap()).unwrap();
    }
    s
}

fn stage(s: &Session, changes: Value) -> Result<(Session, Vec<Value>), String> {
    let request: gc::Request = serde_json::from_value(json!({"expected_revision": s.revision(), "changes": changes})).unwrap();
    gc::stage(ProjectRevision { revision: s.revision(), state: s.state().clone() }, &request)
}

/// All of: name does not contain "test", and Any of (duration within 8 h to 16 h, name starts with "Dig t").
fn rule() -> Value {
    json!({"id":"TREE","name":"Tree","match_mode":"all",
        "conditions":[{"field":"activity_name","operator":"not_contains","value":"test"}],
        "groups":[{"match_mode":"any","conditions":[
            {"field":"original_duration_hours","operator":"between","value":"8","high_value":"16"},
            {"field":"activity_name","operator":"starts_with","value":"Dig t"}]}],
        "then":[{"field":"activity_name","operator":"append","value":" *"}],
        "else":[{"field":"activity_name","operator":"prepend","value":"-"}]})
}

#[test]
fn the_if_tree_selects_exactly_its_rows_and_else_takes_the_rest() {
    let s = session();
    let (saved, _) = stage(&s, json!([{"command":"save_rule","rule":rule(),"replace":false}])).unwrap();
    let stored = &gc::rules(saved.document()).unwrap()[0];
    assert_eq!((stored.groups.len(), stored.groups[0].conditions[0].high_value.as_deref()), (1, Some("16")));
    let (applied, operations) = stage(&saved, json!([{"command":"apply_rule","id":"TREE"}])).unwrap();
    gc::preview(&applied, operations).unwrap();
    let names = &applied.document().activity_names;
    // A: 8 h in range, no "test": Then. B: contains "test": Else. C: 40 h, not "Dig t": Else. D: "Dig trench": Then.
    assert_eq!((names["A"].as_str(), names["B"].as_str(), names["C"].as_str(), names["D"].as_str()), ("Pour slab *", "-Pour test", "-Dig", "Dig trench *"));
    // A not_between range takes the other side of the same bounds.
    let mut outside = rule();
    outside["id"] = json!("OUT");
    outside["groups"][0]["conditions"][0]["operator"] = json!("not_between");
    let (saved, _) = stage(&s, json!([{"command":"save_rule","rule":outside,"replace":false}])).unwrap();
    let (applied, _) = stage(&saved, json!([{"command":"apply_rule","id":"OUT"}])).unwrap();
    assert_eq!(applied.document().activity_names["A"], "-Pour slab", "8 h is inside 8 to 16");
}

#[test]
fn a_range_without_its_high_value_and_an_empty_group_are_refused() {
    let s = session();
    let mut bad = rule();
    bad["groups"][0]["conditions"][0].as_object_mut().unwrap().remove("high_value");
    assert!(stage(&s, json!([{"command":"save_rule","rule":bad,"replace":false}])).is_err());
    let mut empty = rule();
    empty["groups"] = json!([{"match_mode":"all"}]);
    assert!(stage(&s, json!([{"command":"save_rule","rule":empty,"replace":false}])).is_err());
}
