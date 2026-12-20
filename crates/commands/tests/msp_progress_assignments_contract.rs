// Audit r34 findings 3 and 4: a project read from an XER writes the same assignments into MPX as into Microsoft Project
// XML, and SAM reads back what it writes for a progressed, resource-loaded project (XML and MPX). The three course XERs
// (MGCC baseline, update 1, update 2: the invented project of SAM's course) are kept in tests/fixtures/course-mgcc.
// Written for the end-of-build test pass; not run while building.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod integration { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/integration.rs")); }

use integration::*;
use sam_exchange::msp_xml::Format;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

const COURSE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/course-mgcc");
const FILES: [&str; 3] = ["MGCC update 0 baseline.xer", "MGCC update 1.xer", "MGCC update 2.xer"];

fn course(name: &str) -> Option<Vec<u8>> {
    let path = PathBuf::from(COURSE).join(name);
    // The fixtures are part of the repository: a missing one is a failure, never a skip.
    Some(std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
}

fn imported(bytes: &[u8]) -> Bench {
    let mut bench = Bench::empty();
    let path = bench.fresh_path("import", "xer");
    std::fs::write(&path, bytes).unwrap();
    let ids = bench.import_xer(&path);
    bench.id = ids.first().cloned().expect("the file imported a project");
    bench
}

/// The check, then the save into a fresh workspace, as File > Import does; returns the import report.
fn read_back(format: Format, bytes: Vec<u8>) -> sam_exchange::msp_xml::MspImportReport {
    let (preview, mut session) = sam_commands::msp_exchange::import_check(format, bytes, context())
.unwrap_or_else(|e| panic!("SAM refused its own file: {e}"));
    assert!(!sam_commands::source_blocks_schedule(session.document()));
    let mut bench = Bench::empty();
    session.save(&mut bench.write()).unwrap_or_else(|e| panic!("the import save refused: {e}"));
    preview.report
}

fn count_75(text: &str) -> usize {
    text.lines().filter(|l| l.starts_with("75,")).count()
}

#[test]
fn course_xer_mpx_export_keeps_the_four_assignments_and_reads_back() {
    for name in FILES {
        let Some(bytes) = course(name) else { continue };
        let bench = imported(&bytes);
        let file = bench.fresh_path("export", "mpx");
        let report = bench.open().export_mpx(&file, false).unwrap();
        let text = String::from_utf8(std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(count_75(&text), 4, "{name}: MPX holds the four assignments");
        assert_eq!(report.assignments, 4, "{name}: the export receipt names them");
        assert_eq!(report.assignments_left_out, 0, "{name}");
        let back = read_back(Format::Mpx, text.into_bytes());
        assert_eq!(back.assignments, 4, "{name}: the import receipt names them");
        assert_eq!(back.activities, report.activities, "{name}");
        assert_eq!(back.relationships, report.relationships, "{name}");
    }
}

#[test]
fn course_xer_xml_export_reads_back_with_progress() {
    for name in FILES {
        let Some(bytes) = course(name) else { continue };
        let bench = imported(&bytes);
        let file = bench.fresh_path("export", "xml");
        let report = bench.open().export_msp(&file).unwrap();
        assert_eq!(report.assignments, 4, "{name}: the XML receipt names the assignments");
        let back = read_back(Format::Xml, std::fs::read(&file).unwrap());
        assert_eq!(back.assignments, 4, "{name}");
        assert_eq!(back.activities, report.activities, "{name}");
        assert_eq!(back.relationships, report.relationships, "{name}");
    }
}

#[test]
fn course_xer_mpx_and_xml_agree_on_assignments() {
    for name in FILES {
        let Some(bytes) = course(name) else { continue };
        let bench = imported(&bytes);
        let (x, m) = (bench.fresh_path("a", "xml"), bench.fresh_path("a", "mpx"));
        let xml = bench.open().export_msp(&x).unwrap();
        let mpx = bench.open().export_mpx(&m, false).unwrap();
        assert_eq!(xml.assignments, mpx.assignments, "{name}");
        assert_eq!(xml.activities, mpx.activities, "{name}");
        assert_eq!(xml.relationships, mpx.relationships, "{name}");
    }
}

/// A SAM-made project that is in progress (an assignment with no work done yet) exports to XML and MPX and previews.
#[test]
fn a_sam_made_progressed_workspace_previews_in_both_formats() {
    let Some(bytes) = course("MGCC update 2.xer") else { return };
    let bench = imported(&bytes);
    let (x, m) = (bench.fresh_path("sam", "xml"), bench.fresh_path("sam", "mpx"));
    bench.open().export_msp(&x).unwrap();
    bench.open().export_mpx(&m, false).unwrap();
    read_back(Format::Xml, std::fs::read(&x).unwrap());
    read_back(Format::Mpx, std::fs::read(&m).unwrap());
}

// ---------------------------------------------------------------------------------------------------------------
// activities, Activity IDs, Project ID, links (type and lag), calendars and, after Schedule, the same dates as the XER.
// ---------------------------------------------------------------------------------------------------------------

/// The file read as File > Import does (check, then save into a fresh workspace), as a bench holding the project.
fn msp_bench(format: Format, bytes: Vec<u8>) -> Bench {
    let (_, mut session) = sam_commands::msp_exchange::import_check(format, bytes, context())
.unwrap_or_else(|e| panic!("SAM refused its own file: {e}"));
    let mut bench = Bench::empty();
    session.save(&mut bench.write()).unwrap_or_else(|e| panic!("the import save refused: {e}"));
    bench.id = session.document().input.project.id.clone();
    bench
}

/// What Schedule shows for each activity: early start, early finish and total float.
fn schedule_results(session: &sam_commands::Session) -> BTreeMap<String, Vec<String>> {
    session.state().displayed_calculation().expect("Schedule's results are shown").activities.iter()
.map(|r| (r.key.activity.clone(), ["early_start_date", "early_end_date", "total_float_hr_cnt"].iter().map(|f| r.values.get(*f).cloned().unwrap_or_default()).collect()))
.collect()
}

fn links_of(session: &sam_commands::Session) -> BTreeSet<(String, String, String, String)> {
    session.document().input.relationships.iter()
.map(|r| (r.predecessor.clone(), r.successor.clone(), r.relationship_type.clone(), r.lag_hours.to_string()))
.collect()
}

/// Each activity's calendar as its working week and hours (a calendar's name may change on import, its working time may not).
fn calendars_of(session: &sam_commands::Session) -> BTreeMap<String, String> {
    let input = &session.document().input;
    input.activities.iter().map(|a| {
        let c = input.calendar_by_id(&a.calendar).unwrap_or_else(|| panic!("activity {} names no calendar of the project", a.id));
        (a.id.clone(), format!("{:?} {:?} {:?}", c.working_weekdays, c.work_intervals, c.weekday_intervals))
    }).collect()
}

fn assert_same_project(name: &str, what: &str, original: &sam_commands::Session, back: &sam_commands::Session) {
    assert_eq!(back.document().input.project.id, original.document().input.project.id, "{name} {what}: the Project ID");
    let ids = |s: &sam_commands::Session| s.document().input.activities.iter().map(|a| a.id.clone()).collect::<BTreeSet<_>>();
    assert_eq!(ids(back), ids(original), "{name} {what}: the Activity IDs");
    assert_eq!(links_of(back), links_of(original), "{name} {what}: the links with their types and lags");
    assert_eq!(calendars_of(back), calendars_of(original), "{name} {what}: each activity's calendar");
}

#[test]
fn course_xer_msp_xml_round_trip_gives_the_same_ids_links_calendars_and_dates() {
    for name in FILES {
        let Some(bytes) = course(name) else { continue };
        let bench = imported(&bytes);
        let original = bench.schedule(None);
        let file = bench.fresh_path("round", "xml");
        bench.open().export_msp(&file).unwrap();
        let back_bench = msp_bench(Format::Xml, std::fs::read(&file).unwrap());
        // Schedule used to refuse here: "Set an explicit fixed units/time rate for every assignment".
        let back = back_bench.schedule(None);
        assert_same_project(name, "XML", &original, &back);
        assert_eq!(schedule_results(&back), schedule_results(&original), "{name}: the dates after Schedule");
        for a in &back.document().input.activities {
            for value in &a.resources {
                let row = sam_domain::assignments::ResourceAssignment::read(value).unwrap();
                assert!(a.duration_hours.minutes() == 0 || row.fixed_units_per_hour.is_some(), "{name}: {} holds an explicit Units/Time", a.id);
            }
        }
    }
}

#[test]
fn course_xer_mpx_round_trip_gives_the_same_ids_links_calendars_and_dates() {
    for name in FILES {
        let Some(bytes) = course(name) else { continue };
        let bench = imported(&bytes);
        let original = bench.schedule(None);
        let file = bench.fresh_path("round", "mpx");
        bench.open().export_mpx(&file, false).unwrap();
        let back_bench = msp_bench(Format::Mpx, std::fs::read(&file).unwrap());
        let back = back_bench.schedule(None);
        assert_same_project(name, "MPX", &original, &back);
        assert_eq!(schedule_results(&back), schedule_results(&original), "{name}: the dates after Schedule");
    }
}

/// An MPX file from anywhere else keeps its own Text fields and its numbered tasks: only a file SAM wrote is read for SAM's IDs.
#[test]
fn a_foreign_mpx_text_field_is_not_taken_for_an_activity_id() {
    let mpx = "MPX,Other Tool,4.0,ANSI\r\n\
11,1,0,1,8,40\r\n\
20,Standard,1,1,1,1,1,1,1\r\n\
30,Plan,,,Standard,2027-01-04 08:00,,0,2027-01-04 08:00\r\n\
60,ID,Unique ID,Name,Outline Level,Duration,Text1\r\n\
70,1,1,Dig,1,2d,SHOULD-NOT-BE-AN-ID\r\n";
    let back = msp_bench(Format::Mpx, mpx.as_bytes().to_vec());
    let ids: Vec<String> = back.open().document().input.activities.iter().map(|a| a.id.clone()).collect();
    assert_eq!(ids, ["1"]);
}
