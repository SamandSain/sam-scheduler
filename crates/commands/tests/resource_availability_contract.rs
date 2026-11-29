#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document, resource_network};
use serde_json::{Value, json};
fn apply(s: &mut Session, v: Value) { reviewed_seed::run(s, v); }
fn table(rows: Value) -> Value { json!({"command":"set_dated_resource_capacities","resource_id":"R","capacities":rows}) }
fn limits() -> Value { json!([
    {"effective":"2030-01-07 08:00","units_per_hour":"0.5"},
    {"effective":"2030-01-07 10:00","units_per_hour":"1.5"},
    {"effective":"2030-01-07 14:00","units_per_hour":"0"}
]) }
fn setup() -> Session {
    let mut s=Session::new(new_document("AVL-DEV","Availability","2030-01-07 08:00").unwrap()).unwrap();
    apply(&mut s,json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}));
    apply(&mut s,json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}));
    for (id,duration,units) in [("A",8,"8"),("B",4,"4")] {
        apply(&mut s,json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":duration}));
        apply(&mut s,json!({"command":"add_resource_assignment","activity_id":id,"resource_id":"R","planned_units_hours":units,"remaining_units_hours":units}));
    }
    s
}
fn report(s:&Session)->Value { serde_json::to_value(sam_commands::resource_usage(s.document()).unwrap()).unwrap() }
#[test]
fn effective_boundaries_zero_capacity_and_conservation_are_exact() {
    let mut s=setup();let before=json!(s.state());apply(&mut s,table(limits()));let approved=json!(s.state());
    let r=report(&s);let row=&r["resources"][0];
    assert_eq!(row["remaining_units_hours"],"12");assert_eq!(row["overload_units_hours"],"7");
    assert_eq!(row["intervals"].as_array().unwrap().len(),4);
    assert_eq!(row["intervals"][0]["capacity_effective"],"2030-01-07 08:00");
    assert_eq!(row["intervals"][1]["capacity_units_per_hour"],"3/2");
    assert_eq!(row["intervals"][3]["overload_units_per_hour"],"1");
    assert_eq!(row["intervals"][3]["finish"],"2030-01-07 17:00");
    assert_eq!(json!(s.state()),approved);assert!(s.undo());assert_eq!(json!(s.state()),before);
    assert!(s.redo());assert_eq!(json!(s.state()),approved);
    let reopened=Session::from_persisted_state(s.state().clone(),7).unwrap();assert_eq!(report(&reopened),r);
}
#[test]
fn gaps_are_unknown_and_resource_calendar_off_hours_are_zero() {
    let mut s=setup();apply(&mut s,table(json!([{"effective":"2030-01-07 10:00","units_per_hour":"0.5"}])));
    let r=report(&s);assert_eq!(r["resources"][0]["overload_units_hours"],Value::Null);
    assert_eq!(r["resources"][0]["intervals"][0]["capacity_units_per_hour"],Value::Null);
    apply(&mut s,table(limits()));
    let mut d=s.document().clone();let mut cal=d.input.calendar.clone();cal.id="LIMITED".into();cal.work_intervals=vec![["09:00".into(),"12:00".into()]];d.input.additional_calendars.push(cal);d.resource_directory[0].calendar_id=Some("LIMITED".into());
    let s=Session::new(d).unwrap();let r=report(&s);
    assert_eq!(r["resources"][0]["overload_units_hours"],"17/2");
    assert_eq!(r["resources"][0]["intervals"][0]["capacity_units_per_hour"],"0");
}
#[test]
fn modes_dates_types_and_late_invalid_batch_refuse_without_state_changes() {
    let mut s=setup();apply(&mut s,table(limits()));
    for v in [
        json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":"1"}),
        table(json!([{"effective":"2030-01-07 10:30","units_per_hour":"1"}])),
        table(json!([{"effective":"2030-01-07 10:00","units_per_hour":"-1"}])),
        table(json!([{"effective":"2030-01-07 10:00","units_per_hour":"1"},{"effective":"2030-01-07 10:00","units_per_hour":"2"}])),
        table(json!([{"effective":"2030-01-08 10:00","units_per_hour":"1"},{"effective":"2030-01-07 10:00","units_per_hour":"2"}])),
    ] { let before=json!(s.state());assert!(s.execute(serde_json::from_value(v).unwrap()).is_err());assert_eq!(json!(s.state()),before); }
    let current=sam_commands::lan::ProjectRevision{revision:1,state:s.state().clone()};let before=json!(current.state);
    let r:resource_network::Request=serde_json::from_value(json!({"expected_revision":1,"changes":[table(json!([])),{"command":"set_resource_capacity","resource_id":"missing","units_per_hour":"1"}]})).unwrap();
    assert!(resource_network::stage(current.clone(),&r).is_err());assert_eq!(json!(current.state),before);
    let mut material=setup();apply(&mut material,json!({"command":"add_resource","id":"M","name":"Material","resource_type":"material"}));
    let mut edit=table(limits());edit["resource_id"]=json!("M");let before=json!(material.state());assert!(material.execute(serde_json::from_value(edit).unwrap()).is_err());assert_eq!(json!(material.state()),before);
    apply(&mut s,table(json!([])));apply(&mut s,json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":"0"}));
    assert_eq!(report(&s)["resources"][0]["overload_units_hours"],"12");
}
#[test]
fn availability_report_is_in_approval_and_dated_leveling_never_uses_flat_fallback() {
    let mut s=setup();apply(&mut s,table(limits()));s.schedule().unwrap();
    let ordinary=resource_network::preview(&s).unwrap();let availability=resource_network::preview_with_availability(&s,true).unwrap();
    assert_ne!(ordinary.preview_sha256,availability.preview_sha256);assert!(ordinary.resource_report.availability.is_none());assert!(availability.resource_report.availability.is_some());
    let bytes=serde_json::to_vec(s.document()).unwrap();let req=json!({"kind":"sam_serial_leveling_v1","document_sha256":sam_domain::sha256(&bytes),"priorities":[{"activity_id":"A","priority":0},{"activity_id":"B","priority":1}]});
    // Dated limits are used by Level now (RES-AVAIL): never a flat fallback, never the old refusal.
    // The 1.5 h/h window (10:00-14:00) cannot hold the 8-hour task, so the proposal refuses rather than guess.
    let refused=sam_commands::preview_leveling(&bytes,&serde_json::to_vec(&req).unwrap()).unwrap_err();assert!(!refused.contains("Dated capacity leveling"));
    let mut invalid=s.document().clone();invalid.resource_directory[0].dated_capacities[0].units_per_hour="-1".into();assert!(Session::new(invalid).is_err());
    assert!(serde_json::from_value::<sam_domain::resource_usage::DatedCapacity>(json!({"effective":"2030-01-07 08:00","units_per_hour":"1","shift":2})).is_err());
}

fn level_result(s:&Session)->Result<Value,String> {
    let bytes=serde_json::to_vec(s.document()).unwrap();
    let req=json!({"kind":"sam_serial_leveling_v1","document_sha256":sam_domain::sha256(&bytes),"priorities":[{"activity_id":"A","priority":0},{"activity_id":"B","priority":1}]});
    sam_commands::preview_leveling(&bytes,&serde_json::to_vec(&req).unwrap()).map(|r|serde_json::to_value(r).unwrap())
}
fn at<'a>(r:&'a Value,id:&str,field:&str)->&'a str { r["activities"].as_array().unwrap().iter().find(|a|a["activity_id"]==id).unwrap()[field].as_str().unwrap() }
#[test]
fn level_waits_for_the_first_dated_limit_and_serializes_at_one_hour_per_hour() {
    // Zero is available from the Data Date; one h/h from the next morning. Nothing is invented before the first entry.
    let mut s=setup();apply(&mut s,table(json!([{"effective":"2030-01-07 08:00","units_per_hour":"0"},{"effective":"2030-01-08 08:00","units_per_hour":"1"}])));
    let r=level_result(&s).unwrap();
    assert_eq!(at(&r,"A","proposed_start"),"2030-01-08 08:00");
    assert!(at(&r,"B","proposed_start")>=at(&r,"A","proposed_finish"));
    let mut late=setup();apply(&mut late,table(json!([{"effective":"2030-01-09 08:00","units_per_hour":"1"}])));
    assert_eq!(at(&level_result(&late).unwrap(),"A","proposed_start"),"2030-01-09 08:00");
}
#[test]
fn level_uses_a_higher_dated_limit_and_refuses_a_rate_above_every_limit() {
    let mut s=setup();apply(&mut s,table(json!([{"effective":"2030-01-07 08:00","units_per_hour":"1"},{"effective":"2030-01-08 08:00","units_per_hour":"2"}])));
    let r=level_result(&s).unwrap();
    assert_eq!(at(&r,"A","proposed_start"),"2030-01-07 08:00");
    assert!(at(&r,"B","proposed_start")>=at(&r,"A","proposed_finish")||at(&r,"B","proposed_start")>="2030-01-08 08:00");
    let mut low=setup();apply(&mut low,table(json!([{"effective":"2030-01-07 08:00","units_per_hour":"0.5"},{"effective":"2030-01-08 08:00","units_per_hour":"0.75"}])));
    assert!(level_result(&low).unwrap_err().contains("highest dated capacity"));
}
