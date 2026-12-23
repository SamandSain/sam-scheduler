use sam_commands::{ReportCellBasis, Session, new_document};
use sam_domain::{
    layouts::{ActivityColumn as C, ActivityGrouping as G, ActivityLayout},
    sha256,
};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
static NEXT: AtomicUsize = AtomicUsize::new(0);
fn path(ext: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "sam-layout-{}-{}.{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        ext
))
}
fn bytes(v: &impl serde::Serialize) -> Vec<u8> {
    serde_json::to_vec(v).unwrap()
}
fn apply(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
fn fixture() -> (Session, Workspace) {
    let mut d = new_document("LAY", "Layouts", "2116-01-06 08:00").unwrap();
    d.input.calendar.working_weekdays = vec![1, 2, 3, 4, 5, 6, 7];
    let mut s = Session::new(d).unwrap();
    for (id, name, h) in [("B", "Bravo", 3), ("A", "Alpha", 2)] {
        apply(
            &mut s,
            json!({"command":"upsert_activity","previous_id":null,"id":id,"name":name,"wbs":"ROOT","duration_hours":h}),
);
    }
    let mut store = Workspace::create(&path("db")).unwrap();
    s.save(&mut store).unwrap();
    (s, store)
}
fn layout() -> ActivityLayout {
    ActivityLayout {
        columns: vec![C::Finish, C::Name, C::Id, C::TotalFloatHours],
        grouping: G::None,
        filter: "ALP".into(),
        sort: None,
        sort_then: Vec::new(),
..Default::default()
    }
}
#[test]
fn saved_sort_orders_rows_and_old_layout_json_remains_compatible() {
    let (mut s, _) = fixture();
    let old = serde_json::to_value(ActivityLayout::default()).unwrap();
    assert!(old.get("sort").is_none());
    assert_eq!(serde_json::from_value::<ActivityLayout>(old).unwrap(), ActivityLayout::default());
    let mut view = ActivityLayout { grouping: G::None, ..Default::default() };
    view.sort = Some(sam_domain::layouts::ActivitySort { field: C::Name, descending: true, custom: None });
    s.save_activity_layout("Descending names", view, false).unwrap();
    let report = s.activity_report().unwrap();
    assert_eq!(report.rows.iter().map(|r| r.activity_id.as_str()).collect::<Vec<_>>(), ["B", "A"]);
    assert!(s.undo());
    let report = s.activity_report().unwrap();
    assert_eq!(report.rows.iter().map(|r| r.activity_id.as_str()).collect::<Vec<_>>(), ["A", "B"]);
}
#[test]
fn csv_export_follows_selected_layout_and_refuses_overwrite() {
    let (mut s, mut store) = fixture();
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":"A","id":"A","name":"Alpha, \"quoted\"","wbs":"ROOT","duration_hours":2}),
);
    s.save_activity_layout("Review", layout(), false).unwrap();
    s.save(&mut store).unwrap();
    let state = bytes(s.state());
    let output = path("csv");
    s.export_activity_layout_csv(&output).unwrap();
    let raw = std::fs::read(&output).unwrap();
    assert_eq!(
        String::from_utf8(raw.clone()).unwrap(),
        "\"Finish\",\"Activity Name\",\"Activity ID\",\"Total Float (h)\"\r\n\"\",\"Alpha, \"\"quoted\"\"\",\"A\",\"\"\r\n"
);
    assert!(s.export_activity_layout_csv(&output).is_err());
    assert_eq!(std::fs::read(&output).unwrap(), raw);
    assert_eq!(bytes(s.state()), state);
}
#[test]
fn csv_view_scope_and_formula_refusal_are_read_only() {
    let (mut s, _) = fixture();
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":"A","id":"A","name":"  =1+1","wbs":"ROOT","duration_hours":2}),
);
    let before = bytes(s.state());
    let unsafe_path = path("csv");
    let err = s
.export_activity_layout_csv_for_view(&unsafe_path, Some(&ActivityLayout::default()), "=1+1")
.unwrap_err();
    assert!(err.contains("spreadsheet"));
    assert!(err.contains("activity \"A\", column Activity Name"));
    assert!(!unsafe_path.exists());
    let safe_path = path("csv");
    s.export_activity_layout_csv_for_view(&safe_path, Some(&ActivityLayout::default()), "Bravo")
.unwrap();
    let csv = std::fs::read_to_string(safe_path).unwrap();
    assert!(csv.contains("Bravo"));
    assert!(!csv.contains("=1+1"));
    assert_eq!(bytes(s.state()), before);
}
#[test]
fn csv_refusal_identifies_unsafe_activity_and_column_without_creating_file() {
    for value in [" =1+1", "  +12", "-3+1", "-cmd", "@cmd"] {
        let (mut s, _) = fixture();
        apply(
            &mut s,
            json!({"command":"upsert_activity","previous_id":"B","id":"B","name":value,"wbs":"ROOT","duration_hours":3}),
);
        let before = bytes(s.state());
        let output = path("csv");
        let err = s.export_activity_layout_csv(&output).unwrap_err();
        assert!(
            err.contains("activity \"B\", column Activity Name"),
            "{err}"
);
        assert!(!output.exists());
        assert_eq!(bytes(s.state()), before);
    }
}
#[test]
fn csv_control_character_names_are_rejected_before_export() {
    for value in ["\tvalue", " \rvalue", "\nvalue", "Deck\r\nlevel 2"] {
        let (mut s, _) = fixture();
        let before = bytes(s.state());
        let cmd = serde_json::from_value(json!({"command":"upsert_activity","previous_id":"B","id":"B","name":value,"wbs":"ROOT","duration_hours":3})).unwrap();
        assert!(s.execute(cmd).unwrap_err().contains("control characters"));
        assert_eq!(bytes(s.state()), before);
    }
}
#[test]
fn transient_layout_report_is_read_only_validated_and_create_only() {
    let (mut s, mut store) = fixture();
    s.save_activity_layout("Stored", ActivityLayout::default(), false)
.unwrap();
    s.save(&mut store).unwrap();
    let before = bytes(s.state());
    let revision = s.revision();
    let report = s.activity_report_for_layout(Some(&layout())).unwrap();
    assert!(report.layout_preview);
    assert_eq!(report.layout_name, None);
    assert!(!report.working_copy);
    assert_eq!(report.rows.len(), 1);
    assert_eq!(report.rows[0].activity_id, "A");
    assert_eq!(report.rows[0].cells[1].value.as_deref(), Some("Alpha"));
    assert_eq!(report.state_sha256, sha256(&before));
    assert_eq!(bytes(s.state()), before);
    assert_eq!(s.revision(), revision);
    let mut bad = layout();
    bad.columns.clear();
    assert!(s.activity_report_for_layout(Some(&bad)).is_err());
    let p = path("json");
    s.export_activity_report_for_layout(&p, Some(&layout()))
.unwrap();
    let original = std::fs::read(&p).unwrap();
    assert!(s.export_activity_report_for_layout(&p, None).is_err());
    assert_eq!(std::fs::read(&p).unwrap(), original);
    let saved = s.activity_report().unwrap();
    assert!(!saved.layout_preview);
    assert_eq!(saved.layout_name.as_deref(), Some("Stored"));
    assert_eq!(saved.rows.len(), 2);
}
#[test]
fn quick_find_narrows_saved_or_preview_filter_without_entering_layout_state() {
    let (mut s, mut store) = fixture();
    s.save_activity_layout("Narrow", layout(), false).unwrap();
    s.save(&mut store).unwrap();
    let original = bytes(s.state());
    let r = s.activity_report_for_view(None, "BRAV").unwrap();
    assert!(r.rows.is_empty());
    assert_eq!(r.layout.filter, "ALP");
    assert_eq!(r.quick_find, "BRAV");
    assert_eq!(r.layout_name.as_deref(), Some("Narrow"));
    assert!(!r.layout_preview);
    assert_eq!(s.activity_report_for_view(None, "").unwrap().rows.len(), 1);
    assert_eq!(
        s.activity_report_for_view(Some(&ActivityLayout::default()), "BRAV")
.unwrap()
.rows[0]
.activity_id,
        "B"
);
    assert!(s.activity_report_for_view(None, "bad\nfind").is_err());
    assert!(s.activity_report_for_view(None, &"x".repeat(257)).is_err());
    let out = path("json");
    s.export_activity_report_for_view(&out, None, "BRAV")
.unwrap();
    let r: Value = serde_json::from_slice(&std::fs::read(out).unwrap()).unwrap();
    assert_eq!(r["quick_find"], "BRAV");
    assert_eq!(r["layout"]["filter"], "ALP");
    assert_eq!(bytes(s.state()), original);
}
#[test]
fn presentation_preserves_document_calculation_baselines_and_undo_reopen() {
    let (mut s, mut store) = fixture();
    s.schedule().unwrap();
    s.save(&mut store).unwrap();
    s.capture_baseline("Frozen").unwrap();
    s.save(&mut store).unwrap();
    let before = bytes(s.state());
    let document = bytes(s.document());
    let calc = bytes(&s.state().calculation);
    let baselines = bytes(&s.state().baselines);
    s.save_activity_layout("Review", layout(), false).unwrap();
    assert!(s.activity_report().unwrap().working_copy);
    assert_eq!(bytes(s.document()), document);
    assert_eq!(bytes(&s.state().calculation), calc);
    assert_eq!(bytes(&s.state().baselines), baselines);
    assert!(s.undo());
    assert_eq!(bytes(s.state()), before);
    assert!(s.redo());
    let rev = s.save(&mut store).unwrap();
    let reopened = Session::open(&store, "LAY").unwrap();
    let report = reopened.activity_report().unwrap();
    assert!(!report.working_copy);
    assert_eq!(report.revision, rev);
    assert_eq!(report.document_sha256, sha256(&document));
    assert_eq!(report.state_sha256, sha256(&bytes(reopened.state())));
    assert_eq!(report.rows.len(), 1);
    assert_eq!(report.rows[0].activity_id, "A");
    assert_eq!(
        report.rows[0].cells[0].value.as_deref(),
        Some("2116-01-06 10:00")
);
    assert_eq!(
        report.rows[0].cells[0].basis,
        ReportCellBasis::IndependentCpm
);
    assert_eq!(bytes(&reopened.state().baselines), baselines);
}
#[test]
fn malformed_layouts_collisions_and_unknown_records_are_atomic() {
    let (mut s, mut store) = fixture();
    let before = bytes(s.state());
    for bad in [
        ActivityLayout {
            columns: vec![],
..layout()
        },
        ActivityLayout {
            columns: vec![C::Id, C::Id],
..layout()
        },
        ActivityLayout {
            columns: vec![C::Name],
..layout()
        },
        ActivityLayout {
            filter: "\n".into(),
..layout()
        },
    ] {
        assert!(s.save_activity_layout("Bad", bad, false).is_err());
        assert_eq!(bytes(s.state()), before);
    }
    assert!(s.save_activity_layout(" padded ", layout(), false).is_err());
    assert!(s.save_activity_layout("New", layout(), true).is_err());
    assert!(s.select_activity_layout(Some("Missing")).is_err());
    assert!(s.delete_activity_layout("Missing").is_err());
    assert_eq!(bytes(s.state()), before);
    s.save_activity_layout("Review", layout(), false).unwrap();
    s.save(&mut store).unwrap();
    let saved = bytes(s.state());
    assert!(
        s.save_activity_layout("Review", ActivityLayout::default(), false)
.is_err()
);
    assert_eq!(bytes(s.state()), saved);
    let malformed = br#"{"columns":["id"],"grouping":"none","filter":"","unknown":true}"#;
    assert!(sam_domain::strict_json::parse::<ActivityLayout>(malformed).is_err());
    assert!(
        sam_domain::strict_json::parse::<ActivityLayout>(
            br#"{"columns":["id"],"grouping":"none","filter":"","filter":"A"}"#
)
.is_err()
);
    let mut bad = s.state().clone();
    bad.activity_layouts.active = Some("Missing".into());
    assert!(store.save(s.revision(), &bad).is_err());
    assert_eq!(bytes(Session::open(&store, "LAY").unwrap().state()), saved);
}
#[test]
fn reports_distinguish_actual_missing_completed_and_empty_filters() {
    let (mut s, _) = fixture();
    let report = s.activity_report().unwrap();
    assert!(report.calculation.is_none());
    // r29 (the walk's D1): before the first Schedule the screens show where the reference puts a new activity, marked as
    // not SAM's calculation (the CSV export leaves it blank).
    assert_eq!(report.rows[0].cells[3].basis, ReportCellBasis::LastSchedule);
    assert!(report.rows[0].cells[3].value.is_some());
    apply(
        &mut s,
        json!({"command":"activity_progress","id":"A","status":"completed","actual_start":"2116-01-05 08:00","actual_finish":"2116-01-05 10:00","remaining_duration_hours":0}),
);
    let report = s.activity_report().unwrap();
    assert_eq!(report.rows[0].cells[3].basis, ReportCellBasis::Actual);
    assert_eq!(
        report.rows[0].cells[5].basis,
        ReportCellBasis::NotApplicable
);
    s.save_activity_layout(
        "Empty",
        ActivityLayout {
            filter: "no match".into(),
..layout()
        },
        false,
)
.unwrap();
    let report = s.activity_report().unwrap();
    assert_eq!(report.total_activity_count, 2);
    assert_eq!(report.matched_activity_count, 0);
    assert!(report.groups.is_empty());
}
#[test]
fn stale_writer_recovery_backup_and_create_only_report() {
    let (mut s, mut store) = fixture();
    let mut stale = Session::open(&store, "LAY").unwrap();
    let rev = s.revision();
    s.save_activity_layout("Review", layout(), false).unwrap();
    s.save(&mut store).unwrap();
    stale
.save_activity_layout("Other", layout(), false)
.unwrap();
    assert!(stale.save(&mut store).unwrap_err().contains("conflict"));
    assert!(stale.dirty());
    let backup = path("backup.db");
    store.backup(&backup).unwrap();
    let backed = Workspace::open_read_only(&backup).unwrap();
    assert_eq!(
        Session::open(&backed, "LAY")
.unwrap()
.state()
.activity_layouts,
        s.state().activity_layouts
);
    let output = path("report.json");
    s.export_activity_report(&output).unwrap();
    let raw = std::fs::read(&output).unwrap();
    assert!(s.export_activity_report(&output).is_err());
    assert_eq!(std::fs::read(&output).unwrap(), raw);
    s.restore(&store, rev).unwrap();
    assert!(s.state().activity_layouts.is_empty());
    assert!(s.undo());
    assert_eq!(s.state().activity_layouts.active.as_deref(), Some("Review"));
    s.delete_activity_layout("Review").unwrap();
    assert!(s.state().activity_layouts.is_empty());
    assert!(s.undo());
    // SAM's own project file keeps the layouts since 0.4.8 (it refused a project that had any).
    let file = path("inputs.json");
    s.export_project(&file).unwrap();
    assert_eq!(sam_commands::import_session(&file).unwrap().state().activity_layouts.active.as_deref(), Some("Review"));
}
#[test]
fn opaque_source_data_survives_layout_changes_without_widening_guards() {
    let (s, _) = fixture();
    let mut d = s.document().clone();
    let source = sam_exchange::project_export::export(&d, "2026-11-08", "CAD")
.unwrap()
.bytes;
    d.source_xer = Some(sam_domain::workspace::XerSource {
        encoding: "windows1252".into(),
        sha256: sha256(&source),
        bytes: source.clone(),
    });
    d.input.activities[0]
.constraints
.push(json!({"unknown_future_constraint":1}));
    // Unsupported schedule inputs remain structurally recoverable and reportable as inputs.
    let mut s = Session::new(d).unwrap();
    let original = bytes(s.document());
    assert!(s.schedule().is_err());
    s.save_activity_layout("Opaque", layout(), false).unwrap();
    assert_eq!(bytes(s.document()), original);
    assert_eq!(s.document().source_xer.as_ref().unwrap().bytes, source);
    assert!(s.activity_report().unwrap().calculation.is_none());
    assert!(s.schedule().is_err());
}
