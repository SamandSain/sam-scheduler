//! Reviewed XER resource admission (EXCHANGE-002-RATES-MATERIAL): Labor, Nonlabor and Material
//! resources, several effective-dated rates, a unit of measure, and one refusal per field.
//! The XER is a native export plus resource tables, so every cell is in this file.
use sam_commands::{Command, Session, resource_copy};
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
    let dir = std::env::temp_dir().join(format!("sam-resource-admission-{}", std::process::id()));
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

/// Native export (A1000 16 h, A1010 24 h, TASK ids 10001/10002, PROJECT 1000) with Fixed Duration tasks.
fn native() -> XerDocument {
    let d = sam_commands::new_document("RES-1", "Resource admission", "2026-11-09 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    for (id, hours) in [("A1000", 16), ("A1010", 24)] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: format!("Task {id}"), wbs: "ROOT".into(), duration_hours: hours }).unwrap();
    }
    let bytes = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").unwrap().bytes;
    let mut x = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    for name in ["TASK"] {
        let t = x.tables.iter_mut().find(|t| t.name == name).unwrap();
        let col = t.field("duration_type").unwrap();
        for row in &mut t.rows {
            row[col] = "DT_FixedDrtn".into();
        }
    }
    for f in ["early_start_date", "early_end_date", "late_start_date", "late_end_date", "total_float_hr_cnt", "free_float_hr_cnt"] {
        let t = x.tables.iter_mut().find(|t| t.name == "TASK").unwrap();
        if let Ok(c) = t.field(f) {
            for row in &mut t.rows {
                row[c] = String::new();
            }
        }
    }
    x
}

const RSRC: &[&str] = &["rsrc_id", "parent_rsrc_id", "clndr_id", "role_id", "shift_id", "rsrc_name", "rsrc_short_name", "def_qty_per_hr", "cost_qty_type", "ot_factor", "active_flag", "ot_flag", "curr_id", "unit_id", "rsrc_type"];
const RATE: &[&str] = &["rsrc_rate_id", "rsrc_id", "max_qty_per_hr", "cost_per_qty", "start_date", "shift_period_id", "cost_per_qty2", "cost_per_qty3", "cost_per_qty4", "cost_per_qty5"];
const TASKRSRC: &[&str] = &["taskrsrc_id", "task_id", "proj_id", "cost_qty_link_flag", "role_id", "acct_id", "rsrc_id", "remain_qty", "target_qty", "remain_qty_per_hr", "target_qty_per_hr", "act_ot_qty", "act_reg_qty", "cost_per_qty", "target_cost", "act_reg_cost", "act_ot_cost", "remain_cost", "rollup_dates_flag", "rate_type", "rsrc_type", "cost_per_qty_source_type"];

/// Labor "1" with two rates, Nonlabor "2" with one, Material "3" in unit "7" with one.
fn xer(edit: impl FnOnce(&mut XerDocument)) -> Vec<u8> {
    let mut x = native();
    x.tables.insert(0, table("CURRTYPE", &["curr_id", "curr_short_name", "curr_type"], &[&["1", "CAD", "Canadian Dollar"]]));
    x.tables.push(table("UMEASURE", &["unit_id", "seq_num", "unit_name", "unit_abbrev"], &[&["7", "1", "Cubic metre", "m3"]]));
    x.tables.push(table("RSRC", RSRC, &[
        &["1", "", "", "", "", "Crew", "CREW", "1", "QT_Hour", "", "Y", "N", "1", "", "RT_Labor"],
        &["2", "", "", "", "", "Crane", "CRANE", "1", "QT_Hour", "", "Y", "N", "1", "", "RT_Equip"],
        &["3", "", "", "", "", "Concrete", "CONC", "1", "QT_Hour", "", "Y", "N", "1", "7", "RT_Mat"],
    ]));
    x.tables.push(table("RSRCRATE", RATE, &[
        &["11", "1", "1", "10.0000", "2024-01-01 00:00", "", "0.0000", "0.0000", "0.0000", "0.0000"],
        &["12", "1", "1", "12.5000", "2026-12-01 00:00", "", "0.0000", "0.0000", "0.0000", "0.0000"],
        &["21", "2", "1", "25.0000", "2024-01-01 00:00", "", "0.0000", "0.0000", "0.0000", "0.0000"],
        &["31", "3", "", "85.5000", "2024-01-01 00:00", "", "0.0000", "0.0000", "0.0000", "0.0000"],
    ]));
    x.tables.push(table("TASKRSRC", TASKRSRC, &[
        &["101", "10001", "1000", "Y", "", "", "1", "16", "16", "1", "1", "0", "0", "10.0000", "160.0000", "0.0000", "0.0000", "160.0000", "Y", "COST_PER_QTY", "RT_Labor", "ST_Rsrc"],
        &["102", "10002", "1000", "Y", "", "", "2", "24", "24", "1", "1", "0", "0", "25.0000", "600.0000", "0.0000", "0.0000", "600.0000", "Y", "COST_PER_QTY", "RT_Equip", "ST_Rsrc"],
        &["103", "10001", "1000", "Y", "", "", "3", "40", "40", "0", "0", "0", "0", "85.5000", "3420.0000", "0.0000", "0.0000", "3420.0000", "Y", "COST_PER_QTY", "RT_Mat", "ST_Rsrc"],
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

/// Set one cell of the row whose first cell is `key`.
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
        "destination_id": "RES-COPY", "destination_name": "Reviewed resource copy",
        "resources": {
            "1": {"source_rate_id": "11", "later_rate_ids": ["12"], "source_currency_id": "1", "target_resource_id": "CREW"},
            "2": {"source_rate_id": "21", "source_currency_id": "1", "target_resource_id": "CRANE"},
            "3": {"source_rate_id": "31", "source_currency_id": "1", "target_resource_id": "CONCRETE", "source_unit_id": "7", "target_unit_id": "M3"}
        },
        "assignments": {
            "101": {"source_task_id": "10001", "source_resource_id": "1", "target_activity_id": "A1000"},
            "102": {"source_task_id": "10002", "source_resource_id": "2", "target_activity_id": "A1010"},
            "103": {"source_task_id": "10001", "source_resource_id": "3", "target_activity_id": "A1000"}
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

#[test]
fn admits_dated_rates_nonlabor_and_a_material_unit_then_reopens_exactly() {
    let bytes = xer(|x| set(x, "RSRC", "2", "active_flag", "N"));
    let mut mapping = map();
    mapping["xer_sha256"] = sam_domain::sha256(&bytes).into();
    let mut store = load(&bytes, "admit.db");
    let source_before = store.revision_payload("RES-1", 1).unwrap();
    let plan = resource_copy::prepare(&store, "RES-1", serde_json::from_value(mapping.clone()).unwrap()).unwrap();
    let review = serde_json::to_vec(&plan).unwrap();
    let again = resource_copy::prepare(&store, "RES-1", serde_json::from_value(mapping).unwrap()).unwrap();
    assert_eq!(review, serde_json::to_vec(&again).unwrap(), "repeat review must be identical");
    assert_eq!(store.list().unwrap().len(), 1, "Preview wrote nothing");
    let hash = sam_domain::sha256(&review);
    let receipt = resource_copy::apply(&mut store, "RES-1", &review, &hash).unwrap();
    assert_eq!((receipt.project_id.as_str(), receipt.revision), ("RES-COPY", 1));

    let copy = Session::open(&store, "RES-COPY").unwrap();
    let doc = copy.document();
    let by_id = |id: &str| doc.resource_directory.iter().find(|r| r.id == id).unwrap();
    let crew = by_id("CREW");
    assert_eq!(crew.active, Some(true));
    assert_eq!(by_id("CRANE").active, Some(false));
    assert!(crew.flat_price_per_hour.is_none());
    let prices: Vec<_> = crew.dated_prices.iter().map(|p| (p.effective.as_str(), p.price_per_hour.currency.as_str(), p.price_per_hour.amount.as_str())).collect();
    assert_eq!(prices, [("2024-01-01 00:00", "CAD", "10.0000"), ("2026-12-01 00:00", "CAD", "12.5000")]);
    assert_eq!(crew.capacity_units_per_hour.as_deref(), Some("1"));
    assert_eq!(by_id("CRANE").resource_type.label(), "Nonlabor");
    assert_eq!(by_id("CRANE").flat_price_per_hour.as_ref().unwrap().amount, "25.0000");
    assert_eq!(by_id("CONCRETE").resource_type.label(), "Material");
    assert!(by_id("CONCRETE").flat_price_per_hour.is_none() && by_id("CONCRETE").dated_prices.is_empty());
    let details = sam_domain::resource_details::read(doc).unwrap();
    assert!(details.iter().any(|d| matches!(d, sam_domain::resource_details::Record::Material { resource_id, base_unit, price_per_base_unit: Some(price), .. }
        if resource_id == "CONCRETE" && base_unit == "M3" && price.amount == "85.5000")));
    assert!(details.iter().any(|d| matches!(d, sam_domain::resource_details::Record::MaterialAssignment { activity_id, resource_id, unit, planned, remaining, actual }
        if activity_id == "A1000" && resource_id == "CONCRETE" && unit == "M3" && planned == "40" && remaining == "40" && actual == "0")));
    let a1000 = doc.input.activities.iter().find(|a| a.id == "A1000").unwrap();
    assert_eq!(a1000.resources.len(), 1, "hour assignment only; material quantities live in resource details");
    // The copy enters a store as a copy of a file's project; only its own origin label and a
    // default project that is itself are admitted, and a copy relabelled by hand is not.
    sam_commands::compat_conversion::require_conversion_record(doc, "").unwrap();
    let mut relabelled = doc.clone();
    relabelled.settings.origin = "Sam Scheduler explicit initial profile".into();
    assert!(sam_commands::compat_conversion::require_conversion_record(&relabelled, "").is_err());
    let mut elsewhere = doc.clone();
    elsewhere.settings.default_project = "ELSEWHERE".into();
    assert!(sam_commands::compat_conversion::require_conversion_record(&elsewhere, "").is_err());
    // The source project and its archive are untouched.
    assert_eq!(store.revision_payload("RES-1", 1).unwrap(), source_before);
    assert_eq!(Session::open(&store, "RES-1").unwrap().revision(), 1);
}

#[test]
fn a_single_rate_keeps_the_flat_price_exactly_as_before() {
    let bytes = xer(|x| {
        let t = find(x, "RSRCRATE");
        t.rows.retain(|r| r[0] != "12");
    });
    let mut mapping = map();
    mapping["resources"]["1"].as_object_mut().unwrap().remove("later_rate_ids");
    let plan = serde_json::to_value(prepare(&bytes, mapping).unwrap()).unwrap();
    let crew = &plan["resources"][0]["target"];
    assert_eq!(crew["flat_price_per_hour"]["amount"], "10.0000");
    assert!(crew.get("dated_prices").is_none());
}

#[test]
fn differing_capacities_become_dated_capacities() {
    let bytes = xer(|x| set(x, "RSRCRATE", "12", "max_qty_per_hr", "2"));
    let plan = serde_json::to_value(prepare(&bytes, map()).unwrap()).unwrap();
    let caps = &plan["resources"][0]["target"]["dated_capacities"];
    assert_eq!(caps[0]["units_per_hour"], "1");
    assert_eq!(caps[1], json!({"effective": "2026-12-01 00:00", "units_per_hour": "2"}));
    assert!(plan["resources"][0]["target"].get("capacity_units_per_hour").is_none());
}

/// Nov: no refusal of a file the standard behaviour opens). The values are one of the standard TASKRSRC rows: real-hotel HCSWB4Z6340
///, a Fixed
/// Duration and Units (DT_FixedDUR2) assignment of 241 units over 24 hours at 10.0416666666667, the standard 15-digit rendering
/// of 241/24 = 10.041666...; here on A1010 (24 hours) for the crane. 24 hours at that rate is 241.0000000000008 units,
/// td-rate-survey.txt), so it is admitted with the rate kept and the copy schedules, as the standard behaviour wrote it and on Fixed
/// Duration and Units/Time, the type Schedule also checks. 10.0416666666668 is beyond the standard precision; on a Not Started
/// activity with no dates of its own the standard behaviour recomputes the rate from the units, so it is admitted at 10.0416666666667.
#[test]
fn a_compat_task_dependent_rate_past_nine_places_is_admitted_and_scheduled() {
    let with = |duration_type: &'static str, rate: &'static str| xer(move |x| {
        set(x, "TASK", "10002", "duration_type", duration_type);
        for (field, value) in [("remain_qty", "241"), ("target_qty", "241"), ("remain_qty_per_hr", rate), ("target_qty_per_hr", rate),
            ("target_cost", "6025.0000"), ("remain_cost", "6025.0000")] {
            set(x, "TASKRSRC", "102", field, value);
        }
    });
    for duration_type in ["DT_FixedDUR2", "DT_FixedDrtn"] {
        let bytes = with(duration_type, "10.0416666666667");
        let mut mapping = map();
        mapping["xer_sha256"] = sam_domain::sha256(&bytes).into();
        let mut store = load(&bytes, "td-rate.db");
        let plan = resource_copy::prepare(&store, "RES-1", serde_json::from_value(mapping).unwrap())
.unwrap_or_else(|e| panic!("{duration_type}: prepare: {e}"));
        let review = serde_json::to_vec(&plan).unwrap();
        resource_copy::apply(&mut store, "RES-1", &review, &sam_domain::sha256(&review)).unwrap_or_else(|e| panic!("{duration_type}: apply: {e}"));
        let mut copy = Session::open(&store, "RES-COPY").unwrap();
        let a1010 = copy.document().input.activities.iter().find(|a| a.id == "A1010").unwrap().clone();
        let crane = sam_domain::assignments::ResourceAssignment::read(&a1010.resources[0]).unwrap();
        assert_eq!((crane.resource_id.as_str(), crane.fixed_units_per_hour.as_deref(), crane.planned_units_hours.as_str()),
            ("CRANE", Some("10.0416666666667"), "241"), "{duration_type}: the rate is kept as the standard behaviour wrote it");
        copy.schedule().unwrap_or_else(|e| panic!("{duration_type}: schedule: {e}"));
        let results = &copy.state().calculation.as_ref().unwrap().activities;
        let values = &results.iter().find(|r| r.key.activity == "A1010").unwrap().values;
        let allocations: Vec<sam_domain::assignments::ResourceCalculation> =
            serde_json::from_str(&values[sam_domain::assignments::RESULT_FIELD]).unwrap();
        assert_eq!(allocations[0].planned_units_per_hour, "241/24", "{duration_type}: Schedule spreads the units over the duration exactly");
    }
    // One place past the standard precision is admitted too: The 25.12 release's import of a Task Dependent assignment that holds no dates of its
    // own on a Not Started activity gives it its units over the activity's duration, whatever rate the file holds (row 61 A1080
    // EXC, all four duration types; resource_copy.rs `import_rate`). The copy reads 10.0416666666667, not the file's...668.
    let recomputed = prepare(&with("DT_FixedDrtn", "10.0416666666668"), map()).unwrap_or_else(|e| panic!("one place past the standard precision: {e}"));
    let text = serde_json::to_string(&recomputed).unwrap();
    assert!(text.contains("10.0416666666667") && !text.contains("10.0416666666668"), "the rate is the standard units over duration");
}

fn refused(label: &str, bytes: Vec<u8>, mapping: Value, expect: &str) {
    match prepare(&bytes, mapping) {
        Ok(_) => panic!("{label}: admitted"),
        Err(e) => assert!(e.contains(expect), "{label}: {e}"),
    }
}

#[test]
fn every_resource_and_rate_field_outside_the_profile_is_refused_in_plain_words() {
    let m = map;
    refused("type", xer(|x| set(x, "RSRC", "1", "rsrc_type", "RT_Foo")), m(), "outside the Labor, Nonlabor and Material profile");
    // A resource parent is admitted since B29 XER-ROLES-2 (the resource hierarchy).
    refused("role", xer(|x| set(x, "RSRC", "1", "role_id", "5")), m(), "primary role 5");
    // Shifts are admitted since B15 SHIFTS-3; a shift the file does not hold is refused.
    refused("shift", xer(|x| set(x, "RSRC", "1", "shift_id", "5")), m(), "is not in SHIFT");
    // Overtime is admitted since B15 SHIFTS-3.
    refused("quantity type", xer(|x| set(x, "RSRC", "1", "cost_qty_type", "QT_Day")), m(), "hourly base rates");
    refused("invalid active flag", xer(|x| set(x, "RSRC", "1", "active_flag", "?")), m(), "RSRC.active_flag");
    refused("labor unit", xer(|x| set(x, "RSRC", "1", "unit_id", "7")), m(), "belongs to Material only");
    refused("material without unit", xer(|x| set(x, "RSRC", "3", "unit_id", "")), m(), "must have one");
    // Shift periods are admitted with a shift since B15 SHIFTS-3; without one they are refused.
    refused("shift period", xer(|x| set(x, "RSRCRATE", "11", "shift_period_id", "9")), m(), "has no shift");
    // Price types 2 to 5 are admitted since RES-RATES.
    refused("duplicate time", xer(|x| set(x, "RSRCRATE", "12", "start_date", "2024-01-01 00:00")), m(), "same effective time");
    // A rate's effective minute is kept, not refused: The standard behaviour writes the minute of the import for a rate that had no date and holds it
    // (fz-s3133896; review F34-1, resource_copy.rs `whole_hour`).
    let half = prepare(&xer(|x| set(x, "RSRCRATE", "12", "start_date", "2026-12-01 00:30")), m()).unwrap_or_else(|e| panic!("half hour: {e}"));
    assert!(serde_json::to_string(&half).unwrap().contains("2026-12-01 00:30"), "the effective minute is kept");
    refused("late first rate", xer(|x| set(x, "RSRCRATE", "11", "start_date", "2026-11-10 00:00")), m(), "earliest rate must already be effective");
    refused("blank capacity mix", xer(|x| set(x, "RSRCRATE", "12", "max_qty_per_hr", "")), m(), "must all state a capacity");
    refused("material two rates", xer(|x| find(x, "RSRCRATE").rows.push(["32", "3", "", "90.0000", "2025-01-01 00:00", "", "0.0000", "0.0000", "0.0000", "0.0000"].map(String::from).to_vec())),
        { let mut v = m(); v["resources"]["3"]["later_rate_ids"] = json!(["32"]); v }, "one price per unit");
    // r19: a Material resource's capacity or calendar is not refused in the copy since lpcmd (95089ed94).
    prepare(&xer(|x| set(x, "RSRCRATE", "31", "max_qty_per_hr", "4")), m()).unwrap_or_else(|e| panic!("material capacity: {e}"));
    refused("unit missing", xer(|x| find(x, "UMEASURE").rows.clear()), m(), "matches 0 UMEASURE rows");
    let mut wrong = m();
    wrong["resources"]["3"]["source_unit_id"] = json!("8");
    refused("unit mapping", xer(|_| {}), wrong, "reviewed unit of measure differs");
    let mut none = m();
    none["resources"]["3"].as_object_mut().unwrap().remove("target_unit_id");
    refused("unit target", xer(|_| {}), none, "target_unit_id");
    let mut stray = m();
    stray["resources"]["2"]["source_unit_id"] = json!("7");
    refused("unit on equipment", xer(|_| {}), stray, "not Material");
    let mut missing = m();
    missing["resources"]["1"].as_object_mut().unwrap().remove("later_rate_ids");
    refused("rate not named", xer(|_| {}), missing, "every effective rate");
    let mut swapped = m();
    swapped["resources"]["1"]["source_rate_id"] = json!("12");
    swapped["resources"]["1"]["later_rate_ids"] = json!(["11"]);
    refused("earliest rate not first", xer(|_| {}), swapped, "reviewed rate identities differ");
}

#[test]
fn period_actuals_are_refused_with_their_profile_named() {
    // Roles moved to EXCHANGE-003-ROLES (xer_role_admission_contract.rs); period actuals stay separate.
    let bytes = xer(|x| x.tables.push(table("TRSRCFIN", &["taskrsrc_id"], &[&["101"]])));
    refused("period actuals", bytes, map(), "TRSRCFIN");
    // A role table with no reviewed roles is refused in plain words, never ignored.
    let bytes = xer(|x| x.tables.push(table("ROLES", &["role_id", "role_name"], &[&["5", "Foreman"]])));
    refused("ROLES", bytes, map(), "every role");
}

#[test]
fn every_assignment_field_outside_the_profile_is_refused() {
    let m = map;
    refused("role", xer(|x| set(x, "TASKRSRC", "101", "role_id", "5")), m(), "role 5 is not in the reviewed roles");
    refused("type", xer(|x| set(x, "TASKRSRC", "101", "rsrc_type", "RT_Equip")), m(), "unsupported work type");
    // Price types 2 to 5 are admitted since RES-RATES; this resource has no price of type 2.
    refused("price type", xer(|x| set(x, "TASKRSRC", "101", "rate_type", "COST_PER_QTY2")), m(), "matches none of the resource's reviewed rates");
    refused("actual units", xer(|x| set(x, "TASKRSRC", "101", "act_reg_qty", "2")), m(), "on an activity that has not started");
    refused("curve", xer(|x| set(x, "TASKRSRC", "101", "curv_id", "3")), m(), "not an admitted curve");
    refused("cost mismatch", xer(|x| set(x, "TASKRSRC", "102", "target_cost", "599.0000")), m(), "disagree");
    refused("material price mismatch", xer(|x| set(x, "TASKRSRC", "103", "cost_per_qty", "86.0000")), m(), "disagree");
    refused("material rate per hour", xer(|x| set(x, "TASKRSRC", "103", "target_qty_per_hr", "1")), m(), "units per time");
    refused("price matches no rate", xer(|x| set(x, "TASKRSRC", "101", "cost_per_qty", "11.0000")), m(), "matches none of the resource's reviewed rates");
    refused("duplicate pair", xer(|x| find(x, "TASKRSRC").rows.push(["104", "10001", "1000", "Y", "", "", "1", "16", "16", "1", "1", "0", "0", "10.0000", "160.0000", "0.0000", "0.0000", "160.0000", "Y", "COST_PER_QTY", "RT_Labor", "ST_Rsrc"].map(String::from).to_vec())),
        { let mut v = m(); v["assignments"]["104"] = json!({"source_task_id": "10001", "source_resource_id": "1", "target_activity_id": "A1000"}); v }, "multiple rows for the same task and resource");
    let mut wrong = m();
    wrong["assignments"]["101"]["target_activity_id"] = json!("A1010");
    refused("identity", xer(|_| {}), wrong, "differs from XER");
}

#[test]
fn a_unit_dictionary_without_a_material_resource_does_not_block_admission() {
    let bytes = xer(|x| {
        find(x, "RSRC").rows.retain(|r| r[0] != "3");
        find(x, "RSRCRATE").rows.retain(|r| r[1] != "3");
        find(x, "TASKRSRC").rows.retain(|r| r[6] != "3");
    });
    let mut mapping = map();
    mapping["resources"].as_object_mut().unwrap().remove("3");
    mapping["assignments"].as_object_mut().unwrap().remove("103");
    let plan = serde_json::to_value(prepare(&bytes, mapping).unwrap()).unwrap();
    assert!(plan.get("material_details").is_none());
    assert_eq!(plan["source_archived_tables"]["UMEASURE"], 1);
}

/// Writes one Schedule Options value into a project's stored head and every stored revision, as a
/// store written by an earlier build holds it. The payload and its checksum are replaced together
/// (as baseline_admission_contract does), so the store reads it as an intact legacy row.
fn stored_as_an_earlier_build_saved_it(store: &Workspace, id: &str, progress_mode: &str) {
    let mut state = store.load(id).unwrap().state;
    state.document.settings.progress_mode = progress_mode.into();
    let raw = serde_json::to_string(&state).unwrap();
    let hash = sam_domain::sha256(raw.as_bytes());
    let c = rusqlite::Connection::open(store.path()).unwrap();
    for table in ["projects", "revisions"] {
        let rows = c.execute(&format!("UPDATE {table} SET payload=?1,sha256=?2 WHERE project_id=?3"), rusqlite::params![raw, hash, id]).unwrap();
        assert!(rows > 0, "{id} has rows in {table}");
    }
}

/// came from, including a value no rule covers (both progress flags Y, as in the retained
/// gentrial1-02, 04 and 09). Like that file's own project, and as earlier builds admitted it, the
/// copy still recovers, restores and comes back in as a Sam document; the open-route option check
/// governs only native and converted projects, which still refuse the same value.
///
/// the copy from the same Y/Y file through the reviewed route, then gives the copy and its source
/// is written after the copy is made because the copy's Preview compares the source with a fresh
/// import of its XER, which now reads Retained Logic.
#[test]
fn a_copy_holding_a_value_the_compat_rules_do_not_cover_still_recovers_restores_and_imports() {
    use sam_commands::compat_conversion::{self, CONVERTED_ORIGIN};
    let unmapped = "source:unmapped_progress_combination";
    let bytes = xer(|x| {
        let t = find(x, "SCHEDOPTIONS");
        for field in ["sched_retained_logic", "sched_progress_override"] {
            let col = t.field(field).unwrap();
            for row in &mut t.rows {
                row[col] = "Y".into();
            }
        }
    });
    let mut mapping = map();
    mapping["xer_sha256"] = sam_domain::sha256(&bytes).into();
    let mut store = load(&bytes, "unmapped.db");
    let plan = resource_copy::prepare(&store, "RES-1", serde_json::from_value(mapping).unwrap()).unwrap();
    let review = serde_json::to_vec(&plan).unwrap();
    let hash = sam_domain::sha256(&review);
    let receipt = resource_copy::apply(&mut store, "RES-1", &review, &hash).unwrap();
    assert_eq!((receipt.project_id.as_str(), receipt.revision), ("RES-COPY", 1));
    for id in ["RES-1", "RES-COPY"] {
        stored_as_an_earlier_build_saved_it(&store, id, unmapped);
    }
    assert_eq!(Session::open(&store, "RES-1").unwrap().document().settings.progress_mode, unmapped, "the file's own project holds the value");

    let mut copy = Session::open(&store, "RES-COPY").unwrap();
    let doc = copy.document().clone();
    assert_eq!(doc.settings.progress_mode, unmapped, "the copy keeps the file's options");
    assert_eq!(doc.settings.origin, compat_conversion::RESOURCE_COPY_ORIGIN);
    assert!(doc.native_compat.is_none() && doc.source_xer.is_none() && doc.original_source_xer.is_none());
    compat_conversion::require_conversion_record(&doc, "Nothing was restored.").unwrap();

    // Recover (the head-independent route) and restore (staged as an undoable edit) its revision.
    let recovered = Session::recover(&store, "RES-COPY", 1).unwrap_or_else(|e| panic!("recover: {e}"));
    assert_eq!(recovered.document().settings.progress_mode, unmapped);
    copy.restore(&store, 1).unwrap_or_else(|e| panic!("restore: {e}"));
    assert_eq!(copy.document().settings.progress_mode, unmapped);
    assert_eq!(store.list().unwrap().len(), 2, "recover and restore stage only; nothing new is saved");

    // A Sam JSON file of the copy imports, alone and in a batch.
    let file = path("copy.sam.json");
    std::fs::write(&file, serde_json::to_vec(&doc).unwrap()).unwrap();
    let imported = sam_commands::import_project(&file).unwrap_or_else(|e| panic!("JSON import: {e}"));
    assert_eq!(imported.settings.progress_mode, unmapped);
    let mut other = Workspace::create(&path("batch.db")).unwrap();
    sam_commands::import_workspace_projects(&mut other, vec![doc.clone()]).unwrap_or_else(|e| panic!("batch import: {e}"));
    assert_eq!(Session::open(&other, "RES-COPY").unwrap().document().settings.progress_mode, unmapped);

    // The same value on a native or a converted project is still invalid data, refused in the
    // dialog's words with nothing restored.
    let mut native = doc.clone();
    native.native_compat = Some(sam_domain::workspace::NativeCompat::Created);
    let mut converted = doc;
    converted.settings.origin = CONVERTED_ORIGIN.into();
    for (label, forged) in [("native", native), ("converted", converted)] {
        let error = compat_conversion::require_conversion_record(&forged, "Nothing was restored.").unwrap_err();
        assert!(error.contains("do not cover") && error.contains("When scheduling progressed activities use") && error.contains("Nothing was restored"), "{label}: {error}");
    }
}
