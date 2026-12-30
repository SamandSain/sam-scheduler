//! Costs and expenses, cost accounts, risks, issues and thresholds of a project imported from a file: each
//! family is read from the retained file, typed into the document by the first edit, and written back as the changed rows
//! only; every row the edit does not touch comes back as the file had it. Written to run at the end of the whole build.
#[allow(dead_code)]
mod reviewed_seed {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs"));
}
use sam_commands::Session;
use sam_exchange::{
    TextEncoding, XerDocument,
    project_import::{self, ImportContext},
};
use serde_json::json;

fn context() -> ImportContext {
    ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

fn run(s: &mut Session, v: serde_json::Value) {
    // Threshold commands are not generic commands: they run only through the reviewed thresholds Request.
    if matches!(v["command"].as_str(), Some("save_threshold" | "remove_threshold")) {
        let request = serde_json::from_value(json!({"expected_revision": s.revision(), "changes": [v]})).unwrap();
        let staged = sam_commands::thresholds::stage(sam_commands::lan::ProjectRevision { revision: s.revision(), state: s.state().clone() }, &request).unwrap();
        *s = staged;
        s.allow_direct_family_editing();
        return;
    }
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

/// Two activities under the root, a cost account, an expense category, an expense, an issue, a threshold and a risk.
fn source() -> Vec<u8> {
    let d = sam_commands::new_document("ADB-1", "Adopt costs risks issues thresholds", "2026-11-09 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    for (id, hours) in [("A1000", 16), ("A1010", 24)] {
        run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":format!("Task {id}"),"wbs":"ROOT","duration_hours":hours}));
    }
    run(&mut s, json!({"command":"link","predecessor":"A1000","successor":"A1010"}));
    run(&mut s, json!({"command":"save_cost_account","account":{"kind":"sam_cost_account_v1","id":"CA1","name":"Labour","description":"","parent_id":null},"replace":false}));
    run(&mut s, json!({"command":"save_expense_category","category":{"kind":"sam_expense_category_v1","id":"Permits","name":"Permits"},"replace":false}));
    run(&mut s, json!({"command":"save_expense","expense":{
        "kind":"sam_activity_expense_v1","id":"E1","activity_id":"A1000","name":"Permit fee","vendor":"City",
        "accrual_type":"start_of_activity","category":{"kind":"category","id":"Permits"},"cost_account":{"kind":"account","id":"CA1"},
        "planned_units":"1","price_per_unit":{"currency":"USD","amount":"100"},"actual_cost":null,"remaining_cost":{"currency":"USD","amount":"100"}},"replace":false}));
    run(&mut s, json!({"command":"save_issue","issue":{"id":"ISS1","title":"Access blocked","description":"Gate locked","status":"open"},"replace":false}));
    run(&mut s, json!({"command":"save_threshold","threshold":{"id":"TH1","parameter":"total_float_hours","lower":"0","detail":"activity","wbs_id":"ROOT","status":"enabled"},"replace":false}));
    run(&mut s, json!({"command":"save_risk","risk":{"id":"R1","name":"Late permit","description":"","status":"open"},"replace":false}));
    unscheduled(sam_exchange::project_export::export(s.document(), "2026-11-07", "USD").unwrap().bytes)
}

fn imported(bytes: &[u8]) -> Session {
    sam_commands::resource_copy::install_baseline_typer();
    let doc = project_import::preview(bytes.to_vec(), TextEncoding::Windows1252, context()).unwrap().document;
    assert!(doc.source_xer.is_some());
    Session::new(doc).unwrap()
}

fn table(bytes: &[u8], name: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let x = XerDocument::parse(bytes.to_vec(), TextEncoding::Windows1252).unwrap();
    x.table(name).map(|t| (t.fields.clone(), t.rows.clone())).unwrap_or_default()
}

fn exported(s: &Session) -> Vec<u8> {
    sam_exchange::source_schedule::export(s.document(), None).unwrap().bytes
}

/// The cell `column` of the row of `table` whose `key` column is `value`.
fn cell(bytes: &[u8], name: &str, key: &str, value: &str, column: &str) -> String {
    let (fields, rows) = table(bytes, name);
    let (k, c) = (fields.iter().position(|f| f == key).unwrap(), fields.iter().position(|f| f == column).unwrap());
    rows.iter().find(|r| r[k] == value).unwrap_or_else(|| panic!("no {name} row with {key} = {value}"))[c].clone()
}

/// The file's own record of a typed family: the one `XER-<number>` (or the first, for accounts) the adoption typed.
fn typed_id(records: &[serde_json::Value]) -> String {
    records.iter().find_map(|r| r["id"].as_str().filter(|id| id.starts_with("XER-")).map(str::to_owned)).expect("a record typed from the file")
}

#[test]
fn a_cost_account_of_an_imported_project_is_read_and_its_edit_is_written_in_the_files_own_row() {
    let bytes = source();
    let before = table(&bytes, "ACCOUNT");
    let mut s = imported(&bytes);
    // Read before any edit: the file's account is the project's, without adopting it.
    assert!(sam_commands::adopt::typed_view(s.document()).cost_accounts.iter().any(|a| a["id"] == "CA1"));
    run(&mut s, json!({"command":"save_cost_account","account":{"kind":"sam_cost_account_v1","id":"CA1","name":"Labour (site)","description":"","parent_id":null},"replace":true}));
    run(&mut s, json!({"command":"save_cost_account","account":{"kind":"sam_cost_account_v1","id":"CA2","name":"Plant","description":"","parent_id":null},"replace":false}));
    let out = exported(&s);
    let (_, rows) = table(&out, "ACCOUNT");
    assert_eq!(rows.len(), before.1.len() + 1);
    let id = cell(&bytes, "ACCOUNT", "acct_short_name", "CA1", "acct_id");
    assert_eq!(cell(&out, "ACCOUNT", "acct_id", &id, "acct_name"), "Labour (site)");
    assert_eq!(cell(&out, "ACCOUNT", "acct_short_name", "CA2", "acct_name"), "Plant");
}

/// A copy added beside a stored project, as any project given a new Project ID, shows what its file holds.
#[test]
fn a_copy_of_an_imported_project_still_shows_what_its_file_holds() {
    let held = |s: &Session| {
        let d = sam_commands::adopt::typed_view(s.document());
        [d.cost_accounts.len(), d.activity_expenses.len(), d.project_issues.len(), d.thresholds.len(), d.project_risks.len()]
    };
    let mut s = imported(&source());
    let before = held(&s);
    assert!(before.iter().all(|n| *n > 0), "{before:?}");
    s.as_new_project("ADB-1-1").unwrap();
    assert_eq!(held(&s), before);
}

#[test]
fn an_expense_of_an_imported_project_is_read_edited_added_and_removed_in_the_files_own_rows() {
    let bytes = source();
    let before = table(&bytes, "PROJCOST");
    assert_eq!(before.1.len(), 1);
    let mut s = imported(&bytes);
    assert_eq!(sam_commands::adopt::typed_view(s.document()).activity_expenses.len(), 1);
    run(&mut s, json!({"command":"save_expense","expense":{
        "kind":"sam_activity_expense_v1","id":"NEW1","activity_id":"A1010","name":"Crane hire","vendor":"",
        "planned_units":"2","price_per_unit":{"currency":"USD","amount":"50"},"actual_cost":null,"remaining_cost":{"currency":"USD","amount":"100"}},"replace":false}));
    let file_expense = typed_id(&s.document().activity_expenses);
    let mut changed = s.document().activity_expenses.iter().find(|e| e["id"] == file_expense).unwrap().clone();
    changed["actual_cost"] = json!({"currency":"USD","amount":"40"});
    changed["remaining_cost"] = json!({"currency":"USD","amount":"60"});
    run(&mut s, json!({"command":"save_expense","expense":changed,"replace":true}));
    let out = exported(&s);
    let (fields, rows) = table(&out, "PROJCOST");
    assert_eq!(rows.len(), 2, "the file's expense and the new one");
    let (name, act, remain) = (fields.iter().position(|f| f == "cost_name").unwrap(), fields.iter().position(|f| f == "act_cost").unwrap(), fields.iter().position(|f| f == "remain_cost").unwrap());
    let file_row = rows.iter().find(|r| r[name] == "Permit fee").expect("the file's expense keeps its row");
    assert_eq!((file_row[act].as_str(), file_row[remain].as_str()), ("40", "60"));
    // Cells the edit did not change are the file's own.
    let (vendor, id) = (fields.iter().position(|f| f == "vendor_name").unwrap(), fields.iter().position(|f| f == "cost_item_id").unwrap());
    assert_eq!((&file_row[vendor], &file_row[id]), (&before.1[0][vendor], &before.1[0][id]));
    run(&mut s, json!({"command":"remove_expense","id":file_expense}));
    let (_, rows) = table(&exported(&s), "PROJCOST");
    assert_eq!(rows.len(), 1, "the file's expense row goes");
}

#[test]
fn an_issue_of_an_imported_project_is_read_edited_and_removed_in_the_files_own_row() {
    let bytes = source();
    let before = table(&bytes, "PROJISSU");
    assert_eq!(before.1.len(), 1);
    let mut s = imported(&bytes);
    assert_eq!(sam_commands::adopt::typed_view(s.document()).project_issues.len(), 1);
    run(&mut s, json!({"command":"save_issue","issue":{"id":"NEW1","title":"Second issue","description":"","status":"open"},"replace":false}));
    let file_issue = typed_id(&s.document().project_issues);
    let mut changed = s.document().project_issues.iter().find(|i| i["id"] == file_issue).unwrap().clone();
    changed.as_object_mut().unwrap().remove("kind");
    changed["status"] = json!("closed");
    run(&mut s, json!({"command":"save_issue","issue":changed,"replace":true}));
    let out = exported(&s);
    let (fields, rows) = table(&out, "PROJISSU");
    assert_eq!(rows.len(), 2);
    let file_id = &before.1[0][fields.iter().position(|f| f == "issue_id").unwrap()];
    assert_eq!(cell(&out, "PROJISSU", "issue_id", file_id, "status_code"), "TS_Closed");
    assert_eq!(cell(&out, "PROJISSU", "issue_id", file_id, "issue_name"), "Access blocked");
    run(&mut s, json!({"command":"remove_issue","id":file_issue}));
    assert_eq!(table(&exported(&s), "PROJISSU").1.len(), 1);
}

#[test]
fn a_threshold_of_an_imported_project_is_read_edited_and_added_beside_the_files_own_row() {
    let bytes = source();
    let before = table(&bytes, "PROJTHRS");
    assert_eq!(before.1.len(), 1);
    let mut s = imported(&bytes);
    assert_eq!(sam_commands::adopt::typed_view(s.document()).thresholds.len(), 1);
    // The imported project's root WBS keeps the ID the file gave it.
    let root = s.document().input.wbs.iter().find(|w| w.parent.is_none()).expect("a root WBS").id.clone();
    run(&mut s, json!({"command":"save_threshold","threshold":{"id":"NEW1","parameter":"free_float_hours","upper":"40","detail":"activity","wbs_id":root,"status":"enabled"},"replace":false}));
    let out = exported(&s);
    let (fields, rows) = table(&out, "PROJTHRS");
    assert_eq!(rows.len(), 2);
    let file_id = &before.1[0][fields.iter().position(|f| f == "thresh_id").unwrap()];
    // The file's own threshold row is as the file had it.
    assert!(rows.iter().any(|r| r == &before.1[0]), "the file's threshold row changed: {rows:?}");
    assert!(rows.iter().filter(|r| &r[fields.iter().position(|f| f == "thresh_id").unwrap()] != file_id).count() == 1);
    assert!(table(&out, "THRSPARM").1.len() >= 2, "the new threshold's parameter is in the file");
}

#[test]
fn a_risk_of_an_imported_project_is_read_edited_and_added_beside_the_files_own_row() {
    let bytes = source();
    let before = table(&bytes, "PROJRISK");
    assert_eq!(before.1.len(), 1);
    let mut s = imported(&bytes);
    assert!(!sam_commands::adopt::typed_view(s.document()).project_risks.is_empty());
    run(&mut s, json!({"command":"save_risk","risk":{"id":"NEW1","name":"Weather","description":"","status":"open"},"replace":false}));
    let out = exported(&s);
    let (fields, rows) = table(&out, "PROJRISK");
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|r| r == &before.1[0]), "the file's risk row changed: {rows:?}");
    let name = fields.iter().position(|f| f == "risk_name").unwrap();
    assert!(rows.iter().any(|r| r[name] == "Weather"));
}
