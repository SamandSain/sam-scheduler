#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{Command, Session, lan::ProjectRevision, new_document, summaries as sm};
use serde_json::{Value, json};

fn command(s: &mut Session, v: Value) {
    reviewed_seed::run(s, v);
}
fn current(s: &Session) -> ProjectRevision {
    ProjectRevision { revision: s.revision(), state: s.state().clone() }
}
fn stage(s: &Session, changes: Value) -> Result<Session, String> {
    sm::stage(current(s), &serde_json::from_value(json!({"expected_revision":s.revision(),"changes":changes})).unwrap())
}
fn summarize() -> Value {
    json!({"command":"summarize"})
}
fn bytes(s: &Session) -> Vec<u8> {
    serde_json::to_vec(s.state()).unwrap()
}
/// The state without its stored summary, to show that summarization changes nothing else.
fn without_summary(s: &Session) -> Value {
    let mut v = serde_json::to_value(s.state()).unwrap();
    v.as_object_mut().unwrap().remove("summaries");
    v
}
fn wbs_row<'a>(values: &'a Value, id: &str) -> &'a Value {
    &values["wbs"].as_array().unwrap().iter().find(|r| r["wbs_id"] == id).unwrap()["values"]
}
fn resource_row<'a>(values: &'a Value, id: &str) -> &'a Value {
    values["resources"].as_array().unwrap().iter().find(|r| r["resource_id"] == id).unwrap()
}

/// FIELD holds EAST; A (EAST, 8 h) -> B (FIELD, 16 h); C (OFFICE, 4 h). Labor L at CAD 2.5/h on
/// A and B; nonlabor N without a price on C.
fn build(s: &mut Session) {
    command(s, json!({"command":"add_wbs","id":"FIELD","name":"Field","parent":"ROOT"}));
    command(s, json!({"command":"add_wbs","id":"EAST","name":"East","parent":"FIELD"}));
    command(s, json!({"command":"add_wbs","id":"OFFICE","name":"Office","parent":"ROOT"}));
    for (id, wbs, h) in [("A", "EAST", 8), ("B", "FIELD", 16), ("C", "OFFICE", 4)] {
        command(s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":wbs,"duration_hours":h}));
    }
    command(s, json!({"command":"link","predecessor":"A","successor":"B"}));
    command(s, json!({"command":"add_resource","id":"L","name":"Crew","resource_type":"labor"}));
    command(s, json!({"command":"set_resource_price","resource_id":"L","price":{"currency":"CAD","amount":"2.5"}}));
    command(s, json!({"command":"add_resource","id":"N","name":"Pump","resource_type":"nonlabor"}));
    for (a, r, h) in [("A", "L", "8"), ("B", "L", "16"), ("C", "N", "4")] {
        command(s, json!({"command":"add_resource_assignment","activity_id":a,"resource_id":r,"planned_units_hours":h,"remaining_units_hours":h}));
    }
}

fn project(w: &mut sam_storage::Workspace) -> Session {
    let mut s = Session::new(new_document("SM", "Summaries", "2025-01-06 08:00").unwrap()).unwrap();
    build(&mut s);
    s.schedule().unwrap();
    s.save(w).unwrap();
    s
}

#[test]
fn summarize_preview_commit_reopen_values_and_staleness() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("sm.db")).unwrap();
    let s = project(&mut w);
    let saved = bytes(&s);
    // Report before any summary.
    let empty = sm::report(&s).unwrap();
    assert!(empty["stored"].is_null() && empty["current"].is_null());
    // Preview writes nothing, is repeatable and changes nothing but the stored summary.
    let mut staged = stage(&s, json!([summarize()])).unwrap();
    let preview = sm::preview(&staged).unwrap();
    assert_eq!(bytes(&Session::open(&w, "SM").unwrap()), saved, "preview writes nothing");
    assert_eq!(sm::preview(&stage(&s, json!([summarize()])).unwrap()).unwrap().preview_sha256, preview.preview_sha256);
    assert_eq!(without_summary(&staged), without_summary(&s), "document, calculation and other state unchanged");
    let report = &preview.summary_report;
    assert_eq!(report["current"], true, "{report}");
    let record = &report["stored"];
    assert_eq!(record["kind"], "sam_project_summary_v1");
    assert_eq!(record["period"], "totals");
    assert_eq!(record["source_revision"], json!(s.revision()));
    let values = &record["values"];
    assert_eq!(values["data_date"], "2025-01-06 08:00");
    assert_eq!(values["leveled_dates_excluded"], false);
    // Project row: dates envelope the saved calculation.
    let calc = s.state().calculation.as_ref().unwrap();
    let finish = calc.activities.iter().map(|r| r.values["early_end_date"].clone()).max().unwrap();
    let p = &values["project"];
    assert_eq!(p["activities"], json!({"total":3,"not_started":3,"in_progress":0,"completed":0}));
    assert_eq!(p["start"], "2025-01-06 08:00");
    assert_eq!(p["finish"], json!(finish));
    assert!(p["actual_start"].is_null() && p["actual_finish"].is_null() && p["dates_unavailable"].is_null());
    assert_eq!(p["planned_duration_sum_minutes"], 28 * 60);
    assert_eq!(p["remaining_duration_sum_minutes"], 28 * 60);
    let lowest = calc.activities.iter().map(|r| r.values["total_float_hr_cnt"].clone()).min_by_key(|t| sam_domain::work_time::parse_minutes(t).unwrap()).unwrap();
    assert_eq!(p["lowest_total_float_hours"], json!(lowest));
    assert_eq!(wbs_row(values, "OFFICE")["lowest_total_float_hours"], json!(calc.activities.iter().find(|r| r.key.activity == "C").unwrap().values["total_float_hr_cnt"]));
    assert_eq!(p["labor_hours"]["planned"], "24");
    assert_eq!(p["labor_hours"]["actual"], "0");
    assert_eq!(p["labor_hours"]["assignments_without_actual"], 2);
    assert_eq!(p["nonlabor_hours"]["planned"], "4");
    let planned = &p["costs"]["planned"];
    assert_eq!(planned["item_count"], 3);
    assert_eq!(planned["unknown_items"], 1, "N has no price");
    assert!(planned["total"].is_null());
    assert_eq!(planned["known_by_currency"], json!([{"currency":"CAD","amount":"60"}]));
    // WBS rows are inclusive subtrees.
    assert_eq!(wbs_row(values, "ROOT")["activities"]["total"], 3);
    assert_eq!(wbs_row(values, "FIELD")["labor_hours"]["planned"], "24");
    assert_eq!(wbs_row(values, "EAST")["labor_hours"]["planned"], "8");
    assert_eq!(wbs_row(values, "EAST")["costs"]["planned"]["total"], json!({"currency":"CAD","amount":"20"}));
    assert_eq!(wbs_row(values, "OFFICE")["nonlabor_hours"]["planned"], "4");
    assert_eq!(wbs_row(values, "OFFICE")["labor_hours"]["planned"], "0");
    // Resource rows at project level.
    assert_eq!(resource_row(values, "L")["assignments"], 2);
    assert_eq!(resource_row(values, "L")["hours"]["planned"], "24");
    assert_eq!(resource_row(values, "L")["costs"]["planned"]["total"], json!({"currency":"CAD","amount":"60"}));
    assert_eq!(resource_row(values, "N")["costs"]["planned"]["unknown_items"], 1);
    // Commit equals Preview; a fresh open equals both and reports the summary current.
    staged.save(&mut w).unwrap();
    let reopened = Session::open(&w, "SM").unwrap();
    assert_eq!(bytes(&reopened), serde_json::to_vec(&preview.project.state).unwrap());
    assert_eq!(sm::report(&reopened).unwrap()["current"], true);

    // An edit makes the stored summary stale; it is never updated in place.
    let mut edited = Session::open(&w, "SM").unwrap();
    command(&mut edited, json!({"command":"upsert_activity","previous_id":"C","id":"C","name":"C","wbs":"OFFICE","duration_hours":8}));
    let stale = sm::report(&edited).unwrap();
    assert_eq!(stale["current"], false);
    assert!(
        stale["stale_reasons"][0]
.as_str()
.unwrap()
.contains("Schedule and save"),
        "{stale}"
);
    use sam_commands::baseline_fields::{Cell, Subject, field_by_id};
    let live = edited
.baseline_fields(sam_domain::baselines::BaselineSlot::Project, None)
.unwrap();
    let row = live
.rows
.iter()
.find(|row| row.subject == Subject::Project)
.unwrap();
    let total = field_by_id("dd06.total_activities").unwrap();
    assert!(matches!(row.cell(total), Some(Cell::Integer(3))));
    assert_eq!(row.count_members(total).unwrap().count(), 3);
    assert_eq!(edited.state().summaries, reopened.state().summaries);
    edited.save(&mut w).unwrap();
    assert!(stage(&edited, json!([summarize()])).err().unwrap().contains("Schedule and save before summarizing"));
    edited.schedule().unwrap();
    edited.save(&mut w).unwrap();
    let stale = sm::report(&edited).unwrap();
    assert_eq!(stale["current"], false);
    let changed: Vec<&str> = stale["changed_rows"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert!(changed.contains(&"project") && changed.contains(&"wbs:OFFICE") && changed.contains(&"wbs:ROOT"), "{changed:?}");
    assert!(!changed.contains(&"wbs:EAST") && !changed.contains(&"wbs:FIELD"), "{changed:?}");
    assert_eq!(edited.state().summaries, reopened.state().summaries);
    // Re-summarizing replaces the record; clearing removes it; both change only the summary.
    let mut again = stage(&edited, json!([summarize()])).unwrap();
    assert_eq!(sm::report(&again).unwrap()["current"], true);
    assert_eq!(again.state().summaries.len(), 1);
    // In-session Undo and Redo restore whole states by identity: undoing a later edit keeps the
    // new summary, undoing the summarize step brings back the earlier record exactly.
    let mut undoing = stage(&edited, json!([summarize()])).unwrap();
    let with = bytes(&undoing);
    command(&mut undoing, json!({"command":"upsert_activity","previous_id":"C","id":"C","name":"C2","wbs":"OFFICE","duration_hours":8}));
    assert!(undoing.undo());
    assert_eq!(bytes(&undoing), with);
    assert!(undoing.undo());
    assert_eq!(bytes(&undoing), bytes(&edited));
    assert!(undoing.redo());
    assert_eq!(bytes(&undoing), with);
    again.save(&mut w).unwrap();
    // Cut and copy by identity: after Schedule the changed rows follow WBS membership.
    let mut moved = Session::open(&w, "SM").unwrap();
    command(&mut moved, json!({"command":"paste_activities","ids":["C"],"cut":true,"wbs":"EAST","rows":[{"original":"C","proposed":"C9"}],"options":{}}));
    moved.schedule().unwrap();
    let report = sm::report(&moved).unwrap();
    assert_eq!(report["changed_rows"], json!(["wbs:EAST", "wbs:FIELD", "wbs:OFFICE"]), "{report}");
    assert_eq!(moved.state().summaries, again.state().summaries);
    let mut copied = Session::open(&w, "SM").unwrap();
    command(&mut copied, json!({"command":"paste_activities","ids":["C"],"cut":false,"wbs":"OFFICE","rows":[{"original":"C","proposed":"C2"}],"options":{}}));
    copied.schedule().unwrap();
    let report = sm::report(&copied).unwrap();
    let rows: Vec<&str> = report["changed_rows"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert!(rows.contains(&"project") && rows.contains(&"wbs:OFFICE") && rows.contains(&"wbs:ROOT"), "{rows:?}");
    assert!(!rows.contains(&"wbs:EAST") && !rows.contains(&"wbs:FIELD"), "{rows:?}");
    // The Sam JSON document has no summary field and refuses one.
    let mut document = serde_json::to_value(again.document()).unwrap();
    document["summaries"] = json!(again.state().summaries);
    let error = sam_domain::strict_json::parse::<sam_domain::workspace::ProjectDocument>(&serde_json::to_vec(&document).unwrap()).unwrap_err();
    assert!(error.contains("summaries"), "{error}");
    let cleared = stage(&again, json!([{"command":"clear_summary"}])).unwrap();
    assert!(cleared.state().summaries.is_empty());
    assert_eq!(without_summary(&cleared), without_summary(&again));
    assert!(stage(&cleared, json!([{"command":"clear_summary"}])).is_err());
    assert!(stage(&s, json!([{"command":"clear_summary"}])).err().unwrap().contains("no stored summary"));
    assert!(stage(&again, json!([{"command":"clear_summary"}, summarize()])).unwrap().state().summaries.len() == 1);

    // Periods outside the profile and unknown request keys are refused.
    for (period, needle) in [("financial_period", "no financial calendar"), ("daily", "supported periods"), ("Week", "supported periods")] {
        let error = stage(&s, json!([{"command":"summarize","period":period}])).err().unwrap();
        assert!(error.contains(needle) && error.contains("Nothing was written"), "{error}");
    }
    assert!(stage(&s, json!([{"command":"summarize","period":"totals"}])).is_ok());
    assert!(serde_json::from_value::<sm::Request>(json!({"expected_revision":1,"changes":[{"command":"summarize","wbs_level":2}]})).is_err());
    assert!(serde_json::from_value::<sm::Request>(json!({"expected_revision":1,"changes":[]})).is_ok_and(|r| sm::stage(current(&s), &r).is_err()));
    // A stale revision is refused.
    let request: sm::Request = serde_json::from_value(json!({"expected_revision":s.revision() + 1,"changes":[summarize()]})).unwrap();
    assert!(sm::stage(current(&s), &request).err().unwrap().contains("Revision conflict"));
    // Generic command files cannot carry summarization commands.
    assert!(serde_json::from_value::<Command>(json!({"command":"summarize","period":null})).is_err());
    assert!(serde_json::from_value::<Command>(json!({"command":"clear_summary"})).is_err());
}

/// A WBS or resource deleted and added again under the same ID moves to the end of the document
/// order. With the same content the summary is current again; with different content exactly that
/// row is named.
// CONTROLS-011: late dates envelope the saved calculation's member late dates and each WBS row
#[test]
fn late_dates_envelope_the_members_and_wbs_rows_carry_their_level() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("late.db")).unwrap();
    let s = project(&mut w);
    let values = sm::compute(&s).unwrap();
    let calc = s.state().calculation.as_ref().unwrap();
    let late = |ids: &[&str], key: &str| -> Vec<String> {
        calc.activities.iter().filter(|r| ids.contains(&r.key.activity.as_str())).map(|r| r.values[key].clone()).collect()
    };
    let (starts, finishes) = (late(&["A", "B", "C"], "late_start_date"), late(&["A", "B", "C"], "late_end_date"));
    assert_eq!(values["project"]["late_start"], json!(starts.iter().min().unwrap()));
    assert_eq!(values["project"]["late_finish"], json!(finishes.iter().max().unwrap()));
    assert_eq!(wbs_row(&values, "OFFICE")["late_start"], json!(late(&["C"], "late_start_date")[0]));
    assert_eq!(wbs_row(&values, "FIELD")["late_finish"], json!(late(&["A", "B"], "late_end_date").iter().max().unwrap()));
    let level = |id: &str| values["wbs"].as_array().unwrap().iter().find(|r| r["wbs_id"] == id).unwrap()["level"].clone();
    assert_eq!([level("ROOT"), level("FIELD"), level("EAST"), level("OFFICE")], [json!(0), json!(1), json!(2), json!(1)]);
}

#[test]
fn readding_a_middle_wbs_or_resource_is_matched_by_identity() {
    let mut s = Session::new(new_document("SM", "Summaries", "2025-01-06 08:00").unwrap()).unwrap();
    build(&mut s);
    for (id, name) in [("W1", "First"), ("W2", "Second"), ("W3", "Third")] {
        command(&mut s, json!({"command":"add_wbs","id":id,"name":name,"parent":"ROOT"}));
    }
    for (id, name) in [("R1", "One"), ("R2", "Two"), ("R3", "Three"), ("R4", "Four")] {
        command(&mut s, json!({"command":"add_resource","id":id,"name":name,"resource_type":"labor"}));
    }
    s.schedule().unwrap();
    let mut s = stage(&s, json!([summarize()])).unwrap();
    let held = s.state().summaries.clone();
    let step = |s: &mut Session, commands: Value| {
        for c in commands.as_array().unwrap() {
            command(s, c.clone());
        }
        s.schedule().unwrap();
        let report = sm::report(s).unwrap();
        assert_eq!(s.state().summaries, held, "the stored summary is never updated in place");
        report
    };
    let wbs_order = |s: &Session| s.document().input.wbs.iter().map(|w| w.id.clone()).collect::<Vec<_>>();
    let resource_order = |s: &Session| s.document().resource_directory.iter().map(|r| r.id.clone()).collect::<Vec<_>>();

    let report = step(&mut s, json!([{"command":"delete_wbs","id":"W2"}]));
    assert_eq!((report["current"].clone(), report["changed_rows"].clone()), (json!(false), json!(["wbs:W2"])), "{report}");
    let report = step(&mut s, json!([{"command":"add_wbs","id":"W2","name":"Second","parent":"ROOT"}]));
    assert_eq!(wbs_order(&s).last().unwrap(), "W2", "the re-added WBS is now last");
    assert_eq!((report["current"].clone(), report["changed_rows"].clone(), report["stale_reasons"].clone()), (json!(true), json!([]), json!([])), "{report}");

    let report = step(&mut s, json!([{"command":"delete_resource","id":"R3"}]));
    assert_eq!((report["current"].clone(), report["changed_rows"].clone()), (json!(false), json!(["resource:R3"])), "{report}");
    let report = step(&mut s, json!([{"command":"add_resource","id":"R3","name":"Three","resource_type":"labor"}]));
    assert_eq!(resource_order(&s).last().unwrap(), "R3", "the re-added resource is now last");
    assert_eq!((report["current"].clone(), report["changed_rows"].clone(), report["stale_reasons"].clone()), (json!(true), json!([]), json!([])), "{report}");

    // Different content under the same ID names exactly that row.
    let report = step(&mut s, json!([{"command":"delete_wbs","id":"W2"},{"command":"add_wbs","id":"W2","name":"Second B","parent":"ROOT"}]));
    assert_eq!((report["current"].clone(), report["changed_rows"].clone()), (json!(false), json!(["wbs:W2"])), "{report}");
    let report = step(&mut s, json!([{"command":"delete_resource","id":"R3"},{"command":"add_resource","id":"R3","name":"Three","resource_type":"nonlabor"}]));
    assert_eq!((report["current"].clone(), report["changed_rows"].clone()), (json!(false), json!(["wbs:W2", "resource:R3"])), "{report}");
    // Putting the same content back makes it current again, wherever the rows now sit.
    let report = step(&mut s, json!([{"command":"edit_wbs","id":"W2","name":"Second","parent":"ROOT"},{"command":"edit_resource","id":"R3","name":"Three","resource_type":"labor"}]));
    assert_eq!((report["current"].clone(), report["changed_rows"].clone()), (json!(true), json!([])), "{report}");
}

#[test]
fn progress_dates_recovery_unknown_records_and_retained_source() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("pr.db")).unwrap();
    let mut s = Session::new(new_document("PR", "Progress", "2026-11-09 08:00").unwrap()).unwrap();
    command(&mut s, json!({"command":"add_wbs","id":"FIELD","name":"Field","parent":"ROOT"}));
    command(&mut s, json!({"command":"add_wbs","id":"EAST","name":"East","parent":"FIELD"}));
    command(&mut s, json!({"command":"add_wbs","id":"OFFICE","name":"Office","parent":"ROOT"}));
    for (id, wbs, h) in [("A", "EAST", 8), ("B", "FIELD", 16), ("C", "OFFICE", 4)] {
        command(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":wbs,"duration_hours":h}));
    }
    command(&mut s, json!({"command":"link","predecessor":"A","successor":"B"}));
    // A material resource with an explicit unit and a quantity on C.
    command(&mut s, json!({"command":"add_resource","id":"M","name":"Cement","resource_type":"material"}));
    command(&mut s, json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_material_units_v1","resource_id":"M","base_unit":"kg","units":[{"id":"bag","base_quantity":"25.4"}],"price_per_base_unit":{"currency":"CAD","amount":"0.125"}},"replace":false}}));
    command(&mut s, json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_material_quantity_v1","activity_id":"C","resource_id":"M","unit":"bag","planned":"3","actual":"0","remaining":"2"},"replace":false}}));
    command(&mut s, json!({"command":"project_details","name":"Progress","planned_start":"2026-11-09 08:00","data_date":"2026-11-10 13:00"}));
    command(&mut s, json!({"command":"activity_progress","id":"A","status":"completed","actual_start":"2026-11-09 08:00","actual_finish":"2026-11-09 17:00","remaining_duration_hours":0}));
    command(&mut s, json!({"command":"activity_progress","id":"B","status":"in_progress","actual_start":"2026-11-10 08:00","actual_finish":null,"remaining_duration_hours":12}));
    s.schedule().unwrap();
    let before_summary = s.save(&mut w).unwrap();
    let mut staged = stage(&s, json!([summarize()])).unwrap();
    let values = staged.state().summaries[0]["values"].clone();
    let p = &values["project"];
    assert_eq!(p["activities"], json!({"total":3,"not_started":1,"in_progress":1,"completed":1}));
    assert_eq!(p["actual_start"], "2026-11-09 08:00");
    assert!(p["actual_finish"].is_null(), "not every activity is complete");
    assert_eq!(p["start"], "2026-11-09 08:00");
    assert_eq!(wbs_row(&values, "EAST")["actual_finish"], "2026-11-09 17:00");
    assert_eq!(wbs_row(&values, "EAST")["finish"], "2026-11-09 17:00");
    assert_eq!(wbs_row(&values, "EAST")["remaining_duration_sum_minutes"], 0);
    assert_eq!(wbs_row(&values, "FIELD")["actual_start"], "2026-11-09 08:00");
    assert!(wbs_row(&values, "EAST")["lowest_total_float_hours"].is_null(), "completed activities have no float");
    // Material quantities and their cost line roll up by resource and base unit.
    let m = &sam_domain::resource_details::report(s.document()).unwrap().materials[0];
    let expected = json!([{"resource_id":"M","base_unit":"kg","planned":m.planned_base_quantity,"actual":m.actual_base_quantity,"remaining":m.remaining_base_quantity}]);
    assert_eq!(p["materials"], expected);
    assert_eq!(wbs_row(&values, "OFFICE")["materials"], expected);
    assert_eq!(wbs_row(&values, "EAST")["materials"], json!([]));
    let row = resource_row(&values, "M");
    assert_eq!(row["assignments"], 1);
    assert!(row["hours"].is_null());
    assert_eq!(row["materials"], json!([{"base_unit":"kg","planned":m.planned_base_quantity,"actual":m.actual_base_quantity,"remaining":m.remaining_base_quantity}]));
    assert_eq!(row["costs"]["planned"]["item_count"], 1);
    assert_eq!(row["costs"]["planned"]["total"]["currency"], "CAD");
    assert_eq!(wbs_row(&values, "OFFICE")["costs"]["planned"]["total"], row["costs"]["planned"]["total"]);
    let summarized = staged.save(&mut w).unwrap();
    // An unrelated later edit keeps the summary unchanged (and makes it stale).
    let mut later = Session::open(&w, "PR").unwrap();
    command(&mut later, json!({"command":"add_wbs","id":"SPARE","name":"Spare","parent":"ROOT"}));
    later.save(&mut w).unwrap();
    assert_eq!(later.state().summaries, staged.state().summaries);
    // Recovery may not change the stored summary.
    assert!(Session::recover(&w, "PR", before_summary).err().unwrap().contains("Recovery would change the stored summary"));
    assert!(Session::recover(&w, "PR", summarized).is_ok());
    let mut head = Session::open(&w, "PR").unwrap();
    assert!(head.restore(&w, before_summary).err().unwrap().contains("Recovery would change the stored summary"));
    assert!(head.restore(&w, summarized).is_ok());

    // Moving the data date makes the stored summary stale even after a new Schedule.
    let mut moved = Session::open(&w, "PR").unwrap();
    command(&mut moved, json!({"command":"project_details","name":"Progress","planned_start":"2026-11-09 08:00","data_date":"2026-11-11 08:00"}));
    moved.schedule().unwrap();
    let stale = sm::report(&moved).unwrap();
    assert_eq!(stale["current"], false);
    assert!(stale["stale_reasons"].as_array().unwrap().contains(&json!("the data date changed")), "{stale}");
    // A record this build does not recognize is kept but blocks summarization edits.
    let mut state = later.state().clone();
    state.summaries = vec![json!({"kind":"sam_project_summary_v9","future":true})];
    let unknown = Session::from_persisted_state(state.clone(), later.revision()).unwrap();
    assert!(stage(&unknown, json!([summarize()])).err().unwrap().contains("does not recognize"));
    assert!(stage(&unknown, json!([{"command":"clear_summary"}])).err().unwrap().contains("does not recognize"));
    assert!(sm::report(&unknown).unwrap()["unavailable"].as_str().unwrap().contains("does not recognize"));
    // A tampered recognized record refuses to load.
    let mut tampered = later.state().clone();
    tampered.summaries[0]["values"]["project"]["planned_duration_sum_minutes"] = json!(1);
    assert!(Session::from_persisted_state(tampered, later.revision()).err().unwrap().contains("hash"));
    // Admission helpers used by server seed and migration create.
    assert!(sam_domain::summaries::require_reviewed_admission(&later.state().summaries).is_err());

    // An imported project is summarized on the assignments typed from its file; a project that is not
    // scheduled yet is refused for that reason, not for its source.
    let mut doc = new_document("SRC", "Source", "2025-01-06 08:00").unwrap();
    doc.source_xer = Some(sam_domain::workspace::XerSource { encoding: "utf8".into(), sha256: sam_domain::sha256(b""), bytes: vec![] });
    match Session::new(doc) {
        Ok(retained) => assert!(!sm::compute(&retained).err().unwrap().contains("retained source schedule")),
        Err(error) => panic!("retained-source fixture could not be built: {error}"),
    }
}

#[test]
fn state_size_limit_is_reached_and_refused_at_preview() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("big.db")).unwrap();
    let mut doc = new_document("BG", "Big", "2025-01-06 08:00").unwrap();
    let issue = |id: &str, n: usize| sam_domain::project_issues::write_record(&serde_json::from_value(json!({"id":id,"title":"Pad","description":"x".repeat(n),"status":"open"})).unwrap()).unwrap();
    for i in 0..255 {
        doc.project_issues.push(issue(&format!("P{i:03}"), 65_536));
    }
    doc.project_issues.push(issue("TRIM", 0));
    let mut s = Session::new(doc).unwrap();
    command(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}));
    s.schedule().unwrap();
    s.save(&mut w).unwrap();
    let probe = stage(&s, json!([summarize()])).unwrap();
    let measured = serde_json::to_vec(probe.state()).unwrap().len();
    let gap = sm::MAX_STATE_BYTES - measured;
    assert!(gap > 0 && gap < 65_536, "{gap}");
    // Fill the gap exactly: the summary then takes the project to the storage limit.
    let mut fill = Session::open(&w, "BG").unwrap();
    command(&mut fill, json!({"command":"save_issue","issue":{"id":"TRIM","title":"Pad","description":"x".repeat(gap),"status":"open"},"replace":true}));
    fill.save(&mut w).unwrap();
    let mut largest = stage(&fill, json!([summarize()])).unwrap();
    let report = sm::report(&largest).unwrap();
    assert_eq!(report["state_bytes"], json!(sm::MAX_STATE_BYTES));
    largest.save(&mut w).unwrap();
    assert_eq!(serde_json::to_vec(Session::open(&w, "BG").unwrap().state()).unwrap().len(), sm::MAX_STATE_BYTES, "SQLite accepts the largest approved summary");
    // One byte more is refused at Preview with nothing written.
    let over = Session::open(&w, "BG").unwrap();
    let mut cleared = stage(&over, json!([{"command":"clear_summary"}])).unwrap();
    cleared.save(&mut w).unwrap();
    let mut grow = Session::open(&w, "BG").unwrap();
    command(&mut grow, json!({"command":"save_issue","issue":{"id":"TRIM","title":"Pad","description":"x".repeat(gap + 1),"status":"open"},"replace":true}));
    grow.save(&mut w).unwrap();
    let saved = bytes(&Session::open(&w, "BG").unwrap());
    let error = stage(&grow, json!([summarize()])).err().unwrap();
    assert!(error.contains(&format!("would be {} bytes", sm::MAX_STATE_BYTES + 1)) && error.contains("Nothing was written"), "{error}");
    assert_eq!(bytes(&Session::open(&w, "BG").unwrap()), saved);
}

/// Sum of a spread's per-bucket hour texts (the fixture's assignments are whole uniform hours).
fn total(v: &Value) -> u64 {
    v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().parse::<u64>().unwrap()).sum()
}

/// CONTROLS-011 part 1: week, month, quarter and year summaries spread planned and remaining
/// labor and nonlabor hours over calendar buckets, conserve every total and stay reviewed,
/// stored and separate from the schedule; financial periods and unknown names are refused.
#[test]
fn calendar_period_spreads_conserve_totals_roll_up_and_reopen() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("sm.db")).unwrap();
    let s = project(&mut w);
    let before = bytes(&Session::open(&w, "SM").unwrap());
    // Totals carry no spreads, exactly as before.
    let totals = stage(&s, json!([summarize()])).unwrap();
    let record = sm::report(&totals).unwrap()["stored"].clone();
    assert!(record["values"].get("buckets").is_none() && record["values"]["project"].get("spreads").is_none());
    for (period, single) in [("week", false), ("month", false), ("quarter", true), ("year", true)] {
        let staged = stage(&s, json!([{"command":"summarize","period":period}])).unwrap();
        assert_eq!(without_summary(&staged), without_summary(&s), "{period}: only the summary changes");
        let preview = sm::preview(&staged).unwrap();
        assert_eq!(bytes(&Session::open(&w, "SM").unwrap()), before, "{period}: preview writes nothing");
        let report = &preview.summary_report;
        assert_eq!(report["current"], true, "{period}: {report}");
        assert_eq!(report["stored"]["period"], period);
        let values = &report["stored"]["values"];
        assert_eq!(values["period"], period);
        let buckets = values["buckets"].as_array().unwrap();
        assert!(!buckets.is_empty() && buckets.iter().all(|b| b["start"].is_string() && b["finish"].is_string() && b["label"].is_string()));
        if single {
            assert_eq!(buckets.len(), 1, "{period}: the fixture's work sits in one calendar quarter and year");
        }
        let p = &values["project"]["spreads"];
        assert_eq!(p["timescale"], period);
        // Conservation: the spread sums equal the total hours already stored for the row.
        assert_eq!(p["labor"]["planned"].as_array().unwrap().len(), buckets.len());
        assert_eq!(total(&p["labor"]["planned"]), 24);
        assert_eq!(total(&p["labor"]["remaining"]), 24);
        assert_eq!(total(&p["nonlabor"]["planned"]), 4);
        assert_eq!(total(&p["nonlabor"]["remaining"]), 4);
        // WBS rows are inclusive subtrees; resource rows show only their own kind.
        assert_eq!(total(&wbs_row(values, "ROOT")["spreads"]["labor"]["planned"]), 24);
        assert_eq!(total(&wbs_row(values, "FIELD")["spreads"]["labor"]["planned"]), 24);
        assert_eq!(total(&wbs_row(values, "EAST")["spreads"]["labor"]["planned"]), 8);
        assert_eq!(total(&wbs_row(values, "OFFICE")["spreads"]["labor"]["planned"]), 0);
        assert_eq!(total(&wbs_row(values, "OFFICE")["spreads"]["nonlabor"]["planned"]), 4);
        let l = &resource_row(values, "L")["spreads"];
        assert_eq!(total(&l["labor"]["planned"]), 24);
        assert!(l.get("nonlabor").is_none());
        let n = &resource_row(values, "N")["spreads"];
        assert_eq!(total(&n["nonlabor"]["remaining"]), 4);
        assert!(n.get("labor").is_none());
        // The existing totals are unchanged by the period.
        assert_eq!(values["project"]["labor_hours"]["planned"], "24");
    }
    // Commit equals Preview, reopens unchanged and reports current; clearing removes it.
    let mut staged = stage(&s, json!([{"command":"summarize","period":"week"}])).unwrap();
    let preview = sm::preview(&staged).unwrap();
    staged.save(&mut w).unwrap();
    let reopened = Session::open(&w, "SM").unwrap();
    assert_eq!(bytes(&reopened), serde_json::to_vec(&preview.project.state).unwrap());
    assert_eq!(sm::report(&reopened).unwrap()["current"], true);
    // A different period replaces the one record.
    let monthly = stage(&reopened, json!([{"command":"summarize","period":"month"}])).unwrap();
    assert_eq!(monthly.state().summaries.len(), 1);
    assert_eq!(monthly.state().summaries[0]["period"], "month");
    assert!(stage(&reopened, json!([{"command":"clear_summary"}])).unwrap().state().summaries.is_empty());
    // Unknown names are refused; nothing is written.
    for period in ["fortnight"] {
        let error = stage(&s, json!([{"command":"summarize","period":period}])).err().unwrap();
        assert!(error.contains("Nothing was written"), "{error}");
    }
}

/// A weekly summary goes stale when hours move, naming the rows whose spreads changed, and is
/// never updated in place or blocking.
#[test]
fn calendar_summary_goes_stale_when_assigned_hours_change() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("sm.db")).unwrap();
    let s = project(&mut w);
    let mut staged = stage(&s, json!([{"command":"summarize","period":"week"}])).unwrap();
    staged.save(&mut w).unwrap();
    let mut edited = Session::open(&w, "SM").unwrap();
    let stored = edited.state().summaries.clone();
    command(&mut edited, json!({"command":"upsert_activity","previous_id":"C","id":"C","name":"C","wbs":"OFFICE","duration_hours":8}));
    command(&mut edited, json!({"command":"edit_resource_assignment","activity_id":"C","resource_id":"N","planned_units_hours":"8","remaining_units_hours":"8"}));
    edited.schedule().unwrap();
    edited.save(&mut w).unwrap();
    let report = sm::report(&edited).unwrap();
    assert_eq!(report["current"], false, "{report}");
    let rows: Vec<&str> = report["changed_rows"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert!(rows.contains(&"project") && rows.contains(&"wbs:OFFICE") && rows.contains(&"resource:N"), "{rows:?}");
    assert!(!rows.contains(&"wbs:EAST") && !rows.contains(&"resource:L"), "{rows:?}");
    assert_eq!(edited.state().summaries, stored, "never updated in place");
    // Summarizing again, with the same period, makes it current.
    let again = stage(&edited, json!([{"command":"summarize","period":"week"}])).unwrap();
    assert_eq!(sm::report(&again).unwrap()["current"], true);
}

fn save_finance(record: Value) -> Value {
    json!({"command":"edit_finance","edit":{"operation":"save","record":record,"replace":false}})
}
fn bucket_total(spread: &Value, kind: &str, which: &str, i: usize) -> String {
    spread[kind][which][i].as_str().unwrap().to_owned()
}

/// CONTROLS-011 part 2: a financial_period summary spreads planned and remaining hours over the
/// periods of one financial calendar (plus an "outside" bucket), conserves every total, resolves
/// the bare name to the only calendar and refuses unknown or ambiguous calendars.
#[test]
fn financial_period_spreads_conserve_totals_and_resolve_the_calendar() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("sm.db")).unwrap();
    let mut s = project(&mut w);
    // No calendar yet: refused with the reason, nothing written.
    let error = stage(&s, json!([{"command":"summarize","period":"financial_period"}])).err().unwrap();
    assert!(error.contains("no financial calendar"), "{error}");
    for c in [
        save_finance(json!({"kind":"sam_financial_calendar_v1","id":"FY","name":"Fiscal"})),
        save_finance(json!({"kind":"sam_financial_period_v1","id":"P1","calendar_id":"FY","name":"Early Jan","start":"2025-01-01","end":"2025-01-06"})),
        save_finance(json!({"kind":"sam_financial_period_v1","id":"P2","calendar_id":"FY","name":"Rest of Jan","start":"2025-01-07","end":"2025-01-31"})),
    ] {
        command(&mut s, c);
    }
    s.schedule().unwrap();
    s.save(&mut w).unwrap();
    // The bare name resolves to the only calendar and is stored as that calendar.
    let staged = stage(&s, json!([{"command":"summarize","period":"financial_period"}])).unwrap();
    assert_eq!(staged.state().summaries[0]["period"], "financial_period:FY");
    assert_eq!(without_summary(&staged), without_summary(&s), "only the summary changes");
    let report = sm::preview(&staged).unwrap().summary_report;
    assert_eq!(report["current"], true, "{report}");
    let values = &report["stored"]["values"];
    assert_eq!(values["period"], "financial_period:FY");
    let buckets = values["buckets"].as_array().unwrap();
    assert_eq!(buckets.len(), 3, "two periods and the outside bucket");
    assert_eq!(buckets[0]["period_id"], "P1");
    assert_eq!(buckets[0]["finish"], "2025-01-07", "the exclusive finish is the day after the inclusive end");
    assert!(buckets[2]["period_id"].is_null());
    let p = &values["project"]["spreads"];
    // Conservation: the buckets add to the totals already stored for the row.
    assert_eq!(total(&p["labor"]["planned"]), 24);
    assert_eq!(total(&p["labor"]["remaining"]), 24);
    assert_eq!(total(&p["nonlabor"]["planned"]), 4);
    assert_eq!(bucket_total(p, "labor", "planned", 2), "0", "every working day falls in a period");
    // A starts on the data date (Mon 6 Jan) and is the only labor that day; C is the nonlabor.
    assert_eq!(bucket_total(p, "labor", "planned", 0), "8");
    assert_eq!(bucket_total(p, "nonlabor", "planned", 0), "4");
    assert_eq!(total(&wbs_row(values, "ROOT")["spreads"]["labor"]["planned"]), 24);
    assert_eq!(total(&resource_row(values, "L")["spreads"]["labor"]["planned"]), 24);
    assert!(resource_row(values, "L")["spreads"].get("nonlabor").is_none());
    assert_eq!(values["project"]["labor_hours"]["planned"], "24", "totals are unchanged by the period");
    // Naming the calendar gives the same record.
    let named = stage(&s, json!([{"command":"summarize","period":"financial_period","financial_calendar":"FY"}])).unwrap();
    assert_eq!(named.state().summaries[0]["period"], "financial_period:FY");
    // Unknown calendar, and a calendar name with another period, are refused.
    let error = stage(&s, json!([{"command":"summarize","period":"financial_period","financial_calendar":"NOPE"}])).err().unwrap();
    assert!(error.contains("not in this project"), "{error}");
    let error = stage(&s, json!([{"command":"summarize","period":"week","financial_calendar":"FY"}])).err().unwrap();
    assert!(error.contains("Nothing was written"), "{error}");
    // A second calendar makes the bare name ambiguous; naming one still works.
    command(&mut s, save_finance(json!({"kind":"sam_financial_calendar_v1","id":"ALT","name":"Other"})));
    command(&mut s, save_finance(json!({"kind":"sam_financial_period_v1","id":"Q1","calendar_id":"ALT","name":"Q1","start":"2025-01-01","end":"2025-03-31"})));
    s.schedule().unwrap();
    s.save(&mut w).unwrap();
    let error = stage(&s, json!([{"command":"summarize","period":"financial_period"}])).err().unwrap();
    assert!(error.contains("several financial calendars"), "{error}");
    let alt = stage(&s, json!([{"command":"summarize","period":"financial_period","financial_calendar":"ALT"}])).unwrap();
    let alt_report = sm::report(&alt).unwrap();
    let alt_values = &alt_report["stored"]["values"];
    assert_eq!(alt_values["buckets"].as_array().unwrap().len(), 2, "one period plus the outside bucket");
    assert_eq!(total(&alt_values["project"]["spreads"]["labor"]["planned"]), 24);
    assert_eq!(bucket_total(&alt_values["project"]["spreads"], "labor", "planned", 1), "0");
    // Commit equals Preview and reopens current; another period replaces the one record.
    let mut staged = stage(&s, json!([{"command":"summarize","period":"financial_period","financial_calendar":"FY"}])).unwrap();
    staged.save(&mut w).unwrap();
    let reopened = Session::open(&w, "SM").unwrap();
    assert_eq!(sm::report(&reopened).unwrap()["current"], true);
    let weekly = stage(&reopened, json!([{"command":"summarize","period":"week"}])).unwrap();
    assert_eq!(weekly.state().summaries.len(), 1);
    assert_eq!(weekly.state().summaries[0]["period"], "week");
}

/// Hours on days no period of the calendar covers are kept in the outside bucket, not lost.
#[test]
fn financial_period_hours_outside_every_period_are_kept() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("sm.db")).unwrap();
    let mut s = project(&mut w);
    command(&mut s, save_finance(json!({"kind":"sam_financial_calendar_v1","id":"FY","name":"Fiscal"})));
    command(&mut s, save_finance(json!({"kind":"sam_financial_period_v1","id":"P1","calendar_id":"FY","name":"First day","start":"2025-01-06","end":"2025-01-06"})));
    s.schedule().unwrap();
    s.save(&mut w).unwrap();
    let staged = stage(&s, json!([{"command":"summarize","period":"financial_period"}])).unwrap();
    let report = sm::report(&staged).unwrap();
    let values = &report["stored"]["values"];
    let p = &values["project"]["spreads"];
    assert_eq!(values["buckets"].as_array().unwrap().len(), 2);
    assert_eq!(total(&p["labor"]["planned"]), 24);
    assert_eq!(bucket_total(p, "labor", "planned", 0), "8");
    assert_eq!(bucket_total(p, "labor", "planned", 1), "16", "the second activity falls after the only period");
}

fn field<'a>(row: &'a Value, id: &str) -> &'a Value {
    row["custom_fields"].as_array().unwrap().iter().find(|f| f["field_id"] == id).unwrap()
}

/// CONTROLS-011 part 2: activity custom fields are summed (Integer, Number) or counted per project
/// and WBS row; a project that defines none stores no custom-field values; a changed value makes
/// the summary stale and names exactly the rows whose activities hold it.
#[test]
fn custom_fields_roll_up_by_wbs_and_go_stale_when_a_value_changes() {
    let temp = test_temp::TempDir::new();
    let mut w = sam_storage::Workspace::create(&temp.path().join("sm.db")).unwrap();
    let mut s = project(&mut w);
    // No definitions: no custom_fields key anywhere, as before.
    let none = stage(&s, json!([summarize()])).unwrap();
    let none_report = sm::report(&none).unwrap();
    let record = &none_report["stored"]["values"];
    assert!(record["project"].get("custom_fields").is_none() && wbs_row(record, "EAST").get("custom_fields").is_none());
    for c in [
        json!({"command":"save_activity_integer_field","id":"QTY","name":"Quantity","replace":false}),
        json!({"command":"save_activity_number_field","id":"WT","name":"Weight","replace":false}),
        json!({"command":"save_activity_text_field","id":"NOTE","name":"Note","replace":false}),
        json!({"command":"set_activity_field_integer","activity_id":"A","field_id":"QTY","integer":"3","replace":false}),
        json!({"command":"set_activity_field_integer","activity_id":"C","field_id":"QTY","integer":"4","replace":false}),
        json!({"command":"set_activity_field_number","activity_id":"A","field_id":"WT","number":"1.50","replace":false}),
        json!({"command":"set_activity_field_number","activity_id":"B","field_id":"WT","number":"2.25","replace":false}),
        json!({"command":"set_activity_field_text","activity_id":"B","field_id":"NOTE","text":"x","replace":false}),
    ] {
        command(&mut s, c);
    }
    s.schedule().unwrap();
    s.save(&mut w).unwrap();
    for period in ["totals", "week"] {
        let staged = stage(&s, json!([{"command":"summarize","period":period}])).unwrap();
        let report = sm::report(&staged).unwrap();
        assert_eq!(report["current"], true, "{period}: {report}");
        let values = &report["stored"]["values"];
        let project = &values["project"];
        assert_eq!(field(project, "QTY")["sum"], "7");
        assert_eq!(field(project, "QTY")["set_count"], 2);
        assert_eq!(field(project, "WT")["sum"], "3.75");
        assert_eq!(field(project, "NOTE")["set_count"], 1);
        assert!(field(project, "NOTE").get("sum").is_none());
        assert!(project["custom_fields_unavailable"].is_null());
        // WBS rows are inclusive subtrees: A is under EAST (inside FIELD), B under FIELD, C under OFFICE.
        assert_eq!(field(wbs_row(values, "EAST"), "QTY")["sum"], "3");
        assert_eq!(field(wbs_row(values, "FIELD"), "QTY")["sum"], "3");
        assert_eq!(field(wbs_row(values, "FIELD"), "WT")["sum"], "3.75");
        assert_eq!(field(wbs_row(values, "OFFICE"), "QTY")["sum"], "4");
        assert_eq!(field(wbs_row(values, "OFFICE"), "WT")["sum"], "0.00");
        assert_eq!(field(wbs_row(values, "OFFICE"), "WT")["set_count"], 0);
    }
    // A value changed after summarizing makes the summary stale, naming the rows that hold it.
    let mut staged = stage(&s, json!([summarize()])).unwrap();
    staged.save(&mut w).unwrap();
    let mut edited = Session::open(&w, "SM").unwrap();
    command(&mut edited, json!({"command":"set_activity_field_integer","activity_id":"B","field_id":"QTY","integer":"5","replace":false}));
    edited.schedule().unwrap();
    edited.save(&mut w).unwrap();
    let report = sm::report(&edited).unwrap();
    assert_eq!(report["current"], false, "{report}");
    let rows: Vec<&str> = report["changed_rows"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert!(rows.contains(&"project") && rows.contains(&"wbs:FIELD"), "{rows:?}");
    assert!(!rows.contains(&"wbs:OFFICE") && !rows.contains(&"wbs:EAST"), "{rows:?}");
}
