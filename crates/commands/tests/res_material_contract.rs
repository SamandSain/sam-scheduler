//! RESOURCES-003 Material resources: Actual/Remaining units on a started activity, dated unit prices priced at the
use sam_commands::{
    Command, Session,
    lan::ProjectRevision,
    new_document,
    resource_network::{self, Request},
};
use serde_json::{Value, json};

fn base(started: bool) -> Session {
    let mut s = Session::new(new_document("R", "Material", "2025-01-06 08:00").unwrap()).unwrap();
    s.execute(Command::UpsertActivity {
        previous_id: None,
        id: "A".into(),
        name: "A".into(),
        wbs: "ROOT".into(),
        duration_hours: 8,
    })
.unwrap();
    if started {
        s.execute(Command::ActivityProgress {
            id: "A".into(),
            status: "in_progress".into(),
            actual_start: Some("2025-01-06 08:00".into()),
            actual_finish: None,
            remaining_duration_hours: sam_domain::schedule::Hours::from_whole(4),
        })
.unwrap();
    }
    s
}
fn stage(s: &Session, changes: Value) -> Result<Session, String> {
    let r: Request =
        serde_json::from_value(json!({"expected_revision":s.revision(),"changes":changes,"schedule":false})).unwrap();
    resource_network::stage(ProjectRevision { revision: s.revision(), state: s.state().clone() }, &r)
}
fn save(record: Value, replace: bool) -> Value {
    json!({"command":"edit_resource_details","edit":{"operation":"save","record":record,"replace":replace}})
}
fn progress(entry: Value) -> Value {
    json!({"command":"edit_resource_details","edit":{"operation":"material_progress","activity_id":"A","resource_id":"M","entry":entry}})
}
fn setup(started: bool) -> Session {
    stage(
        &base(started),
        json!([
            {"command":"add_resource","id":"M","name":"Cement","resource_type":"material"},
            {"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"},
            save(json!({"kind":"sam_material_units_v1","resource_id":"M","base_unit":"kg",
                "units":[{"id":"bag","base_quantity":"25"}],"price_per_base_unit":{"currency":"USD","amount":"1"}}), false),
            save(json!({"kind":"sam_material_prices_v1","resource_id":"M","prices":[
                {"effective":"2025-01-01 00:00","price":{"currency":"USD","amount":"2"}},
                {"effective":"2025-02-01 00:00","price":{"currency":"USD","amount":"3"}}]}), false),
            save(json!({"kind":"sam_material_quantity_v1","activity_id":"A","resource_id":"M","unit":"bag",
                "planned":"4","actual":"0","remaining":"4"}), false)
        ]),
)
.unwrap()
}
fn row(s: &Session) -> sam_domain::resource_details::MaterialResult {
    resource_network::report(s).unwrap().details.materials.into_iter().next().unwrap()
}

#[test]
fn activity_clipboard_copies_and_moves_material_rows_without_narrowing_quantities() {
    let s = setup(false);
    let staged = |session: &Session, changes: Value| {
        let r: sam_commands::activity_network::Request = serde_json::from_value(json!({"expected_revision":session.revision(),"changes":changes})).unwrap();
        sam_commands::activity_network::stage(ProjectRevision { revision: session.revision(), state: session.state().clone() }, &r)
    };
    let paste = |cut, id: &str, options: Value| json!({"command":"paste_activities","ids":["A"],"cut":cut,"wbs":"ROOT","rows":[{"original":"A","proposed":id}],"options":options});
    let copy = staged(&s, json!([paste(false, "B", json!({"resources":true}))])).unwrap();
    assert!(staged(&copy, json!([paste(true, "B", json!({}))])).is_err());
    let moved = staged(&copy, json!([paste(true, "C", json!({}))])).unwrap();
    let saved = Session::from_persisted_state(moved.state().clone(), 4).unwrap();
    let quantities: std::collections::BTreeMap<_, _> = saved.document().resource_details.iter().filter_map(|v| {
        v["activity_id"].as_str().map(|id| (id, v["remaining"].as_str().unwrap()))
    }).collect();
    assert_eq!(quantities, [("B", "4"), ("C", "4")].into_iter().collect());
    assert_eq!(row(&s).remaining_base_quantity, "100");
}

#[test]
fn started_activity_prices_at_its_actual_start_and_progress_keeps_at_completion() {
    let s = setup(true);
    let before = row(&s);
    // 4 bags x 25 kg = 100 kg at the USD 2 price in effect on 2025-01-06.
    assert_eq!(before.planned_base_quantity, "100");
    assert_eq!(before.planned_cost.unwrap().amount, "200");
    assert!(before.price_basis.contains("2025-01-01 00:00"), "{}", before.price_basis);
    let s = stage(&s, json!([progress(json!({"entry":"actual","actual":"1"}))])).unwrap();
    let after = row(&s);
    assert_eq!((after.actual_base_quantity.as_str(), after.remaining_base_quantity.as_str()), ("25", "75"));
    assert_eq!(after.actual_cost.unwrap().amount, "50");
    assert_eq!(after.remaining_cost.unwrap().amount, "150");
    assert_eq!(after.at_completion_cost.unwrap().amount, "200");
    // Units % Complete keeps At Completion: 50 percent of 4 bags is 2 actual and 2 remaining.
    let s = stage(&s, json!([progress(json!({"entry":"percent","percent":"50"}))])).unwrap();
    let half = row(&s);
    assert_eq!((half.actual_base_quantity.as_str(), half.remaining_base_quantity.as_str()), ("50", "50"));
}

#[test]
fn unstarted_activity_has_no_start_date_so_the_flat_price_stands() {
    let s = setup(false);
    let r = row(&s);
    assert_eq!(r.planned_cost.unwrap().amount, "100");
    assert!(r.price_basis.contains("no start date"), "{}", r.price_basis);
    // Actual units need a started activity.
    assert!(stage(&s, json!([progress(json!({"entry":"actual","actual":"1"}))])).is_err());
}

#[test]
fn progress_entries_refuse_what_cannot_be_true() {
    let s = setup(true);
    assert!(stage(&s, json!([progress(json!({"entry":"percent","percent":"101"}))])).is_err());
    assert!(stage(&s, json!([progress(json!({"entry":"actual","actual":"-1"}))])).is_err());
    let unknown = json!({"command":"edit_resource_details","edit":{"operation":"material_progress",
        "activity_id":"A","resource_id":"L","entry":{"entry":"actual","actual":"1"}}});
    assert!(stage(&s, json!([unknown])).is_err());
}

#[test]
fn dated_price_tables_need_a_material_with_units_and_one_currency() {
    let s = setup(true);
    let for_labor = save(json!({"kind":"sam_material_prices_v1","resource_id":"L","prices":[
        {"effective":"2025-01-01 00:00","price":{"currency":"USD","amount":"2"}}]}), false);
    assert!(stage(&s, json!([for_labor])).is_err());
    let mixed = save(json!({"kind":"sam_material_prices_v1","resource_id":"M","prices":[
        {"effective":"2025-01-01 00:00","price":{"currency":"CAD","amount":"2"}}]}), true);
    assert!(stage(&s, json!([mixed])).is_err());
    let disorder = save(json!({"kind":"sam_material_prices_v1","resource_id":"M","prices":[
        {"effective":"2025-02-01 00:00","price":{"currency":"USD","amount":"3"}},
        {"effective":"2025-01-01 00:00","price":{"currency":"USD","amount":"2"}}]}), true);
    assert!(stage(&s, json!([disorder])).is_err());
}

#[test]
fn completed_activity_keeps_no_remaining_units() {
    let s = setup(true);
    // An activity holding Material is resource-owned: its progress goes through the reviewed route. The work is
    // dated the Friday before the Data Date (Mon 2025-01-06 08:00).
    let s = stage(&s, json!([{"command":"assigned_activity_progress","id":"A","status":"completed","actual_start":"2025-01-03 08:00","actual_finish":"2025-01-03 12:00","remaining_duration_hours":0,"assignments":[]}])).unwrap();
    // RES-MATERIAL-2: finishing the activity makes its Material quantities fully actual (At Completion kept),
    // so no Remaining units stand and the report has nothing to warn about.
    let report = resource_network::report(&s).unwrap().details;
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert_eq!(row(&s).remaining_base_quantity, "0");
    // An Actual-only entry on a Completed activity sets Remaining to zero; a stated Remaining must be zero.
    let done = stage(&s, json!([progress(json!({"entry":"actual","actual":"4"}))])).unwrap();
    assert_eq!(row(&done).remaining_base_quantity, "0");
    assert!(stage(&s, json!([progress(json!({"entry":"actual_remaining","actual":"3","remaining":"1"}))])).is_err());
}
