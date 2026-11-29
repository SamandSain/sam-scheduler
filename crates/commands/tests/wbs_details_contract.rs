//! Dates box) through the command, the reviewed WBS route, WBS code changes, deletes and XER exchange both ways,
//! including a project that keeps its file. Written for the end-of-build test run (not run when written).
use sam_commands::{
    Command, Session,
    lan::ProjectRevision,
    new_document,
    reviewed_families::{self, Family, Owner},
    wbs::{self, Change, Request},
};
use sam_domain::wbs_details::{WbsDetails, WbsStatus};
use sam_exchange::{
    TextEncoding,
    project_import::{self, ImportContext},
};
use std::collections::BTreeMap;

fn session() -> Session {
    let mut s = Session::new(new_document("WD", "Details", "2026-03-02 08:00").unwrap()).unwrap();
    for (id, parent) in [("A", "ROOT"), ("A1", "A"), ("B", "ROOT")] {
        s.execute(Command::AddWbs { id: id.into(), name: format!("Name {id}"), parent: parent.into() }).unwrap();
    }
    s.execute(Command::UpsertActivity { previous_id: None, id: "T1".into(), name: "Task".into(), wbs: "A".into(), duration_hours: 8 })
.unwrap();
    s
}

fn details(status: WbsStatus, start: Option<&str>, finish: Option<&str>) -> WbsDetails {
    WbsDetails { status, anticipated_start: start.map(str::to_owned), anticipated_finish: finish.map(str::to_owned) }
}

fn set(id: &str, d: WbsDetails) -> Command {
    Command::SetWbsDetails { id: id.into(), details: d }
}

fn json(s: &Session) -> String {
    serde_json::to_string(s.document()).unwrap()
}

/// One XER table's field names and rows.
fn table(xer: &str, name: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let mut lines = xer.lines().skip_while(|l| *l != format!("%T\t{name}"));
    lines.next().expect("table present");
    let fields = lines.next().unwrap().split('\t').skip(1).map(str::to_owned).collect();
    let rows = lines.take_while(|l| l.starts_with("%R")).map(|l| l.split('\t').skip(1).map(str::to_owned).collect()).collect();
    (fields, rows)
}

#[test]
fn set_changes_one_element_defaults_store_nothing_and_undo_restores() {
    let mut s = session();
    assert!(s.document().wbs_details.is_none(), "a new project holds no WBS details");
    s.execute(set("A", details(WbsStatus::Planned, Some("2026-04-01 08:00"), Some("2026-06-30 17:00")))).unwrap();
    assert_eq!(sam_domain::wbs_details::of(s.document(), "A").status, WbsStatus::Planned);
    assert_eq!(sam_domain::wbs_details::of(s.document(), "B"), WbsDetails::default());
    let before = json(&s);
    for refused in [
        set("NOPE", details(WbsStatus::Inactive, None, None)),
        set("A", details(WbsStatus::Active, Some("2026-02-30 08:00"), None)),
        set("A", details(WbsStatus::Active, Some("2026-04-01"), None)),
        // The project's own element takes the project's Status.
        set("ROOT", details(WbsStatus::WhatIf, None, None)),
    ] {
        assert!(s.execute(refused).is_err());
    }
    assert_eq!(json(&s), before, "a refused change writes nothing");
    // The project's element keeps its anticipated dates.
    s.execute(set("ROOT", details(WbsStatus::Active, Some("2026-03-02 08:00"), None))).unwrap();
    // Back to the standard new-element values: the entry goes, the map stays (SAM's own values from here on).
    s.execute(set("A", WbsDetails::default())).unwrap();
    assert!(!s.document().wbs_details.as_ref().unwrap().contains_key("A"));
    assert!(s.undo());
    assert_eq!(sam_domain::wbs_details::of(s.document(), "A").anticipated_finish.as_deref(), Some("2026-06-30 17:00"));
}

#[test]
fn the_details_follow_a_wbs_code_change_and_go_with_a_deleted_element() {
    let mut s = session();
    s.execute(set("A1", details(WbsStatus::Inactive, None, Some("2026-05-01 17:00")))).unwrap();
    s.execute(set("B", details(WbsStatus::WhatIf, None, None))).unwrap();
    s.execute(Command::RenameWbsCode { id: "A1".into(), new_id: "A2".into() }).unwrap();
    let map = s.document().wbs_details.clone().unwrap();
    assert!(!map.contains_key("A1"));
    assert_eq!(map["A2"].status, WbsStatus::Inactive);
    s.execute(Command::DeleteWbs { id: "B".into() }).unwrap();
    assert!(!s.document().wbs_details.as_ref().unwrap().contains_key("B"));
    // Merging an element into its parent drops its values; the parent keeps its own.
    s.execute(Command::MergeWbs { id: "A2".into() }).unwrap();
    assert!(!s.document().wbs_details.as_ref().unwrap().contains_key("A2"));
}

#[test]
fn the_details_are_the_wbs_familys_and_go_through_the_reviewed_wbs_route() {
    let base = session();
    assert!(reviewed_families::root_inventory(base.document())
.iter()
.any(|(name, owner)| *name == "wbs_details" && matches!(owner, Owner::Family(Family::Wbs))));
    let current = ProjectRevision { revision: 4, state: base.state().clone() };
    let request = Request {
        expected_revision: 4,
        schedule: false,
        changes: vec![Change::SetWbsDetails { id: "A".into(), details: details(WbsStatus::Planned, None, None) }],
    };
    let staged = wbs::stage(current.clone(), &request).unwrap();
    assert_eq!(sam_domain::wbs_details::of(staged.document(), "A").status, WbsStatus::Planned);
    let stale = Request { expected_revision: 3, ..request };
    assert!(wbs::stage(current, &stale).is_err());
    let parsed: Request = serde_json::from_str(
        r#"{"expected_revision":4,"changes":[{"command":"set_wbs_details","id":"B","details":{"status":"what_if","anticipated_start":"2026-03-09 08:00"}}]}"#,
)
.unwrap();
    assert!(matches!(&parsed.changes[0], Change::SetWbsDetails { id, details } if id == "B" && details.status == WbsStatus::WhatIf));
}

#[test]
fn native_xer_writes_status_codes_and_anticipated_columns_and_reads_them_back() {
    // Without anticipated dates PROJWBS keeps its earlier columns; every element is WS_Open.
    let plain = sam_exchange::project_export::export(session().document(), "2026-03-02", "CAD").unwrap();
    let plain = String::from_utf8(plain.bytes).unwrap();
    let (pf, pr) = table(&plain, "PROJWBS");
    assert!(!pf.iter().any(|f| f == "anticip_start_date"));
    let status = pf.iter().position(|f| f == "status_code").unwrap();
    let flag = pf.iter().position(|f| f == "proj_node_flag").unwrap();
    assert!(pr.iter().filter(|r| r[flag] == "N").all(|r| r[status] == "WS_Open"));

    let mut s = session();
    s.execute(set("A", details(WbsStatus::Planned, Some("2026-04-01 08:00"), Some("2026-06-30 17:00")))).unwrap();
    s.execute(set("A1", details(WbsStatus::Inactive, None, None))).unwrap();
    s.execute(set("B", details(WbsStatus::WhatIf, None, None))).unwrap();
    s.execute(set("ROOT", details(WbsStatus::Active, None, Some("2026-12-18 17:00")))).unwrap();
    let e = sam_exchange::project_export::export(s.document(), "2026-03-02", "CAD").unwrap();
    let text = String::from_utf8(e.bytes.clone()).unwrap();
    let (wf, wr) = table(&text, "PROJWBS");
    let col = |n: &str| wf.iter().position(|f| f == n).unwrap();
    assert_eq!(col("anticip_start_date"), col("parent_wbs_id") + 1, "The standard column place: after parent_wbs_id");
    assert_eq!(col("anticip_end_date"), col("anticip_start_date") + 1);
    let by_code: BTreeMap<_, _> = wr.iter().map(|r| (r[col("wbs_short_name")].clone(), r.clone())).collect();
    assert_eq!(by_code["A"][col("status_code")], "WS_Planned");
    assert_eq!(by_code["A1"][col("status_code")], "WS_Close");
    assert_eq!(by_code["B"][col("status_code")], "WS_Whatif");
    assert_eq!((by_code["A"][col("anticip_start_date")].as_str(), by_code["A"][col("anticip_end_date")].as_str()), ("2026-04-01 08:00", "2026-06-30 17:00"));
    let root = wr.iter().find(|r| r[col("proj_node_flag")] == "Y").unwrap();
    assert_eq!(root[col("anticip_end_date")], "2026-12-18 17:00");

    let back = project_import::preview_source(e.bytes, TextEncoding::Windows1252, ImportContext::from_settings(&s.document().settings)).unwrap();
    // r19: the root element reads back under the project node's code (the project ID), not under the name the document gave it.
    let root_back = back.document.input.wbs.iter().find(|w| w.parent.is_none()).unwrap().id.clone();
    let mut want = s.document().wbs_details.clone();
    if let Some(details) = want.as_mut() {
        if let Some(root) = details.remove("ROOT") {
            details.insert(root_back, root);
        }
    }
    assert_eq!(back.document.wbs_details, want);
}

#[test]
fn an_unreadable_status_or_date_is_named_and_kept_in_the_source() {
    let mut s = session();
    s.execute(set("A", details(WbsStatus::Planned, Some("2026-04-01 08:00"), None))).unwrap();
    let e = sam_exchange::project_export::export(s.document(), "2026-03-02", "CAD").unwrap();
    let text = String::from_utf8(e.bytes).unwrap().replace("WS_Planned", "WS_Someday").replace("2026-04-01 08:00", "01/04/2026");
    let preview = project_import::preview_source(text.into_bytes(), TextEncoding::Windows1252, ImportContext::from_settings(&s.document().settings)).unwrap();
    assert!(preview.document.wbs_details.is_none(), "nothing readable differs from the defaults");
    assert!(preview.report.notes.iter().any(|n| n.contains("WBS A") && n.contains("WS_Someday")), "{:?}", preview.report.notes);
    assert!(preview.report.notes.iter().any(|n| n.contains("WBS A") && n.contains("anticip_start_date")), "{:?}", preview.report.notes);
}

#[test]
fn a_project_that_keeps_its_compat_file_writes_a_change_into_the_files_row_and_an_older_import_keeps_the_files_values() {
    let mut s = session();
    s.execute(set("A", details(WbsStatus::Planned, Some("2026-04-01 08:00"), None))).unwrap();
    let e = sam_exchange::project_export::export(s.document(), "2026-03-02", "CAD").unwrap();
    let preview = project_import::preview(e.bytes, TextEncoding::Windows1252, ImportContext::from_settings(&s.document().settings)).unwrap();
    let imported = preview.document.clone();
    assert_eq!(sam_domain::wbs_details::of(&imported, "A").status, WbsStatus::Planned);

    // An edit on the imported project is written into the file's PROJWBS row; the other rows keep their cells.
    let mut edited = Session::new(imported.clone()).unwrap();
    edited.execute(set("B", details(WbsStatus::Inactive, None, Some("2026-09-30 17:00")))).unwrap();
    let out = sam_exchange::source_schedule::export(edited.document(), None).unwrap();
    let text = String::from_utf8(out.bytes).unwrap();
    let (wf, wr) = table(&text, "PROJWBS");
    let col = |n: &str| wf.iter().position(|f| f == n).unwrap();
    let row = |code: &str| wr.iter().find(|r| r[col("wbs_short_name")] == code).unwrap().clone();
    assert_eq!(row("B")[col("status_code")], "WS_Close");
    assert_eq!(row("B")[col("anticip_end_date")], "2026-09-30 17:00");
    assert_eq!(row("A")[col("status_code")], "WS_Planned");
    assert_eq!(row("A")[col("anticip_start_date")], "2026-04-01 08:00");

    let mut older = imported.clone();
    older.wbs_details = None;
    let out = sam_exchange::source_schedule::export(&older, None).unwrap();
    let text = String::from_utf8(out.bytes).unwrap();
    let (wf, wr) = table(&text, "PROJWBS");
    let col = |n: &str| wf.iter().position(|f| f == n).unwrap();
    let a = wr.iter().find(|r| r[col("wbs_short_name")] == "A").unwrap();
    assert_eq!((a[col("status_code")].as_str(), a[col("anticip_start_date")].as_str()), ("WS_Planned", "2026-04-01 08:00"));
    // Its first change reads the file's values first, so the elements it does not name keep theirs.
    let mut first = Session::new(older).unwrap();
    first.execute(set("B", details(WbsStatus::WhatIf, None, None))).unwrap();
    assert_eq!(sam_domain::wbs_details::of(first.document(), "A").status, WbsStatus::Planned);
    assert_eq!(sam_domain::wbs_details::of(first.document(), "B").status, WbsStatus::WhatIf);
}

#[test]
fn the_project_status_codes_are_the_same_table_as_the_wbs_codes() {
    for status in WbsStatus::ALL {
        assert_eq!(WbsStatus::from_xer_code(status.xer_code()), Some(status));
    }
    assert_eq!(WbsStatus::from_xer_code("WS_Inactive"), Some(WbsStatus::Inactive));
    assert_eq!(WbsStatus::from_xer_code("WS_What-If"), Some(WbsStatus::WhatIf));
}
