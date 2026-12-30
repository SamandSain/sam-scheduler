//! EXCHANGE-015 (unattended XER batch) and EXCHANGE-016 (Send Project draft). Written, not run; tested at the end
//! of the whole build.
use sam_commands::{Command, Session, send_project, xer_batch};
use sam_storage::Workspace;
use std::{path::PathBuf, sync::atomic::{AtomicUsize, Ordering}};

static NEXT: AtomicUsize = AtomicUsize::new(0);
fn dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!("sam-xer-batch-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn native(id: &str, name: &str) -> Session {
    let mut s = Session::new(sam_commands::new_document(id, name, "2026-11-09 08:00").unwrap()).unwrap();
    s.execute(Command::UpsertActivity { previous_id: None, id: "A1000".into(), name: "Task".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
    s
}
fn write_xer(path: &std::path::Path, id: &str) {
    let xer = sam_exchange::project_export::export(native(id, "Batch case").document(), "2026-11-07", "CAD").unwrap().bytes;
    std::fs::write(path, xer).unwrap();
}
fn run(d: &std::path::Path, config: &str) -> (xer_batch::Report, Workspace) {
    let parsed = xer_batch::parse(config.as_bytes()).unwrap();
    let mut store = Workspace::create(&d.join("w.db")).unwrap();
    let report = xer_batch::run(&parsed, config.as_bytes(), d, &mut store);
    (report, store)
}
fn decode(text: &str) -> Vec<u8> {
    let value = |c: u8| match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' => 62, _ => 63 };
    let (mut out, mut acc, mut bits) = (vec![], 0u32, 0);
    for c in text.bytes().filter(|c| *c != b'=') {
        acc = (acc << 6) | u32::from(value(c));
        bits += 6;
        if bits >= 8 { bits -= 8; out.push((acc >> bits) as u8); acc &= (1 << bits) - 1; }
    }
    out
}
const CTX: &str = r#"{"automatic_scheduling":false,"level_during_scheduling":false,"recalculate_assignment_costs":false,"admin_use_assigned_calendar_conversions":true}"#;

#[test]
fn a_bad_file_is_refused_before_any_job_runs() {
    let job = |id: &str, extra: &str| format!(r#"{{"action":"export-xer","id":"{id}","project":"P","route":"source","file":"{id}.xer"{extra}}}"#);
    let cfg = |jobs: &str| format!(r#"{{"schema":"sam_xer_batch_v1","workspace":"w.db","jobs":[{jobs}]}}"#);
    assert!(xer_batch::parse(cfg(&job("a", "")).as_bytes()).is_ok());
    assert!(xer_batch::parse(cfg("").as_bytes()).is_err());
    assert!(xer_batch::parse(cfg(&format!("{},{}", job("a", ""), job("a", ""))).as_bytes()).is_err());
    assert!(xer_batch::parse(cfg(&job("a", r#","export_date":"2026-01-01","currency":"USD""#)).as_bytes()).is_err());
    assert!(xer_batch::parse(cfg(&job("a b", "")).as_bytes()).is_err());
    assert!(xer_batch::parse(cfg(&job("a", r#","surprise":1"#)).as_bytes()).is_err());
    assert!(xer_batch::parse(cfg(&job("a", "")).replace("sam_xer_batch_v1", "v0").as_bytes()).is_err());
    let two_files = format!("{},{}", job("a", ""), job("b", "").replace("b.xer", "a.xer"));
    assert!(xer_batch::parse(cfg(&two_files).as_bytes()).is_err());
}

#[test]
fn import_then_export_records_file_and_project_identity() {
    let d = dir();
    write_xer(&d.join("in.xer"), "BAT-1");
    let config = format!(r#"{{"schema":"sam_xer_batch_v1","workspace":"w.db","jobs":[
        {{"action":"import-xer","id":"in","file":"in.xer","encoding":"windows1252","context":{CTX}}},
        {{"action":"export-xer","id":"out","project":"BAT-1","route":"inputs","export_date":"2026-11-07","currency":"CAD","file":"out.xer"}}]}}"#);
    let (report, mut store) = run(&d, &config);
    assert_eq!((report.succeeded, report.failed, report.skipped, report.exit_code), (2, 0, 0, 0));
    assert_eq!(report.jobs[0].projects[0].project_id, "BAT-1");
    assert_eq!(report.jobs[0].file_sha256.as_deref(), Some(sam_domain::sha256(&std::fs::read(d.join("in.xer")).unwrap()).as_str()));
    let approved = report.jobs[1].export_preview_sha256.as_deref().unwrap();
    assert!(!d.join("out.xer").exists());
    let commit = format!(r#"{{"schema":"sam_xer_batch_v1","workspace":"w.db","jobs":[{{"action":"export-xer","id":"out","project":"BAT-1","route":"inputs","export_date":"2026-11-07","currency":"CAD","file":"out.xer","preview_sha256":"{approved}"}}]}}"#);
    let parsed = xer_batch::parse(commit.as_bytes()).unwrap();
    let committed = xer_batch::run(&parsed, commit.as_bytes(), &d, &mut store);
    assert_eq!(committed.jobs[0].file_sha256.as_deref(), Some(sam_domain::sha256(&std::fs::read(d.join("out.xer")).unwrap()).as_str()));
    assert_eq!(report.jobs[1].projects[0].revision, store.list().unwrap()[0].revision);
}

#[test]
fn a_failed_job_is_logged_and_the_rest_still_run_unless_stop_on_error() {
    let d = dir();
    write_xer(&d.join("in.xer"), "BAT-2");
    let body = |stop: bool| format!(r#"{{"schema":"sam_xer_batch_v1","workspace":"w.db","stop_on_error":{stop},"jobs":[
        {{"action":"export-xer","id":"bad","project":"NOPE","route":"source","file":"bad.xer"}},
        {{"action":"import-xer","id":"in","file":"in.xer","encoding":"windows1252","context":{CTX}}}]}}"#);
    let (report, store) = run(&d, &body(false));
    assert_eq!((report.succeeded, report.failed, report.exit_code), (1, 1, 4));
    assert!(report.jobs[0].error.is_some() && !d.join("bad.xer").exists());
    assert_eq!(store.list().unwrap().len(), 1);
    let d2 = dir();
    write_xer(&d2.join("in.xer"), "BAT-2");
    let (report, store) = run(&d2, &body(true));
    assert_eq!((report.failed, report.skipped, report.exit_code), (1, 1, 4));
    assert!(store.list().unwrap().is_empty());
}

#[test]
fn project_selection_leaves_the_others_out_and_names_a_missing_one() {
    let d = dir();
    write_xer(&d.join("in.xer"), "BAT-3");
    let job = |projects: &str| format!(r#"{{"schema":"sam_xer_batch_v1","workspace":"w.db","jobs":[{{"action":"import-xer","id":"in","file":"in.xer","encoding":"windows1252","context":{CTX},"projects":{projects}}}]}}"#);
    let (report, store) = run(&d, &job(r#"["OTHER"]"#));
    assert_eq!(report.failed, 1);
    assert!(report.jobs[0].error.as_deref().unwrap().contains("BAT-3"));
    assert!(store.list().unwrap().is_empty());
    let d2 = dir();
    write_xer(&d2.join("in.xer"), "BAT-3");
    let (report, store) = run(&d2, &job(r#"["BAT-3"]"#));
    assert_eq!(report.succeeded, 1);
    assert_eq!(store.list().unwrap().len(), 1);
}

#[test]
fn an_existing_output_file_is_never_replaced() {
    let d = dir();
    write_xer(&d.join("in.xer"), "BAT-4");
    std::fs::write(d.join("out.xer"), b"keep me").unwrap();
    let config = format!(r#"{{"schema":"sam_xer_batch_v1","workspace":"w.db","jobs":[
        {{"action":"import-xer","id":"in","file":"in.xer","encoding":"windows1252","context":{CTX}}},
        {{"action":"export-xer","id":"out","project":"BAT-4","route":"inputs","export_date":"2026-11-07","currency":"CAD","file":"out.xer"}}]}}"#);
    let (report, _) = run(&d, &config);
    assert_eq!(report.jobs[1].status, "failed");
    assert_eq!(std::fs::read(d.join("out.xer")).unwrap(), b"keep me");
}

#[test]
fn a_native_project_needs_a_date_and_currency_on_the_schedule_route() {
    let d = dir();
    let mut store = Workspace::create(&d.join("w.db")).unwrap();
    native("NAT-1", "Native").save(&mut store).unwrap();
    let config = r#"{"schema":"sam_xer_batch_v1","workspace":"w.db","jobs":[{"action":"export-xer","id":"o","project":"NAT-1","route":"schedule","file":"o.xer"}]}"#;
    let parsed = xer_batch::parse(config.as_bytes()).unwrap();
    let report = xer_batch::run(&parsed, config.as_bytes(), &d, &mut store);
    assert_eq!(report.exit_code, 4);
    assert!(!d.join("o.xer").exists());
}

#[test]
fn the_shared_job_refuses_a_native_project_and_names_why() {
    let s = native("NAT-2", "Native");
    let current = sam_commands::lan::ProjectRevision { revision: 1, state: s.state().clone() };
    let error = xer_batch::export_shared_project(current, &dir().join("x.xer")).unwrap_err();
    assert!(error.contains("no retained source file"), "{error}");
}

#[test]
fn the_draft_has_the_project_name_subject_and_the_exact_xer_bytes() {
    let xer: Vec<u8> = (0..=255u8).cycle().take(1000).collect();
    let draft = send_project::assemble("Tower Fit-out", "TWR-1", "pm@example.com", &xer, true);
    assert!(String::from_utf8(draft.eml.clone()).unwrap().contains("The XER file for project TWR-1 is attached.\r\n\r\nTo look at it without SAM, save the file and choose it on this page. It opens in your browser and stays on your computer.\r\nhttps://cloud.samandsain.com/try/\r\n"));
    assert!(!String::from_utf8(send_project::assemble("T", "TWR-1", "", &xer, false).eml).unwrap().contains("https://"));
    let text = String::from_utf8(draft.eml.clone()).unwrap();
    assert!(text.starts_with("X-Unsent: 1\r\nTo: pm@example.com\r\nSubject: Tower Fit-out\r\n"));
    assert_eq!(draft.attachment_name, "TWR-1.xer");
    assert_eq!(draft.attachment_bytes, 1000);
    assert_eq!(draft.attachment_sha256, sam_domain::sha256(&xer));
    let body = text.split("Content-Transfer-Encoding: base64\r\n\r\n").nth(1).unwrap().split("\r\n--").next().unwrap().replace("\r\n", "");
    assert_eq!(decode(&body), xer);
    assert!(String::from_utf8(send_project::assemble("Tour é", "T", "", &xer, true).eml).unwrap().contains("Subject: =?UTF-8?B?"));
}

#[test]
fn recipients_are_checked_and_a_draft_is_never_overwritten() {
    assert!(send_project::check_recipient("").is_ok());
    assert!(send_project::check_recipient("a@b.co").is_ok());
    for bad in ["a", "a@b", "a b@c.com", "a@b.com,c@d.com", "@b.com", "a@.com"] { assert!(send_project::check_recipient(bad).is_err(), "{bad}"); }
    let d = dir();
    let draft = send_project::assemble("N", "ID 1", "", b"x", true);
    let path = send_project::write_draft(&d, "ID 1", &draft).unwrap();
    assert_eq!(path.file_name().unwrap(), "ID_1-draft.eml");
    assert!(send_project::write_draft(&d, "ID 1", &draft).is_err());
    assert!(send_project::write_draft(&d.join("missing"), "ID 1", &draft).is_err());
}

#[test]
fn a_native_project_draft_needs_date_and_currency() {
    let s = native("NAT-3", "Native three");
    assert!(send_project::build(&s, "", None, None, true).is_err());
    let draft = send_project::build(&s, "", Some("2026-11-07"), Some("CAD"), true).unwrap();
    assert_eq!(draft.subject, "Native three");
    assert!(draft.attachment_bytes > 0);
}
