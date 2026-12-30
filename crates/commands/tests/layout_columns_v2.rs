//! Layout schema v2: column catalog, widths, frozen columns, migration and refusal.
use sam_commands::{ReportCellBasis as B, Session, new_document};
use sam_domain::layouts::{
    ActivityColumn as C, ActivityGrouping as G, ActivityLayout, ActivityLayouts, BASE_VERSION,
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
        "sam-layout-v2-{}-{}.{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        ext
))
}
fn apply(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
/// A (completed, actual dates), B (in progress), C (not started, expected finish none).
fn fixture() -> (Session, Workspace) {
    let mut d = new_document("LV2", "Layouts v2", "2116-01-06 08:00").unwrap();
    d.input.calendar.working_weekdays = vec![1, 2, 3, 4, 5, 6, 7];
    let mut s = Session::new(d).unwrap();
    for (id, name, h) in [("A", "Alpha", 2), ("B", "Bravo", 3), ("C", "Charlie", 4)] {
        apply(
            &mut s,
            json!({"command":"upsert_activity","previous_id":null,"id":id,"name":name,"wbs":"ROOT","duration_hours":h}),
);
    }
    apply(
        &mut s,
        json!({"command":"activity_progress","id":"A","status":"completed","actual_start":"2116-01-05 08:00","actual_finish":"2116-01-05 10:00","remaining_duration_hours":0}),
);
    apply(
        &mut s,
        json!({"command":"activity_progress","id":"B","status":"in_progress","actual_start":"2116-01-06 08:00","actual_finish":null,"remaining_duration_hours":2}),
);
    s.schedule().unwrap();
    let mut store = Workspace::create(&path("db")).unwrap();
    s.save(&mut store).unwrap();
    (s, store)
}
fn v1(text: &str) -> ActivityLayout {
    serde_json::from_str(text).unwrap()
}
fn all_columns() -> ActivityLayout {
    ActivityLayout {
        columns: C::ALL.to_vec(),
        grouping: G::None,
..Default::default()
    }
}
/// The full catalog includes N12 estimate columns, which save only through the reviewed layout change
fn save_reviewed(s: &mut Session, name: &str, layout: ActivityLayout) {
    let change = sam_commands::LayoutChange::Save { name: name.into(), layout: Box::new(layout), replace: false };
    let review = s.preview_layout_change(&change).unwrap();
    s.apply_layout_change(&change, Some(&review.preview_sha256)).unwrap();
}
fn row<'a>(r: &'a sam_commands::ActivityReport, id: &str) -> &'a sam_commands::ActivityReportRow {
    r.rows.iter().find(|x| x.activity_id == id).unwrap()
}
fn cell(r: &sam_commands::ActivityReport, id: &str, c: C) -> (Option<String>, B) {
    let i = r.layout.columns.iter().position(|x| *x == c).unwrap();
    let x = &row(r, id).cells[i];
    (x.value.clone(), x.basis.clone())
}

#[test]
fn version_1_layout_opens_unchanged_as_version_2_and_saves_as_version_2() {
    let old = v1(
        r#"{"columns":["finish","name","id","status"],"grouping":"none","filter":"alp","sort":{"field":"name","descending":true}}"#,
);
    assert_eq!(old.version, 1);
    // The bytes of a version 1 layout carry no version field.
    assert!(serde_json::to_value(&old).unwrap().get("version").is_none());
    let state: ActivityLayouts =
        serde_json::from_value(json!({"saved":{"Old":serde_json::to_value(&old).unwrap()},"active":"Old"}))
.unwrap();
    state.validate().unwrap();
    let opened = state.current();
    assert_eq!(opened.version, BASE_VERSION);
    assert_eq!(opened.columns, old.columns);
    assert_eq!(opened.grouping, old.grouping);
    assert_eq!(opened.filter, old.filter);
    assert_eq!(opened.sort, old.sort);
    assert!(opened.sort_then.is_empty() && opened.widths.is_empty() && opened.frozen_columns == 0);
    // Storage keeps the old bytes until the layout is saved again.
    assert_eq!(state.saved["Old"].version, 1);
    let (mut s, _) = fixture();
    s.save_activity_layout("Old", old.clone(), false).unwrap();
    let saved = &s.state().activity_layouts.saved["Old"];
    assert_eq!(saved.version, 2);
    assert_eq!(serde_json::to_value(saved).unwrap()["version"], 2);
    let r = s.activity_report().unwrap();
    assert_eq!(r.layout.columns, old.columns);
    let ids: Vec<_> = r.rows.iter().map(|x| x.activity_id.as_str()).collect();
    assert_eq!(ids, ["A"]);
}

#[test]
fn newer_or_unreadable_versions_and_unknown_columns_are_refused_in_plain_words() {
    let newer = serde_json::from_str::<ActivityLayout>(
        r#"{"version":6,"columns":["id"],"grouping":"wbs","filter":"","brand_new":1}"#,
)
.unwrap_err()
.to_string();
    // Layout version 5 exists; version 6 is newer.
    assert!(newer.contains("newer SAM Scheduler") && newer.contains("layout version 6"), "{newer}");
    assert!(newer.contains("not changed"));
    assert!(!newer.contains("unknown field"));
    let bad_version = serde_json::from_str::<ActivityLayout>(
        r#"{"version":"two","columns":["id"],"grouping":"wbs","filter":""}"#,
)
.unwrap_err()
.to_string();
    assert!(bad_version.contains("unreadable version"), "{bad_version}");
    let unknown = serde_json::from_str::<ActivityLayout>(
        r#"{"version":2,"columns":["id","percent_of_nothing"],"grouping":"wbs","filter":""}"#,
)
.unwrap_err()
.to_string();
    assert!(unknown.contains("column SAM does not offer"), "{unknown}");
    assert!(unknown.contains("Free Float (h)") && unknown.contains("not changed"), "{unknown}");
    let unknown_setting = serde_json::from_str::<ActivityLayout>(
        r#"{"columns":["id"],"grouping":"wbs","filter":"","colour":"red"}"#,
)
.unwrap_err()
.to_string();
    assert!(unknown_setting.contains("setting SAM does not offer"), "{unknown_setting}");
    let mut zero = ActivityLayout::default();
    zero.version = 0;
    assert!(zero.validate().unwrap_err().contains("not one this SAM Scheduler reads"));
}

#[test]
fn a_stored_newer_layout_refuses_to_load() {
    // A newer SAM wrote this layout into the saved state; this build cannot read it, and
    // loading it changes nothing.
    let text = r#"{"saved":{"Future":{"version":9,"columns":["id"],"grouping":"wbs","filter":""}},"active":null}"#;
    let err = serde_json::from_str::<ActivityLayouts>(text).unwrap_err().to_string();
    assert!(err.contains("newer SAM Scheduler"), "{err}");
}

#[test]
fn widths_frozen_columns_and_version_rules_are_validated() {
    let (mut s, _) = fixture();
    let mut layout = ActivityLayout {
        columns: vec![C::Id, C::Name, C::EarlyStart, C::FreeFloatHours],
        grouping: G::None,
..Default::default()
    };
    layout.widths.insert(C::Name, 300);
    layout.widths.insert(C::EarlyStart, 40);
    layout.frozen_columns = 2;
    s.save_activity_layout("Wide", layout.clone(), false).unwrap();
    let saved = s.state().activity_layouts.saved["Wide"].clone();
    assert_eq!(saved, layout);
    assert_eq!(saved.width_of(C::Name), 300);
    assert_eq!(saved.width_of(C::Id), C::Id.default_width());
    let json = serde_json::to_string(&saved).unwrap();
    assert_eq!(serde_json::from_str::<ActivityLayout>(&json).unwrap(), saved);
    let before = serde_json::to_vec(s.state()).unwrap();
    let mut bad = |f: &dyn Fn(&mut ActivityLayout), words: &str| {
        let mut l = layout.clone();
        f(&mut l);
        let e = s.save_activity_layout("Bad", l, false).unwrap_err().to_string();
        assert!(e.contains(words), "{e}");
    };
    bad(&|l| { l.widths.insert(C::Name, 39); }, "width must be between 40 and 600");
    bad(&|l| { l.widths.insert(C::Name, 601); }, "width must be between 40 and 600");
    bad(&|l| { l.widths.insert(C::Status, 100); }, "not a column of this layout");
    bad(&|l| l.frozen_columns = 4, "Freeze fewer columns");
    bad(&|l| l.columns = vec![C::Id, C::Id], "unique");
    bad(&|l| { l.version = 1; }, "version 1 layout cannot show Early Start");
    bad(&|l| { l.version = 1; l.columns = vec![C::Id, C::Name]; l.widths.clear(); l.frozen_columns = 1; }, "cannot carry column widths or frozen columns");
    assert_eq!(serde_json::to_vec(s.state()).unwrap(), before);
    // The limits themselves are accepted.
    let mut edge = layout.clone();
    edge.widths.insert(C::Name, 600);
    s.save_activity_layout("Wide", edge, true).unwrap();
}

#[test]
fn each_catalog_column_reports_its_value_and_basis() {
    let (mut s, _) = fixture();
    save_reviewed(&mut s, "All", all_columns());
    let r = s.activity_report().unwrap();
    assert_eq!(r.layout.columns.len(), C::ALL.len());
    for row in &r.rows {
        assert_eq!(row.cells.len(), C::ALL.len());
    }
    // Shared-server columns are blank without accounts (ACTIVITIES-020/021: standalone keeps no discussion or owner).
    assert_eq!(cell(&r, "B", C::Owner), (None, B::NotApplicable));
    assert_eq!(cell(&r, "B", C::UnreadComments), (None, B::NotApplicable));
    // Identity and input columns.
    assert_eq!(cell(&r, "B", C::Name), (Some("Bravo".into()), B::Input));
    assert_eq!(cell(&r, "B", C::WbsName).1, B::Input);
    assert_eq!(cell(&r, "B", C::ActivityType), (Some("task_dependent".into()), B::Input));
    assert_eq!(cell(&r, "B", C::Calendar).1, B::Input);
    assert_eq!(cell(&r, "B", C::DurationType).1, B::Input);
    assert_eq!(cell(&r, "B", C::AutoComputeActuals), (Some("No".into()), B::Input));
    assert_eq!(sam_domain::compat_layout::field_of(C::AutoComputeActuals), Some("auto_compute_act_flag"));
    // Remaining duration: the stored remaining when progressed (0 once completed), the original
    // when the activity was never progressed.
    assert_eq!(cell(&r, "B", C::RemainingDurationHours).0.as_deref(), Some("2"));
    assert_eq!(cell(&r, "C", C::RemainingDurationHours), (Some("4".into()), B::Input));
    assert_eq!(cell(&r, "A", C::RemainingDurationHours), (Some("0".into()), B::Input));
    // Actual dates carry the Actual basis and are blank when none exists.
    assert_eq!(cell(&r, "A", C::ActualStart), (Some("2116-01-05 08:00".into()), B::Actual));
    assert_eq!(cell(&r, "A", C::ActualFinish), (Some("2116-01-05 10:00".into()), B::Actual));
    assert_eq!(cell(&r, "B", C::ActualFinish).0, None);
    assert_eq!(cell(&r, "C", C::ActualStart).0, None);
    // Early and late dates are the ordinary CPM values.
    for col in [C::EarlyStart, C::EarlyFinish, C::LateStart, C::LateFinish] {
        let (v, basis) = cell(&r, "C", col);
        assert!(v.is_some(), "{col:?}");
        assert_eq!(basis, B::IndependentCpm);
    }
    // Free float: calculated, and not applicable once completed.
    assert_eq!(cell(&r, "C", C::FreeFloatHours).1, B::IndependentCpm);
    assert_eq!(cell(&r, "A", C::FreeFloatHours).1, B::NotApplicable);
    // Existing columns keep their meaning: Start is the actual date when one exists.
    assert_eq!(cell(&r, "A", C::Start), (Some("2116-01-05 08:00".into()), B::Actual));
    assert_eq!(cell(&r, "C", C::Start).1, B::IndependentCpm);
    assert_eq!(cell(&r, "C", C::ExpectedFinish).0, None);
    // A constraint's date is a column of its own beside its kind.
    assert_eq!([cell(&r, "C", C::PrimaryConstraintDate).0, cell(&r, "C", C::SecondaryConstraintDate).0], [None, None]);
    s.execute(sam_commands::Command::FinishOnOrBefore { id: "C".into(), date: Some("2116-02-05 17:00".into()) }).unwrap();
    let r = s.activity_report().unwrap();
    assert_eq!(cell(&r, "C", C::PrimaryConstraint).0.as_deref(), Some("finish_on_or_before"));
    assert_eq!(cell(&r, "C", C::PrimaryConstraintDate), (Some("2116-02-05 17:00".into()), B::Input));
    for (field, column) in [("cstr_date", C::PrimaryConstraintDate), ("cstr_date2", C::SecondaryConstraintDate)] {
        assert_eq!((sam_domain::compat_layout::field_of(column), sam_domain::compat_layout::column_of(field)), (Some(field), Some(column)));
    }
}

#[test]
fn catalog_columns_sort_with_blanks_last_and_report_without_a_calculation() {
    let (mut s, _) = fixture();
    let mut l = all_columns();
    l.sort = Some(sam_domain::layouts::ActivitySort { field: C::ActualStart, descending: false, custom: None });
    l.sort_then = vec![sam_domain::layouts::ActivitySort { field: C::RemainingDurationHours, descending: true, custom: None }];
    save_reviewed(&mut s, "Sorted", l);
    let r = s.activity_report().unwrap();
    let ids: Vec<_> = r.rows.iter().map(|x| x.activity_id.as_str()).collect();
    // A (05 Jan) then B (06 Jan), then C (no actual start).
    assert_eq!(ids, ["A", "B", "C"]);
    let mut by_free = all_columns();
    by_free.sort = Some(sam_domain::layouts::ActivitySort { field: C::FreeFloatHours, descending: true, custom: None });
    save_reviewed(&mut s, "Free", by_free);
    let r = s.activity_report().unwrap();
    assert_eq!(r.rows.last().unwrap().activity_id, "A"); // completed: blank sorts last
    // A project with no calculation: calculated columns say not calculated, never zero.
    let mut d = new_document("NOCALC", "No calculation", "2116-01-06 08:00").unwrap();
    d.input.calendar.working_weekdays = vec![1, 2, 3, 4, 5, 6, 7];
    let mut p = Session::new(d).unwrap();
    apply(&mut p, json!({"command":"upsert_activity","previous_id":null,"id":"Z","name":"Zulu","wbs":"ROOT","duration_hours":1}));
    save_reviewed(&mut p, "All", all_columns());
    let r = p.activity_report().unwrap();
    // r29 (provisional dates): an activity not yet scheduled shows where it would start, from the data date, marked as
    // the last Schedule's display dates, not as a calculation; a float is never shown as a number before a Schedule.
    assert_eq!(cell(&r, "Z", C::EarlyStart), (Some("2116-01-06 08:00".into()), B::LastSchedule));
    assert_eq!(cell(&r, "Z", C::FreeFloatHours).0, None);
}

#[test]
fn saved_version_2_layout_reopens_identically_after_commit() {
    let (mut s, mut store) = fixture();
    let mut layout = all_columns();
    layout.columns.rotate_left(3);
    layout.columns.sort_by_key(|c| *c != C::Id); // Activity ID first
    layout.widths.insert(C::Name, 333);
    layout.frozen_columns = 2;
    save_reviewed(&mut s, "Mine", layout.clone());
    s.save(&mut store).unwrap();
    let reopened = Session::open(&store, "LV2").unwrap();
    let saved = &reopened.state().activity_layouts.saved["Mine"];
    assert_eq!(*saved, layout.migrated());
    let r = reopened.activity_report().unwrap();
    assert_eq!(r.layout, layout.migrated());
    assert_eq!(r.layout.frozen_columns, 2);
    assert_eq!(r.layout.width_of(C::Name), 333);
}
