#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Command, Session, currencies as cur, lan::PreviewCommit, new_document};
use sam_domain::{
    costs::Money,
    currencies::{Change, Currency, Dictionary, Unit},
    resource_details::{Edit, Record},
};
use sam_storage::Workspace;
use serde_json::{Value, json};

/// CAD is the base; one EUR costs 2 CAD (0.5 EUR per CAD).
fn dictionary(units: Vec<Unit>) -> Dictionary {
    Dictionary {
        base: "CAD".into(),
        currencies: vec![Currency::new("CAD", "Canadian Dollar", "C$", "1"), Currency::new("EUR", "EURO", "E", "0.5")],
        units,
    }
}
fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn setup() -> Session {
    let mut s = Session::new(new_document("CURCOST", "Currency costs", "2095-02-10 17:00").unwrap()).unwrap();
    for v in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":16}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"12.5","remaining_units_hours":"12.5"}),
        json!({"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":"2095-02-08 08:00","actual_finish":null,"remaining_duration_hours":6,"assignments":[{"resource_id":"R","actual_units_hours":"99.125","remaining_units_hours":"4.75"}]}),
        json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"R","cost":{"currency":"CAD","amount":"3.001"}}),
    ] {
        apply(&mut s, v);
    }
    s
}
fn money(c: &str, a: &str) -> Money {
    Money { currency: c.into(), amount: a.into() }
}

#[test]
fn a_currency_id_may_be_a_dictionary_id_and_must_be_in_the_dictionary() {
    assert!(money("U.K.", "1").validate().is_ok());
    assert!(money("CAD", "1").validate().is_ok());
    assert!(money("", "1").validate().is_err());
    assert!(money("A B", "1").validate().is_err());
    assert!(money("TOOLONG", "1").validate().is_err());
    let d = dictionary(vec![]);
    assert!(money("EUR", "1").validate_in(&d).is_ok());
    let e = money("GBP", "1").validate_in(&d).unwrap_err();
    assert!(e.contains("not in the currency dictionary"), "{e}");
}

#[test]
fn an_unknown_currency_in_a_cost_command_is_refused_and_stages_nothing() {
    let mut s = setup();
    let d = dictionary(vec![]);
    let before = json!(s.state());
    for command in [
        Command::SetResourcePrice { resource_id: "R".into(), price: Some(money("GBP", "2")) },
        Command::SetAssignmentActualCost { activity_id: "A".into(), resource_id: "R".into(), cost: Some(money("GBP", "2")) },
    ] {
        let e = s.execute_with_dictionary(command, &d).unwrap_err();
        assert!(e.contains("not in the currency dictionary"), "{e}");
    }
    assert_eq!(json!(s.state()), before);
    // A dictionary currency passes the check; resource costs then save through the reviewed Preview/Commit route.
    let e = s.execute_with_dictionary(Command::SetResourcePrice { resource_id: "R".into(), price: Some(money("EUR", "2")) }, &d).unwrap_err();
    assert!(!e.contains("currency dictionary"), "{e}");
    apply(&mut s, json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"EUR","amount":"2"}}));
    assert_eq!(s.document().resource_directory[0].flat_price_per_hour.as_ref().unwrap().currency, "EUR");
}

#[test]
fn stored_money_is_listed_by_where_it_is_and_unknown_ones_are_named() {
    let mut s = setup();
    apply(&mut s, json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"GBP","amount":"2"}}));
    let all = sam_commands::stored_currencies(s.document());
    assert!(all.iter().any(|(at, c)| at.contains("Resource R") && c == "GBP"));
    assert!(all.iter().any(|(at, c)| at.contains("Activity A") && c == "CAD"));
    let lines = sam_commands::unknown_currency_lines(s.document(), &dictionary(vec![]));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("GBP"));
}

#[test]
fn flat_actual_and_remaining_in_different_currencies_add_in_the_base_currency() {
    let mut s = setup();
    // Flat 2 EUR per hour on 4.75 remaining hours is 9.5 EUR, which is 19 CAD at 0.5 EUR per CAD.
    apply(&mut s, json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"EUR","amount":"2"}}));
    s.schedule().unwrap();
    let mut results = s.state().calculation.as_ref().unwrap().activities.clone();
    sam_commands::attach_costs_with_dictionary(s.document(), &mut results, &dictionary(vec![])).unwrap();
    let rows: Value = serde_json::from_str(&results[0].values["sam_resource_costs_v1"]).unwrap();
    assert_eq!(rows[0]["remaining"]["amount"], "9.5");
    assert_eq!(rows[0]["at_completion"]["currency"], "CAD");
    assert_eq!(rows[0]["at_completion"]["amount"], "22.001");
    assert!(rows[0]["note"].as_str().unwrap().contains("converted to the base currency"));
    // A dictionary that does not list EUR refuses the whole report.
    let mut cad_only = dictionary(vec![]);
    cad_only.currencies.truncate(1);
    assert!(sam_commands::attach_costs_with_dictionary(s.document(), &mut results, &cad_only).is_err());
    // Without a dictionary the old rule stands: no conversion, at completion unknown.
    s.schedule().unwrap();
    let plain: Value = serde_json::from_str(&s.state().calculation.as_ref().unwrap().activities[0].values["sam_resource_costs_v1"]).unwrap();
    assert!(plain[0]["at_completion"].is_null());
}

#[test]
fn dated_actual_and_remaining_in_different_currencies_add_exactly_in_the_base_currency() {
    let mut s = setup();
    apply(&mut s, json!({"command":"set_dated_resource_prices","resource_id":"R","prices":[
        {"effective":"2095-02-01 00:00","price_per_hour":{"currency":"EUR","amount":"0.125"}},
        {"effective":"2095-02-11 10:00","price_per_hour":{"currency":"EUR","amount":"0.275"}}]}));
    // Remaining is 171/160 EUR (the dated-cost contract's figure), which is 171/80 CAD; plus 3.001 CAD actual.
    let r = sam_commands::dated_costs_with_dictionary(s.document(), &dictionary(vec![])).unwrap();
    let a = &r.assignments[0];
    assert_eq!(a.remaining.as_ref().unwrap().currency, "EUR");
    assert_eq!(a.at_completion.as_ref().unwrap().currency, "CAD");
    assert_eq!(a.at_completion.as_ref().unwrap().amount, "10277/2000");
    assert!(a.note.contains("converted exactly"));
    // The plain report keeps the old rule.
    assert!(sam_commands::dated_costs(s.document()).unwrap().assignments[0].at_completion.is_none());
}

#[test]
fn a_change_that_removes_a_currency_stored_money_uses_saves_nothing() {
    let mut db = Workspace::create(&std::env::temp_dir().join(format!("sam-curcost-{}.db", std::process::id()))).unwrap();
    let first = cur::Request { change: Change { expected_revision: 1, dictionary: dictionary(vec![]) } };
    let p = cur::preview(&db, &first).unwrap();
    cur::commit(&mut db, PreviewCommit { request: first, preview_sha256: p.preview_sha256 }).unwrap();
    let mut s = setup();
    apply(&mut s, json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"EUR","amount":"2"}}));
    let mut without_eur = dictionary(vec![]);
    without_eur.currencies.truncate(1);
    let req = cur::Request { change: Change { expected_revision: 2, dictionary: without_eur } };
    let p = cur::preview(&db, &req).unwrap();
    let e = cur::commit_checked(&mut db, PreviewCommit { request: req.clone(), preview_sha256: p.preview_sha256.clone() }, &[s.document()]).unwrap_err();
    assert!(e.contains("EUR") && e.contains("Nothing was saved"), "{e}");
    assert_eq!(cur::read(&db).unwrap().revision, 2);
    // Once the money is gone from the project the same change saves.
    apply(&mut s, json!({"command":"set_resource_price","resource_id":"R","price":null}));
    let saved = cur::commit_checked(&mut db, PreviewCommit { request: req, preview_sha256: p.preview_sha256 }, &[s.document()]).unwrap();
    assert_eq!(saved.revision, 3);
}

#[test]
fn material_units_follow_the_unit_list_when_it_has_rows_and_prices_need_a_known_currency() {
    let mut s = setup();
    apply(&mut s, json!({"command":"add_resource","id":"M","name":"Sand","resource_type":"material"}));
    let save = |unit: &str, price: Option<Money>| Edit::Save {
        record: Record::Material { resource_id: "M".into(), base_unit: unit.into(), units: vec![], price_per_base_unit: price },
        replace: false,
    };
    let listed = dictionary(vec![Unit { abbreviation: "m3".into(), name: "Cubic metre".into() }]);
    let mut doc = s.document().clone();
    let e = sam_commands::apply_resource_detail_with_dictionary(&mut doc, save("kg", None), &listed).unwrap_err();
    assert!(e.contains("kg") && e.contains("units of measure"), "{e}");
    assert_eq!(&doc.resource_details, &s.document().resource_details, "a refused edit keeps the document");
    let e = sam_commands::apply_resource_detail_with_dictionary(&mut doc, save("m3", Some(money("GBP", "4"))), &listed).unwrap_err();
    assert!(e.contains("GBP"), "{e}");
    sam_commands::apply_resource_detail_with_dictionary(&mut doc, save("M3", Some(money("EUR", "4"))), &listed).unwrap();
    // An empty list (ships it empty) leaves unit names free.
    let mut free = s.document().clone();
    sam_commands::apply_resource_detail_with_dictionary(&mut free, save("kg", None), &dictionary(vec![])).unwrap();
}
