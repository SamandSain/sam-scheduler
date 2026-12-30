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

fn scheduled() -> sam_commands::Session { opened("refusefix/capdb-rich-full.xer") }

fn opened(file: &str) -> sam_commands::Session {
    let mut session = imported(file);
    session.schedule().unwrap();
    session
}

fn imported(file: &str) -> sam_commands::Session {
    let bytes = std::fs::read(fixtures().join(file)).unwrap();
    let context: project_import::ImportContext = serde_json::from_value(serde_json::json!({
        "automatic_scheduling": false, "level_during_scheduling": false,
        "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true
    }))
.unwrap();
    let globals = GlobalData::compat_new_database();
    let _scope = project_import::enter_global_data(&globals);
    let preview = project_import::preview_source(bytes, TextEncoding::Windows1252, context).unwrap();
    sam_commands::Session::new(preview.document).unwrap()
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
    let refused = session.run_builtin_report("PS-01", run_date).unwrap_err();
    assert!(refused.contains("definition is not available yet"), "{refused}"); // r19: wording of the refusal since the own-words sweep
}

/// The reports with a layout of SAM's own (29 Dec 2026): every one runs, each lists what the project holds, and the figures are those
/// of the windows. SAM_REPORTS_OUT keeps the pages to look at.
#[test]
fn every_listed_report_runs_and_lists_what_the_project_holds() {
    let mut session = scheduled();
    // The project as it stands as its own baseline, so that the comparisons have something to compare with.
    let first = session.capture_baseline_in_memory("Now", Default::default()).and_then(|id| session.assign_baseline(sam_domain::baselines::BaselineSlot::Project, Some(&id)));
    let run_date = chrono::NaiveDate::from_ymd_opt(RUN_DATE.0, RUN_DATE.1, RUN_DATE.2).unwrap();
    let mut company = sam_domain::global_security::Settings::default();
    company.accounts.insert("dana".into(), "Administrator".into());
    company.user_obs.insert(sam_domain::global_security::UserObs { account: "dana".into(), obs: "Enterprise".into(), profile: "Project Superuser".into() });
    let out = std::env::var_os("SAM_REPORTS_OUT").map(std::path::PathBuf::from);
    if let Some(out) = &out { std::fs::create_dir_all(out).unwrap(); }
    let mut records = std::collections::BTreeMap::new();
    let mut failed = Vec::new();
    for report in sam_commands::compat_builtin_reports::builtin_reports().unwrap().into_iter().filter(|r| r.runnable) {
        match session.run_builtin_report_for(&report.id, run_date, Some(&company)) {
            Ok(page) => {
                if let Some(out) = &out { std::fs::write(out.join(format!("{}.htm", report.id.replace(['@', '&', ' '], "_"))), &page.html).unwrap(); }
                records.insert(report.id, (page.records, String::from_utf8(page.text).unwrap()));
            }
            Err(error) => failed.push(format!("{}: {error}", report.id)),
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
    assert_eq!(records.len(), 97);
    let empty: Vec<&String> = records.iter().filter(|(_, (n, _))| *n == 0).map(|(id, _)| id).collect();
    eprintln!("a baseline: {first:?}; reports without a line for this project: {empty:?}");
    assert!(first.is_ok(), "{first:?}");
    let activities = session.document().input.activities.len();
    assert_eq!(records["SR-02"].0, activities, "every activity beside its baseline");
    for id in ["SR-01", "AD-01", "ST-01", "SR-07", "AC-01@Cost", "AC-02", "AC-03"] {
        assert_eq!(records[id].0, activities, "{id} lists every activity");
    }
    for id in ["RI-03", "IS-02", "AD-02", "AD-04", "EX-01", "RC-01", "PW-04", "RS-02", "RS-03", "RL-01", "RL-04", "RL-06", "CV-03", "WB-01", "WB-02", "LG-01", "GS-01", "GS-02", "GS-03", "OB-01"] {
        assert!(records[id].0 > 0, "{id} is empty: {}", records[id].1);
    }
    // A finish milestone has no start: it stands where its finish puts it, not before all the others.
    let at = |code: &str| records["ST-01"].1.find(&format!("\n{code},")).unwrap_or_else(|| panic!("{code}: {}", records["ST-01"].1));
    assert!(at("A1000") < at("A1090"), "{}", records["ST-01"].1);
    // The same total by activity, by WBS and by project, and the loading of a week adds up to that of a month.
    let total = |id: &str, column: usize| records[id].1.lines().filter(|l| l.starts_with("Report Total")).map(|l| cells(l)[column].replace(',', "").parse::<f64>().unwrap()).next().unwrap_or_else(|| panic!("{id}: {}", records[id].1));
    assert_eq!(total("AC-02", 2), total("EP-03", 2), "budgeted cost by activity and by project");
    assert_eq!(total("RL-01", 3), total("RL-03", 3), "cost by day and by month");
    assert_eq!(total("RL-02", 3), total("RL-06", 3), "units by day and by week");
}

/// A project from a file without a single resource: every report runs, those about resources without a line.
#[test]
fn a_project_without_resources_has_every_report() {
    let session = imported("calc6/late_tie_negative_ss_rows_swapped.xer");
    let run_date = chrono::NaiveDate::from_ymd_opt(RUN_DATE.0, RUN_DATE.1, RUN_DATE.2).unwrap();
    for id in ["RL-01", "RL-03", "RL-06", "RC-02", "PR-01", "CE-05", "ST-01", "AC-02"] {
        if let Err(error) = session.run_builtin_report(id, run_date) { panic!("{id}: {error}") }
    }
}

/// The money of a project with prices and expenses comes to the same in every report that adds it up another way.
#[test]
fn costs_and_earned_value_agree_across_the_reports() {
    let mut session = opened("period-compat/period-expenses/input.xer");
    let id = session.capture_baseline_in_memory("Now", Default::default()).unwrap();
    session.assign_baseline(sam_domain::baselines::BaselineSlot::Project, Some(&id)).unwrap();
    let run_date = chrono::NaiveDate::from_ymd_opt(RUN_DATE.0, RUN_DATE.1, RUN_DATE.2).unwrap();
    let out = std::env::var_os("SAM_REPORTS_OUT").map(std::path::PathBuf::from);
    if let Some(out) = &out { std::fs::create_dir_all(out).unwrap(); }
    let total = |report: &str, column: usize| {
        let page = session.run_builtin_report(report, run_date).unwrap();
        if let Some(out) = &out { std::fs::write(out.join(format!("costs-{}.htm", report.replace(['@', '&', ' '], "_"))), &page.html).unwrap(); }
        let text = String::from_utf8(page.text).unwrap();
        let line = text.lines().rfind(|l| l.starts_with("Report Total")).unwrap_or_else(|| panic!("{report}: {text}")).to_owned();
        cells(&line)[column].replace(',', "").parse::<f64>().unwrap_or_else(|e| panic!("{report} column {column}: {e} in {line}"))
    };
    // Before the first Schedule in SAM the costs are the same: they are the file's.
    let before = String::from_utf8(imported("period-compat/period-expenses/input.xer").run_builtin_report("EP-03", run_date).unwrap().text).unwrap();
    assert!(before.contains("'21,200.00','4,730.00','16,470.00','21,200.00'"), "{before}");
    let budget = total("AC-02", 2);
    assert!(budget > 0.);
    assert_eq!(budget, total("EP-03", 2));
    let expenses = total("EX-01", 3);
    assert_eq!((expenses, expenses), (total("EX-02", 3), total("EX-05", 2)), "expenses by activity, by project and by category");
    // What has no category or no cost account stands on a line of its own, so nothing is missing from the total.
    let text = |id: &str| String::from_utf8(session.run_builtin_report(id, run_date).unwrap().text).unwrap();
    assert!(text("EX-05").contains("Without a category"), "{}", text("EX-05"));
    assert_eq!(total("CC-01", 4), budget, "every cost by cost account: {}", text("CC-01"));
    // Spent so far, as the file says: 4,480 for the crews and 250 of expenses.
    for (id, column) in [("AC-02", 3), ("EP-03", 3), ("AC-01@Cost", 6)] { assert_eq!(total(id, column), 4730., "actual cost in {id}: {}", text(id)); }
    assert_eq!(total("AC-02", 3) + total("AC-02", 4), total("AC-02", 5), "spent and left are the cost at completion");
    // Resources and expenses together are the project's budget.
    assert_eq!(total("CE-05", 5) + expenses, budget);
    assert_eq!(total("RL-05", 3), total("RL-01", 3), "loading by week and by day");
    // The whole budget lies somewhere in time, that of work already started or done too.
    assert_eq!((total("RL-06", 3), total("RL-06", 4)), (total("PR-01", 3), total("PR-01", 4)), "hours by week and by resource: {}", text("RL-06"));
    // Earned value: the budget at completion is the budget, and the variance is what was earned less what was spent.
    assert_eq!(total("AC-01@Cost", 3), budget);
    assert_eq!(total("AC-01@Cost", 5) - total("AC-01@Cost", 6), total("AC-01@Cost", 7));
    assert_eq!(total("AC-01@Cost", 3), total("EP-02@Cost & Schedule", 2));
    // Planned value too: a baseline taken under way knows what its started and finished work was to have earned.
    assert!(total("AC-01@Cost", 4) >= 2_200., "{}", text("AC-01@Cost"));
    assert!((total("AC-01@Cost", 5) - total("AC-01@Cost", 4) - total("AC-01@Cost", 8)).abs() < 0.02);
}

/// The values of a line of a delimited text file; one with a comma stands in single quotes.
fn cells(line: &str) -> Vec<String> {
    let (mut out, mut quoted) = (vec![String::new()], false);
    for c in line.chars() {
        match c {
            '\'' => quoted = !quoted,
            ',' if !quoted => out.push(String::new()),
            c => out.last_mut().unwrap().push(c),
        }
    }
    out
}
