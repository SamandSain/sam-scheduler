//! schemacov3 round trips (written with the work, run once at the end of the whole build):
//! - a project from XML exports as XER (the standard behaviour exports any project as XER): every XER route accepts it, no SAM-private
//!   table is in the file, the header is an XER header, the lines end in CRLF and the project reads back with the same
//!   activities and relationships;
//! - a source-preserving XER export is written with CRLF line ends and the day of the export in the ERMHDR line;
//! - the XML writer names the columns with values it has no element for.
use sam_exchange::{TextEncoding, XerDocument, project_import::ImportContext, source_names, source_schedule, xml_import};

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}
fn ctx() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}
fn fixture(name: &str) -> Vec<u8> {
    {
        let bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/xchgacct").join(name)).unwrap();
        if name.ends_with(".xml") { sam_exchange::xml_namespace::expand_bytes(&bytes) } else { bytes }
    }
}

#[test]
fn a_project_from_compat_xml_exports_as_an_xer_the_import_reads_back() {
    let imported = xml_import::preview(fixture("capdb-rich-core-v2.compat-25.12.xml"), ctx()).unwrap();
    let doc = imported.document;
    let source = doc.source_xer.as_ref().unwrap();
    assert!(xml_import::refuse_xer_export(source).is_err(), "the predicate still says it came from XML");
    xml_import::xer_export_guard(source).expect("the export guard no longer refuses an XML project");
    let form = xml_import::xer_form_of_source(source, &doc.input.project.data_date).unwrap().unwrap();
    let text = String::from_utf8_lossy(&form.bytes).into_owned();
    assert!(text.starts_with("ERMHDR\t22.12\t") && !text.contains("SAMXML"), "{}", &text[..80.min(text.len())]);
    assert!(text.contains("\r\n") && !text.replace("\r\n", "").contains('\n'));
    let back = XerDocument::parse(form.bytes.clone(), TextEncoding::parse(&form.encoding).unwrap()).unwrap();
    assert_eq!(back.table("TASK").unwrap().rows.len(), imported.report.activities);
    assert_eq!(back.table("TASKPRED").unwrap().rows.len(), imported.report.relationships);
    // The names route and the full XER route both write it.
    let names = source_names::export(&doc).unwrap();
    assert!(!String::from_utf8_lossy(&names.bytes).contains("SAMXML"));
    let full = source_schedule::export(&doc, None).unwrap();
    let full_text = String::from_utf8_lossy(&full.bytes).into_owned();
    assert!(!full_text.contains("SAMXML") && full_text.starts_with("ERMHDR\t"));
    assert!(full.report.warnings.iter().any(|w| w.contains("came from XML")));
}

#[test]
fn a_source_preserving_xer_export_has_crlf_and_todays_export_date() {
    let xer = fixture("capdb-rich-core-v2.compat-25.12.xer");
    let preview = sam_exchange::project_import::preview(xer, TextEncoding::Windows1252, ctx()).unwrap();
    let export = source_schedule::export(&preview.document, None).unwrap();
    let text = String::from_utf8_lossy(&export.bytes).into_owned();
    assert!(!text.replace("\r\n", "").contains('\n'), "every line ends in CRLF");
    let today = today();
    assert_eq!(text.lines().next().unwrap().split('\t').nth(2), Some(today.as_str()));
}

#[test]
fn the_xml_writer_names_populated_columns_it_has_no_element_for() {
    let xer = XerDocument::parse(fixture("xv-curves.compat-25.12.xer"), TextEncoding::Windows1252).unwrap();
    let code = xer.table("PROJECT").unwrap().rows[0][xer.table("PROJECT").unwrap().field("proj_short_name").unwrap()].clone();
    let written = sam_exchange::compat_xml::from_xer(&xer, &code).unwrap();
    assert!(written.not_written.iter().any(|n| n.contains("columns with values the XML has no element for")), "{:?}", written.not_written);
}
