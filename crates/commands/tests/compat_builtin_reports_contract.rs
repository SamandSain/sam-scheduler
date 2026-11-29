//! The standard built-in reports against the 25.12 release's own outputs.
//!
//! reports): each report ran, as its HTML File (.htm) and Delimited Text File (.csv). SAM runs the same report on the
//! same date and the two are compared with only whitespace normalised (runs of spaces, tabs and line ends count as one
//! space). Exact byte equality is counted beside it.
use sam_exchange::TextEncoding;
use sam_exchange::project_import::{self, GlobalData};

/// The day ran the reports (This Week / Next Week count from it).
const RUN_DATE: (i32, u32, u32) = (2026, 11, 24);
/// The reports the standard outputs were captured for.
const CAPTURED: &[&str] = &["IS-01", "RA-01", "RA-02", "RA-04", "RA-05", "RF-01", "RF-02", "RF-03", "RS-01", "FS-01", "CV-01", "CV-02"];

fn fixtures() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("fixtures")
}

fn scheduled() -> sam_commands::Session {
    let bytes = std::fs::read(fixtures().join("refusefix").join("capdb-rich-full.xer")).unwrap();
    let context: project_import::ImportContext = serde_json::from_value(serde_json::json!({
        "automatic_scheduling": false, "level_during_scheduling": false,
        "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true
    }))
.unwrap();
    let globals = GlobalData::compat_new_database();
    let _scope = project_import::enter_global_data(&globals);
    let preview = project_import::preview_source(bytes, TextEncoding::Windows1252, context).unwrap();
    let mut session = sam_commands::Session::new(preview.document).unwrap();
    session.schedule().unwrap();
    session
}

/// The text with the byte-order mark removed and every run of whitespace made one space.
fn normalised(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)).into_owned();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Where two normalised texts first differ, with some of each around it.
fn first_difference(sam: &str, compat: &str) -> String {
    let at = sam.chars().zip(compat.chars()).take_while(|(a, b)| a == b).count();
    let around = |s: &str| s.chars().skip(at.saturating_sub(80)).take(200).collect::<String>();
    format!("at character {at}:\n    SAM: {}\n    the standard behaviour:  {}", around(sam), around(compat))
}

#[test]
fn builtin_reports_equal_reference_outputs_for_capdb_rich_full() {
    let session = scheduled();
    let run_date = chrono::NaiveDate::from_ymd_opt(RUN_DATE.0, RUN_DATE.1, RUN_DATE.2).unwrap();
    let dir = fixtures().join("compat_reports");
    let mut differences = Vec::new();
    let (mut files, mut equal, mut exact) = (0, 0, 0);
    for id in CAPTURED {
        let out = session.run_builtin_report(id, run_date).unwrap_or_else(|e| panic!("{id}: {e}"));
        for (ext, sam) in [("htm", &out.html), ("csv", &out.text)] {
            let Ok(compat) = std::fs::read(dir.join(format!("compat-report-{id}.{ext}"))) else { continue };
            files += 1;
            if *sam == compat {
                exact += 1;
            }
            let (s, p) = (normalised(sam), normalised(&compat));
            if s == p {
                equal += 1;
            } else {
                differences.push(format!("{id}.{ext} {}", first_difference(&s, &p)));
            }
        }
    }
    eprintln!("compat_builtin_reports_contract: {equal} of {files} files equal (whitespace normalised), {exact} byte for byte");
    assert_eq!(files, 22, "The standard behaviour wrote 22 files for the 12 reports");
    assert!(differences.is_empty(), "{} of {files} differ from the expected result:\n{}", differences.len(), differences.join("\n"));
}

/// Every report the standard Reports window lists is in SAM's catalogue under the standard name; the captured ones run.
#[test]
fn the_catalogue_lists_reference_reports_and_runs_the_captured_ones() {
    let catalogue = sam_commands::compat_builtin_reports::builtin_reports().unwrap();
    for id in CAPTURED {
        assert!(catalogue.iter().any(|r| r.id == *id && r.runnable), "{id} runs");
    }
    let rs01 = catalogue.iter().find(|r| r.id == "RS-01").unwrap();
    assert_eq!((rs01.name.as_str(), rs01.group.join(" / ").as_str(), rs01.scope.as_str()), ("RS-01  Resource Details", "Project Office / Resources", "Global"));
    assert!(catalogue.iter().filter(|r| r.group.first().map(String::as_str) == Some("Project Office")).count() >= 16);
    // A report the standard definition of which is not captured is listed and refused with a reason.
    let session = scheduled();
    let run_date = chrono::NaiveDate::from_ymd_opt(RUN_DATE.0, RUN_DATE.1, RUN_DATE.2).unwrap();
    let refused = session.run_builtin_report("AC-01", run_date).unwrap_err();
    assert!(refused.contains("definition is not available yet"), "{refused}"); // r19: wording of the refusal since the own-words sweep
}
