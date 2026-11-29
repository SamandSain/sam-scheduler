//! UI-03 read-only "in use" lists and weekly hours. These check SAM's own reference rules; the dialog
//! names and contents are from the standard help, to be confirmed by the interface inventory.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::in_use::{self, UseKind};
use sam_commands::{Session, new_document};
use sam_domain::calendars::CalendarType;
use sam_domain::finance::Record;
use serde_json::json;

fn session() -> Session {
    let mut s = Session::new(new_document("USE", "Uses", "2141-02-06 08:00").unwrap()).unwrap();
    reviewed_seed::run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":8}));
    reviewed_seed::run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"B","name":"Task","wbs":"ROOT","duration_hours":8}));
    s.schedule().unwrap();
    s
}

fn shift(a: &str, b: &str) -> [String; 2] {
    [a.into(), b.into()]
}

#[test]
fn calendar_uses_list_default_record_default_activities_and_based_calendars() {
    let mut doc = session().document().clone();
    let default_id = doc.input.calendar.id.clone();
    let mut g = doc.input.calendar.clone();
    g.id = "G".into();
    g.calendar_type = Some(CalendarType::Global);
    g.base_calendar_id = None;
    let mut p = g.clone();
    p.id = "P".into();
    p.calendar_type = Some(CalendarType::Project);
    p.base_calendar_id = Some("G".into());
    doc.input.additional_calendars = vec![g, p];
    doc.input.activities.iter_mut().find(|a| a.id == "B").unwrap().calendar = "P".into();
    let mut record = sam_domain::project_record::effective(&doc);
    record.defaults.calendar_id = Some("G".into());
    doc.project_record = Some(record);

    let uses = in_use::calendar(&doc, &default_id);
    assert_eq!(uses.iter().map(|u| u.kind).collect::<Vec<_>>(), vec![UseKind::ProjectDefault, UseKind::Activity]);
    assert_eq!(uses[1].id, "A");
    let g_uses = in_use::calendar(&doc, "G");
    assert_eq!(g_uses.iter().map(|u| (u.kind, u.id.as_str())).collect::<Vec<_>>(), vec![(UseKind::NewItemDefault, ""), (UseKind::BasedOn, "P")]);
    assert_eq!(in_use::calendar(&doc, "P").iter().map(|u| u.id.as_str()).collect::<Vec<_>>(), vec!["B"]);
    assert!(in_use::calendar(&doc, "NONE").is_empty());
    assert_eq!(in_use::summary(&[]), "Not in use");

    let rows = in_use::calendars_in_use(&doc);
    assert_eq!(rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec![default_id.as_str(), "G", "P"]);
    assert!(rows[0].project_default && rows[0].activities == 1);
    assert!(rows[1].new_activity_default && rows[1].based_on_it == 1 && rows[1].activities == 0);
    assert!(rows.iter().all(|r| r.in_use()));
}

#[test]
fn weekly_hours_apply_the_base_and_refuse_a_backwards_shift() {
    let mut doc = session().document().clone();
    let mut g = doc.input.calendar.clone();
    g.id = "G".into();
    g.calendar_type = Some(CalendarType::Global);
    g.base_calendar_id = None;
    g.working_weekdays = vec![1, 2, 3, 4, 5];
    g.work_intervals = vec![shift("08:00", "12:00"), shift("13:00", "17:00")];
    g.weekday_intervals = [(5, vec![shift("08:00", "12:00")])].into_iter().collect();
    let mut p = g.clone();
    p.id = "P".into();
    p.calendar_type = Some(CalendarType::Project);
    p.base_calendar_id = Some("G".into());
    p.working_weekdays = vec![6];
    p.work_intervals = vec![shift("09:00", "13:30")];
    p.weekday_intervals.clear();
    doc.input.additional_calendars = vec![g.clone(), p.clone()];

    let base = in_use::weekly_hours(&doc.input, &g).unwrap();
    assert_eq!(base.minutes, [480, 480, 480, 480, 240, 0, 0]);
    assert_eq!(in_use::hours_text(base.total_minutes()), "36");
    let derived = in_use::weekly_hours(&doc.input, &p).unwrap();
    assert_eq!(derived.minutes, [480, 480, 480, 480, 240, 270, 0]);
    assert_eq!(in_use::hours_text(derived.total_minutes()), "40.5");
    assert_eq!(in_use::hours_text(435), "7.25");

    let mut bad = g.clone();
    bad.work_intervals = vec![shift("17:00", "08:00")];
    assert!(in_use::weekly_hours(&doc.input, &bad).unwrap_err().contains("does not finish after it starts"));
}

#[test]
fn cost_account_uses_list_children_expenses_and_the_new_expense_default() {
    let mut s = session();
    for (id, parent) in [("C", None), ("CHILD", Some("C")), ("OTHER", None)] {
        reviewed_seed::run(
            &mut s,
            json!({"command":"save_cost_account","account":{"kind":"sam_cost_account_v1","id":id,"name":format!("{id} name"),"description":"","parent_id":parent},"replace":false}),
);
    }
    reviewed_seed::run(
        &mut s,
        json!({"command":"save_expense","expense":{"kind":"sam_activity_expense_v1","id":"E","activity_id":"A","name":"Permit","vendor":"","planned_units":"1","price_per_unit":{"currency":"CAD","amount":"4.00"},"actual_cost":null,"remaining_cost":null,"cost_account":{"kind":"account","id":"C"}},"replace":false}),
);
    let mut doc = s.document().clone();
    let mut record = sam_domain::project_record::effective(&doc);
    record.defaults.cost_account_id = Some("C".into());
    doc.project_record = Some(record);

    let uses = in_use::cost_account(&doc, "C").unwrap();
    assert_eq!(
        uses.iter().map(|u| (u.kind, u.id.as_str())).collect::<Vec<_>>(),
        vec![(UseKind::Child, "CHILD"), (UseKind::Expense, "E"), (UseKind::NewItemDefault, "")]
);
    assert_eq!(uses[1].line(), "Expense E (activity A)");
    assert!(in_use::cost_account(&doc, "OTHER").unwrap().is_empty());
    assert!(in_use::summary(&uses).contains("1 × Expense"));
}

#[test]
fn finance_record_uses_follow_sources_calendars_and_periods() {
    let records: Vec<Record> = [
        json!({"kind":"sam_funding_source_v1","id":"S","name":"State","parent_id":null}),
        json!({"kind":"sam_funding_source_v1","id":"S2","name":"Grant","parent_id":"S"}),
        json!({"kind":"sam_project_funding_v1","source_id":"S","amount":{"currency":"CAD","amount":"100.00"}}),
        json!({"kind":"sam_financial_calendar_v1","id":"FC","name":"Fiscal"}),
        json!({"kind":"sam_financial_period_v1","id":"P1","calendar_id":"FC","name":"Jan","start":"2141-01-01","end":"2141-01-31"}),
        json!({"kind":"sam_spending_plan_v1","id":"SP","scope":{"kind":"project"},"date":"2141-01-15","amount":{"currency":"CAD","amount":"5.00"},"period_id":"P1"}),
        json!({"kind":"sam_budget_spread_v1","scope":{"kind":"project"},"calendar_id":"FC","first_period":"P1","last_period":"P1"}),
    ]
.into_iter()
.map(|v| serde_json::from_value(v).unwrap())
.collect();

    let kinds = |key: &str| in_use::finance_record(&records, key).into_iter().map(|u| u.kind).collect::<Vec<_>>();
    assert_eq!(kinds("source:S"), vec![UseKind::Child, UseKind::Funding]);
    assert!(kinds("source:S2").is_empty());
    assert_eq!(kinds("calendar:FC"), vec![UseKind::Period, UseKind::BudgetSpread]);
    assert_eq!(kinds("period:P1"), vec![UseKind::Spending, UseKind::BudgetSpread]);
    assert!(kinds("budget:project").is_empty());
    assert_eq!(in_use::finance_record(&records, "source:S")[1].line(), "Project funding: 100.00 CAD");
}
