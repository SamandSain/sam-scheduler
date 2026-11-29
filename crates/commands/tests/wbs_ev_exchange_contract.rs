//! the project's) both ways in files, for every technique: XER PROJWBS ev_compute_type, ev_user_pct,
//! ev_etc_compute_type, ev_etc_user_value and XML EarnedValueComputeType, EarnedValueUserPercent,
//! EarnedValueETCComputeType, EarnedValueETCUserValue (on the WBS elements and the Project element). Version-aware: the
//! same codes for every release the standard behaviour writes. Written for the end-of-build test run
//! (not run when written).
use sam_commands::{Command, Session, new_document};
use sam_domain::finance::{self, EtcPolicy, Record, Technique};
use sam_exchange::{
    TextEncoding, XerDocument,
    project_import::{self, ImportContext},
};
use std::collections::BTreeMap;

/// ROOT > A (A1), B, C, D, E: one element per technique (ROOT, the project, Custom percent complete with PF = Custom).
fn session() -> Session {
    let mut s = Session::new(new_document("EV", "Earned value", "2026-03-02 08:00").unwrap()).unwrap();
    for (id, parent) in [("A", "ROOT"), ("A1", "A"), ("B", "ROOT"), ("C", "ROOT"), ("D", "ROOT"), ("E", "ROOT")] {
        s.execute(Command::AddWbs { id: id.into(), name: format!("Name {id}"), parent: parent.into() }).unwrap();
    }
    s.execute(Command::UpsertActivity { previous_id: None, id: "T1".into(), name: "Task".into(), wbs: "A".into(), duration_hours: 8 })
.unwrap();
    s
}

/// Every performance technique and every ETC technique, each on its own element.
fn settings() -> Vec<(&'static str, Technique, EtcPolicy)> {
    vec![
        ("ROOT", Technique::CustomStart { percent: "12.5".into() }, EtcPolicy::Fixed { hundredths: 88 }),
        ("A", Technique::ZeroHundred, EtcPolicy::BudgetRate),
        ("A1", Technique::FiftyFifty, EtcPolicy::InverseCpi),
        ("B", Technique::WbsMilestones, EtcPolicy::InverseCpiSpi),
        ("C", Technique::ResourceCurves, EtcPolicy::Remaining),
        ("D", Technique::Manual, EtcPolicy::Fixed { hundredths: 150 }),
    ]
}

fn with_settings() -> sam_domain::workspace::ProjectDocument {
    let mut doc = session().document().clone();
    for (wbs, technique, etc) in settings() {
        let record = Record::WbsTechnique { wbs_id: wbs.into(), technique, etc: Some(etc) };
        doc.finance.push(serde_json::to_value(record).unwrap());
    }
    finance::validate(&doc).unwrap();
    doc
}

fn expected() -> BTreeMap<String, (String, String, String, String)> {
    [
        ("ROOT", ("EC_User_pct", "12.5", "EE_PF_user", "0.88")),
        ("A", ("EC_0_100", "", "EE_PF_1", "")),
        ("A1", ("EC_50_50", "", "EE_PF_cpi", "")),
        ("B", ("EC_WBS_pct", "", "EE_PF_cpi_spi", "")),
        ("C", ("EC_PctCmp_Spread", "", "EE_Rem_hr", "")),
        ("D", ("EC_Cmp_pct", "", "EE_PF_user", "1.5")),
        ("E", ("EC_Cmp_pct", "", "EE_Rem_hr", "")),
    ]
.into_iter()
.map(|(k, (a, b, c, d))| (k.to_owned(), (a.to_owned(), b.to_owned(), c.to_owned(), d.to_owned())))
.collect()
}

/// One XER table's field names and rows.
fn table(xer: &str, name: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let mut lines = xer.lines().skip_while(|l| *l != format!("%T\t{name}"));
    lines.next().expect("table present");
    let fields = lines.next().unwrap().split('\t').skip(1).map(str::to_owned).collect();
    let rows = lines.take_while(|l| l.starts_with("%R")).map(|l| l.split('\t').skip(1).map(str::to_owned).collect()).collect();
    (fields, rows)
}

/// The four PROJWBS cells of each element, by WBS code (the project's own element as ROOT).
fn cells(xer: &str) -> BTreeMap<String, (String, String, String, String)> {
    let (f, rows) = table(xer, "PROJWBS");
    let col = |n: &str| f.iter().position(|x| x == n).unwrap_or_else(|| panic!("PROJWBS has no {n}: {f:?}"));
    rows.iter()
.map(|r| {
            let code = if r[col("proj_node_flag")] == "Y" { "ROOT".to_owned() } else { r[col("wbs_short_name")].clone() };
            let at = |n: &str| r[col(n)].clone();
            (code, (at("ev_compute_type"), at("ev_user_pct"), at("ev_etc_compute_type"), at("ev_etc_user_value")))
        })
.collect()
}

fn export(doc: &sam_domain::workspace::ProjectDocument) -> String {
    String::from_utf8(sam_exchange::project_export::export(doc, "2026-03-02", "CAD").unwrap().bytes).unwrap()
}

fn import_text(text: &str, doc: &sam_domain::workspace::ProjectDocument) -> project_import::Preview {
    project_import::preview_source(text.as_bytes().to_vec(), TextEncoding::Windows1252, ImportContext::from_settings(&doc.settings)).unwrap()
}

/// Each element's (technique, ETC) as comparable text.
/// The project's root WBS is shown as ROOT whatever its ID: a file names the root WBS after the Project ID, so a project
/// read back from a file holds it under that ID, where a SAM-native one holds "ROOT" (tfR2).
fn shown(doc: &sam_domain::workspace::ProjectDocument) -> BTreeMap<String, String> {
    let root = doc.input.wbs.iter().find(|w| w.parent.is_none()).map(|w| w.id.clone());
    finance::techniques(doc).unwrap().into_iter()
.map(|(k, (t, e))| (if Some(&k) == root.as_ref() { "ROOT".to_owned() } else { k }, format!("{t:?} / {e:?}"))).collect()
}

#[test]
fn the_compat_codes_cover_every_technique_both_ways() {
    for (_, technique, etc) in settings() {
        let cells = finance::compat_cells(&technique, etc);
        let back = Technique::from_compat(&cells[0].1, &cells[1].1).unwrap();
        assert_eq!(format!("{back:?}"), format!("{technique:?}"));
        assert_eq!(EtcPolicy::from_compat(&cells[2].1, &cells[3].1).unwrap(), etc);
    }
    // The standard new-element values store no record; blank cells (a file without the columns) are the same.
    let mut notes = vec![];
    assert!(finance::record_from_compat("W", "EC_Cmp_pct", "6", "EE_Rem_hr", "0.88", &mut |n| notes.push(n)).is_none());
    assert!(finance::record_from_compat("W", "", "", "", "", &mut |n| notes.push(n)).is_none());
    assert!(notes.is_empty());
    // XML writes percents as "6.0": read as SAM's "6".
    assert!(matches!(Technique::from_compat("EC_User_pct", "6.0").unwrap(), Technique::CustomStart { percent } if percent == "6"));
    assert_eq!(EtcPolicy::from_compat("EE_PF_user", "0.880").unwrap(), EtcPolicy::Fixed { hundredths: 88 });
    // Not readable: a code SAM has no technique for, a percent over 100, a factor with three decimals or out of range.
    assert!(Technique::from_compat("EC_Someday", "").is_err());
    assert!(Technique::from_compat("EC_User_pct", "101").is_err());
    assert!(EtcPolicy::from_compat("EE_PF_spi", "").is_err());
    assert!(EtcPolicy::from_compat("EE_PF_user", "0.885").is_err());
    assert!(EtcPolicy::from_compat("EE_PF_user", "0").is_err());
    assert!(EtcPolicy::from_compat("EE_PF_user", "101").is_err());
}

#[test]
fn native_xer_writes_every_technique_and_reads_it_back() {
    // Without a technique record PROJWBS keeps its earlier columns.
    let plain = export(session().document());
    let (pf, _) = table(&plain, "PROJWBS");
    assert!(!pf.iter().any(|f| f == "ev_compute_type"), "{pf:?}");

    let doc = with_settings();
    let text = export(&doc);
    assert_eq!(cells(&text), expected());
    let back = import_text(&text, &doc);
    assert_eq!(shown(&back.document), shown(&doc));
    assert!(finance::validate(&back.document).is_ok(), "the records may sit beside the retained file");
}

#[test]
fn every_release_stamp_reads_the_same_codes() {
    let doc = with_settings();
    let text = export(&doc);
    let stamp = text.lines().next().unwrap().split('\t').nth(1).unwrap().to_owned();
    for release in ["25.12", "22.12", "15.2", "8.2", "6.0"] {
        let restamped = text.replacen(&format!("ERMHDR\t{stamp}"), &format!("ERMHDR\t{release}"), 1);
        let back = import_text(&restamped, &doc);
        assert_eq!(shown(&back.document), shown(&doc), "release {release}");
    }
}

#[test]
fn an_unreadable_code_or_value_is_named_and_kept_in_the_source() {
    let doc = with_settings();
    let text = export(&doc).replace("EC_0_100", "EC_Someday").replace("\tEE_PF_user\t1.5", "\tEE_PF_user\t1.555");
    let back = import_text(&text, &doc);
    let notes = &back.report.notes;
    assert!(notes.iter().any(|n| n.contains("WBS A:") && n.contains("EC_Someday")), "{notes:?}");
    assert!(notes.iter().any(|n| n.contains("WBS D:") && n.contains("1.555")), "{notes:?}");
    let t = finance::techniques(&back.document).unwrap();
    // A keeps its readable ETC (PF = 1) with Activity percent complete; D had nothing else, so it stores nothing.
    assert!(matches!(&t["A"], (Technique::Manual, EtcPolicy::BudgetRate)));
    assert!(!t.contains_key("D"));
}

#[test]
fn a_project_that_keeps_its_compat_file_leaves_the_files_cells_and_an_older_import_keeps_them_too() {
    let doc = with_settings();
    let text = export(&doc);
    let preview = project_import::preview(text.as_bytes().to_vec(), TextEncoding::Windows1252, ImportContext::from_settings(&doc.settings)).unwrap();
    let imported = preview.document.clone();
    assert_eq!(shown(&imported), shown(&doc));
    // Its export writes the file's cells as they are.
    let out = sam_exchange::source_schedule::export(&imported, None).unwrap();
    assert_eq!(cells(&String::from_utf8(out.bytes).unwrap()), expected());
    let mut older = imported.clone();
    older.finance.retain(|v| v["kind"] != "sam_wbs_ev_technique_v1");
    let out = sam_exchange::source_schedule::export(&older, None).unwrap();
    assert_eq!(cells(&String::from_utf8(out.bytes).unwrap()), expected());
    // The records are read-only beside the file: a technique edit still needs a native document.
    let mut s = Session::new(imported).unwrap();
    let edit = sam_domain::finance::Edit::Save {
        record: Record::WbsTechnique { wbs_id: "E".into(), technique: Technique::ZeroHundred, etc: None },
        replace: false,
    };
    assert!(s.execute(Command::EditFinance { edit }).is_err());
}

#[test]
fn compat_xml_writes_the_project_and_wbs_elements_and_reads_them_back() {
    let doc = with_settings();
    let text = export(&doc);
    let xer = XerDocument::parse_as_compat_loads(text.as_bytes().to_vec(), TextEncoding::Windows1252).unwrap().0;
    let xml = sam_exchange::compat_xml::from_xer(&xer, "EV").unwrap();
    let xml_text = String::from_utf8(xml.bytes.clone()).unwrap();
    for element in [
        "<EarnedValueComputeType>Custom Percent Complete</EarnedValueComputeType>",
        "<EarnedValueETCComputeType>PF = Custom Value</EarnedValueETCComputeType>",
        "<EarnedValueETCUserValue>0.88</EarnedValueETCUserValue>",
        "<EarnedValueUserPercent>12.5</EarnedValueUserPercent>",
        "<EarnedValueComputeType>0 / 100</EarnedValueComputeType>",
        "<EarnedValueComputeType>50 / 50</EarnedValueComputeType>",
        "<EarnedValueComputeType>WBS Milestones Percent Complete</EarnedValueComputeType>",
        "<EarnedValueComputeType>Activity Percent Complete using Resource Curves</EarnedValueComputeType>",
        "<EarnedValueETCComputeType>PF = 1</EarnedValueETCComputeType>",
        "<EarnedValueETCComputeType>PF = 1 / CPI</EarnedValueETCComputeType>",
        "<EarnedValueETCComputeType>PF = 1 / (CPI * SPI)</EarnedValueETCComputeType>",
        "<EarnedValueETCUserValue>1.5</EarnedValueETCUserValue>",
    ] {
        assert!(xml_text.contains(element), "{element} missing");
    }
    let ctx = ImportContext::from_settings(&doc.settings);
    let back = sam_exchange::xml_import::preview(xml.bytes, ctx).unwrap();
    assert_eq!(shown(&back.document), shown(&doc));
    let out = sam_exchange::xml_export::export(&back.document, false).unwrap();
    assert!(out.report.unchanged);
    let mut older = back.document.clone();
    older.finance.retain(|v| v["kind"] != "sam_wbs_ev_technique_v1");
    assert!(sam_exchange::xml_export::export(&older, false).unwrap().report.unchanged);
}
