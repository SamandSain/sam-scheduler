//! INTERFACE-022 part 1: the Visualizer's saved settings ride in the layout as version 5.
use sam_domain::layouts::{
    ActivityLayout, BarLabel, VisualizerRowSize, VisualizerSettings, VisualizerSort, LAYOUT_VERSION,
    MAX_VISUALIZER_LANE_LEVEL,
};

fn parse(visualizer: &str, version: u32) -> Result<ActivityLayout, String> {
    let text = format!(
        r#"{{"version":{version},"columns":["id","name"],"grouping":"none","filter":"","visualizer":{visualizer}}}"#
);
    serde_json::from_str::<ActivityLayout>(&text).map_err(|e| e.to_string())
}

#[test]
fn visualizer_settings_round_trip_and_force_version_5() {
    let layout = parse(
        r#"{"lane_level":2,"sort":"finish","critical_only":true,"hide_milestones":true,"labels":"id","row_size":"tall","hide_links":true,"hide_lane_summary":true}"#,
        5,
)
.unwrap();
    let v = &layout.visualizer;
    assert_eq!(v.lane_level, Some(2));
    assert_eq!(v.sort, VisualizerSort::Finish);
    assert!(v.critical_only && v.hide_milestones && v.hide_links && v.hide_lane_summary);
    assert_eq!(v.label(), BarLabel::Id);
    assert_eq!(v.row_size, VisualizerRowSize::Tall);
    layout.validate().unwrap();
    assert_eq!(layout.migrated().version, LAYOUT_VERSION);
    let again: ActivityLayout = serde_json::from_str(&serde_json::to_string(&layout).unwrap()).unwrap();
    assert_eq!(again, layout);
}

#[test]
fn an_older_layout_cannot_carry_visualizer_settings() {
    let err = parse(r#"{"critical_only":true}"#, 4).unwrap_err();
    assert!(err.contains("Visualizer"), "{err}");
}

#[test]
fn default_visualizer_settings_are_not_written_and_label_is_the_name() {
    let layout = ActivityLayout::default();
    assert!(layout.visualizer.is_default());
    assert!(!serde_json::to_string(&layout).unwrap().contains("visualizer"));
    assert_eq!(layout.visualizer.label(), BarLabel::Name);
    assert_eq!(layout.visualizer.lane_level, None);
}

#[test]
fn lane_level_is_limited_and_unknown_settings_are_refused() {
    let too_deep = VisualizerSettings { lane_level: Some(MAX_VISUALIZER_LANE_LEVEL + 1), ..Default::default() };
    assert!(too_deep.validate().is_err());
    assert!(VisualizerSettings { lane_level: Some(0), ..Default::default() }.validate().is_ok());
    assert!(VisualizerSettings { lane_level: Some(MAX_VISUALIZER_LANE_LEVEL), ..Default::default() }.validate().is_ok());
    assert!(parse(r#"{"unknown":1}"#, 5).is_err());
    assert!(parse(r#"{"sort":"float"}"#, 5).is_err());
}

#[test]
fn lanes_by_a_field_ride_in_the_layout_as_version_5_and_travel_with_a_shared_layout() {
    use sam_domain::layouts::VisualizerLaneBy;
    let layout = parse(r#"{"lane_by":"criticality"}"#, 5).unwrap();
    assert_eq!(layout.visualizer.lane_by, VisualizerLaneBy::Criticality);
    layout.validate().unwrap();
    let again: ActivityLayout = serde_json::from_str(&serde_json::to_string(&layout).unwrap()).unwrap();
    assert_eq!(again, layout);
    assert!(parse(r#"{"lane_by":"criticality"}"#, 4).unwrap_err().contains("Visualizer"));
    assert!(parse(r#"{"lane_by":"float"}"#, 5).is_err());
}


#[test]
fn curtains_use_reviewed_layout_storage_and_sam_plf_retains_hidden_bands() {
    use sam_commands::{LayoutChange, Session, new_document};
    use sam_domain::layouts::{CurtainFill, DateBand, VisualizerCurtain};
    let layout = ActivityLayout {
        visualizer: VisualizerSettings {
            gantt_view: true,
            curtains: vec![
                VisualizerCurtain {
                    dates: DateBand { from: "2026-11-22".into(), to: None },
                    fill: CurtainFill::Stripes, ..Default::default()
                },
                VisualizerCurtain {
                    dates: DateBand { from: "2026-11-25".into(), to: Some("2026-11-26".into()) },
                    visible: false, ..Default::default()
                },
            ],
..Default::default()
        },
..Default::default()
    }.migrated();
    let document = new_document("VIZ", "Visualizer", "2026-11-23 08:00").unwrap();
    let db = std::env::temp_dir().join(format!("visualizer-curtain-review-{}.db", std::process::id()));
    let mut workspace = sam_storage::Workspace::create(&db).unwrap();
    let mut session = Session::new(document.clone()).unwrap();
    session.save(&mut workspace).unwrap();
    let change = LayoutChange::Save { name: "Week".into(), layout: Box::new(layout.clone()), replace: false };
    let preview = session.preview_layout_change(&change).unwrap();
    assert!(session.state().activity_layouts.saved.is_empty());
    assert!(session.apply_layout_change(&change, None).is_err());
    assert!(session.apply_layout_change(&change, Some("wrong")).is_err());
    assert!(session.state().activity_layouts.saved.is_empty());
    // A moved head invalidates a client approval, and a lost write permission leaves the head unchanged.
    workspace.save(session.revision(), session.state()).unwrap();
    let head = workspace.load("VIZ").unwrap();
    session = Session::from_persisted_state(head.state, head.revision).unwrap();
    assert!(session.apply_layout_change(&change, Some(&preview.preview_sha256)).is_err());
    let preview = session.preview_layout_change(&change).unwrap();
    session.apply_layout_change(&change, Some(&preview.preview_sha256)).unwrap();
    let holder = format!("{}-other", sam_storage::locks::local_actor());
    workspace.take_project_lock("VIZ", sam_storage::locks::LockKind::Exclusive, &holder).unwrap();
    assert!(session.save(&mut workspace).is_err());
    assert!(workspace.load("VIZ").unwrap().state.activity_layouts.saved.is_empty());
    workspace.release_project_lock("VIZ", &holder, false).unwrap();
    session.save(&mut workspace).unwrap();
    assert_eq!(workspace.load("VIZ").unwrap().state.activity_layouts.current(), layout);
    assert!(session.export_layout_compat().is_err());
    let file = sam_domain::plf::PlfFile::from_bytes(&session.export_layouts_plf().unwrap()).unwrap();
    let mut opened = Session::new(document).unwrap();
    let import = LayoutChange::Import { file, replace: false };
    let preview = opened.preview_layout_change(&import).unwrap();
    opened.apply_layout_change(&import, Some(&preview.preview_sha256)).unwrap();
    assert_eq!(opened.state().activity_layouts.saved["Week"], layout);
}
