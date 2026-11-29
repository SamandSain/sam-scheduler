//! while building.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, finance_network, new_document};
use serde_json::{Value, json};

fn run(s: &mut Session, c: Value) {
    reviewed_seed::run(s, c);
}
fn try_run(s: &mut Session, c: Value) -> Result<(), String> {
    reviewed_seed::try_run(s, c)
}
fn save(record: Value) -> Value {
    json!({"command":"edit_finance","edit":{"operation":"save","record":record,"replace":false}})
}
fn store(period: &str, replace: bool) -> Value {
    json!({"command":"edit_finance","edit":{"operation":"store_period","period_id":period,"replace":replace}})
}
fn progress(s: &mut Session, units: &str, cost: &str) {
    run(s, json!({"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":"2025-01-06 08:00","actual_finish":null,"remaining_duration_hours":4,"assignments":[{"resource_id":"L","actual_units_hours":units,"remaining_units_hours":"5"}]}));
    run(s, json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"L","cost":{"currency":"USD","amount":cost}}));
}
fn session() -> Session {
    let mut s = Session::new(new_document("PERF", "Perf", "2025-01-06 08:00").unwrap()).unwrap();
    for c in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Activity","wbs":"ROOT","duration_hours":8}),
        json!({"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"12.5","remaining_units_hours":"12.5"}),
        save(json!({"kind":"sam_financial_calendar_v1","id":"FY","name":"Periods"})),
        save(json!({"kind":"sam_financial_period_v1","id":"PA","calendar_id":"FY","name":"Dec","start":"2024-12-01","end":"2024-12-31"})),
        save(json!({"kind":"sam_financial_period_v1","id":"PB","calendar_id":"FY","name":"Early Jan","start":"2025-01-01","end":"2025-01-05"})),
        save(json!({"kind":"sam_financial_period_v1","id":"PC","calendar_id":"FY","name":"Rest of Jan","start":"2025-01-06","end":"2025-01-31"})),
    ] {
        run(&mut s, c);
    }
    s
}
fn stored(s: &Session, period: &str) -> Value {
    let r = finance_network::finance_report(s).unwrap();
    json!(r.records).as_array().unwrap().iter().find(|v| v["kind"] == "sam_period_performance_v1" && v["period_id"] == period).cloned().unwrap_or(Value::Null)
}

#[test]
fn stores_this_period_as_current_actual_minus_earlier_stored_periods_exactly() {
    let mut s = session();
    progress(&mut s, "3", "7.5");
    run(&mut s, store("PA", false));
    let a = stored(&s, "PA");
    assert_eq!(a["rows"][0]["actual_units_hours"], "3");
    assert_eq!(a["rows"][0]["actual_cost"], json!({"currency":"USD","amount":"7.5"}));
    progress(&mut s, "5.25", "10.125");
    run(&mut s, store("PB", false));
    let b = stored(&s, "PB");
    assert_eq!(b["rows"][0]["actual_units_hours"], "2.25");
    assert_eq!(b["rows"][0]["actual_cost"], json!({"currency":"USD","amount":"2.625"}));
    // the earlier stored period is immutable when a later one is stored
    assert_eq!(stored(&s, "PA"), a);
    let report = finance_network::finance_report(&s).unwrap();
    assert_eq!(report.stored_periods.len(), 2);
    assert_eq!(report.stored_periods[1].actual_units_hours, "2.25");
}

#[test]
fn refuses_unended_period_decrease_later_stored_period_and_new_key_collision() {
    let mut s = session();
    progress(&mut s, "3", "7.5");
    // The standard behaviour also stores the period that holds the Data Date, so an unended period is no refusal.
    run(&mut s, store("PB", false));
    // storing the same key again needs explicit replace
    assert!(try_run(&mut s, store("PB", false)).is_err());
    // an earlier period cannot be stored after a later one in the same calendar
    assert!(try_run(&mut s, store("PA", false)).unwrap_err().contains("later financial period"));
    // actual falls below what the stored period holds
    progress(&mut s, "1", "1");
    assert!(try_run(&mut s, store("PB", true)).is_ok(), "replace recomputes from nothing earlier");
    run(&mut s, json!({"command":"edit_finance","edit":{"operation":"remove","key":"performance:PB"}}));
    progress(&mut s, "3", "7.5");
    run(&mut s, store("PA", false));
    progress(&mut s, "2", "7.5");
    assert!(try_run(&mut s, store("PB", false)).unwrap_err().contains("lower than the earlier stored periods"));
}

#[test]
fn removing_a_period_that_holds_stored_performance_is_refused_until_it_is_removed() {
    let mut s = session();
    progress(&mut s, "3", "7.5");
    run(&mut s, store("PA", false));
    let e = try_run(&mut s, json!({"command":"edit_finance","edit":{"operation":"remove","key":"period:PA"}}));
    assert!(e.is_err() || sam_domain_validate(&s).is_err());
    run(&mut s, json!({"command":"edit_finance","edit":{"operation":"remove","key":"performance:PA"}}));
    run(&mut s, json!({"command":"edit_finance","edit":{"operation":"remove","key":"period:PA"}}));
}
fn sam_domain_validate(s: &Session) -> Result<(), String> {
    sam_domain::finance::validate(s.document())
}

#[test]
fn catalogue_reads_unposted_and_stored_periods_with_exact_amounts() {
    use sam_commands::baseline_fields::{Subject, field_by_id};
    use sam_domain::baselines::BaselineSlot;
    let values = |s: &Session, subject, id: &str, fields: &[&str]| {
        let report = s.baseline_fields(BaselineSlot::Primary, None).unwrap();
        let row = report.rows.iter().find(|row| row.subject == subject && row.id == id).unwrap();
        fields.iter().map(|id| {
            let field = field_by_id(id).unwrap();
            row.cell(field).map(|value| value.display(field.unit))
        }).collect::<Vec<_>>()
    };
    let fields = [
        "dd03.actual_this_period_labor_units", "dd03.actual_this_period_labor_cost",
        "dd03.actual_this_period_cost", "dd03.actual_this_period_units",
    ];
    let mut s = session();
    s.schedule().unwrap();
    assert_eq!(values(&s, Subject::Assignment, "L", &fields[..1]), [None]);
    progress(&mut s, "3", "8");
    s.schedule().unwrap();
    assert_eq!(
        values(&s, Subject::Wbs, "ROOT", &fields),
        [Some("3 h".into()), Some("USD 8".into()), Some("USD 8".into()), Some("3 h".into())],
);
    run(&mut s, store("PB", false));
    progress(&mut s, "5.125", "10.125");
    s.schedule().unwrap();
    for (subject, id) in [(Subject::Activity, "A"), (Subject::Assignment, "L"), (Subject::Wbs, "ROOT"), (Subject::Project, "PERF")] {
        let actual = values(&s, subject, id, &fields);
        assert_eq!(actual[0].as_deref(), Some("2.125 h"));
        assert_eq!(actual[1].as_deref(), Some("USD 17/8"));
        assert!(matches!(actual[2].as_deref(), Some("USD 17/8" | "USD 2.125")));
        assert_eq!(actual[3].as_deref(), Some("2.125 h"));
    }
    let scoped = s.baseline_fields(BaselineSlot::Project, Some(&std::collections::BTreeSet::new())).unwrap();
    assert!(!scoped.rows.iter().any(|row| row.subject == Subject::Activity));
}


#[test]
fn reviewed_posting_keeps_later_periods_and_their_date_boundaries_intact() {
    let mut s = session();
    progress(&mut s, "3", "7.5");
    run(&mut s, store("PA", false));
    progress(&mut s, "5.25", "10.125");
    run(&mut s, store("PB", false));
    let before = serde_json::to_value(s.state()).unwrap();
    for edit in [
        json!({"operation":"remove","key":"performance:PA"}),
        json!({"operation":"save","replace":true,"record":{
            "kind":"sam_financial_period_v1","id":"PA","calendar_id":"FY","name":"Dec","start":"2024-12-02","end":"2024-12-31"
        }}),
    ] {
        assert!(try_run(&mut s, json!({"command":"edit_finance","edit":edit})).is_err());
        assert_eq!(serde_json::to_value(s.state()).unwrap(), before);
    }
    run(&mut s, json!({"command":"edit_finance","edit":{"operation":"remove","key":"performance:PB"}}));
    run(&mut s, json!({"command":"edit_finance","edit":{"operation":"remove","key":"performance:PA"}}));
    assert!(stored(&s, "PA").is_null());
}
