// groupcommit: File > Export > XER of several projects writes one file as expected, for a
// group in any state (scheduled alone, never scheduled, calculation out of date), with no row ID repeated and every
// reference naming a row of the file; a group member exports alone with its own dates; a member saved after the
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod integration { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/integration.rs")); }

use integration::*;
use sam_commands::project_group::{ExportRequest, commit_xer_saved, preview_xer_saved};
use sam_commands::xer_export::Mode;
use sam_exchange::{TextEncoding, XerDocument};
use serde_json::json;
use std::collections::BTreeSet;

fn member(bench: &Bench, id: &str) -> Bench {
    Bench { dir: test_temp::TempDir::new(), db: bench.db.clone(), id: id.into() }
}

fn request(bench: &Bench, ids: &[&str]) -> ExportRequest {
    let store = bench.read();
    let projects: Vec<_> = ids.iter().map(|id| json!({"id": id, "revision": store.load(id).unwrap().revision})).collect();
    serde_json::from_value(json!({ "projects": projects })).unwrap()
}

fn column(doc: &XerDocument, table: &str, field: &str) -> Vec<String> {
    match doc.table(table) {
        Ok(t) => {
            let c = t.field(field).unwrap_or_else(|e| panic!("{e}"));
            t.rows.iter().map(|row| row[c].clone()).collect()
        }
        Err(_) => vec![],
    }
}

#[test]
fn a_group_in_any_state_exports_to_one_xer_with_no_id_repeated() {
    let ids = ["GC-J1", "GC-J2", "GC-J3"];
    let bench = Bench::native_network(ids[0]);
    bench.add_native_network(ids[1]);
    bench.add_native_network(ids[2]);
    // GC-J1 scheduled alone; GC-J2 never scheduled; GC-J3 scheduled, then edited (its schedule is no longer current).
    bench.schedule(None);
    let third = member(&bench, ids[2]);
    third.schedule(None);
    third.commit(other_edit);
    let path = bench.fresh_path("group", "xer");
    let before = bench.fingerprint();
    let preview = preview_xer_saved(&bench.read(), request(&bench, &ids), &path).unwrap_or_else(|e| panic!("group XER Preview: {e}"));
    assert!(!path.exists(), "the Preview writes no file");
    assert_eq!(bench.fingerprint(), before, "the Preview writes nothing to the workspace");
    commit_xer_saved(&bench.read(), request(&bench, &ids), &path, &preview.approval_sha256).unwrap_or_else(|e| panic!("group XER Save: {e}"));
    let doc = XerDocument::parse(std::fs::read(&path).unwrap(), TextEncoding::Windows1252).unwrap();
    let codes: BTreeSet<String> = column(&doc, "PROJECT", "proj_short_name").into_iter().collect();
    assert_eq!(codes, ids.iter().map(|id| id.to_string()).collect(), "one XER holds each project once");
    // No two rows of one kind share an ID.
    for (table, key) in [
        ("PROJECT", "proj_id"), ("PROJWBS", "wbs_id"), ("TASK", "task_id"), ("TASKPRED", "task_pred_id"),
        ("CALENDAR", "clndr_id"), ("SCHEDOPTIONS", "schedoptions_id"), ("CURRTYPE", "curr_id"),
    ] {
        let values = column(&doc, table, key);
        assert_eq!(values.iter().collect::<BTreeSet<_>>().len(), values.len(), "{table}.{key} repeats an ID: {values:?}");
    }
    // A shared dictionary row is written once.
    let currencies = column(&doc, "CURRTYPE", "curr_short_name");
    assert_eq!(currencies.iter().collect::<BTreeSet<_>>().len(), currencies.len(), "a currency is written twice: {currencies:?}");
    // Every reference names a row of the file.
    let projects: BTreeSet<String> = column(&doc, "PROJECT", "proj_id").into_iter().collect();
    let tasks: BTreeSet<String> = column(&doc, "TASK", "task_id").into_iter().collect();
    let calendars: BTreeSet<String> = column(&doc, "CALENDAR", "clndr_id").into_iter().collect();
    for owner in column(&doc, "TASK", "proj_id").iter().chain(&column(&doc, "TASKPRED", "proj_id")).chain(&column(&doc, "SCHEDOPTIONS", "proj_id")) {
        assert!(projects.contains(owner), "a row names project {owner}, which the file does not hold");
    }
    for task in column(&doc, "TASKPRED", "task_id").iter().chain(&column(&doc, "TASKPRED", "pred_task_id")) {
        assert!(tasks.contains(task), "a relationship names activity {task}, which the file does not hold");
    }
    for calendar in column(&doc, "TASK", "clndr_id").iter().filter(|c| !c.is_empty()) {
        assert!(calendars.contains(calendar), "an activity names calendar {calendar}, which the file does not hold");
    }
    assert_eq!(column(&doc, "TASK", "task_id").len(), 4 + 4 + 5, "every activity of every project");
    assert_eq!(column(&doc, "TASKPRED", "task_pred_id").len(), 12, "every relationship of every project");
    // File > Import of the file gives the three projects back.
    let back = Bench::empty();
    let imported = back.import_xer(&path);
    for id in ids {
        assert!(imported.iter().any(|i| i == id), "{id} did not come back: {imported:?}");
    }
    assert_eq!(back.open_other("GC-J1").document().input.activities.len(), 4);
    assert_eq!(back.open_other("GC-J3").document().input.activities.len(), 5);
}

#[test]
fn a_member_saved_after_the_group_export_preview_refuses_the_save_and_writes_no_file() {
    let ids = ["GC-S1", "GC-S2"];
    let bench = Bench::native_network(ids[0]);
    bench.add_native_network(ids[1]);
    let path = bench.fresh_path("group", "xer");
    let stale = request(&bench, &ids);
    let preview = preview_xer_saved(&bench.read(), request(&bench, &ids), &path).unwrap_or_else(|e| panic!("group XER Preview: {e}"));
    member(&bench, ids[1]).commit(other_edit);
    assert!(commit_xer_saved(&bench.read(), stale, &path, &preview.approval_sha256).is_err(), "a Save over a moved member was written");
    assert!(!path.exists(), "the refused Save wrote the file");
    // The saved revisions export through a new Preview.
    let preview = preview_xer_saved(&bench.read(), request(&bench, &ids), &path).unwrap();
    commit_xer_saved(&bench.read(), request(&bench, &ids), &path, &preview.approval_sha256).unwrap();
    assert!(path.exists());
}

#[test]
fn a_member_of_a_group_schedule_exports_alone_with_its_own_dates() {
    let ids = ["GC-G1", "GC-G2"];
    let bench = Bench::native_network(ids[0]);
    bench.add_native_network(ids[1]);
    member(&bench, ids[1]).apply(sam_commands::Command::UpsertActivity {
        previous_id: Some("C".into()), id: "C".into(), name: "Activity C".into(), wbs: "ROOT".into(), duration_hours: 80,
    });
    bench.save_options(|s| s.float_end_date = "all_projects".into());
    let group = || -> sam_commands::project_group::Request {
        let store = bench.read();
        serde_json::from_value(json!({
            "projects": [{"id": ids[0], "revision": store.load(ids[0]).unwrap().revision}, {"id": ids[1], "revision": store.load(ids[1]).unwrap().revision}],
            "options_from": ids[0], "data_date": null
        })).unwrap()
    };
    let preview = sam_commands::group_schedule_review::preview_saved(&bench.read(), group()).unwrap_or_else(|e| panic!("group Preview: {e}"));
    let sha = preview.preview_sha256().to_owned();
    sam_commands::group_schedule_review::commit_saved(&mut bench.write(), group(), &sha).unwrap_or_else(|e| panic!("group Commit: {e}"));
    let saved = bench.open();
    let calc = saved.state().calculation.clone().expect("the group Schedule saved the member's calculation");
    assert!(calc.open_project_finishes_v1.is_some(), "the group's finishes are saved with the member");
    // Before groupcommit this refused ("Export the saved linked calculation with its complete project group").
    let exported = bench.xer(Mode::Calculated);
    assert_eq!(exported.only("PROJECT")["proj_short_name"], ids[0], "the member alone");
    assert_eq!(exported.only("PROJECT")["scd_end_date"], calc.scheduled_finish().unwrap(), "the Scheduled Finish the group set");
    for row in &calc.activities {
        assert_eq!(exported.task(&row.key.activity)["early_end_date"], row.values["early_end_date"], "{}: its own date", row.key.activity);
    }
    let (_, back) = bench.xer_back();
    assert_eq!(back.open().document().input.activities.len(), 4);
}
