//! ActivityStep Description in XML, and one per template step). A workspace saved before the field opens and saves
//! unchanged; a description set through the step command is SAM's canonical HTML, saves, reopens and undoes; applying
//! a template copies its steps' descriptions and saving an activity's steps as a template copies them back; XER (every
//! version SAM writes) and SAM's XML carry it out and SAM's readers read it back. Written for the end-of-build test
//! run (not run when written).
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{new_document, Command, Session};
use sam_domain::activity_steps::{self, ActivityStep};
use sam_exchange::{steps_exchange, TextEncoding, XerDocument};
use serde_json::json;
use std::collections::BTreeMap;

const HTML: &str = "<p>Check <strong>all</strong> bolts</p>";

fn base() -> Session {
    let mut s = Session::new(new_document("SDESC", "Step descriptions", "2026-11-09 08:00").unwrap()).unwrap();
    for id in ["A100", "B100"] {
        reviewed_seed::run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":8}));
    }
    s
}

fn step(activity: &str, id: &str, name: &str, description: &str) -> ActivityStep {
    ActivityStep { activity_id: activity.into(), id: id.into(), name: name.into(), completed: false, description: description.into() }
}

fn steps(s: &Session) -> Vec<ActivityStep> {
    activity_steps::edit_document(s.document()).unwrap()
}

fn xer_text(s: &Session) -> String {
    String::from_utf8(sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").unwrap().bytes).unwrap()
}

/// TASKPROC read back with SAM's reader, keyed through TASK's task_id to task_code.
fn read_xer(text: &str) -> Vec<steps_exchange::XerStep> {
    let xer = XerDocument::parse(text.as_bytes().to_vec(), TextEncoding::Windows1252).unwrap();
    let task = xer.table("TASK").unwrap();
    let (id, code) = (task.field("task_id").unwrap(), task.field("task_code").unwrap());
    let map: BTreeMap<String, String> = task.rows.iter().map(|r| (r[id].clone(), r[code].clone())).collect();
    steps_exchange::steps_from_tables(xer.table("TASKPROC").unwrap(), &map).unwrap()
}

#[test]
fn a_workspace_saved_before_descriptions_opens_and_saves_unchanged() {
    let dir = test_temp::TempDir::new();
    let path = dir.path().join("old.db");
    let mut store = sam_storage::Workspace::create(&path).unwrap();
    let mut s = base();
    // What an earlier SAM wrote: the step records hold no description field.
    reviewed_seed::run(&mut s, json!({"command":"save_step","step":{"activity_id":"A100","id":"L1","name":"Legacy","completed":false},"replace":false}));
    reviewed_seed::run(&mut s, json!({"command":"edit_activity_details","edit":{"operation":"save","replace":false,"record":{"kind":"sam_weighted_step_v1","activity_id":"A100","id":"W1","name":"Weighted","weight":3,"completed":false}}}));
    let revision = s.save(&mut store).unwrap();
    let saved = serde_json::to_string(s.document()).unwrap();
    // tfR2: the whole document now holds other records with a "description" field of their own (project record, constraint
    // descriptions), so the check looks at the step records only.
    let steps_json = serde_json::to_string(&s.document().activity_details).unwrap();
    assert!(!steps_json.contains("description"), "no description is written while none is set");
    let mut reopened = Session::open(&store, "SDESC").unwrap();
    assert_eq!(serde_json::to_string(reopened.document()).unwrap(), saved, "opens exactly as saved");
    assert!(steps(&reopened).iter().all(|st| st.description.is_empty()));
    // Saving with nothing changed writes no new revision and leaves the bytes as they were.
    assert!(!reopened.dirty());
    assert_eq!(reopened.save(&mut store).unwrap(), revision);
    assert_eq!(serde_json::to_string(Session::open(&store, "SDESC").unwrap().document()).unwrap(), saved);
    // And the XER writes an empty proc_descr for both steps.
    assert!(read_xer(&xer_text(&reopened)).iter().all(|st| st.description.is_empty()));
}

#[test]
fn a_description_is_set_saved_reopened_and_undone_through_the_step_command() {
    let dir = test_temp::TempDir::new();
    let mut store = sam_storage::Workspace::create(&dir.path().join("set.db")).unwrap();
    let mut s = base();
    s.execute(Command::SaveStep { step: step("A100", "S1", "Inspect", ""), replace: false }).unwrap();
    let before = serde_json::to_string(s.document()).unwrap();
    // Anything but SAM's canonical HTML is refused and writes nothing.
    for refused in ["<p onclick=\"x()\">Check</p>", "a < b", "<script>x()</script>"] {
        assert!(s.execute(Command::SaveStep { step: step("A100", "S1", "Inspect", refused), replace: true }).is_err(), "{refused}");
    }
    assert_eq!(serde_json::to_string(s.document()).unwrap(), before);
    let clean = activity_steps::description("<p>Check <b>all</b> bolts<script>x()</script></p>").unwrap();
    assert_eq!(clean, HTML);
    s.execute(Command::SaveStep { step: step("A100", "S1", "Inspect", &clean), replace: true }).unwrap();
    assert_eq!(steps(&s)[0].description, HTML);
    s.save(&mut store).unwrap();
    let reopened = Session::open(&store, "SDESC").unwrap();
    assert_eq!(steps(&reopened)[0].description, HTML);
    assert!(s.undo());
    assert_eq!(steps(&s)[0].description, "");
    assert!(s.redo());
    assert_eq!(steps(&s)[0].description, HTML);
}

#[test]
fn templates_carry_step_descriptions_both_ways() {
    let mut s = base();
    reviewed_seed::run(&mut s, json!({"command":"edit_activity_details","edit":{"operation":"save","replace":false,"record":{
        "kind":"sam_step_template_v1","id":"T1","name":"Bolting","steps":[
            {"id":"T1-1","name":"Torque","weight":2,"description":HTML},
            {"id":"T1-2","name":"Mark","weight":1}
        ]}}}));
    reviewed_seed::run(&mut s, json!({"command":"edit_activity_details","edit":{"operation":"apply_template","template_id":"T1","activity_id":"B100"}}));
    let weighted: Vec<(String, String)> = sam_domain::activity_details::editable(s.document()).unwrap().into_iter().filter_map(|r| match r {
        sam_domain::activity_details::Record::Step { activity_id, name, description, .. } if activity_id == "B100" => Some((name, description)),
        _ => None,
    }).collect();
    assert_eq!(weighted, [("Torque".to_string(), HTML.to_string()), ("Mark".to_string(), String::new())]);
    // Save this activity's steps as a template: the descriptions go with them.
    s.execute(Command::SaveStep { step: step("A100", "P1", "Plain", HTML), replace: false }).unwrap();
    let captured = sam_commands::step_templates::activity_steps(s.document(), "A100").unwrap();
    assert_eq!(captured[0].description, HTML);
    let captured = sam_commands::step_templates::activity_steps(s.document(), "B100").unwrap();
    assert_eq!(captured.iter().map(|t| t.description.as_str()).collect::<Vec<_>>(), [HTML, ""]);
}

#[test]
fn xer_carries_the_description_in_every_version_and_reads_it_back() {
    let mut s = base();
    s.execute(Command::SaveStep { step: step("A100", "S1", "Inspect", HTML), replace: false }).unwrap();
    s.execute(Command::SaveStep { step: step("A100", "S2", "Clean up", ""), replace: false }).unwrap();
    reviewed_seed::run(&mut s, json!({"command":"edit_activity_details","edit":{"operation":"save","replace":false,"record":{"kind":"sam_weighted_step_v1","activity_id":"B100","id":"W1","name":"Weighted","weight":3,"completed":true,"description":"<p>Second</p>"}}}));
    let text = xer_text(&s);
    // The standard memo form: the HTML in <HTML><BODY>, one field, no line break.
    let proc_descr: Vec<&str> = text.lines().filter(|l| l.starts_with("%R")).filter(|l| l.contains("Inspect") || l.contains("Weighted")).collect();
    assert!(proc_descr.iter().any(|l| l.contains(&format!("<HTML><BODY>{HTML}</BODY></HTML>"))), "{proc_descr:?}");
    let read = read_xer(&text);
    assert_eq!(read.iter().map(|r| (r.activity_id.as_str(), r.name.as_str(), r.description.as_str())).collect::<Vec<_>>(), [
        ("A100", "Inspect", HTML), ("A100", "Clean up", ""), ("B100", "Weighted", "<p>Second</p>"),
    ]);
    assert_eq!((read[2].weight.as_str(), read[2].completed), ("3", true));
    // Every XER version the standard behaviour offers keeps TASKPROC.proc_descr (xer_compat_format.tsv lists it in every release; the version
    // conversion changes the header and the role rates only).
    for version in sam_exchange::xer_version::VERSIONS {
        let converted = sam_exchange::xer_version::convert(&text, version, "2026-11-07").unwrap_or_else(|e| panic!("{version}: {e}"));
        assert_eq!(read_xer(&converted)[0].description, HTML, "{version}");
    }
}

#[test]
fn a_compat_file_keeps_its_step_descriptions_through_import_and_export() {
    let mut s = base();
    s.execute(Command::SaveStep { step: step("A100", "S1", "Inspect", HTML), replace: false }).unwrap();
    let text = xer_text(&s);
    // Imported, the project keeps TASKPROC in its retained file; its export gives the same rows back.
    let context = sam_exchange::project_import::ImportContext::from_settings(&s.document().settings);
    let imported = sam_exchange::project_import::preview(text.as_bytes().to_vec(), TextEncoding::Windows1252, context).unwrap().document;
    let out = sam_exchange::source_names::export(&imported).unwrap();
    let again = String::from_utf8(out.bytes).unwrap();
    let rows = |t: &str| t.lines().skip_while(|l| *l != "%T\tTASKPROC").take_while(|l| !l.starts_with("%T\t") || *l == "%T\tTASKPROC").map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(rows(&again), rows(&text));
    assert_eq!(read_xer(&again)[0].description, HTML);
}

#[test]
fn sams_compat_xml_writes_activity_steps_with_their_descriptions() {
    let mut s = base();
    s.execute(Command::SaveStep { step: step("A100", "S1", "Inspect", HTML), replace: false }).unwrap();
    s.execute(Command::SaveStep { step: step("B100", "S1", "Sign off", ""), replace: false }).unwrap();
    let export = s.export_xml_bytes().unwrap();
    assert!(!export.report.not_written.iter().any(|n| n.starts_with("TASKPROC")), "{:?}", export.report.not_written);
    let xml = String::from_utf8(export.bytes.clone()).unwrap();
    // Escaped HTML in the Description element, between the activities and the relationships.
    assert!(xml.contains("<Description>&lt;HTML&gt;&lt;BODY&gt;&lt;p&gt;Check &lt;strong&gt;all&lt;/strong&gt; bolts&lt;/p&gt;&lt;/BODY&gt;&lt;/HTML&gt;</Description>"), "{xml}");
    let (last_activity, first_step) = (xml.rfind("</Activity>").unwrap(), xml.find("<ActivityStep>").unwrap());
    assert!(last_activity < first_step);
    let doc = sam_exchange::xml::CompatXmlDocument::parse(export.bytes).unwrap();
    let read = steps_exchange::steps_from_xml(&doc, Some("SDESC")).unwrap();
    assert_eq!(read.iter().map(|r| (r.activity_id.as_str(), r.name.as_str(), r.description.as_str())).collect::<Vec<_>>(), [
        ("A100", "Inspect", HTML), ("B100", "Sign off", ""),
    ]);
}
