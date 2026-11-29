//! Financial periods and stored period performance (FIN-PERIOD-3): the XER writer's FINTMPL and FINDATES,
//! reviewed admission of FINTMPL, FINDATES and TRSRCFIN through the resource copy, and the usage spreadsheet
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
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
    let dir = std::env::temp_dir().join(format!("sam-fin-period-admission-{}", std::process::id()));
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

const FINTMPL: &[&str] = &["fintmpl_id", "fintmpl_name", "default_flag"];
const FINDATES: &[&str] = &["fin_dates_id", "fin_dates_name", "start_date", "end_date", "fintmpl_id"];
const TRSRCFIN: &[&str] = &["fin_dates_id", "taskrsrc_id", "task_id", "proj_id", "act_qty", "act_cost"];

fn with_periods(x: &mut XerDocument, performance: &[&[&str]]) {
    x.tables.push(table("FINTMPL", FINTMPL, &[&["7", "Fiscal", "N"]]));
    x.tables.push(table("FINDATES", FINDATES, &[
        // Both periods end before the Data Date: SAM stores performance only for ended periods
        //.
        &["91", "September", "2026-09-01 00:00", "2026-09-30 23:59", "7"],
        &["92", "October", "2026-10-01 00:00", "2026-10-31 23:59", "7"],
    ]));
    if !performance.is_empty() {
        x.tables.push(table("TRSRCFIN", TRSRCFIN, performance));
    }
}

fn admitted_copy(bytes: &[u8]) -> Result<Session, String> {
    let mut mapping = map();
    mapping["xer_sha256"] = sam_domain::sha256(bytes).into();
    let mut store = load(bytes, "admit.db");
    let mapping = serde_json::from_value(mapping).map_err(|e| e.to_string())?;
    let plan = resource_copy::prepare(&store, "RES-1", mapping)?;
    let review = serde_json::to_vec(&plan).unwrap();
    let hash = sam_domain::sha256(&review);
    resource_copy::apply(&mut store, "RES-1", &review, &hash)?;
    Session::open(&store, "RES-COPY").map_err(|e| e.to_string())
}

fn performance_of(records: &[sam_domain::finance::Record], period: &str) -> Vec<sam_domain::finance_periods::PeriodRow> {
    records.iter().find_map(|r| match r {
        sam_domain::finance::Record::PeriodPerformance { period_id, rows, .. } if period_id == period => Some(rows.clone()),
        _ => None,
    }).unwrap_or_default()
}

#[test]
fn the_copy_ignores_fintmpl_and_findates_as_compat_does() {
    // The 25.12 release ignores FINTMPL, FINDATES and PROJECT.fintmpl_id in an imported XER.
    let bytes = xer(|x| with_periods(x, &[]));
    let copy = admitted_copy(&bytes).unwrap();
    let records = sam_domain::finance::read(copy.document()).unwrap();
    assert!(records.is_empty(), "{records:?}");
}

#[test]
fn performance_rows_name_periods_the_copy_does_not_hold_and_are_refused_in_plain_words() {
    let refuse = |label: &str, edit: fn(&mut XerDocument), expect: &str| {
        let err = admitted_copy(&xer(edit)).err().unwrap_or_else(|| panic!("{label} was admitted"));
        assert!(err.contains(expect), "{label}: {err}");
    };
    refuse("performance for a period", |x| with_periods(x, &[&["91", "101", "10001", "1000", "1", ""]]), "FINDATES does not hold");
    refuse("performance without its period column", |x| {
        x.tables.push(table("TRSRCFIN", &["taskrsrc_id"], &[&["101"]]));
    }, "TRSRCFIN");
}

fn finance_session() -> Session {
    let mut s = Session::new(sam_commands::new_document("FP3", "Periods", "2025-01-06 08:00").unwrap()).unwrap();
    let save = |record: Value| json!({"command":"edit_finance","edit":{"operation":"save","record":record,"replace":false}});
    for c in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Activity","wbs":"ROOT","duration_hours":8}),
        json!({"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"12.5","remaining_units_hours":"12.5"}),
        save(json!({"kind":"sam_financial_calendar_v1","id":"FY","name":"Fiscal"})),
        save(json!({"kind":"sam_financial_period_v1","id":"PA","calendar_id":"FY","name":"Dec","start":"2024-12-01","end":"2024-12-31"})),
        save(json!({"kind":"sam_financial_period_v1","id":"PB","calendar_id":"FY","name":"Early Jan","start":"2025-01-01","end":"2025-01-05"})),
    ] {
        reviewed_seed::run(&mut s, c);
    }
    s
}

#[test]
fn usage_spreadsheet_columns_are_the_periods_and_keep_the_hours_outside_them() {
    use sam_domain::usage_grid::{Request, Timescale};
    let mut s = finance_session();
    let grid = sam_commands::usage_grid::by_financial_period(s.document(), None, &Request::new(Timescale::Week)).unwrap();
    // Every hour is on 2025-01-06, which no period holds: it all lands in the last column.
    let labels: Vec<_> = grid.buckets.iter().map(|b| b.label.as_str()).collect();
    assert_eq!(labels, ["Dec", "Early Jan", sam_commands::usage_grid::OUTSIDE_PERIODS]);
    let row = grid.rows.iter().find(|r| r.activity_id.is_none()).unwrap();
    assert_eq!(row.planned_units_hours, ["0", "0", row.total_planned_units_hours.as_str()]);
    assert_eq!(row.total_planned_units_hours, "25/2");
    // A period that holds the day takes the hours and no outside column appears.
    reviewed_seed::run(&mut s, json!({"command":"edit_finance","edit":{"operation":"save","record":
        {"kind":"sam_financial_period_v1","id":"PC","calendar_id":"FY","name":"Rest of Jan","start":"2025-01-06","end":"2025-01-31"},"replace":false}}));
    let grid = sam_commands::usage_grid::by_financial_period(s.document(), Some("FY"), &Request { timescale: Timescale::Day, from: None, to: None, cumulative: true }).unwrap();
    assert_eq!(grid.buckets.len(), 3);
    let row = grid.rows.iter().find(|r| r.activity_id.is_none()).unwrap();
    assert_eq!(row.planned_units_hours, ["0", "0", "25/2"]);
    assert!(sam_commands::usage_grid::by_financial_period(s.document(), Some("NOPE"), &Request::new(Timescale::Day)).is_err());
}

#[test]
fn the_xer_writer_carries_periods_and_refuses_funding() {
    let mut s = finance_session();
    let bytes = sam_exchange::project_export::export(s.document(), "2025-01-06", "CAD").unwrap().bytes;
    let x = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    let template = x.table("FINTMPL").unwrap();
    // The calendar is not the default here; the standard behaviour writes FINDATES rows only for periods that hold stored performance.
    assert_eq!(template.rows, [["7001", "Fiscal", "N"]]);
    assert!(x.table("FINDATES").is_err(), "no period holds stored performance, so none is written");
    // Funding has no XER table: the export still refuses it, in words.
    reviewed_seed::run(&mut s, json!({"command":"edit_finance","edit":{"operation":"save","record":
        {"kind":"sam_funding_source_v1","id":"F","name":"Fund","parent_id":null},"replace":false}}));
    let err = sam_exchange::project_export::export(s.document(), "2025-01-06", "CAD").err().unwrap();
    assert!(err.contains("funding"), "{err}");
}
