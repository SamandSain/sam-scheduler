//! that follow (links to its activities, other projects' files naming it), and Admin Preferences, ID Lengths.
//!
//! The 25.12 release help: "General tab - Project Details"
//! ("You can type a new unique ID"), "General tab - WBS Details" ("You can type a new code"); links records by
//! internal key, so a new ID shows everywhere at once and an export writes it. "Define maximum ID lengths": "If you
//! change the maximum number of characters in a code length, your change only applies when you add new codes or edit
//! existing codes"; "ID Lengths tab - Admin Preferences dialog box": Project, WBS Code, Resource, Activity, Cost
//! Account and Role IDs, 1 to 40 characters (the standard defaults are 20).
//!
//! Every test runs on a stored standalone workspace, as the desktop opens it. The original file stays byte for byte.
use sam_commands::{Command, ReviewRoute, Session, lan, new_document};
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_exchange::{TextEncoding, XerDocument};
use sam_storage::Workspace;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn folder(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("projid2-{label}-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn context() -> sam_exchange::project_import::ImportContext {
    serde_json::from_value(json!({
        "automatic_scheduling": false, "level_during_scheduling": false,
        "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true
    }))
.unwrap()
}

/// Import every project of `bytes` into a new workspace in `dir`, as File > Import does.
fn import(dir: &Path, bytes: &[u8]) -> Workspace {
    let file = dir.join("input.xer");
    std::fs::write(&file, bytes).unwrap();
    let previews = sam_commands::preview_workspace_xer(&file, TextEncoding::Windows1252, context()).unwrap();
    let mut store = Workspace::create(&dir.join("workspace.db")).unwrap();
    sam_commands::import_workspace_projects(&mut store, previews.into_iter().map(|p| p.document).collect()).unwrap();
    store
}

/// A single-project file: SAM's own XER of a native project (WBS ZONE under the project, A100 -> B200).
fn single_project(id: &str) -> Vec<u8> {
    let mut s = Session::new(new_document(id, "Plant", "2170-02-05 08:00").unwrap()).unwrap();
    for v in [
        json!({"command":"add_wbs","id":"ZONE","name":"Zone one","parent":"ROOT"}),
        json!({"command":"upsert_activity","previous_id":null,"id":"A100","name":"Pour footings","wbs":"ZONE","duration_hours":8}),
        json!({"command":"upsert_activity","previous_id":null,"id":"B200","name":"Frame walls","wbs":"ZONE","duration_hours":16}),
        json!({"command":"link","predecessor":"A100","successor":"B200"}),
    ] {
        reviewed_seed::run(&mut s, v);
    }
    sam_exchange::project_export::export(s.document(), "2170-02-05", "USD").unwrap().bytes
}

fn table(out: &mut String, name: &str, fields: &str, rows: &[Vec<&str>]) {
    out.push_str(&format!("%T\t{name}\r\n%F\t{}\r\n", fields.split_whitespace().collect::<Vec<_>>().join("\t")));
    for row in rows {
        out.push_str(&format!("%R\t{}\r\n", row.join("\t")));
    }
}

/// A two-project file (the standard columns): PA (A100 -> A110) and PB (B100), with a relationship from PA's A110 to
/// PB's B100 that only the file holds.
fn two_projects() -> Vec<u8> {
    const CALENDAR: &str = "clndr_id default_flag clndr_name proj_id base_clndr_id last_chng_date clndr_type day_hr_cnt week_hr_cnt month_hr_cnt year_hr_cnt rsrc_private clndr_data";
    const PROJECT: &str = "proj_id fy_start_month_num allow_complete_flag project_flag rsrc_self_add_flag allow_neg_act_flag proj_short_name clndr_id plan_start_date plan_end_date scd_end_date last_recalc_date critical_path_type critical_drtn_hr_cnt def_duration_type def_task_type def_complete_pct_type task_code_base task_code_step task_code_prefix task_code_prefix_flag sum_base_proj_id add_act_remain_flag act_this_per_link_flag def_rate_type def_qty_type cost_qty_recalc_flag rsrc_multi_assign_flag";
    const SCHEDOPTIONS: &str = "schedoptions_id proj_id sched_outer_depend_type sched_open_critical_flag sched_use_expect_end_flag sched_retained_logic sched_progress_override sched_lag_early_start_flag sched_use_project_end_date_for_float sched_float_type sched_calendar_on_relationship_lag enable_multiple_longest_path_calc sched_setplantoforecast level_all_rsrc_flag level_within_float_flag level_keep_sched_date_flag level_over_alloc_pct";
    const PROJWBS: &str = "wbs_id proj_id obs_id seq_num est_wt proj_node_flag sum_data_flag status_code wbs_short_name wbs_name parent_wbs_id";
    const TASK: &str = "task_id proj_id wbs_id clndr_id phys_complete_pct rev_fdbk_flag est_wt lock_plan_flag auto_compute_act_flag complete_pct_type task_type duration_type status_code task_code task_name rsrc_id remain_drtn_hr_cnt act_work_qty remain_work_qty target_work_qty target_drtn_hr_cnt target_equip_qty act_equip_qty remain_equip_qty cstr_date act_start_date act_end_date expect_end_date cstr_type priority_type review_type";
    const TASKPRED: &str = "task_pred_id task_id pred_task_id proj_id pred_proj_id pred_type lag_hr_cnt";
    let day = |d: u8| format!("(0||{d}()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))");
    let calendar = format!("(0||CalendarData()((0||DaysOfWeek()({}))(0||Exceptions()())))", (1..=7).map(day).collect::<String>());
    let project = |id: &'static str, code: &'static str| -> Vec<&'static str> {
        vec![id, "1", "Y", "Y", "Y", "N", code, "100", "2171-01-05 08:00", "", "", "2171-01-05 08:00", "CT_TotFloat", "0",
            "DT_FixedDUR2", "TT_Task", "CP_Drtn", "1000", "10", "A", "Y", "", "N", "Y", "COST_PER_QTY", "QT_Hour", "N", "Y"]
    };
    let options = |row: &'static str, id: &'static str| -> Vec<&'static str> {
        vec![row, id, "SD_Both", "N", "N", "Y", "N", "Y", "Y", "FT_FF", "rcal_Predecessor", "N", "N", "Y", "N", "Y", "25"]
    };
    let task = |id: &'static str, project: &'static str, wbs: &'static str, code: &'static str| -> Vec<&'static str> {
        vec![id, project, wbs, "100", "0", "N", "1", "N", "N", "CP_Drtn", "TT_Task", "DT_FixedDUR2", "TK_NotStart", code, "Activity",
            "", "8", "0", "0", "0", "8", "0", "0", "0", "", "", "", "", "", "PT_Normal", "RV_OK"]
    };
    let mut x = String::from("ERMHDR\t22.12\t2171-01-04\tProject\tadmin\tSynthetic\tdbxDatabaseNoName\tProject Management\tUSD\r\n");
    table(&mut x, "CURRTYPE", "curr_id decimal_digit_cnt curr_symbol decimal_symbol digit_group_symbol pos_curr_fmt_type neg_curr_fmt_type curr_type curr_short_name group_digit_cnt base_exch_rate",
        &[vec!["1", "2", "$", ".", ",", "#1.1", "(#1.1)", "US Dollar", "USD", "3", "1"]]);
    table(&mut x, "CALENDAR", CALENDAR, &[vec!["100", "N", "7 days", "", "", "2171-01-01 00:00", "CA_Base", "8", "56", "240", "2920", "N", &calendar]]);
    table(&mut x, "PROJECT", PROJECT, &[project("1000", "PA"), project("2000", "PB")]);
    table(&mut x, "SCHEDOPTIONS", SCHEDOPTIONS, &[options("1", "1000"), options("2", "2000")]);
    table(&mut x, "PROJWBS", PROJWBS, &[
        vec!["200", "1000", "", "0", "1", "Y", "N", "WS_Open", "PA", "Project A", ""],
        vec!["201", "1000", "", "1", "1", "N", "N", "WS_Open", "ZA", "Zone A", "200"],
        vec!["300", "2000", "", "0", "1", "Y", "N", "WS_Open", "PB", "Project B", ""],
        vec!["301", "2000", "", "1", "1", "N", "N", "WS_Open", "ZB", "Zone B", "300"],
    ]);
    table(&mut x, "TASK", TASK, &[task("1000", "1000", "201", "A100"), task("1001", "1000", "201", "A110"), task("2000", "2000", "301", "B100")]);
    table(&mut x, "TASKPRED", TASKPRED, &[
        vec!["5000", "1001", "1000", "1000", "1000", "PR_FS", "0"],
        vec!["5001", "2000", "1001", "2000", "1000", "PR_FS", "0"],
    ]);
    x.push_str("%E\r\n");
    x.into_bytes()
}

/// Review Changes, then Confirm, for a new Project ID.
fn rename(w: &mut Workspace, s: &mut Session, new_id: &str) -> Result<i64, String> {
    let ReviewRoute::Review(preview) = s.route_for_review(Command::RenameProject { new_id: new_id.into() })? else {
        return Err("a new Project ID is always reviewed".into());
    };
    assert!(preview.lines().iter().any(|l| l.subject == "Project" && l.field == "Project ID" && l.after == new_id), "{:?}", preview.lines());
    s.commit_project_rename_preview(w, preview)
}

/// Review Changes, then Confirm, for any other reviewed change.
fn reviewed(s: &mut Session, command: Command) -> Result<(), String> {
    match s.route_for_review(command.clone())? {
        ReviewRoute::Review(preview) => s.apply_review_preview(preview),
        ReviewRoute::Direct => s.execute(command),
    }
}

fn original(s: &Session) -> Vec<u8> {
    let doc = s.document();
    doc.original_source_xer.as_ref().or(doc.source_xer.as_ref()).unwrap().bytes.clone()
}

fn exported(s: &Session, path: &Path) -> XerDocument {
    let _ = std::fs::remove_file(path);
    s.export_xer(path, "2171-01-05", "USD").unwrap();
    XerDocument::parse(std::fs::read(path).unwrap(), TextEncoding::Windows1252).unwrap()
}

/// The named column of a table, keyed by another column.
fn column(x: &XerDocument, name: &str, key: &str, field: &str) -> BTreeMap<String, String> {
    let t = x.table(name).unwrap();
    let (k, f) = (t.field(key).unwrap(), t.field(field).unwrap());
    t.rows.iter().map(|r| (r[k].clone(), r[f].clone())).collect()
}

#[test]
fn a_new_project_id_on_an_imported_project_keeps_its_file_and_every_export_writes_the_new_id() {
    let dir = folder("single");
    let bytes = single_project("IMP-A");
    let mut w = import(&dir, &bytes);
    let mut s = Session::open(&w, "IMP-A").unwrap();
    assert_eq!(original(&s), bytes);
    let ReviewRoute::Review(preview) = s.route_for_review(Command::RenameProject { new_id: "IMP B".into() }).unwrap() else { panic!() };
    // The file is reviewed in words, not as bytes.
    assert!(preview.lines().iter().any(|l| l.subject == "Original source file"), "{:?}", preview.lines());
    assert!(preview.lines().iter().all(|l| !l.subject.contains("source xer")), "{:?}", preview.lines());
    s.commit_project_rename_preview(&mut w, preview).unwrap();
    let s = Session::open(&w, "IMP B").unwrap();
    let doc = s.document();
    assert_eq!(original(&s), bytes, "the original source file is kept byte for byte");
    assert_eq!(doc.source_project_ids, BTreeMap::from([("IMP-A".to_owned(), "IMP B".to_owned())]));
    assert!(doc.input.wbs.iter().any(|w| w.parent.is_none() && w.id == "IMP B"), "the project's own WBS node follows");
    // XER: the project's record and its WBS node name the new ID; its numeric ID and every other record stay.
    let before = XerDocument::parse(bytes.clone(), TextEncoding::Windows1252).unwrap();
    let after = exported(&s, &dir.join("renamed.xer"));
    assert_eq!(column(&after, "PROJECT", "proj_id", "proj_short_name"), column(&before, "PROJECT", "proj_id", "proj_short_name").into_keys().map(|id| (id, "IMP B".to_owned())).collect());
    let root = column(&after, "PROJWBS", "proj_node_flag", "wbs_short_name");
    assert_eq!(root["Y"], "IMP B");
    assert_eq!(column(&after, "TASK", "task_id", "task_code"), column(&before, "TASK", "task_id", "task_code"));
    // The names-only and source-edits write-backs of the file write it too.
    for path in [dir.join("names.xer"), dir.join("edits.xer")] {
        if path.ends_with("names.xer") { s.export_xer_names(&path).unwrap(); } else { s.export_xer_source_edits(&path).unwrap(); }
        let x = XerDocument::parse(std::fs::read(&path).unwrap(), TextEncoding::Windows1252).unwrap();
        assert!(column(&x, "PROJECT", "proj_id", "proj_short_name").values().all(|code| code == "IMP B"), "{}", path.display());
    }
    // XML names it.
    let xml = String::from_utf8(s.export_xml_bytes().unwrap().bytes).unwrap();
    assert!(xml.contains("<Id>IMP B</Id>") && !xml.contains("<Id>IMP-A</Id>"));
    // Export Original Source returns the file as imported.
    let kept = dir.join("original.xer");
    s.export_original_xer(&kept).unwrap();
    assert_eq!(std::fs::read(&kept).unwrap(), bytes);
    // Changing it back restores the project as imported: no remembered file ID, the original file.
    let mut s = Session::open(&w, "IMP B").unwrap();
    rename(&mut w, &mut s, "IMP-A").unwrap();
    let s = Session::open(&w, "IMP-A").unwrap();
    assert!(s.document().source_project_ids.is_empty());
    assert_eq!(original(&s), bytes);
    let back = exported(&s, &dir.join("back.xer"));
    assert!(column(&back, "PROJECT", "proj_id", "proj_short_name").values().all(|code| code == "IMP-A"));
}

/// A project whose WBS codes repeat (1 with 1 under it, 2 with 1 under it), as most numbered ones do.
fn numbered(id: &str) -> Session {
    let mut s = Session::new(new_document(id, "Plant", "2170-02-05 08:00").unwrap()).unwrap();
    for (wbs, parent) in [("ROOT.1", "ROOT"), ("ROOT.1.1", "ROOT.1"), ("ROOT.2", "ROOT"), ("ROOT.2.1", "ROOT.2")] {
        reviewed_seed::run(&mut s, json!({"command":"add_wbs","id":wbs,"name":format!("Part {wbs}"),"parent":parent}));
    }
    for (activity, wbs) in [("A100", "ROOT.1.1"), ("B200", "ROOT.2.1")] {
        reviewed_seed::run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":activity,"name":"Work","wbs":wbs,"duration_hours":8}));
    }
    s
}

/// 0.5.4's trial on a clean Windows: a Microsoft Project file added as a copy showed its WBS as S27-01-1.S27-01.1.S27-01.1.1.
#[test]
fn a_new_project_id_leaves_repeated_wbs_codes_as_the_file_has_them() {
    let dir = folder("repeats");
    let bytes = sam_exchange::project_export::export(numbered("IMP-A").document(), "2170-02-05", "USD").unwrap().bytes;
    let codes = |x: &XerDocument| column(x, "PROJWBS", "wbs_name", "wbs_short_name");
    let mut expected = codes(&XerDocument::parse(bytes.clone(), TextEncoding::Windows1252).unwrap());
    assert_eq!(expected.values().map(String::as_str).collect::<Vec<_>>(), ["1", "1", "2", "1", "IMP-A"], "{expected:?}");
    let mut w = import(&dir, &bytes);
    let mut s = Session::open(&w, "IMP-A").unwrap();
    let ids = |s: &Session| s.document().input.wbs.iter().map(|w| w.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&s), ["IMP-A", "IMP-A.1", "2", "IMP-A.1.1", "2.1"]);
    rename(&mut w, &mut s, "IMP-A-1").unwrap();
    let mut s = Session::open(&w, "IMP-A-1").unwrap();
    expected.insert("Plant".into(), "IMP-A-1".into());
    assert_eq!(ids(&s), ["IMP-A-1", "IMP-A-1.1", "2", "IMP-A-1.1.1", "2.1"]);
    let first = exported(&s, &dir.join("renamed.xer"));
    assert_eq!(codes(&first), expected);
    // Every element keeps its own row of the file.
    let rows = |x: &XerDocument| column(x, "PROJWBS", "wbs_name", "wbs_id");
    assert_eq!(rows(&first), rows(&XerDocument::parse(bytes.clone(), TextEncoding::Windows1252).unwrap()));
    // A copy made before 0.5.5 kept the old Project ID in its elements' codes: written as the file has them all the same.
    let old = serde_json::to_string(s.document()).unwrap().replace("\"IMP-A-1.1", "\"IMP-A.1");
    let old = Session::new(serde_json::from_str(&old).unwrap()).unwrap();
    assert_eq!(ids(&old), ["IMP-A-1", "IMP-A.1", "2", "IMP-A.1.1", "2.1"]);
    let written = exported(&old, &dir.join("old-copy.xer"));
    assert_eq!((codes(&written), rows(&written)), (expected.clone(), rows(&first)));
    s.schedule().unwrap();
    reviewed(&mut s, serde_json::from_value(json!({"command":"upsert_activity","previous_id":"A100","id":"A100","name":"Dig","wbs":"IMP-A-1.1.1","duration_hours":16})).unwrap()).unwrap();
    s.save(&mut w).unwrap();
    let mut s = Session::open(&w, "IMP-A-1").unwrap();
    s.schedule().unwrap();
    assert_eq!(codes(&exported(&s, &dir.join("edited.xer"))), expected);
    reviewed(&mut s, serde_json::from_value(json!({"command":"add_wbs","id":"NEW","name":"Added","parent":"IMP-A-1.1"})).unwrap()).unwrap();
    expected.insert("Added".into(), "NEW".into());
    assert_eq!(codes(&exported(&s, &dir.join("added.xer"))), expected);
    // Back to the file's own ID, everything reads as imported.
    s.save(&mut w).unwrap();
    rename(&mut w, &mut s, "IMP-A").unwrap();
    assert_eq!(ids(&Session::open(&w, "IMP-A").unwrap()).iter().filter(|id| *id != "NEW").collect::<Vec<_>>(), ["IMP-A", "IMP-A.1", "2", "IMP-A.1.1", "2.1"]);
}

/// The trial's own case: a Microsoft Project file whose Project ID the workspace already holds.
#[test]
fn a_microsoft_project_file_added_as_a_copy_keeps_its_wbs_codes() {
    let dir = folder("msp-copy");
    let bytes = numbered("S27-01").export_msp_version_bytes(sam_exchange::msp_xml::MspVersion::Xml2010).unwrap().0;
    let (_, mut s) = sam_commands::msp_exchange::import_check(sam_exchange::msp_xml::Format::Xml, bytes, context()).unwrap();
    s.as_new_project("S27-01-1").unwrap();
    let doc = s.document();
    let own: Vec<&str> = doc.input.wbs.iter().map(|w| doc.wbs_own_code(w)).collect();
    assert_eq!(own, ["S27-01-1", "1", "1", "2", "1"]);
    assert_eq!(column(&exported(&s, &dir.join("copy.xer")), "PROJWBS", "wbs_name", "wbs_short_name").into_values().collect::<Vec<_>>(), ["1", "1", "2", "1", "S27-01-1"]);
}

#[test]
fn a_new_project_id_in_a_two_project_file_carries_its_links_and_the_other_projects_record_of_it() {
    let dir = folder("packet");
    let bytes = two_projects();
    let mut w = import(&dir, &bytes);
    let a = Session::open(&w, "PA").unwrap();
    let b = Session::open(&w, "PB").unwrap();
    assert_eq!(a.document().interproject_relationships.len(), 1);
    assert_eq!(b.document().interproject_relationships, a.document().interproject_relationships);
    assert!(lan::project_read_scope(b.state()).unwrap().contains_key("PA"));
    let mut a = a;
    let lines = sam_commands::project_rename::workspace_lines(&w, "PA", "PA-2").unwrap();
    assert!(lines.iter().any(|l| l.subject == "Project PB" && l.field.contains("1 relationship") && l.field.contains("original source file")), "{lines:?}");
    rename(&mut w, &mut a, "PA-2").unwrap();
    // Both projects open (their links match the file read through the new ID) and name the new ID.
    let a = Session::open(&w, "PA-2").unwrap();
    let b = Session::open(&w, "PB").unwrap();
    for s in [&a, &b] {
        let doc = s.document();
        assert_eq!(doc.original_source_xer.as_ref().unwrap().bytes, bytes, "{}: the file is kept byte for byte", doc.input.project.id);
        assert_eq!(doc.source_project_ids, BTreeMap::from([("PA".to_owned(), "PA-2".to_owned())]));
        let link = &doc.interproject_relationships[0];
        assert_eq!((link.predecessor.project.as_str(), link.successor.project.as_str()), ("PA-2", "PB"));
        assert_eq!(link.predecessor.source_project_id, "1000", "the file's numeric key stays");
    }
    // A shared server reads PB with the project as it is now.
    let scope = lan::project_read_scope(b.state()).unwrap();
    assert!(scope.contains_key("PA-2") && !scope.contains_key("PA"), "{scope:?}");
    // Exports: the renamed project writes its new ID, and PB's file export writes the renamed project's record with it.
    let out = exported(&a, &dir.join("a.xer"));
    assert_eq!(column(&out, "PROJECT", "proj_id", "proj_short_name"), BTreeMap::from([("1000".to_owned(), "PA-2".to_owned()), ("2000".to_owned(), "PB".to_owned())]));
    let out = exported(&b, &dir.join("b.xer"));
    assert_eq!(column(&out, "PROJECT", "proj_id", "proj_short_name"), BTreeMap::from([("1000".to_owned(), "PA-2".to_owned()), ("2000".to_owned(), "PB".to_owned())]));
    assert_eq!(column(&out, "PROJWBS", "wbs_id", "wbs_short_name")["200"], "PA-2", "its WBS node, coded with the ID, follows");
    // A new ID that the file gives the other project is refused in the renamed project: the file would read two
    // projects as PB.
    let mut a = a;
    let refused = rename(&mut w, &mut a, "pb").unwrap_err();
    assert!(refused.contains("already used by project PB"), "{refused}");
    // Changing it back leaves both projects as imported.
    rename(&mut w, &mut a, "PA").unwrap();
    for id in ["PA", "PB"] {
        let s = Session::open(&w, id).unwrap();
        assert!(s.document().source_project_ids.is_empty(), "{id}");
        assert_eq!(s.document().interproject_relationships[0].predecessor.project, "PA");
    }
}

#[test]
fn a_new_wbs_code_on_an_imported_project_keeps_its_record_in_the_file() {
    let dir = folder("wbs");
    let bytes = single_project("WBS-A");
    let w = import(&dir, &bytes);
    let mut s = Session::open(&w, "WBS-A").unwrap();
    let before = XerDocument::parse(bytes.clone(), TextEncoding::Windows1252).unwrap();
    reviewed(&mut s, Command::RenameWbsCode { id: "ZONE".into(), new_id: "ZONE-N".into() }).unwrap();
    let doc = s.document();
    assert_eq!(doc.wbs_source_codes, BTreeMap::from([("ZONE-N".to_owned(), "ZONE".to_owned())]));
    assert!(doc.input.activities.iter().all(|a| a.wbs == "ZONE-N"));
    assert_eq!(original(&s), bytes, "the file is unchanged");
    // The write-backs patch the element's own record (same wbs_id, no new row) and keep every activity in it.
    let ids = column(&before, "PROJWBS", "wbs_short_name", "wbs_id");
    for (label, x) in [
        ("retained", exported(&s, &dir.join("wbs.xer"))),
        ("source edits", {
            let path = dir.join("wbs-edits.xer");
            s.export_xer_source_edits(&path).unwrap();
            XerDocument::parse(std::fs::read(&path).unwrap(), TextEncoding::Windows1252).unwrap()
        }),
    ] {
        let codes = column(&x, "PROJWBS", "wbs_id", "wbs_short_name");
        assert_eq!(codes.len(), ids.len(), "{label}: no row added or removed");
        assert_eq!(codes[&ids["ZONE"]], "ZONE-N", "{label}");
        assert_eq!(column(&x, "TASK", "task_id", "wbs_id"), column(&before, "TASK", "task_id", "wbs_id"), "{label}");
    }
    // Changing it back clears the record.
    reviewed(&mut s, Command::RenameWbsCode { id: "ZONE-N".into(), new_id: "ZONE".into() }).unwrap();
    assert!(s.document().wbs_source_codes.is_empty());
    reviewed(&mut s, Command::RenameWbsCode { id: "ZONE".into(), new_id: "ZONE-N".into() }).unwrap();
    // Another element may not take the code the file gives the renamed one (SAM reads the file's element by that code);
    // the refusal changes nothing. A new element is a new record, and the file's element keeps its own under a further
    // new code.
    reviewed(&mut s, Command::AddWbs { id: "ZONE-X".into(), name: "Another".into(), parent: "ZONE-N".into() }).unwrap();
    let held = serde_json::to_value(s.state()).unwrap();
    let refused = reviewed(&mut s, Command::RenameWbsCode { id: "ZONE-X".into(), new_id: "ZONE".into() }).unwrap_err();
    assert!(refused.contains("original source file's code of another element"), "{refused}");
    assert_eq!(serde_json::to_value(s.state()).unwrap(), held);
    reviewed(&mut s, Command::RenameWbsCode { id: "ZONE-N".into(), new_id: "ZONE-M".into() }).unwrap();
    let doc = s.document();
    assert_eq!(doc.wbs_source_codes, BTreeMap::from([("ZONE-M".to_owned(), "ZONE".to_owned())]));
    let x = exported(&s, &dir.join("wbs-2.xer"));
    let codes = column(&x, "PROJWBS", "wbs_id", "wbs_short_name");
    assert_eq!(codes[&ids["ZONE"]], "ZONE-M", "the file's element keeps its record under its new code");
    assert_eq!(codes.len(), ids.len() + 1, "the added element is a new record");
    assert_eq!(codes.values().filter(|code| *code == "ZONE-X").count(), 1);
}

#[test]
fn id_lengths_apply_to_ids_added_or_changed_and_never_to_saved_ones() {
    let dir = folder("lengths");
    let mut w = Workspace::create(&dir.join("workspace.db")).unwrap();
    // A project saved with IDs longer than the standard default 20 (held without a workspace: The standard absolute rule only).
    let long = "ACTIVITY-ID-OF-25-CHARS-1";
    assert_eq!(long.len(), 25);
    let mut s = Session::new(new_document("LEN", "Lengths", "2170-02-05 08:00").unwrap()).unwrap();
    assert!(s.id_lengths().is_none());
    reviewed_seed::run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":long,"name":"Long","wbs":"ROOT","duration_hours":8}));
    s.save(&mut w).unwrap();
    // Opened from the workspace, the standard defaults apply (no Admin Preferences saved): 20 characters each.
    let mut s = Session::open(&w, "LEN").unwrap();
    assert_eq!(s.id_lengths().unwrap().activity, 20);
    let held = serde_json::to_value(s.state()).unwrap();
    let id21 = "A".repeat(21);
    for (command, words) in [
        (json!({"command":"upsert_activity","previous_id":null,"id":id21,"name":"New","wbs":"ROOT","duration_hours":8}), "Activity ID"),
        (json!({"command":"add_wbs","id":id21,"name":"New","parent":"ROOT"}), "WBS code"),
        (json!({"command":"add_resource","id":id21,"name":"New","resource_type":"labor"}), "Resource ID"),
        (json!({"command":"upsert_activity","previous_id":long,"id":"A-RENAMED-TO-21-CHARS","name":"Long","wbs":"ROOT","duration_hours":8}), "Activity ID"),
    ] {
        let command: Command = serde_json::from_value(command).unwrap();
        let refused = reviewed(&mut s, command).unwrap_err();
        assert!(refused.contains(words) && refused.contains("ID Lengths allows 20"), "{refused}");
        assert_eq!(serde_json::to_value(s.state()).unwrap(), held, "a refused ID changes nothing");
    }
    let refused = s.route_for_review(Command::RenameProject { new_id: "P".repeat(21) }).unwrap_err();
    assert!(refused.contains("Project ID") && refused.contains("ID Lengths allows 20"), "{refused}");
    // The saved long ID stays editable: its other fields change without a new ID.
    reviewed(&mut s, serde_json::from_value(json!({"command":"upsert_activity","previous_id":long,"id":long,"name":"Renamed only","wbs":"ROOT","duration_hours":16})).unwrap()).unwrap();
    // IDs of the allowed length are accepted.
    reviewed(&mut s, serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":"A".repeat(20),"name":"Twenty","wbs":"ROOT","duration_hours":8})).unwrap()).unwrap();
    s.save(&mut w).unwrap();
    // Longer lengths saved in Admin Preferences apply from the next opening.
    let mut settings = w.admin_preferences().unwrap().settings;
    settings.id_lengths.activity = 30;
    w.apply_admin_preferences(sam_domain::admin_preferences::Change { expected_revision: 0, settings }).unwrap();
    let mut s = Session::open(&w, "LEN").unwrap();
    reviewed(&mut s, serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":"B".repeat(30),"name":"Thirty","wbs":"ROOT","duration_hours":8})).unwrap()).unwrap();
    assert!(reviewed(&mut s, serde_json::from_value(json!({"command":"add_wbs","id":id21,"name":"New","parent":"ROOT"})).unwrap()).is_err(), "WBS codes keep their own length");
    // A new project's IDs are typed for it: Project Creation and Project Copy check them.
    let lengths = sam_domain::admin_preferences::IdLengths::default();
    let mut doc = new_document("NEW-PROJECT", "New", "2170-02-05 08:00").unwrap();
    assert!(lengths.check_new_ids(None, &doc).is_ok(), "the project's own WBS node is the project, not a WBS code");
    doc.input.project.id = "P".repeat(21);
    assert!(lengths.check_new_ids(None, &doc).unwrap_err().contains("Project ID"));
}


// ---- XML (the working copy of a retained XML is rewritten and read back) ----
fn week() -> String {
    let mut out = String::from("      <StandardWorkWeek>\n");
    for day in ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"] {
        out.push_str(&format!("        <StandardWorkHours>\n          <DayOfWeek>{day}</DayOfWeek>\n"));
        if (day != "Sunday") && (day != "Saturday") {
            out.push_str("          <WorkTime>\n            <Start>08:00:00</Start>\n            <Finish>11:59:00</Finish>\n          </WorkTime>\n          <WorkTime>\n            <Start>13:00:00</Start>\n            <Finish>16:59:00</Finish>\n          </WorkTime>\n");
        } else {
            out.push_str("          <WorkTime xsi:nil=\"true\" />\n");
        }
        out.push_str("        </StandardWorkHours>\n");
    }
    out.push_str("      </StandardWorkWeek>\n");
    out
}
fn activity(id: &str, object: u32, name: &str, hours: &str, finish: &str) -> String {
    format!(
        "    <Activity>
      <ActualDuration>0</ActualDuration>
      <ActualLaborCost>0</ActualLaborCost>
      <AtCompletionDuration>{hours}</AtCompletionDuration>
      <CalendarObjectId>639</CalendarObjectId>
      <DurationType>Fixed Duration and Units</DurationType>
      <ExpectedFinishDate xsi:nil=\"true\" />
      <FinishDate>{finish}</FinishDate>
      <GUID>{{C421F4C1-7162-447F-878A-D583B648AA{object:02}}}</GUID>
      <Id>{id}</Id>
      <Name>{name}</Name>
      <ObjectId>{object}</ObjectId>
      <PercentComplete>0</PercentComplete>
      <PercentCompleteType>Duration</PercentCompleteType>
      <PlannedDuration>{hours}</PlannedDuration>
      <PlannedFinishDate>{finish}</PlannedFinishDate>
      <PrimaryConstraintType xsi:nil=\"true\" />
      <ProjectObjectId>369</ProjectObjectId>
      <RemainingDuration>{hours}</RemainingDuration>
      <Status>Not Started</Status>
      <Type>Task Dependent</Type>
      <WBSObjectId>3683</WBSObjectId>
    </Activity>
"
)
}
fn xml_fixture() -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>
<APIBusinessObjects xmlns=\"{ns}\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">
  <Currency>
    <Id>CAD</Id>
    <ObjectId>1</ObjectId>
  </Currency>
  <Project>
    <ActivityDefaultCalendarObjectId>639</ActivityDefaultCalendarObjectId>
    <ActivityIdIncrement>10</ActivityIdIncrement>
    <ActivityIdPrefix>A</ActivityIdPrefix>
    <ActivityIdSuffix>1000</ActivityIdSuffix>
    <CriticalActivityFloatLimit>0</CriticalActivityFloatLimit>
    <CriticalActivityPathType>Critical Float</CriticalActivityPathType>
    <CurrentBaselineProjectObjectId xsi:nil=\"true\" />
    <DataDate>2026-11-09T08:00:00</DataDate>
    <GUID>{{64CEBD3C-C7FE-4C21-92D4-A236AF4BC214}}</GUID>
    <Id><![CDATA[SYN-001]]></Id>
    <Name><![CDATA[Synthetic XML project]]></Name>
    <ObjectId>369</ObjectId>
    <ParentEPSObjectId>3667</ParentEPSObjectId>
    <PlannedStartDate>2026-11-09T08:00:00</PlannedStartDate>
    <WBSObjectId>3682</WBSObjectId>
    <Calendar>
      <BaseCalendarObjectId xsi:nil=\"true\" />
      <HoursPerDay>8</HoursPerDay>
      <HoursPerMonth>160</HoursPerMonth>
      <HoursPerWeek>40</HoursPerWeek>
      <HoursPerYear>1920</HoursPerYear>
      <IsDefault>0</IsDefault>
      <IsPersonal>0</IsPersonal>
      <Name>SYN-5D</Name>
      <ObjectId>639</ObjectId>
      <ProjectObjectId>369</ProjectObjectId>
      <Type>Project</Type>
{week}    </Calendar>
    <WBS>
      <Code>WORK</Code>
      <Name>Synthetic work</Name>
      <ObjectId>3683</ObjectId>
      <ParentObjectId xsi:nil=\"true\" />
      <ProjectObjectId>369</ProjectObjectId>
      <SequenceNumber>1</SequenceNumber>
    </WBS>
{a1}{a2}    <Relationship>
      <Lag>0</Lag>
      <ObjectId>1232</ObjectId>
      <PredecessorActivityObjectId>35847</PredecessorActivityObjectId>
      <PredecessorProjectObjectId>369</PredecessorProjectObjectId>
      <SuccessorActivityObjectId>35848</SuccessorActivityObjectId>
      <SuccessorProjectObjectId>369</SuccessorProjectObjectId>
      <Type>Finish to Start</Type>
    </Relationship>
    <ScheduleOptions>
      <CalculateFloatBasedOnFinishDate>1</CalculateFloatBasedOnFinishDate>
      <ComputeTotalFloatType>Smallest of Start Float and Finish Float</ComputeTotalFloatType>
      <IgnoreOtherProjectRelationships>0</IgnoreOtherProjectRelationships>
      <MakeOpenEndedActivitiesCritical>0</MakeOpenEndedActivitiesCritical>
      <MultipleFloatPathsEnabled>0</MultipleFloatPathsEnabled>
      <OutOfSequenceScheduleType>Retained Logic</OutOfSequenceScheduleType>
      <ProjectObjectId>369</ProjectObjectId>
      <RelationshipLagCalendar>Predecessor Activity Calendar</RelationshipLagCalendar>
      <StartToStartLagCalculationType>0</StartToStartLagCalculationType>
      <UseExpectedFinishDates>1</UseExpectedFinishDates>
    </ScheduleOptions>
  </Project>
</APIBusinessObjects>
",
        ns = sam_exchange::xml::COMPAT_NAMESPACE,
        week = week(),
        a1 = activity("A1000", 35847, "Prepare test work", "16", "2026-11-10T17:00:00"),
        a2 = activity("A1010", 35848, "Complete test work", "24", "2026-11-13T17:00:00"),
)
}

#[test]
fn a_new_project_id_and_wbs_code_on_a_project_that_keeps_its_compat_xml_are_written_by_its_xml_export() {
    let dir = folder("xml");
    let xml = xml_fixture();
    let file = dir.join("input.xml");
    std::fs::write(&file, &xml).unwrap();
    let preview = sam_commands::xml_exchange::preview_xml(&file, context()).unwrap();
    let mut w = Workspace::create(&dir.join("workspace.db")).unwrap();
    sam_commands::import_workspace_projects(&mut w, vec![preview.document]).unwrap();
    let mut s = Session::open(&w, "SYN-001").unwrap();
    rename(&mut w, &mut s, "SYN-002").unwrap();
    let mut s = Session::open(&w, "SYN-002").unwrap();
    let out = s.export_xml_bytes().unwrap();
    assert_eq!(String::from_utf8(out.bytes.clone()).unwrap(), xml.replacen("<Id><![CDATA[SYN-001]]></Id>", "<Id><![CDATA[SYN-002]]></Id>", 1));
    // A new WBS code: the element's Code only.
    reviewed(&mut s, Command::RenameWbsCode { id: "WORK".into(), new_id: "PHASE".into() }).unwrap();
    let out = s.export_xml_bytes().unwrap();
    let expected = xml.replacen("<Id><![CDATA[SYN-001]]></Id>", "<Id><![CDATA[SYN-002]]></Id>", 1).replacen("<Code>WORK</Code>", "<Code>PHASE</Code>", 1);
    assert_eq!(String::from_utf8(out.bytes).unwrap(), expected);
    // Saved, reopened and exported again: the same bytes; and renaming back restores the imported file.
    s.save(&mut w).unwrap();
    let mut s = Session::open(&w, "SYN-002").unwrap();
    assert_eq!(String::from_utf8(s.export_xml_bytes().unwrap().bytes).unwrap(), expected);
    reviewed(&mut s, Command::RenameWbsCode { id: "PHASE".into(), new_id: "WORK".into() }).unwrap();
    s.save(&mut w).unwrap();
    rename(&mut w, &mut s, "SYN-001").unwrap();
    let s = Session::open(&w, "SYN-001").unwrap();
    assert_eq!(String::from_utf8(s.export_xml_bytes().unwrap().bytes).unwrap(), xml);
}
