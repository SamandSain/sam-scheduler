//! UI-03 part 2: delete with replacement and merge. Each test checks that the plan lists every reference
//! that will move, that the one command moves them and deletes the record (one undo step on the desktop, one staged
//! state on the reviewed resource route the CLI and the server share), and that a stale revision or a plan that no
//! longer matches writes nothing. The rules are SAM's own; the dialogs are from the standard help, to be confirmed by the
use sam_commands::{
    Command, ReviewRoute, Session,
    in_use::UseKind,
    lan::ProjectRevision,
    new_document, privilege_checks, replacement,
    resource_network::{self, Request},
};
use sam_domain::{
    calendars::CalendarType,
    resource_details::{self, Record},
    workspace::{LocalResource, ResourceType},
};
use serde_json::{Value, json};

fn stage(s: &Session, changes: Value) -> Result<Session, String> {
    stage_at(s, s.revision(), changes)
}
fn stage_at(s: &Session, expected: i64, changes: Value) -> Result<Session, String> {
    let r: Request = serde_json::from_value(json!({"expected_revision":expected,"changes":changes,"schedule":false})).unwrap();
    resource_network::stage(ProjectRevision { revision: s.revision(), state: s.state().clone() }, &r)
}
fn detail(record: Value) -> Value {
    json!({"command":"edit_resource_details","edit":{"operation":"save","record":record,"replace":false}})
}
fn base() -> Session {
    let mut s = Session::new(new_document("REPL", "Replacement", "2025-01-06 08:00").unwrap()).unwrap();
    for id in ["A", "B"] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: id.into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    }
    stage(
        &s,
        json!([
            {"command":"set_activity_work_type","activity_id":"A","activity_type":"task_dependent","duration_type":"fixed_duration"},
            {"command":"set_activity_work_type","activity_id":"B","activity_type":"task_dependent","duration_type":"fixed_duration"},
            {"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"},
            {"command":"add_resource","id":"K","name":"Crew","resource_type":"labor"},
            {"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"8","remaining_units_hours":"8"}
        ]),
)
.unwrap()
}
fn resource(id: &str, calendar: Option<&str>) -> LocalResource {
    LocalResource {
        contact: None,
        dated_capacities: vec![],
        capacity_units_per_hour: None,
        flat_price_per_hour: None,
        dated_prices: vec![],
        overtime_factor: None,
        shift: None,
        parent_id: None,
        id: id.into(),
        name: id.into(),
        resource_type: ResourceType::Labor,
        calendar_id: calendar.map(str::to_string),
        active: None,
        mspdi_rates: None,
        notes: None,
    }
}

/// Calendar G (Global) is used by activity B, resource R, calendar P (based on G) and the project's default for new
/// activities. X (Global) is the replacement.
fn calendar_session() -> Session {
    let mut s = Session::new(new_document("CAL", "Calendars", "2025-01-06 08:00").unwrap()).unwrap();
    s.execute(Command::UpsertActivity { previous_id: None, id: "B".into(), name: "B".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    let mut doc = s.document().clone();
    let mut g = doc.input.calendar.clone();
    g.id = "G".into();
    g.calendar_type = Some(CalendarType::Global);
    g.base_calendar_id = None;
    let mut x = g.clone();
    x.id = "X".into();
    let mut p = g.clone();
    p.id = "P".into();
    p.calendar_type = Some(CalendarType::Project);
    p.base_calendar_id = Some("G".into());
    doc.input.additional_calendars = vec![g, x, p];
    doc.input.activities.iter_mut().find(|a| a.id == "B").unwrap().calendar = "G".into();
    doc.resource_directory.push(resource("R", Some("G")));
    let mut record = sam_domain::project_record::effective(&doc);
    record.defaults.calendar_id = Some("G".into());
    doc.project_record = Some(record);
    Session::new(doc).unwrap()
}

fn replace_calendar(resource_ids: &[&str]) -> Command {
    Command::ReplaceCalendar { id: "G".into(), replacement: "X".into(), resource_ids: resource_ids.iter().map(|r| r.to_string()).collect() }
}

#[test]
fn calendar_plan_lists_every_use_and_review_moves_them_then_deletes_in_one_undo_step() {
    let mut s = calendar_session();
    let plan = replacement::calendar(s.document(), "G", "X").unwrap();
    let kinds: Vec<_> = plan.moves.iter().map(|u| u.kind).collect();
    assert_eq!(kinds, vec![UseKind::NewItemDefault, UseKind::Activity, UseKind::Resource, UseKind::BasedOn]);
    assert_eq!(plan.resource_ids, vec!["R".to_string()]);
    assert!(plan.lines().iter().all(|l| l.starts_with("Moves: ")));
    // The project's own default calendar and a calendar based on the deleted one are refused as replacements.
    let default = s.document().input.calendar.id.clone();
    assert!(replacement::calendar(s.document(), &default, "X").is_err());
    assert!(replacement::calendar(s.document(), "G", "P").is_err());

    // Desktop: the change is always reviewed first, and the Preview leaves the working copy unchanged.
    let ReviewRoute::Review(preview) = s.route_for_review(replace_calendar(&["R"])).unwrap() else { panic!("must be reviewed") };
    assert!(!preview.lines().is_empty());
    assert!(s.document().input.calendar_by_id("G").is_some());
    s.apply_review_preview(preview).unwrap();
    let doc = s.document();
    assert!(doc.input.calendar_by_id("G").is_none());
    assert!(doc.input.activities.iter().all(|a| a.calendar != "G"));
    assert_eq!(doc.resource_directory.iter().find(|r| r.id == "R").unwrap().calendar_id.as_deref(), Some("X"));
    assert_eq!(doc.input.calendar_by_id("P").unwrap().base_calendar_id.as_deref(), Some("X"));
    assert_eq!(doc.project_record.as_ref().unwrap().defaults.calendar_id.as_deref(), Some("X"));
    // One undo step restores everything.
    assert!(s.undo());
    assert!(s.document().input.calendar_by_id("G").is_some());
    assert_eq!(s.document().resource_directory.iter().find(|r| r.id == "R").unwrap().calendar_id.as_deref(), Some("G"));
}

#[test]
fn calendar_replacement_writes_nothing_on_a_mismatch_or_a_stale_preview() {
    let mut s = calendar_session();
    let before = serde_json::to_value(s.state()).unwrap();
    // The resources it was shown with no longer match: refused before anything is staged.
    let error = s.route_for_review(replace_calendar(&[])).err().unwrap();
    assert!(error.contains("no longer the ones"), "{error}");
    assert_eq!(serde_json::to_value(s.state()).unwrap(), before);
    // A Preview made before another change is stale and applies nothing.
    let ReviewRoute::Review(preview) = s.route_for_review(replace_calendar(&["R"])).unwrap() else { panic!("must be reviewed") };
    s.execute(Command::UpsertActivity { previous_id: None, id: "Z".into(), name: "Z".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    let changed = serde_json::to_value(s.state()).unwrap();
    assert!(s.apply_review_preview(preview).is_err());
    assert_eq!(serde_json::to_value(s.state()).unwrap(), changed);
    assert!(s.document().input.calendar_by_id("G").is_some());
    // A generic route cannot run it without review.
    let mut generic = Session::from_persisted_state(s.state().clone(), 1).unwrap();
    assert!(generic.execute(replace_calendar(&["R"])).is_err());
}

fn cost_session() -> Session {
    let account = |id: &str, parent: Option<&str>| {
        json!({"command":"save_cost_account","account":{"kind":"sam_cost_account_v1","id":id,"name":id,"description":"","parent_id":parent},"replace":false})
    };
    stage(
        &base(),
        json!([
            account("C", None), account("CHILD", Some("C")), account("X", None),
            {"command":"save_expense","expense":{"kind":"sam_activity_expense_v1","id":"E","activity_id":"A","name":"Permit","vendor":"","planned_units":"1","price_per_unit":{"currency":"CAD","amount":"4.00"},"actual_cost":null,"remaining_cost":null,"cost_account":{"kind":"account","id":"C"}},"replace":false},
            {"command":"set_resource_cost_account","activity_id":"A","resource_id":"L","account_id":"C"}
        ]),
)
.unwrap()
}

#[test]
fn cost_account_replacement_moves_expenses_and_links_on_the_resource_route() {
    let s = cost_session();
    // An account with a child is refused until the child moves.
    assert!(replacement::cost_account(s.document(), "C", "X").unwrap_err().contains("child"));
    let s = stage(&s, json!([{"command":"remove_cost_account","id":"CHILD"}])).unwrap();
    let plan = replacement::cost_account(s.document(), "C", "X").unwrap();
    assert_eq!(plan.moves.iter().map(|u| u.kind).collect::<Vec<_>>(), vec![UseKind::Expense, UseKind::Assignment]);
    assert_eq!(plan.resource_ids, vec!["L".to_string()]);
    let change = json!({"command":"replace_cost_account","id":"C","replacement":"X","resource_ids":["L"]});
    let request: Request = serde_json::from_value(json!({"expected_revision":s.revision(),"changes":[change.clone()]})).unwrap();
    assert!(privilege_checks::touched_resources(&request.changes).contains(&"L".to_string()));

    let staged = stage(&s, json!([change.clone()])).unwrap();
    let doc = staged.document();
    assert!(sam_domain::cost_accounts::recognized_rows(doc).unwrap().iter().all(|a| a.id != "C"));
    assert_eq!(doc.activity_expenses[0]["cost_account"], json!({"kind":"account","id":"X"}));
    assert_eq!(doc.resource_cost_accounts[0]["account_id"], "X");
    // Stale revision and a plan mismatch both refuse; the source session is untouched.
    assert!(stage_at(&s, s.revision() + 1, json!([change])).err().unwrap().contains("Revision conflict"));
    assert!(stage(&s, json!([{"command":"replace_cost_account","id":"C","replacement":"X","resource_ids":[]}])).is_err());
    assert!(sam_domain::cost_accounts::recognized_rows(s.document()).unwrap().iter().any(|a| a.id == "C"));
}

#[test]
fn funding_source_replacement_moves_the_funding_row_and_refuses_two_rows() {
    let finance = |record: Value| json!({"command":"edit_finance","edit":{"operation":"save","replace":false,"record":record}});
    let s = stage(
        &base(),
        json!([
            finance(json!({"kind":"sam_funding_source_v1","id":"S","name":"State","parent_id":null})),
            finance(json!({"kind":"sam_funding_source_v1","id":"T","name":"Trust","parent_id":null})),
            finance(json!({"kind":"sam_project_funding_v1","source_id":"S","amount":{"currency":"CAD","amount":"100.00"}}))
        ]),
)
.unwrap();
    let plan = replacement::funding_source(s.document(), "S", "T").unwrap();
    assert_eq!(plan.moves.iter().map(|u| u.kind).collect::<Vec<_>>(), vec![UseKind::Funding]);
    let staged = stage(&s, json!([{"command":"replace_funding_source","id":"S","replacement":"T"}])).unwrap();
    let rows = sam_domain::finance::read(staged.document()).unwrap();
    assert!(!rows.iter().any(|r| matches!(r, sam_domain::finance::Record::Source { id, .. } if id == "S")));
    assert!(rows.iter().any(|r| matches!(r, sam_domain::finance::Record::Funding { source_id, .. } if source_id == "T")));
    // When the replacement already funds the project the amounts are not combined silently.
    let both = stage(&s, json!([finance(json!({"kind":"sam_project_funding_v1","source_id":"T","amount":{"currency":"CAD","amount":"5.00"}}))])).unwrap();
    assert!(replacement::funding_source(both.document(), "S", "T").unwrap_err().contains("already funds"));
    assert!(stage(&both, json!([{"command":"replace_funding_source","id":"S","replacement":"T"}])).is_err());
}

fn role_session() -> Session {
    stage(
        &base(),
        json!([
            detail(json!({"kind":"sam_resource_role_v1","id":"W","name":"Welder"})),
            detail(json!({"kind":"sam_resource_role_v1","id":"X","name":"Fitter"})),
            detail(json!({"kind":"sam_resource_proficiency_v1","resource_id":"L","role_id":"W","proficiency":"master"})),
            detail(json!({"kind":"sam_resource_primary_role_v1","resource_id":"L","role_id":"W"})),
            detail(json!({"kind":"sam_resource_proficiency_v1","resource_id":"K","role_id":"W","proficiency":"skilled"})),
            detail(json!({"kind":"sam_resource_proficiency_v1","resource_id":"K","role_id":"X","proficiency":"expert"})),
            detail(json!({"kind":"sam_resource_role_assignment_v1","activity_id":"A","role_id":"W","resource_id":"L","minimum_proficiency":"skilled"})),
            detail(json!({"kind":"sam_role_demand_v1","activity_id":"B","role_id":"W","planned_hours":"6","remaining_hours":"6"})),
            detail(json!({"kind":"sam_role_rates_v1","role_id":"W","rates":[{"effective":"2025-01-01 00:00","price_per_hour":{"currency":"CAD","amount":"50.00"}}]}))
        ]),
)
.unwrap()
}

#[test]
fn role_replacement_moves_qualifications_links_and_demands_and_deletes_the_rates() {
    let s = role_session();
    let plan = replacement::role(s.document(), "W", "X").unwrap();
    let moved: Vec<_> = plan.moves.iter().map(|u| (u.kind, u.id.as_str())).collect();
    assert!(moved.contains(&(UseKind::Qualification, "L")));
    assert!(moved.contains(&(UseKind::PrimaryRole, "L")));
    assert!(moved.contains(&(UseKind::RoleLink, "A")));
    assert!(moved.contains(&(UseKind::RoleDemand, "B")));
    let removed: Vec<_> = plan.removed.iter().map(|u| (u.kind, u.id.as_str())).collect();
    // K already holds X, so its W qualification goes and its own X proficiency stays.
    assert!(removed.contains(&(UseKind::Qualification, "K")));
    assert!(removed.contains(&(UseKind::RoleRates, "W")));
    assert_eq!(plan.resource_ids, vec!["K".to_string(), "L".to_string()]);

    let staged = stage(&s, json!([{"command":"replace_role","id":"W","replacement":"X","resource_ids":["K","L"]}])).unwrap();
    let rows = resource_details::read(staged.document()).unwrap();
    assert!(!rows.iter().any(|r| matches!(r, Record::Role { id, .. } if id == "W")));
    assert!(!rows.iter().any(|r| matches!(r, Record::RoleRates { role_id, .. } if role_id == "W")));
    assert!(rows.iter().any(|r| matches!(r, Record::Qualification { resource_id, role_id, proficiency } if resource_id == "L" && role_id == "X" && *proficiency == resource_details::Proficiency::Master)));
    assert!(rows.iter().any(|r| matches!(r, Record::Qualification { resource_id, role_id, proficiency } if resource_id == "K" && role_id == "X" && *proficiency == resource_details::Proficiency::Expert)));
    assert!(rows.iter().any(|r| matches!(r, Record::PrimaryRole { resource_id, role_id } if resource_id == "L" && role_id == "X")));
    assert!(rows.iter().any(|r| matches!(r, Record::RoleAssignment { activity_id, role_id, .. } if activity_id == "A" && role_id == "X")));
    assert!(rows.iter().any(|r| matches!(r, Record::RoleDemand { activity_id, role_id, .. } if activity_id == "B" && role_id == "X")));
    // A plan mismatch and a stale revision write nothing.
    assert!(stage(&s, json!([{"command":"replace_role","id":"W","replacement":"X","resource_ids":["L"]}])).is_err());
    assert!(stage_at(&s, s.revision() - 1, json!([{"command":"replace_role","id":"W","replacement":"X","resource_ids":["K","L"]}])).is_err());
}

#[test]
fn an_activity_role_swaps_one_demand_and_needs_a_qualified_resource_for_a_link() {
    let s = role_session();
    let plan = replacement::activity_role(s.document(), "B", "W", "X").unwrap();
    assert_eq!(plan.moves.iter().map(|u| u.kind).collect::<Vec<_>>(), vec![UseKind::RoleDemand]);
    assert!(plan.resource_ids.is_empty());
    let staged = stage(&s, json!([{"command":"replace_activity_role","activity_id":"B","role_id":"W","replacement":"X","resource_ids":[]}])).unwrap();
    let rows = resource_details::read(staged.document()).unwrap();
    assert!(rows.iter().any(|r| matches!(r, Record::RoleDemand { activity_id, role_id, .. } if activity_id == "B" && role_id == "X")));
    // L fills W on A but does not hold X.
    assert!(replacement::activity_role(s.document(), "A", "W", "X").unwrap_err().contains("does not hold"));
}

#[test]
fn a_resource_merge_moves_assignments_links_and_roles_and_refuses_unsettled_cases() {
    let s = stage(
        &role_session(),
        json!([
            {"command":"save_cost_account","account":{"kind":"sam_cost_account_v1","id":"C","name":"C","description":"","parent_id":null},"replace":false},
            {"command":"set_resource_cost_account","activity_id":"A","resource_id":"L","account_id":"C"},
            {"command":"add_resource","id":"N","name":"Plant","resource_type":"nonlabor"}
        ]),
)
.unwrap();
    let plan = replacement::resource(s.document(), "L", "K").unwrap();
    let moved: Vec<_> = plan.moves.iter().map(|u| (u.kind, u.id.as_str())).collect();
    assert!(moved.contains(&(UseKind::Assignment, "A")));
    assert!(moved.contains(&(UseKind::RoleLink, "A")));
    assert!(plan.removed.iter().any(|u| u.kind == UseKind::PrimaryRole));
    // K already holds W: L's W qualification is deleted, K's own proficiency stays.
    assert!(plan.removed.iter().any(|u| u.kind == UseKind::Qualification && u.id == "W"));
    assert_eq!(plan.resource_ids, vec!["K".to_string(), "L".to_string()]);
    assert!(replacement::resource(s.document(), "L", "N").unwrap_err().contains("same type"));

    let change = json!({"command":"merge_resource","from_resource_id":"L","to_resource_id":"K"});
    let staged = stage(&s, json!([change.clone()])).unwrap();
    let doc = staged.document();
    assert!(doc.resource_directory.iter().all(|r| r.id != "L"));
    let a = doc.input.activities.iter().find(|a| a.id == "A").unwrap();
    assert!(a.resources.iter().any(|v| v["resource_id"] == "K") && a.resources.iter().all(|v| v["resource_id"] != "L"));
    assert_eq!(doc.resource_cost_accounts[0]["resource_id"], "K");
    let rows = resource_details::read(doc).unwrap();
    assert!(rows.iter().all(|r| r.resource() != Some("L")));
    assert!(rows.iter().any(|r| matches!(r, Record::RoleAssignment { activity_id, resource_id, .. } if activity_id == "A" && resource_id == "K")));
    assert!(stage_at(&s, s.revision() + 1, json!([change])).is_err());

    // An activity that has both resources is refused rather than combined.
    let both = stage(&s, json!([{"command":"add_resource_assignment","activity_id":"A","resource_id":"K","planned_units_hours":"4","remaining_units_hours":"4"}])).unwrap();
    assert!(replacement::resource(both.document(), "L", "K").unwrap_err().contains("both"));
}

/// UI-03 Link to Default Global Calendar (gap audit item 12): the one-click replacement is the retained source's
/// default Global calendar, only when the project holds it as a Global calendar; SAM's own projects have none.
#[test]
fn link_to_default_global_calendar_selects_the_source_default_global_calendar() {
    use sam_domain::{calendars::CalendarType, workspace::XerSource};
    let mut doc = sam_commands::new_document("LDG", "Default global", "2025-01-06 08:00").unwrap();
    assert_eq!(sam_commands::replacement::default_global_calendar(&doc), None, "a SAM project has no default global calendar");
    let mut global = doc.input.calendar.clone();
    global.id = "5".into();
    global.calendar_type = Some(CalendarType::Global);
    doc.input.additional_calendars.push(global);
    let source = |rows: &str| {
        let bytes = format!("ERMHDR\t22.12\n%T\tCALENDAR\n%F\tclndr_id\tdefault_flag\tclndr_type\n{rows}%E\n").into_bytes();
        Some(XerSource { sha256: sam_domain::sha256(&bytes), encoding: "utf8".into(), bytes })
    };
    doc.source_xer = source("%R\t5\tY\tCA_Base\n%R\t6\tN\tCA_Base\n");
    assert_eq!(sam_commands::replacement::default_global_calendar(&doc).as_deref(), Some("5"));
    doc.source_xer = source("%R\t9\tY\tCA_Base\n");
    assert_eq!(sam_commands::replacement::default_global_calendar(&doc), None, "a default the project does not hold is not offered");
    // A Microsoft Project or SDEF import keeps SAM's typed projection (the SAMMSP table), not a file: no global
    // calendar link is offered even when its projected CALENDAR table marks one CA_Base default.
    let projection = |rows: &str| {
        let bytes = format!("ERMHDR\t22.12\r\n%T\tSAMMSP\r\n%F\tsource\r\n%R\tmpx\r\n%T\tCALENDAR\r\n%F\tclndr_id\tdefault_flag\tclndr_type\r\n{rows}%E\r\n").into_bytes();
        Some(XerSource { sha256: sam_domain::sha256(&bytes), encoding: "utf8".into(), bytes })
    };
    doc.source_xer = projection("%R\t5\tY\tCA_Base\r\n");
    assert!(!doc.has_compat_source());
    assert_eq!(sam_commands::replacement::default_global_calendar(&doc), None, "an MSP projection has no source global calendar link");
}
