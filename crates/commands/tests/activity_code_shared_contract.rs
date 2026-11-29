//! STRUCTURE-008-SHARED-EDITING (commands): value order among siblings and value colors go through
//! the reviewed activity-codes Preview and Commit, are saved data that reopen equal, and every
//! refusal writes nothing. The same Session commands serve SQLite and the shared server; the
//! server and desktop runs are in the evidence folder.
use sam_commands::{Command, Session, activity_code_definitions as codes, lan::ProjectRevision, new_document, structure_codes};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn store() -> Workspace {
    Workspace::create(&std::env::temp_dir().join(format!("actshared-{}-{}.db", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))).unwrap()
}

fn opened(w: &mut Workspace) -> Session {
    let mut s = Session::new(new_document("SHR", "Shared codes", "2170-02-05 08:00").unwrap()).unwrap();
    s.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":8})).unwrap()).unwrap();
    s.schedule().unwrap();
    s.save(w).unwrap();
    Session::open(w, "SHR").unwrap()
}

fn current(s: &Session) -> ProjectRevision {
    ProjectRevision { revision: s.revision(), state: s.state().clone() }
}

fn request(revision: i64, changes: Vec<Value>) -> codes::Request {
    serde_json::from_value(json!({"expected_revision": revision, "changes": changes})).unwrap()
}

fn value(code: &str, id: &str, name: &str, parent: Option<&str>) -> Value {
    let mut v = json!({"id":id,"name":name,"description":"Zürich 漢字"});
    if let Some(p) = parent {
        v["parent_id"] = json!(p);
    }
    json!({"command":"save_activity_code_value","code_id":code,"value":v,"replace":false})
}

fn bytes(s: &Session) -> Vec<u8> {
    serde_json::to_vec(s.state()).unwrap()
}

fn commit(w: &mut Workspace, s: &Session, r: &codes::Request) -> i64 {
    let staged = codes::stage(current(s), r).unwrap();
    let preview = codes::preview(&staged).unwrap();
    let again = codes::preview(&codes::stage(current(s), r).unwrap()).unwrap();
    assert_eq!(again.preview_sha256, preview.preview_sha256);
    let mut staged = staged.session;
    staged.save(w).unwrap();
    staged.revision()
}

/// The saved order of value IDs and each value's color, read back from a fresh open.
fn saved(w: &Workspace) -> (Vec<String>, Vec<(String, Option<String>)>) {
    let s = Session::open(w, "SHR").unwrap();
    let rows = sam_commands::activity_code_directory(s.document()).unwrap();
    let values = &rows[0].values;
    (values.iter().map(|v| v.id.clone()).collect(), values.iter().map(|v| (v.id.clone(), v.color.clone())).collect())
}

fn seed(w: &mut Workspace) -> Session {
    let s = opened(w);
    let r = request(s.revision(), vec![
        json!({"command":"save_activity_code_definition","id":"ZONE","name":"Zone","max_length":12,"replace":false}),
        value("ZONE", "N", "North", None), value("ZONE", "S", "South", None),
        value("ZONE", "E", "East", None), value("ZONE", "W", "West", None),
        value("ZONE", "NE", "North east", Some("N")), value("ZONE", "NW", "North west", Some("N")),
    ]);
    commit(w, &s, &r);
    Session::open(w, "SHR").unwrap()
}

#[test]
fn order_and_color_preview_read_only_commit_equal_and_reopen_equal() {
    let mut w = store();
    let s = seed(&mut w);
    // Hand-written start: saved order N S E W NE NW.
    assert_eq!(saved(&w).0, ["N", "S", "E", "W", "NE", "NW"]);
    let before = bytes(&s);
    let history = w.history("SHR").unwrap();
    let r = request(s.revision(), vec![
        json!({"command":"move_activity_code_value","code_id":"ZONE","id":"S","direction":"up"}),
        json!({"command":"move_activity_code_value","code_id":"ZONE","id":"N","direction":"down"}),
        json!({"command":"move_activity_code_value","code_id":"ZONE","id":"NW","direction":"up"}),
        json!({"command":"set_activity_code_value_color","code_id":"ZONE","id":"N","color":"#FF0000"}),
        json!({"command":"set_activity_code_value_color","code_id":"ZONE","id":"NE","color":"#00AA9F"}),
    ]);
    let preview = codes::preview(&codes::stage(current(&s), &r).unwrap()).unwrap();
    assert_eq!(bytes(&s), before, "Preview changes nothing");
    assert_eq!(w.history("SHR").unwrap(), history);
    let changes = preview.definitions_report["changes"][0]["values"].as_array().unwrap();
    let find = |id: &str| changes.iter().find(|c| c["value_id"] == id).unwrap_or_else(|| panic!("{id} missing from the Preview"));
    // Roots N S E W become S E N W: positions 2,3,1 and N moves from 1 to 3.
    assert_eq!((find("S")["before"]["position"].clone(), find("S")["after"]["position"].clone()), (json!(2), json!(1)));
    assert_eq!((find("E")["before"]["position"].clone(), find("E")["after"]["position"].clone()), (json!(3), json!(2)));
    assert_eq!((find("N")["before"]["position"].clone(), find("N")["after"]["position"].clone()), (json!(1), json!(3)));
    assert_eq!(find("N")["after"]["color"], "#FF0000");
    assert_eq!((find("NW")["before"]["position"].clone(), find("NW")["after"]["position"].clone()), (json!(2), json!(1)));
    assert!(changes.iter().all(|c| c["value_id"] != "W"), "W did not change");
    commit(&mut w, &s, &r);
    let (order, colors) = saved(&w);
    assert_eq!(order, ["S", "E", "N", "W", "NW", "NE"]);
    let color_of = |id: &str| colors.iter().find(|(v, _)| v == id).unwrap().1.clone();
    assert_eq!((color_of("N"), color_of("NE"), color_of("S")), (Some("#FF0000".into()), Some("#00AA9F".into()), None));
    // A fresh process reads the same state: the saved JSON carries the order and the colors.
    let reopened = Session::from_persisted_state(Session::open(&w, "SHR").unwrap().state().clone(), Session::open(&w, "SHR").unwrap().revision()).unwrap();
    assert_eq!(serde_json::to_value(&reopened.document().activity_code_directory).unwrap()[0]["values"][2]["color"], "#FF0000");
    // Replacing a value without a color or parent keeps both; a move down then up restores the order.
    let s = Session::open(&w, "SHR").unwrap();
    let keep = request(s.revision(), vec![json!({"command":"save_activity_code_value","code_id":"ZONE","value":{"id":"NE","name":"Northeast","description":""},"replace":true})]);
    commit(&mut w, &s, &keep);
    let rows = sam_commands::activity_code_directory(Session::open(&w, "SHR").unwrap().document()).unwrap();
    let ne = rows[0].values.iter().find(|v| v.id == "NE").unwrap();
    assert_eq!((ne.name.as_str(), ne.parent_id.as_deref(), ne.color.as_deref()), ("Northeast", Some("N"), Some("#00AA9F")));
    let s = Session::open(&w, "SHR").unwrap();
    let back = request(s.revision(), vec![
        json!({"command":"move_activity_code_value","code_id":"ZONE","id":"N","direction":"up"}),
        json!({"command":"set_activity_code_value_color","code_id":"ZONE","id":"N","color":null}),
    ]);
    commit(&mut w, &s, &back);
    let (order, colors) = saved(&w);
    assert_eq!(order, ["S", "N", "E", "W", "NW", "NE"]);
    assert_eq!(colors.iter().find(|(v, _)| v == "N").unwrap().1, None);
}

#[test]
fn refusals_say_why_and_write_nothing() {
    let mut w = store();
    let s = seed(&mut w);
    let revision = s.revision();
    let before = bytes(&s);
    for (change, expected) in [
        (json!({"command":"move_activity_code_value","code_id":"ZONE","id":"N","direction":"up"}), "already first among its siblings"),
        (json!({"command":"move_activity_code_value","code_id":"ZONE","id":"W","direction":"down"}), "already last among its siblings"),
        (json!({"command":"move_activity_code_value","code_id":"ZONE","id":"NE","direction":"up"}), "already first"),
        (json!({"command":"move_activity_code_value","code_id":"ZONE","id":"NOPE","direction":"up"}), "Unknown Value ID"),
        (json!({"command":"move_activity_code_value","code_id":"NOPE","id":"N","direction":"up"}), "Unknown Code ID"),
        (json!({"command":"set_activity_code_value_color","code_id":"ZONE","id":"N","color":"#ff0000"}), "uppercase"),
        (json!({"command":"set_activity_code_value_color","code_id":"ZONE","id":"N","color":"red"}), "#RRGGBB"),
        (json!({"command":"set_activity_code_value_color","code_id":"ZONE","id":"N","color":"#FF00"}), "#RRGGBB"),
        (json!({"command":"set_activity_code_value_color","code_id":"ZONE","id":"N","color":"#GG0000"}), "#RRGGBB"),
        (json!({"command":"set_activity_code_value_color","code_id":"ZONE","id":"N","color":null}), "no color to clear"),
        (json!({"command":"set_activity_code_value_color","code_id":"ZONE","id":"NOPE","color":"#000000"}), "Unknown Value ID"),
        (json!({"command":"set_activity_code_value_parent","code_id":"ZONE","id":"N","parent_id":"NE"}), "parent cycle"),
    ] {
        let error = codes::stage(current(&s), &request(revision, vec![change.clone()])).err().unwrap_or_else(|| panic!("{change}"));
        assert!(error.contains(expected), "{change}: {error}");
    }
    // A bad color on a new value, and a duplicate value, refuse at Preview.
    let mut bad = value("ZONE", "Q", "Quiet", None);
    bad["value"]["color"] = json!("#12345G");
    assert!(codes::stage(current(&s), &request(revision, vec![bad])).err().unwrap().contains("#RRGGBB"));
    assert!(codes::stage(current(&s), &request(revision, vec![value("ZONE", "n", "Another", None)])).err().unwrap().contains("duplicate"));
    // A good move after a bad change in the same batch publishes neither.
    let both = request(revision, vec![
        json!({"command":"move_activity_code_value","code_id":"ZONE","id":"S","direction":"up"}),
        json!({"command":"set_activity_code_value_color","code_id":"ZONE","id":"S","color":"blue"}),
    ]);
    assert!(codes::stage(current(&s), &both).is_err());
    // A stale revision and a different approved request write nothing.
    let good = request(revision, vec![json!({"command":"move_activity_code_value","code_id":"ZONE","id":"S","direction":"up"})]);
    let stale = request(revision + 4, vec![json!({"command":"move_activity_code_value","code_id":"ZONE","id":"S","direction":"up"})]);
    assert!(codes::stage(current(&s), &stale).err().unwrap().contains("Revision conflict"));
    let approved = codes::preview(&codes::stage(current(&s), &good).unwrap()).unwrap();
    let swapped = request(revision, vec![json!({"command":"move_activity_code_value","code_id":"ZONE","id":"E","direction":"up"})]);
    let other = codes::preview(&codes::stage(current(&s), &swapped).unwrap()).unwrap();
    assert_ne!(approved.preview_sha256, other.preview_sha256, "a different request cannot reuse the approval");
    assert_eq!(bytes(&Session::open(&w, "SHR").unwrap()), before);
    assert_eq!(saved(&w).0, ["N", "S", "E", "W", "NE", "NW"]);
}

#[test]
fn an_assigned_value_still_refuses_removal_and_moving_it_keeps_its_assignment() {
    let mut w = store();
    let mut s = seed(&mut w);
    s.allow_direct_family_editing();
    s.execute(serde_json::from_value(json!({"command":"assign_activity_code","activity_id":"A","code_id":"ZONE","value_id":"S","replace":false})).unwrap()).unwrap();
    s.save(&mut w).unwrap();
    let s = Session::open(&w, "SHR").unwrap();
    let removal = request(s.revision(), vec![json!({"command":"remove_activity_code_value","code_id":"ZONE","id":"S"})]);
    assert!(codes::stage(current(&s), &removal).err().unwrap().contains("assignments"));
    let r = request(s.revision(), vec![
        json!({"command":"move_activity_code_value","code_id":"ZONE","id":"S","direction":"up"}),
        json!({"command":"set_activity_code_value_color","code_id":"ZONE","id":"S","color":"#336699"}),
    ]);
    commit(&mut w, &s, &r);
    let s = Session::open(&w, "SHR").unwrap();
    assert_eq!(s.document().activity_code_assignments.len(), 1);
    assert_eq!(s.document().activity_code_assignments[0]["value_id"], "S");
    // A colored value that nothing uses can be removed, color and all.
    let drop = request(s.revision(), vec![json!({"command":"remove_activity_code_value","code_id":"ZONE","id":"E"}), json!({"command":"set_activity_code_value_color","code_id":"ZONE","id":"W","color":"#000000"}), json!({"command":"remove_activity_code_value","code_id":"ZONE","id":"W"})]);
    commit(&mut w, &s, &drop);
    assert_eq!(saved(&w).0, ["S", "N", "NE", "NW"]);
}

#[test]
fn the_generic_route_refuses_move_and_color_and_an_uncolored_directory_is_byte_identical() {
    let mut w = store();
    let s = seed(&mut w);
    let text = serde_json::to_string(&s.document().activity_code_directory).unwrap();
    assert!(!text.contains("color"), "an uncolored directory serializes exactly as before: {text}");
    for generic in [
        json!({"command":"move_activity_code_value","code_id":"ZONE","id":"S","direction":"up"}),
        json!({"command":"set_activity_code_value_color","code_id":"ZONE","id":"S","color":"#112233"}),
    ] {
        let mut s = Session::open(&w, "SHR").unwrap();
        let before = bytes(&s);
        let command: Command = serde_json::from_value(generic.clone()).unwrap();
        let error = s.execute(command).err().unwrap_or_else(|| panic!("generic bypass: {generic}"));
        assert!(error.contains("Preview and Commit") && error.contains("activity-codes"), "{error}");
        assert_eq!(bytes(&s), before);
        assert_eq!((s.dirty(), s.can_undo()), (false, false));
    }
    // An explicit null is required: an omitted color is not "no color".
    assert!(serde_json::from_value::<Command>(json!({"command":"set_activity_code_value_color","code_id":"ZONE","id":"S"})).is_err());
    assert!(serde_json::from_value::<Command>(json!({"command":"move_activity_code_value","code_id":"ZONE","id":"S","direction":"sideways"})).is_err());
}

#[test]
fn project_resource_and_role_codes_do_not_take_colors() {
    let mut s = Session::new(new_document("CODES", "Codes", "2027-02-01 08:00").unwrap()).unwrap();
    s.allow_direct_family_editing();
    let staged = structure_codes::stage(
        ProjectRevision { revision: s.revision(), state: s.state().clone() },
        &serde_json::from_value(json!({"expected_revision": s.revision(), "changes": [
            {"command":"save_code_type","subject":"project","id":"REGION","name":"Region","max_length":8,"replace":false},
            {"command":"save_code_value","subject":"project","code_id":"REGION","value":{"id":"N","name":"North","description":"","color":"#FF0000"},"replace":false},
        ]})).unwrap(),
);
    assert!(staged.err().unwrap().contains("no colors"));
}

#[test]
fn the_largest_valid_value_and_the_first_invalid_one_refuse_at_preview() {
    let mut w = store();
    let s = opened(&mut w);
    let rev = s.revision();
    let def = json!({"command":"save_activity_code_definition","id":"BIG","name":"Big","max_length":255,"replace":false});
    let big = |name: &str, desc: &str, id: &str| {
        let mut v = value("BIG", id, name, None);
        v["value"]["description"] = json!(desc);
        v["value"]["color"] = json!("#ABCDEF");
        v
    };
    let ok = request(rev, vec![def.clone(), big(&"x".repeat(255), &"d".repeat(2048), &"V".repeat(40))]);
    assert!(codes::preview(&codes::stage(current(&s), &ok).unwrap()).is_ok());
    for (change, expected) in [
        (big(&"x".repeat(256), "", "V"), "exceeds maximum length"),
        (big("ok", &"d".repeat(2049), "V"), "0..2048"),
        (big("ok", "", &"V".repeat(41)), "1-40"),
    ] {
        let error = codes::stage(current(&s), &request(rev, vec![def.clone(), change])).err().unwrap();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn order_and_color_follow_the_value_identity_through_rename_delete_re_add_and_undo() {
    let mut w = store();
    let s = seed(&mut w);
    let r = request(s.revision(), vec![
        json!({"command":"move_activity_code_value","code_id":"ZONE","id":"E","direction":"up"}),
        json!({"command":"set_activity_code_value_color","code_id":"ZONE","id":"E","color":"#123ABC"}),
    ]);
    commit(&mut w, &s, &r);
    // Hand-written: N E S W NE NW and E is #123ABC.
    assert_eq!(saved(&w).0, ["N", "E", "S", "W", "NE", "NW"]);
    // Rename (replace without order or color): E keeps its place and its color.
    let s = Session::open(&w, "SHR").unwrap();
    let rename = request(s.revision(), vec![json!({"command":"save_activity_code_value","code_id":"ZONE","value":{"id":"E","name":"Eastern","description":""},"replace":true})]);
    commit(&mut w, &s, &rename);
    let (order, colors) = saved(&w);
    assert_eq!(order, ["N", "E", "S", "W", "NE", "NW"]);
    assert_eq!(colors.iter().find(|(v, _)| v == "E").unwrap().1.as_deref(), Some("#123ABC"));
    // Delete and re-add an unassigned value: the new value is a new row at the end with no color,
    // and nothing else changes place or color.
    let s = Session::open(&w, "SHR").unwrap();
    let again = request(s.revision(), vec![
        json!({"command":"remove_activity_code_value","code_id":"ZONE","id":"E"}),
        value("ZONE", "E", "East again", None),
    ]);
    commit(&mut w, &s, &again);
    let (order, colors) = saved(&w);
    assert_eq!(order, ["N", "S", "W", "NE", "NW", "E"]);
    assert!(colors.iter().all(|(_, c)| c.is_none()), "the re-added value does not inherit the old color: {colors:?}");
    // Undo and Redo of a staged move and color restore exactly by identity.
    let s = Session::open(&w, "SHR").unwrap();
    let before = serde_json::to_value(s.document()).unwrap();
    let r = request(s.revision(), vec![
        json!({"command":"move_activity_code_value","code_id":"ZONE","id":"E","direction":"up"}),
        json!({"command":"set_activity_code_value_color","code_id":"ZONE","id":"W","color":"#0000FF"}),
    ]);
    let mut staged = codes::stage(current(&s), &r).unwrap().session;
    let after = serde_json::to_value(staged.document()).unwrap();
    assert_ne!(before, after);
    assert!(staged.undo() && staged.undo());
    assert_eq!(serde_json::to_value(staged.document()).unwrap(), before, "two Undos restore the saved directory exactly");
    assert!(staged.redo() && staged.redo());
    assert_eq!(serde_json::to_value(staged.document()).unwrap(), after);
}
