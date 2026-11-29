//! FP-1 (SCHEDULE-017/018 part 1): persisted multiple float path settings and the general-graph
//! calculation. Hand-calculated dates: the project starts Monday 2036-03-03, 8-hour working days.
//! Network: ROOT(8) -> LONG(16) -> END(8); ROOT -> SHORT(8) -> END; ROOT -> SIDE(8) -> SIDE2(8).
//! LONG drives END (day 4); SHORT and SIDE2 finish earlier and have 8 hours of float.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::schedule::FloatPathSettings;
use serde_json::json;
use std::collections::BTreeMap;

fn document(short_hours: i64) -> sam_domain::workspace::ProjectDocument {
    let mut s = Session::new(new_document("FPG", "General paths", "2036-03-03 08:00").unwrap()).unwrap();
    for (id, h) in [("ROOT", 8), ("LONG", 16), ("SHORT", short_hours), ("END", 8), ("SIDE", 8), ("SIDE2", 8)] {
        reviewed_seed::run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":h}));
    }
    for (p, q) in [("ROOT", "LONG"), ("ROOT", "SHORT"), ("LONG", "END"), ("SHORT", "END"), ("ROOT", "SIDE"), ("SIDE", "SIDE2")] {
        reviewed_seed::run(&mut s, json!({"command":"link","predecessor":p,"successor":q}));
    }
    let mut d = s.document().clone();
    d.settings.calculation_rules = Some("source_22_12".into());
    d
}
fn scheduled(short_hours: i64, method: &str, limit: Option<u32>, endpoint: Option<&str>) -> Result<Session, String> {
    let mut d = document(short_hours);
    d.settings.multiple_float_paths = true;
    d.settings.float_paths = Some(FloatPathSettings {
        method: method.into(),
        limit_paths: limit.is_some(),
        max_paths: limit.unwrap_or(1),
        endpoint: endpoint.map(str::to_owned),
    });
    let mut s = Session::new(d).map_err(|e| e.to_string())?;
    s.schedule().map_err(|e| e.to_string())?;
    Ok(s)
}
fn cells(s: &Session) -> BTreeMap<String, (Option<String>, Option<String>)> {
    s.state().calculation.as_ref().unwrap().activities.iter()
.map(|a| (a.key.activity.clone(), (a.values.get("float_path").cloned(), a.values.get("float_path_order").cloned())))
.collect()
}
fn at<'a>(c: &'a BTreeMap<String, (Option<String>, Option<String>)>, id: &'a str) -> (Option<&'a str>, Option<&'a str>) {
    (c[id].0.as_deref(), c[id].1.as_deref())
}

#[test]
fn general_graph_free_float_ranks_every_branch_and_a_limit_truncates() {
    let c = cells(&scheduled(8, "free_float", None, None).unwrap());
    assert_eq!((at(&c, "ROOT"), at(&c, "LONG"), at(&c, "END")), ((Some("1"), Some("1")), (Some("1"), Some("2")), (Some("1"), Some("3"))));
    // SIDE2 finishes later than SHORT, so on equal Free Float its branch is path 2.
    assert_eq!((at(&c, "SIDE"), at(&c, "SIDE2")), ((Some("2"), Some("1")), (Some("2"), Some("2"))));
    assert_eq!(at(&c, "SHORT"), (Some("3"), Some("1")));
    let two = cells(&scheduled(8, "free_float", Some(2), None).unwrap());
    assert_eq!(at(&two, "SIDE2"), (Some("2"), Some("2")));
    assert_eq!(at(&two, "SHORT"), (None, None));
    let one = cells(&scheduled(8, "free_float", Some(1), None).unwrap());
    assert_eq!(at(&one, "SIDE"), (None, None));
    assert_eq!(at(&one, "END"), (Some("1"), Some("3")));
}

#[test]
fn total_float_method_and_explicit_endpoint_limit_the_analysis_to_its_ancestors() {
    let c = cells(&scheduled(8, "total_float", None, None).unwrap());
    assert_eq!(at(&c, "END"), (Some("1"), Some("3")));
    assert_eq!(at(&c, "SIDE2"), (Some("2"), Some("2")));
    let side = cells(&scheduled(8, "total_float", None, Some("SIDE2")).unwrap());
    // ROOT (float 0) to SIDE (float 8) is not such a link, so ROOT starts path 2 and SIDE, SIDE2 are path 1.
    assert_eq!((at(&side, "ROOT"), at(&side, "SIDE"), at(&side, "SIDE2")), ((Some("2"), Some("1")), (Some("1"), Some("1")), (Some("1"), Some("2"))));
    assert_eq!((at(&side, "LONG"), at(&side, "END"), at(&side, "SHORT")), ((None, None), (None, None), (None, None)));
    let missing = scheduled(8, "free_float", None, Some("NOPE")).err().unwrap();
    assert!(missing.contains("Unknown float path ending activity"), "{missing}");
}

#[test]
fn tied_driving_links_refuse_and_unchosen_settings_refuse() {
    // no longer refused).
    scheduled(16, "free_float", None, None).unwrap();
    let mut d = document(8);
    d.settings.multiple_float_paths = true;
    let mut s = Session::new(d.clone()).unwrap();
    let unchosen = s.schedule().unwrap_err().to_string();
    assert!(unchosen.contains("float path method") && unchosen.contains("chosen first"), "{unchosen}");
    d.settings.float_paths = Some(FloatPathSettings { method: "free_float".into(), limit_paths: true, max_paths: 0, endpoint: None });
    let mut s = Session::new(d).unwrap();
    assert!(s.schedule().unwrap_err().to_string().contains("at least 1"));
}

#[test]
fn settings_stay_when_the_option_is_off_and_old_files_still_load() {
    let mut d = document(8);
    d.settings.float_paths = Some(FloatPathSettings { method: "total_float".into(), limit_paths: false, max_paths: 5, endpoint: Some("END".into()) });
    let mut s = Session::new(d).unwrap();
    s.schedule().unwrap();
    assert!(cells(&s).values().all(|v| *v == (None, None)));
    let json = serde_json::to_value(&s.document().settings).unwrap();
    assert_eq!(json["float_paths"]["endpoint"], "END");
    let mut old = json.clone();
    old.as_object_mut().unwrap().remove("float_paths");
    let back: sam_domain::schedule::ScheduleSettings = serde_json::from_value(old).unwrap();
    assert!(back.float_paths.is_none());
}
