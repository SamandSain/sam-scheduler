#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{
    Session,
    finance_network::{self, Request},
    lan::ProjectRevision,
    new_document,
};
use serde_json::{Value, json};
fn command(s: &mut Session, c: Value) {
    s.allow_direct_family_editing();
    reviewed_seed::run(s, c);
}
fn save(record: Value, replace: bool) -> Value {
    json!({"command":"edit_finance","edit":{"operation":"save","record":record,"replace":replace}})
}
fn remove(key: &str) -> Value {
    json!({"command":"edit_finance","edit":{"operation":"remove","key":key}})
}
fn clean(s: &Session, rev: i64) -> Session {
    Session::from_persisted_state(s.state().clone(), rev).unwrap()
}
fn stage(s: &Session, changes: Value) -> Result<Session, String> {
    let r: Request =
        serde_json::from_value(json!({"expected_revision":s.revision(),"changes":changes}))
.unwrap();
    finance_network::stage(
        ProjectRevision {
            revision: s.revision(),
            state: s.state().clone(),
        },
        &r,
)
}
fn base() -> Session {
    let mut s =
        Session::new(new_document("FINANCE", "Finance", "2025-01-06 08:00").unwrap()).unwrap();
    command(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Activity","wbs":"ROOT","duration_hours":8}),
);
    clean(&s, 1)
}
fn records() -> Value {
    json!([
        save(
            json!({"kind":"sam_funding_source_v1","id":"TOP","name":"Funding","parent_id":null}),
            false
),
        save(
            json!({"kind":"sam_funding_source_v1","id":"GRANT","name":"Grant","parent_id":"TOP"}),
            false
),
        save(
            json!({"kind":"sam_project_funding_v1","source_id":"GRANT","amount":{"currency":"USD","amount":"12.75"}}),
            false
),
        save(
            json!({"kind":"sam_budget_v1","scope":{"kind":"project"},"original":{"currency":"USD","amount":"10"},"current":{"currency":"USD","amount":"12.5"}}),
            false
),
        save(
            json!({"kind":"sam_financial_calendar_v1","id":"FY","name":"Periods"}),
            false
),
        save(
            json!({"kind":"sam_financial_period_v1","id":"P1","calendar_id":"FY","name":"First","start":"2025-01-01","end":"2025-01-31"}),
            false
),
        save(
            json!({"kind":"sam_spending_plan_v1","id":"S1","scope":{"kind":"project"},"date":"2025-01-20","amount":{"currency":"USD","amount":"13.25"},"period_id":"P1"}),
            false
)
    ])
}
#[test]
fn exact_funding_budget_signed_balance_period_links_reopen_and_undo() {
    let s = stage(&base(), records()).unwrap();
    let report = finance_network::report(&s).unwrap();
    assert_eq!(
        report
.finance
.project_funding
.total
.as_ref()
.unwrap()
.amount,
        "12.75"
);
    assert_eq!(
        report.finance.funding[0]
.subtree
.total
.as_ref()
.unwrap()
.amount,
        "12.75"
);
    assert_eq!(
        report.finance.budgets[0]
.unplanned_budget
.as_ref()
.unwrap()
.amount,
        "-0.75"
);
    assert_eq!(
        report.finance.spending_by_period[0].period_id.as_deref(),
        Some("P1")
);
    let restored = clean(&s, 2);
    assert_eq!(
        json!(finance_network::report(&restored).unwrap()),
        json!(report)
);
    let mut edited = restored;
    let before = json!(edited.state());
    command(
        &mut edited,
        save(
            json!({"kind":"sam_project_funding_v1","source_id":"GRANT","amount":{"currency":"USD","amount":"14.125"}}),
            true,
),
);
    let after = json!(edited.state());
    assert!(edited.undo());
    assert_eq!(json!(edited.state()), before);
    assert!(edited.redo());
    assert_eq!(json!(edited.state()), after);
}
#[test]
fn financial_reference_cycle_overlap_and_late_invalid_batch_are_zero_state() {
    let s = stage(&base(), records()).unwrap();
    let before = json!(s.state());
    for c in [
        remove("source:TOP"),
        remove("source:GRANT"),
        remove("period:P1"),
        remove("calendar:FY"),
        save(
            json!({"kind":"sam_funding_source_v1","id":"TOP","name":"Cycle","parent_id":"GRANT"}),
            true,
),
        save(
            json!({"kind":"sam_financial_period_v1","id":"P2","calendar_id":"FY","name":"Overlap","start":"2025-01-31","end":"2025-02-10"}),
            false,
),
        save(
            json!({"kind":"sam_financial_period_v1","id":"P1","calendar_id":"FY","name":"Moved","start":"2025-02-01","end":"2025-02-28"}),
            true,
),
    ] {
        assert!(stage(&s, json!([c])).is_err());
        assert_eq!(json!(s.state()), before);
    }
    assert!(stage(&s,json!([save(json!({"kind":"sam_funding_source_v1","id":"TEMP","name":"Temporary","parent_id":null}),false),remove("MISSING")])).is_err());
    assert_eq!(json!(s.state()), before);
}
#[test]
fn resource_only_baseline_pv_ev_actual_wbs_technique_saved_reopen_stale() {
    let mut s = base();
    for c in [
        json!({"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"12.5","remaining_units_hours":"12.5"}),
        json!({"command":"set_resource_price","resource_id":"L","price":{"currency":"CAD","amount":"2.4"}}),
    ] {
        command(&mut s, c);
    }
    s.schedule().unwrap();
    s = clean(&s, 2);
    let baseline = s.capture_baseline("Frozen").unwrap();
    s = clean(&s, 3);
    let r:Request=serde_json::from_value(json!({"expected_revision":3,"changes":[save(json!({"kind":"sam_wbs_ev_technique_v1","wbs_id":"ROOT","technique":{"kind":"fifty_fifty"}}),false),{"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":"2025-01-06 08:00","actual_finish":null,"remaining_duration_hours":4,"assignments":[{"resource_id":"L","actual_units_hours":"3","remaining_units_hours":"5"}]},{"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"L","cost":{"currency":"CAD","amount":"10"}}],"schedule":true,"data_date":"2025-01-06 13:00","performance":{"operation":"save","baseline_id":baseline,"performance":[],"replace":false}})).unwrap();
    let staged = finance_network::stage(
        ProjectRevision {
            revision: 3,
            state: s.state().clone(),
        },
        &r,
)
.unwrap();
    let report = finance_network::report(&staged).unwrap();
    assert!(
        report.performance_unavailable.is_none(),
        "{:?}",
        report.performance_unavailable
);
    let p = report.performance.as_ref().unwrap();
    assert_eq!(
        p["resource_bac_pv"]["activities"]["rows"][0]["budget"]["amount"],
        "30"
);
    assert_eq!(
        p["resource_bac_pv"]["activities"]["rows"][0]["planned_value"]["amount"],
        "15"
);
    assert_eq!(
        p["resource_ev_pv"]["activities"]["earned_cost"]["rows"][0]["earned"]["amount"],
        "15"
);
    assert_eq!(
        p["resource_ac_by_frozen_wbs"][0]["subtree"]["total"]["amount"],
        "10"
);
    assert_eq!(
        json!(finance_network::report(&clean(&staged, 4)).unwrap()),
        json!(report)
);
    let stale = stage(
        &clean(&staged, 4),
        json!([save(
            json!({"kind":"sam_financial_calendar_v1","id":"FY","name":"Financial"}),
            false
)]),
)
.unwrap();
    assert!(
        finance_network::report(&stale)
.unwrap()
.performance
.is_none()
);
    assert_eq!(
        stale
.state()
.performance_inputs
.as_ref()
.unwrap()
.request
.performance[0]
.percent
.as_deref(),
        Some("50")
);
}
#[test]
fn opaque_finance_is_retained_and_unknown_techniques_refuse() {
    let s = base();
    let mut state = s.state().clone();
    state
.document
.finance
.push(json!({"kind":"future_finance_v2","payload":"preserve"}));
    let restored = Session::from_persisted_state(state.clone(), 1).unwrap();
    assert_eq!(json!(restored.state()), json!(state));
    assert!(finance_network::report(&restored).is_err());
    assert!(serde_json::from_value::<Request>(json!({"expected_revision":1,"changes":[save(json!({"kind":"sam_wbs_ev_technique_v1","wbs_id":"ROOT","technique":{"kind":"weighted_milestones"}}),false)]})).is_err());
}

#[test]
fn dd02_saved_wbs_techniques_project_exact_cost_and_labor_forecasts() {
    use sam_commands::{baseline_fields::{Cell, Subject, field_by_id}, baseline_network};
    use sam_domain::baselines::BaselineSlot;

    let mut s = base();
    for c in [
        json!({"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"12.5","remaining_units_hours":"12.5"}),
        json!({"command":"set_resource_price","resource_id":"L","price":{"currency":"CAD","amount":"2.4"}}),
    ] {
        command(&mut s, c);
    }
    s.schedule().unwrap();
    let s = clean(&s, 2);
    let assign = serde_json::from_value(json!({"expected_revision":2,"changes":[
        {"command":"capture","name":"Frozen"},
        {"command":"assign","slot":"project","selection":{"source":"captured"}},
        {"command":"assign","slot":"primary","selection":{"source":"captured"}}
    ]})).unwrap();
    let (preview, _) = baseline_network::preview(
        ProjectRevision { revision: 2, state: s.state().clone() }, &assign,
).unwrap();
    let state = preview.project.state;
    let baseline = state.baseline_assignments[&BaselineSlot::Project].clone();
    for (technique, earned_cost, expected_eac, earned_labor, expected_labor_eac, variance) in [
        ("fifty_fifty", "15", "40", "25/4", "31/2", "-3"),
        ("zero_hundred", "0", "70", "0", "28", "-31/2"),
    ] {
        let request: Request = serde_json::from_value(json!({
            "expected_revision":3, "schedule":true, "data_date":"2025-01-06 13:00",
            "changes":[
                save(json!({"kind":"sam_wbs_ev_technique_v1","wbs_id":"ROOT","technique":{"kind":technique},"etc":{"kind":"fixed","hundredths":200}}),false),
                save(json!({"kind":"sam_independent_etc_v1","scope":{"kind":"wbs","id":"ROOT"},"labor_hours":"9.5","cost":{"currency":"CAD","amount":"21"}}),false),
                {"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":"2025-01-06 08:00","actual_finish":null,"remaining_duration_hours":4,"assignments":[{"resource_id":"L","actual_units_hours":"3","remaining_units_hours":"5"}]},
                {"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"L","cost":{"currency":"CAD","amount":"10"}}
            ],
            "performance":{"operation":"save","baseline_id":baseline,"performance":[],"replace":false}
        })).unwrap();
        let staged = finance_network::stage(ProjectRevision { revision: 3, state: state.clone() }, &request).unwrap();
        let saved = clean(&staged, 4);
        let report = saved.baseline_fields(BaselineSlot::Project, None).unwrap();
        let activity = report.rows.iter().find(|r| r.subject == Subject::Activity && r.id == "A").unwrap();
        let wbs = report.rows.iter().find(|r| r.subject == Subject::Wbs && r.id == "ROOT").unwrap();
        let cell = |row: &sam_commands::baseline_fields::Row, id| json!(row.cell(field_by_id(id).unwrap()));

        assert!(matches!(activity.cell(field_by_id("dd02.planned_value_cost_activities").unwrap()),
            Some(Cell::Money(m)) if m.currency == "CAD" && m.amount == "15"));
        assert_eq!(cell(activity, "dd02.earned_value_cost"), json!({"type":"money","value":{"currency":"CAD","amount":earned_cost}}));
        assert_eq!(cell(activity, "dd02.estimate_at_completion_cost"), json!({"type":"money","value":{"currency":"CAD","amount":expected_eac}}));
        assert_eq!(cell(wbs, "dd02.earned_value_labor_units"), json!({"type":"exact","value":earned_labor}));
        assert_eq!(cell(wbs, "dd02.estimate_at_completion_labor_units"), json!({"type":"exact","value":expected_labor_eac}));
        assert_eq!(cell(wbs, "dd01.variance_at_completion_labor_units"), json!({"type":"exact","value":variance}));
        assert_eq!(cell(wbs, "dd02.independent_etc_labor_units"), json!({"type":"exact","value":"9.5"}));
        let eps = sam_commands::baseline_fields::Report::eps_row("ROOT-EPS", &[&report]).unwrap();
        assert_eq!(cell(&eps, "dd02.schedule_percent_complete_eps"), json!({"type":"exact","value":"50"}));

        let staged = stage(&saved, json!([save(json!({"kind":"sam_financial_calendar_v1","id":"FY","name":"Fiscal"}), false)])).unwrap();
        let stale = clean(&staged, 5).baseline_fields(BaselineSlot::Project, None).unwrap();
        let activity = stale.rows.iter().find(|r| r.subject == Subject::Activity && r.id == "A").unwrap();
        assert!(cell(activity, "dd02.earned_value_cost").is_null());
        assert!(cell(activity, "dd02.estimate_at_completion_cost").is_null());
        assert_eq!(cell(activity, "dd02.schedule_percent_complete_activities"), json!({"type":"exact","value":"50"}));
    }
}
