//! Layout schema v4: the Gantt chart's bars, relationship lines and timescale saved in a layout.
use sam_commands::{Session, new_document};
use sam_domain::layouts::{
    ActivityLayout, ActivityLayouts, BarKind, BarLabel, BarRow, BASE_VERSION, FILTER_VERSION, GANTT_VERSION,
    TimescaleFormat, TimescaleInterval,
};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
static NEXT: AtomicUsize = AtomicUsize::new(0);
fn path() -> PathBuf {
    std::env::temp_dir().join(format!("sam-layout-gantt-{}-{}.db", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)))
}
fn apply(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
fn fixture() -> (Session, Workspace) {
    let mut d = new_document("LGT", "Gantt layouts", "2116-01-06 08:00").unwrap();
    d.input.calendar.working_weekdays = vec![1, 2, 3, 4, 5, 6, 7];
    let mut s = Session::new(d).unwrap();
    for (id, h) in [("A", 8), ("B", 16)] {
        apply(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":h}));
    }
    s.schedule().unwrap();
    let mut store = Workspace::create(&path()).unwrap();
    s.save(&mut store).unwrap();
    (s, store)
}
const FULL: &str = r##"{"version":4,"columns":["id","name","start","finish"],"grouping":"wbs","filter":"",
 "gantt":{"bars":{"baseline":{"show":true,"color":"#112233","row":"top","label":"name","label_side":"left"},
   "critical":{"color":"#FF0000"},"milestone":{"show":false}},
  "relationship_lines":false,
  "timescale":{"interval":"month","date_format":"iso","start":"2116-01-01","finish":"2116-03-31"}}}"##;
fn layout(text: &str) -> ActivityLayout {
    serde_json::from_str(text).unwrap()
}

#[test]
fn gantt_settings_save_reopen_equal_and_default_drawing_is_unchanged() {
    let l = layout(FULL);
    assert_eq!(l.version, 4);
    let b = l.gantt.resolved(BarKind::Baseline);
    assert!(b.show && b.color == "#112233" && b.row == BarRow::Top && b.label == BarLabel::Name);
    assert_eq!(l.gantt.timescale.interval, TimescaleInterval::Month);
    assert_eq!(l.gantt.timescale.date_format, TimescaleFormat::Iso);
    // A bar the layout does not mention keeps SAM's default drawing, its label the standard: the Classic Schedule Layout names
    // each activity's bar on its right.
    let planned = l.gantt.resolved(BarKind::Planned);
    assert!(planned.show && planned.color == "#468968" && planned.row == BarRow::Middle && planned.label == BarLabel::Name, "{planned:?}");
    let (mut s, mut store) = fixture();
    s.save_activity_layout("Gantt", l.clone(), false).unwrap();
    let saved = s.state().activity_layouts.saved["Gantt"].clone();
    assert_eq!(saved.version, GANTT_VERSION);
    assert_eq!(saved, l.migrated());
    s.save(&mut store).unwrap();
    let reopened = Session::open(&store, "LGT").unwrap();
    assert_eq!(reopened.state().activity_layouts.saved["Gantt"], saved);
    assert_eq!(reopened.activity_report().unwrap().layout, saved);
    // Bytes round trip.
    let text = serde_json::to_string(&saved).unwrap();
    assert_eq!(serde_json::from_str::<ActivityLayout>(&text).unwrap(), saved);
    assert!(text.contains("\"gantt\""));
}

#[test]
fn layouts_without_gantt_settings_keep_their_version_and_bytes() {
    let old = layout(r#"{"version":2,"columns":["id","name"],"grouping":"wbs","filter":"a"}"#);
    let before = serde_json::to_string(&old).unwrap();
    assert!(!before.contains("gantt"));
    assert_eq!(old.migrated().version, BASE_VERSION);
    let v1 = layout(r#"{"columns":["id","name"],"grouping":"wbs","filter":""}"#);
    assert_eq!(v1.version, 1);
    assert!(!serde_json::to_string(&v1).unwrap().contains("gantt"));
    assert_eq!(v1.migrated().version, BASE_VERSION);
    let (mut s, _) = fixture();
    s.save_activity_layout("Old", old.clone(), false).unwrap();
    let saved = s.state().activity_layouts.saved["Old"].clone();
    assert_eq!(saved.version, BASE_VERSION);
    assert_eq!(serde_json::to_string(&saved).unwrap(), before);
    // A version 3 layout (filters) stays version 3; an empty gantt object changes nothing.
    let three = layout(r#"{"version":3,"columns":["id"],"grouping":"none","filter":"","gantt":{}}"#);
    let mut f = three.clone();
    f.filters.insert("x".into(), serde_json::from_value(json!({"combine":"and","rules":[{"column":"id","operator":"contains","value":"A"}]})).unwrap());
    f.active_filter = Some("x".into());
    assert_eq!(f.migrated().version, FILTER_VERSION);
    assert_eq!(three.migrated().version, BASE_VERSION);
    // The saved state of older layouts validates and opens as before.
    let state: ActivityLayouts = serde_json::from_value(json!({"saved":{"Old":serde_json::to_value(&old).unwrap()},"active":"Old"})).unwrap();
    state.validate().unwrap();
    assert_eq!(state.current().columns, old.columns);
}

#[test]
fn malformed_gantt_settings_are_refused_in_plain_words_and_change_nothing() {
    let cases: [(&str, &str); 8] = [
        (r##"{"bars":{"baseline":{"color":"red"}}}"##, "#RRGGBB"),
        (r##"{"bars":{"baseline":{"color":"#12345"}}}"##, "#RRGGBB"),
        (r#"{"bars":{"sparkle":{"show":true}}}"#, "Gantt bar SAM does not offer"),
        (r#"{"bars":{"baseline":{"row":"under"}}}"#, "bar row SAM does not offer"),
        (r#"{"timescale":{"interval":"fortnight"}}"#, "timescale interval SAM does not offer"),
        (r#"{"timescale":{"start":"2116-02-30"}}"#, "YYYY-MM-DD"),
        (r#"{"timescale":{"start":"2116-03-01","finish":"2116-01-01"}}"#, "must not be before"),
        (r#"{"timescale":{"start":"2000-01-01","finish":"2200-01-01"}}"#, "at most 36600 days"),
    ];
    let (mut s, _) = fixture();
    let before = serde_json::to_vec(s.state()).unwrap();
    for (gantt, expect) in cases {
        let text = format!(r#"{{"version":4,"columns":["id"],"grouping":"none","filter":"","gantt":{gantt}}}"#);
        let outcome = serde_json::from_str::<ActivityLayout>(&text)
.map_err(|e| e.to_string())
.and_then(|l| s.save_activity_layout("Bad", l, false).map_err(|e| e.to_string()));
        let message = outcome.unwrap_err();
        assert!(message.contains(expect), "{gantt}: {message}");
        assert!(!message.contains("unknown variant"), "{message}");
    }
    assert_eq!(serde_json::to_vec(s.state()).unwrap(), before, "a refusal writes nothing");
    // An unknown setting inside gantt and older versions carrying gantt are refused.
    let e = serde_json::from_str::<ActivityLayout>(r#"{"version":4,"columns":["id"],"grouping":"none","filter":"","gantt":{"glow":1}}"#).unwrap_err().to_string();
    assert!(e.contains("setting SAM does not offer"), "{e}");
    for head in [r#""version":3,"#, r#""version":2,"#, ""] {
        let e = serde_json::from_str::<ActivityLayout>(&format!(
            r#"{{{head}"columns":["id"],"grouping":"none","filter":"","gantt":{{"relationship_lines":false}}}}"#
))
.unwrap_err()
.to_string();
        assert!(e.contains("cannot carry Gantt settings"), "{e}");
    }
    // Layout version 5 exists since the version 5 layout slices; version 6 is newer.
    let newer = serde_json::from_str::<ActivityLayout>(r#"{"version":6,"columns":["id"],"grouping":"none","filter":""}"#).unwrap_err().to_string();
    assert!(newer.contains("newer SAM Scheduler") && newer.contains("versions 1 to 5"), "{newer}");
}

#[test]
fn timescale_span_limit_is_reached_and_first_invalid_case_refused_at_save_and_on_stored_state() {
    let (mut s, _) = fixture();
    let with_span = |days: i64| {
        let start = chrono::NaiveDate::from_ymd_opt(2000, 1, 1).unwrap();
        let finish = start + chrono::Duration::days(days);
        layout(&format!(
            r#"{{"version":4,"columns":["id"],"grouping":"none","filter":"","gantt":{{"timescale":{{"start":"{start}","finish":"{finish}"}}}}}}"#
))
    };
    // 36,599 days between start and finish is the largest span; 36,600 is the first refused.
    s.save_activity_layout("Longest", with_span(36_599), false).unwrap();
    let e = s.save_activity_layout("TooLong", with_span(36_600), false).unwrap_err().to_string();
    assert!(e.contains("at most 36600 days"), "{e}");
    assert!(!s.state().activity_layouts.saved.contains_key("TooLong"));
    // A stored state that carries a bad setting (not through the JSON reader) is refused too.
    let mut bad = layout(FULL);
    bad.gantt.bars.get_mut(&BarKind::Baseline).unwrap().color = Some("blue".into());
    let state = ActivityLayouts { saved: [("Bad".to_string(), bad)].into(), active: None, ..Default::default() };
    let e = state.validate().unwrap_err();
    assert!(e.contains("#RRGGBB"), "{e}");
}
