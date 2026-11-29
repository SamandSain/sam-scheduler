//! data: saved with the project, read back, kept through Update and Rename, changed only through the reviewed baseline
//! route, guarded in Admin Categories. Written with the work; run once at the end of the whole build.
use sam_commands::{Session, baseline_network as network, lan::ProjectRevision, new_document};
use sam_domain::baselines::{Baseline, BaselineMeta, BaselineSlot};
use sam_storage::Workspace;
use serde_json::json;

fn project(store: &mut Workspace) -> Session {
    let mut s = Session::new(new_document("BMETA", "Baseline details", "2031-02-03 08:00").unwrap()).unwrap();
    s.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8})).unwrap()).unwrap();
    s.schedule().unwrap();
    s.save(store).unwrap();
    s
}

fn store() -> (Workspace, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("sam-baseline-meta-{}-{}.db", std::process::id(), rand_suffix()));
    (Workspace::create(&path).unwrap(), path)
}

fn rand_suffix() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn added(at: &str) -> BaselineMeta {
    BaselineMeta { date_added: Some(at.into()), ..BaselineMeta::default() }
}

#[test]
fn a_captured_baseline_keeps_its_date_added_and_a_type_set_later_without_changing_its_id_or_slots() {
    let (mut store, _path) = store();
    let mut s = project(&mut store);
    let id = s.capture_baseline_with("Approved", added("2031-02-03 09:15")).unwrap();
    s.assign_baseline(BaselineSlot::Primary, Some(&id)).unwrap();
    s.save(&mut store).unwrap();
    let summary = s.list_baselines().into_iter().find(|b| b.id == id).unwrap();
    assert_eq!(summary.date_added.as_deref(), Some("2031-02-03 09:15"));
    assert_eq!((summary.baseline_type.as_deref(), summary.last_update.as_deref()), (None, None));
    s.set_baseline_meta(&id, BaselineMeta { baseline_type: Some("Customer Sign-Off".into()), ..added("2031-02-03 09:15") }).unwrap();
    assert!(s.state().baselines.contains_key(&id), "the details sit beside the frozen snapshot: the ID stays");
    assert_eq!(s.state().baseline_assignments.get(&BaselineSlot::Primary), Some(&id));
    assert!(s.undo());
    assert_eq!(s.state().baselines[&id].baseline_type, None, "Undo restores");
    assert!(s.redo());
    s.save(&mut store).unwrap();
    let reopened = Session::open(&store, "BMETA").unwrap();
    assert_eq!(reopened.state().baselines[&id].baseline_type.as_deref(), Some("Customer Sign-Off"));
    assert_eq!(reopened.state().baselines[&id].date_added.as_deref(), Some("2031-02-03 09:15"));
}

#[test]
fn bad_details_are_refused_in_words() {
    let (mut store, _path) = store();
    let mut s = project(&mut store);
    assert!(s.capture_baseline_with("Bad date", added("3 Feb 2031")).unwrap_err().contains("Date Added"));
    let id = s.capture_baseline("Fine").unwrap();
    let blank = BaselineMeta { baseline_type: Some(" ".into()), ..BaselineMeta::default() };
    assert!(s.set_baseline_meta(&id, blank).is_err());
    assert!(s.set_baseline_meta("missing", BaselineMeta::default()).is_err());
}

#[test]
fn update_through_the_reviewed_route_sets_last_update_date_and_keeps_type_and_date_added() {
    let (mut store, _path) = store();
    let mut s = project(&mut store);
    let id = s.capture_baseline_with("Plan", BaselineMeta { baseline_type: Some("Initial Plan".into()), ..added("2031-02-03 09:00") }).unwrap();
    s.save(&mut store).unwrap();
    s.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":"A","id":"A","name":"A","wbs":"ROOT","duration_hours":16})).unwrap()).unwrap();
    s.schedule().unwrap();
    s.save(&mut store).unwrap();
    let request = network::Request {
        expected_revision: s.revision(),
        changes: vec![
            network::Change::Update { id: id.clone(), options: None },
            network::Change::Details {
                target: network::Selection::Replaced,
                meta: BaselineMeta { last_update: Some("2031-02-10 17:45".into()), baseline_type: Some("Initial Plan".into()), ..added("2031-02-03 09:00") },
            },
        ],
    };
    let (preview, _) = network::preview(ProjectRevision { revision: s.revision(), state: s.state().clone() }, &request).unwrap();
    let saved = network::commit_workspace(&mut store, "BMETA", &sam_commands::lan::PreviewCommit { request, preview_sha256: preview.preview_sha256 }).unwrap();
    let after = saved.state.baselines.values().next().unwrap();
    assert_eq!(after.last_update.as_deref(), Some("2031-02-10 17:45"));
    assert_eq!(after.baseline_type.as_deref(), Some("Initial Plan"));
    assert_eq!(after.date_added.as_deref(), Some("2031-02-03 09:00"));
}

#[test]
fn rename_and_copy_keep_reference_rules_for_the_details() {
    let (mut store, _path) = store();
    let mut s = project(&mut store);
    let id = s.capture_baseline_with("Original", BaselineMeta { baseline_type: Some("Mid-Project Status".into()), ..added("2031-02-03 09:00") }).unwrap();
    let renamed = s.rename_baseline(&id, "Renamed").unwrap();
    assert_eq!(s.state().baselines[&renamed].meta(), BaselineMeta { baseline_type: Some("Mid-Project Status".into()), ..added("2031-02-03 09:00") });
    let copy = s.copy_baseline_with(&renamed, None, Some("2031-02-04 12:00")).unwrap();
    let copied = &s.state().baselines[&copy];
    assert_eq!(copied.baseline_type.as_deref(), Some("Mid-Project Status"), "a copy keeps the type");
    assert_eq!(copied.date_added.as_deref(), Some("2031-02-04 12:00"), "a copy is a new baseline");
    assert_eq!(copied.last_update, None);
}

#[test]
fn older_capsules_without_details_still_read_and_new_ones_round_trip() {
    let older = json!({"snapshot_json": "{}"});
    let capsule: Baseline = serde_json::from_value(older).unwrap();
    assert_eq!(capsule.meta(), BaselineMeta::default());
    let with = capsule.with_meta(BaselineMeta { baseline_type: Some("What-if Project Plan".into()), ..added("2031-01-01 00:00") });
    let text = serde_json::to_string(&with).unwrap();
    assert!(text.contains("\"baseline_type\":\"What-if Project Plan\"") && text.contains("\"date_added\""));
    let back: Baseline = serde_json::from_str(&text).unwrap();
    assert_eq!(back, with);
    let plain = serde_json::to_string(&back.with_meta(BaselineMeta::default())).unwrap();
    assert!(!plain.contains("baseline_type") && !plain.contains("date_added"), "no details, no new keys: {plain}");
}

#[test]
fn admin_categories_keeps_a_baseline_type_in_use() {
    let (mut store, _path) = store();
    let mut s = project(&mut store);
    s.capture_baseline_with("Signed", BaselineMeta { baseline_type: Some("Customer Sign-Off".into()), ..BaselineMeta::default() }).unwrap();
    s.save(&mut store).unwrap();
    let usage = sam_commands::admin_categories::workspace_usage(&store).unwrap();
    assert!(usage.baseline_types.contains("Customer Sign-Off"));
    assert!(sam_domain::baselines::types_in_use(s.state()).contains("Customer Sign-Off"));
}

#[test]
fn compat_dates_read_as_sam_keeps_them() {
    use sam_domain::baselines::compat_minute;
    assert_eq!(compat_minute("2026-11-19T08:30:00").as_deref(), Some("2026-11-19 08:30"));
    assert_eq!(compat_minute("2026-11-19 08:30").as_deref(), Some("2026-11-19 08:30"));
    assert_eq!(compat_minute("2026-11-19").as_deref(), Some("2026-11-19 00:00"));
    assert_eq!(compat_minute(""), None);
    assert_eq!(compat_minute("soon"), None);
}
