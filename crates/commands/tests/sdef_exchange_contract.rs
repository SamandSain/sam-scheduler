//! SDEF import check and export shared by the command line and the desktop File dialogs (X-a reference case). Written to be run
use sam_commands::{new_document, sdef_exchange, Session};
use sam_exchange::project_import::ImportContext;
use std::path::PathBuf;

#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod integration { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/integration.rs")); }

fn context() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}

fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("sdef-exchange-contract").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_file_that_is_not_sdef_is_refused_at_the_preview() {
    assert!(sdef_exchange::import_check(b"this is not an SDEF file".to_vec(), context()).is_err());
}

#[test]
fn an_export_never_replaces_an_existing_file() {
    let dir = folder("create-only");
    let existing = dir.join("taken.sdef");
    std::fs::write(&existing, b"keep me").unwrap();
    let session = Session::new(new_document("SDX", "Sdef export", "2119-09-04 08:00").unwrap()).unwrap();
    assert!(session.export_sdef(&existing).is_err());
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep me");
}

#[test]
fn what_the_export_writes_the_import_check_reads_back() {
    let dir = folder("round-trip");
    let session = Session::new(new_document("SDX", "Sdef export", "2119-09-04 08:00").unwrap()).unwrap();
    let path = dir.join("out.sdef");
    // A project with no activities may be refused by SDEF itself; either way nothing is half written.
    match session.export_sdef(&path) {
        Ok(report) => {
            let bytes = std::fs::read(&path).unwrap();
            assert_eq!(report.bytes, bytes.len());
            let (imported, _) = sdef_exchange::import_check(bytes, context()).unwrap();
            assert_eq!(imported.report.activities, report.activities);
        }
        Err(_) => assert!(!path.exists()),
    }
}

#[test]
fn snapshots_stay_in_sam_while_the_current_schedule_exports() {
    let mut session = Session::new(new_document("SDX", "Export", "2026-11-09 08:00").unwrap()).unwrap();
    session.execute(sam_commands::Command::UpsertActivity {
        previous_id: None, id: "A1000".into(), name: "Pour".into(), wbs: "ROOT".into(), duration_hours: 8,
    }).unwrap();
    session.schedule().unwrap();
    let before = session.export_sdef_bytes().unwrap().0;
    session.capture_baseline_in_memory("Plan", Default::default()).unwrap();
    let (bytes, report) = session.export_sdef_bytes().unwrap();
    assert_eq!(bytes, before);
    assert_eq!(report.baselines_left_out, 1);
    assert_eq!(session.list_baselines().len(), 1);
}

/// One field of a record, by its place in the line.
fn columns(text: &str, record: &str, id: &str) -> impl Fn(usize, usize) -> String {
    let line = text.lines().find(|l| l.starts_with(record) && l[5..].starts_with(id)).unwrap_or_else(|| panic!("{record} {id}")).to_owned();
    move |from, len| line[from..from + len].trim().to_owned()
}

/// What U.S. federal construction contracts ask for (UFGS 01 32 01.00 10): every activity with its cost, dates, float and codes.
#[test]
fn a_cost_loaded_schedule_goes_out_with_costs_dates_float_and_the_standard_codes() {
    use integration::{cmd, Bench};
    use serde_json::json;
    let bench = Bench::native_crew("CODES");
    let mut commands = vec![cmd(json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"USD","amount":"100"}}))];
    for (code, value, description) in [("RESP", "GOVT", "Government"), ("BIDI", "0002AA", "Storm water"), ("FOW", "SWS", "Storm Water System")] {
        commands.push(cmd(json!({"command":"save_activity_code_definition","id":code,"name":code,"max_length":30,"replace":false})));
        commands.push(cmd(json!({"command":"save_activity_code_value","code_id":code,"value":{"id":value,"name":value,"description":description},"replace":false})));
        commands.push(cmd(json!({"command":"assign_activity_code","activity_id":"A","code_id":code,"value_id":value,"replace":false})));
    }
    bench.apply_all(commands);
    let refused = bench.open().export_sdef_bytes().unwrap_err();
    assert!(refused.contains("Schedule the project first (F9)"), "{refused}");
    let session = bench.schedule(None);
    let (bytes, report) = session.export_sdef_bytes().unwrap();
    let text = String::from_utf8(bytes).unwrap();
    println!("{text}\n{}", serde_json::to_string_pretty(&report).unwrap());
    assert!(text.lines().all(|l| l.len() == 132));
    let day = |stamp: &str| chrono::NaiveDate::parse_from_str(&stamp[..10], "%Y-%m-%d").unwrap().format("%d%b%y").to_string().to_uppercase();
    for id in ["A", "B", "C"] {
        let at = columns(&text, "PROG", id);
        for (key, from) in [("early_start_date", 75), ("early_end_date", 83), ("late_start_date", 91), ("late_end_date", 99)] {
            assert_eq!(at(from, 7), day(&integration::value(&session, id, key)), "{id} {key}");
        }
        assert_eq!(at(107, 1), "+");
    }
    let costs: Vec<String> = ["A", "B", "C"].iter().map(|id| columns(&text, "PROG", id)(36, 12)).collect();
    assert_eq!(costs, ["400.00", "200.00", "100.00"], "4, 2 and 1 units at 100");
    assert_eq!((report.activity_cost.as_str(), report.cost_to_date.as_str()), ("700.00", "0.00"));
    let a = columns(&text, "ACTV", "A");
    assert_eq!((a(70, 4), a(87, 6), a(99, 30)), ("GOVT".into(), "0002AA".into(), "Storm Water System".into()));
    assert_eq!(report.codes_missing, ["WRKP", "AREA", "MODF", "PHAS", "CATW"]);
}

/// The same from schedules that came as an XER: the costs are the sums of their assignments', as SAM's own XER export has them.
#[test]
fn an_imported_schedule_goes_out_with_the_costs_of_its_assignments() {
    use sam_exchange::{TextEncoding, XerDocument, project_import};
    use std::collections::BTreeMap;
    let folder = format!("{}/tests/fixtures/assignment-costs-calcfix", env!("CARGO_MANIFEST_DIR"));
    let mut written_files = 0;
    for file in std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()).filter(|f| f.extension().is_some_and(|e| e == "xer")) {
        let preview = project_import::preview_source(std::fs::read(&file).unwrap(), TextEncoding::Windows1252, context()).unwrap();
        let mut session = Session::new(preview.document).unwrap();
        session.schedule().unwrap();
        let (bytes, report) = match session.export_sdef_bytes() {
            Ok(written) => written,
            // A file may hold something SDEF cannot carry; then the reason is one of SDEF's.
            Err(why) => { println!("{}: {why}", file.display()); assert!(why.contains("Nothing was written"), "{why}"); continue }
        };
        written_files += 1;
        let text = String::from_utf8(bytes).unwrap();
        println!("{}\n{}\n{}", file.display(), text.lines().filter(|l| l.starts_with("PROG")).take(8).collect::<Vec<_>>().join("\n"), serde_json::to_string(&report).unwrap());
        let xer = sam_exchange::source_schedule::export(session.document(), session.state().calculation.as_ref()).unwrap();
        let (xer, _) = XerDocument::parse_as_compat_loads(xer.bytes, TextEncoding::Windows1252).unwrap();
        let rows = |table: &str| -> Vec<BTreeMap<String, String>> {
            xer.table(table).map(|t| t.rows.iter().map(|r| t.fields.iter().cloned().zip(r.iter().cloned()).collect()).collect()).unwrap_or_default()
        };
        let codes: BTreeMap<String, String> = rows("TASK").iter().map(|t| (t["task_id"].clone(), t["task_code"].clone())).collect();
        let (mut cost, mut actual): (BTreeMap<String, f64>, BTreeMap<String, f64>) = Default::default();
        for r in rows("TASKRSRC") {
            let n = |f: &str| r.get(f).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
            *cost.entry(codes[&r["task_id"]].clone()).or_default() += n("target_cost");
            *actual.entry(codes[&r["task_id"]].clone()).or_default() += n("act_reg_cost") + n("act_ot_cost");
        }
        assert!(cost.values().any(|c| *c > 0.0), "the fixture has costs");
        for line in text.lines().filter(|l| l.starts_with("PROG")) {
            for (from, sums) in [(36, &cost), (49, &actual)] {
                let written: f64 = line[from..from + 12].trim().parse().unwrap();
                assert!((written - sums.get(line[5..15].trim()).copied().unwrap_or(0.0)).abs() < 0.006, "{line}");
            }
        }
    }
    assert!(written_files > 0, "none of the fixtures could be written");
}
