//! file's own RSRC / RSRCRATE / ROLES / ROLERATE row, every other cell
//! and row as the file had it; what the export cannot write back is refused where it is made, never silently lost.
//! Written, not run.
#[allow(dead_code)]
mod reviewed_seed {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs"));
}
use sam_commands::Session;
use sam_exchange::{
    TextEncoding, XerDocument,
    project_import::{self, ImportContext},
};
use serde_json::{Value, json};

fn context() -> ImportContext {
    ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

fn run(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}

/// The file text of a native project as the standard behaviour writes an unscheduled one: SAM's own calculated columns blanked.
fn unscheduled(bytes: Vec<u8>) -> Vec<u8> {
    let mut x = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    let t = x.tables.iter_mut().find(|t| t.name == "TASK").unwrap();
    for f in ["early_start_date", "early_end_date", "late_start_date", "late_end_date", "total_float_hr_cnt", "free_float_hr_cnt"] {
        if let Ok(i) = t.field(f) {
            for row in &mut t.rows {
                row[i] = String::new();
            }
        }
    }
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

/// Two activities; Labor resources RES1 (assigned to A1000) and RES2 (assigned to nothing), each at a flat 50/h; role
/// ENG (Engineer) priced 70/h from the project's start.
fn source() -> Vec<u8> {
    let d = sam_commands::new_document("WB-1", "Write-back case", "2026-11-09 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    for (id, hours) in [("A1000", 16), ("A1010", 24)] {
        run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":format!("Task {id}"),"wbs":"ROOT","duration_hours":hours}));
    }
    for id in ["RES1", "RES2"] {
        run(&mut s, json!({"command":"add_resource","id":id,"name":id,"resource_type":"labor"}));
        run(&mut s, json!({"command":"set_resource_price","resource_id":id,"price":{"currency":"USD","amount":"50"}}));
    }
    run(&mut s, json!({"command":"add_resource_assignment","activity_id":"A1000","resource_id":"RES1","planned_units_hours":"16","remaining_units_hours":"16"}));
    run(&mut s, json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_resource_role_v1","id":"ENG","name":"Engineer"},"replace":false}}));
    run(&mut s, json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_role_rates_v1","role_id":"ENG","rates":[{"effective":"2026-11-09 08:00","price_per_hour":{"currency":"USD","amount":"70"}}]},"replace":false}}));
    unscheduled(sam_exchange::project_export::export(s.document(), "2026-11-07", "USD").unwrap().bytes)
}

fn imported(bytes: &[u8]) -> Session {
    Session::new(project_import::preview(bytes.to_vec(), TextEncoding::Windows1252, context()).unwrap().document).unwrap()
}

fn table(bytes: &[u8], name: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let x = XerDocument::parse(bytes.to_vec(), TextEncoding::Windows1252).unwrap();
    x.table(name).map(|t| (t.fields.clone(), t.rows.clone())).unwrap_or_default()
}

/// The `table` row whose `key` cell is `value`, as column -> cell.
fn row_where(bytes: &[u8], name: &str, key: &str, value: &str) -> std::collections::BTreeMap<String, String> {
    let (fields, rows) = table(bytes, name);
    let k = fields.iter().position(|f| f == key).unwrap();
    let row = rows.iter().find(|r| r[k] == value).unwrap_or_else(|| panic!("{name} row {key}={value}"));
    fields.iter().cloned().zip(row.iter().cloned()).collect()
}

fn export(s: &Session) -> Vec<u8> {
    sam_exchange::source_schedule::export(s.document(), None).unwrap().bytes
}

/// Every cell of `row` but `changed` is as in `was`.
fn only_changed(was: &std::collections::BTreeMap<String, String>, row: &std::collections::BTreeMap<String, String>, changed: &[&str]) {
    for (column, cell) in was {
        if !changed.contains(&column.as_str()) {
            assert_eq!(row.get(column), Some(cell), "{column} is as the file had it");
        }
    }
}

fn number(cell: &str) -> f64 {
    cell.parse().unwrap_or_else(|_| panic!("{cell:?} is a number"))
}

#[test]
fn a_resource_name_edited_on_an_imported_project_is_written_into_the_files_own_rsrc_row() {
    sam_commands::resource_copy::install_baseline_typer();
    let bytes = source();
    let mut s = imported(&bytes);
    run(&mut s, json!({"command":"edit_resource","id":"RES1","name":"Crew one","resource_type":"labor"}));
    let out = export(&s);
    let (was, now) = (row_where(&bytes, "RSRC", "rsrc_short_name", "RES1"), row_where(&out, "RSRC", "rsrc_short_name", "RES1"));
    assert_eq!(now["rsrc_name"], "Crew one");
    only_changed(&was, &now, &["rsrc_name"]);
    assert_eq!(table(&out, "RSRC").1.len(), table(&bytes, "RSRC").1.len(), "changed in place, no row added");
    assert_eq!(table(&out, "RSRCRATE").1, table(&bytes, "RSRCRATE").1, "the rates are as the file had them");
}

#[test]
fn a_resource_price_edited_on_an_imported_project_is_written_into_the_files_own_rsrcrate_row() {
    sam_commands::resource_copy::install_baseline_typer();
    let bytes = source();
    let rsrc = row_where(&bytes, "RSRC", "rsrc_short_name", "RES1")["rsrc_id"].clone();
    let mut s = imported(&bytes);
    run(&mut s, json!({"command":"set_resource_price","resource_id":"RES1","price":{"currency":"USD","amount":"65"}}));
    let out = export(&s);
    let (was, now) = (row_where(&bytes, "RSRCRATE", "rsrc_id", &rsrc), row_where(&out, "RSRCRATE", "rsrc_id", &rsrc));
    assert_eq!(number(&now["cost_per_qty"]), 65.0);
    only_changed(&was, &now, &["cost_per_qty"]);
    assert_eq!(table(&out, "RSRCRATE").1.len(), table(&bytes, "RSRCRATE").1.len(), "the file's rate row is changed in place");
    assert_eq!(table(&out, "RSRC").1, table(&bytes, "RSRC").1, "the resource rows are as the file had them");
}

#[test]
fn a_role_name_edited_on_an_imported_project_is_written_into_the_files_own_roles_row() {
    sam_commands::resource_copy::install_baseline_typer();
    let bytes = source();
    let mut s = imported(&bytes);
    run(&mut s, json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_resource_role_v1","id":"ENG","name":"Lead engineer"},"replace":true}}));
    let out = export(&s);
    let (was, now) = (row_where(&bytes, "ROLES", "role_short_name", "ENG"), row_where(&out, "ROLES", "role_short_name", "ENG"));
    assert_eq!(now["role_name"], "Lead engineer");
    only_changed(&was, &now, &["role_name"]);
    assert_eq!(table(&out, "ROLES").1.len(), table(&bytes, "ROLES").1.len());
    assert_eq!(table(&out, "ROLERATE").1, table(&bytes, "ROLERATE").1, "the role's rates are as the file had them");
}

#[test]
fn a_role_rate_edited_on_an_imported_project_is_written_into_the_files_own_rolerate_row() {
    sam_commands::resource_copy::install_baseline_typer();
    let bytes = source();
    let role = row_where(&bytes, "ROLES", "role_short_name", "ENG")["role_id"].clone();
    let mut s = imported(&bytes);
    // The rates as SAM types them from the file, with the price changed.
    let typed = sam_commands::resource_copy::view_records(s.document()).unwrap();
    let mut rates = typed.iter()
.find_map(|r| match r { sam_domain::resource_details::Record::RoleRates { role_id, rates } if role_id == "ENG" => Some(rates.clone()), _ => None })
.expect("the file's role rates are typed");
    rates[0].price_per_hour.amount = "80".into();
    run(&mut s, json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_role_rates_v1","role_id":"ENG","rates":rates},"replace":true}}));
    let out = export(&s);
    let (was, now) = (row_where(&bytes, "ROLERATE", "role_id", &role), row_where(&out, "ROLERATE", "role_id", &role));
    assert_eq!(number(&now["cost_per_qty"]), 80.0);
    only_changed(&was, &now, &["cost_per_qty"]);
    assert_eq!(table(&out, "ROLERATE").1.len(), table(&bytes, "ROLERATE").1.len(), "the file's rate row is changed in place");
}

#[test]
fn what_the_export_cannot_write_back_is_refused_and_the_project_stays_as_it_was() {
    sam_commands::resource_copy::install_baseline_typer();
    let bytes = source();
    let mut s = imported(&bytes);
    let before = serde_json::to_string(s.state()).unwrap();
    // RES2 is in the file, but no assignment of the file uses it: SAM holds no typing of its row to compare with.
    let refused = reviewed_seed::try_run(&mut s, json!({"command":"edit_resource","id":"RES2","name":"Spare","resource_type":"labor"}));
    assert!(refused.as_ref().is_err_and(|e| e.contains("not written back")), "{refused:?}");
    // Removing a resource of the file is not written back.
    let refused = reviewed_seed::try_run(&mut s, json!({"command":"delete_resource","id":"RES1"}));
    assert!(refused.is_err(), "removing a file resource is refused");
    assert_eq!(serde_json::to_string(s.state()).unwrap(), before, "nothing was changed");
}
