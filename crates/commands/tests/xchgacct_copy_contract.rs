//! xchgacct: the reviewed XER resource copy keeps the file's cost accounts (ACCOUNT) and every acct_id link it can hold
//! (TASKRSRC: the assignment's cost account; PROJECT: the project's default cost account), adds the file's new accounts
//! to the workspace's enterprise list in the same transaction and, as the standard import does with its default Keep Existing,
//! uses an account the workspace already holds. A link to an account the file does not carry, a row the standard behaviour could not hold
//! and a repeated Cost Account ID are warnings in the review, never a refusal. The shapes come from the real files of
//! Center 17.12, COMPAT-MCP demo 19.12, Smart-Assistant sample_project 19.12, clause-epc MER-1 8.4) and the 22.12 release's import
//! capture.
//! Written with the work; run once at the end of the whole build.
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
    let dir = std::env::temp_dir().join(format!("sam-xchgacct-copy-{}", std::process::id()));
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
    let d = sam_commands::new_document("ACC-1", "Cost account copy", "2026-11-09 08:00").unwrap();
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
const ACCOUNT: &[&str] = &["acct_id", "parent_acct_id", "acct_seq_num", "acct_name", "acct_short_name", "acct_descr"];

/// Labor CREW (1) on A1000 and Nonlabor CRANE (2) on A1010; `accounts` the ACCOUNT rows (none: no table), `links` the
/// acct_id of assignments 101 and 102.
fn xer(accounts: &[&[&str]], links: [&str; 2], edit: impl FnOnce(&mut XerDocument)) -> Vec<u8> {
    let mut x = native();
    x.tables.insert(0, table("CURRTYPE", &["curr_id", "curr_short_name", "curr_type"], &[&["1", "CAD", "Canadian Dollar"]]));
    if !accounts.is_empty() {
        x.tables.insert(1, table("ACCOUNT", ACCOUNT, accounts));
    }
    x.tables.push(table("RSRC", RSRC, &[
        &["1", "", "", "", "", "Crew", "CREW", "1", "QT_Hour", "", "Y", "N", "1", "", "RT_Labor"],
        &["2", "", "", "", "", "Crane", "CRANE", "1", "QT_Hour", "", "Y", "N", "1", "", "RT_Equip"],
    ]));
    x.tables.push(table("RSRCRATE", RATE, &[
        &["11", "1", "1", "10.0000", "2024-01-01 00:00", "", "0.0000", "0.0000", "0.0000", "0.0000"],
        &["21", "2", "1", "25.0000", "2024-01-01 00:00", "", "0.0000", "0.0000", "0.0000", "0.0000"],
    ]));
    x.tables.push(table("TASKRSRC", TASKRSRC, &[
        &["101", "10001", "1000", "Y", "", links[0], "1", "16", "16", "1", "1", "0", "0", "10.0000", "160.0000", "0.0000", "0.0000", "160.0000", "Y", "COST_PER_QTY", "RT_Labor", "ST_Rsrc"],
        &["102", "10002", "1000", "Y", "", links[1], "2", "24", "24", "1", "1", "0", "0", "25.0000", "600.0000", "0.0000", "0.0000", "600.0000", "Y", "COST_PER_QTY", "RT_Equip", "ST_Rsrc"],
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

/// Set PROJECT acct_id (the project's default cost account).
fn project_account(x: &mut XerDocument, acct: &str) {
    let t = x.tables.iter_mut().find(|t| t.name == "PROJECT").unwrap();
    let col = match t.field("acct_id") {
        Ok(c) => c,
        Err(_) => {
            t.fields.push("acct_id".into());
            for row in &mut t.rows {
                row.push(String::new());
            }
            t.fields.len() - 1
        }
    };
    t.rows[0][col] = acct.into();
}

fn map(bytes: &[u8]) -> Value {
    json!({
        "source_revision": 1, "xer_sha256": sam_domain::sha256(bytes), "source_project_id": "1000",
        "destination_id": "ACC-COPY", "destination_name": "Reviewed cost account copy",
        "resources": {
            "1": {"source_rate_id": "11", "source_currency_id": "1", "target_resource_id": "CREW"},
            "2": {"source_rate_id": "21", "source_currency_id": "1", "target_resource_id": "CRANE"}
        },
        "assignments": {
            "101": {"source_task_id": "10001", "source_resource_id": "1", "target_activity_id": "A1000"},
            "102": {"source_task_id": "10002", "source_resource_id": "2", "target_activity_id": "A1010"}
        }
    })
}

fn load(bytes: &[u8], name: &str) -> Workspace {
    let imported = project_import::preview(bytes.to_vec(), TextEncoding::Windows1252, context()).unwrap_or_else(|e| panic!("import: {e}"));
    let mut store = Workspace::create(&path(name)).unwrap();
    Session::new(imported.document).unwrap().save(&mut store).unwrap();
    store
}

/// Prepare and apply the copy; the reviewed report as JSON.
fn copy_project(store: &mut Workspace, bytes: &[u8]) -> Value {
    let plan = resource_copy::prepare(store, "ACC-1", serde_json::from_value(map(bytes)).unwrap()).unwrap_or_else(|e| panic!("prepare: {e}"));
    let review = serde_json::to_vec(&plan).unwrap();
    let hash = sam_domain::sha256(&review);
    resource_copy::apply(store, "ACC-1", &review, &hash).unwrap_or_else(|e| panic!("apply: {e}"));
    serde_json::from_slice(&review).unwrap()
}

fn notes(review: &Value) -> String {
    review["cost_account_notes"].as_array().map(|n| n.iter().map(|v| v.as_str().unwrap_or_default().to_owned()).collect::<Vec<_>>().join("\n")).unwrap_or_default()
}

fn accounts(doc: &sam_domain::workspace::ProjectDocument) -> Vec<(String, String, Option<String>)> {
    sam_domain::cost_accounts::recognized_rows(doc).unwrap().into_iter().map(|a| (a.id, a.name, a.parent_id)).collect()
}

fn links(doc: &sam_domain::workspace::ProjectDocument) -> Vec<(String, String, String)> {
    let mut out: Vec<_> = sam_domain::resource_cost_accounts::read(doc).unwrap().into_iter().map(|l| (l.activity_id, l.resource_id, l.account_id)).collect();
    out.sort();
    out
}

/// The rows of one XER table as field -> value maps.
fn rows(text: &str, name: &str) -> Vec<std::collections::BTreeMap<String, String>> {
    let mut fields: Vec<String> = Vec::new();
    let mut inside = false;
    let mut out = Vec::new();
    for line in text.lines() {
        let cells: Vec<&str> = line.split('\t').collect();
        match cells.first().copied() {
            Some("%T") => inside = cells.get(1) == Some(&name),
            Some("%F") if inside => fields = cells[1..].iter().map(|s| s.to_string()).collect(),
            Some("%R") if inside => out.push(fields.iter().cloned().zip(cells[1..].iter().map(|s| s.to_string())).collect()),
            _ => {}
        }
    }
    out
}

/// The 22.12 release's MOC1 shape: CAPC1 > CAPC1-L (seq 1), CAPC1-E (seq 2), the assignments on L and E, CAPC1 the default.
fn moc1() -> Vec<u8> {
    xer(&[
        &["9301", "", "1", "CAPC1 Costs", "CAPC1", ""],
        &["9302", "9301", "1", "CAPC1 Labor", "CAPC1-L", "Crew hours"],
        &["9303", "9301", "2", "CAPC1 Equipment", "CAPC1-E", ""],
    ], ["9302", "9303"], |x| project_account(x, "9301"))
}

#[test]
fn the_copy_keeps_the_files_accounts_and_links_adds_them_to_the_workspace_and_reopens() {
    let bytes = moc1();
    let mut store = load(&bytes, "moc1.db");
    let review = copy_project(&mut store, &bytes);
    assert_eq!(review["workspace_cost_accounts_added"], json!(["CAPC1", "CAPC1-L", "CAPC1-E"]), "{review:#}");
    let copy = Session::open(&store, "ACC-COPY").unwrap();
    let doc = copy.document();
    assert_eq!(accounts(doc), [
        ("CAPC1".into(), "CAPC1 Costs".into(), None),
        ("CAPC1-L".into(), "CAPC1 Labor".into(), Some("CAPC1".into())),
        ("CAPC1-E".into(), "CAPC1 Equipment".into(), Some("CAPC1".into())),
    ]);
    assert_eq!(sam_domain::cost_accounts::recognized_rows(doc).unwrap()[1].description, "Crew hours");
    assert_eq!(links(doc), [
        ("A1000".into(), "CREW".into(), "CAPC1-L".into()),
        ("A1010".into(), "CRANE".into(), "CAPC1-E".into()),
    ]);
    assert_eq!(doc.project_record.as_ref().and_then(|r| r.defaults.cost_account_id.as_deref()), Some("CAPC1"));
    // The workspace's enterprise list holds the three, saved with the copy.
    let lists = store.global_dictionaries().unwrap();
    assert_eq!(lists.cost_accounts.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["CAPC1", "CAPC1-L", "CAPC1-E"]);
    assert_eq!(lists.revision, 1);
    // Save and reopen: the same accounts and links.
    let reopened = Session::open(&store, "ACC-COPY").unwrap();
    assert_eq!(accounts(reopened.document()), accounts(doc));
    assert_eq!(links(reopened.document()), links(doc));
    // The copy's XER: ACCOUNT carries the three with their hierarchy; TASKRSRC and PROJECT name them.
    let text = String::from_utf8(sam_exchange::project_export::export(doc, "2026-11-09", "CAD").unwrap().bytes).unwrap();
    let account_rows = rows(&text, "ACCOUNT");
    let id_of = |short: &str| account_rows.iter().find(|r| r["acct_short_name"] == short).unwrap()["acct_id"].clone();
    let labor = account_rows.iter().find(|r| r["acct_short_name"] == "CAPC1-L").unwrap();
    assert_eq!(labor["parent_acct_id"], id_of("CAPC1"));
    assert_eq!(labor["acct_name"], "CAPC1 Labor");
    let assignments = rows(&text, "TASKRSRC");
    assert_eq!(assignments.len(), 2);
    assert!(assignments.iter().any(|r| r["acct_id"] == id_of("CAPC1-L")));
    assert!(assignments.iter().any(|r| r["acct_id"] == id_of("CAPC1-E")));
    assert_eq!(rows(&text, "PROJECT")[0]["acct_id"], id_of("CAPC1"));
    // The copy's XML: CostAccount elements and the assignments' CostAccountObjectId (xchgacct XML writer).
    let xml = String::from_utf8(copy.export_xml_bytes().unwrap().bytes).unwrap();
    assert_eq!(xml.matches("<CostAccount>").count(), 3, "{xml}");
    assert!(xml.contains("<Id>CAPC1-L</Id>"));
    assert_eq!(xml.matches("<ResourceAssignment>").count(), 2);
    assert!(!xml.contains("<CostAccountObjectId xsi:nil=\"true\" />\r\n      <DrivingActivityDatesFlag>"), "both assignments name an account");
}

#[test]
fn a_link_to_an_account_the_file_lacks_is_a_warning_not_a_refusal() {
    // clause-epc MER-1 (the 8.4 release): PROJECT acct_id names an account the file has no ACCOUNT table for; here the
    // assignments name missing accounts too.
    let bytes = xer(&[], ["999", ""], |x| project_account(x, "998"));
    let mut store = load(&bytes, "missing.db");
    let review = copy_project(&mut store, &bytes);
    let words = notes(&review);
    assert!(words.contains("999") && words.contains("Assignment 101"), "{words}");
    assert!(words.contains("998") && words.contains("default cost account"), "{words}");
    let copy = Session::open(&store, "ACC-COPY").unwrap();
    assert!(copy.document().cost_accounts.is_empty());
    assert!(copy.document().resource_cost_accounts.is_empty());
    assert_eq!(store.global_dictionaries().unwrap().revision, 0, "nothing added to the workspace list");
}

#[test]
fn keep_existing_uses_the_workspace_account_and_adds_only_the_new_ones() {
    let bytes = moc1();
    let mut store = load(&bytes, "keep.db");
    let mut lists = store.global_dictionaries().unwrap();
    lists.cost_accounts.push(sam_domain::cost_accounts::CostAccount {
        kind: sam_domain::cost_accounts::AccountKind::Local,
        id: "capc1-l".into(),
        name: "Workspace labour".into(),
        description: String::new(),
        parent_id: None,
    });
    store.save_global_dictionaries(0, &lists).unwrap();
    let review = copy_project(&mut store, &bytes);
    assert_eq!(review["workspace_cost_accounts_added"], json!(["CAPC1", "CAPC1-E"]));
    assert!(notes(&review).contains("Keep Existing"), "{}", notes(&review));
    let copy = Session::open(&store, "ACC-COPY").unwrap();
    let doc = copy.document();
    assert!(accounts(doc).contains(&("capc1-l".into(), "Workspace labour".into(), None)), "{:?}", accounts(doc));
    assert!(links(doc).contains(&("A1000".into(), "CREW".into(), "capc1-l".into())));
    let saved = store.global_dictionaries().unwrap();
    assert_eq!(saved.revision, 2);
    assert_eq!(saved.cost_accounts.len(), 3);
    assert_eq!(saved.cost_accounts[0].name, "Workspace labour", "the workspace record is not overwritten");
}

#[test]
fn repeated_ids_rows_compat_could_not_hold_and_lost_parents_are_kept_in_words() {
    // Two "01" accounts under different parents (IDs are unique among siblings), a row with no Cost Account ID (the
    // Smart-Assistant sample_project shape: ACCOUNT without acct_short_name), and a parent the file lacks.
    let bytes = xer(&[
        &["1", "", "0", "Building A", "A", ""],
        &["2", "", "1", "Building B", "B", ""],
        &["11", "1", "0", "Concrete", "01", ""],
        &["21", "2", "0", "Concrete", "01", ""],
        &["30", "", "2", "General Accounts", "", "Master Project Cost Account"],
        &["40", "77", "3", "Orphan", "ORPH", ""],
    ], ["11", "21"], |x| project_account(x, "30"));
    let mut store = load(&bytes, "repeat.db");
    let review = copy_project(&mut store, &bytes);
    let words = notes(&review);
    assert!(words.contains("A.01") && words.contains("B.01"), "{words}");
    assert!(words.contains("ACCOUNT row 30") && words.contains("parent acct_id 77"), "{words}");
    let copy = Session::open(&store, "ACC-COPY").unwrap();
    let doc = copy.document();
    let ids: Vec<String> = accounts(doc).into_iter().map(|a| a.0).collect();
    assert_eq!(ids, ["A", "A.01", "B", "B.01", "ORPH"]);
    assert_eq!(links(doc), [
        ("A1000".into(), "CREW".into(), "A.01".into()),
        ("A1010".into(), "CRANE".into(), "B.01".into()),
    ]);
    // Exported back, each "01" is the standard "01" again under its own parent.
    let text = String::from_utf8(sam_exchange::project_export::export(doc, "2026-11-09", "CAD").unwrap().bytes).unwrap();
    let account_rows = rows(&text, "ACCOUNT");
    assert_eq!(account_rows.iter().filter(|r| r["acct_short_name"] == "01").count(), 2);
}

#[test]
fn the_corpus_shapes_import_copy_and_export_without_refusal() {
    // Harbour Pointe (the 17.12 release): one account with the standard empty HTML description and a large sequence number, every
    // assignment on it.
    let bytes = xer(&[&["665", "", "62804", "00200", "00200", "<HTML><BODY></BODY></HTML>"]], ["665", "665"], |_| {});
    let mut store = load(&bytes, "harbour.db");
    copy_project(&mut store, &bytes);
    let copy = Session::open(&store, "ACC-COPY").unwrap();
    assert_eq!(links(copy.document()).len(), 2);
    assert!(sam_exchange::project_export::export(copy.document(), "2026-11-09", "CAD").is_ok());
    // COMPAT-MCP demo (19.12): accounts named by expenses (PROJCOST); the expenses stay in the original project, said so.
    let bytes = xer(&[&["901", "", "1", "Direct Labor", "DL", ""], &["902", "", "2", "Materials", "MAT", ""]], ["901", ""], |x| {
        x.tables.push(table("PROJCOST", &["cost_item_id", "acct_id", "proj_id", "task_id", "cost_name", "target_cost"], &[&["5", "902", "1000", "10001", "Steel", "100.0000"]]));
    });
    let mut store = load(&bytes, "demo.db");
    let review = copy_project(&mut store, &bytes);
    assert!(notes(&review).contains("PROJCOST"), "{}", notes(&review));
    let copy = Session::open(&store, "ACC-COPY").unwrap();
    assert_eq!(accounts(copy.document()).len(), 2, "MAT is kept although only an expense names it");
}

#[test]
fn the_copys_compat_xml_reads_back_with_its_cost_accounts_and_links() {
    // Round trip in XML: the copy's XML (CostAccount, ResourceAssignment CostAccountObjectId) imported again keeps the
    // accounts and the links in the XER-shaped source, as the standard import of that file would. Needs the 25.12 release root and
    // Project fields SAM's own XML carries to be readable by the importer; the cost-account part
    let bytes = moc1();
    let mut store = load(&bytes, "xml-round.db");
    copy_project(&mut store, &bytes);
    let copy = Session::open(&store, "ACC-COPY").unwrap();
    let xml = copy.export_xml_bytes().unwrap().bytes;
    let read = sam_exchange::xml_import::preview(xml, context()).unwrap_or_else(|e| panic!("{e}"));
    let source = read.document.source_xer.as_ref().unwrap();
    let text = String::from_utf8(source.bytes.clone()).unwrap();
    let accounts = rows(&text, "ACCOUNT");
    assert_eq!(accounts.iter().map(|r| r["acct_short_name"].clone()).collect::<Vec<_>>().len(), 3);
    let labor = accounts.iter().find(|r| r["acct_short_name"] == "CAPC1-L").unwrap()["acct_id"].clone();
    assert!(rows(&text, "TASKRSRC").iter().any(|r| r["acct_id"] == labor), "{text}");
}
