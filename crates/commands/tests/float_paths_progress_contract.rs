//! FP-2 (SCHEDULE-017/018 part 2): float paths on a progressed network. A completed activity takes
//! no path and is not walked through; the paths trace over the work still to do. Compiled, not run;
//! the end-of-build testing runs it. Network as in float_paths_general_contract.rs, with ROOT completed.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::schedule::FloatPathSettings;
use serde_json::json;
use std::collections::BTreeMap;

fn progressed(endpoint: Option<&str>) -> Result<Session, String> {
    let mut s = Session::new(new_document("FPP", "Progressed paths", "2036-03-03 08:00").unwrap()).unwrap();
    reviewed_seed::run(&mut s, json!({"command":"project_details","name":"Progressed paths","planned_start":"2036-03-03 08:00","data_date":"2036-03-04 08:00"}));
    for (id, h) in [("ROOT", 8), ("LONG", 16), ("SHORT", 8), ("END", 8), ("SIDE", 8), ("SIDE2", 8)] {
        reviewed_seed::run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":h}));
    }
    for (p, q) in [("ROOT", "LONG"), ("ROOT", "SHORT"), ("LONG", "END"), ("SHORT", "END"), ("ROOT", "SIDE"), ("SIDE", "SIDE2")] {
        reviewed_seed::run(&mut s, json!({"command":"link","predecessor":p,"successor":q}));
    }
    reviewed_seed::run(&mut s, json!({"command":"activity_progress","id":"ROOT","status":"completed","actual_start":"2036-03-03 08:00","actual_finish":"2036-03-03 17:00","remaining_duration_hours":0}));
    let mut d = s.document().clone();
    d.settings.calculation_rules = Some("source_22_12".into());
    d.settings.multiple_float_paths = true;
    d.settings.float_paths = Some(FloatPathSettings { method: "free_float".into(), limit_paths: false, max_paths: 1, endpoint: endpoint.map(str::to_owned) });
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
fn a_completed_activity_takes_no_path_and_the_paths_run_over_the_work_still_to_do() {
    let c = cells(&progressed(None).unwrap());
    assert_eq!(at(&c, "ROOT"), (None, None));
    assert_eq!((at(&c, "LONG"), at(&c, "END")), ((Some("1"), Some("1")), (Some("1"), Some("2"))));
    assert_eq!((at(&c, "SIDE"), at(&c, "SIDE2")), ((Some("2"), Some("1")), (Some("2"), Some("2"))));
    assert_eq!(at(&c, "SHORT"), (Some("3"), Some("1")));
}

#[test]
fn a_completed_ending_activity_refuses_and_an_open_one_limits_the_analysis_to_its_remaining_ancestors() {
    let error = progressed(Some("ROOT")).err().unwrap();
    assert!(error.contains("has no dates to rank"), "{error}");
    let c = cells(&progressed(Some("SIDE2")).unwrap());
    assert_eq!((at(&c, "ROOT"), at(&c, "SIDE"), at(&c, "SIDE2")), ((None, None), (Some("1"), Some("1")), (Some("1"), Some("2"))));
    assert_eq!((at(&c, "LONG"), at(&c, "END"), at(&c, "SHORT")), ((None, None), (None, None), (None, None)));
}
