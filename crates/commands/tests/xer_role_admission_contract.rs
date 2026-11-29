//! Reviewed XER role admission and the resource tables of the XER writer
//! (EXCHANGE-003-ROLES, EXCHANGE-002-RESOURCE-EXPORT): roles, dated role rates, resource-role links with
//! proficiency, a primary role, role assignments, one refusal per role field, and a self round trip
//! (admit, write as XER, import and admit the written file, compare records).
//! No retained export holds roles: every table here is built from the retained export's field layout and
//! The standard version-22 mapping.
use sam_commands::{Command, Session, resource_copy};
use sam_domain::resource_details::{Proficiency, Record};
use sam_exchange::{
    Table, TextEncoding, XerDocument,
    project_import::{self, ImportContext},
};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::path::PathBuf;

fn context() -> ImportContext {
    ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn path(name: &str) -> PathBuf {
    let name = format!("{}-{name}", NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst));
    let dir = std::env::temp_dir().join(format!("sam-role-admission-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    let _ = std::fs::remove_file(&p);
    p
}

fn table(name: &str, fields: &[&str], rows: &[&[&str]]) -> Table {
    Table {
        name: name.into(),
        fields: fields.iter().map(|f| (*f).into()).collect(),
        rows: rows.iter().map(|r| r.iter().map(|c| (*c).into()).collect()).collect(),
    }
}

const ROOT: &str = "Role admission";

/// Native export (A1000 16 h, A1010 24 h, TASK ids 10001/10002, PROJECT 1000) with Fixed Duration tasks.
fn native() -> XerDocument {
    let d = sam_commands::new_document("RES-1", ROOT, "2026-11-09 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    for (id, hours) in [("A1000", 16), ("A1010", 24)] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: format!("Task {id}"), wbs: "ROOT".into(), duration_hours: hours }).unwrap();
    }
    let bytes = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").unwrap().bytes;
    let mut x = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    let t = x.tables.iter_mut().find(|t| t.name == "TASK").unwrap();
    let col = t.field("duration_type").unwrap();
    for row in &mut t.rows {
        row[col] = "DT_FixedDrtn".into();
    }
    x
}

const RSRC: &[&str] = &["rsrc_id", "parent_rsrc_id", "clndr_id", "role_id", "shift_id", "rsrc_name", "rsrc_short_name", "def_qty_per_hr", "cost_qty_type", "ot_factor", "active_flag", "ot_flag", "curr_id", "unit_id", "rsrc_type"];
const RATE: &[&str] = &["rsrc_rate_id", "rsrc_id", "max_qty_per_hr", "cost_per_qty", "start_date", "shift_period_id", "cost_per_qty2", "cost_per_qty3", "cost_per_qty4", "cost_per_qty5"];
const TASKRSRC: &[&str] = &["taskrsrc_id", "task_id", "proj_id", "cost_qty_link_flag", "role_id", "acct_id", "rsrc_id", "skill_level", "remain_qty", "target_qty", "remain_qty_per_hr", "target_qty_per_hr", "act_ot_qty", "act_reg_qty", "cost_per_qty", "target_cost", "act_reg_cost", "act_ot_cost", "remain_cost", "rollup_dates_flag", "rate_type", "rsrc_type", "cost_per_qty_source_type"];
const ROLES: &[&str] = &["role_id", "parent_role_id", "seq_num", "role_name", "role_short_name", "pobs_id", "def_cost_qty_link_flag", "cost_qty_type", "role_descr"];
const ROLERATE: &[&str] = &["role_rate_id", "role_id", "max_qty_per_hr", "cost_per_qty", "start_date", "shift_period_id", "cost_per_qty2", "cost_per_qty3", "cost_per_qty4", "cost_per_qty5"];

/// Labor "1" (primary role 5) and Nonlabor "2"; roles 5 Foreman (two rates) and 6 Welder (one);
/// Labor holds both roles, Nonlabor holds Welder; one assignment by role with its resource.
fn xer(edit: impl FnOnce(&mut XerDocument)) -> Vec<u8> {
    let mut x = native();
    x.tables.insert(0, table("CURRTYPE", &["curr_id", "curr_short_name", "curr_type"], &[&["1", "CAD", "Canadian Dollar"]]));
    x.tables.push(table("ROLES", ROLES, &[
        &["5", "", "1", "Foreman", "FORE", "", "Y", "QT_Hour", "Leads a crew"],
        &["6", "", "2", "Welder", "WELD", "", "Y", "QT_Hour", ""],
    ]));
    x.tables.push(table("ROLERATE", ROLERATE, &[
        &["51", "5", "1", "40.0000", "2024-01-01 00:00", "", "0.0000", "0.0000", "0.0000", "0.0000"],
        &["52", "5", "2", "45.5000", "2026-12-01 06:30", "", "0.0000", "0.0000", "0.0000", "0.0000"],
        &["61", "6", "", "38.2500", "2025-03-01 00:00", "", "0.0000", "0.0000", "0.0000", "0.0000"],
    ]));
    x.tables.push(table("RSRC", RSRC, &[
        &["1", "", "", "5", "", "Crew", "CREW", "1", "QT_Hour", "", "Y", "N", "1", "", "RT_Labor"],
        &["2", "", "", "", "", "Crane", "CRANE", "1", "QT_Hour", "", "Y", "N", "1", "", "RT_Equip"],
    ]));
    x.tables.push(table("RSRCROLE", &["rsrc_id", "role_id", "skill_level"], &[&["1", "5", "2"], &["1", "6", "4"], &["2", "6", "3"]]));
    x.tables.push(table("RSRCRATE", RATE, &[
        &["11", "1", "1", "10.0000", "2024-01-01 00:00", "", "0.0000", "0.0000", "0.0000", "0.0000"],
        &["21", "2", "1", "25.0000", "2024-01-01 00:00", "", "0.0000", "0.0000", "0.0000", "0.0000"],
    ]));
    x.tables.push(table("TASKRSRC", TASKRSRC, &[
        &["101", "10001", "1000", "Y", "5", "", "1", "3", "16", "16", "1", "1", "0", "0", "10.0000", "160.0000", "0.0000", "0.0000", "160.0000", "Y", "COST_PER_QTY", "RT_Labor", "ST_Rsrc"],
        &["102", "10002", "1000", "Y", "", "", "2", "", "24", "24", "1", "1", "0", "0", "25.0000", "600.0000", "0.0000", "0.0000", "600.0000", "Y", "COST_PER_QTY", "RT_Equip", "ST_Rsrc"],
    ]));
    edit(&mut x);
    serialize(x)
}

fn serialize(x: XerDocument) -> Vec<u8> {
    let mut text = x.header.join("\t");
    text.push_str("\r\n");
    for t in x.tables {
        text += &format!("%T\t{}\r\n%F\t{}\r\n", t.name, t.fields.join("\t"));
        for row in t.rows {
            text += &format!("%R\t{}\r\n", row.join("\t"));
        }
    }
    text.push_str("%E\r\n");
    text.into_bytes()
}

fn find<'a>(x: &'a mut XerDocument, name: &str) -> &'a mut Table {
    x.tables.iter_mut().find(|t| t.name == name).unwrap_or_else(|| panic!("no table {name}"))
}

/// Set one cell of the row whose first cell is `key`, adding the column when absent.
fn set(x: &mut XerDocument, name: &str, key: &str, field: &str, value: &str) {
    let t = find(x, name);
    let col = match t.field(field) {
        Ok(c) => c,
        Err(_) => {
            t.fields.push(field.into());
            for row in &mut t.rows {
                row.push(String::new());
            }
            t.fields.len() - 1
        }
    };
    let row = t.rows.iter_mut().find(|r| r[0] == key).unwrap_or_else(|| panic!("no row {key} in {name}"));
    row[col] = value.into();
}

fn map() -> Value {
    json!({
        "source_revision": 1, "xer_sha256": "", "source_project_id": "1000",
        "destination_id": "ROLE-COPY", "destination_name": ROOT,
        "resources": {
            "1": {"source_rate_id": "11", "source_currency_id": "1", "target_resource_id": "CREW"},
            "2": {"source_rate_id": "21", "source_currency_id": "1", "target_resource_id": "CRANE"}
        },
        "assignments": {
            "101": {"source_task_id": "10001", "source_resource_id": "1", "target_activity_id": "A1000"},
            "102": {"source_task_id": "10002", "source_resource_id": "2", "target_activity_id": "A1010"}
        },
        "roles": {
            "5": {"target_role_id": "FOREMAN", "rate_ids": ["51", "52"]},
            "6": {"target_role_id": "WELDER", "rate_ids": ["61"]}
        }
    })
}

fn load(bytes: &[u8], name: &str) -> Workspace {
    let imported = project_import::preview(bytes.to_vec(), TextEncoding::Windows1252, context()).unwrap_or_else(|e| panic!("import: {e}"));
    let mut store = Workspace::create(&path(name)).unwrap();
    Session::new(imported.document).unwrap().save(&mut store).unwrap();
    store
}

fn prepare(bytes: &[u8], mut mapping: Value) -> Result<resource_copy::Plan, String> {
    mapping["xer_sha256"] = sam_domain::sha256(bytes).into();
    let store = load(bytes, "prepare.db");
    resource_copy::prepare(&store, "RES-1", serde_json::from_value(mapping).map_err(|e| e.to_string())?)
}

fn admit(bytes: &[u8], mut mapping: Value, project: &str, name: &str) -> (Workspace, resource_copy::Receipt) {
    mapping["xer_sha256"] = sam_domain::sha256(bytes).into();
    let mut store = load(bytes, name);
    let plan = resource_copy::prepare(&store, project, serde_json::from_value(mapping).unwrap()).unwrap();
    let review = serde_json::to_vec(&plan).unwrap();
    let receipt = resource_copy::apply(&mut store, project, &review, &sam_domain::sha256(&review)).unwrap();
    (store, receipt)
}

/// A reviewed edit of one resource-detail record, staged the way the Preview route stages it.
fn stage_save(s: &Session, record: Value) -> Session {
    let request: sam_commands::resource_network::Request = serde_json::from_value(json!({
        "expected_revision": s.revision(), "schedule": true,
        "changes": [{"command": "edit_resource_details", "edit": {"operation": "save", "record": record, "replace": true}}]})).unwrap();
    sam_commands::resource_network::stage(sam_commands::lan::ProjectRevision { revision: s.revision(), state: s.state().clone() }, &request).unwrap()
}

fn welder_rate(amount: &str) -> Value {
    json!({"kind": "sam_role_rates_v1", "role_id": "WELDER", "rates": [{"effective": "2025-03-01 00:00", "price_per_hour": {"currency": "CAD", "amount": amount}}]})
}

fn details(store: &Workspace, id: &str) -> Vec<Record> {
    sam_domain::resource_details::read(Session::open(store, id).unwrap().document()).unwrap()
}

#[test]
fn admits_roles_rates_links_primary_role_and_a_role_assignment_then_reopens_exactly() {
    let bytes = xer(|_| {});
    let mut mapping = map();
    mapping["xer_sha256"] = sam_domain::sha256(&bytes).into();
    let mut store = load(&bytes, "admit.db");
    let source_before = store.revision_payload("RES-1", 1).unwrap();
    let plan = resource_copy::prepare(&store, "RES-1", serde_json::from_value(mapping.clone()).unwrap()).unwrap();
    let review = serde_json::to_vec(&plan).unwrap();
    let again = resource_copy::prepare(&store, "RES-1", serde_json::from_value(mapping).unwrap()).unwrap();
    assert_eq!(review, serde_json::to_vec(&again).unwrap(), "repeat review must be identical");
    assert_eq!(store.list().unwrap().len(), 1, "Preview wrote nothing");
    assert!(resource_copy::apply(&mut store, "RES-1", &review, "0000").is_err());
    assert_eq!(store.list().unwrap().len(), 1, "a wrong digest wrote nothing");
    let receipt = resource_copy::apply(&mut store, "RES-1", &review, &sam_domain::sha256(&review)).unwrap();
    assert_eq!((receipt.project_id.as_str(), receipt.revision), ("ROLE-COPY", 1));
    assert!(resource_copy::apply(&mut store, "RES-1", &review, &sam_domain::sha256(&review)).is_err(), "an existing destination is refused");

    let rows = details(&store, "ROLE-COPY");
    let role = |id: &str| rows.iter().any(|r| matches!(r, Record::Role { id: i, name, .. } if i == id && name == if id == "FOREMAN" { "Foreman" } else { "Welder" }));
    assert!(role("FOREMAN") && role("WELDER"));
    let rates = rows.iter().find_map(|r| match r { Record::RoleRates { role_id, rates } if role_id == "FOREMAN" => Some(rates), _ => None }).unwrap();
    let got: Vec<_> = rates.iter().map(|r| (r.effective.as_str(), r.price_per_hour.currency.as_str(), r.price_per_hour.amount.as_str(), r.max_units_per_hour.as_deref())).collect();
    assert_eq!(got, [("2024-01-01 00:00", "CAD", "40.0000", Some("1")), ("2026-12-01 06:30", "CAD", "45.5000", Some("2"))]);
    let welder = rows.iter().find_map(|r| match r { Record::RoleRates { role_id, rates } if role_id == "WELDER" => Some(rates), _ => None }).unwrap();
    assert_eq!((welder[0].price_per_hour.amount.as_str(), welder[0].max_units_per_hour.as_deref()), ("38.2500", None));
    let link = |resource: &str, role: &str, level: Proficiency| rows.iter().any(|r| matches!(r, Record::Qualification { resource_id, role_id, proficiency } if resource_id == resource && role_id == role && *proficiency == level));
    assert!(link("CREW", "FOREMAN", Proficiency::Expert) && link("CREW", "WELDER", Proficiency::Proficient) && link("CRANE", "WELDER", Proficiency::Skilled));
    assert!(rows.iter().any(|r| matches!(r, Record::PrimaryRole { resource_id, role_id } if resource_id == "CREW" && role_id == "FOREMAN")));
    assert!(rows.iter().any(|r| matches!(r, Record::RoleAssignment { activity_id, role_id, resource_id, minimum_proficiency }
        if activity_id == "A1000" && role_id == "FOREMAN" && resource_id == "CREW" && *minimum_proficiency == Proficiency::Skilled)));
    assert_eq!(rows.iter().filter(|r| matches!(r, Record::RoleAssignment { .. })).count(), 1, "the Nonlabor assignment has no role");
    // The hour assignments are the ordinary ones.
    let copy = Session::open(&store, "ROLE-COPY").unwrap();
    assert_eq!(copy.document().input.activities.iter().find(|a| a.id == "A1000").unwrap().resources.len(), 1);
    assert_eq!(store.revision_payload("RES-1", 1).unwrap(), source_before);
    // An ordinary reviewed edit of the copy (replace the role's rates) changes only that record.
    let edited = stage_save(&Session::open(&store, "ROLE-COPY").unwrap(), welder_rate("39.0000"));
    let after = sam_domain::resource_details::read(edited.document()).unwrap();
    assert_eq!(after.len(), rows.len());
    assert!(after.iter().any(|r| matches!(r, Record::RoleRates { role_id, rates } if role_id == "WELDER" && rates[0].price_per_hour.amount == "39.0000")));
}

fn refused(label: &str, bytes: Vec<u8>, mapping: Value, expect: &str) {
    match prepare(&bytes, mapping) {
        Ok(_) => panic!("{label}: admitted"),
        Err(e) => assert!(e.contains(expect), "{label}: {e}"),
    }
}

#[test]
fn every_role_field_outside_the_profile_is_refused_in_plain_words() {
    let m = map;
    refused("role is its own parent", xer(|x| set(x, "ROLES", "6", "parent_role_id", "6")), m(), "its own parent");
    refused("role parent not in ROLES", xer(|x| set(x, "ROLES", "6", "parent_role_id", "9")), m(), "not in ROLES");
    refused("role OBS", xer(|x| set(x, "ROLES", "6", "pobs_id", "9")), m(), "no responsible manager");
    refused("role quantity type", xer(|x| set(x, "ROLES", "6", "cost_qty_type", "QT_Day")), m(), "hourly quantities");
    refused("role without a name", xer(|x| set(x, "ROLES", "6", "role_name", "")), m(), "needs a name");
    refused("role shift period", xer(|x| set(x, "ROLERATE", "61", "shift_period_id", "3")), m(), "shift periods");
    refused("role price 2 not a decimal", xer(|x| set(x, "ROLERATE", "61", "cost_per_qty2", "abc")), m(), "cost_per_qty2");
    refused("role rate not a decimal", xer(|x| set(x, "ROLERATE", "61", "cost_per_qty", "abc")), m(), "Role rate 61");
    refused("role rate bad date", xer(|x| set(x, "ROLERATE", "61", "start_date", "2025-03-01")), m(), "Role rate 61");
    refused("role capacity not a decimal", xer(|x| set(x, "ROLERATE", "61", "max_qty_per_hr", "x")), m(), "Role rate 61");
    refused("duplicate role rate time", xer(|x| set(x, "ROLERATE", "52", "start_date", "2024-01-01 00:00")), m(), "same effective time");
    refused("role rate of an unknown role", xer(|x| set(x, "ROLERATE", "61", "role_id", "7")), m(), "not in ROLES");
    refused("proficiency in words", xer(|x| set(x, "RSRCROLE", "1", "skill_level", "Master")), m(), "1 (Master) to 5 (Inexperienced)");
    // tfR2: a blank proficiency is admitted since refusefix F3 (the standard behaviour writes it; refusefix_contract covers it), so it is no longer refused here.
    refused("proficiency out of range", xer(|x| set(x, "RSRCROLE", "1", "skill_level", "6")), m(), "1 (Master) to 5 (Inexperienced)");
    refused("duplicate link", xer(|x| find(x, "RSRCROLE").rows.push(["1", "5", "3"].map(String::from).to_vec())), m(), "appears twice");
    // tfR2: a resource-role link to a role the copy does not hold is admitted since refusefix F2 (the standard behaviour accepts unlinked roles; refusefix_contract covers it).
    // importfix / xerformat3: a role link to a resource the file does not hold is no longer refused.
    assert!(prepare(&xer(|x| set(x, "RSRCROLE", "2", "rsrc_id", "9")), m()).is_ok(), "link to an unknown resource is admitted");
    refused("primary role not linked", xer(|x| set(x, "RSRC", "2", "role_id", "5")), m(), "primary role 5");
    // refusefix F2: The standard behaviour accepts an assignment whose role the resource is not linked to; admitted.
    assert!(prepare(&xer(|x| set(x, "TASKRSRC", "102", "role_id", "5")), m()).is_ok(), "assignment role not linked is admitted");
    refused("assignment role unknown", xer(|x| set(x, "TASKRSRC", "102", "role_id", "9")), m(), "matches 0 ROLES rows");
    refused("assignment proficiency in words", xer(|x| set(x, "TASKRSRC", "101", "skill_level", "Skilled")), m(), "1 (Master) to 5 (Inexperienced)");
    // refusefix F4: The 25.12 release accepts a role assignment with a blank proficiency (its default for a role is 3, Skilled); admitted.
    assert!(prepare(&xer(|x| set(x, "TASKRSRC", "101", "skill_level", "")), m()).is_ok(), "assignment role without proficiency is admitted");
    refused("assignment proficiency without role", xer(|x| set(x, "TASKRSRC", "102", "skill_level", "3")), m(), "proficiency without a role");
    // fuzzfix1: a proficiency below the assignment minimum is no longer refused (the standard behaviour imports it); see fuzz_regression_contract.rs.
    // An assignment by role without a resource is admitted as a role demand (EXCHANGE-003-ROLE-ONLY-ASSIGNMENT part 2);
    // here the row keeps its resource's mapping, so the review disagrees with the XER.
    refused("assignment by role without a resource but a reviewed resource", xer(|x| { set(x, "TASKRSRC", "101", "rsrc_id", ""); }), m(), "names a resource for an assignment by role");
    // Review mapping.
    let mut missing = m();
    missing["roles"].as_object_mut().unwrap().remove("6");
    refused("role not mapped", xer(|_| {}), missing, "every role");
    let mut same = m();
    same["roles"]["6"]["target_role_id"] = json!("foreman");
    refused("role targets repeat", xer(|_| {}), same, "distinct destination IDs");
    let mut rates = m();
    rates["roles"]["5"]["rate_ids"] = json!(["52", "51"]);
    refused("role rates out of order", xer(|_| {}), rates, "reviewed role rate identities differ");
    let mut short = m();
    short["roles"]["5"]["rate_ids"] = json!(["51"]);
    refused("role rate not named", xer(|_| {}), short, "reviewed role rate identities differ");
    let mut no_map = m();
    no_map.as_object_mut().unwrap().remove("roles");
    refused("roles not reviewed", xer(|_| {}), no_map, "every role");
    let bytes = xer(|x| x.tables.retain(|t| t.name != "ROLES"));
    refused("links without a role dictionary", bytes, m(), "need a ROLES row");
    refused("period actuals", xer(|x| x.tables.push(table("TRSRCFIN", &["taskrsrc_id"], &[&["101"]]))), m(), "TRSRCFIN");
}

#[test]
fn a_material_resource_with_a_role_is_refused() {
    let bytes = xer(|x| {
        x.tables.push(table("UMEASURE", &["unit_id", "seq_num", "unit_name", "unit_abbrev"], &[&["7", "1", "Cubic metre", "m3"]]));
        find(x, "RSRC").rows.push(["3", "", "", "", "", "Concrete", "CONC", "1", "QT_Hour", "", "Y", "N", "1", "7", "RT_Mat"].map(String::from).to_vec());
        find(x, "RSRCRATE").rows.push(["31", "3", "", "85.5000", "2024-01-01 00:00", "", "0.0000", "0.0000", "0.0000", "0.0000"].map(String::from).to_vec());
        find(x, "RSRCROLE").rows.push(["3", "5", "2"].map(String::from).to_vec());
        find(x, "TASKRSRC").rows.push(["103", "10001", "1000", "Y", "", "", "3", "", "40", "40", "0", "0", "0", "0", "85.5000", "3420.0000", "0.0000", "0.0000", "3420.0000", "Y", "COST_PER_QTY", "RT_Mat", "ST_Rsrc"].map(String::from).to_vec());
    });
    let mut mapping = map();
    mapping["resources"]["3"] = json!({"source_rate_id": "31", "source_currency_id": "1", "target_resource_id": "CONCRETE", "source_unit_id": "7", "target_unit_id": "M3"});
    mapping["assignments"]["103"] = json!({"source_task_id": "10001", "source_resource_id": "3", "target_activity_id": "A1000"});
    refused("Material link", bytes, mapping, "Role proficiency requires Labor or Nonlabor resources");
}

#[test]
fn roles_without_any_assignment_or_rate_are_admitted_as_a_dictionary() {
    let bytes = xer(|x| {
        find(x, "ROLERATE").rows.retain(|r| r[1] != "6");
        find(x, "RSRCROLE").rows.clear();
        set(x, "RSRC", "1", "role_id", "");
        set(x, "TASKRSRC", "101", "role_id", "");
        set(x, "TASKRSRC", "101", "skill_level", "");
    });
    let mut mapping = map();
    mapping["roles"]["6"]["rate_ids"] = json!([]);
    let plan = serde_json::to_value(prepare(&bytes, mapping).unwrap()).unwrap();
    let kinds: Vec<_> = plan["role_details"].as_array().unwrap().iter().map(|r| r["kind"].as_str().unwrap().to_owned()).collect();
    assert_eq!(kinds, ["sam_resource_role_v1", "sam_role_rates_v1", "sam_resource_role_v1"]);
}

#[test]
fn role_rate_tables_hold_4096_rates_and_refuse_the_4097th_at_preview() {
    for (count, ok) in [(4096usize, true), (4097, false)] {
        let rows: Vec<Vec<String>> = (0..count).map(|i| {
            let t = chrono::NaiveDate::from_ymd_opt(2000, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap() + chrono::Duration::hours(i as i64);
            vec![format!("{}", 1000 + i), "6".into(), String::new(), "38.2500".into(), t.format("%Y-%m-%d %H:%M").to_string(),
                 String::new(), "0.0000".into(), "0.0000".into(), "0.0000".into(), "0.0000".into()]
        }).collect();
        let bytes = xer(|x| {
            let t = find(x, "ROLERATE");
            t.rows.retain(|r| r[1] != "6");
            t.rows.extend(rows.clone());
        });
        let mut mapping = map();
        mapping["roles"]["6"]["rate_ids"] = json!((0..count).map(|i| format!("{}", 1000 + i)).collect::<Vec<_>>());
        match (prepare(&bytes, mapping), ok) {
            (Ok(_), true) => {}
            (Err(e), false) => assert!(e.contains("at most 4096"), "{e}"),
            (other, _) => panic!("{count}: {:?}", other.map(|_| ())),
        }
    }
}

fn exported_tables(bytes: &[u8]) -> XerDocument {
    XerDocument::parse(bytes.to_vec(), TextEncoding::Windows1252).unwrap()
}

fn column(x: &XerDocument, table: &str, key: &str, field: &str) -> String {
    let t = x.table(table).unwrap();
    let row = t.rows.iter().find(|r| r[0] == key).unwrap_or_else(|| panic!("no {table} {key}"));
    row[t.field(field).unwrap()].clone()
}

fn rows_of(x: &XerDocument, table: &str, fields: &[&str]) -> Vec<Vec<String>> {
    let t = x.table(table).unwrap();
    let mut rows: Vec<Vec<String>> = t.rows.iter().map(|r| fields.iter().map(|f| r[t.field(f).unwrap()].clone()).collect()).collect();
    rows.sort();
    rows
}

/// A reviewed map for a file this writer produced (IDs are the writer's own numbers).
fn map_for_written(x: &XerDocument, destination: &str) -> Value {
    let get = |table: &str| x.table(table).map(|t| t.rows.clone()).unwrap_or_default();
    let field = |table: &str, name: &str| x.table(table).unwrap().field(name).unwrap();
    let tasks: std::collections::BTreeMap<String, String> = get("TASK").iter().map(|r| (r[field("TASK", "task_id")].clone(), r[field("TASK", "task_code")].clone())).collect();
    let mut resources = serde_json::Map::new();
    for r in get("RSRC") {
        let id = r[field("RSRC", "rsrc_id")].clone();
        let mut own: Vec<(String, String)> = get("RSRCRATE").iter().filter(|rate| rate[field("RSRCRATE", "rsrc_id")] == id)
.map(|rate| (rate[field("RSRCRATE", "start_date")].clone(), rate[field("RSRCRATE", "rsrc_rate_id")].clone())).collect();
        own.sort();
        let mut entry = json!({"source_rate_id": own[0].1, "source_currency_id": "1", "target_resource_id": r[field("RSRC", "rsrc_short_name")]});
        if own.len() > 1 {
            entry["later_rate_ids"] = json!(own[1..].iter().map(|o| o.1.clone()).collect::<Vec<_>>());
        }
        let unit = r[field("RSRC", "unit_id")].clone();
        if !unit.is_empty() {
            let abbrev = get("UMEASURE").iter().find(|u| u[0] == unit).map(|u| u[field("UMEASURE", "unit_abbrev")].clone()).unwrap();
            entry["source_unit_id"] = json!(unit);
            entry["target_unit_id"] = json!(abbrev);
        }
        resources.insert(id, entry);
    }
    let mut assignments = serde_json::Map::new();
    for r in get("TASKRSRC") {
        assignments.insert(r[field("TASKRSRC", "taskrsrc_id")].clone(), json!({
            "source_task_id": r[field("TASKRSRC", "task_id")], "source_resource_id": r[field("TASKRSRC", "rsrc_id")],
            "target_activity_id": tasks[&r[field("TASKRSRC", "task_id")]]}));
    }
    let mut roles = serde_json::Map::new();
    for r in get("ROLES") {
        let id = r[field("ROLES", "role_id")].clone();
        let mut own: Vec<(String, String)> = get("ROLERATE").iter().filter(|rate| rate[field("ROLERATE", "role_id")] == id)
.map(|rate| (rate[field("ROLERATE", "start_date")].clone(), rate[field("ROLERATE", "role_rate_id")].clone())).collect();
        own.sort();
        roles.insert(id, json!({"target_role_id": r[field("ROLES", "role_short_name")], "rate_ids": own.into_iter().map(|o| o.1).collect::<Vec<_>>()}));
    }
    let project = &x.table("PROJECT").unwrap();
    let mut curves = serde_json::Map::new();
    for r in get("RSRCCURVDATA") {
        let name = r[field("RSRCCURVDATA", "curv_name")].to_uppercase();
        curves.insert(r[field("RSRCCURVDATA", "curv_id")].clone(), json!({"target_curve_id": name}));
    }
    let mut out = json!({"source_revision": 1, "xer_sha256": "", "source_project_id": project.rows[0][project.field("proj_id").unwrap()],
           "destination_id": destination, "destination_name": ROOT, "resources": resources, "assignments": assignments, "roles": roles});
    if !curves.is_empty() {
        out["curves"] = curves.into();
    }
    out
}

fn sorted_details(store: &Workspace, id: &str) -> Vec<String> {
    let mut rows: Vec<String> = Session::open(store, id).unwrap().document().resource_details.iter().map(|v| v.to_string()).collect();
    rows.sort();
    rows
}

#[test]
fn an_admitted_copy_is_written_as_xer_and_admitted_again_with_the_same_records() {
    let source = xer(|_| {});
    let (store, _) = admit(&source, map(), "RES-1", "first.db");
    let first = Session::open(&store, "ROLE-COPY").unwrap();
    let out = path("written.xer");
    let report = first.export_xer(&out, "2026-11-19", "CAD").unwrap();
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(report.sha256, sam_domain::sha256(&bytes));
    let written = exported_tables(&bytes);

    // Records equal the source tables on the stated columns (IDs are renumbered by the writer).
    assert_eq!(rows_of(&written, "ROLES", &["role_name", "role_short_name"]), [["Foreman", "FOREMAN"], ["Welder", "WELDER"]].map(|r| r.map(String::from).to_vec()));
    assert_eq!(rows_of(&written, "ROLERATE", &["cost_per_qty", "start_date", "max_qty_per_hr"]), [
        ["38.2500", "2025-03-01 00:00", ""], ["40.0000", "2024-01-01 00:00", "1"], ["45.5000", "2026-12-01 06:30", "2"],
    ].map(|r| r.map(String::from).to_vec()));
    assert_eq!(rows_of(&written, "RSRCROLE", &["skill_level"]), [["2"], ["3"], ["4"]].map(|r| r.map(String::from).to_vec()));
    assert_eq!(rows_of(&written, "RSRC", &["rsrc_name", "rsrc_short_name", "rsrc_type", "cost_qty_type", "active_flag"]), [
        ["Crane", "CRANE", "RT_Equip", "QT_Hour", "Y"], ["Crew", "CREW", "RT_Labor", "QT_Hour", "Y"],
    ].map(|r| r.map(String::from).to_vec()));
    let crew_id = written.table("RSRC").unwrap().rows.iter().find(|r| r[written.table("RSRC").unwrap().field("rsrc_short_name").unwrap()] == "CREW").unwrap()[0].clone();
    let foreman_id = written.table("ROLES").unwrap().rows.iter().find(|r| r[written.table("ROLES").unwrap().field("role_short_name").unwrap()] == "FOREMAN").unwrap()[0].clone();
    assert_eq!(column(&written, "RSRC", &crew_id, "role_id"), foreman_id, "primary role");
    let crew_assignment = written.table("TASKRSRC").unwrap().rows.iter().find(|r| r[written.table("TASKRSRC").unwrap().field("rsrc_id").unwrap()] == crew_id).unwrap()[0].clone();
    assert_eq!(column(&written, "TASKRSRC", &crew_assignment, "role_id"), foreman_id);
    assert_eq!(column(&written, "TASKRSRC", &crew_assignment, "skill_level"), "3");
    assert_eq!(column(&written, "TASKRSRC", &crew_assignment, "target_cost"), "160.0000");
    // The TASK table carries the labor and equipment totals the standard behaviour keeps.
    assert_eq!(rows_of(&written, "TASK", &["task_code", "target_work_qty", "target_equip_qty", "duration_type"]), [
        ["A1000", "16", "0", "DT_FixedDrtn"], ["A1010", "0", "24", "DT_FixedDrtn"],
    ].map(|r| r.map(String::from).to_vec()));
    // Written twice, the bytes are identical.
    let again = path("written-again.xer");
    first.export_xer(&again, "2026-11-19", "CAD").unwrap();
    assert_eq!(std::fs::read(&again).unwrap(), bytes);

    // Admit the written file again: every resource, role and assignment record equals the first copy's.
    let mut mapping = map_for_written(&written, "ROLE-COPY-2");
    mapping["xer_sha256"] = sam_domain::sha256(&bytes).into();
    let imported = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap_or_else(|e| panic!("re-import: {e}"));
    let project = imported.document.input.project.id.clone();
    let mut second_store = Workspace::create(&path("second.db")).unwrap();
    Session::new(imported.document).unwrap().save(&mut second_store).unwrap();
    let plan = resource_copy::prepare(&second_store, &project, serde_json::from_value(mapping).unwrap()).unwrap_or_else(|e| panic!("re-admit: {e}"));
    let review = serde_json::to_vec(&plan).unwrap();
    resource_copy::apply(&mut second_store, &project, &review, &sam_domain::sha256(&review)).unwrap();
    let second = Session::open(&second_store, "ROLE-COPY-2").unwrap();
    assert_eq!(sorted_details(&store, "ROLE-COPY"), sorted_details(&second_store, "ROLE-COPY-2"));
    assert_eq!(serde_json::to_value(&first.document().resource_directory).unwrap(), serde_json::to_value(&second.document().resource_directory).unwrap());
    for id in ["A1000", "A1010"] {
        let a = |s: &Session| s.document().input.activities.iter().find(|a| a.id == id).unwrap().resources.clone();
        assert_eq!(a(&first), a(&second), "{id}");
    }
}

#[test]
fn dated_prices_materials_and_units_are_written_and_read_back() {
    let source = {
        xer(|x| {
            x.tables.push(table("UMEASURE", &["unit_id", "seq_num", "unit_name", "unit_abbrev"], &[&["7", "1", "Cubic metre", "m3"]]));
            find(x, "RSRC").rows.push(["3", "", "", "", "", "Concrete", "CONC", "1", "QT_Hour", "", "Y", "N", "1", "7", "RT_Mat"].map(String::from).to_vec());
            find(x, "RSRCRATE").rows.push(["31", "3", "", "85.5000", "2024-01-01 00:00", "", "0.0000", "0.0000", "0.0000", "0.0000"].map(String::from).to_vec());
            find(x, "RSRCRATE").rows.push(["12", "1", "2", "12.5000", "2026-12-01 00:00", "", "0.0000", "0.0000", "0.0000", "0.0000"].map(String::from).to_vec());
            find(x, "TASKRSRC").rows.push(["103", "10001", "1000", "Y", "", "", "3", "", "40", "40", "0", "0", "0", "0", "85.5000", "3420.0000", "0.0000", "0.0000", "3420.0000", "Y", "COST_PER_QTY", "RT_Mat", "ST_Rsrc"].map(String::from).to_vec());
        })
    };
    let mut mapping = map();
    mapping["resources"]["1"]["later_rate_ids"] = json!(["12"]);
    mapping["resources"]["3"] = json!({"source_rate_id": "31", "source_currency_id": "1", "target_resource_id": "CONCRETE", "source_unit_id": "7", "target_unit_id": "M3"});
    mapping["assignments"]["103"] = json!({"source_task_id": "10001", "source_resource_id": "3", "target_activity_id": "A1000"});
    let (store, _) = admit(&source, mapping, "RES-1", "dated.db");
    let first = Session::open(&store, "ROLE-COPY").unwrap();
    let out = path("dated.xer");
    first.export_xer(&out, "2026-11-19", "CAD").unwrap();
    let bytes = std::fs::read(&out).unwrap();
    let written = exported_tables(&bytes);
    assert_eq!(rows_of(&written, "UMEASURE", &["unit_name", "unit_abbrev"]), [["M3", "M3"]].map(|r| r.map(String::from).to_vec()));
    assert_eq!(rows_of(&written, "RSRCRATE", &["cost_per_qty", "start_date", "max_qty_per_hr"]), [
        ["10.0000", "2024-01-01 00:00", "1"], ["12.5000", "2026-12-01 00:00", "2"], ["25.0000", "2026-11-09 08:00", "1"], ["85.5000", "2026-11-09 08:00", ""],
    ].map(|r| r.map(String::from).to_vec()));
    let mut mapping = map_for_written(&written, "ROLE-COPY-2");
    mapping["xer_sha256"] = sam_domain::sha256(&bytes).into();
    let imported = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap();
    let project = imported.document.input.project.id.clone();
    let mut second_store = Workspace::create(&path("dated-second.db")).unwrap();
    Session::new(imported.document).unwrap().save(&mut second_store).unwrap();
    let plan = resource_copy::prepare(&second_store, &project, serde_json::from_value(mapping).unwrap()).unwrap_or_else(|e| panic!("re-admit: {e}"));
    let review = serde_json::to_vec(&plan).unwrap();
    resource_copy::apply(&mut second_store, &project, &review, &sam_domain::sha256(&review)).unwrap();
    let second = Session::open(&second_store, "ROLE-COPY-2").unwrap();
    assert_eq!(sorted_details(&store, "ROLE-COPY"), sorted_details(&second_store, "ROLE-COPY-2"));
    assert_eq!(serde_json::to_value(&first.document().resource_directory).unwrap(), serde_json::to_value(&second.document().resource_directory).unwrap());
}

/// An admitted copy changed by one reviewed edit exports only what changed.
#[test]
fn an_edit_changes_only_what_it_should_in_the_written_file() {
    let (store, _) = admit(&xer(|_| {}), map(), "RES-1", "edit.db");
    // Both files use the reviewed export in Inputs mode: the staged save schedules, and since X3/X4 a scheduled
    // session exports calculated columns, which would differ for reasons other than the edit.
    let write = |s: &Session, name: &str| {
        use sam_commands::xer_export::Mode;
        let p = path(name);
        let preview = s.preview_xer_export(&p, "2026-11-19", "CAD", None, Mode::Inputs).unwrap();
        s.commit_xer_export(&p, "2026-11-19", "CAD", None, Mode::Inputs, &preview.approval_sha256).unwrap();
        exported_tables(&std::fs::read(p).unwrap())
    };
    let before = write(&Session::open(&store, "ROLE-COPY").unwrap(), "before.xer");
    let s = stage_save(&Session::open(&store, "ROLE-COPY").unwrap(), welder_rate("39.0000"));
    let after = write(&s, "after.xer");
    for table in ["ROLES", "RSRC", "RSRCROLE", "RSRCRATE", "TASKRSRC", "TASK", "CURRTYPE"] {
        assert_eq!(before.table(table).unwrap().rows, after.table(table).unwrap().rows, "{table}");
    }
    let changed = before.table("ROLERATE").unwrap().rows.iter().zip(&after.table("ROLERATE").unwrap().rows).filter(|(a, b)| a != b).count();
    assert_eq!(changed, 1);
    assert_eq!(rows_of(&after, "ROLERATE", &["cost_per_qty"]), [["39.0000"], ["40.0000"], ["45.5000"]].map(|r| r.map(String::from).to_vec()));
}

#[test]
fn what_the_writer_cannot_carry_is_refused_in_plain_words() {
    let (store, _) = admit(&xer(|_| {}), map(), "RES-1", "refuse.db");
    let try_export = |label: &str, change: &dyn Fn(&mut sam_domain::workspace::ProjectDocument), expect: &str| {
        let mut doc = Session::open(&store, "ROLE-COPY").unwrap().document().clone();
        change(&mut doc);
        let out = path("refuse.xer");
        match sam_exchange::project_export::export(&doc, "2026-11-19", "CAD") {
            Ok(_) => panic!("{label}: written"),
            Err(e) => assert!(e.contains(expect), "{label}: {e}"),
        }
        assert!(!out.exists());
    };
    let setdetails = |doc: &mut sam_domain::workspace::ProjectDocument, f: &dyn Fn(&mut Vec<Record>)| {
        let mut rows = sam_domain::resource_details::read(doc).unwrap();
        f(&mut rows);
        doc.resource_details = rows.iter().map(|r| serde_json::to_value(r).unwrap()).collect();
    };
    try_export("resource calendar", &|d| d.resource_directory[0].calendar_id = Some("X".into()), "is not in the project");
    try_export("currency", &|d| d.resource_directory[0].flat_price_per_hour.as_mut().unwrap().currency = "USD".into(), "export currency is CAD");
    // A resource with no price is written with no rate and its assignments priced 0.
    // r19: a flat price with dated capacities is written since lpcmd (bef3bfac6), so it is no longer a refusal.
    {
        let mut doc = Session::open(&store, "ROLE-COPY").unwrap().document().clone();
        doc.resource_directory[0].dated_capacities = vec![
            sam_domain::resource_usage::DatedCapacity { effective: "2026-01-01 00:00".into(), units_per_hour: "1".into() },
            sam_domain::resource_usage::DatedCapacity { effective: "2026-02-01 00:00".into(), units_per_hour: "2".into() }];
        sam_exchange::project_export::export(&doc, "2026-11-19", "CAD").unwrap_or_else(|e| panic!("flat price with dated capacities: {e}"));
    }
    try_export("role rates in another currency", &|d| setdetails(d, &|rows| for r in rows { if let Record::RoleRates { rates, .. } = r { rates[0].price_per_hour.currency = "USD".into(); rates.truncate(1); } }), "no currency of their own");
    try_export("two roles on one assignment", &|d| setdetails(d, &|rows| rows.push(Record::RoleAssignment {
        activity_id: "A1000".into(), role_id: "WELDER".into(), resource_id: "CREW".into(), minimum_proficiency: Proficiency::Proficient })), "serves several roles");
    try_export("cost accounts", &|d| d.resource_cost_accounts = vec![json!({"kind": "x"})], "cost-account");
    try_export("catalog curve definition", &|d| setdetails(d, &|rows| rows.push(Record::Curve { id: "RISE".into(), name: "Rising".into(), weights: vec![1; 21] })), "exact four-decimal percentages");
    // Codes are written since CODES-ENT-2; an unrecognized code record is refused.
    try_export("activity codes", &|d| d.structure_codes = vec![json!({"kind": "x"})], "Unrecognized project, resource or role code records");
}

/// A catalog curve whose weights make exact percentages is written as RSRCCURVDATA; inexact weights are refused with no file.
#[test]
fn a_catalog_curve_is_written_as_rsrccurvdata_and_inexact_weights_are_refused() {
    let (store, _) = admit(&xer(|_| {}), map(), "RES-1", "curve.db");
    let s = Session::open(&store, "ROLE-COPY").unwrap();
    let before = serde_json::to_string(s.document()).unwrap();
    let with_curve = |weights: Vec<u32>| {
        let mut doc = s.document().clone();
        doc.resource_details.push(json!({"kind": "sam_resource_curve_v1", "id": "RISE", "name": "Rising", "weights": weights}));
        Session::new(doc).unwrap()
    };
    let out = path("curve-refused.xer");
    let err = with_curve(vec![1; 21]).export_xer(&out, "2026-11-19", "CAD").unwrap_err();
    assert!(err.contains("Curve RISE") && err.contains("exact four-decimal"), "{err}");
    assert!(!out.exists());
    let written = path("curve-written.xer");
    with_curve([vec![5; 20], vec![0]].concat()).export_xer(&written, "2026-11-19", "CAD").unwrap();
    let text = std::fs::read_to_string(&written).unwrap();
    assert!(text.contains("%T	RSRCCURVDATA"), "no RSRCCURVDATA table");
    assert!(text.contains("	Rising	N	5.0000	5.0000"), "curve row missing");
    assert!(text.lines().any(|l| l.starts_with("%R	") && l.ends_with("	5.0000	0.0000")), "last weight missing");
    assert_eq!(serde_json::to_string(s.document()).unwrap(), before);
}

#[test]
fn a_resource_id_longer_than_compat_allows_is_refused_by_the_writer_only() {
    let mut mapping = map();
    mapping["resources"]["1"]["target_resource_id"] = json!("R".repeat(21));
    let (store, _) = admit(&xer(|_| {}), mapping, "RES-1", "long.db");
    let err = Session::open(&store, "ROLE-COPY").unwrap().export_xer(&path("long.xer"), "2026-11-19", "CAD").unwrap_err();
    assert!(err.contains("1..20 characters"), "{err}");
}

#[test]
fn an_unchanged_project_without_resources_writes_exactly_the_same_tables_as_before() {
    let d = sam_commands::new_document("RES-9", "No resources", "2026-11-09 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    s.execute(Command::UpsertActivity { previous_id: None, id: "A1000".into(), name: "T".into(), wbs: "ROOT".into(), duration_hours: 16 }).unwrap();
    let bytes = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").unwrap().bytes;
    let x = exported_tables(&bytes);
    let names: Vec<_> = x.tables.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["PROJECT", "CALENDAR", "SCHEDOPTIONS", "PROJWBS", "TASK"]);
}

#[test]
fn references_to_roles_follow_identity_or_the_change_is_refused() {
    let (store, _) = admit(&xer(|_| {}), map(), "RES-1", "references.db");
    let s = Session::open(&store, "ROLE-COPY").unwrap();
    let stage = |changes: Value| -> Result<Session, String> {
        let request: sam_commands::resource_network::Request = serde_json::from_value(json!({"expected_revision": 1, "schedule": true, "changes": changes})).unwrap();
        sam_commands::resource_network::stage(sam_commands::lan::ProjectRevision { revision: 1, state: s.state().clone() }, &request)
    };
    let remove = |key: &str| json!([{"command": "edit_resource_details", "edit": {"operation": "remove", "key": key}}]);
    for (label, changes) in [
        ("delete a resource that is a primary role holder", json!([{"command": "delete_resource", "id": "CREW"}])),
        ("remove the hours a role assignment stands on", json!([{"command": "remove_resource_assignment", "activity_id": "A1000", "resource_id": "CREW"}])),
        ("rename an activity that has a role assignment", json!([{"command": "upsert_activity_precise", "previous_id": "A1000", "id": "A1999", "name": "x", "wbs": "ROOT", "duration_hours": 16, "activity_type": null}])),
        ("remove a role that has rates and links", remove("role:WELDER")),
        ("remove a resource-role link that is a primary role", remove("qualification:CREW:FOREMAN")),
        ("remove a role that a role assignment uses", remove("role:FOREMAN")),
    ] {
        assert!(stage(changes).is_err(), "{label}: accepted");
    }
    // The same references survive an accepted change: removing the role assignment first lets the link go.
    let freed = stage(json!([{"command": "edit_resource_details", "edit": {"operation": "remove", "key": "role-assignment:A1000:FOREMAN:CREW"}}])).unwrap();
    let rows = sam_domain::resource_details::read(freed.document()).unwrap();
    assert!(!rows.iter().any(|r| matches!(r, Record::RoleAssignment { .. })));
    assert!(rows.iter().any(|r| matches!(r, Record::PrimaryRole { .. })));
}

fn material_source() -> (Vec<u8>, Value) {
    let source = xer(|x| {
        x.tables.push(table("UMEASURE", &["unit_id", "seq_num", "unit_name", "unit_abbrev"], &[&["7", "1", "Cubic metre", "m3"]]));
        find(x, "RSRC").rows.push(["3", "", "", "", "", "Concrete", "CONC", "1", "QT_Hour", "", "Y", "N", "1", "7", "RT_Mat"].map(String::from).to_vec());
        find(x, "RSRCRATE").rows.push(["31", "3", "", "85.5000", "2024-01-01 00:00", "", "0.0000", "0.0000", "0.0000", "0.0000"].map(String::from).to_vec());
        find(x, "TASKRSRC").rows.push(["103", "10001", "1000", "Y", "", "", "3", "", "40", "40", "0", "0", "0", "0", "85.5000", "3420.0000", "0.0000", "0.0000", "3420.0000", "Y", "COST_PER_QTY", "RT_Mat", "ST_Rsrc"].map(String::from).to_vec());
    });
    let mut mapping = map();
    mapping["resources"]["3"] = json!({"source_rate_id": "31", "source_currency_id": "1", "target_resource_id": "CONCRETE", "source_unit_id": "7", "target_unit_id": "M3"});
    mapping["assignments"]["103"] = json!({"source_task_id": "10001", "source_resource_id": "3", "target_activity_id": "A1000"});
    (source, mapping)
}

#[test]
fn material_and_assignment_inputs_the_writer_cannot_carry_are_refused() {
    let (source, mapping) = material_source();
    let (store, _) = admit(&source, mapping, "RES-1", "material-refuse.db");
    let base = Session::open(&store, "ROLE-COPY").unwrap().document().clone();
    sam_exchange::project_export::export(&base, "2026-11-19", "CAD").unwrap();
    let refuse = |label: &str, change: &dyn Fn(&mut sam_domain::workspace::ProjectDocument), expect: &str| {
        let mut doc = base.clone();
        change(&mut doc);
        match sam_exchange::project_export::export(&doc, "2026-11-19", "CAD") {
            Ok(_) => panic!("{label}: written"),
            Err(e) => assert!(e.contains(expect), "{label}: {e}"),
        }
    };
    let rewrite = |doc: &mut sam_domain::workspace::ProjectDocument, f: &dyn Fn(&mut Vec<Record>)| {
        let mut rows = sam_domain::resource_details::read(doc).unwrap();
        f(&mut rows);
        doc.resource_details = rows.iter().map(|r| serde_json::to_value(r).unwrap()).collect();
    };
    refuse("unit conversions", &|d| rewrite(d, &|rows| for r in rows { if let Record::Material { units, .. } = r {
        units.push(sam_domain::resource_details::Unit { id: "L".into(), base_quantity: "0.001".into() }); } }), "no conversion factors");
    refuse("material without a price", &|d| rewrite(d, &|rows| for r in rows { if let Record::Material { price_per_base_unit, .. } = r { *price_per_base_unit = None; } }), "needs a price");
    refuse("material price in another currency", &|d| rewrite(d, &|rows| for r in rows { if let Record::Material { price_per_base_unit: Some(p), .. } = r { p.currency = "USD".into(); } }), "export currency is CAD");
    refuse("material with an hourly price", &|d| d.resource_directory.iter_mut().find(|r| r.id == "CONCRETE").unwrap().flat_price_per_hour = Some(sam_domain::costs::Money { currency: "CAD".into(), amount: "1".into() }), "no hourly price or capacity");
    // An assignment without a fixed units per hour is written with the standard derived Units/Time since B18 XER-UNITS-RATE.
    // An assignment's actual cost is written since B08 PROGRESS-C.
}

const DEMAND: [&str; 23] = ["103", "10002", "1000", "Y", "6", "", "", "3", "12", "12", "0", "0", "0", "0", "38.2500", "459.0000", "0.0000", "0.0000", "459.0000", "Y", "COST_PER_QTY", "RT_Labor", "ST_Role"];

fn with_demand(edit: impl FnOnce(&mut XerDocument)) -> Vec<u8> {
    xer(|x| {
        find(x, "TASKRSRC").rows.push(DEMAND.map(String::from).to_vec());
        edit(x);
    })
}

fn demand_map() -> Value {
    let mut m = map();
    m["assignments"]["103"] = json!({"source_task_id": "10002", "source_resource_id": "", "target_activity_id": "A1010"});
    m
}

#[test]
fn an_assignment_by_role_without_a_resource_becomes_a_role_demand_and_survives_a_self_round_trip() {
    let source = with_demand(|_| {});
    let (store, _) = admit(&source, demand_map(), "RES-1", "demand.db");
    let rows = details(&store, "ROLE-COPY");
    assert!(rows.iter().any(|r| matches!(r, Record::RoleDemand { activity_id, role_id, planned_hours, remaining_hours, minimum_proficiency, .. }
        if activity_id == "A1010" && role_id == "WELDER" && planned_hours == "12" && remaining_hours == "12" && *minimum_proficiency == Some(Proficiency::Skilled))));
    assert_eq!(rows.iter().filter(|r| matches!(r, Record::RoleDemand { .. })).count(), 1);
    // The demand adds no resource hours to the activity.
    let copy = Session::open(&store, "ROLE-COPY").unwrap();
    assert_eq!(copy.document().input.activities.iter().find(|a| a.id == "A1010").unwrap().resources.len(), 1);

    let out = path("demand-written.xer");
    copy.export_xer(&out, "2026-11-19", "CAD").unwrap();
    let bytes = std::fs::read(&out).unwrap();
    let written = exported_tables(&bytes);
    let welder_id = written.table("ROLES").unwrap().rows.iter().find(|r| r[written.table("ROLES").unwrap().field("role_short_name").unwrap()] == "WELDER").unwrap()[0].clone();
    let t = written.table("TASKRSRC").unwrap();
    let only: Vec<&Vec<String>> = t.rows.iter().filter(|r| r[t.field("rsrc_id").unwrap()].is_empty()).collect();
    assert_eq!(only.len(), 1);
    let cell = |f: &str| only[0][t.field(f).unwrap()].clone();
    assert_eq!((cell("role_id"), cell("skill_level"), cell("target_qty"), cell("cost_per_qty"), cell("target_cost"), cell("cost_per_qty_source_type")),
        (welder_id, "3".to_string(), "12".to_string(), "38.2500".to_string(), "459.0000".to_string(), "ST_Role".to_string()));
    // The TASK work totals hold the role's hours too (the 25.12 release, opdiff2 od-b-asgrole: +56 on a 56-hour activity).
    assert_eq!(rows_of(&written, "TASK", &["task_code", "target_work_qty", "target_equip_qty"]), [["A1000", "16", "0"], ["A1010", "12", "24"]].map(|r| r.map(String::from).to_vec()));

    // Admit the written file again: the same records.
    let mut mapping = map_for_written(&written, "ROLE-COPY-2");
    mapping["xer_sha256"] = sam_domain::sha256(&bytes).into();
    let imported = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap_or_else(|e| panic!("re-import: {e}"));
    let project = imported.document.input.project.id.clone();
    let mut second = Workspace::create(&path("demand-second.db")).unwrap();
    Session::new(imported.document).unwrap().save(&mut second).unwrap();
    let plan = resource_copy::prepare(&second, &project, serde_json::from_value(mapping).unwrap()).unwrap_or_else(|e| panic!("re-admit: {e}"));
    let review = serde_json::to_vec(&plan).unwrap();
    resource_copy::apply(&mut second, &project, &review, &sam_domain::sha256(&review)).unwrap();
    assert_eq!(sorted_details(&store, "ROLE-COPY"), sorted_details(&second, "ROLE-COPY-2"));
}

#[test]
fn a_role_demand_with_a_price_a_resource_type_or_units_per_time_outside_the_profile_is_refused() {
    let m = demand_map;
    refused("price not a role rate", with_demand(|x| set(x, "TASKRSRC", "103", "cost_per_qty", "39.0000")), m(), "disagree with the role's reviewed rates");
    refused("cost disagrees", with_demand(|x| set(x, "TASKRSRC", "103", "target_cost", "1.0000")), m(), "disagree with the role's reviewed rates");
    refused("units per time", with_demand(|x| set(x, "TASKRSRC", "103", "target_qty_per_hr", "1")), m(), "keeps hours only");
    refused("equipment type", with_demand(|x| set(x, "TASKRSRC", "103", "rsrc_type", "RT_Equip")), m(), "unsupported");
    refused("resource price source", with_demand(|x| set(x, "TASKRSRC", "103", "cost_per_qty_source_type", "ST_Rsrc")), m(), "unsupported");
    refused("proficiency in words", with_demand(|x| set(x, "TASKRSRC", "103", "skill_level", "Master")), m(), "1 (Master) to 5 (Inexperienced)");
    refused("role not reviewed", with_demand(|_| {}), {
        let mut v = demand_map();
        v["roles"].as_object_mut().unwrap().remove("6");
        v
    }, "every role");
    refused("review names a resource", with_demand(|_| {}), {
        let mut v = demand_map();
        v["assignments"]["103"]["source_resource_id"] = json!("2");
        v
    }, "names a resource for an assignment by role");
    refused("same task and role twice", with_demand(|x| {
        let mut again = DEMAND.map(String::from).to_vec();
        again[0] = "104".into();
        find(x, "TASKRSRC").rows.push(again);
    }), {
        let mut v = demand_map();
        v["assignments"]["104"] = json!({"source_task_id": "10002", "source_resource_id": "", "target_activity_id": "A1010"});
        v
    }, "same task and role");
    // fuzzfix1: a demand and a resource link for one role on one activity are no longer refused (the standard behaviour accepts both).
}


// ---- X-C2: role hierarchy, role price types 2 to 5, curves on import, resource calendars in the written file ----

fn parent_of(rows: &[Record], role: &str) -> Option<String> {
    rows.iter().find_map(|r| match r {
        Record::Role { id, parent_id, .. } if id == role => Some(parent_id.clone()),
        _ => None,
    }).unwrap()
}

/// A role under a role (ROLES.parent_role_id) is admitted, written back with the parent's written role_id, and
/// admitted again from the written file; the SAM rules (no loop, no removal of a parent) are refused in plain words.
#[test]
fn a_role_hierarchy_is_admitted_written_and_read_back_and_loops_and_orphans_are_refused() {
    let source = xer(|x| set(x, "ROLES", "6", "parent_role_id", "5"));
    let (store, _) = admit(&source, map(), "RES-1", "hierarchy.db");
    let rows = details(&store, "ROLE-COPY");
    assert_eq!(parent_of(&rows, "WELDER").as_deref(), Some("FOREMAN"));
    assert_eq!(parent_of(&rows, "FOREMAN"), None);
    let first = Session::open(&store, "ROLE-COPY").unwrap();
    let out = path("hierarchy.xer");
    first.export_xer(&out, "2026-11-19", "CAD").unwrap();
    let bytes = std::fs::read(&out).unwrap();
    let written = exported_tables(&bytes);
    let id_of = |short: &str| written.table("ROLES").unwrap().rows.iter()
.find(|r| r[written.table("ROLES").unwrap().field("role_short_name").unwrap()] == short).unwrap()[0].clone();
    // SAM writes a role's ID as its short name (the admission mapped WELD to WELDER).
    assert_eq!(column(&written, "ROLES", &id_of("WELDER"), "parent_role_id"), id_of("FOREMAN"));
    assert_eq!(column(&written, "ROLES", &id_of("FOREMAN"), "parent_role_id"), "");
    // Admit the written file again: the hierarchy survives.
    let mut mapping = map_for_written(&written, "ROLE-COPY-2");
    mapping["xer_sha256"] = sam_domain::sha256(&bytes).into();
    let imported = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap();
    let project = imported.document.input.project.id.clone();
    let mut second_store = Workspace::create(&path("hierarchy-2.db")).unwrap();
    Session::new(imported.document).unwrap().save(&mut second_store).unwrap();
    let plan = resource_copy::prepare(&second_store, &project, serde_json::from_value(mapping).unwrap()).unwrap();
    let review = serde_json::to_vec(&plan).unwrap();
    resource_copy::apply(&mut second_store, &project, &review, &sam_domain::sha256(&review)).unwrap();
    assert_eq!(sorted_details(&store, "ROLE-COPY"), sorted_details(&second_store, "ROLE-COPY-2"));

    // A loop and a parent that is removed are refused by the shared record rules.
    let mut s = Session::open(&store, "ROLE-COPY").unwrap();
    let looped = s.execute(Command::EditResourceDetails { edit: sam_domain::resource_details::Edit::Save {
        record: Record::Role { id: "FOREMAN".into(), name: "Foreman".into(), parent_id: Some("WELDER".into()) }, replace: true } });
    assert!(looped.unwrap_err().contains("loop"), "loop refused");
    let own = s.execute(Command::EditResourceDetails { edit: sam_domain::resource_details::Edit::Save {
        record: Record::Role { id: "FOREMAN".into(), name: "Foreman".into(), parent_id: Some("FOREMAN".into()) }, replace: true } });
    assert!(own.unwrap_err().contains("own parent"));
    let unknown = s.execute(Command::EditResourceDetails { edit: sam_domain::resource_details::Edit::Save {
        record: Record::Role { id: "WELDER".into(), name: "Welder".into(), parent_id: Some("NOBODY".into()) }, replace: true } });
    assert!(unknown.unwrap_err().contains("not defined"));
    let orphan = s.execute(Command::EditResourceDetails { edit: sam_domain::resource_details::Edit::Remove { key: "role:FOREMAN".into() } });
    assert!(orphan.unwrap_err().contains("child role"), "a parent role is not removable");
    let rows = sam_domain::resource_details::role_rows(s.document()).unwrap();
    let foreman = rows.iter().find(|r| r.id == "FOREMAN").unwrap();
    assert_eq!(foreman.children, ["WELDER"]);
    assert!(foreman.removal_blockers().iter().any(|b| b.contains("child role")));
}

/// ROLERATE price types 2 to 5 are admitted as exact decimals and written back; an unpriced type is written 0.0000.
#[test]
fn role_price_types_two_to_five_are_admitted_and_written() {
    let source = xer(|x| {
        set(x, "ROLERATE", "61", "cost_per_qty2", "1.5000");
        set(x, "ROLERATE", "61", "cost_per_qty4", "9.2500");
    });
    let (store, _) = admit(&source, map(), "RES-1", "role-prices.db");
    let rows = details(&store, "ROLE-COPY");
    let rates = rows.iter().find_map(|r| match r { Record::RoleRates { role_id, rates } if role_id == "WELDER" => Some(rates.clone()), _ => None }).unwrap();
    let got: Vec<Option<String>> = rates[0].other_prices.iter().map(|p| p.as_ref().map(|m| m.amount.clone())).collect();
    assert_eq!(got, [Some("1.5000".to_string()), None, Some("9.2500".to_string())]);
    let rate = rows.iter().find_map(|r| match r { Record::RoleRates { role_id, rates } if role_id == "FOREMAN" => Some(rates.clone()), _ => None }).unwrap();
    assert!(rate.iter().all(|r| r.other_prices.is_empty()), "zero prices are unpriced, not stored");
    let first = Session::open(&store, "ROLE-COPY").unwrap();
    let out = path("role-prices.xer");
    first.export_xer(&out, "2026-11-19", "CAD").unwrap();
    let written = exported_tables(&std::fs::read(&out).unwrap());
    assert_eq!(rows_of(&written, "ROLERATE", &["start_date", "cost_per_qty", "cost_per_qty2", "cost_per_qty3", "cost_per_qty4", "cost_per_qty5"]), [
        ["2024-01-01 00:00", "40.0000", "0.0000", "0.0000", "0.0000", "0.0000"],
        ["2025-03-01 00:00", "38.2500", "1.5000", "0.0000", "9.2500", "0.0000"],
        ["2026-12-01 06:30", "45.5000", "0.0000", "0.0000", "0.0000", "0.0000"],
    ].map(|r| r.map(String::from).to_vec()));
    // A price type with a currency other than the role's is refused (saved edit).
    let mut s = Session::open(&store, "ROLE-COPY").unwrap();
    let mut bad = rates.clone();
    bad[0].other_prices[0] = Some(sam_domain::costs::Money { currency: "USD".into(), amount: "1".into() });
    let refused = s.execute(Command::EditResourceDetails { edit: sam_domain::resource_details::Edit::Save {
        record: Record::RoleRates { role_id: "WELDER".into(), rates: bad }, replace: true } });
    assert!(refused.unwrap_err().contains("one currency"));
}

const CURVE_FIELDS: &[&str] = &["curv_id", "curv_name", "default_flag", "pct_usage_0", "pct_usage_1", "pct_usage_2", "pct_usage_3", "pct_usage_4",
    "pct_usage_5", "pct_usage_6", "pct_usage_7", "pct_usage_8", "pct_usage_9", "pct_usage_10", "pct_usage_11", "pct_usage_12", "pct_usage_13",
    "pct_usage_14", "pct_usage_15", "pct_usage_16", "pct_usage_17", "pct_usage_18", "pct_usage_19", "pct_usage_20"];

fn curve_table(rows: &[(&str, &str, Vec<&str>)]) -> Table {
    Table {
        name: "RSRCCURVDATA".into(),
        fields: CURVE_FIELDS.iter().map(|f| (*f).into()).collect(),
        rows: rows.iter().map(|(id, name, pcts)| {
            assert_eq!(pcts.len(), 21);
            let mut row = vec![(*id).to_string(), (*name).to_string(), "N".to_string()];
            row.extend(pcts.iter().map(|p| (*p).to_string()));
            row
        }).collect(),
    }
}

fn flat_pcts() -> Vec<&'static str> {
    [vec!["5.0000"; 20], vec!["0.0000"]].concat()
}
fn late_pcts() -> Vec<&'static str> {
    [vec!["0.0000"; 11], vec!["10.0000"; 10]].concat()
}

fn curve_map() -> Value {
    let mut m = map();
    m["curves"] = json!({"1": {"target_curve_id": "FLAT"}, "2": {"target_curve_id": "LATE"}});
    m
}

fn with_curves(assign_curve: &'static str) -> Vec<u8> {
    xer(move |x| {
        x.tables.push(curve_table(&[("1", "Flat", flat_pcts()), ("2", "Late", late_pcts())]));
        if !assign_curve.is_empty() {
            set(x, "TASKRSRC", "101", "curv_id", assign_curve);
        }
    })
}

/// A curve (RSRCCURVDATA, TASKRSRC.curv_id) is admitted as a SAM curve and the assignment follows it; the written
/// file carries the same curve and re-admission gives the same records. Percentages that do not sum to 100, are not
/// four-decimal, or an unmapped curve, are refused.
#[test]
fn a_compat_curve_is_admitted_with_its_assignment_and_survives_a_self_round_trip() {
    let source = with_curves("1");
    let (store, _) = admit(&source, curve_map(), "RES-1", "curves.db");
    let rows = details(&store, "ROLE-COPY");
    let curve = |name: &str| rows.iter().find_map(|r| match r {
        Record::Curve { id, weights, .. } if id == name => Some(weights.clone()), _ => None }).unwrap();
    assert_eq!(curve("FLAT"), [vec![50_000u32; 20], vec![0]].concat());
    assert_eq!(curve("LATE"), [vec![0u32; 11], vec![100_000; 10]].concat());
    let copy = Session::open(&store, "ROLE-COPY").unwrap();
    let activity = copy.document().input.activities.iter().find(|a| a.id == "A1000").unwrap();
    let assignment = sam_domain::assignments::ResourceAssignment::read(&activity.resources[0]).unwrap();
    match assignment.distribution {
        Some(sam_domain::resource_distribution::AssignmentDistribution::Curve { curve_id, weights, .. }) => {
            assert_eq!(curve_id, "FLAT");
            assert_eq!(weights, curve("FLAT"));
        }
        other => panic!("assignment distribution: {other:?}"),
    }
    let other = copy.document().input.activities.iter().find(|a| a.id == "A1010").unwrap();
    assert!(sam_domain::assignments::ResourceAssignment::read(&other.resources[0]).unwrap().distribution.is_none(), "A1010 follows no curve");
    // The distribution is valid against the document (the same check every curve edit makes).
    sam_commands::resource_distribution::report(copy.document()).unwrap();

    let out = path("curves.xer");
    copy.export_xer(&out, "2026-11-19", "CAD").unwrap();
    let bytes = std::fs::read(&out).unwrap();
    let written = exported_tables(&bytes);
    assert_eq!(rows_of(&written, "RSRCCURVDATA", &["curv_name", "pct_usage_0", "pct_usage_19", "pct_usage_20"]), [
        ["Flat", "5.0000", "5.0000", "0.0000"], ["Late", "0.0000", "10.0000", "10.0000"]].map(|r| r.map(String::from).to_vec()));
    let flat_id = written.table("RSRCCURVDATA").unwrap().rows.iter()
.find(|r| r[written.table("RSRCCURVDATA").unwrap().field("curv_name").unwrap()] == "Flat").unwrap()[0].clone();
    let crew = written.table("RSRC").unwrap().rows.iter()
.find(|r| r[written.table("RSRC").unwrap().field("rsrc_short_name").unwrap()] == "CREW").unwrap()[0].clone();
    let t = written.table("TASKRSRC").unwrap();
    let crew_row = t.rows.iter().find(|r| r[t.field("rsrc_id").unwrap()] == crew).unwrap();
    assert_eq!(crew_row[t.field("curv_id").unwrap()], flat_id);

    let mut mapping = map_for_written(&written, "ROLE-COPY-2");
    mapping["xer_sha256"] = sam_domain::sha256(&bytes).into();
    let imported = project_import::preview(bytes.clone(), TextEncoding::Windows1252, context()).unwrap();
    let project = imported.document.input.project.id.clone();
    let mut second_store = Workspace::create(&path("curves-2.db")).unwrap();
    Session::new(imported.document).unwrap().save(&mut second_store).unwrap();
    let plan = resource_copy::prepare(&second_store, &project, serde_json::from_value(mapping).unwrap()).unwrap_or_else(|e| panic!("re-admit: {e}"));
    let review = serde_json::to_vec(&plan).unwrap();
    resource_copy::apply(&mut second_store, &project, &review, &sam_domain::sha256(&review)).unwrap();
    assert_eq!(sorted_details(&store, "ROLE-COPY"), sorted_details(&second_store, "ROLE-COPY-2"));
    let second = Session::open(&second_store, "ROLE-COPY-2").unwrap();
    // The curve's basis hash covers each project's own input, so it differs between the two projects.
    let again = |s: &Session| {
        let mut rows = s.document().input.activities.iter().find(|a| a.id == "A1000").unwrap().resources.clone();
        for r in &mut rows {
            if let Some(d) = r.get_mut("distribution").and_then(|d| d.as_object_mut()) {
                d.remove("basis_sha256");
            }
        }
        rows
    };
    assert_eq!(again(&copy), again(&second));
}

#[test]
fn a_curve_outside_the_profile_is_refused_in_plain_words() {
    let m = curve_map;
    let bad = |pcts: Vec<&'static str>| xer(move |x| x.tables.push(curve_table(&[("1", "Flat", pcts.clone()), ("2", "Late", late_pcts())])));
    refused("sum below 100", bad([vec!["5.0000"; 19], vec!["0.0000", "0.0000"]].concat()), m(), "sum to exactly 100");
    refused("five decimals", bad([vec!["5.00001"; 1], vec!["5.0000"; 19], vec!["0.0000"]].concat()), m(), "at most four decimals");
    refused("negative", bad([vec!["-1.0000"; 1], vec!["5.0000"; 19], vec!["6.0000"]].concat()), m(), "at most four decimals");
    refused("a percentage above 100", bad([vec!["101.0000"], vec!["0.0000"; 20]].concat()), m(), "above 100");
    refused("a curve used but not admitted", with_curves("9"), m(), "not an admitted curve");
    let mut missing = m();
    missing["curves"].as_object_mut().unwrap().remove("2");
    refused("a curve not reviewed", with_curves("1"), missing, "every curve");
    let mut same = m();
    same["curves"]["2"]["target_curve_id"] = json!("flat");
    refused("curve targets repeat", with_curves("1"), same, "distinct destination IDs");
    refused("assignment curve with actual curves", xer(|x| {
        x.tables.push(curve_table(&[("1", "Flat", flat_pcts()), ("2", "Late", late_pcts())]));
        set(x, "TASKRSRC", "101", "curv_id", "1");
        set(x, "TASKRSRC", "101", "target_crv", "1");
    }), m(), "unsupported work type");
}

/// A resource calendar is written as its CALENDAR row and named by RSRC.clndr_id; a calendar that is not a Resource
/// or Global calendar, or is missing, is refused with no file.
#[test]
fn a_resource_calendar_is_written_and_a_wrong_one_is_refused() {
    let (store, _) = admit(&xer(|_| {}), map(), "RES-1", "calendar.db");
    let base = Session::open(&store, "ROLE-COPY").unwrap().document().clone();
    let with = |kind: Option<sam_domain::calendars::CalendarType>, name: &str| {
        let mut doc = base.clone();
        let mut calendar = doc.input.calendar.clone();
        calendar.id = "Crew calendar".into();
        calendar.calendar_type = kind;
        doc.input.additional_calendars.push(calendar);
        doc.resource_directory[0].calendar_id = Some(name.into());
        doc
    };
    let wrote = sam_exchange::project_export::export(&with(Some(sam_domain::calendars::CalendarType::Resource), "Crew calendar"), "2026-11-19", "CAD").unwrap();
    let written = exported_tables(&wrote.bytes);
    let calendar_id = written.table("CALENDAR").unwrap().rows.iter()
.find(|r| r[written.table("CALENDAR").unwrap().field("clndr_name").unwrap()] == "Crew calendar").unwrap()[0].clone();
    assert_eq!(column(&written, "CALENDAR", &calendar_id, "clndr_type"), "CA_Rsrc");
    let resource = written.table("RSRC").unwrap().rows.iter()
.find(|r| r[written.table("RSRC").unwrap().field("rsrc_short_name").unwrap()] == "CREW").unwrap()[0].clone();
    assert_eq!(column(&written, "RSRC", &resource, "clndr_id"), calendar_id);
    let none = written.table("RSRC").unwrap().rows.iter()
.find(|r| r[written.table("RSRC").unwrap().field("rsrc_short_name").unwrap()] == "CRANE").unwrap()[0].clone();
    assert_eq!(column(&written, "RSRC", &none, "clndr_id"), "", "a resource with no calendar stays blank");
    let err = sam_exchange::project_export::export(&with(Some(sam_domain::calendars::CalendarType::Project), "Crew calendar"), "2026-11-19", "CAD").err().expect("refused");
    assert!(err.contains("Resource or Global calendar"), "{err}");
    let err = sam_exchange::project_export::export(&with(Some(sam_domain::calendars::CalendarType::Resource), "Missing"), "2026-11-19", "CAD").err().expect("refused");
    assert!(err.contains("is not in the project"), "{err}");
}
