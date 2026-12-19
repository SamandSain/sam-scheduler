//! baselinexml: XML writes each SAM baseline as a BaselineProject the way the 25.12 release's XML export does
//! tests/fixtures/baselinexml); the standard XER carries no baseline, so SAM's XER writes none and says nothing about them; the
use sam_commands::{Session, new_document};
use sam_domain::baselines::{BaselineMeta, BaselineSlot};
use sam_exchange::{project_import::ImportContext, xml_import};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn ctx() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}
fn scratch(name: &str) -> std::path::PathBuf {
    // One folder per call: the tests of this target share a process and run in parallel.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("baselinexml-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let _ = std::fs::remove_file(&path);
    path
}
fn apply(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
fn activity(s: &mut Session, id: &str, hours: u32) {
    apply(s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":hours}));
}
/// A SAM project with two baselines: B1 (two activities, assigned as the Project baseline) and B2 (three).
fn project() -> (Session, Workspace, String, String) {
    let mut store = Workspace::create(&scratch("baselinexml.db")).unwrap();
    let mut s = Session::new(new_document("BLXML-1", "Baseline XML", "2026-11-02 08:00").unwrap()).unwrap();
    activity(&mut s, "A1000", 16);
    activity(&mut s, "A1010", 8);
    s.schedule().unwrap();
    s.save(&mut store).unwrap();
    let meta = BaselineMeta { baseline_type: None, date_added: Some("2026-11-23 10:30".into()), last_update: Some("2026-11-23 11:05".into()) };
    let b1 = s.capture_baseline_with("B1", meta).unwrap();
    s.save(&mut store).unwrap();
    activity(&mut s, "A1020", 24);
    s.schedule().unwrap();
    s.save(&mut store).unwrap();
    let b2 = s.capture_baseline("B2").unwrap();
    s.assign_baseline(BaselineSlot::Project, Some(&b1)).unwrap();
    s.save(&mut store).unwrap();
    (s, store, b1, b2)
}
fn top_level_blocks(xml: &str, name: &str) -> Vec<String> {
    let open = format!("\r\n  <{name}>\r\n");
    let close = format!("\r\n  </{name}>");
    let mut out = vec![];
    let mut at = 0;
    while let Some(i) = xml[at..].find(&open) {
        let start = at + i + 2;
        let end = xml[start..].find(&close).map(|j| start + j + close.len()).unwrap();
        out.push(xml[start..end].to_owned());
        at = end;
    }
    out
}
/// The names of an element's own fields: its direct children written on one line (two more spaces of indent).
fn field_names(block: &str) -> BTreeSet<String> {
    block
.lines()
.filter(|l| l.starts_with("    <") && !l.starts_with("     "))
.filter(|l| l.contains("</") || l.ends_with("/>"))
.filter_map(|l| l.trim_start().strip_prefix('<').map(|r| r.split(['>', ' ', '/']).next().unwrap().to_owned()))
.collect()
}

#[test]
fn compat_xml_writes_each_baseline_as_a_baseline_project_and_reads_them_back() {
    let (s, _store, b1, _b2) = project();
    let export = s.export_xml_bytes().unwrap();
    assert!(!export.report.not_written.iter().any(|n| n.contains("baseline")), "{:?}", export.report.not_written);
    let xml = String::from_utf8(export.bytes.clone()).unwrap();
    let blocks = top_level_blocks(&xml, "BaselineProject");
    assert_eq!(blocks.len(), 2);
    let project = &top_level_blocks(&xml, "Project")[0];
    let project_id = project.lines().find_map(|l| l.trim().strip_prefix("<ObjectId>")).unwrap().trim_end_matches("</ObjectId>").to_owned();
    for block in &blocks {
        assert!(block.contains(&format!("<OriginalProjectObjectId>{project_id}</OriginalProjectObjectId>")));
        assert!(block.contains("<BaselineTypeName />"));
        assert!(block.contains("<LastBaselineUpdateDate"));
    }
    // ProjectList lists both under the Project, and the Project names B1 as its Project baseline.
    assert_eq!(xml.matches("<BaselineProject ObjectId=").count(), 2);
    let first = blocks.iter().find(|b| b.contains("<Name><![CDATA[B1]]></Name>")).unwrap();
    let first_id = first.lines().find_map(|l| l.trim().strip_prefix("<ObjectId>")).unwrap().trim_end_matches("</ObjectId>");
    assert!(project.contains(&format!("<CurrentBaselineProjectObjectId>{first_id}</CurrentBaselineProjectObjectId>")), "{project}");
    assert!(first.contains("<DateAdded>2026-11-23T10:30:00</DateAdded>") && first.contains("<LastBaselineUpdateDate>2026-11-23T11:05:00</LastBaselineUpdateDate>"));
    // A baseline owns its objects: no ObjectId of its WBS or activities repeats the Project's.
    let ids = |b: &str| -> BTreeSet<String> {
        b.lines().filter_map(|l| l.trim().strip_prefix("<ObjectId>")).map(|v| v.trim_end_matches("</ObjectId>").to_owned()).collect()
    };
    assert!(ids(project).is_disjoint(&ids(first)), "the baseline repeats an ObjectId of the Project");

    // Round trip: the XML reads back as the same two baselines, the Project baseline and the details.
    let packet = xml_import::baseline_packet(export.bytes, ctx()).unwrap();
    assert_eq!(packet.baselines.len(), 2);
    let read = |name: &str| packet.baselines.iter().find(|b| b.name == name).unwrap_or_else(|| panic!("no baseline {name}"));
    assert_eq!(read("B1").document.input.activities.len(), 2);
    assert_eq!(read("B2").document.input.activities.len(), 3);
    assert_eq!(read("B1").meta.date_added.as_deref(), Some("2026-11-23 10:30"));
    assert_eq!(read("B1").meta.last_update.as_deref(), Some("2026-11-23 11:05"));
    assert_eq!(packet.project_baseline, xml_import::ProjectBaselineReference::ObjectId(first_id.to_owned()));
    let _ = b1;
}

#[test]
fn a_baseline_project_holds_only_the_fields_compat_writes() {
    let (s, _store, _b1, _b2) = project();
    let xml = String::from_utf8(s.export_xml_bytes().unwrap().bytes).unwrap();
    let mine = field_names(&top_level_blocks(&xml, "BaselineProject")[0]);
    let compat_xml = sam_exchange::xml_namespace::expand(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/baselinexml/compat-25.12-bl1.xml")).unwrap()).replace("\r\n", "\n").replace('\n', "\r\n");
    let compat = field_names(&top_level_blocks(&compat_xml, "BaselineProject")[0]);
    let extra: Vec<_> = mine.difference(&compat).collect();
    assert!(extra.is_empty(), "SAM writes fields the standard BaselineProject does not: {extra:?}");
    for must in ["BaselineTypeName", "BaselineTypeObjectId", "CheckOutDate", "OriginalProjectObjectId", "LastBaselineUpdateDate", "Id", "Name", "DataDate", "GUID"] {
        assert!(mine.contains(must), "BaselineProject lacks {must}");
    }
    // The standard file reads: its two baselines and the Project baseline B1 (ObjectId 369).
    let packet = xml_import::baseline_packet(compat_xml.into_bytes(), ctx()).unwrap();
    assert_eq!(packet.baselines.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["Capture database, rich - B1", "Capture database, rich - B2"]);
    assert_eq!(packet.project_baseline, xml_import::ProjectBaselineReference::ObjectId("369".into()));
}

#[test]
fn reference_xer_carries_no_baseline_and_neither_does_sams() {
    let (s, _store, _b1, _b2) = project();
    // The fixture is a Windows-1252 XER, not UTF-8.
    let compat = String::from_utf8_lossy(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/baselinexml/compat-25.12-bl1.xer")).unwrap()).into_owned();
    let projects = compat.lines().skip_while(|l| *l != "%T\tPROJECT").skip(2).take_while(|l| l.starts_with("%R")).count();
    assert_eq!(projects, 1, "The standard XER export holds the project alone");
    let path = scratch("no-baselines.xer");
    let report = s.export_xer(&path, "2026-11-23", "USD").unwrap();
    assert!(!report.warnings.iter().any(|w| w.to_ascii_lowercase().contains("baseline")), "{:?}", report.warnings);
    let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
    let rows = text.lines().skip_while(|l| *l != "%T\tPROJECT").skip(2).take_while(|l| l.starts_with("%R")).count();
    assert_eq!(rows, 1, "SAM's XER holds the project alone");
}

#[test]
fn the_xer_version_list_is_compat_25_12s() {
    assert_eq!(
        sam_exchange::xer_version::VERSIONS,
        ["22.12 and later", "15.2", "15.1", "8.2", "8.1", "8.0", "7.0", "6.2", "6.1", "6.0", "5.0"]
);
}

/// Every element kind a baseline holds (WBS, Activity, Relationship, Calendar...) carries the fields the standard behaviour writes for it
/// in a BaselineProject: here the WBS, which the standard behaviour writes without earned value settings and with ContainsSummaryData and
/// ProjectFlag (the one nested kind where the standard baseline differs from its Project).
#[test]
fn a_baseline_wbs_holds_the_fields_compat_writes() {
    let (mut s, mut store, _b1, _b2) = project();
    apply(&mut s, json!({"command":"add_wbs","id":"W1","name":"Work","parent":"ROOT"}));
    // A baseline is captured from committed work.
    s.save(&mut store).unwrap();
    s.capture_baseline("B3").unwrap();
    let xml = String::from_utf8(s.export_xml_bytes().unwrap().bytes).unwrap();
    let block = top_level_blocks(&xml, "BaselineProject").into_iter().find(|b| b.contains("<Name><![CDATA[B3]]></Name>")).unwrap();
    let wbs: Vec<&str> = block.split("\r\n    <WBS>\r\n").skip(1).collect();
    assert!(!wbs.is_empty(), "the baseline holds no WBS element");
    for w in wbs {
        let w = w.split("\r\n    </WBS>").next().unwrap();
        assert!(w.contains("<ContainsSummaryData>0</ContainsSummaryData>") && w.contains("<ProjectFlag>0</ProjectFlag>"), "{w}");
        assert!(!w.contains("<EarnedValue"), "{w}");
    }
}
