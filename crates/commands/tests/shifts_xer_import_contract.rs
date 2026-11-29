//! Resource shifts through an XER: a hand-written file from the standard XER data map (SHIFT, SHIFTPER,
//! RSRC.shift_id, RSRCRATE.shift_period_id) imports without the old "Unmodeled table SHIFT" refusal, the reviewed copy
//! carries the shift into SAM's model, and the XER writer returns the same tables and columns.
//! RSRCRATE.shift_period_id has not been seen in an export yet (held-out capture R12): its reading is unverified.
#![allow(dead_code)]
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
    let dir = std::env::temp_dir().join(format!("sam-shifts-xer-{}", std::process::id()));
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


fn load(bytes: &[u8], name: &str) -> Workspace {
    let imported = project_import::preview(bytes.to_vec(), TextEncoding::Windows1252, context()).unwrap_or_else(|e| panic!("import: {e}"));
    let mut store = Workspace::create(&path(name)).unwrap();
    Session::new(imported.document).unwrap().save(&mut store).unwrap();
    store
}

const SHIFT: &[&str] = &["shift_id", "shift_name"];
const SHIFTPER: &[&str] = &["shift_period_id", "shift_id", "shift_start_hr_num"];

/// Labor "1" on shift 1 (periods 5 at hour 6 and 6 at hour 18), two dates of rates per period; no assignment.
fn shifted() -> Vec<u8> {
    let mut x = native();
    x.tables.insert(0, table("CURRTYPE", &["curr_id", "curr_short_name", "curr_type"], &[&["1", "CAD", "Canadian Dollar"]]));
    x.tables.push(table("SHIFT", SHIFT, &[&["1", "Day and evening"]]));
    x.tables.push(table("SHIFTPER", SHIFTPER, &[&["5", "1", "6"], &["6", "1", "18"]]));
    x.tables.push(table("RSRC", RSRC, &[
        &["1", "", "", "", "1", "Crew", "CREW", "1", "QT_Hour", "", "Y", "N", "1", "", "RT_Labor"],
    ]));
    x.tables.push(table("RSRCRATE", RATE, &[
        &["11", "1", "1", "10.0000", "2024-01-01 00:00", "5", "0.0000", "0.0000", "0.0000", "0.0000"],
        &["12", "1", "2", "15.0000", "2024-01-01 00:00", "6", "0.0000", "0.0000", "0.0000", "0.0000"],
        &["13", "1", "1", "11.0000", "2026-12-01 00:00", "5", "0.0000", "0.0000", "0.0000", "0.0000"],
        &["14", "1", "2", "16.0000", "2026-12-01 00:00", "6", "0.0000", "0.0000", "0.0000", "0.0000"],
    ]));
    // tfR2: the reviewed copy needs at least one assignment to review (resource_copy: "every resource, every effective rate, and
    // every assignment"), so the file assigns the crew to the first activity.
    x.tables.push(table("TASKRSRC", TASKRSRC, &[
        &["101", "10001", "1000", "Y", "", "", "1", "16", "16", "1", "1", "0", "0", "10.0000", "160.0000", "0.0000", "0.0000", "160.0000", "Y", "COST_PER_QTY", "RT_Labor", "ST_Rsrc"],
    ]));
    serialize(x)
}

fn map(bytes: &[u8]) -> Value {
    json!({
        "source_revision": 1, "xer_sha256": sam_domain::sha256(bytes), "source_project_id": "1000",
        "destination_id": "SHF-COPY", "destination_name": "Shift copy",
        "resources": {
            "1": {"source_rate_id": "11", "later_rate_ids": ["12", "13", "14"], "source_currency_id": "1",
                  "target_resource_id": "CREW", "target_shift_id": "DAYEVE"}
        },
        "assignments": {
            "101": {"source_task_id": "10001", "source_resource_id": "1", "target_activity_id": "A1000"}
        }
    })
}

/// period, so a file that levels while scheduling is admitted too.
#[test]
fn a_file_with_shift_tables_is_admitted_whether_or_not_it_levels_while_scheduling() {
    let bytes = shifted();
    let plain = project_import::preview_source(bytes.clone(), TextEncoding::Windows1252, context()).unwrap();
    assert!(plain.report.calculation_blockers.iter().all(|b| !b.contains("SHIFT")), "{:?}", plain.report.calculation_blockers);
    let mut leveling = context();
    leveling.level_during_scheduling = true;
    let leveled = project_import::preview_source(bytes, TextEncoding::Windows1252, leveling).unwrap();
    assert!(leveled.report.calculation_blockers.iter().all(|b| !b.contains("SHIFT")),
        "shift limits are applied while scheduling levels: {:?}", leveled.report.calculation_blockers);
}

#[test]
fn the_reviewed_copy_carries_the_shift_and_the_writer_returns_the_same_tables() {
    let bytes = shifted();
    let mut store = load(&bytes, "shifted.db");
    let plan = resource_copy::prepare(&store, "RES-1", serde_json::from_value(map(&bytes)).unwrap()).unwrap();
    let review = serde_json::to_vec(&plan).unwrap();
    resource_copy::apply(&mut store, "RES-1", &review, &sam_domain::sha256(&review)).unwrap();
    let copy = Session::open(&store, "SHF-COPY").unwrap();
    let doc = copy.document();
    let catalog = sam_domain::shifts::catalog(doc);
    assert_eq!(catalog.len(), 1);
    assert_eq!((catalog[0].id.as_str(), catalog[0].name.as_str(), catalog[0].period_starts.clone()), ("DAYEVE", "Day and evening", vec![6, 18]));
    let crew = doc.resource_directory.iter().find(|r| r.id == "CREW").unwrap();
    let carried = crew.shift.as_ref().expect("the resource carries its shift");
    assert_eq!(carried.shift_id, "DAYEVE");
    let rows: Vec<_> = carried.rates.iter().map(|r| (r.effective.as_str(), r.period_start, r.price_per_hour.amount.as_str(), r.max_units_per_hour.as_deref())).collect();
    assert_eq!(rows, [
        ("2024-01-01 00:00", 6, "10.0000", Some("1")), ("2024-01-01 00:00", 18, "15.0000", Some("2")),
        ("2026-12-01 00:00", 6, "11.0000", Some("1")), ("2026-12-01 00:00", 18, "16.0000", Some("2")),
    ]);
    // Export: SHIFT, SHIFTPER, RSRC.shift_id and RSRCRATE.shift_period_id come back, in the standard column order.
    let out = sam_exchange::project_export::export(doc, "2026-11-07", "CAD").unwrap().bytes;
    let x = XerDocument::parse(out, TextEncoding::Windows1252).unwrap();
    let cell = |table: &str, row: usize, field: &str| {
        let t = x.table(table).unwrap();
        t.rows[row][t.field(field).unwrap()].clone()
    };
    assert_eq!(x.table("SHIFT").unwrap().fields, SHIFT);
    assert_eq!(x.table("SHIFTPER").unwrap().fields, SHIFTPER);
    assert_eq!(cell("SHIFT", 0, "shift_name"), "Day and evening");
    assert_eq!((cell("SHIFTPER", 0, "shift_start_hr_num"), cell("SHIFTPER", 1, "shift_start_hr_num")), ("6".to_owned(), "18".to_owned()));
    assert_eq!(cell("RSRC", 0, "shift_id"), cell("SHIFT", 0, "shift_id"));
    assert_eq!(x.table("RSRCRATE").unwrap().rows.len(), 4);
    for row in 0..4 {
        assert_eq!(cell("RSRCRATE", row, "shift_period_id"), cell("SHIFTPER", row % 2, "shift_period_id"));
    }
}
