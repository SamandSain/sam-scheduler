use sam_commands::{
    Session, baseline_conversion as conversion, baseline_network as network,
    baseline_update::{ActivityScope, Options},
    lan::PreviewCommit,
    new_document,
};
use sam_domain::{
    baselines::{BaselineSlot, MatchMode},
    layouts::{
        ActivityColumn as Column, ActivityGrouping, ActivityLayout, FilterCombine, FilterOperator,
        FilterRule, GroupBy, GroupLevel, NamedFilter,
    },
    reports::ReportDefinition,
};
use sam_storage::Workspace;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Database(PathBuf);

impl Database {
    fn create() -> (Self, Workspace) {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let file = std::env::temp_dir().join(format!(
            "baseline-{}-{}.db",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
));
        let workspace = Workspace::create(&file).unwrap();
        (Self(file), workspace)
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn session(project: &str, activities: &[(&str, &str, u32)]) -> Session {
    let document = new_document(project, project, "2036-03-03 08:00").unwrap();
    let mut session = Session::new(document).unwrap();
    for (id, name, hours) in activities {
        session
.execute(
                serde_json::from_value(serde_json::json!({
                    "command": "upsert_activity", "previous_id": null, "id": id, "name": name,
                    "wbs": "ROOT", "duration_hours": hours
                }))
.unwrap(),
)
.unwrap();
    }
    session
}

fn filter(column: Column, op: FilterOperator, value: &str) -> NamedFilter {
    NamedFilter {
        rules: vec![FilterRule::new(column, op, value)],
..Default::default()
    }
}

#[test]
fn selective_update_previews_all_any_and_reopens_only_approved_changes() {
    let (db, mut workspace) = Database::create();
    let mut original = session(
        "OWNER",
        &[
            ("A", "Scope both", 4),
            ("B", "Scope second", 4),
            ("C", "Outside", 4),
            ("OLD", "Scope retired", 4),
        ],
);
    original.execute(serde_json::from_value(serde_json::json!({
        "command": "add_relationship", "predecessor": "A", "successor": "OLD", "relationship_type": "FS", "lag_hours": 0,
    })).unwrap()).unwrap();
    original.save(&mut workspace).unwrap();
    let id = original.capture_baseline("Approved").unwrap();
    original
.assign_baseline(BaselineSlot::Project, Some(&id))
.unwrap();
    original.save(&mut workspace).unwrap();
    let mut next = original.state().clone();
    next.document = session(
        "OWNER",
        &[
            ("A", "Scope both", 8),
            ("B", "Scope second", 8),
            ("C", "Outside updated", 8),
            ("NEW", "Scope added", 8),
        ],
)
.document()
.clone();
    let rev = workspace
.save_project_group([(original.revision(), &next, true)])
.unwrap()[0];
    let make_request = |combine| network::Request {
        expected_revision: rev,
        changes: vec![network::Change::Update {
            id: id.clone(),
            options: Some(Options {
                scope: ActivityScope::Filters {
                    combine,
                    filters: BTreeMap::from([
                        (
                            "Prefix".into(),
                            filter(Column::Id, FilterOperator::StartsWith, "A"),
),
                        (
                            "Named scope".into(),
                            filter(Column::Name, FilterOperator::Contains, "Scope"),
),
                    ]),
                },
                add_new: true,
                delete_missing: true,
                update_existing: true,
                relationships: true,
                assignments: false,
                match_mode: MatchMode::ActivityId,
..Options::default()
            }),
        }],
    };
    let all =
        network::preview_workspace(&workspace, "OWNER", &make_request(FilterCombine::And)).unwrap();
    let narrow = all.baseline_report.update.unwrap();
    assert_eq!(
        narrow
.selection
.unwrap()
.current
.into_iter()
.collect::<Vec<_>>(),
        ["A"]
);
    assert_eq!(narrow.sections["Activities"].len(), 1);
    assert_eq!(workspace.load("OWNER").unwrap().revision, rev);
    let request = make_request(FilterCombine::Or);
    let wide = network::preview_workspace(&workspace, "OWNER", &request).unwrap();
    let diff = wide.baseline_report.update.as_ref().unwrap();
    assert_eq!(
        diff.selection
.as_ref()
.unwrap()
.current
.iter()
.cloned()
.collect::<Vec<_>>(),
        ["A", "B", "NEW"]
);
    assert_eq!(diff.sections["Activities"].len(), 4);
    assert_eq!(diff.sections["Relationships"].len(), 1);
    assert_eq!(diff.reassigned_slots, [BaselineSlot::Project]);
    let mut approval = PreviewCommit {
        request,
        preview_sha256: all.preview_sha256,
    };
    assert!(network::commit_workspace(&mut workspace, "OWNER", &approval).is_err());
    assert_eq!(workspace.load("OWNER").unwrap().revision, rev);
    approval.preview_sha256 = wide.preview_sha256;
    let saved = network::commit_workspace(&mut workspace, "OWNER", &approval).unwrap();
    assert_eq!(
        serde_json::to_value(&saved.state).unwrap(),
        serde_json::to_value(&wide.project.state).unwrap()
);
    assert!(network::commit_workspace(&mut workspace, "OWNER", &approval).is_err());
    drop(workspace);
    let reopened = Workspace::open_read_only(&db.0).unwrap();
    let owner = Session::open(&reopened, "OWNER").unwrap();
    assert_eq!(owner.revision(), saved.revision);
    let summary = owner.list_baselines().pop().unwrap();
    assert_eq!(summary.display_id, format!("SAM-{id}"));
    assert_ne!(summary.id, id);
    let frozen = owner.baseline(&summary.id).unwrap();
    let durations: BTreeMap<_, _> = frozen
.document
.input
.activities
.iter()
.map(|a| (a.id.as_str(), a.duration_hours.minutes()))
.collect();
    assert_eq!(
        durations,
        BTreeMap::from([("A", 480), ("B", 480), ("C", 240), ("NEW", 480)])
);
}

#[test]
fn conversion_retires_two_sources_atomically_and_keeps_their_revisions() {
    let (db, mut store) = Database::create();
    for id in ["OWNER", "A", "B", "BAD"] {
        let mut s = session(id, &[("A100", id, 8)]);
        s.save(&mut store).unwrap();
        if id == "BAD" {
            s.capture_baseline("Existing baseline").unwrap();
            s.save(&mut store).unwrap();
        }
    }
    store
.apply_eps(sam_domain::eps::Change {
            expected_revision: 0,
            nodes: BTreeMap::from([(
                "EPS".into(),
                sam_domain::eps::Node {
                    name: "Planning".into(),
                    parent_source_id: None,
                },
)]),
            placements: ["OWNER", "A", "B"]
.into_iter()
.map(|id| (id.into(), "EPS".into()))
.collect(),
            remove_nodes: Vec::new(),
            remove_placements: Vec::new(),
            order: None,
        })
.unwrap();
    let request = conversion::Request {
        expected_revision: 1,
        sources: BTreeMap::from([("A".into(), 1), ("B".into(), 1)]),
    };
    let bad = conversion::Request {
        sources: BTreeMap::from([("A".into(), 1), ("BAD".into(), 1)]),
..request.clone()
    };
    assert!(conversion::preview_workspace(&store, "OWNER", &bad).is_err());
    let preview = conversion::preview_workspace(&store, "OWNER", &request).unwrap();
    let wrong = PreviewCommit {
        request: request.clone(),
        preview_sha256: "0".repeat(64),
    };
    assert!(conversion::commit_workspace(&mut store, "OWNER", &wrong).is_err());
    assert_eq!(store.list().unwrap().len(), 4);
    let source = store.load("B").unwrap();
    store
.save_project_group([(1, &source.state, true)])
.unwrap();
    let mut approval = PreviewCommit {
        request,
        preview_sha256: preview.preview_sha256,
    };
    assert!(conversion::commit_workspace(&mut store, "OWNER", &approval).is_err());
    assert!(store.load("OWNER").unwrap().state.baselines.is_empty());
    approval.request.sources.insert("B".into(), 2);
    let preview = conversion::preview_workspace(&store, "OWNER", &approval.request).unwrap();
    approval.preview_sha256 = preview.preview_sha256;
    let committed = conversion::commit_workspace(&mut store, "OWNER", &approval).unwrap();
    assert_eq!(committed.revision, 2);
    drop(store);
    let store = Workspace::open_read_only(&db.0).unwrap();
    assert_eq!(
        store
.list()
.unwrap()
.into_iter()
.map(|row| row.id)
.collect::<Vec<_>>(),
        ["BAD", "OWNER"]
);
    assert!(store.load("B").is_err());
    assert_eq!(
        store.eps_directory().unwrap().placements,
        BTreeMap::from([("OWNER".into(), "EPS".into())])
);
    assert_eq!(store.history("B").unwrap(), [2, 1]);
    let owner = Session::open(&store, "OWNER").unwrap();
    assert_eq!(owner.list_baselines().len(), 2);
    for converted in preview.converted {
        let summary = owner
.list_baselines()
.into_iter()
.find(|row| row.id == converted.baseline_id)
.unwrap();
        assert_eq!(summary.display_id, converted.source_id);
        assert_eq!(summary.source_revision, Some(converted.source_revision));
    }
}

#[test]
fn match_columns_filters_and_comparison_follow_the_reviewed_guid_preference() {
    let (_db, mut store) = Database::create();
    let first_guid = "c421f4c1-7162-447f-878a-d583b648aa01";
    let second_guid = "c421f4c1-7162-447f-878a-d583b648aa02";
    let duplicate_guid = "c421f4c1-7162-447f-878a-d583b648aa03";
    let mut doc = session(
        "MATCH",
        &[
            ("OLD", "Work", 8),
            ("SAME", "Old row", 4),
            ("DUP", "Source", 4),
        ],
)
.document()
.clone();
    doc.activity_guids = BTreeMap::from([
        ("OLD".into(), first_guid.into()),
        ("SAME".into(), second_guid.into()),
        ("DUP".into(), duplicate_guid.into()),
    ]);
    let mut s = Session::new(doc).unwrap();
    s.save(&mut store).unwrap();
    let baseline = s.capture_baseline("Original {page}").unwrap();
    for slot in [
        BaselineSlot::Project,
        BaselineSlot::Primary,
        BaselineSlot::Secondary,
    ] {
        s.assign_baseline(slot, Some(&baseline)).unwrap();
    }
    s.save(&mut store).unwrap();
    let mut live = s.state().clone();
    live.document = session(
        "MATCH",
        &[
            ("NEW", "Work", 8),
            ("SAME", "Other row", 4),
            ("DA", "A", 4),
            ("DB", "B", 4),
            ("MISSING", "No source", 4),
        ],
)
.document()
.clone();
    live.document.activity_guids = BTreeMap::from([
        ("NEW".into(), format!("{{{}}}", first_guid.to_uppercase())),
        ("SAME".into(), "c421f4c1-7162-447f-878a-d583b648aa09".into()),
        ("DA".into(), duplicate_guid.into()),
        ("DB".into(), duplicate_guid.into()),
    ]);
    store
.save_project_group([(s.revision(), &live, true)])
.unwrap();
    let baseline_layout = ActivityLayout {
        columns: vec![
            Column::Id,
            Column::BlProjectMatch,
            Column::Bl1Match,
            Column::Bl2Match,
            Column::Bl3Match,
        ],
        grouping: ActivityGrouping::None,
        group_by: vec![GroupLevel::new(GroupBy::BlProjectMatch, None)],
..Default::default()
    }
.migrated();
    let by_id = Session::open(&store, "MATCH")
.unwrap()
.activity_report_for_layout(Some(&baseline_layout))
.unwrap();
    assert_eq!(
        by_id
.rows
.iter()
.find(|r| r.activity_id == "SAME")
.unwrap()
.cells[1]
.value
.as_deref(),
        Some("Yes")
);
    let prefs = store.user_preferences().unwrap();
    let mut settings = prefs.settings.clone();
    settings.baseline_match = MatchMode::from_pm_ini("MATCHBASETASKBYGUID=Y")
.unwrap()
.unwrap();
    let change = sam_domain::user_preferences::Change {
        expected_revision: prefs.revision,
        settings,
    };
    let preview = prefs.preview(&change).unwrap();
    assert!(store.apply_user_preferences(&change).is_err());
    assert!(store.commit_user_preferences(&change, "wrong").is_err());
    assert_eq!(store.user_preferences().unwrap(), prefs);
    store
.commit_user_preferences(&change, &preview.preview_sha256)
.unwrap();
    let s = Session::open(&store, "MATCH").unwrap();
    let report = s
.activity_report_for_layout(Some(&baseline_layout))
.unwrap();
    for (id, label) in [
        ("NEW", "Yes"),
        ("SAME", "No"),
        ("DA", "Ambiguous GUID"),
        ("MISSING", "Missing GUID"),
    ] {
        let row = report.rows.iter().find(|r| r.activity_id == id).unwrap();
        for cell in &row.cells[1..4] {
            assert_eq!(cell.value.as_deref(), Some(label));
        }
        assert!(row.cells[4].value.is_none());
    }
    use sam_commands::baseline_fields::{Subject, field_by_id};
    for (slot, id, expected) in [
        (BaselineSlot::Project, "dd01.bl_project_match", Some("Yes")),
        (BaselineSlot::Primary, "dd01.bl1_match", Some("Yes")),
        (BaselineSlot::Secondary, "dd01.bl2_match", Some("Yes")),
        (BaselineSlot::Tertiary, "dd01.bl3_match", None),
    ] {
        let visible = std::collections::BTreeSet::from(["NEW".into()]);
        let fields = s.baseline_fields(slot, Some(&visible)).unwrap();
        let mut activities = fields.rows.iter().filter(|row| row.subject == Subject::Activity);
        let activity = activities.next().unwrap();
        assert_eq!(activity.id, "NEW");
        assert!(activities.next().is_none());
        let field = field_by_id(id).unwrap();
        assert!(activity.fields.contains_key(id));
        assert_eq!(
            activity.cell(field).map(|cell| cell.display(field.unit)),
            expected.map(str::to_owned),
);
        assert!(!field.applies(Subject::Project, slot));
    }
    let filtered = ActivityLayout {
        filters: BTreeMap::from([(
            "Match".into(),
            filter(Column::Bl1Match, FilterOperator::Equals, "Yes"),
)]),
        active_filter: Some("Match".into()),
..baseline_layout
    }
.migrated();
    let rows = s.activity_report_for_layout(Some(&filtered)).unwrap().rows;
    assert_eq!(
        rows.into_iter()
.map(|row| row.activity_id)
.collect::<Vec<_>>(),
        ["NEW"]
);
    let comparison = s.compare_baseline(BaselineSlot::Project).unwrap();
    assert_eq!(
        comparison
.rows
.iter()
.find(|r| r.activity_id == "NEW")
.unwrap()
.baseline_activity_id
.as_deref(),
        Some("OLD")
);
    let mut definition = ReportDefinition::new("Pinned", ActivityLayout::default());
    definition.header = "{bl_project.name} | {bl3.name}".into();
    definition.footer = "{bl1.data_date} | {page}/{pages}".into();
    let (sheet, _) = s.preview_report_save("Pinned", &definition, false).unwrap();
    assert_eq!(
        sheet.page_text(&sheet.header, 2, 5, ""),
        "Original {page} | "
);
    assert_eq!(
        sheet.page_text(&sheet.footer, 2, 5, ""),
        "2036-03-03 08:00 | 2/5"
);
    assert_eq!(
        sheet.baseline_context.unwrap().project_revision,
        s.revision()
);
}

/// The standard behaviour converts a project that has baselines of its own; its baselines stay behind and the copy is the project as it
/// stands.
#[test]
fn conversion_takes_a_project_that_has_baselines_of_its_own() {
    let (_db, mut store) = Database::create();
    session("OWNER", &[("A100", "Owner", 8)]).save(&mut store).unwrap();
    let mut source = session("SRC", &[("A100", "Source", 8)]);
    source.save(&mut store).unwrap();
    source.capture_baseline("Its own baseline").unwrap();
    source.save(&mut store).unwrap();
    let request = conversion::Request { expected_revision: 1, sources: BTreeMap::from([("SRC".into(), 2)]) };
    let preview = conversion::preview_workspace(&store, "OWNER", &request).unwrap();
    assert_eq!(preview.converted.len(), 1);
    let approval = PreviewCommit { request, preview_sha256: preview.preview_sha256 };
    conversion::commit_workspace(&mut store, "OWNER", &approval).unwrap();
    let owner = Session::open(&store, "OWNER").unwrap();
    assert_eq!(owner.list_baselines().len(), 1, "the converted project is one baseline of the owner; its own baseline is not carried");
}
