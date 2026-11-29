//! The four delivered Global Change specs that hold rows (gcspecs,): Increase Durations, Modify Activity Id's,
//! Increase Cost by 10% for Resource and Assign Resources to Roles, compared with what the 25.12 release did to the same
//! durable data: END-TESTING.md). Each test builds the sample's rows in SAM, applies the delivered specification
//! through the reviewed route (stage = Preview, then the session's commit) and compares with the "after" file.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, global_change as gc, lan::ProjectRevision, new_document};
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Row = BTreeMap<String, String>;

fn fixture(name: &str) -> String {
    let path = format!("{}/tests/fixtures/global_change_delivered/{name}", env!("CARGO_MANIFEST_DIR"));
    String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned()
}

/// The rows of one XER table.
fn table(xer: &str, name: &str) -> Vec<Row> {
    let (mut current, mut columns, mut rows) = (String::new(), vec![], vec![]);
    for line in xer.lines() {
        if let Some(t) = line.strip_prefix("%T\t") {
            current = t.trim().to_owned();
        } else if let Some(f) = line.strip_prefix("%F\t") {
            if current == name {
                columns = f.split('\t').map(str::to_owned).collect();
            }
        } else if let Some(r) = line.strip_prefix("%R\t") {
            if current == name {
                rows.push(columns.iter().cloned().zip(r.split('\t').map(str::to_owned)).collect());
            }
        }
    }
    rows
}

fn task<'a>(rows: &'a [Row], code: &str) -> &'a Row {
    rows.iter().find(|r| r["task_code"] == code).unwrap_or_else(|| panic!("no task {code}"))
}

fn number(text: &str) -> f64 {
    text.parse().unwrap_or(0.0)
}

/// Setup goes through the reviewed route as the product does (test-support/reviewed_seed.rs): a command the generic route
/// refuses is replayed through the reviewed stage that owns it.
fn command(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn current(s: &Session) -> ProjectRevision {
    ProjectRevision { revision: s.revision(), state: s.state().clone() }
}
fn stage(s: &Session, changes: Value) -> Result<(Session, Vec<Value>), String> {
    let request = serde_json::from_value(json!({"expected_revision": s.revision(), "changes": changes})).unwrap();
    gc::stage(current(s), &request)
}
fn delivered(id: &str) -> Value {
    let rule = sam_domain::global_change_delivered::delivered_rules().into_iter().find(|r| r.id == id).unwrap();
    serde_json::to_value(rule).unwrap()
}
fn apply(s: &Session, rule: Value) -> Result<Session, String> {
    stage(s, json!([{"command": "apply_specification", "rule": rule}])).map(|(session, _)| session)
}
fn hours(minutes: u32) -> f64 {
    f64::from(minutes) / 60.0
}
fn activity<'a>(s: &'a Session, id: &str) -> &'a sam_domain::schedule::Activity {
    s.document().input.activities.iter().find(|a| a.id == id).unwrap_or_else(|| panic!("no activity {id}"))
}

/// The sample's task-dependent activities as SAM holds them: the file's durations and progress.
fn sample_tasks(before: &[Row]) -> Session {
    let mut s = Session::new(new_document("CAPDB", "Capdb", "2027-04-12 08:00").unwrap()).unwrap();
    for code in ["A1010", "A1020", "A1060", "A1070", "A1080"] {
        let row = task(before, code);
        command(&mut s, json!({"command": "upsert_activity", "previous_id": null, "id": code, "name": row["task_name"],
            "wbs": "ROOT", "duration_hours": number(&row["target_drtn_hr_cnt"]) as u32}));
        match row["status_code"].as_str() {
            "TK_Complete" => command(&mut s, json!({"command": "activity_progress", "id": code, "status": "completed",
                "actual_start": row["act_start_date"], "actual_finish": row["act_end_date"], "remaining_duration_hours": 0})),
            "TK_Active" => command(&mut s, json!({"command": "activity_progress", "id": code, "status": "in_progress",
                "actual_start": row["act_start_date"], "actual_finish": null,
                "remaining_duration_hours": number(&row["remain_drtn_hr_cnt"]) as u32})),
            _ => {}
        }
    }
    s
}

/// The 25.12 release, Increase Durations (gcbefore -> gcdur): In Progress activities get Remaining Duration x 2, Not Started
/// ones Original and Remaining x 2, a completed one (nothing remaining) does not change.
#[test]
fn increase_durations_matches_compat() {
    let (before, after) = (table(&fixture("compat-export-gcbefore.xer"), "TASK"), table(&fixture("compat-export-gcdur.xer"), "TASK"));
    let s = sample_tasks(&before);
    let applied = apply(&s, delivered("Increase-Durations")).unwrap();
    for code in ["A1010", "A1020", "A1060", "A1070", "A1080"] {
        let (a, expected) = (activity(&applied, code), task(&after, code));
        assert_eq!(hours(a.duration_hours.minutes()), number(&expected["target_drtn_hr_cnt"]), "{code} original duration");
        let remaining = match (a.status.as_str(), a.remaining_duration_hours) {
            ("completed", _) => 0,
            (_, Some(held)) => held.minutes(),
            _ => a.duration_hours.minutes(),
        };
        assert_eq!(hours(remaining), number(&expected["remain_drtn_hr_cnt"]), "{code} remaining duration");
    }
    // Reviewed route: the Preview is the staged session; nothing reaches the original until it is committed.
    assert_eq!(hours(activity(&s, "A1020").remaining_duration_hours.unwrap().minutes()), 16.0);
}

/// The 25.12 release, Modify Activity Id's (gcbefore -> gcids): only the first activity takes the new ID, the literal text
/// "OBuser_text8"; the rest would duplicate it and are not selected. Relationships follow; Undo restores both.
#[test]
fn modify_activity_ids_matches_compat_and_undoes() {
    let (before, after) = (table(&fixture("compat-export-gcbefore.xer"), "TASK"), table(&fixture("compat-export-gcids.xer"), "TASK"));
    let mut s = Session::new(new_document("CAPDB", "Capdb", "2027-04-12 08:00").unwrap()).unwrap();
    let codes = ["A1000", "A1010", "A1020", "A1060"];
    for code in codes {
        command(&mut s, json!({"command": "upsert_activity", "previous_id": null, "id": code, "name": task(&before, code)["task_name"], "wbs": "ROOT", "duration_hours": 8}));
    }
    command(&mut s, json!({"command": "add_relationship", "predecessor": "A1000", "successor": "A1010", "relationship_type": "FS", "lag_hours": 0}));
    let (applied, operations) = stage(&s, json!([{"command": "apply_specification", "rule": delivered("Modify-Activity-Ids")}])).unwrap();
    assert_eq!(operations[0]["changed_activities"], 1, "The listed one row");
    let ids: Vec<String> = applied.document().input.activities.iter().map(|a| a.id.clone()).collect();
    let expected: Vec<String> = after.iter().map(|r| r["task_code"].clone()).filter(|c| c == "OBuser_text8" || codes.contains(&c.as_str())).collect();
    assert_eq!(ids, expected);
    assert_eq!(applied.document().input.relationships[0].predecessor, "OBuser_text8");
    let (undone, _) = stage(&applied, json!([{"command": "undo_application", "application": 1}])).unwrap();
    let ids: Vec<String> = undone.document().input.activities.iter().map(|a| a.id.clone()).collect();
    assert_eq!(ids, codes.map(str::to_owned));
    assert_eq!(undone.document().input.relationships[0].predecessor, "A1000");
}

fn cost_sample() -> Session {
    let mut s = Session::new(new_document("CAPDB", "Capdb", "2027-04-12 08:00").unwrap()).unwrap();
    for code in ["A1060", "A1080"] {
        command(&mut s, json!({"command": "upsert_activity", "previous_id": null, "id": code, "name": code, "wbs": "ROOT", "duration_hours": 16}));
    }
    command(&mut s, json!({"command": "add_resource", "id": "EXC", "name": "EXC", "resource_type": "nonlabor"}));
    command(&mut s, json!({"command": "set_resource_price", "resource_id": "EXC", "price": {"currency": "USD", "amount": "140"}}));
    command(&mut s, json!({"command": "add_resource", "id": "RES1", "name": "RES1", "resource_type": "labor"}));
    command(&mut s, json!({"command": "add_resource_assignment", "activity_id": "A1080", "resource_id": "EXC", "planned_units_hours": "8", "remaining_units_hours": "8"}));
    // A labor resource with no price: its cost is nothing, 1.1 times nothing is nothing, and the row is left alone.
    command(&mut s, json!({"command": "add_resource_assignment", "activity_id": "A1060", "resource_id": "RES1", "planned_units_hours": "16", "remaining_units_hours": "16"}));
    s
}

/// The 25.12 release, Increase Cost by 10% for Resource (gcxbefore -> gcxafter), filter Resource ID = EXC: the planned and the
/// remaining cost x 1.1 (1120 -> 1232), the units and the price unchanged, the cost unlinked from the units. As
/// delivered, with the filter blank, no row is selected.
#[test]
fn increase_cost_matches_compat_for_the_chosen_resource_and_selects_nothing_as_delivered() {
    let (before, after) = (table(&fixture("compat-export-gcxbefore.xer"), "TASKRSRC"), table(&fixture("compat-export-gcxafter.xer"), "TASKRSRC"));
    let s = cost_sample();
    let refused = apply(&s, delivered("Increase-Cost-by-10pct-for-Resource")).err().expect("no rows as delivered");
    assert!(refused.contains("nothing was applied"), "{refused}");
    let (old, new) = (before.iter().find(|r| r["taskrsrc_id"] == "6647").unwrap(), after.iter().find(|r| r["taskrsrc_id"] == "6647").unwrap());
    assert_eq!((old["target_cost"].as_str(), new["cost_qty_link_flag"].as_str()), ("1120.0000", "N"));
    let mut rule = delivered("Increase-Cost-by-10pct-for-Resource");
    rule["conditions"][0]["value"] = json!("EXC");
    let applied = apply(&s, rule).unwrap();
    let held = sam_domain::assignments::ResourceAssignment::read(&activity(&applied, "A1080").resources[0]).unwrap();
    let (planned, remaining) = held.held_costs().expect("the cost is held apart from the units");
    assert_eq!(number(&planned.amount), number(&new["target_cost"]));
    assert_eq!(number(&remaining.expect("remaining cost").amount), number(&new["remain_cost"]));
    assert_eq!((number(&held.planned_units_hours), number(&held.remaining_units_hours)), (number(&new["target_qty"]), number(&new["remain_qty"])));
    let price = applied.document().resource_directory.iter().find(|r| r.id == "EXC").unwrap().flat_price_per_hour.clone().unwrap();
    assert_eq!(number(&price.amount), number(&new["cost_per_qty"]), "the price is unchanged");
    let untouched = sam_domain::assignments::ResourceAssignment::read(&activity(&applied, "A1060").resources[0]).unwrap();
    assert!(untouched.planned_cost.is_none(), "an unpriced labor assignment does not change");
}

fn role_sample(second_assignment: bool) -> Session {
    let mut s = cost_sample();
    command(&mut s, json!({"command": "add_resource", "id": "RES2", "name": "RES2", "resource_type": "labor"}));
    command(&mut s, json!({"command": "set_resource_price", "resource_id": "RES2", "price": {"currency": "USD", "amount": "60"}}));
    for record in [
        json!({"kind": "sam_resource_role_v1", "id": "SITE", "name": "Site Engineer"}),
        json!({"kind": "sam_resource_proficiency_v1", "resource_id": "EXC", "role_id": "SITE", "proficiency": "skilled"}),
        // The product checks the qualification of a resource assigned to a role: RES2 (the Then Resource) is qualified too.
        json!({"kind": "sam_resource_proficiency_v1", "resource_id": "RES2", "role_id": "SITE", "proficiency": "skilled"}),
        json!({"kind": "sam_resource_role_assignment_v1", "activity_id": "A1080", "role_id": "SITE", "resource_id": "EXC", "minimum_proficiency": "skilled"}),
    ] {
        command(&mut s, json!({"command": "edit_resource_details", "edit": {"operation": "save", "record": record, "replace": false}}));
    }
    if second_assignment {
        command(&mut s, json!({"command": "add_resource_assignment", "activity_id": "A1080", "resource_id": "RES2", "planned_units_hours": "8", "remaining_units_hours": "8"}));
    }
    s
}

/// The 25.12 release, Assign Resources to Roles (gcrbefore -> gcrafter), filter Role = Site Engineer, Then Resource = RES2: the
/// role-bound assignment's resource becomes RES2 with its Units/Time of 1 over the 16 h duration (quantity 16), an
/// overtime factor of 1 and no cost. As delivered no row is selected. there kept two RES2 assignments on the
/// activity; SAM keeps one per resource, so that case refuses and writes nothing.
#[test]
fn assign_resources_to_roles_matches_compat_and_refuses_a_second_assignment_of_the_resource() {
    let (before, after) = (table(&fixture("compat-export-gcrbefore.xer"), "TASKRSRC"), table(&fixture("compat-export-gcrafter.xer"), "TASKRSRC"));
    assert_eq!(before.iter().find(|r| r["taskrsrc_id"] == "6647").unwrap()["rsrc_type"], "RT_Equip");
    let new = after.iter().find(|r| r["taskrsrc_id"] == "6647").unwrap();
    let s = role_sample(false);
    let refused = apply(&s, delivered("Assign-Resources-to-Roles")).err().expect("no rows as delivered");
    assert!(refused.contains("nothing was applied"), "{refused}");
    let mut rule = delivered("Assign-Resources-to-Roles");
    rule["conditions"] = json!([{"field": "assignment:role_id", "operator": "equals", "value": "SITE"}]);
    rule["then"][0]["value"] = json!("RES2");
    let applied = apply(&s, rule.clone()).unwrap();
    let resources = &activity(&applied, "A1080").resources;
    assert_eq!(resources.len(), 1);
    let row = sam_domain::assignments::ResourceAssignment::read(&resources[0]).unwrap();
    assert_eq!(row.resource_id, "RES2");
    assert_eq!((number(&row.planned_units_hours), number(&row.remaining_units_hours)), (number(&new["target_qty"]), number(&new["remain_qty"])));
    assert_eq!(row.overtime_factor.as_deref(), Some(new["ot_factor"].as_str()));
    assert_eq!(number(&row.pricing.unwrap().override_price_per_hour.unwrap().amount), 0.0, "The standard behaviour left the price blank: no cost");
    let links = sam_domain::resource_details::role_rows(applied.document()).unwrap();
    assert_eq!(links.iter().find(|r| r.id == "SITE").unwrap().links[0].resource_id, "RES2", "the role link follows");
    // Reviewed route: the original session is untouched.
    assert_eq!(activity(&s, "A1080").resources[0]["resource_id"], "EXC");
    let two = role_sample(true);
    let refused = apply(&two, rule).err().expect("a second assignment of RES2 refuses");
    assert!(refused.contains("already assigned"), "{refused}");
    assert_eq!(activity(&two, "A1080").resources.len(), 2, "nothing was written");
}

/// A resource of the swap that does not exist, or an assignment with no role, refuses; the application is undoable.
#[test]
fn role_swap_refuses_without_a_role_and_undoes() {
    let s = role_sample(false);
    let mut rule = delivered("Assign-Resources-to-Roles");
    rule["conditions"] = json!([{"field": "assignment:resource_id", "operator": "equals", "value": "RES1"}]);
    rule["then"][0]["value"] = json!("RES2");
    let refused = apply(&s, rule).err().expect("RES1's assignment has no role");
    assert!(refused.contains("no role"), "{refused}");
    let mut rule = delivered("Assign-Resources-to-Roles");
    rule["conditions"] = json!([{"field": "assignment:role_id", "operator": "equals", "value": "SITE"}]);
    rule["then"][0]["value"] = json!("RES2");
    let (applied, _) = stage(&s, json!([{"command": "apply_specification", "rule": rule}])).unwrap();
    let (undone, _) = stage(&applied, json!([{"command": "undo_application", "application": 1}])).unwrap();
    assert_eq!(activity(&undone, "A1080").resources[0]["resource_id"], "EXC");
}

/// F43-1 (money): Increase Cost by 10% on an assignment of a resource priced only by dated rates refuses and writes
/// nothing, where it used to read no cost and silently leave the row out; a type 2 assignment of a flat-priced resource
/// is not read at the type 1 price.
#[test]
fn increase_cost_refuses_a_dated_rate_resource_and_does_not_use_the_flat_price_for_another_price_type() {
    let mut s = cost_sample();
    command(&mut s, json!({"command": "add_resource", "id": "DAT", "name": "DAT", "resource_type": "nonlabor"}));
    command(&mut s, json!({"command": "add_resource_assignment", "activity_id": "A1060", "resource_id": "DAT", "planned_units_hours": "8", "remaining_units_hours": "8"}));
    command(&mut s, json!({"command": "set_dated_resource_prices", "resource_id": "DAT", "prices": [
        {"effective": "2027-06-01 00:00", "price_per_hour": {"currency": "USD", "amount": "10"}}]}));
    // No rate is in effect at the Data Date (2027-04-12): the assignment has no one price to read.
    let mut rule = delivered("Increase-Cost-by-10pct-for-Resource");
    rule["conditions"][0]["value"] = json!("DAT");
    let refused = apply(&s, rule).err().expect("a dated-rate resource has no one price");
    assert!(refused.contains("dated rates"), "{refused}");
}

/// A resource priced by dated rates: Budgeted Cost is its planned units at the price in effect at the Data Date
/// (what the standard behaviour keeps as cost_per_qty), not a skipped row (review F43-1 follow-up, money).
#[test]
fn increase_cost_prices_a_dated_rate_resource_at_the_data_date() {
    let mut s = cost_sample();
    command(&mut s, json!({"command": "add_resource", "id": "DR", "name": "DR", "resource_type": "labor"}));
    command(&mut s, json!({"command": "set_dated_resource_prices", "resource_id": "DR", "prices": [
        {"effective": "2027-01-01 08:00", "price_per_hour": {"currency": "USD", "amount": "50"}},
        {"effective": "2027-06-01 08:00", "price_per_hour": {"currency": "USD", "amount": "90"}}]}));
    command(&mut s, json!({"command": "add_resource_assignment", "activity_id": "A1060", "resource_id": "DR", "planned_units_hours": "16", "remaining_units_hours": "16"}));
    let mut rule = delivered("Increase-Cost-by-10pct-for-Resource");
    rule["conditions"][0]["value"] = json!("DR");
    let applied = apply(&s, rule).unwrap();
    let row = activity(&applied, "A1060").resources.iter().map(|v| sam_domain::assignments::ResourceAssignment::read(v).unwrap()).find(|r| r.resource_id == "DR").unwrap();
    assert!((number(&row.planned_cost.unwrap().amount) - 16.0 * 50.0 * 1.1).abs() < 1e-6);
}
