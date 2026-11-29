//! project's own. A project keeps a copy of every workspace type its activities use (`ActivityCode::scope`), takes it
//! through the reviewed activity-code-definition route, saves and reopens it, and writes it to XER (ACTVTYPE scope
//! AS_Global / AS_EPS, TASKACTV of the project) and XML (ActivityCodeType Scope Global / EPS at the top of the file,
//! each Activity's Code), which SAM reads back, for older versions too. A value of a type the project cannot see
//! (an EPS node it does not sit under) is refused. Older files open and save unchanged. Written for the end-of-build
//! test run (not run when written).
use sam_commands::{Command, ReviewRoute, Session, new_document};
use sam_domain::activity_codes::{ActivityCode, CodeKind, CodeValue};
use sam_domain::global_dictionaries::{CodeScope, GlobalActivityCode, GlobalDictionaries};
use sam_exchange::{
    TextEncoding, XerDocument,
    project_import::{self, ImportContext},
};
use sam_storage::Workspace;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

const PROJECT: &str = "GAPSM";

fn value(id: &str, name: &str, parent: Option<&str>) -> CodeValue {
    CodeValue { id: id.into(), name: name.into(), description: format!("{name} text"), parent_id: parent.map(Into::into), color: None }
}

fn code(id: &str, name: &str, values: Vec<CodeValue>) -> ActivityCode {
    ActivityCode { kind: CodeKind::Local, id: id.into(), name: name.into(), max_length: 8, values, secure: false, scope: None }
}

/// The workspace's list: PHASE (Global, P1 with child P2), AREA (EPS node CHILD, which holds the project) and ZONE (EPS
/// node OTHER, a sibling branch the project does not sit under).
fn lists() -> GlobalDictionaries {
    GlobalDictionaries {
        activity_codes: vec![
            GlobalActivityCode { scope: CodeScope::Global, definition: code("PHASE", "Phase", vec![value("P1", "P1", None), value("P2", "P2", Some("P1"))]) },
            GlobalActivityCode { scope: CodeScope::Eps { eps_id: "CHILD".into() }, definition: code("AREA", "Area", vec![value("N", "North", None), value("S", "South", None)]) },
            GlobalActivityCode { scope: CodeScope::Eps { eps_id: "OTHER".into() }, definition: code("ZONE", "Zone", vec![value("Z1", "Z1", None)]) },
        ],
..GlobalDictionaries::default()
    }
}

/// A project with activities A and B and one project code TRADE (CIV, MEC), created in a working copy.
fn created() -> Session {
    let mut s = Session::new(new_document(PROJECT, "Assign workspace codes", "2026-03-02 08:00").unwrap()).unwrap();
    for id in ["A", "B"] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: format!("Activity {id}"), wbs: "ROOT".into(), duration_hours: 8 })
.unwrap();
    }
    s.execute(Command::SaveActivityCodeDefinition { id: "TRADE".into(), name: "Trade".into(), max_length: 8, replace: false }).unwrap();
    for v in ["CIV", "MEC"] {
        s.execute(Command::SaveActivityCodeValue { code_id: "TRADE".into(), value: value(v, v, None), replace: false }).unwrap();
    }
    s.execute(Command::AssignActivityCode { activity_id: "A".into(), code_id: "TRADE".into(), value_id: "CIV".into(), replace: false }).unwrap();
    s
}

/// A workspace holding the project under EPS node CHILD (ROOT > CHILD, ROOT > OTHER) and the workspace list above.
fn workspace(name: &str) -> (std::path::PathBuf, Workspace) {
    let dir = std::env::temp_dir().join(format!("gapsm-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("workspace.db");
    let mut w = Workspace::create(&path).unwrap();
    let mut s = created();
    s.save(&mut w).unwrap();
    let node = |name: &str, parent: Option<&str>| sam_domain::eps::Node { name: name.into(), parent_source_id: parent.map(Into::into) };
    let revision = w.eps_directory().unwrap().revision;
    w.apply_eps(sam_domain::eps::Change {
        expected_revision: revision,
        nodes: BTreeMap::from([("ROOT".into(), node("Root", None)), ("CHILD".into(), node("Child", Some("ROOT"))), ("OTHER".into(), node("Other", Some("ROOT")))]),
        placements: BTreeMap::from([(PROJECT.into(), "CHILD".into())]),
        remove_nodes: vec![],
        remove_placements: vec![],
        order: None,
    })
.unwrap();
    w.save_global_dictionaries(0, &lists()).unwrap();
    (path, w)
}

fn path_of(w: &Workspace) -> Vec<String> {
    sam_domain::global_dictionaries::eps_path(&w.eps_directory().unwrap(), PROJECT)
}

/// Applies a command the way the desktop does: directly when the ordinary route takes it, else through Review Changes
/// (its Preview confirmed). Returns whether it was reviewed.
fn apply(s: &mut Session, command: Command) -> bool {
    match s.route_for_review(command.clone()).unwrap() {
        ReviewRoute::Direct => {
            s.execute(command).unwrap();
            false
        }
        ReviewRoute::Review(preview) => {
            s.apply_review_preview(preview).unwrap();
            true
        }
    }
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// (activity, code type, value) of every assignment.
fn carried(s: &Session) -> BTreeSet<(String, String, String)> {
    sam_commands::activity_code_assignments(s.document()).unwrap().into_iter().map(|a| (a.activity_id, a.code_id, a.value_id)).collect()
}

fn directory(s: &Session) -> BTreeMap<String, ActivityCode> {
    sam_commands::activity_code_directory(s.document()).unwrap().into_iter().map(|c| (c.id.clone(), c)).collect()
}

/// Global PHASE and EPS AREA values on A and B, saved in the workspace (the copies through Review Changes).
fn assigned(name: &str) -> (std::path::PathBuf, Session) {
    let (path, mut w) = workspace(name);
    let mut s = Session::open(&w, PROJECT).unwrap();
    let lists = w.global_dictionaries().unwrap();
    let eps_path = path_of(&w);
    let phase = sam_commands::activity_code_assignment_command(s.document(), &lists, &eps_path, ids(&["A", "B"]), "PHASE", "P2").unwrap();
    assert!(matches!(&phase, Command::AssignActivityCodeValue { workspace_code: Some(c), .. } if c.scope == Some(CodeScope::Global)));
    assert!(apply(&mut s, phase), "the first PHASE value copies the type: reviewed");
    let area = sam_commands::activity_code_assignment_command(s.document(), &lists, &eps_path, ids(&["A"]), "AREA", "N").unwrap();
    assert!(apply(&mut s, area), "the first AREA value copies the type: reviewed");
    s.save(&mut w).unwrap();
    drop(w);
    (path, s)
}

#[test]
fn an_older_project_opens_and_saves_unchanged() {
    let older = json!({"kind": "sam_project_activity_code_v1", "id": "TRADE", "name": "Trade", "max_length": 8,
        "values": [{"id": "CIV", "name": "CIV", "description": ""}]});
    let read = ActivityCode::read(&older).unwrap();
    assert_eq!(read.scope, None);
    assert_eq!(serde_json::to_value(&read).unwrap(), older);
    // A project with only project codes stores no scope anywhere, saves, reopens and saves again unchanged.
    let (path, w) = workspace("old");
    let s = Session::open(&w, PROJECT).unwrap();
    let state = json!(s.state());
    for row in state["document"]["activity_code_directory"].as_array().unwrap() {
        assert!(row.get("scope").is_none(), "{row}");
    }
    drop(w);
    let mut w = Workspace::open(&path).unwrap();
    let mut again = Session::open(&w, PROJECT).unwrap();
    assert_eq!(json!(again.state()), state);
    let revision = again.revision();
    assert_eq!(again.save(&mut w).unwrap(), revision, "nothing changed, nothing saved");
    // The project's own value still assigns directly (no Review), one activity or several in one step.
    let lists = w.global_dictionaries().unwrap();
    let direct = sam_commands::activity_code_assignment_command(again.document(), &lists, &path_of(&w), ids(&["A", "B"]), "TRADE", "MEC").unwrap();
    assert!(matches!(&direct, Command::AssignActivityCodeValue { workspace_code: None, .. }));
    assert!(!apply(&mut again, direct));
    assert_eq!(
        carried(&again),
        BTreeSet::from([("A".into(), "TRADE".into(), "MEC".into()), ("B".into(), "TRADE".into(), "MEC".into())])
);
    assert!(again.undo(), "one Undo step");
    assert_eq!(json!(again.state()), state);
}

#[test]
fn global_and_eps_values_are_assigned_saved_and_reopened() {
    let (path, s) = assigned("assign");
    let codes = directory(&s);
    assert_eq!(codes["PHASE"].scope, Some(CodeScope::Global));
    assert_eq!(codes["AREA"].scope, Some(CodeScope::Eps { eps_id: "CHILD".into() }));
    assert_eq!(codes["TRADE"].scope, None, "the project's own type keeps no scope");
    assert_eq!(ActivityCode { scope: None, ..codes["PHASE"].clone() }, lists().activity_codes[0].definition, "the copy is the workspace definition");
    let expected: BTreeSet<(String, String, String)> = [
        ("A", "TRADE", "CIV"), ("A", "PHASE", "P2"), ("B", "PHASE", "P2"), ("A", "AREA", "N"),
    ]
.into_iter()
.map(|(a, c, v)| (a.into(), c.into(), v.into()))
.collect();
    assert_eq!(carried(&s), expected);
    let saved = json!(s.state());
    // Reopen: the same state, copies with their scope.
    let mut w = Workspace::open(&path).unwrap();
    let mut reopened = Session::open(&w, PROJECT).unwrap();
    assert_eq!(json!(reopened.state()), saved);
    // A later value of a type the project already holds as the workspace has it applies directly (no Review), and
    // replaces the activity's earlier value of that type.
    let lists = w.global_dictionaries().unwrap();
    let again = sam_commands::activity_code_assignment_command(reopened.document(), &lists, &path_of(&w), ids(&["B"]), "AREA", "S").unwrap();
    assert!(matches!(&again, Command::AssignActivityCodeValue { workspace_code: None, .. }));
    assert!(!apply(&mut reopened, again));
    let replace = sam_commands::activity_code_assignment_command(reopened.document(), &lists, &path_of(&w), ids(&["A", "B"]), "AREA", "S").unwrap();
    assert!(!apply(&mut reopened, replace));
    assert!(carried(&reopened).contains(&("A".into(), "AREA".into(), "S".into())));
    assert!(!carried(&reopened).contains(&("A".into(), "AREA".into(), "N".into())), "one value per type");
    // Assigning what the activities already carry changes nothing and is refused.
    let same = sam_commands::activity_code_assignment_command(reopened.document(), &lists, &path_of(&w), ids(&["A", "B"]), "AREA", "S").unwrap();
    assert!(reopened.execute(same).is_err());
    // Remove takes a value off the activities that carry it, in one step.
    let before = json!(reopened.state());
    reopened.execute(Command::ClearActivityCodeValue { activity_ids: ids(&["A", "B"]), code_id: "PHASE".into(), value_id: Some("P2".into()) }).unwrap();
    assert!(!carried(&reopened).iter().any(|(_, c, _)| c == "PHASE"));
    assert!(reopened.undo());
    assert_eq!(json!(reopened.state()), before);
    assert!(reopened.execute(Command::ClearActivityCodeValue { activity_ids: ids(&["B"]), code_id: "TRADE".into(), value_id: None }).is_err(), "B carries no TRADE value");
    // The workspace changes its type: the next assignment refreshes the copy through Review Changes; a refresh that
    // would drop a value an activity still carries is refused.
    let mut changed = lists.clone();
    changed.activity_codes[0].definition.values.push(value("P3", "P3", None));
    let saved_lists = w.save_global_dictionaries(lists.revision, &changed).unwrap();
    let refresh = sam_commands::activity_code_assignment_command(reopened.document(), &saved_lists, &path_of(&w), ids(&["A"]), "PHASE", "P3").unwrap();
    assert!(matches!(&refresh, Command::AssignActivityCodeValue { workspace_code: Some(_), .. }));
    assert!(apply(&mut reopened, refresh));
    assert!(directory(&reopened)["PHASE"].values.iter().any(|v| v.id == "P3"));
    let mut dropped = saved_lists.clone();
    dropped.activity_codes[0].definition.values.retain(|v| v.id != "P2" && v.id != "P3");
    let shrunk = w.save_global_dictionaries(saved_lists.revision, &dropped).unwrap();
    let refused = sam_commands::activity_code_assignment_command(reopened.document(), &shrunk, &path_of(&w), ids(&["A"]), "PHASE", "P1").unwrap();
    let before = json!(reopened.state());
    assert!(reopened.route_for_review(refused.clone()).is_err() || {
        // Staged for review, the refresh itself refuses when it is applied.
        reopened.execute(refused).is_err()
    });
    assert_eq!(json!(reopened.state()), before);
}

#[test]
fn a_value_of_a_code_type_the_project_cannot_see_is_refused() {
    let (_path, w) = workspace("refuse");
    let s = Session::open(&w, PROJECT).unwrap();
    let lists = w.global_dictionaries().unwrap();
    let eps_path = path_of(&w);
    assert_eq!(eps_path, ids(&["CHILD", "ROOT"]));
    // ZONE belongs to EPS node OTHER, which the project does not sit under.
    let error = sam_commands::activity_code_assignment_command(s.document(), &lists, &eps_path, ids(&["A"]), "ZONE", "Z1").unwrap_err();
    assert!(error.contains("does not sit under"), "{error}");
    // A project outside every EPS branch sees Global types only.
    assert!(sam_commands::activity_code_assignment_command(s.document(), &lists, &[], ids(&["A"]), "AREA", "N").is_err());
    assert!(sam_commands::activity_code_assignment_command(s.document(), &lists, &[], ids(&["A"]), "PHASE", "P1").is_ok());
    // Unknown types and values are refused.
    assert!(sam_commands::activity_code_assignment_command(s.document(), &lists, &eps_path, ids(&["A"]), "NOPE", "X").is_err());
    assert!(sam_commands::activity_code_assignment_command(s.document(), &lists, &eps_path, ids(&["A"]), "PHASE", "P9").is_err());
    // A request carrying a copy is checked against the workspace: another EPS branch, an altered copy and a type the
    // workspace does not list are refused.
    let copy = |i: usize| sam_domain::global_dictionaries::project_copy(&lists.activity_codes[i]);
    assert!(sam_commands::require_workspace_activity_code_copy(&lists, &eps_path, &copy(0)).is_ok());
    assert!(sam_commands::require_workspace_activity_code_copy(&lists, &eps_path, &copy(2)).is_err());
    let mut altered = copy(1);
    altered.values.push(value("W", "West", None));
    assert!(sam_commands::require_workspace_activity_code_copy(&lists, &eps_path, &altered).is_err());
    assert!(sam_commands::require_workspace_activity_code_copy(&lists, &eps_path, &code("LOCAL", "Local", vec![])).is_err());
    let request = sam_commands::activity_code_definitions::Request {
        expected_revision: s.revision(),
        changes: vec![sam_commands::activity_code_definitions::Change::AssignActivityCodeValue {
            activity_ids: ids(&["A"]),
            code_id: "ZONE".into(),
            value_id: "Z1".into(),
            workspace_code: Some(copy(2)),
        }],
    };
    assert!(request.require_workspace_codes(&lists, &eps_path).is_err());
    // The shared server takes Global and EPS types from its company codes: a workspace copy is refused there.
    let current = sam_commands::lan::ProjectRevision { revision: s.revision(), state: s.state().clone() };
    assert!(sam_commands::activity_code_definitions::stage_with_verified_company_sources(current, &request).is_err());
    // The command itself refuses a copy without a Global or EPS scope (a project type is not copied this way).
    let mut doc = s.document().clone();
    let mut unscoped = Session::new(doc.clone()).unwrap();
    assert!(unscoped
.execute(Command::AssignActivityCodeValue { activity_ids: ids(&["A"]), code_id: "LOCAL".into(), value_id: "V".into(), workspace_code: Some(code("LOCAL", "Local", vec![value("V", "V", None)])) })
.is_err());
    doc.activity_code_assignments.clear();
    assert!(Session::new(doc).unwrap().execute(Command::AssignActivityCodeValue { activity_ids: vec![], code_id: "TRADE".into(), value_id: "CIV".into(), workspace_code: None }).is_err(), "no activity");
}

/// One XER table's field names and rows.
fn table(xer: &str, name: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let mut lines = xer.lines().skip_while(|l| *l != format!("%T\t{name}"));
    lines.next().unwrap_or_else(|| panic!("table {name} present"));
    let fields = lines.next().unwrap().split('\t').skip(1).map(str::to_owned).collect();
    let rows = lines.take_while(|l| l.starts_with("%R")).map(|l| l.split('\t').skip(1).map(str::to_owned).collect()).collect();
    (fields, rows)
}

fn cell<'a>(fields: &[String], row: &'a [String], name: &str) -> &'a str {
    &row[fields.iter().position(|f| f == name).unwrap_or_else(|| panic!("no column {name}: {fields:?}"))]
}

/// (code type name, scope cell, proj_id cell) of each ACTVTYPE row.
fn types(xer: &str) -> BTreeSet<(String, String, String)> {
    let (f, rows) = table(xer, "ACTVTYPE");
    rows.iter().map(|r| (cell(&f, r, "actv_code_type").to_owned(), cell(&f, r, "actv_code_type_scope").to_owned(), cell(&f, r, "proj_id").to_owned())).collect()
}

/// (activity, code type name, value short name, scope) of every retained assignment of a SAM project read from a file.
fn retained(doc: &sam_domain::workspace::ProjectDocument) -> BTreeSet<(String, String, String, String)> {
    let source = doc.source_xer.as_ref().expect("an imported project keeps its file");
    let links = sam_exchange::source_activity_code_definitions::read_links(source, PROJECT).unwrap();
    let xer = XerDocument::parse_as_compat_loads(source.bytes.clone(), TextEncoding::parse(&source.encoding).unwrap()).unwrap().0;
    let type_names: BTreeMap<String, String> = {
        let t = xer.table("ACTVTYPE").unwrap();
        let (id, name) = (t.field("actv_code_type_id").unwrap(), t.field("actv_code_type").unwrap());
        t.rows.iter().map(|r| (r[id].clone(), r[name].clone())).collect()
    };
    let values: BTreeMap<&str, &sam_exchange::source_activity_code_definitions::RetainedValue> =
        links.values.iter().map(|v| (v.source_value_id.as_str(), v)).collect();
    links
.assignments
.iter()
.map(|a| {
            let v = values[a.source_value_id.as_str()];
            (a.source_activity_id.clone(), type_names[&a.source_code_type_id].clone(), v.short_name.clone(), v.source_scope.clone())
        })
.collect()
}

#[test]
fn xer_and_compat_xml_carry_global_and_eps_codes_both_ways() {
    let (_path, s) = assigned("files");
    let doc = s.document().clone();
    let text = String::from_utf8(sam_exchange::project_export::export(&doc, "2026-03-02", "USD").unwrap().bytes).unwrap();
    // ACTVTYPE: the Global copy without a project, the EPS copy with its node's number (CHILD is not a number, so
    // the first free one from 9001), the project's own type with the project.
    assert_eq!(
        types(&text),
        BTreeSet::from([
            ("Area".into(), "AS_EPS".into(), "9001".into()),
            ("Phase".into(), "AS_Global".into(), String::new()),
            ("Trade".into(), "AS_Project".into(), "1000".into()),
        ])
);
    let (f, rows) = table(&text, "TASKACTV");
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|r| cell(&f, r, "proj_id") == "1000"), "TASKACTV names the activity's project");
    let expected: BTreeSet<(String, String, String, String)> = [
        ("A", "Trade", "CIV", "AS_Project"), ("A", "Phase", "P2", "AS_Global"), ("B", "Phase", "P2", "AS_Global"), ("A", "Area", "North", "AS_EPS"),
    ]
.into_iter()
.map(|(a, t, v, sc)| (a.into(), t.into(), v.into(), sc.into()))
.collect();
    // XER back: SAM's import keeps every assignment with its type's scope.
    let ctx = ImportContext::from_settings(&doc.settings);
    let back = project_import::preview_source(text.as_bytes().to_vec(), TextEncoding::Windows1252, ctx.clone()).unwrap();
    assert_eq!(retained(&back.document), expected);
    let definitions = sam_exchange::source_activity_code_definitions::read(back.document.source_xer.as_ref().unwrap(), PROJECT).unwrap();
    assert!(definitions.eps_definitions.iter().any(|d| d.definition.name == "Area" && d.source_eps_node.as_deref() == Some("9001")));
    // An older version's XER writes the same code tables.
    let older = sam_exchange::xer_version::convert(&text, "15.2", "2026-03-02").unwrap();
    assert_eq!(types(&older), types(&text));
    assert_eq!(table(&older, "TASKACTV").1, rows);
    // XML: Global and EPS types and values at the top of the file, the project's type in the Project, each
    // activity's Code children; SAM's XML import reads them back the same.
    let xer = XerDocument::parse_as_compat_loads(text.as_bytes().to_vec(), TextEncoding::Windows1252).unwrap().0;
    let xml = sam_exchange::compat_xml::from_xer(&xer, PROJECT).unwrap();
    assert!(!xml.not_written.iter().any(|n| n.starts_with("ACTV") || n.starts_with("TASKACTV")), "{:?}", xml.not_written);
    let xml_text = String::from_utf8(xml.bytes.clone()).unwrap();
    for element in ["<Scope>Global</Scope>", "<Scope>EPS</Scope>", "<Scope>Project</Scope>", "<EPSObjectId>9001</EPSObjectId>", "<CodeValue>P2</CodeValue>", "<TypeObjectId>"] {
        assert!(xml_text.contains(element), "{element} missing");
    }
    // Depth 1 (two spaces) is the top of the file, depth 2 inside the Project.
    let project = xml_text.find("\r\n  <Project>").expect("the Project element");
    assert!(xml_text.find("\r\n  <ActivityCodeType>").unwrap() < project, "Global and EPS types precede the Project");
    assert!(xml_text.find("\r\n    <ActivityCodeType>").unwrap() > project, "the project's own type is in the Project");
    let back_xml = sam_exchange::xml_import::preview(xml.bytes.clone(), ctx.clone()).unwrap();
    assert_eq!(retained(&back_xml.document), expected);
    // The 22.12 release's namespace keeps the same elements.
    let (written, _) = sam_exchange::compat_xml::for_release(xml, Some(sam_domain::compat_version::Release::new(22, 12)));
    let older_xml = String::from_utf8(written.bytes.clone()).unwrap();
    assert!(older_xml.contains("/V22.12/API/") && older_xml.contains("<Scope>Global</Scope>"));
    assert_eq!(retained(&sam_exchange::xml_import::preview(written.bytes, ctx).unwrap().document), expected);
}

#[test]
fn eps_numbers_keep_compat_numbers_and_number_the_rest_from_9001() {
    // An EPS node SAM keeps under the standard number keeps it; another takes the next free number from 9001.
    let doc_free = |ids: &[&str]| -> Vec<(String, String)> {
        let mut s = created();
        let mut lists = GlobalDictionaries::default();
        for (i, eps) in ids.iter().enumerate() {
            lists.activity_codes.push(GlobalActivityCode { scope: CodeScope::Eps { eps_id: (*eps).into() }, definition: code(&format!("E{i}"), &format!("Eps {i}"), vec![value("V", "V", None)]) });
        }
        for c in &lists.activity_codes {
            s.execute(Command::SaveActivityCodeDirectoryEntry { code: sam_domain::global_dictionaries::project_copy(c), replace: false }).unwrap();
        }
        let text = String::from_utf8(sam_exchange::project_export::export(s.document(), "2026-03-02", "USD").unwrap().bytes).unwrap();
        let (f, rows) = table(&text, "ACTVTYPE");
        rows.iter()
.filter(|r| cell(&f, r, "actv_code_type_scope") == "AS_EPS")
.map(|r| (cell(&f, r, "actv_code_type").to_owned(), cell(&f, r, "proj_id").to_owned()))
.collect()
    };
    assert_eq!(
        doc_free(&["4567", "BUILD", "9001"]),
        vec![("Eps 0".into(), "4567".into()), ("Eps 1".into(), "9002".into()), ("Eps 2".into(), "9001".into())]
);
}
