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
