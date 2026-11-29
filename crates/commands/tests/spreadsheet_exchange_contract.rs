#[allow(dead_code)]
mod reviewed_seed {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-support/reviewed_seed.rs"
));
}

use sam_commands::{
    Session,
    lan::{PreviewCommit, ProjectRevision},
    new_document,
    spreadsheet_range::{self as range, Line, Measure, Rectangle},
    usage_grid, wbs, wbs_xlsx,
};
use sam_domain::{
    schedule::Wbs,
    usage_grid::{Request, Timescale},
};
use sam_exchange::xlsx_wbs;
use sam_storage::Workspace;
use serde_json::json;

fn workspace(tag: &str) -> (std::path::PathBuf, Workspace) {
    let path =
        std::env::temp_dir().join(format!("sam-spreadsheet-{tag}-{}.db", std::process::id()));
    let store = Workspace::create(&path).unwrap();
    (path, store)
}

#[test]
fn range_copy_paste_preserves_blanks_exact_units_and_revision_on_refusals() {
    let (path, mut store) = workspace("range");
    let mut session =
        Session::new(new_document("GRID", "Range paste", "2030-01-07 08:00").unwrap()).unwrap();
    for command in [
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Footings","wbs":"ROOT","duration_hours":24}),
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"24","remaining_units_hours":"24"}),
    ] {
        reviewed_seed::run(&mut session, command);
    }
    session.save(&mut store).unwrap();
    let request = Request::new(Timescale::Day);
    let grid = usage_grid::report(session.document(), &request).unwrap();
    let row = grid
.rows
.iter()
.position(|row| row.activity_id.as_deref() == Some("A"))
.unwrap();
    let lines = [
        Line {
            row,
            measure: Measure::Planned,
        },
        Line {
            row,
            measure: Measure::Remaining,
        },
    ];
    let select = || Rectangle {
        rows: &lines,
        first: 0,
        width: 3,
    };
    assert_eq!(
        range::copy(&grid, select(), false).unwrap(),
        "8\t8\t8\r\n8\t8\t8"
);
    assert!(range::copy(&grid, select(), true).is_err());
    let pasted = "\t\t\r\n390 min\t9.5\t\r\n";
    assert!(range::paste(&session, &request, &grid, select(), true, pasted).is_err());
    assert!(range::paste(&session, &request, &grid, select(), false, "1\t2").is_err());
    assert!(range::paste(&session, &request, &grid, select(), false, "\t\t\n1\t2\t").is_err());
    assert!(range::paste(&session, &request, &grid, select(), false, "\t\t\n=1\t2\t").is_err());
    let plan = range::paste(&session, &request, &grid, select(), false, pasted).unwrap();
    assert_eq!(plan.cells.len(), 2);
    let (_, preview) = range::stage_local(&session, &plan.request).unwrap();
    let before = store.revision_payload("GRID", 1).unwrap();
    let wrong = PreviewCommit {
        request: plan.request.clone(),
        preview_sha256: "0".repeat(64),
    };
    assert!(range::commit_local(&mut store, "GRID", &wrong).is_err());
    assert_eq!(store.revision_payload("GRID", 1).unwrap(), before);
    assert_eq!(store.load("GRID").unwrap().revision, 1);
    let approval = PreviewCommit {
        request: plan.request,
        preview_sha256: preview.preview_sha256,
    };
    assert_eq!(
        range::commit_local(&mut store, "GRID", &approval).unwrap(),
        2
);
    let reopened = Session::open(&store, "GRID").unwrap();
    let changed = usage_grid::report(reopened.document(), &request).unwrap();
    assert_eq!(
        range::copy(&changed, select(), false).unwrap(),
        "8\t8\t8\r\n6.5\t9.5\t8"
);
    assert_eq!(changed.rows[row].total_remaining_units_hours, "24");
    assert_eq!(json!(reopened.state()), json!(preview.project.state));
    assert!(range::commit_local(&mut store, "GRID", &approval).is_err());
    assert_eq!(store.load("GRID").unwrap().revision, 2);
    drop(store);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn nested_wbs_workbook_preserves_activities_and_refuses_cycles_and_stale_approvals() {
    let (path, mut store) = workspace("wbs");
    let mut seed =
        Session::new(new_document("WBS", "Warehouse", "2030-01-07 08:00").unwrap()).unwrap();
    seed.save(&mut store).unwrap();
    let current = ProjectRevision {
        revision: seed.revision(),
        state: seed.state().clone(),
    };
    let mut session = wbs::stage(
        current,
        &wbs::Request {
            expected_revision: 1,
            changes: [("A", "ROOT"), ("B", "ROOT"), ("A1", "A")]
.into_iter()
.map(|(id, parent)| wbs::Change::AddWbs {
                    id: id.into(),
                    name: id.into(),
                    parent: parent.into(),
                })
.collect(),
            schedule: false,
        },
)
.unwrap();
    reviewed_seed::run(
        &mut session,
        json!({"command":"upsert_activity","previous_id":null,"id":"WORK","name":"Install","wbs":"A1","duration_hours":8}),
);
    session.save(&mut store).unwrap();

    let unchanged = wbs_xlsx::Request {
        expected_revision: 2,
        workbook: xlsx_wbs::export(session.document()).unwrap(),
    };
    assert!(
        wbs_xlsx::local(&mut store, "WBS", &unchanged, None)
.unwrap()
.changes
.is_empty()
);
    let mut input = session.document().clone();
    input.input.wbs.swap(1, 2);
    input
.input
.wbs
.iter_mut()
.find(|node| node.id == "A1")
.unwrap()
.parent = Some("B".into());
    input.input.wbs.push(Wbs {
        id: "07".into(),
        parent: Some("A1".into()),
    });
    input.wbs_names.insert("07".into(), "Phase 07".into());
    let request = wbs_xlsx::Request {
        expected_revision: 2,
        workbook: xlsx_wbs::export(&input).unwrap(),
    };
    let preview = wbs_xlsx::local(&mut store, "WBS", &request, None).unwrap();
    assert!(
        preview
.changes
.iter()
.any(|change| change.after.code == "07" && change.before.is_none())
);
    assert!(wbs_xlsx::local(&mut store, "WBS", &request, Some("wrong")).is_err());
    let mut bad = input.clone();
    bad.input
.wbs
.iter_mut()
.find(|node| node.id == "B")
.unwrap()
.parent = Some("07".into());
    let bad = wbs_xlsx::Request {
        expected_revision: 2,
        workbook: xlsx_wbs::export(&bad).unwrap(),
    };
    assert!(
        wbs_xlsx::local(&mut store, "WBS", &bad, None)
.unwrap_err()
.contains("cycle")
);
    assert_eq!(store.load("WBS").unwrap().revision, 2);

    let committed =
        wbs_xlsx::local(&mut store, "WBS", &request, Some(&preview.preview_sha256)).unwrap();
    assert_eq!(committed.changes, preview.changes);
    let reopened = Session::open(&store, "WBS").unwrap();
    let sorted = |doc| {
        let mut nodes = xlsx_wbs::nodes(doc);
        nodes.sort_by(|a, b| a.code.cmp(&b.code));
        nodes
    };
    assert_eq!(sorted(reopened.document()), sorted(&input));
    assert_eq!(
        json!(&reopened.document().input.activities),
        json!(&input.input.activities)
);
    assert!(wbs_xlsx::local(&mut store, "WBS", &request, Some(&preview.preview_sha256)).is_err());
    assert_eq!(reopened.revision(), 3);
    drop(store);
    std::fs::remove_file(path).unwrap();
}
