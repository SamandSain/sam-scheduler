#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Session, new_document};
use sam_domain::{leveling::LevelingReport, workspace::ProjectDocument};
use serde_json::{Value, json};
// Setup runs through the reviewed route that now owns resource-owned inputs (no assertion changed).
fn apply(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn setup() -> Session {
    let mut s =
        Session::new(new_document("LEV-DEV", "Leveling", "2102-01-02 08:00").unwrap()).unwrap();
    apply(
        &mut s,
        json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"}),
);
    apply(
        &mut s,
        json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"}),
);
    apply(
        &mut s,
        json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":"1"}),
);
    for (id, d, h) in [("A", 4, "4"), ("B", 2, "2"), ("C", 2, "0")] {
        apply(
            &mut s,
            json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":d}),
);
        apply(
            &mut s,
            json!({"command":"add_resource_assignment","activity_id":id,"resource_id":"R","planned_units_hours":h,"remaining_units_hours":h}),
);
    }
    apply(
        &mut s,
        json!({"command":"link","predecessor":"B","successor":"C"}),
);
    s
}
fn bytes(d: &ProjectDocument) -> Vec<u8> {
    serde_json::to_vec(d).unwrap()
}
fn request(d: &[u8], ranks: [i32; 3]) -> Value {
    json!({"kind":"sam_serial_leveling_v1","document_sha256":sam_domain::sha256(d),"priorities":[
        {"activity_id":"A","priority":ranks[0]}, {"activity_id":"B","priority":ranks[1]}, {"activity_id":"C","priority":ranks[2]}]})
}
fn preview(d: &ProjectDocument, ranks: [i32; 3]) -> Result<LevelingReport, String> {
    let d = bytes(d);
    sam_commands::preview_leveling(&d, &serde_json::to_vec(&request(&d, ranks)).unwrap())
}

#[test]
fn float_limit_retains_conflicts_and_allows_placement_at_the_late_boundary() {
    let bounded = |s: &Session, ranks| {
        let document = bytes(s.document());
        let mut request = request(&document, ranks);
        request["within_total_float"] = json!(true);
        sam_commands::preview_leveling(&document, &serde_json::to_vec(&request).unwrap()).unwrap()
    };
    let mut s = setup();
    let result = bounded(&s, [0, 0, 0]);
    assert!(result.within_total_float);
    assert_eq!(result.unable_to_level, ["B"]);
    for row in &result.activities {
        assert_eq!(row.proposed_start, row.baseline_start);
        assert_eq!(row.proposed_finish, row.baseline_finish);
    }

    // A four-hour delay now fits exactly. The successor must follow it.
    apply(&mut s, json!({
        "command": "upsert_activity", "previous_id": null, "id": "D",
        "name": "Long path", "wbs": "ROOT", "duration_hours": 8
    }));
    let document = bytes(s.document());
    let mut req = request(&document, [0, 0, 0]);
    req["within_total_float"] = json!(true);
    req["overallocation_percent"] = json!("100");
    req["priorities"].as_array_mut().unwrap().push(json!({"activity_id": "D", "priority": 0}));
    let result = sam_commands::preview_leveling(&document, &serde_json::to_vec(&req).unwrap()).unwrap();
    assert!(result.unable_to_level.is_empty());
    assert!(result.overallocated_within_float.is_empty());
    assert_eq!(result.activities[1].proposed_start, "2102-01-02 13:00");
    assert_eq!(result.activities[2].proposed_start, "2102-01-02 15:00");
    assert_eq!(result.activities[2].proposed_finish, result.activities[3].proposed_finish);
}

#[test]
fn overallocation_tries_the_float_window_and_checks_the_exact_threshold() {
    let document = bytes(setup().document());
    let mut req = request(&document, [0, 0, 0]);
    let preview = |request: &Value| {
        sam_commands::preview_leveling(&document, &serde_json::to_vec(request).unwrap())
    };
    req["overallocation_percent"] = json!("100");
    assert!(preview(&req).unwrap_err().contains("requires leveling within total float"));
    req["within_total_float"] = json!(true);
    for invalid in [json!(-1), json!("-1"), json!("1/2"), json!("1e2"), json!("")] {
        req["overallocation_percent"] = invalid;
        assert!(preview(&req).is_err());
    }
    for (percent, unresolved) in [("0", true), ("99.999999999", true), ("100", false)] {
        req["overallocation_percent"] = json!(percent);
        let report = preview(&req).unwrap();
        let expected_unable: &[&str] = if unresolved { &["B"] } else { &[] };
        let expected_overallocated: &[&str] = if percent == "0" { &[] } else { &["B"] };
        assert_eq!(report.unable_to_level, expected_unable);
        assert_eq!(report.overallocated_within_float, expected_overallocated);
        assert_eq!(report.activities[1].proposed_start, report.activities[1].baseline_start);
    }
}
#[test]
fn priorities_ties_predecessors_backfill_and_cached_state_are_explicit() {
    let mut s = setup();
    s.schedule().unwrap();
    let before = json!(s.state());
    let r = preview(s.document(), [1, 0, -1]).unwrap();
    assert_eq!(json!(s.state()), before);
    let a = &r.activities[0];
    let b = &r.activities[1];
    let c = &r.activities[2];
    assert_eq!(
        (b.proposed_start.as_str(), b.proposed_finish.as_str()),
        ("2102-01-02 08:00", "2102-01-02 10:00")
);
    assert_eq!(
        (a.proposed_start.as_str(), a.proposed_finish.as_str()),
        ("2102-01-02 10:00", "2102-01-02 15:00")
);
    assert_eq!(c.proposed_start, "2102-01-02 10:00");
    assert_eq!(
        (a.placement_order, b.placement_order, c.placement_order),
        (3, 1, 2)
);
    assert_eq!(a.delay_elapsed_hours, 2);
    assert!(r.read_only);
    let tied = preview(s.document(), [0, 0, 0]).unwrap();
    assert_eq!(tied.activities[0].proposed_start, "2102-01-02 08:00");
    assert_eq!(tied.activities[1].proposed_start, "2102-01-02 13:00");
    assert_eq!(tied.activities[2].proposed_start, "2102-01-02 15:00");
    let resource_delay = tied.activities[1].delay.as_ref().unwrap();
    assert_eq!((resource_delay.predecessor_elapsed_hours, resource_delay.resource_elapsed_hours), (0, 5));
    let predecessor_delay = tied.activities[2].delay.as_ref().unwrap();
    assert_eq!((predecessor_delay.predecessor_elapsed_hours, predecessor_delay.resource_elapsed_hours), (5, 0));
    let mut permuted = s.document().clone();
    permuted.input.activities.reverse();
    assert_eq!(
        preview(&permuted, [0, 0, 0]).unwrap().activities,
        tied.activities
);
}
#[test]
fn fractional_rates_and_multiple_capacity_calendars_require_all_slots() {
    let mut d = setup().document().clone();
    d.input.activities[0].resources[0]["remaining_units_hours"] = json!("2");
    d.input.activities[1].resources[0]["remaining_units_hours"] = json!("1");
    let r = preview(&d, [0, 0, 0]).unwrap();
    assert_eq!(
        r.activities[0].proposed_start,
        r.activities[1].proposed_start
);
    assert_eq!(r.activities[0].remaining_rates[0].units_per_hour, "1/2");
    let mut cal = d.input.calendar.clone();
    cal.id = "CAP".into();
    cal.work_intervals = vec![
        ["10:00".into(), "12:00".into()],
        ["13:00".into(), "17:00".into()],
    ];
    d.input.additional_calendars.push(cal);
    d.resource_directory[0].calendar_id = Some("CAP".into());
    let r = preview(&d, [0, 0, 0]).unwrap();
    assert_eq!(r.activities[0].proposed_start, "2102-01-02 10:00");
    assert_eq!(r.activities[0].proposed_finish, "2102-01-02 15:00");
    // Exact decimal capacity below a single rate is infeasible, not rounded up.
    d.resource_directory[0].capacity_units_per_hour = Some("0.499999999".into());
    assert!(preview(&d, [0, 0, 0]).unwrap_err().contains("infeasible"));
}
#[test]
fn stale_hash_unknown_fields_and_nonexhaustive_priorities_refuse() {
    let d = bytes(setup().document());
    let good = request(&d, [0, 0, 0]);
    for req in [
        {
            let mut v = good.clone();
            v["document_sha256"] = json!("0".repeat(64));
            v
        },
        {
            let mut v = good.clone();
            v["priorities"][0]["activity_id"] = json!("B");
            v
        },
        {
            let mut v = good.clone();
            v["priorities"][0]["activity_id"] = json!("unknown");
            v
        },
        {
            let mut v = good.clone();
            v["priorities"].as_array_mut().unwrap().pop();
            v
        },
        {
            let mut v = good.clone();
            v["apply"] = json!(true);
            v
        },
    ] {
        assert!(sam_commands::preview_leveling(&d, &serde_json::to_vec(&req).unwrap()).is_err());
    }
    let mut changed = d.clone();
    changed.push(b' ');
    assert!(
        sam_commands::preview_leveling(&changed, &serde_json::to_vec(&good).unwrap())
.unwrap_err()
.contains("hash conflict")
);
}
#[test]
fn missing_zero_and_unknown_capacity_inputs_never_produce_partial_success() {
    let base = setup().document().clone();
    for (cap, cal) in [
        (None, Some("STANDARD-5D")),
        (Some("1"), None),
        (Some("0"), Some("STANDARD-5D")),
        (Some("1"), Some("UNKNOWN")),
    ] {
        let mut d = base.clone();
        d.resource_directory[0].capacity_units_per_hour = cap.map(str::to_string);
        d.resource_directory[0].calendar_id = cal.map(str::to_string);
        assert!(preview(&d, [0, 0, 0]).is_err());
    }
    let mut d = base;
    d.resource_directory[0].capacity_units_per_hour = Some("0".into());
    for a in &mut d.input.activities {
        a.resources[0]["remaining_units_hours"] = json!("0");
    }
    assert!(preview(&d, [0, 0, 0]).is_ok());
}
#[test]
fn unsupported_progress_constraints_links_settings_and_opaque_records_stay_guarded() {
    let base = json!(setup().document());
    // Run 7 E3 (BUILT-04): leveling takes its CPM basis from the entry and permits a Project
    // Must Finish By date as a late CPM bound, so "deadline" is admitted; every other shape stays
    // refused with the document untouched.
    let mut admitted = vec![];
    for path in [
        "status",
        "constraint",
        "lag",
        "type",
        "opaque",
        "deadline",
        "duration",
        "actual",
        "source",
    ] {
        let mut v = base.clone();
        match path {
            "status" => v["input"]["activities"][0]["status"] = json!("in_progress"),
            "constraint" => {
                v["input"]["activities"][0]["constraints"] =
                    json!([{"kind":"start_on_or_after","date":"2102-01-03 08:00"}])
            }
            "lag" => v["input"]["relationships"][0]["lag_hours"] = json!(1),
            "type" => v["input"]["relationships"][0]["type"] = json!("SS"),
            "opaque" => v["input"]["activities"][0]["resources"]
.as_array_mut()
.unwrap()
.push(json!({"kind":"unknown"})),
            "deadline" => v["input"]["project"]["must_finish_by"] = json!("2102-01-03 08:00"),
            "duration" => v["input"]["activities"][0]["remaining_duration_hours"] = json!(3),
            "actual" => v["input"]["activities"][0]["actual_start"] = json!("2102-01-02 08:00"),
            "source" => {
                v["source_xer"] = json!({"encoding":"utf8","sha256":sam_domain::sha256(b"retained"),"bytes":[114,101,116,97,105,110,101,100]})
            }
            _ => unreachable!(),
        }
        let d: ProjectDocument = serde_json::from_value(v).unwrap();
        let before = bytes(&d);
        match preview(&d, [0, 0, 0]) {
            Ok(_) => admitted.push(path),
            Err(e) => println!("refused {path}: {e}"),
        }
        assert_eq!(bytes(&d), before);
    }
    // 21 Dec 2026: lags, other link types and a changed remaining duration are leveled on
    // the general rules now, as an imported project is; real constraints are covered by leveling_all_links_contract.rs.
    // The "constraint" case here is a raw record SAM keeps as opaque, which calculation itself refuses.
    println!("admitted {admitted:?}");
    assert_eq!(admitted, ["lag", "type", "deadline", "duration"]);
}
#[test]
fn resource_closure_cannot_split_task_and_total_horizon_is_guarded() {
    let mut d = setup().document().clone();
    let mut cal = d.input.calendar.clone();
    cal.id = "TINY".into();
    cal.work_intervals = vec![["08:00".into(), "09:00".into()]];
    d.input.additional_calendars.push(cal);
    d.resource_directory[0].calendar_id = Some("TINY".into());
    assert!(preview(&d, [0, 0, 0]).unwrap_err().contains("3660"));
}
