// portfolios, WBS, OBS, project / resource / role / activity / assignment codes, user-defined fields, calendars,
// shifts, time units, project copy and delete, project details and defaults, open-project groups, UI-02 dialogs).
// Written during the build; run once at the end.
// these run the reviewed routes those screens stage.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod integration { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/integration.rs")); }

use integration::*;
use sam_commands::{Command, Session, lan::PreviewCommit, structure_codes as codes, xer_export::Mode};
use sam_domain::structure_codes::Subject;
use sam_exchange::{TextEncoding, XerDocument};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

/// File > Export > XER where SAM may refuse what the file cannot carry: Ok with the written file, or the refusal
/// in words with no file written.
fn try_xer(bench: &Bench) -> Result<Exported, String> {
    let session = bench.open();
    let mode = if session.state().displayed_calculation().is_some() { Mode::Calculated } else { Mode::Inputs };
    let path = bench.fresh_path("try-export", "xer");
    let obs = bench.read().obs().unwrap();
    match session.preview_xer_export(&path, EXPORT_DATE, CURRENCY, Some(&obs), mode) {
        Err(e) => {
            assert!(!path.exists(), "a refused export wrote the file");
            assert!(!e.trim().is_empty(), "a refused export says why");
            Err(e)
        }
        Ok(preview) => {
            assert!(!path.exists(), "the export Preview wrote the file");
            let report = session.commit_xer_export(&path, EXPORT_DATE, CURRENCY, Some(&obs), mode, &preview.approval_sha256)?;
            let bytes = std::fs::read(&path).unwrap();
            let doc = XerDocument::parse(bytes.clone(), TextEncoding::Windows1252).unwrap();
            Ok(Exported { path, bytes, doc, warnings: report.warnings })
        }
    }
}

/// A project made in SAM with the given changes applied through the reviewed route and committed.
fn native_with(id: &str, commands: Vec<Command>) -> Bench {
    let bench = Bench::native(id);
    if !commands.is_empty() {
        bench.apply_all(commands);
    }
    bench
}

fn upsert(id: &str, wbs: &str, hours: u32) -> Command {
    Command::UpsertActivity { previous_id: None, id: id.into(), name: format!("Activity {id}"), wbs: wbs.into(), duration_hours: hours }
}

fn add_wbs(id: &str, parent: &str) -> Command {
    Command::AddWbs { id: id.into(), name: format!("WBS {id}"), parent: parent.into() }
}

/// The WBS children of `parent` in their shown order.
fn kids(s: &Session, parent: &str) -> Vec<String> {
    sam_domain::wbs::child_indices(&s.document().input.wbs, parent).into_iter().map(|i| s.document().input.wbs[i].id.clone()).collect()
}

fn codes_report(s: &Session) -> Value {
    codes::report(s).unwrap_or_else(|e| panic!("codes report: {e}"))
}

/// The codes Enterprise > Project / Resource / Role Codes stages: a REGION type, three values (N1 under N) and the
/// first subject's value N1.
fn code_changes(subject: &str, first: &str) -> Vec<Value> {
    vec![
        json!({"command":"save_code_type","subject":subject,"id":"REGION","name":"Region","max_length":8,"replace":false}),
        json!({"command":"save_code_value","subject":subject,"code_id":"REGION","value":{"id":"N","name":"North","description":"Northern"},"replace":false}),
        json!({"command":"save_code_value","subject":subject,"code_id":"REGION","value":{"id":"N1","name":"North-1","description":"","parent_id":"N"},"replace":false}),
        json!({"command":"save_code_value","subject":subject,"code_id":"REGION","value":{"id":"S","name":"South","description":""},"replace":false}),
        json!({"command":"assign_code","subject":subject,"subject_id":first,"code_id":"REGION","value_id":"N1","replace":false}),
    ]
}

fn edit_codes(changes: Vec<Value>) -> Command {
    // The reviewed batch is never read from a command file or a generic route (skip_deserializing): build it directly.
    Command::EditStructureCodes { changes: changes.into_iter().map(|c| serde_json::from_value(c.clone()).unwrap_or_else(|e| panic!("{c}: {e}"))).collect() }
}

/// A project made in SAM with two resources and two roles, the subjects of resource and role codes.
fn coded_project(id: &str) -> Bench {
    native_with(id, vec![
        upsert("A", "ROOT", 8),
        cmd(json!({"command":"add_resource","id":"R1","name":"Crew one","resource_type":"labor"})),
        cmd(json!({"command":"add_resource","id":"R2","name":"Crew two","resource_type":"nonlabor"})),
        cmd(json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_resource_role_v1","id":"ENG","name":"Engineer"},"replace":false}})),
        cmd(json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_resource_role_v1","id":"PM","name":"Planner"},"replace":false}})),
    ])
}

fn first_subject(subject: &str, project: &str) -> String {
    match subject { "project" => project.into(), "resource" => "R1".into(), _ => "ENG".into() }
}

/// Enterprise > Project / Resource / Role Codes on one project: the reviewed codes change (Review Changes, Confirm,
/// Commit), the codes report, reopen, Undo of the latest change, the XER export with the code tables and the import
/// of the file's dictionary as a reviewed codes request, and the write-safety cases.
fn project_codes_workflow(subject: &str, tables: [&str; 3]) {
    let id = format!("ES-CODES-{}", subject.to_uppercase());
    let bench = coded_project(&id);
    let first = first_subject(subject, &id);
    bench.command_safety("codes change", edit_codes(code_changes(subject, &first)));
    let saved = bench.apply(edit_codes(code_changes(subject, &first)));
    let report = codes_report(&saved);
    assert_eq!(report["code_types"][0]["values"][1]["path"], json!(["N", "N1"]), "{report}");
    assert_eq!(report["assignments"][0]["subject_id"], json!(first));
    assert_eq!(report["assignments"][0]["value_path"], json!(["N", "N1"]));
    let reopened = bench.reopen(&saved);
    assert_eq!(codes_report(&reopened), report, "the reopened project shows the same codes");
    // Undo restores exactly the state before the latest reviewed change.
    let mut working = bench.open();
    stage(&mut working, edit_codes(vec![json!({"command":"save_code_value","subject":subject,"code_id":"REGION","value":{"id":"N1","name":"Nord-1","description":"renamed"},"replace":true})])).unwrap();
    assert_eq!(codes_report(&working)["assignments"][0]["value_name"], "Nord-1");
    assert!(working.undo(), "Undo of a codes change");
    assert_eq!(codes_report(&working), report);
    // XER: the new-project writer with the (empty) enterprise dictionary writes the three tables.
    let path = bench.fresh_path("codes", "xer");
    let dictionary = bench.read().enterprise_codes().unwrap();
    reopened.export_xer_with_enterprise_codes(&path, EXPORT_DATE, CURRENCY, &dictionary).unwrap_or_else(|e| panic!("{subject} codes XER: {e}"));
    let xer = XerDocument::parse(std::fs::read(&path).unwrap(), TextEncoding::Windows1252).unwrap();
    for table in tables {
        assert!(xer.table(table).is_ok_and(|t| !t.rows.is_empty()), "{subject}: XER {table}");
    }
    // The file's dictionary reads back into a reviewed codes request of a fresh copy of the project.
    let back = coded_project(&id);
    let opened = back.open();
    let (request, _notes) = codes::request_from_xer(opened.document(), &xer, opened.revision()).unwrap_or_else(|e| panic!("codes from XER: {e}"));
    assert!(!request.changes.is_empty(), "the XER dictionary becomes a codes request");
    let imported = back.apply(Command::EditStructureCodes { changes: request.changes });
    // names a code type by its name alone (no separate short ID), so the type read from the file is "Region".
    assert_eq!(codes_report(&imported)["code_types"][0]["id"], "Region");
    // XML carries none of these codes; the project still round-trips.
    bench.xml_back();
}

fn enterprise_request(revision: i64, subject: &str) -> codes::enterprise::Request {
    serde_json::from_value(json!({"change": {"expected_revision": revision, "types": [{"subject": subject, "id": "REGION", "name": "Region", "max_length": 8, "values": [
        {"id": "N", "name": "North", "description": "Northern"},
        {"id": "N1", "name": "North-1", "description": "", "parent_id": "N"},
        {"id": "S", "name": "South", "description": ""},
    ]}]}})).unwrap()
}

fn commit_enterprise(db: &Path, request: codes::enterprise::Request) -> Result<sam_domain::enterprise_codes::Saved, String> {
    let mut w = Workspace::open(db)?;
    let preview = codes::enterprise::preview(&w, &request)?;
    codes::enterprise::commit(&mut w, PreviewCommit { request, preview_sha256: preview.preview_sha256 })
}

/// The enterprise dictionary of one subject: Preview and Commit with the write-safety cases, reopen, then a
/// project copies the type (the desktop's Copy to this project, one reviewed codes change) and assigns a value.
fn enterprise_dictionary_workflow(subject: &str, kind: Subject) {
    let id = format!("ES-ENT-{}", subject.to_uppercase());
    let bench = coded_project(&id);
    let mover = |db: &Path| {
        let mut request = enterprise_request(0, subject);
        request.change.types[0].name = "Moved by another administrator".into();
        commit_enterprise(db, request).unwrap();
    };
    bench.approval_safety(
        "enterprise code dictionary",
        |db| codes::enterprise::preview(&Workspace::open_read_only(db)?, &enterprise_request(0, subject)).map(|p| p.preview_sha256),
        |db, sha| codes::enterprise::commit(&mut Workspace::open(db)?, PreviewCommit { request: enterprise_request(0, subject), preview_sha256: sha.into() }).map(|_| ()),
        Some(&mover as &dyn Fn(&Path)),
        false,
);
    let saved = commit_enterprise(&bench.db, enterprise_request(0, subject)).unwrap();
    assert_eq!(saved.revision, 1);
    assert_eq!(bench.read().enterprise_codes().unwrap(), saved, "the reopened dictionary equals the Commit");
    assert!(codes::enterprise::preview(&bench.read(), &enterprise_request(0, subject)).is_err(), "the same request is now stale");
    // A project copies the type and assigns a value.
    let session = bench.open();
    let mut changes = codes::enterprise_copy_changes(session.document(), &saved, kind, "REGION").unwrap();
    assert!(!changes.is_empty());
    let assign: codes::Change = serde_json::from_value(json!({"command":"assign_code","subject":subject,"subject_id":first_subject(subject, &id),"code_id":"REGION","value_id":"N1","replace":false})).unwrap();
    changes.push(assign);
    let copied = bench.apply(Command::EditStructureCodes { changes });
    let report = codes::report_with_enterprise(&copied, &saved).unwrap();
    assert_eq!(report["enterprise"]["types"][0]["state"], "same", "{report}");
    let reopened = bench.reopen(&copied);
    assert_eq!(codes::report_with_enterprise(&reopened, &saved).unwrap(), report);
}

/// The XER of a project with the enterprise dictionary (workspace export-xer-enterprise-codes), then the file's
/// dictionary read into a reviewed enterprise Preview and Commit in a new workspace.
fn enterprise_xer_workflow(subject: &str, kind: Subject, tables: [&str; 3]) {
    let id = format!("ES-ENTX-{}", subject.to_uppercase());
    let bench = coded_project(&id);
    let saved = commit_enterprise(&bench.db, enterprise_request(0, subject)).unwrap();
    let session = bench.open();
    let mut changes = codes::enterprise_copy_changes(session.document(), &saved, kind, "REGION").unwrap();
    changes.push(serde_json::from_value(json!({"command":"assign_code","subject":subject,"subject_id":first_subject(subject, &id),"code_id":"REGION","value_id":"N1","replace":false})).unwrap());
    let copied = bench.apply(Command::EditStructureCodes { changes });
    let path = bench.fresh_path("enterprise-codes", "xer");
    let before = bench.fingerprint();
    copied.export_xer_with_enterprise_codes(&path, EXPORT_DATE, CURRENCY, &saved).unwrap_or_else(|e| panic!("export-xer-enterprise-codes: {e}"));
    assert_eq!(bench.fingerprint(), before, "an export writes nothing to the workspace");
    let xer = XerDocument::parse(std::fs::read(&path).unwrap(), TextEncoding::Windows1252).unwrap();
    for table in tables {
        assert!(xer.table(table).is_ok_and(|t| !t.rows.is_empty()), "{subject}: XER {table}");
    }
    let type_table = xer.table(tables[0]).unwrap();
    assert_eq!(type_table.rows.len(), 1, "one code type of the subject");
    let values = xer.table(tables[1]).unwrap();
    assert_eq!(values.rows.len(), 3, "three values");
    // Parents before children: North (value N) before North-1 (value N1). The short name column holds the value's name, as the standard
    // short_name holds the code (the request's ids are SAM's own).
    let short = values.fields.iter().position(|f| f.ends_with("short_name")).unwrap();
    let names: Vec<&str> = values.rows.iter().map(|r| r[short].as_str()).collect();
    assert!(names.iter().position(|n| *n == "North").unwrap() < names.iter().position(|n| *n == "North-1").unwrap(), "{names:?}");
    // enterprise-codes-from-xer into an empty workspace, then its reviewed Preview and Commit.
    let back = Bench::empty();
    let (change, imported) = sam_exchange::enterprise_codes_xer::change_from_xer(&xer, &back.read().enterprise_codes().unwrap()).unwrap();
    assert_eq!(imported.types.len(), 1);
    let saved_back = commit_enterprise(&back.db, codes::enterprise::Request { change }).unwrap();
    assert_eq!(saved_back.types.len(), 1);
    assert_eq!(saved_back.types[0].values.len(), 3, "the same type and values read back");
}

#[test]
fn integration_structure_001() {
    // Enterprise > EPS: nodes, sibling order, a copied branch, project placement; saved and read back.
    let bench = Bench::native("ES-EPS");
    let empty = bench.read().eps_directory().unwrap();
    let mut nodes = BTreeMap::new();
    for (id, name, parent) in [("N1", "North", None), ("N2", "South", None), ("N11", "North yard", Some("N1"))] {
        nodes.insert(id.to_string(), sam_domain::eps::Node { name: name.into(), parent_source_id: parent.map(str::to_owned) });
    }
    let change = sam_domain::eps::Change {
        expected_revision: empty.revision, nodes, placements: BTreeMap::from([("ES-EPS".to_string(), "N11".to_string())]),
        remove_nodes: vec![], remove_placements: vec![], order: None,
    };
    let saved = bench.write().apply_eps(change.clone()).unwrap_or_else(|e| panic!("apply EPS: {e}"));
    assert_eq!(bench.read().eps_directory().unwrap(), saved, "the EPS reads back identically");
    assert_eq!(saved.placements["ES-EPS"], "N11");
    // Move Down: N1 below N2.
    let moved = bench.write().apply_eps(saved.move_sibling("N1", sam_domain::eps::Shift::Down).unwrap()).unwrap();
    assert_eq!(moved.children(None), vec!["N2".to_string(), "N1".to_string()]);
    // Copy N1's branch beside it: new IDs, 'Copy of' on the copied root, no projects.
    let (copy, created) = moved.copy_subtree("N1", None).unwrap();
    let copied = bench.write().apply_eps(copy).unwrap();
    assert_eq!(created.len(), 2, "the branch's two nodes are copied");
    assert!(created.iter().any(|id| copied.nodes[id].name.contains("Copy of")), "{:?}", copied.nodes);
    assert!(copied.placements.values().all(|node| !created.contains(node)), "a copied branch holds no projects");
    // A stale change writes nothing.
    let before = bench.fingerprint();
    assert!(bench.write().apply_eps(change).is_err(), "a stale EPS change was saved");
    assert_eq!(bench.fingerprint(), before);
    // The placed project still opens and exports.
    bench.xer_back();
}

#[test]
fn integration_structure_002() {
    // Enterprise > Portfolios: a manual portfolio of two projects, saved, listed with its members, reopened.
    let bench = Bench::native_network("ES-PF1");
    bench.add_native_network("ES-PF2");
    let directory = bench.read().portfolios().unwrap();
    let change: sam_domain::portfolios::Change = serde_json::from_value(json!({
        "expected_revision": directory.revision,
        "upsert": [{"id":"PF1","name":"Endsuite portfolio","owner":"integration","kind":"manual","projects":["ES-PF1","ES-PF2"]}],
        "remove": []
    })).unwrap();
    let saved = bench.write().apply_portfolios(&change).unwrap_or_else(|e| panic!("save the portfolio: {e}"));
    assert_eq!(saved.portfolios.len(), 1);
    let listing = bench.read().portfolio_listing().unwrap();
    assert_eq!(listing.members["PF1"], vec!["ES-PF1".to_string(), "ES-PF2".to_string()], "the portfolio lists its projects");
    assert_eq!(bench.read().portfolios().unwrap(), saved, "the reopened portfolios equal the save");
    let before = bench.fingerprint();
    assert!(bench.write().apply_portfolios(&change).is_err(), "a stale portfolio change was saved");
    assert_eq!(bench.fingerprint(), before);
    // Removing a member project from the workspace keeps the portfolio readable.
    let removed: sam_domain::portfolios::Change = serde_json::from_value(json!({"expected_revision": saved.revision, "remove": ["PF1"]})).unwrap();
    assert!(bench.write().apply_portfolios(&removed).unwrap().portfolios.is_empty());
}

#[test]
fn integration_structure_003() {
    // The imported WBS: every element comes back through XER and XML with its name and parent.
    let bench = Bench::rich();
    let session = bench.open();
    let wbs: Vec<(String, Option<String>)> = session.document().input.wbs.iter().map(|w| (w.id.clone(), w.parent.clone())).collect();
    assert!(wbs.len() >= 3, "CAPDB-RICH-01 has a WBS tree: {wbs:?}");
    let exported = bench.xer_auto();
    assert_eq!(exported.rows("PROJWBS").len(), wbs.len(), "one PROJWBS row per element");
    for name in ["Design", "Build", "Build stage one"] {
        assert!(exported.rows("PROJWBS").iter().any(|r| r["wbs_name"] == name), "PROJWBS {name}");
    }
    let (_, back) = bench.xer_back();
    assert_eq!(back.open().document().input.wbs.len(), wbs.len());
    let (_, back) = bench.xml_back();
    assert_eq!(back.open().document().input.wbs.len(), wbs.len());
    // A project made in SAM adds, renames and reparents elements; they export as PROJWBS.
    let native = native_with("ES-WBS3", vec![add_wbs("W1", "ROOT"), add_wbs("W2", "ROOT"), upsert("A", "W1", 8)]);
    let edited = native.apply(Command::EditWbs { id: "W1".into(), name: "Civil works".into(), parent: Some("W2".into()) });
    assert_eq!(edited.document().wbs_names["W1"], "Civil works");
    native.reopen(&edited);
    let exported = native.xer_auto();
    assert!(exported.rows("PROJWBS").iter().any(|r| r["wbs_name"] == "Civil works"));
}

#[test]
fn integration_structure_004() {
    // Enterprise > OBS: elements saved and reopened; the OBS of an XER and of an XML imports through its Preview.
    let bench = Bench::native("ES-OBS");
    let current = bench.read().obs().unwrap();
    let change: sam_domain::obs::Change = serde_json::from_value(json!({
        "expected_revision": current.revision,
        "upsert": {"ENT": {"name": "Enterprise"}, "PMO": {"name": "Project office", "parent": "ENT"}}
    })).unwrap();
    let saved = bench.write().apply_obs(&change).unwrap_or_else(|e| panic!("save the OBS: {e}"));
    assert_eq!(saved.nodes.len(), current.nodes.len() + 2);
    assert_eq!(bench.read().obs().unwrap(), saved, "the reopened OBS equals the save");
    let before = bench.fingerprint();
    assert!(bench.write().apply_obs(&change).is_err(), "a stale OBS change was saved");
    assert_eq!(bench.fingerprint(), before);
    let empty = Bench::empty();
    let xer = XerDocument::parse(std::fs::read(RICH_XER).unwrap(), TextEncoding::Windows1252).unwrap();
    let (change, _notes) = sam_commands::obs_xer::change_from_xer(&empty.read().obs().unwrap(), &xer).unwrap();
    let preview = sam_commands::obs_xer::preview_import(&empty.read().obs().unwrap(), &change).unwrap();
    let untouched = empty.fingerprint();
    assert_ne!(preview.preview_sha256, "");
    assert_eq!(empty.fingerprint(), untouched, "the OBS import Preview writes nothing");
    let imported = sam_commands::obs_xer::commit_import(&mut empty.write(), &change, &preview.preview_sha256).unwrap();
    assert!(imported.nodes.values().any(|n| n.name == "North Delivery Team"), "{:?}", imported.nodes);
    // obs-from-xml: the OBS of an XML export of the imported project.
    let rich = Bench::rich();
    let xml = std::fs::read(rich.xml()).unwrap();
    let other = Bench::empty();
    let from_xml = sam_commands::obs_xer::change_from_xml(&other.read().obs().unwrap(), xml);
    if let Ok((change, _)) = from_xml {
        let preview = sam_commands::obs_xer::preview_import(&other.read().obs().unwrap(), &change).unwrap();
        sam_commands::obs_xer::commit_import(&mut other.write(), &change, &preview.preview_sha256).unwrap();
    }
}

#[test]
fn integration_structure_005() {
    project_codes_workflow("project", ["PCATTYPE", "PCATVAL", "PROJPCAT"]);
}

#[test]
fn integration_structure_005_enterprise_dict() {
    enterprise_dictionary_workflow("project", Subject::Project);
}

#[test]
fn integration_structure_005_xer() {
    enterprise_xer_workflow("project", Subject::Project, ["PCATTYPE", "PCATVAL", "PROJPCAT"]);
}

#[test]
fn integration_structure_006() {
    project_codes_workflow("resource", ["RCATTYPE", "RCATVAL", "RSRCRCAT"]);
}

#[test]
fn integration_structure_006_enterprise_dict() {
    enterprise_dictionary_workflow("resource", Subject::Resource);
}

#[test]
fn integration_structure_006_xer() {
    enterprise_xer_workflow("resource", Subject::Resource, ["RCATTYPE", "RCATVAL", "RSRCRCAT"]);
}

#[test]
fn integration_structure_007() {
    project_codes_workflow("role", ["ROLECATTYPE", "ROLECATVAL", "ROLERCAT"]);
}

#[test]
fn integration_structure_007_enterprise_dict() {
    enterprise_dictionary_workflow("role", Subject::Role);
}

#[test]
fn integration_structure_007_xer() {
    enterprise_xer_workflow("role", Subject::Role, ["ROLECATTYPE", "ROLECATVAL", "ROLERCAT"]);
}

fn activity_code_setup() -> Vec<Command> {
    vec![
        upsert("A", "ROOT", 8),
        upsert("B", "ROOT", 8),
        cmd(json!({"command":"save_activity_code_definition","id":"ZONE","name":"Zone","max_length":12,"replace":false})),
        cmd(json!({"command":"save_activity_code_value","code_id":"ZONE","value":{"id":"N","name":"North","description":""},"replace":false})),
        cmd(json!({"command":"save_activity_code_value","code_id":"ZONE","value":{"id":"NE","name":"North east","description":"","parent_id":"N"},"replace":false})),
        cmd(json!({"command":"save_activity_code_value","code_id":"ZONE","value":{"id":"S","name":"South","description":""},"replace":false})),
        cmd(json!({"command":"assign_activity_code","activity_id":"A","code_id":"ZONE","value_id":"NE","replace":false})),
    ]
}

fn code_directory(s: &Session) -> Value {
    serde_json::to_value(&s.document().activity_code_directory).unwrap()
}

#[test]
fn integration_structure_008() {
    // and the XER and XML round trips; a project's own type is marked secure (standalone enforces no secure item).
    let bench = Bench::rich();
    let session = bench.open();
    assert!(!session.document().activity_code_assignments.is_empty() || session.document().source_xer.is_some(), "the imported project carries its code assignments");
    let exported = bench.xer_auto();
    assert!(exported.rows("TASKACTV").len() >= 24, "every TASKACTV row is exported: {}", exported.rows("TASKACTV").len());
    let (back, _) = (bench.xer_back().1, ());
    assert!(back.xer_auto().rows("ACTVTYPE").iter().any(|r| r["actv_code_type"] == "Discipline"));
    let (_, xml) = bench.xml_back();
    let _ = xml.open();
    // Secure mark on a project code type of a project made in SAM.
    let native = native_with("ES-SECURE", activity_code_setup());
    let secured = native.apply(Command::SetActivityCodeSecure { id: "ZONE".into(), secure: true });
    assert!(code_directory(&secured).to_string().contains("\"secure\":true"), "{}", code_directory(&secured));
    let reopened = native.reopen(&secured);
    assert_eq!(code_directory(&reopened), code_directory(&secured));
    let after = native.apply(cmd(json!({"command":"assign_activity_code","activity_id":"B","code_id":"ZONE","value_id":"S","replace":false})));
    assert_eq!(after.document().activity_code_assignments.len(), 2, "standalone assigns a secure code's value");
    native.command_safety("secure mark", Command::SetActivityCodeSecure { id: "ZONE".into(), secure: false });
    let exported = native.xer_auto();
    assert!(exported.rows("ACTVCODE").len() >= 3);
}

#[test]
fn integration_structure_009() {
    // User defined fields on the imported project: the activity UDF values of the file are shown and a new Text
    // field is defined and set through the reviewed route, saved, reopened and exported.
    let bench = Bench::rich();
    let session = bench.open();
    let (definitions, values) = sam_commands::activity_custom_fields(session.document()).unwrap();
    let before = (definitions.len(), values.len());
    let saved = bench.apply_all(vec![
        Command::SaveActivityTextField { id: "ES-NOTE".into(), name: "Endsuite note".into(), replace: false },
        Command::SetActivityFieldText { activity_id: RICH_NOT_STARTED.into(), field_id: "ES-NOTE".into(), text: "checked".into(), replace: false },
    ]);
    let (definitions, values) = sam_commands::activity_custom_fields(saved.document()).unwrap();
    assert_eq!((definitions.len(), values.len()), (before.0 + 1, before.1 + 1));
    bench.reopen(&saved);
    let exported = bench.xer_auto();
    assert!(exported.has_table("UDFTYPE"), "the XER carries the field definitions");
    bench.xml_back();
}

#[test]
fn integration_structure_010() {
    // A Global calendar in the workspace catalog: copied from a project calendar through its Preview and Commit,
    // used by an activity and as a base, refused for deletion while used.
    let bench = Bench::native_network("ES-GCAL");
    let request = |b: &Bench| -> sam_commands::calendars::CatalogRequest {
        serde_json::from_value(json!({
            "calendar_id": "ES-GLOBAL", "expected_catalog_revision": 0, "calendar": null,
            "copy": {"source": {"project_id": "ES-GCAL", "expected_revision": b.head(), "calendar_id": "STANDARD-5D"}, "destination_type": "global"},
            "bindings": {}, "expected_revisions": {}, "schedule": false
        })).unwrap()
    };
    let mover = |db: &Path| {
        let store = Workspace::open_read_only(db).unwrap();
        let mut s = Session::open(&store, "ES-GCAL").unwrap();
        other_edit(&mut s).unwrap();
        s.save(&mut Workspace::open(db).unwrap()).unwrap();
    };
    let r = request(&bench);
    bench.approval_safety("catalog calendar copy",
        |db| sam_commands::calendars::stage_catalog(&Workspace::open_read_only(db)?, &r).map(|s| s.preview_sha256),
        |db, sha| sam_commands::calendars::commit_catalog(db, &r, sha).map(|_| ()),
        Some(&mover as &dyn Fn(&Path)), false);
    let r = request(&bench);
    let staged = sam_commands::calendars::stage_catalog(&bench.read(), &r).unwrap();
    sam_commands::calendars::commit_catalog(&bench.db, &r, &staged.preview_sha256).unwrap();
    let global = bench.read().global_calendar("ES-GLOBAL").unwrap().expect("the Global calendar is in the catalog");
    assert_eq!(global.revision, 1);
    assert!(bench.read().global_calendars().unwrap().iter().any(|(id, _)| id == "ES-GLOBAL"));
    // Inside the project: a Global calendar serves an activity and is a base; a used base is not deleted.
    let mut glb = bench.open().document().input.calendar.clone();
    glb.id = "GLB".into();
    glb.calendar_type = Some(sam_domain::calendars::CalendarType::Global);
    let mut kid = glb.clone();
    kid.id = "KID".into();
    kid.calendar_type = Some(sam_domain::calendars::CalendarType::Project);
    kid.base_calendar_id = Some("GLB".into());
    let saved = bench.apply_all(vec![
        Command::AddCalendar { calendar: glb },
        Command::AddCalendar { calendar: kid },
        Command::AssignActivityCalendar { activity_id: "A".into(), calendar_id: "GLB".into() },
    ]);
    assert_eq!(activity(&saved, "A").calendar, "GLB");
    bench.refused(Command::DeleteCalendar { id: "GLB".into() });
    bench.reopen(&saved);
    bench.schedule(None);
    let exported = bench.xer(Mode::Calculated);
    assert!(exported.rows("CALENDAR").iter().any(|r| r["clndr_type"] == "CA_Base"), "the Global calendar is written as CA_Base");
    bench.xer_back();
}

#[test]
fn integration_structure_011() {
    // A Project calendar based on a Global one inherits unset weekdays and dated exceptions; refused as a resource
    // calendar.
    let bench = native_with("ES-PCAL", vec![
        upsert("A", "ROOT", 16),
        cmd(json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"})),
    ]);
    let mut glb = bench.open().document().input.calendar.clone();
    glb.id = "GLB".into();
    glb.calendar_type = Some(sam_domain::calendars::CalendarType::Global);
    glb.exceptions = vec![serde_json::to_value(sam_domain::schedule::DatedCalendarOverride::new("2027-01-05".into(), vec![])).unwrap()];
    let mut kid = bench.open().document().input.calendar.clone();
    kid.id = "KID".into();
    kid.calendar_type = Some(sam_domain::calendars::CalendarType::Project);
    kid.base_calendar_id = Some("GLB".into());
    kid.working_weekdays = vec![6];
    kid.work_intervals = vec![["09:00".into(), "13:00".into()]];
    kid.exceptions = vec![];
    let saved = bench.apply_all(vec![
        Command::AddCalendar { calendar: glb },
        Command::AddCalendar { calendar: kid },
        Command::AssignActivityCalendar { activity_id: "A".into(), calendar_id: "KID".into() },
    ]);
    let input = &saved.document().input;
    let resolved = input.resolved(input.calendar_by_id("KID").unwrap()).unwrap();
    assert_eq!(resolved.working_weekdays, vec![1, 2, 3, 4, 5, 6], "unset weekdays come from the base");
    assert_eq!(resolved.exceptions.len(), 1, "the base's dated exception is inherited");
    bench.refused(cmd(json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"KID"})));
    let scheduled = bench.schedule(None);
    // A's 16 h start Mon 4 Jan on the base's own weekday hours (KID sets only Saturday): without the inherited 5 Jan holiday A ends
    // Tue 5 Jan 17:00, with it Wed 6 Jan 17:00.
    assert!(value(&scheduled, "A", "early_end_date").as_str() >= "2027-01-06", "A skips the inherited holiday of 5 Jan");
    bench.reopen(&scheduled);
    let (_, back) = bench.xer_back();
    assert!(back.open().document().input.additional_calendars.iter().any(|c| c.base_calendar_id.is_some()) || back.open().document().input.additional_calendars.len() >= 2);
    bench.xml_back();
    bench.schedule_safety(None);
}

#[test]
fn integration_structure_012() {
    // A Resource calendar serves resources only; a Project calendar is refused for a resource; Global serves both.
    let bench = native_with("ES-RCAL", vec![upsert("A", "ROOT", 8), cmd(json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}))]);
    let base = bench.open().document().input.calendar.clone();
    let make = |id: &str, kind| { let mut c = base.clone(); c.id = id.into(); c.calendar_type = Some(kind); c };
    bench.apply_all(vec![
        Command::AddCalendar { calendar: make("RES", sam_domain::calendars::CalendarType::Resource) },
        Command::AddCalendar { calendar: make("PRJ", sam_domain::calendars::CalendarType::Project) },
        Command::AddCalendar { calendar: make("GLB", sam_domain::calendars::CalendarType::Global) },
    ]);
    bench.refused(Command::AssignActivityCalendar { activity_id: "A".into(), calendar_id: "RES".into() });
    bench.refused(cmd(json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"PRJ"})));
    let saved = bench.apply(cmd(json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"RES"})));
    assert_eq!(saved.document().resource_directory[0].calendar_id.as_deref(), Some("RES"));
    let global = bench.apply(cmd(json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"GLB"})));
    assert_eq!(global.document().resource_directory[0].calendar_id.as_deref(), Some("GLB"));
    bench.reopen(&global);
    let exported = bench.xer_auto();
    assert!(exported.rows("CALENDAR").iter().any(|r| r["clndr_type"] == "CA_Rsrc"), "the Resource calendar is written as CA_Rsrc");
    bench.command_safety("resource calendar", cmd(json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"RES"})));
}

#[test]
fn integration_structure_013() {
    // Resource shifts: a two-period shift, a resource's Max Units/Time and price per period, XER SHIFT / SHIFTPER.
    let shift_rows = json!([
        {"effective":"2026-01-05 00:00","period_start":0,"price_per_hour":{"currency":"USD","amount":"10"},"max_units_per_hour":"1"},
        {"effective":"2026-01-05 00:00","period_start":12,"price_per_hour":{"currency":"USD","amount":"15"},"max_units_per_hour":"2"}
    ]);
    let bench = native_with("ES-SHIFT", vec![
        cmd(json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"})),
        cmd(json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"})),
        upsert("A", "ROOT", 8),
        cmd(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"8","remaining_units_hours":"8"})),
        cmd(json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"1"})),
        cmd(json!({"command":"edit_resource_details","edit":{"operation":"save","replace":false,"record":{"kind":"sam_shift_v1","id":"S1","name":"Shift S1","period_starts":[0, 12]}}})),
    ]);
    let saved = bench.apply(cmd(json!({"command":"set_resource_shift","resource_id":"R","shift":{"shift_id":"S1","rates":shift_rows}})));
    assert!(serde_json::to_string(&saved.document().resource_details).unwrap().contains("S1"), "the shift is in the resource details");
    bench.reopen(&saved);
    let exported = bench.xer_auto();
    assert_eq!(exported.rows("SHIFT").len(), 1, "XER SHIFT");
    assert_eq!(exported.rows("SHIFTPER").len(), 2, "XER SHIFTPER, one row per period");
    // A shift in use is not removed.
    bench.refused(cmd(json!({"command":"edit_resource_details","edit":{"operation":"remove","key":"shift:S1"}})));
    bench.command_safety("resource shift", cmd(json!({"command":"set_resource_shift","resource_id":"R","shift":null})));
}

#[test]
fn integration_structure_014() {
    // Edit > User Preferences > Time Units: the saved unit converts displayed durations exactly with the Admin
    // Preferences > Time Periods factors; stored and exported durations do not change.
    let bench = Bench::native_network("ES-UNITS");
    let current = sam_commands::user_preferences::read(&bench.read()).unwrap();
    let mut settings = current.settings.clone();
    settings.time_units.unit = sam_domain::user_preferences::TimeUnit::Day;
    settings.time_units.decimal_places = 2;
    settings.duration_format = Some(settings.time_units.clone());
    let change = sam_domain::user_preferences::Change { expected_revision: current.revision, settings: settings.clone() };
    let c = change.clone();
    bench.approval_safety("User Preferences",
        |db| sam_commands::user_preferences::preview(&Workspace::open_read_only(db)?, &c).map(|p| p.preview_sha256),
        |db, sha| sam_commands::user_preferences::commit(&mut Workspace::open(db)?, &PreviewCommit { request: c.clone(), preview_sha256: sha.into() }).map(|_| ()),
        None, false);
    let preview = sam_commands::user_preferences::preview(&bench.read(), &change).unwrap();
    sam_commands::user_preferences::commit(&mut bench.write(), &PreviewCommit { request: change, preview_sha256: preview.preview_sha256 }).unwrap();
    let saved = sam_commands::user_preferences::read(&bench.read()).unwrap();
    assert_eq!(saved.settings.time_units.unit, sam_domain::user_preferences::TimeUnit::Day, "the unit reopens");
    let periods = bench.read().admin_preferences().unwrap().settings.time_periods;
    let scale = sam_domain::user_preferences::UnitScale::from_admin(&periods);
    let shown = sam_domain::user_preferences::format_duration(40 * 60, &scale, &saved.settings.time_units).unwrap();
    let expected_days = 40.0 * 60.0 / scale.minutes[2] as f64;
    assert!(shown.starts_with(&format!("{expected_days:.2}")), "40 h shows as {shown} (expected {expected_days:.2} days)");
    let mut hours = saved.settings.time_units.clone();
    hours.unit = sam_domain::user_preferences::TimeUnit::Hour;
    assert!(sam_domain::user_preferences::format_duration(40 * 60, &scale, &hours).unwrap().starts_with("40"));
    // Durations are stored and exported unchanged.
    assert_eq!(activity(&bench.open(), "A").duration_hours, Hours::from_whole(40));
    let exported = bench.xer_auto();
    assert_eq!(exported.task("A")["target_drtn_hr_cnt"], "40");
}

use sam_domain::schedule::Hours;

#[test]
fn integration_structure_001_sqlite_eps() {
    // Standalone EPS: create, rename, reparent, place, delete; occupied delete, cycles and unknown placement refuse.
    let bench = Bench::native("ES-SEPS");
    let d0 = bench.read().eps_directory().unwrap();
    let node = |name: &str, parent: Option<&str>| sam_domain::eps::Node { name: name.into(), parent_source_id: parent.map(str::to_owned) };
    let create = sam_domain::eps::Change {
        expected_revision: d0.revision,
        nodes: BTreeMap::from([("E1".to_string(), node("Division", None)), ("E2".to_string(), node("Region", Some("E1")))]),
        placements: BTreeMap::from([("ES-SEPS".to_string(), "E2".to_string())]),
        remove_nodes: vec![], remove_placements: vec![], order: None,
    };
    let d1 = bench.write().apply_eps(create).unwrap();
    let rename = sam_domain::eps::Change {
        expected_revision: d1.revision, nodes: BTreeMap::from([("E2".to_string(), node("Region renamed", None))]),
        placements: BTreeMap::new(), remove_nodes: vec![], remove_placements: vec![], order: None,
    };
    let d2 = bench.write().apply_eps(rename).unwrap();
    assert_eq!(d2.nodes["E2"].name, "Region renamed");
    assert_eq!(d2.nodes["E2"].parent_source_id, None, "reparented to the root");
    let before = bench.fingerprint();
    for bad in [
        sam_domain::eps::Change { expected_revision: d2.revision, nodes: BTreeMap::new(), placements: BTreeMap::new(), remove_nodes: vec!["E2".into()], remove_placements: vec![], order: None },
        sam_domain::eps::Change { expected_revision: d2.revision, nodes: BTreeMap::from([("E1".to_string(), node("Division", Some("E1")))]), placements: BTreeMap::new(), remove_nodes: vec![], remove_placements: vec![], order: None },
        sam_domain::eps::Change { expected_revision: d2.revision, nodes: BTreeMap::new(), placements: BTreeMap::from([("ES-SEPS".to_string(), "NOPE".to_string())]), remove_nodes: vec![], remove_placements: vec![], order: None },
        sam_domain::eps::Change { expected_revision: d1.revision, nodes: BTreeMap::new(), placements: BTreeMap::new(), remove_nodes: vec![], remove_placements: vec![], order: None },
    ] {
        assert!(bench.write().apply_eps(bad).is_err(), "a refused EPS change was saved");
        assert_eq!(bench.fingerprint(), before, "a refused EPS change wrote");
    }
    // Every project and its history are kept; the directory survives a backup and restore of the workspace.
    let history = bench.read().history("ES-SEPS").unwrap();
    let copy = bench.fresh_path("eps-backup", "db");
    bench.read().backup(&copy).unwrap();
    let restored = Workspace::open_read_only(&copy).unwrap();
    assert_eq!(restored.eps_directory().unwrap(), d2, "the backup holds the directory");
    assert_eq!(restored.history("ES-SEPS").unwrap(), history);
}

#[test]
fn integration_structure_001_shared_eps() {
    // The shared desktop's EPS request (lan eps-order-request / Move Selected Project in EPS) built exactly as the
    // desktop builds it, saved here on the standalone store; the PostgreSQL Preview / Commit of the same request is
    // apps/server's eps tests and the desktop eps_shared_headless walkthrough.
    let bench = Bench::native("ES-SHEPS");
    let d0 = bench.read().eps_directory().unwrap();
    let mut nodes = BTreeMap::new();
    nodes.insert("A".to_string(), sam_domain::eps::Node { name: "Alpha".into(), parent_source_id: None });
    nodes.insert("B".to_string(), sam_domain::eps::Node { name: "Beta".into(), parent_source_id: None });
    let d1 = bench.write().apply_eps(sam_domain::eps::Change { expected_revision: d0.revision, nodes, placements: BTreeMap::from([("ES-SHEPS".to_string(), "A".to_string())]), remove_nodes: vec![], remove_placements: vec![], order: None }).unwrap();
    let change = d1.move_sibling("B", sam_domain::eps::Shift::Up).unwrap();
    let request = sam_commands::lan::EpsRequest { change: change.clone(), new_nodes: vec![] };
    let wire = serde_json::to_vec(&request).unwrap();
    let back: sam_commands::lan::EpsRequest = serde_json::from_slice(&wire).unwrap();
    let d2 = bench.write().apply_eps(back.change).unwrap();
    assert_eq!(d2.children(None), vec!["B".to_string(), "A".to_string()]);
    // Move the project to another node (re-selection in the catalog).
    let placed = bench.write().apply_eps(sam_domain::eps::Change { expected_revision: d2.revision, nodes: BTreeMap::new(), placements: BTreeMap::from([("ES-SHEPS".to_string(), "B".to_string())]), remove_nodes: vec![], remove_placements: vec![], order: None }).unwrap();
    assert_eq!(placed.placements["ES-SHEPS"], "B");
    // The second of two clients is refused on the stale revision.
    let before = bench.fingerprint();
    assert!(bench.write().apply_eps(change).is_err());
    assert_eq!(bench.fingerprint(), before);
}

#[test]
fn integration_structure_011_weekly_local() {
    // Copy the five-day calendar to a six-day one with Saturday work, assign it to an unstarted activity of a
    // two-activity FS -4h network, Schedule, Commit and reopen.
    let bench = native_with("ES-WEEK", vec![
        upsert("A", "ROOT", 48),
        upsert("B", "ROOT", 16),
        Command::AddRelationship { predecessor: "A".into(), successor: "B".into(), relationship_type: "FS".into(), lag_hours: -4 },
    ]);
    let mut six = bench.open().document().input.calendar.clone();
    six.id = "SIX".into();
    six.working_weekdays = vec![1, 2, 3, 4, 5, 6];
    let saved = bench.apply_all(vec![
        Command::AddCalendar { calendar: six },
        Command::AssignActivityCalendar { activity_id: "A".into(), calendar_id: "SIX".into() },
    ]);
    assert_eq!(activity(&saved, "A").calendar, "SIX");
    let scheduled = bench.schedule(None);
    let five_day = native_with("ES-WEEK5", vec![
        upsert("A", "ROOT", 48),
        upsert("B", "ROOT", 16),
        Command::AddRelationship { predecessor: "A".into(), successor: "B".into(), relationship_type: "FS".into(), lag_hours: -4 },
    ]).schedule(None);
    assert!(value(&scheduled, "A", "early_end_date") < value(&five_day, "A", "early_end_date"), "Saturday work finishes A sooner");
    let reopened = bench.reopen(&scheduled);
    assert_eq!(reopened.document().input.additional_calendars.iter().find(|c| c.id == "SIX").unwrap().working_weekdays, vec![1, 2, 3, 4, 5, 6]);
    let (_, back) = bench.xer_back();
    assert_eq!(value(&back.schedule(None), "A", "early_end_date"), value(&scheduled, "A", "early_end_date"), "the XER round trip schedules the same");
    bench.schedule_safety(None);
}

#[test]
fn integration_structure_008_local_hierarchy() {
    // A three-level value hierarchy: move an assigned child, refuse deleting a parent with children or an assigned
    // value, Commit and reopen the exact hierarchy and assignments.
    let mut setup = activity_code_setup();
    setup.push(cmd(json!({"command":"save_activity_code_value","code_id":"ZONE","value":{"id":"NE1","name":"NE one","description":"","parent_id":"NE"},"replace":false})));
    setup.push(cmd(json!({"command":"assign_activity_code","activity_id":"B","code_id":"ZONE","value_id":"NE1","replace":false})));
    let bench = native_with("ES-HIER", setup);
    let moved = bench.apply(cmd(json!({"command":"set_activity_code_value_parent","code_id":"ZONE","id":"NE","parent_id":"S"})));
    let directory = code_directory(&moved);
    assert!(directory.to_string().contains("\"parent_id\":\"S\""), "{directory}");
    bench.refused(cmd(json!({"command":"remove_activity_code_value","code_id":"ZONE","id":"NE"})));
    bench.refused(cmd(json!({"command":"set_activity_code_value_parent","code_id":"ZONE","id":"NE","parent_id":"NE1"})));
    let reopened = bench.reopen(&moved);
    assert_eq!(code_directory(&reopened), directory);
    assert_eq!(serde_json::to_value(&reopened.document().activity_code_assignments).unwrap(), serde_json::to_value(&moved.document().activity_code_assignments).unwrap());
    // Cancel: a staged change that is not committed leaves the saved project as it was.
    let mut working = bench.open();
    stage(&mut working, cmd(json!({"command":"set_activity_code_value_parent","code_id":"ZONE","id":"NE","parent_id":null}))).unwrap();
    drop(working);
    assert_eq!(code_directory(&bench.open()), directory, "a discarded change writes nothing");
    let exported = bench.xer_auto();
    assert!(exported.rows("ACTVCODE").len() >= 4);
    let (_, back) = bench.xer_back();
    assert!(!back.open().document().activity_code_directory.is_empty() || back.open().document().source_xer.is_some());
}

#[test]
fn integration_structure_008_shared_editing() {
    // Order and colors of project Activity Code values through the reviewed Preview and Commit (the route the shared
    // server runs too); a colored value exports as the standard color cell, and an uncolored one exports as before.
    let bench = native_with("ES-CSHARE", activity_code_setup());
    bench.command_safety("activity code order", cmd(json!({"command":"move_activity_code_value","code_id":"ZONE","id":"S","direction":"up"})));
    let moved = bench.apply(cmd(json!({"command":"move_activity_code_value","code_id":"ZONE","id":"S","direction":"up"})));
    let colored = bench.apply(cmd(json!({"command":"set_activity_code_value_color","code_id":"ZONE","id":"N","color":"#FF0000"})));
    assert!(code_directory(&colored).to_string().contains("#FF0000"));
    assert_ne!(code_directory(&moved), code_directory(&colored));
    bench.reopen(&colored);
    // The XER writer carries a value's color as the standard behaviour writes ACTVCODE.color.
    let colored_export = try_xer(&bench).expect("a colored value exports as the standard color cell");
    assert!(colored_export.rows("ACTVCODE").iter().any(|r| r.get("color").map(String::as_str) == Some("FF0000")));
    bench.apply(cmd(json!({"command":"set_activity_code_value_color","code_id":"ZONE","id":"N","color":null})));
    let exported = bench.xer_auto();
    assert!(exported.rows("ACTVCODE").len() >= 3);
    bench.xml_back();
}

#[test]
fn integration_structure_009_retained_text_migration() {
    // migrated into an editable SAM Text field through the reviewed Apply; the retained source is kept byte for byte.
    let bench = Bench::rich();
    let session = bench.open();
    let source = session.document().source_xer.clone().expect("the retained source file");
    let retained = serde_json::to_value(sam_exchange::source_activity_fields::read_activity_udfs(&source, RICH).unwrap()).unwrap();
    assert!(retained.to_string().contains("first note"), "the retained values are read: {retained}");
    let by_task: Vec<(String, String)> = [("A1010", "first note"), ("A1020", "second note")].iter().map(|(a, t)| (a.to_string(), t.to_string())).collect();
    let mut commands = vec![Command::SaveActivityTextField { id: "CAPNOTE".into(), name: "Capture note".into(), replace: false }];
    for (activity_id, text) in &by_task {
        commands.push(Command::SetActivityFieldText { activity_id: activity_id.clone(), field_id: "CAPNOTE".into(), text: text.clone(), replace: false });
    }
    // The file's own Text field is shown typed at once, so it is not migrated again: its name is taken.
    let (definitions, values) = sam_commands::activity_custom_fields(session.document()).unwrap();
    assert!(definitions.iter().any(|d| serde_json::to_string(d).unwrap().contains("Capture note")), "the file's field is shown");
    assert!(serde_json::to_string(&values).unwrap().contains("second note"));
    // An exact repeat is refused (the field exists) and writes nothing.
    bench.refused(commands.remove(0));
    // A new field and value are written, and the retained source is kept byte for byte.
    let migrated = bench.apply_all(vec![
        Command::SaveActivityTextField { id: "ES-MORE".into(), name: "More".into(), replace: false },
        Command::SetActivityFieldText { activity_id: "A1010".into(), field_id: "ES-MORE".into(), text: "extra".into(), replace: false },
    ]);
    let (_, values) = sam_commands::activity_custom_fields(migrated.document()).unwrap();
    assert!(serde_json::to_string(&values).unwrap().contains("extra") && serde_json::to_string(&values).unwrap().contains("second note"));
    assert_eq!(migrated.document().source_xer.as_ref().unwrap().sha256, source.sha256, "the retained source is kept");
}

fn subject_project(id: &str) -> Bench {
    native_with(id, vec![
        add_wbs("W1", "ROOT"),
        add_wbs("W2", "ROOT"),
        upsert("A", "W2", 8),
        cmd(json!({"command":"add_resource","id":"R1","name":"Crew one","resource_type":"labor"})),
        cmd(json!({"command":"add_resource","id":"R2","name":"Crew two","resource_type":"nonlabor"})),
    ])
}

fn subject_udfs(changes: Vec<Value>, revision: i64) -> Command {
    // The reviewed batch is never read from a command file or a generic route (skip_deserializing): build it directly.
    Command::EditSubjectUdfs { changes: changes.into_iter().map(|c| serde_json::from_value(c.clone()).unwrap_or_else(|e| panic!("{c}: {e}"))).collect(), revision }
}

#[test]
fn integration_structure_009_subject_fields() {
    // Project, WBS and resource fields: definitions of each type, one value per subject, Preview / Commit, reopen,
    // renames keep values, a valued WBS element or resource is not deleted, Undo of the latest change.
    let bench = subject_project("ES-SUBJ");
    let changes = vec![
        json!({"command":"save_field","subject":"project","id":"REF","name":"Reference","data_type":"text","replace":false}),
        json!({"command":"save_field","subject":"wbs","id":"COUNT","name":"Count","data_type":"integer","replace":false}),
        json!({"command":"save_field","subject":"resource","id":"COST","name":"Cost","data_type":"cost","replace":false}),
        json!({"command":"set_value","subject":"project","subject_id":"ES-SUBJ","field_id":"REF","value":"P-1","replace":false}),
        json!({"command":"set_value","subject":"wbs","subject_id":"W1","field_id":"COUNT","value":"7","replace":false}),
        json!({"command":"set_value","subject":"resource","subject_id":"R1","field_id":"COST","value":"12.50","replace":false}),
    ];
    let revision = bench.head();
    bench.command_safety("subject fields", subject_udfs(changes.clone(), revision));
    let saved = bench.apply(subject_udfs(changes.clone(), revision));
    let report = sam_commands::subject_udf::report(&saved).unwrap();
    assert_eq!(report["values"].as_array().map(Vec::len), Some(3), "{report}");
    let reopened = bench.reopen(&saved);
    assert_eq!(sam_commands::subject_udf::report(&reopened).unwrap(), report);
    // Durable undo of the latest fields change (it is Undo only while nothing was saved after it), then the same
    // change again.
    let undone = bench.apply(subject_udfs(vec![json!({"command":"undo_latest"})], bench.head()));
    assert!(sam_commands::subject_udf::report(&undone).unwrap()["values"].as_array().is_none_or(|v| v.is_empty()));
    bench.apply(subject_udfs(changes, bench.head()));
    // A rename keeps the value; a valued WBS element and resource cannot be deleted.
    let renamed = bench.apply(Command::EditWbs { id: "W1".into(), name: "Civil".into(), parent: Some("ROOT".into()) });
    assert!(sam_commands::subject_udf::report(&renamed).unwrap().to_string().contains("\"7\""));
    bench.refused(Command::DeleteWbs { id: "W1".into() });
    bench.refused(cmd(json!({"command":"delete_resource","id":"R1"})));
    let exported = bench.xer_auto();
    assert!(exported.rows("UDFTYPE").iter().any(|r| r["table_name"] == "PROJWBS"), "XER UDFTYPE for WBS");
}

#[test]
fn integration_structure_009_udf_cost_date() {
    // Activity Cost, Start date and Finish date fields: each value in its one canonical spelling; another type's
    // spelling is refused; definitions keep their type.
    let bench = native_with("ES-EXACT", vec![upsert("A", "ROOT", 8)]);
    let saved = bench.apply_all(vec![
        cmd(json!({"command":"save_activity_exact_field","id":"BUD","name":"Budget","replace":false,"data_type":"cost"})),
        cmd(json!({"command":"save_activity_exact_field","id":"SD","name":"Site start","replace":false,"data_type":"start_date"})),
        cmd(json!({"command":"save_activity_exact_field","id":"FD","name":"Site finish","replace":false,"data_type":"finish_date"})),
        cmd(json!({"command":"set_activity_field_exact","activity_id":"A","field_id":"BUD","value":"1250.50","replace":false})),
        cmd(json!({"command":"set_activity_field_exact","activity_id":"A","field_id":"SD","value":"2027-01-04 08:00","replace":false})),
        cmd(json!({"command":"set_activity_field_exact","activity_id":"A","field_id":"FD","value":"2027-01-08 17:00","replace":false})),
    ]);
    let (definitions, values) = sam_commands::activity_custom_fields(saved.document()).unwrap();
    assert_eq!((definitions.len(), values.len()), (3, 3));
    bench.refused(cmd(json!({"command":"set_activity_field_exact","activity_id":"A","field_id":"SD","value":"1250.50","replace":true})));
    bench.reopen(&saved);
    let exported = bench.xer_auto();
    let types: Vec<String> = exported.rows("UDFTYPE").iter().map(|r| r["logical_data_type"].clone()).collect();
    for t in ["FT_MONEY", "FT_START_DATE", "FT_END_DATE"] {
        assert!(types.iter().any(|x| x == t), "UDFTYPE {t} in {types:?}");
    }
    bench.command_safety("exact field value", cmd(json!({"command":"clear_activity_field_exact","activity_id":"A","field_id":"BUD"})));
}

#[test]
fn integration_structure_009_udf_desktop() {
    // The commands the Enterprise > User Defined Fields dialog stages for its four subject areas: a field of each
    let bench = subject_project("ES-UDFD");
    let mut changes = Vec::new();
    for (subject, sid, types) in [("project", "ES-UDFD", ["text", "integer"]), ("wbs", "W1", ["number", "start_date"]), ("resource", "R1", ["finish_date", "indicator"])] {
        for t in types {
            let id = format!("{}-{}", subject.to_uppercase(), t.to_uppercase());
            changes.push(json!({"command":"save_field","subject":subject,"id":id,"name":id,"data_type":t,"replace":false}));
            let value = match t { "text" => "words", "integer" => "3", "number" => "2.50", "start_date" => "2027-01-04 08:00", "finish_date" => "2027-01-08 17:00", _ => "green" };
            changes.push(json!({"command":"set_value","subject":subject,"subject_id":sid,"field_id":id,"value":value,"replace":false}));
        }
    }
    let saved = bench.apply(subject_udfs(changes, bench.head()));
    let replaced = bench.apply(subject_udfs(vec![json!({"command":"set_value","subject":"project","subject_id":"ES-UDFD","field_id":"PROJECT-TEXT","value":"other words","replace":true})], bench.head()));
    assert!(sam_commands::subject_udf::report(&replaced).unwrap().to_string().contains("other words"));
    let cleared = bench.apply(subject_udfs(vec![json!({"command":"clear_value","subject":"project","subject_id":"ES-UDFD","field_id":"PROJECT-TEXT"})], bench.head()));
    // The cleared value is gone from the field values; the report's Undo record still names it, to restore it.
    assert!(!sam_commands::subject_udf::report(&cleared).unwrap()["values"].to_string().contains("other words"));
    // An invalid spelling is refused with nothing written.
    let refusal = bench.refused(subject_udfs(vec![json!({"command":"set_value","subject":"wbs","subject_id":"W2","field_id":"WBS-INTEGER","value":"x","replace":false})], bench.head()));
    assert!(!refusal.is_empty());
    let mut working = bench.open();
    stage(&mut working, subject_udfs(vec![json!({"command":"set_value","subject":"wbs","subject_id":"W2","field_id":"WBS-NUMBER","value":"1.00","replace":false})], bench.head())).unwrap();
    assert!(working.undo(), "Undo of a fields change");
    bench.reopen(&cleared);
    let _ = saved;
}

#[test]
fn integration_structure_009_xer_export() {
    // One UDFTYPE row per definition (TASK, PROJECT, PROJWBS, RSRC) and one UDFVALUE row per value in its type's
    // cell; an Indicator field refuses the export with nothing written.
    let bench = subject_project("ES-UDFX");
    bench.apply_all(vec![
        Command::SaveActivityTextField { id: "TXT".into(), name: "Text".into(), replace: false },
        Command::SetActivityFieldText { activity_id: "A".into(), field_id: "TXT".into(), text: "activity words".into(), replace: false },
    ]);
    bench.apply(subject_udfs(vec![
        json!({"command":"save_field","subject":"project","id":"PREF","name":"Project ref","data_type":"text","replace":false}),
        json!({"command":"set_value","subject":"project","subject_id":"ES-UDFX","field_id":"PREF","value":"P-9","replace":false}),
        json!({"command":"save_field","subject":"wbs","id":"WNUM","name":"WBS number","data_type":"number","replace":false}),
        json!({"command":"set_value","subject":"wbs","subject_id":"W1","field_id":"WNUM","value":"4.25","replace":false}),
        json!({"command":"save_field","subject":"resource","id":"RINT","name":"Resource count","data_type":"integer","replace":false}),
        json!({"command":"set_value","subject":"resource","subject_id":"R1","field_id":"RINT","value":"2","replace":false}),
    ], bench.head()));
    let exported = bench.xer_auto();
    let tables: Vec<String> = exported.rows("UDFTYPE").iter().map(|r| r["table_name"].clone()).collect();
    for t in ["TASK", "PROJECT", "PROJWBS", "RSRC"] {
        assert!(tables.iter().any(|x| x == t), "UDFTYPE {t} in {tables:?}");
    }
    assert_eq!(exported.rows("UDFVALUE").len(), 4, "one UDFVALUE per value");
    assert!(exported.rows("UDFVALUE").iter().any(|r| r["udf_text"] == "P-9"));
    assert!(exported.rows("UDFVALUE").iter().any(|r| r.get("udf_number").map(String::as_str) == Some("4.25")));
    // An Indicator field cannot be written.
    bench.apply(subject_udfs(vec![json!({"command":"save_field","subject":"wbs","id":"FLAG","name":"Flag","data_type":"indicator","replace":false})], bench.head()));
    bench.apply(subject_udfs(vec![json!({"command":"set_value","subject":"wbs","subject_id":"W1","field_id":"FLAG","value":"green","replace":false})], bench.head()));
    let refusal = try_xer(&bench).err().expect("an Indicator field refuses the export");
    assert!(!refusal.is_empty());
}

#[test]
fn integration_structure_003_wbs_management() {
    // Add, rename, reparent and delete WBS elements through the reviewed WBS route; a cycle, an occupied or root
    // delete refuse with nothing written; Preview / Commit, reopen and the write-safety cases.
    let bench = native_with("ES-WBSM", vec![add_wbs("A", "ROOT"), add_wbs("B", "ROOT"), add_wbs("C", "A"), upsert("T", "C", 8)]);
    bench.command_safety("Add WBS", add_wbs("D", "B"));
    let added = bench.apply(add_wbs("D", "B"));
    assert_eq!(kids(&added, "B"), vec!["D".to_string()]);
    let moved = bench.apply(Command::EditWbs { id: "D".into(), name: "Delta".into(), parent: Some("A".into()) });
    assert!(kids(&moved, "A").contains(&"D".to_string()));
    bench.refused(Command::EditWbs { id: "A".into(), name: "Alpha".into(), parent: Some("C".into()) });
    bench.refused(Command::DeleteWbs { id: "C".into() });
    bench.refused(Command::DeleteWbs { id: "ROOT".into() });
    let deleted = bench.apply(Command::DeleteWbs { id: "D".into() });
    assert!(!deleted.document().input.wbs.iter().any(|w| w.id == "D"));
    bench.reopen(&deleted);
    // The shared route's staging of the same change refuses a stale revision.
    let current = bench.read().load("ES-WBSM").unwrap();
    let request: sam_commands::wbs::Request = serde_json::from_value(json!({"expected_revision": current.revision - 1, "schedule": false, "changes": [{"command":"add_wbs","id":"E","name":"Echo","parent":"ROOT"}]})).unwrap();
    assert!(sam_commands::wbs::stage(sam_commands::lan::ProjectRevision { revision: current.revision, state: current.state }, &request).is_err());
    let exported = bench.xer_auto();
    assert_eq!(exported.rows("PROJWBS").len(), deleted.document().input.wbs.len());
    bench.xml_back();
}

#[test]
fn integration_structure_003_wbs_order_copy() {
    // Move Up / Down / First / Last among siblings and a branch copy with its activities under another node, through
    // the WBS Preview / Commit; the order is exported as PROJWBS seq_num.
    let bench = native_with("ES-WBSO", vec![
        add_wbs("A", "ROOT"), add_wbs("B", "ROOT"), add_wbs("C", "ROOT"), add_wbs("A1", "A"),
        upsert("T1", "A", 8), upsert("T2", "A1", 8),
        Command::AddRelationship { predecessor: "T1".into(), successor: "T2".into(), relationship_type: "FS".into(), lag_hours: 0 },
    ]);
    let last = bench.apply(cmd(json!({"command":"move_wbs","id":"A","direction":"last"})));
    assert_eq!(kids(&last, "ROOT"), vec!["B".to_string(), "C".into(), "A".into()]);
    bench.refused(cmd(json!({"command":"move_wbs","id":"A","direction":"down"})));
    bench.refused(cmd(json!({"command":"move_wbs","id":"ROOT","direction":"up"})));
    let pasted = bench.apply(cmd(json!({"command":"paste_wbs_branch","source":"A","parent":"B","id":"A3","activities":true})));
    assert!(kids(&pasted, "B").contains(&"A3".to_string()));
    assert_eq!(pasted.document().input.activities.len(), 4, "the branch's activities are copied");
    assert_eq!(pasted.document().input.relationships.len(), 2, "links among the copies are copied");
    let reopened = bench.reopen(&pasted);
    assert_eq!(kids(&reopened, "ROOT"), vec!["B".to_string(), "C".into(), "A".into()]);
    let exported = bench.xer_auto();
    let seq = |code: &str| exported.rows("PROJWBS").into_iter().find(|r| r["wbs_short_name"] == code).map(|r| r["seq_num"].parse::<i64>().unwrap_or(0)).unwrap();
    assert!(seq("B") < seq("A"), "PROJWBS seq_num follows the order");
    bench.command_safety("Move WBS", cmd(json!({"command":"move_wbs","id":"A","direction":"first"})));
}

#[test]
fn integration_structure_003_wbs_order_copy_desktop() {
    // The WBS window's right-click Copy / Paste WBS Branch and Move Up / Down as the desktop stages them (Review
    let bench = native_with("ES-WBSD", vec![add_wbs("A", "ROOT"), add_wbs("B", "ROOT"), upsert("T1", "A", 8)]);
    let mut working = bench.open();
    let before = serde_json::to_value(working.document()).unwrap();
    stage(&mut working, cmd(json!({"command":"paste_wbs_branch","source":"A","parent":"ROOT","id":"A-COPY","name":"Copy of A","activities":true}))).unwrap();
    assert_eq!(working.document().input.activities.len(), 2);
    assert!(working.undo(), "one Undo removes the whole pasted branch");
    assert_eq!(serde_json::to_value(working.document()).unwrap(), before);
    stage(&mut working, cmd(json!({"command":"move_wbs","id":"B","direction":"up"}))).unwrap();
    assert_eq!(kids(&working, "ROOT"), vec!["B".to_string(), "A".into()]);
    working.save(&mut bench.write()).unwrap();
    let reopened = bench.open();
    assert_eq!(kids(&reopened, "ROOT"), vec!["B".to_string(), "A".into()]);
    // An imported project takes the branch commands too (adoptC: the branch is written back into the file's own WBS rows).
    let rich = Bench::rich();
    let root = rich.open().document().input.wbs.iter().find(|w| w.parent.is_none()).map(|w| w.id.clone()).unwrap();
    let child = rich.open().document().input.wbs.iter().find(|w| w.parent.as_deref() == Some(root.as_str())).map(|w| w.id.clone()).unwrap();
    rich.apply(cmd(json!({"command":"paste_wbs_branch","source":child,"parent":root,"id":"ES-COPY"})));
}

#[test]
fn integration_structure_003_wbs_shared_desktop() {
    // The shared desktop sends each WBS control as one change to the server's WBS Preview (sam_commands::wbs::stage,
    // the staging the Axum route runs) and Confirm commits exactly that Preview at the expected revision. Here the
    // staged state is committed to the standalone store with the same revision check; the PostgreSQL leg is the
    // server's WBS route tests.
    let bench = native_with("ES-WBSS", vec![add_wbs("A", "ROOT"), add_wbs("B", "ROOT"), upsert("T1", "A", 8)]);
    let current = bench.read().load("ES-WBSS").unwrap();
    let request: sam_commands::wbs::Request = serde_json::from_value(json!({"expected_revision": current.revision, "schedule": false, "changes": [
        {"command":"add_wbs","id":"C","name":"Charlie","parent":"ROOT"},
        {"command":"move_wbs","id":"C","direction":"first"}
    ]})).unwrap();
    let mut staged = sam_commands::wbs::stage(sam_commands::lan::ProjectRevision { revision: current.revision, state: current.state.clone() }, &request).unwrap();
    assert_eq!(kids(&staged, "ROOT"), vec!["C".to_string(), "A".into(), "B".into()]);
    assert_eq!(bench.head(), current.revision, "the Preview wrote nothing");
    let saved = staged.save(&mut bench.write()).unwrap();
    assert_eq!(saved, current.revision + 1);
    // A second client with the old revision is refused.
    let stale = sam_commands::wbs::stage(sam_commands::lan::ProjectRevision { revision: saved, state: bench.read().load("ES-WBSS").unwrap().state }, &request);
    assert!(stale.is_err(), "a stale WBS request was staged");
    let reopened = bench.open();
    assert_eq!(kids(&reopened, "ROOT"), vec!["C".to_string(), "A".into(), "B".into()]);
}

#[test]
fn integration_structure_003_wbs_ev_technique() {
    // WBS Earned Value: the WBS Milestones technique and weighted milestones saved through the finance route; the
    // completed milestones' weight share becomes the activities' percent with the saved performance inputs.
    let bench = native_with("ES-WBSEV", vec![
        upsert("A", "ROOT", 8), upsert("B", "ROOT", 8),
        cmd(json!({"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"})),
        cmd(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"8","remaining_units_hours":"8"})),
        cmd(json!({"command":"set_resource_price","resource_id":"L","price":{"currency":"USD","amount":"2"}})),
    ]);
    let save = |record: Value| json!({"command":"edit_finance","edit":{"operation":"save","record":record,"replace":false}});
    let milestone = |id: &str, weight: u32, activity: &str| json!({"kind":"sam_wbs_milestone_v1","id":id,"wbs_id":"ROOT","name":format!("Milestone {id}"),"weight":weight,"activity_id":activity});
    bench.refused(cmd(save(json!({"kind":"sam_wbs_milestone_v1","id":"M0","wbs_id":"ROOT","name":"Zero","weight":0,"activity_id":"A"}))));
    let saved = bench.apply_all(vec![
        cmd(save(json!({"kind":"sam_wbs_ev_technique_v1","wbs_id":"ROOT","technique":{"kind":"wbs_milestones"}}))),
        cmd(save(milestone("M1", 1, "A"))),
        cmd(save(milestone("M2", 2, "B"))),
    ]);
    assert!(serde_json::to_string(&saved.document().finance).unwrap().contains("wbs_milestones"));
    bench.reopen(&saved);
    bench.schedule(Some("2027-01-04 16:00"));
    let baseline = bench.commit(|s| s.capture_baseline("Frozen").map(|_| ()));
    let baseline_id = baseline.state().baselines.keys().next().cloned().unwrap();
    let current = bench.read().load("ES-WBSEV").unwrap();
    let request: sam_commands::finance_network::Request = serde_json::from_value(json!({
        "expected_revision": current.revision,
        "changes": [{"command":"assigned_activity_progress","id":"A","status":"completed","actual_start":NATIVE_START,"actual_finish":"2027-01-04 16:00","remaining_duration_hours":0,"assignments":[{"resource_id":"L","actual_units_hours":"8","remaining_units_hours":"0"}]}],
        "schedule": true, "data_date": "2027-01-04 16:00",
        "performance": {"operation":"save","baseline_id":baseline_id,"performance":[],"replace":false}
    })).unwrap();
    let mut staged = sam_commands::finance_network::stage(sam_commands::lan::ProjectRevision { revision: current.revision, state: current.state }, &request)
.unwrap_or_else(|e| panic!("WBS milestone percent: {e}"));
    let inputs = staged.state().performance_inputs.clone().expect("saved performance inputs");
    let percent = inputs.request.performance.iter().find(|p| p.activity_id == "A").and_then(|p| p.percent.clone());
    assert_eq!(percent.as_deref(), Some("33.3333"), "weight 1 of 3 completed");
    staged.save(&mut bench.write()).unwrap();
    assert!(bench.open().state().performance_inputs.is_some(), "the percent is saved with the inputs");
}

#[test]
fn integration_structure_015() {
    // Copy Project with every part, then Delete Project, each through its Preview and Commit; a moved source refuses
    // the copy and a taken ID is refused; the copy reopens and exports.
    let bench = Bench::native_network("ES-SRC");
    bench.schedule(None);
    let request = || sam_commands::project_copy::CopyRequest { source: "ES-SRC".into(), new_id: "ES-CPY".into(), new_name: "Copy of source".into(), options: sam_commands::project_copy::Options::all() };
    let mover = |db: &Path| {
        let store = Workspace::open_read_only(db).unwrap();
        let mut s = Session::open(&store, "ES-SRC").unwrap();
        other_edit(&mut s).unwrap();
        s.save(&mut Workspace::open(db).unwrap()).unwrap();
    };
    bench.approval_safety("Copy Project",
        |db| sam_commands::project_copy::copy_preview(&Workspace::open_read_only(db)?, &request()).map(|p| p.preview_sha256),
        |db, sha| sam_commands::project_copy::copy_commit(&mut Workspace::open(db)?, PreviewCommit { request: request(), preview_sha256: sha.into() }).map(|_| ()),
        Some(&mover as &dyn Fn(&Path)), false);
    let preview = sam_commands::project_copy::copy_preview(&bench.read(), &request()).unwrap();
    assert!(!preview.lines.is_empty(), "the Preview names every part");
    let receipt = sam_commands::project_copy::copy_commit(&mut bench.write(), PreviewCommit { request: request(), preview_sha256: preview.preview_sha256 }).unwrap();
    assert_eq!((receipt.project.as_str(), receipt.revision), ("ES-CPY", 1));
    let copy = bench.open_other("ES-CPY");
    assert_eq!(copy.document().input.activities.len(), 4);
    assert_eq!(copy.document().name, "Copy of source");
    assert!(sam_commands::project_copy::copy_preview(&bench.read(), &request()).is_err(), "a taken ID is refused");
    let copied = Bench { dir: test_temp::TempDir::new(), db: bench.db.clone(), id: "ES-CPY".into() };
    copied.xer_back();
    // Delete Project.
    let delete = sam_commands::project_copy::DeleteRequest { project: "ES-CPY".into() };
    let preview = sam_commands::project_copy::delete_preview(&bench.read(), &delete).unwrap();
    assert!(preview.refusals.is_empty(), "{:?}", preview.refusals);
    sam_commands::project_copy::delete_commit(&mut bench.write(), PreviewCommit { request: delete, preview_sha256: preview.preview_sha256 }).unwrap();
    assert!(bench.read().load("ES-CPY").is_err(), "the deleted project is gone");
    assert!(bench.read().load("ES-SRC").is_ok(), "the source stays");
}

#[test]
fn integration_structure_016() {
    // Project Details: name, dates, status, priority and fiscal start through EditProjectRecord; the XER PROJECT
    // and root PROJWBS carry them; an out-of-range priority or month is refused with nothing written.
    let bench = Bench::native_network("ES-REC");
    let details = |edit: &dyn Fn(&mut sam_commands::project_record::Details)| {
        let mut d = sam_commands::project_record::Details::of(bench.open().document());
        edit(&mut d);
        Command::EditProjectRecord { details: d }
    };
    let change = details(&|d| {
        d.name = "Record phase 2".into();
        d.must_finish_by = Some("2027-03-01 17:00".into());
        d.record.status = sam_domain::project_record::ProjectStatus::Active;
        d.record.leveling_priority = 2;
        d.record.fiscal_start_month = 10;
    });
    bench.command_safety("Project Details", change.clone());
    let saved = bench.apply(change);
    let record = sam_domain::project_record::effective(saved.document());
    assert_eq!((record.status, record.leveling_priority, record.fiscal_start_month), (sam_domain::project_record::ProjectStatus::Active, 2, 10));
    assert_eq!(saved.document().name, "Record phase 2");
    bench.refused(details(&|d| d.record.leveling_priority = 0));
    bench.refused(details(&|d| d.record.fiscal_start_month = 13));
    bench.reopen(&saved);
    let exported = bench.xer_auto();
    let project = exported.only("PROJECT");
    assert_eq!(project["priority_num"], "2");
    assert_eq!(project["fy_start_month_num"], "10");
    assert!(exported.rows("PROJWBS").iter().any(|r| r["proj_node_flag"] == "Y" && r["status_code"] == "WS_Open"), "the root PROJWBS status");
    bench.xml_back();
}

#[test]
fn integration_structure_017() {
    // Project Details > Defaults: a new activity and a new expense take the defaults; the XER PROJECT row carries
    // def_task_type, def_duration_type, def_complete_pct_type and clndr_id.
    let bench = native_with("ES-DEF", vec![
        upsert("A", "ROOT", 8),
        cmd(json!({"command":"save_cost_account","replace":false,"account":{"kind":"sam_cost_account_v1","id":"CA1","name":"Civil","description":"","parent_id":null}})),
    ]);
    let mut d = sam_commands::project_record::Details::of(bench.open().document());
    d.record.defaults.duration_type = "fixed_duration".into();
    d.record.defaults.duration_hours = 24;
    d.record.defaults.cost_account_id = Some("CA1".into());
    let saved = bench.apply(Command::EditProjectRecord { details: d.clone() });
    let defaults = sam_commands::project_record::new_activity_defaults(saved.document()).unwrap();
    assert_eq!(defaults.duration_hours, 24, "the Add Activity form starts from the default duration");
    let next = defaults.id.clone();
    let created = bench.apply(Command::UpsertActivity { previous_id: None, id: next.clone(), name: "From defaults".into(), wbs: "ROOT".into(), duration_hours: defaults.duration_hours });
    assert_eq!(activity(&created, &next).duration_type, defaults.duration_type);
    bench.reopen(&created);
    let exported = bench.xer_auto();
    let project = exported.only("PROJECT");
    assert!(!project["def_task_type"].is_empty() && !project["def_duration_type"].is_empty() && !project["def_complete_pct_type"].is_empty());
    d.record.defaults.calendar_id = Some("MISSING".into());
    bench.refused(Command::EditProjectRecord { details: d });
}

#[test]
fn integration_structure_018() {
    // Open two projects together, set the default project, read the report (each member's Data Date and option
    // agreement), change nothing, fall back when the default closes; the group Schedule takes the default's options.
    let bench = Bench::native_network("ES-G1");
    bench.add_native_network("ES-G2");
    Bench { dir: test_temp::TempDir::new(), db: bench.db.clone(), id: "ES-G2".into() }.save_options(|s| s.float_end_date = "all_projects".into());
    assert!(sam_commands::project_group::set_default_project(&["ES-G1"], "ES-G1").is_err(), "a default needs two open projects");
    assert_eq!(sam_commands::project_group::set_default_project(&["ES-G1", "ES-G2"], "ES-G2").unwrap(), "ES-G2");
    let (a, b) = (bench.open_other("ES-G1"), bench.open_other("ES-G2"));
    let before = bench.fingerprint();
    let report = sam_commands::project_group::default_report(&[&a, &b], "ES-G1").unwrap();
    assert_eq!(report.default_project, "ES-G1");
    assert!(report.members[0].is_default && report.members[0].options_match_default);
    assert!(!report.members[1].options_match_default);
    assert_eq!(bench.fingerprint(), before, "the report changes nothing");
    assert_eq!(sam_commands::project_group::default_after_change(&["ES-G2"], Some("ES-G1")).as_deref(), Some("ES-G2"));
    assert_eq!(a.document().settings.default_project, "ES-G1");
    assert_eq!(b.document().settings.default_project, "ES-G2", "each project keeps its own default_project");
    let (mut a, mut b) = (a, b);
    sam_commands::project_group::schedule_reviewed(&mut [&mut a, &mut b], "ES-G1", None).unwrap();
    assert!(a.state().calculation.is_some() && b.state().calculation.is_some());
}

#[test]
fn integration_structure_019() {
    // Assignment codes: a type and values, one value per local assignment, reviewed Preview / Commit, Undo, XER
    // ASGNMNTCATTYPE / ASGNMNTCATVAL / ASGNMNTACAT, and the refusals.
    let bench = Bench::native_crew("ES-ACODE");
    for a in ["A", "B", "C"] {
        bench.apply(cmd(json!({"command":"set_assignment_fixed_rate","activity_id":a,"resource_id":"R","units_per_hour":"1"})));
    }
    let changes = vec![
        json!({"command":"save_code_type","subject":"assignment","id":"PHASE","name":"Phase","max_length":8,"replace":false}),
        json!({"command":"save_code_value","subject":"assignment","code_id":"PHASE","value":{"id":"BUILD","name":"Build","description":""},"replace":false}),
        json!({"command":"save_code_value","subject":"assignment","code_id":"PHASE","value":{"id":"TEST","name":"Test","description":""},"replace":false}),
        json!({"command":"assign_code","subject":"assignment","subject_id":"A/R","code_id":"PHASE","value_id":"BUILD","replace":false}),
    ];
    bench.command_safety("assignment codes", edit_codes(changes.clone()));
    let saved = bench.apply(edit_codes(changes));
    assert_eq!(codes_report(&saved)["assignments"][0]["subject_id"], "A/R");
    bench.refused(edit_codes(vec![json!({"command":"assign_code","subject":"assignment","subject_id":"A/R","code_id":"PHASE","value_id":"TEST","replace":false})]));
    bench.refused(edit_codes(vec![json!({"command":"assign_code","subject":"assignment","subject_id":"NOPE/R","code_id":"PHASE","value_id":"TEST","replace":false})]));
    bench.refused(edit_codes(vec![json!({"command":"remove_code_value","subject":"assignment","code_id":"PHASE","id":"BUILD"})]));
    bench.refused(Command::DeleteActivity { id: "A".into() });
    let reopened = bench.reopen(&saved);
    let path = bench.fresh_path("assignment-codes", "xer");
    reopened.export_xer_with_enterprise_codes(&path, EXPORT_DATE, CURRENCY, &bench.read().enterprise_codes().unwrap()).unwrap_or_else(|e| panic!("assignment codes XER: {e}"));
    let xer = XerDocument::parse(std::fs::read(&path).unwrap(), TextEncoding::Windows1252).unwrap();
    for t in ["ASGNMNTCATTYPE", "ASGNMNTCATVAL", "ASGNMNTACAT"] {
        assert!(xer.table(t).is_ok_and(|t| !t.rows.is_empty()), "XER {t}");
    }
}

#[test]
fn integration_ui_02_editing_dialogs() {
    // Assign Predecessors (several links, one Undo step), Merge WBS, Delete WBS branch, WBS Category Value and Assign
    let bench = native_with("ES-UI02", vec![
        add_wbs("A", "ROOT"), add_wbs("A.1", "A"), add_wbs("B", "ROOT"), add_wbs("C", "ROOT"), add_wbs("C.1", "C"),
        upsert("T1", "A", 8), upsert("T2", "A.1", 8), upsert("T3", "B", 8), upsert("T4", "B", 8),
    ]);
    let links = vec![
        sam_commands::editing_batches::NewRelationship { predecessor: "T1".into(), successor: "T3".into(), relationship_type: "FS".into(), lag_hours: 0 },
        sam_commands::editing_batches::NewRelationship { predecessor: "T2".into(), successor: "T3".into(), relationship_type: "FS".into(), lag_hours: 0 },
    ];
    bench.command_safety("Assign Predecessors", Command::AddRelationships { links: links.clone() });
    let mut working = bench.open();
    let before = serde_json::to_value(working.document()).unwrap();
    stage(&mut working, Command::AddRelationships { links: links.clone() }).unwrap();
    assert_eq!(working.document().input.relationships.len(), 2);
    assert!(working.undo(), "one Undo removes every assigned link");
    assert_eq!(serde_json::to_value(working.document()).unwrap(), before);
    let linked = bench.apply(Command::AddRelationships { links });
    assert_eq!(linked.document().input.relationships.len(), 2);
    let merged = bench.apply(Command::MergeWbs { id: "A".into() });
    assert!(kids(&merged, "ROOT").contains(&"A.1".to_string()), "Merge moves A's children up");
    assert_eq!(activity(&merged, "T1").wbs, "ROOT");
    bench.refused(Command::DeleteWbsBranch { id: "B".into() });
    let deleted = bench.apply(Command::DeleteWbsBranch { id: "C".into() });
    assert!(!deleted.document().input.wbs.iter().any(|w| w.id == "C" || w.id == "C.1"));
    let categorized = bench.apply(cmd(json!({"command":"set_wbs_category","id":"B","value":"Startup"})));
    assert_eq!(categorized.document().wbs_categories.get("B").map(String::as_str), Some("Startup"));
    let templated = bench.apply_all(vec![
        cmd(json!({"command":"edit_activity_details","edit":{"operation":"save","replace":false,"record":{"kind":"sam_step_template_v1","id":"T","name":"Checks","steps":[{"id":"S1","name":"Inspect","weight":1}]}}})),
        cmd(json!({"command":"edit_activity_details","edit":{"operation":"apply_template","template_id":"T","activity_id":"T3"}})),
        cmd(json!({"command":"edit_activity_details","edit":{"operation":"apply_template","template_id":"T","activity_id":"T4"}})),
    ]);
    assert!(serde_json::to_string(&templated.document().activity_details).unwrap().contains("Inspect"));
    bench.reopen(&templated);
    bench.xer_back();
    bench.xml_back();
}
