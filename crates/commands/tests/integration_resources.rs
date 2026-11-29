// project_controls (N3-TIMESHEET-APPROVAL is an EPPM-path row the brief leaves out; coverage.py lists it as
// skipped). Written during the build; run once at the end (RUN-AT-END.md in
// test-support/integration.rs.
//
// Decided: the resource workflows run on projects made in SAM (the kit's native builders plus the reviewed resource
// route), because an imported project keeps its RSRC / TASKRSRC rows as retained source and edits them only
// after the reviewed resource copy (the copy itself is exercised once here, in RESOURCES-LOCAL-DIRECTORY, on
// re-imported project's retained file, since a re-imported XER holds its resources as source records.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod integration { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/integration.rs")); }

use integration::*;
use sam_commands::{Command, Session, xer_export::Mode};
use sam_exchange::{TextEncoding, XerDocument};
use sam_storage::Workspace;
use serde_json::{Value, json};
use std::path::Path;

fn usd(amount: &str) -> Value {
    json!({"currency": CURRENCY, "amount": amount})
}
fn save_detail(record: Value) -> Command {
    cmd(json!({"command":"edit_resource_details","edit":{"operation":"save","record":record,"replace":false}}))
}
fn finance(record: Value) -> Command {
    cmd(json!({"command":"edit_finance","edit":{"operation":"save","record":record,"replace":false}}))
}
fn progress_with_hours(id: &str, start: &str, remaining: u32, rows: Value) -> Command {
    cmd(json!({"command":"assigned_activity_progress","id":id,"status":"in_progress","actual_start":start,"actual_finish":null,"remaining_duration_hours":remaining,"assignments":rows}))
}
fn data_date(date: &str) -> Command {
    cmd(json!({"command":"project_details","name":"Endsuite native project","planned_start":NATIVE_START,"data_date":date}))
}

/// The crew project with a USD 40/h flat price on R, scheduled.
fn priced_crew(id: &str) -> Bench {
    let bench = Bench::native_crew(id);
    bench.apply(cmd(json!({"command":"set_resource_price","resource_id":"R","price":usd("40")})));
    bench.schedule(None);
    bench
}

/// A one-activity project with one Labor resource R (USD 0.01 an hour, 1 hour on an 8-hour task), scheduled and
/// saved, with a Frozen baseline captured; the Data Date then moved to midday (the indicators and planned-value
/// contracts' fixture). Returns the bench and the baseline ID.
fn frozen(id: &str) -> (Bench, String) {
    let bench = Bench::native(id);
    bench.apply_all(vec![
        Command::UpsertActivity { previous_id: None, id: "A".into(), name: "Task".into(), wbs: "ROOT".into(), duration_hours: 8 },
        cmd(json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"})),
        cmd(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"1","remaining_units_hours":"1"})),
        cmd(json!({"command":"set_resource_price","resource_id":"R","price":usd("0.01")})),
    ]);
    bench.schedule(None);
    let captured = bench.commit(|s| s.capture_baseline("Frozen").map(|_| ()));
    let baseline = captured.state().baselines.keys().next().cloned().expect("the Frozen baseline is captured");
    bench.apply(data_date("2027-01-04 12:00"));
    (bench, baseline)
}

/// The XER export written and imported into a new workspace; each named resource is an RSRC row of the written file
/// and of the re-imported project's retained file.
fn resources_back(bench: &Bench, resources: &[&str]) -> (Exported, Bench) {
    let (exported, back) = bench.xer_back();
    for r in resources {
        exported.row("RSRC", "rsrc_short_name", r);
    }
    let source = back.open().document().source_xer.clone().expect("the re-imported project keeps its source file");
    let retained = XerDocument::parse(source.bytes, TextEncoding::Windows1252).unwrap();
    let names: Vec<String> = retained.table("RSRC").map(|t| {
        let col = t.field("rsrc_short_name").unwrap();
        t.rows.iter().map(|row| row[col].clone()).collect()
    }).unwrap_or_default();
    for r in resources {
        assert!(names.iter().any(|n| n == r), "the re-imported file holds resource {r}: {names:?}");
    }
    (exported, back)
}

/// File > Export > XER refuses this project in words before any byte is written.
fn xer_refuses(bench: &Bench, needle: &str) -> String {
    let session = bench.open();
    let path = bench.fresh_path("refused", "xer");
    let obs = bench.read().obs().unwrap();
    let mode = if session.state().calculation.is_some() { Mode::Calculated } else { Mode::Inputs };
    let error = session.preview_xer_export(&path, EXPORT_DATE, CURRENCY, Some(&obs), mode).err()
.unwrap_or_else(|| panic!("the XER export was accepted; it should refuse ({needle})"));
    assert!(error.contains(needle), "the refusal names {needle:?}: {error}");
    assert!(!path.exists(), "the refused export wrote a file");
    error
}

/// The XML export of the project names each value (resource names, IDs) somewhere in its text, and imports.
fn xml_names(bench: &Bench, values: &[&str]) {
    let (path, back) = bench.xml_back();
    let text = read_text(&path);
    for v in values {
        assert!(text.contains(v), "the XML holds {v}");
    }
    assert!(!back.open().document().input.activities.is_empty(), "the XML imports with its activities");
}

/// The write-safety cases of a change the Session makes directly and Commit Changes saves (baseline capture,
/// performance inputs): saved once with one new revision; refused with zero writes over a moved head and without the
/// write right.
fn direct_safety(bench: &Bench, what: &str, edit: impl Fn(&mut Session) -> Result<(), String>) {
    for case in ["commit", "stale-revision", "lost-permission"] {
        let db = bench.fresh_path(&format!("direct-{case}"), "db");
        bench.read().backup(&db).unwrap();
        let head = Workspace::open_read_only(&db).unwrap().load(&bench.id).unwrap().revision;
        let mut session = Session::open(&Workspace::open_read_only(&db).unwrap(), &bench.id).unwrap();
        match case {
            "commit" => {
                edit(&mut session).unwrap_or_else(|e| panic!("{what}: {e}"));
                let revision = session.save(&mut Workspace::open(&db).unwrap()).unwrap_or_else(|e| panic!("{what}: Commit refused: {e}"));
                assert_eq!(revision, head + 1, "{what}: one new revision");
                let back = Session::open(&Workspace::open_read_only(&db).unwrap(), &bench.id).unwrap();
                assert_eq!(digest(&back), digest(&session), "{what}: a fresh read differs from the Commit");
            }
            "stale-revision" => {
                let mut other = Session::open(&Workspace::open_read_only(&db).unwrap(), &bench.id).unwrap();
                other_edit(&mut other).unwrap();
                other.save(&mut Workspace::open(&db).unwrap()).unwrap();
                let moved = fingerprint(&db);
                edit(&mut session).unwrap_or_else(|e| panic!("{what}: {e}"));
                assert!(session.save(&mut Workspace::open(&db).unwrap()).is_err(), "{what}: a Commit over a moved head was saved");
                assert_eq!(fingerprint(&db), moved, "{what}: the refused Commit wrote");
            }
            _ => {
                Workspace::open(&db).unwrap().take_project_lock(&bench.id, sam_storage::locks::LockKind::Exclusive, OTHER_HOLDER).unwrap();
                let locked = fingerprint(&db);
                edit(&mut session).unwrap_or_else(|e| panic!("{what}: {e}"));
                assert!(session.save(&mut Workspace::open(&db).unwrap()).is_err(), "{what}: a Commit without the write right was saved");
                assert_eq!(fingerprint(&db), locked, "{what}: the refused Commit wrote");
            }
        }
    }
}

fn earned_request(bench: &Bench, baseline: &str, percent: &str) -> sam_domain::earned_value::EarnedValueRequest {
    serde_json::from_value(json!({"baseline_id":baseline,"expected_revision":bench.head(),"data_date":"2027-01-04 12:00","performance":[{"activity_id":"A","percent":percent}]})).unwrap()
}
fn planned_request(bench: &Bench, baseline: &str) -> sam_domain::planned_value::PlannedValueRequest {
    sam_domain::planned_value::PlannedValueRequest {
        baseline_id: baseline.into(), expected_revision: bench.head(), data_date: bench.open().document().input.project.data_date.clone(),
    }
}

#[test]
fn integration_resource_schedule_indicators() {
    let (bench, baseline) = frozen("ES-SPI");
    let request = earned_request(&bench, &baseline, "50");
    let explicit = bench.open().schedule_indicators(&request).unwrap_or_else(|e| panic!("schedule-indicators: {e}"));
    assert_eq!(explicit.rows.len(), 1, "one indicator row for A");
    // Save the performance inputs (Project > Performance Inputs, create), then the saved route reads the same.
    direct_safety(&bench, "save performance inputs", |s| s.stage_performance_inputs(&earned_request(&bench, &baseline, "50"), false));
    let saved = bench.commit(|s| s.stage_performance_inputs(&request, false));
    let report = saved.saved_schedule_indicators().unwrap();
    assert_eq!(serde_json::to_value(&report.rows).unwrap(), serde_json::to_value(&explicit.rows).unwrap(), "the saved route equals the explicit one");
    let reopened = bench.reopen(&saved);
    assert_eq!(serde_json::to_value(reopened.saved_schedule_indicators().unwrap().rows).unwrap(), serde_json::to_value(&explicit.rows).unwrap());
    let out = bench.fresh_path("indicators", "json");
    reopened.export_saved_schedule_indicators(&out).unwrap();
    assert!(reopened.export_saved_schedule_indicators(&out).is_err(), "the export is create-only");
    if bench.open().state().calculation.is_none() {
        bench.schedule(None);
    }
    let exported = bench.xer(Mode::Calculated);
    assert!(exported.warnings.iter().any(|w| w.contains("performance_inputs")), "{:?}", exported.warnings);
    bench.xer_back();
}

#[test]
fn integration_wbs_resource_planned_value() {
    let bench = Bench::native("ES-WBSPV");
    let mut commands = vec![
        cmd(json!({"command":"add_wbs","id":"MID","name":"Middle","parent":"ROOT"})),
        cmd(json!({"command":"add_wbs","id":"LEAF","name":"Leaf","parent":"MID"})),
    ];
    for (id, wbs, price) in [("A", "ROOT", "0.01"), ("B", "MID", "0.02"), ("C", "LEAF", "0.03")] {
        commands.push(Command::UpsertActivity { previous_id: None, id: id.into(), name: id.into(), wbs: wbs.into(), duration_hours: 8 });
        commands.push(cmd(json!({"command":"add_resource","id":id,"name":id,"resource_type":"labor"})));
        commands.push(cmd(json!({"command":"add_resource_assignment","activity_id":id,"resource_id":id,"planned_units_hours":"1","remaining_units_hours":"1"})));
        commands.push(cmd(json!({"command":"set_resource_price","resource_id":id,"price":usd(price)})));
    }
    bench.apply_all(commands);
    bench.schedule(None);
    let captured = bench.commit(|s| s.capture_baseline("Frozen tree").map(|_| ()));
    let baseline = captured.state().baselines.keys().next().cloned().unwrap();
    bench.apply(data_date("2027-01-04 09:00"));
    let session = bench.open();
    let before = bench.fingerprint();
    let report = serde_json::to_value(session.wbs_planned_value(&planned_request(&bench, &baseline)).unwrap()).unwrap();
    assert_eq!(bench.fingerprint(), before, "the report is read-only");
    let mid = report["wbs"].as_array().unwrap().iter().find(|r| r.to_string().contains("MID")).cloned().expect("a MID row");
    assert!(mid.to_string().contains("subtree"), "the MID row has its subtree rollup: {mid}");
    let reopened = bench.reopen(&session);
    assert_eq!(serde_json::to_value(reopened.wbs_planned_value(&planned_request(&bench, &baseline)).unwrap()).unwrap(), report);
    let out = bench.fresh_path("wbs-pv", "json");
    reopened.export_wbs_planned_value(&planned_request(&bench, &baseline), &out).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&std::fs::read(&out).unwrap()).unwrap(), report, "the export is the report");
    assert!(reopened.export_wbs_planned_value(&planned_request(&bench, &baseline), &out).is_err(), "create-only");
    resources_back(&bench, &["A", "B", "C"]);
}

#[test]
fn integration_baseline_resource_planned_value() {
    let (bench, baseline) = frozen("ES-PV");
    let session = bench.open();
    let report = session.planned_value(&planned_request(&bench, &baseline)).unwrap_or_else(|e| panic!("planned-value: {e}"));
    let row = serde_json::to_value(&report.rows[0]).unwrap();
    assert_eq!(row["budget"]["amount"], "1/100", "budget: 1 hour at USD 0.01: {row}");
    assert_eq!(row["planned_value"]["amount"], "1/200", "half the working time elapsed by midday: {row}");
    let reopened = bench.reopen(&session);
    assert_eq!(serde_json::to_value(reopened.planned_value(&planned_request(&bench, &baseline)).unwrap()).unwrap(), serde_json::to_value(&report).unwrap());
    let out = bench.fresh_path("pv", "json");
    reopened.export_planned_value(&planned_request(&bench, &baseline), &out).unwrap();
    assert!(out.exists());
    // A stale request (an older revision) is refused.
    let stale = planned_request(&bench, &baseline);
    bench.commit(other_edit);
    assert!(bench.open().planned_value(&stale).is_err(), "a request for an older revision is refused");
    bench.xer_back();
}

#[test]
fn integration_dated_remaining_costs() {
    let bench = Bench::native_crew("ES-DATED");
    let prices = json!({"command":"set_dated_resource_prices","resource_id":"R","prices":[
        {"effective":"2027-01-01 00:00","price_per_hour":usd("40")},
        {"effective":"2027-01-04 10:00","price_per_hour":usd("50")}]});
    bench.command_safety("dated resource prices", cmd(prices.clone()));
    let saved = bench.apply(cmd(prices));
    let scheduled = bench.schedule(None);
    let report = serde_json::to_value(sam_commands::dated_costs(scheduled.document()).unwrap()).unwrap();
    let text = report.to_string();
    assert!(text.contains("\"40\"") && text.contains("\"50\""), "the dated report prices hours before and after the change: {report}");
    let reopened = bench.reopen(&scheduled);
    assert_eq!(serde_json::to_value(sam_commands::dated_costs(reopened.document()).unwrap()).unwrap(), report);
    let _ = saved;
    let (exported, _) = resources_back(&bench, &["R"]);
    let rsrc = exported.cell("RSRC", "rsrc_short_name", "R", "rsrc_id");
    let rates: Vec<_> = exported.rows("RSRCRATE").into_iter().filter(|r| r["rsrc_id"] == rsrc).collect();
    assert_eq!(rates.len(), 2, "two dated rate rows: {rates:?}");
}

#[test]
fn integration_resource_capacity() {
    let bench = Bench::native_crew("ES-CAP");
    let scheduled = bench.schedule(None);
    let report = serde_json::to_value(sam_commands::resource_usage(scheduled.document()).unwrap()).unwrap();
    assert_eq!(report["kind"], "sam_project_remaining_usage_v1");
    assert!(report.to_string().contains("overload"), "A and B overlap on a one-unit crew: {report}");
    bench.command_safety("Edit Capacity", cmd(json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":"2"})));
    bench.apply(cmd(json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":"2"})));
    let raised = bench.schedule(None);
    let after = serde_json::to_value(sam_commands::resource_usage(raised.document()).unwrap()).unwrap();
    assert_ne!(after, report, "a raised capacity changes the remaining overload");
    bench.reopen(&raised);
    bench.apply(cmd(json!({"command":"set_resource_price","resource_id":"R","price":usd("40")})));
    let (exported, _) = resources_back(&bench, &["R"]);
    let rsrc = exported.cell("RSRC", "rsrc_short_name", "R", "rsrc_id");
    assert_eq!(exported.row("RSRCRATE", "rsrc_id", &rsrc)["max_qty_per_hr"].parse::<f64>().unwrap(), 2.0, "Max Units/Time is the capacity");
}

#[test]
fn integration_resource_flat_costs() {
    let bench = priced_crew("ES-FLAT");
    bench.apply_all(vec![
        data_date("2027-01-04 10:00"),
        progress_with_hours("A", NATIVE_START, 2, json!([{"resource_id":"R","actual_units_hours":"2","remaining_units_hours":"2"}])),
    ]);
    bench.command_safety("assignment actual cost", cmd(json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"R","cost":usd("75")})));
    let costed = bench.apply(cmd(json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"R","cost":usd("75")})));
    let scheduled = bench.schedule(None);
    let report = serde_json::to_value(sam_commands::cost_network::report(&scheduled).unwrap()).unwrap();
    let text = report.to_string();
    assert!(text.contains("\"75\""), "the explicit actual cost is shown: {report}");
    assert!(text.contains("\"80\""), "remaining 2 h at USD 40 = 80: {report}");
    assert_eq!(serde_json::to_value(sam_commands::cost_network::report(&bench.reopen(&scheduled)).unwrap()).unwrap(), report);
    let _ = costed;
    let exported = bench.xer(Mode::Calculated);
    let task = exported.task("A")["task_id"].clone();
    let assignment = exported.row("TASKRSRC", "task_id", &task);
    assert_eq!(assignment["act_reg_cost"].parse::<f64>().unwrap_or(-1.0), 75.0, "XER TASKRSRC.act_reg_cost");
    resources_back(&bench, &["R"]);
}

#[test]
fn integration_assignment_progress_calculation() {
    let bench = priced_crew("ES-APC");
    bench.apply_all(vec![
        data_date("2027-01-04 10:00"),
        progress_with_hours("A", NATIVE_START, 2, json!([{"resource_id":"R","actual_units_hours":"2","remaining_units_hours":"2"}])),
    ]);
    let scheduled = bench.schedule(None);
    let row = calc(&scheduled, "A");
    let rows: Vec<sam_domain::assignments::ResourceCalculation> = serde_json::from_str(&row[sam_domain::assignments::RESULT_FIELD]).unwrap();
    let r = rows.iter().find(|r| r.resource_id == "R").expect("R's calculated row");
    assert_eq!(r.remaining_units_per_hour, "1", "2 remaining units over 2 remaining hours");
    assert_eq!(value(&scheduled, "A", "remain_drtn_hr_cnt"), "2");
    let reopened = bench.reopen(&scheduled);
    assert_eq!(calc(&reopened, "A")[sam_domain::assignments::RESULT_FIELD], row[sam_domain::assignments::RESULT_FIELD], "the cache reopens exactly");
    let exported = bench.xer(Mode::Calculated);
    let task = exported.task("A")["task_id"].clone();
    let assignment = exported.row("TASKRSRC", "task_id", &task);
    assert_eq!(assignment["act_reg_qty"].parse::<f64>().unwrap_or(-1.0), 2.0, "XER actual units");
    assert_eq!(assignment["remain_qty"].parse::<f64>().unwrap_or(-1.0), 2.0, "XER remaining units");
    bench.xer_back();
    bench.schedule_safety(None);
}

#[test]
fn integration_assignment_progress_inputs() {
    let bench = priced_crew("ES-API");
    bench.apply(data_date("2027-01-04 10:00"));
    let entry = progress_with_hours("A", NATIVE_START, 2, json!([{"resource_id":"R","actual_units_hours":"2.125","remaining_units_hours":"1.875"}]));
    bench.command_safety("assignment progress", entry.clone());
    let saved = bench.apply(entry);
    let a = activity(&saved, "A");
    assert_eq!(a.status, "in_progress");
    let row = &a.resources[0];
    assert_eq!(row["actual_units_hours"], "2.125", "the exact decimal is kept: {row}");
    assert_eq!(row["remaining_units_hours"], "1.875");
    let reopened = bench.reopen(&saved);
    assert_eq!(activity(&reopened, "A").resources[0]["actual_units_hours"], "2.125");
    // Undo restores the earlier inputs in the working copy.
    let mut working = bench.open();
    stage(&mut working, progress_with_hours("A", NATIVE_START, 2, json!([{"resource_id":"R","actual_units_hours":"3","remaining_units_hours":"1"}]))).unwrap();
    assert!(working.undo());
    assert_eq!(activity(&working, "A").resources[0]["actual_units_hours"], "2.125");
    // An impossible entry (actual units on an unstarted activity) is refused with nothing written.
    bench.refused(cmd(json!({"command":"assigned_activity_progress","id":"B","status":"not_started","actual_start":null,"actual_finish":null,"remaining_duration_hours":2,"assignments":[{"resource_id":"R","actual_units_hours":"1","remaining_units_hours":"1"}]})));
    bench.schedule(None);
    let (exported, _) = bench.xer_back();
    let task = exported.task("A")["task_id"].clone();
    assert_eq!(exported.row("TASKRSRC", "task_id", &task)["act_reg_qty"].parse::<f64>().unwrap_or(-1.0), 2.125);
}

#[test]
fn integration_resource_finish_by_windows() {
    let bench = Bench::native("ES-DEAD");
    bench.apply_all(vec![
        Command::UpsertActivity { previous_id: None, id: "A".into(), name: "A".into(), wbs: "ROOT".into(), duration_hours: 8 },
        cmd(json!({"command":"add_resource","id":"D","name":"Day crew","resource_type":"labor"})),
        cmd(json!({"command":"assign_resource_calendar","resource_id":"D","calendar_id":"STANDARD-5D"})),
        cmd(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"D","planned_units_hours":"6","remaining_units_hours":"4"})),
    ]);
    let scheduled = bench.schedule(None);
    let bytes = serde_json::to_vec(scheduled.document()).unwrap();
    let request = json!({"kind":"sam_resource_deadline_request_v1","finish_by":"2027-01-06 17:00","scenario":{
        "kind":"sam_resource_dependent_preview_v1","document_sha256":sam_domain::sha256(&bytes),"activity_id":"A",
        "rates":[{"resource_id":"D","units_per_hour":"1","drives_activity":true}]}});
    let before = bench.fingerprint();
    let report = serde_json::to_value(sam_commands::preview_resource_deadline(&bytes, &serde_json::to_vec(&request).unwrap()).unwrap_or_else(|e| panic!("preview-resource-deadline: {e}"))).unwrap();
    assert_eq!(bench.fingerprint(), before, "read-only");
    let window = &report["deadline"]["assignment_windows"][0]["planned"];
    assert!(window["latest_finish"].as_str().unwrap_or("") <= "2027-01-06 17:00", "the latest finish is by the finish-by date: {report}");
    assert!(report.to_string().contains("planned_meets_finish_by"), "{report}");
    // A document that is not the hashed one is refused.
    let mut other = bytes.clone();
    other.push(b' ');
    assert!(sam_commands::preview_resource_deadline(&other, &serde_json::to_vec(&request).unwrap()).is_err(), "a hash conflict refuses");
    bench.reopen(&scheduled);
}

#[test]
fn integration_resources_dependent_preview() {
    let bench = Bench::native("ES-RDP");
    bench.apply_all(vec![
        Command::UpsertActivity { previous_id: None, id: "A".into(), name: "A".into(), wbs: "ROOT".into(), duration_hours: 8 },
        cmd(json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"})),
        cmd(json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"})),
        cmd(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"12","remaining_units_hours":"12"})),
        cmd(json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"resource_dependent","duration_type":"fixed_units_per_time"})),
    ]);
    bench.command_safety("Fixed Rate", cmd(json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"1.5"})));
    let saved = bench.apply(cmd(json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"1.5"})));
    let bytes = serde_json::to_vec(saved.document()).unwrap();
    let before = bench.fingerprint();
    let report = serde_json::to_value(sam_commands::preview_saved_resource_rates(&bytes, "A").unwrap_or_else(|e| panic!("Preview Dates: {e}"))).unwrap();
    assert_eq!(bench.fingerprint(), before, "Preview Dates writes nothing");
    assert!(report.to_string().contains("2027-01-0"), "the scenario has dated windows: {report}");
    let reopened = bench.reopen(&saved);
    assert_eq!(serde_json::to_value(sam_commands::preview_saved_resource_rates(&serde_json::to_vec(reopened.document()).unwrap(), "A").unwrap()).unwrap(), report);
    bench.xer_back();
}

#[test]
fn integration_resources_001() {
    let bench = Bench::native_network("ES-LAB");
    let add = vec![
        cmd(json!({"command":"add_resource","id":"LAB","name":"Labor crew","resource_type":"labor"})),
        cmd(json!({"command":"assign_resource_calendar","resource_id":"LAB","calendar_id":"STANDARD-5D"})),
        cmd(json!({"command":"set_resource_price","resource_id":"LAB","price":usd("55")})),
        cmd(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"LAB","planned_units_hours":"40","remaining_units_hours":"40"})),
    ];
    let saved = bench.apply_all(add);
    let report = serde_json::to_value(sam_commands::resource_network::report(&saved).unwrap()).unwrap();
    assert!(report.to_string().contains("LAB"), "the resource is listed: {report}");
    let lab = saved.document().resource_directory.iter().find(|r| r.id == "LAB").expect("LAB in the directory");
    assert_eq!(lab.resource_type.label(), "Labor");
    bench.reopen(&saved);
    bench.command_safety("edit resource", cmd(json!({"command":"edit_resource","id":"LAB","name":"Renamed crew","resource_type":"labor"})));
    // An assigned resource cannot be deleted.
    bench.refused(cmd(json!({"command":"delete_resource","id":"LAB"})));
    let scheduled = bench.schedule(None);
    let (exported, _) = resources_back(&bench, &["LAB"]);
    assert_eq!(exported.cell("RSRC", "rsrc_short_name", "LAB", "rsrc_type"), "RT_Labor");
    let _ = scheduled;
    xml_names(&bench, &["Labor crew"]);
}

#[test]
fn integration_resources_002() {
    let bench = Bench::native_network("ES-NONLAB");
    let saved = bench.apply_all(vec![
        cmd(json!({"command":"add_resource","id":"CRANE","name":"Crane","resource_type":"nonlabor"})),
        cmd(json!({"command":"assign_resource_calendar","resource_id":"CRANE","calendar_id":"STANDARD-5D"})),
        cmd(json!({"command":"set_resource_price","resource_id":"CRANE","price":usd("140")})),
        cmd(json!({"command":"add_resource_assignment","activity_id":"B","resource_id":"CRANE","planned_units_hours":"16","remaining_units_hours":"16"})),
    ]);
    assert_eq!(saved.document().resource_directory.iter().find(|r| r.id == "CRANE").unwrap().resource_type.label(), "Nonlabor");
    let scheduled = bench.schedule(None);
    let costs = serde_json::to_value(sam_commands::cost_network::report(&scheduled).unwrap()).unwrap();
    assert!(costs.to_string().contains("2240"), "16 h at USD 140: {costs}");
    bench.reopen(&scheduled);
    let (exported, _) = resources_back(&bench, &["CRANE"]);
    assert_eq!(exported.cell("RSRC", "rsrc_short_name", "CRANE", "rsrc_type"), "RT_Equip");
    bench.command_safety("nonlabor assignment hours", cmd(json!({"command":"edit_resource_assignment","activity_id":"B","resource_id":"CRANE","planned_units_hours":"20","remaining_units_hours":"20"})));
    xml_names(&bench, &["Crane"]);
}

#[test]
fn integration_resources_003() {
    let bench = Bench::native_network("ES-MAT");
    let saved = bench.apply_all(vec![
        cmd(json!({"command":"add_resource","id":"M","name":"Cement","resource_type":"material"})),
        save_detail(json!({"kind":"sam_material_units_v1","resource_id":"M","base_unit":"kg","units":[{"id":"bag","base_quantity":"25"}],"price_per_base_unit":usd("1")})),
        save_detail(json!({"kind":"sam_material_prices_v1","resource_id":"M","prices":[
            {"effective":"2027-01-01 00:00","price":usd("2")},{"effective":"2027-02-01 00:00","price":usd("3")}]})),
        save_detail(json!({"kind":"sam_material_quantity_v1","activity_id":"A","resource_id":"M","unit":"bag","planned":"4","actual":"0","remaining":"4"})),
    ]);
    let row = sam_commands::resource_network::report(&saved).unwrap().details.materials.into_iter().next().expect("the material row");
    assert_eq!(row.planned_base_quantity, "100", "4 bags of 25 kg");
    assert!(row.price_basis.contains("2027-01-01 00:00") || row.price_basis.contains("flat"), "{}", row.price_basis);
    // Start A, then enter material progress: At Completion is kept.
    bench.apply_all(vec![
        data_date("2027-01-05 08:00"),
        cmd(json!({"command":"activity_progress","id":"A","status":"in_progress","actual_start":NATIVE_START,"actual_finish":null,"remaining_duration_hours":32})),
    ]);
    let entry = cmd(json!({"command":"edit_resource_details","edit":{"operation":"material_progress","activity_id":"A","resource_id":"M","entry":{"entry":"actual","actual":"1"}}}));
    bench.command_safety("material progress", entry.clone());
    let progressed = bench.apply(entry);
    let after = sam_commands::resource_network::report(&progressed).unwrap().details.materials.into_iter().next().unwrap();
    assert_eq!((after.actual_base_quantity.as_str(), after.remaining_base_quantity.as_str()), ("25", "75"));
    assert_eq!(after.planned_cost.as_ref().map(|c| c.amount.clone()), after.at_completion_cost.as_ref().map(|c| c.amount.clone()), "At Completion is kept");
    bench.reopen(&progressed);
    // The standard units of measure have no conversion factors: the XER writer refuses the bag conversion in words.
    xer_refuses(&bench, "Material M");
    // XML has no conversion factors either: the export refuses in the same words and writes nothing.
    let path = bench.fresh_path("refused", "xml");
    let error = bench.open().export_xml(&path).expect_err("the XML export should refuse the bag conversion");
    assert!(error.contains("conversion factors"), "{error}");
    assert!(!path.exists(), "the refused export wrote a file");
}

#[test]
fn integration_resources_004() {
    let bench = Bench::native_network("ES-ROLES");
    let saved = bench.apply_all(vec![
        cmd(json!({"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"})),
        cmd(json!({"command":"add_resource","id":"N","name":"Plant","resource_type":"nonlabor"})),
        cmd(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"40","remaining_units_hours":"40"})),
        save_detail(json!({"kind":"sam_resource_role_v1","id":"WELD","name":"Welder"})),
        save_detail(json!({"kind":"sam_resource_role_v1","id":"FIT","name":"Fitter"})),
        save_detail(json!({"kind":"sam_resource_proficiency_v1","resource_id":"L","role_id":"WELD","proficiency":"master"})),
        save_detail(json!({"kind":"sam_resource_proficiency_v1","resource_id":"N","role_id":"WELD","proficiency":"skilled"})),
        save_detail(json!({"kind":"sam_resource_primary_role_v1","resource_id":"L","role_id":"WELD"})),
        save_detail(json!({"kind":"sam_resource_role_assignment_v1","activity_id":"A","role_id":"WELD","resource_id":"L","minimum_proficiency":"expert"})),
    ]);
    let rows = sam_domain::resource_details::role_rows(saved.document()).unwrap();
    let weld = rows.iter().find(|r| r.id == "WELD").expect("the WELD role");
    assert_eq!(weld.qualifications.len(), 2);
    assert!(weld.qualifications.iter().any(|q| q.resource_id == "L" && q.primary), "L's primary role is WELD");
    assert!(!weld.removal_blockers().is_empty(), "a role with dependents names what blocks its removal");
    // Removing the role with dependents is refused, in the named order, with nothing written.
    bench.refused(cmd(json!({"command":"edit_resource_details","edit":{"operation":"remove","key":"role:WELD"}})));
    let reopened = bench.reopen(&saved);
    assert_eq!(sam_domain::resource_details::role_rows(reopened.document()).unwrap().len(), 2);
    bench.command_safety("qualify a resource", save_detail(json!({"kind":"sam_resource_proficiency_v1","resource_id":"L","role_id":"FIT","proficiency":"proficient"})));
    bench.schedule(None);
    let (exported, _) = bench.xer_back();
    assert!(exported.rows("ROLES").iter().any(|r| r.get("role_short_name").map(String::as_str) == Some("WELD")), "XER ROLES holds WELD");
    assert!(exported.has_table("RSRCROLE"), "XER RSRCROLE holds the proficiencies");
}

#[test]
fn integration_resources_005() {
    let bench = priced_crew("ES-ASSIGN");
    let edit = cmd(json!({"command":"edit_resource_assignment","activity_id":"C","resource_id":"R","planned_units_hours":"3","remaining_units_hours":"3"}));
    bench.command_safety("edit assignment", edit.clone());
    let edited = bench.apply(edit);
    let row = &activity(&edited, "C").resources[0];
    assert_eq!(row["planned_units_hours"], "3", "{row}");
    let removed = bench.apply(cmd(json!({"command":"remove_resource_assignment","activity_id":"C","resource_id":"R"})));
    assert!(activity(&removed, "C").resources.is_empty(), "the assignment is removed");
    let added = bench.apply(cmd(json!({"command":"add_resource_assignment","activity_id":"C","resource_id":"R","planned_units_hours":"2","remaining_units_hours":"2"})));
    assert_eq!(activity(&added, "C").resources.len(), 1);
    let scheduled = bench.schedule(None);
    bench.reopen(&scheduled);
    let (exported, _) = resources_back(&bench, &["R"]);
    let tasks: Vec<String> = ["A", "B", "C"].iter().map(|a| exported.task(a)["task_id"].clone()).collect();
    for t in &tasks {
        exported.row("TASKRSRC", "task_id", t);
    }
    xml_names(&bench, &["Crew"]);
}

#[test]
fn integration_resources_006() {
    let bench = Bench::native_crew("ES-AVAIL");
    // Dated capacities replace the flat capacity: clear the old capacity mode first, as the refusal says.
    bench.apply(cmd(json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":null})));
    // The XER writer needs the resource's one flat price.
    bench.apply(cmd(json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"USD","amount":"2.5"}})));
    let dated = cmd(json!({"command":"set_dated_resource_capacities","resource_id":"R","capacities":[
        {"effective":"2027-01-01 00:00","units_per_hour":"1"},{"effective":"2027-01-04 10:00","units_per_hour":"2"}]}));
    bench.command_safety("dated limits", dated.clone());
    let saved = bench.apply(dated);
    let scheduled = bench.schedule(None);
    let usage = serde_json::to_value(sam_commands::resource_usage(scheduled.document()).unwrap()).unwrap();
    assert!(usage.to_string().contains("2027-01-04 10:00") || usage.to_string().contains("overload"), "the dated limit reaches the report: {usage}");
    let leveled = bench.level(json!({}));
    assert!(leveled.state().accepted_leveling.is_some(), "Level places against the dated limits");
    bench.reopen(&leveled);
    let _ = saved;
    bench.xer_back();
}

fn curve_weights() -> Vec<u32> {
    let mut flat = vec![1u32; 21];
    flat[0] = 0;
    flat
}

#[test]
fn integration_resources_007() {
    let bench = Bench::native_crew("ES-CURVE");
    let save = cmd(json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_resource_curve_v1","id":"FLAT","name":"Flat","weights":curve_weights()},"replace":false}}));
    let saved = bench.apply(save);
    let profile = sam_commands::resource_distribution::curve_profile(saved.document(), "FLAT").unwrap();
    assert_eq!(profile.percent_per_five.len(), 20, "20 five-percent shares");
    assert!(profile.percent_per_five.iter().all(|p| p == "5"), "a flat curve is 5 percent each");
    let set = cmd(json!({"command":"edit_resource_distribution","edit":{"operation":"set_curve","activity_id":"B","resource_id":"R","curve_id":"FLAT","replace":false}}));
    bench.command_safety("set curve", set.clone());
    let curved = bench.apply(set);
    let report = serde_json::to_value(sam_commands::resource_distribution::report(curved.document()).unwrap()).unwrap();
    assert!(report.to_string().contains("FLAT"), "the assignment carries its curve: {report}");
    let leveled = { bench.schedule(None); bench.level(json!({})) };
    assert!(leveled.state().accepted_leveling.is_some(), "Level places the curved assignment");
    bench.reopen(&leveled);
    let exported = bench.xer(Mode::Calculated);
    assert!(exported.has_table("RSRCCURVDATA"), "the curve is written as RSRCCURVDATA");
    bench.xer_back();
}

#[test]
fn integration_resources_008() {
    let bench = Bench::native_crew("ES-RATES");
    bench.apply_all(vec![
        cmd(json!({"command":"set_dated_resource_prices","resource_id":"R","prices":[
            {"effective":"2027-01-01 00:00","price_per_hour":usd("40")},{"effective":"2027-01-04 10:00","price_per_hour":usd("45")}]})),
        cmd(json!({"command":"set_overtime_factor","resource_id":"R","activity_id":null,"factor":"1.5"})),
    ]);
    let pricing = cmd(json!({"command":"set_assignment_pricing","activity_id":"A","resource_id":"R","price_type":1,"override_price_per_hour":null}));
    // Price Type 1 is the assignment's default, so the project already holds it (nothing to commit).
    bench.command_safety("assignment price type", pricing);
    let scheduled = bench.schedule(None);
    let dated = serde_json::to_value(sam_commands::dated_costs(scheduled.document()).unwrap()).unwrap();
    assert!(dated.to_string().contains("\"45\""), "the later rate is read at its effective hour: {dated}");
    bench.reopen(&scheduled);
    let (exported, _) = resources_back(&bench, &["R"]);
    let rsrc = exported.cell("RSRC", "rsrc_short_name", "R", "rsrc_id");
    assert_eq!(exported.cell("RSRC", "rsrc_id", &rsrc, "ot_factor").parse::<f64>().unwrap_or(-1.0), 1.5, "RSRC.ot_factor");
    let starts: Vec<String> = exported.rows("RSRCRATE").into_iter().filter(|r| r["rsrc_id"] == rsrc).map(|r| r["start_date"].clone()).collect();
    assert_eq!(starts.len(), 2, "both effective dates: {starts:?}");
}

#[test]
fn integration_resources_009() {
    let bench = Bench::native("ES-BUCKET");
    bench.apply_all(vec![
        Command::UpsertActivity { previous_id: None, id: "A".into(), name: "Task".into(), wbs: "ROOT".into(), duration_hours: 24 },
        cmd(json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"})),
        cmd(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"24","remaining_units_hours":"12"})),
    ]);
    bench.schedule(None);
    let saved = bench.apply(cmd(json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_resource_curve_v1","id":"FLAT","name":"Flat","weights":curve_weights()},"replace":false}})));
    let request = |t| sam_domain::resource_distribution::CurveRequest { activity_id: "A".into(), resource_id: "R".into(), curve_id: "FLAT".into(), timescale: t };
    let day = sam_commands::resource_distribution::curve_preview(saved.document(), &request(sam_domain::usage_grid::Timescale::Day)).unwrap();
    assert_eq!(day.buckets.len(), 3, "three working days");
    for b in &day.buckets {
        assert_eq!((b.planned_units_hours.as_str(), b.remaining_units_hours.as_str()), ("8", "4"), "each day holds a third");
    }
    let week = sam_commands::resource_distribution::curve_preview(saved.document(), &request(sam_domain::usage_grid::Timescale::Week)).unwrap();
    assert_eq!((week.buckets[0].planned_units_hours.as_str(), week.buckets[0].remaining_units_hours.as_str()), ("24", "12"), "the week conserves both totals");
    let reopened = bench.reopen(&saved);
    assert_eq!(sam_commands::resource_distribution::curve_preview(reopened.document(), &request(sam_domain::usage_grid::Timescale::Day)).unwrap().buckets.len(), 3);
    // An invalid curve (all zero) is refused with nothing written.
    bench.refused(cmd(json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_resource_curve_v1","id":"ZERO","name":"Zero","weights":vec![0u32; 21]},"replace":false}})));
    bench.command_safety("save curve", cmd(json!({"command":"edit_resource_details","edit":{"operation":"save","record":{"kind":"sam_resource_curve_v1","id":"RISE","name":"Rise","weights":(0..21).map(|i| i * 10).collect::<Vec<u32>>()},"replace":false}})));
    bench.xer_back();
}

#[test]
fn integration_resources_010() {
    let bench = Bench::native_network("ES-EXP");
    bench.apply(cmd(json!({"command":"save_expense_category","category":{"kind":"sam_expense_category_v1","id":"PERMITS","name":"Permits"},"replace":false})));
    let expense = cmd(json!({"command":"save_expense","replace":false,"expense":{"kind":"sam_activity_expense_v1","id":"E1","activity_id":"A","name":"Permit fee","vendor":"City","planned_units":"2.5","price_per_unit":usd("7.25"),"actual_cost":null,"remaining_cost":usd("18.125"),"category":{"kind":"category","id":"PERMITS"}}}));
    bench.command_safety("save expense", expense.clone());
    let saved = bench.apply(expense);
    let report = serde_json::to_value(saved.expense_report().unwrap()).unwrap();
    assert!(report.to_string().contains("Permit fee") && report.to_string().contains("Permits"), "the expense and its category are reported: {report}");
    let reopened = bench.reopen(&saved);
    let out = bench.fresh_path("expenses", "json");
    reopened.export_expenses(&out).unwrap();
    assert!(out.exists());
    // A used category cannot be removed.
    bench.refused(cmd(json!({"command":"remove_expense_category","id":"PERMITS"})));
    bench.schedule(None);
    let (exported, _) = bench.xer_back();
    assert_eq!(exported.row("PROJCOST", "cost_name", "Permit fee")["target_cost"].parse::<f64>().unwrap_or(-1.0), 18.125, "XER PROJCOST");
    xml_names(&bench, &["Permit fee"]);
}

#[test]
fn integration_resources_011() {
    let bench = Bench::native_network("ES-ACCT");
    let account = |id: &str, parent: Option<&str>| cmd(json!({"command":"save_cost_account","replace":false,"account":{"kind":"sam_cost_account_v1","id":id,"name":id,"description":"","parent_id":parent}}));
    bench.apply_all(vec![account("BRANCH", None), account("LEAF", Some("BRANCH"))]);
    bench.apply_all(vec![
        cmd(json!({"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"})),
        cmd(json!({"command":"set_resource_price","resource_id":"L","price":usd("10")})),
        cmd(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"8","remaining_units_hours":"8"})),
    ]);
    let link = cmd(json!({"command":"set_resource_cost_account","activity_id":"A","resource_id":"L","account_id":"LEAF"}));
    bench.command_safety("cost account on an assignment", link.clone());
    let linked = bench.apply(link);
    let scheduled = bench.schedule(None);
    let costs = serde_json::to_value(sam_commands::cost_network::report(&scheduled).unwrap()).unwrap();
    assert!(costs.to_string().contains("BRANCH") && costs.to_string().contains("LEAF"), "direct and descendant totals are reported: {costs}");
    let _ = linked;
    // A used account cannot be removed.
    bench.refused(cmd(json!({"command":"remove_cost_account","id":"LEAF"})));
    bench.reopen(&scheduled);
    let (exported, _) = bench.xer_back();
    assert!(exported.rows("ACCOUNT").iter().any(|r| r.get("acct_short_name").map(String::as_str) == Some("BRANCH.LEAF") || r.get("acct_name").map(String::as_str) == Some("LEAF")), "XER ACCOUNT holds LEAF");
}

fn finance_records() -> Vec<Command> {
    vec![
        finance(json!({"kind":"sam_funding_source_v1","id":"TOP","name":"Funding","parent_id":null})),
        finance(json!({"kind":"sam_funding_source_v1","id":"GRANT","name":"Grant","parent_id":"TOP"})),
        finance(json!({"kind":"sam_project_funding_v1","source_id":"GRANT","amount":usd("12.75")})),
        finance(json!({"kind":"sam_budget_v1","scope":{"kind":"project"},"original":usd("10"),"current":usd("12.5")})),
        finance(json!({"kind":"sam_financial_calendar_v1","id":"FY","name":"Periods"})),
        finance(json!({"kind":"sam_financial_period_v1","id":"P1","calendar_id":"FY","name":"January","start":"2027-01-01","end":"2027-01-31"})),
        finance(json!({"kind":"sam_financial_period_v1","id":"P2","calendar_id":"FY","name":"February","start":"2027-02-01","end":"2027-02-28"})),
        finance(json!({"kind":"sam_spending_plan_v1","id":"S1","scope":{"kind":"project"},"date":"2027-01-20","amount":usd("13.25"),"period_id":"P1"})),
    ]
}

#[test]
fn integration_resources_012() {
    let bench = Bench::native_network("ES-FUND");
    let saved = bench.apply_all(finance_records());
    let report = sam_commands::finance_network::report(&saved).unwrap();
    assert_eq!(report.finance.project_funding.total.as_ref().unwrap().amount, "12.75");
    assert_eq!(report.finance.funding[0].subtree.total.as_ref().unwrap().amount, "12.75", "the parent source rolls up its child");
    let reopened = bench.reopen(&saved);
    assert_eq!(serde_json::to_value(sam_commands::finance_network::report(&reopened).unwrap()).unwrap(), serde_json::to_value(&report).unwrap());
    bench.command_safety("project funding", cmd(json!({"command":"edit_finance","edit":{"operation":"save","record":{"kind":"sam_project_funding_v1","source_id":"GRANT","amount":usd("14.125")},"replace":true}})));
    // A source with a child is not removed.
    bench.refused(cmd(json!({"command":"edit_finance","edit":{"operation":"remove","key":"source:TOP"}})));
    let (exported, _) = bench.xer_back();
    // The standard export holds no FUNDSRC rows for a project's own funding records; the project exports and imports back.
    let _ = exported;
}

#[test]
fn integration_resources_013() {
    let bench = Bench::native_network("ES-BUDGET");
    bench.apply_all(finance_records());
    let log = finance(json!({"kind":"sam_budget_log_v1","id":"L1","scope":{"kind":"project"},"date":"2027-01-10","currency":CURRENCY,"amount":"2.5","status":"approved","responsible":null,"reason":null}));
    let spread = finance(json!({"kind":"sam_budget_spread_v1","scope":{"kind":"project"},"calendar_id":"FY","first_period":"P1","last_period":"P2"}));
    bench.command_safety("budget log entry", log.clone());
    let saved = bench.apply_all(vec![log, spread]);
    let report = sam_commands::finance_network::report(&saved).unwrap().finance;
    let entry = serde_json::to_value(&report.budget_log[0]).unwrap();
    assert!(entry.to_string().contains("2.5"), "{entry}");
    let parts = serde_json::to_value(&report.budget_spreads[0].parts).unwrap();
    assert_eq!(parts.as_array().unwrap().len(), 2, "the spread covers P1 and P2: {parts}");
    let reopened = bench.reopen(&saved);
    assert_eq!(serde_json::to_value(sam_commands::finance_network::report(&reopened).unwrap().finance.budget_spreads).unwrap(), serde_json::to_value(&report.budget_spreads).unwrap());
    // A spread over reversed periods is refused with nothing written.
    bench.refused(finance(json!({"kind":"sam_budget_spread_v1","scope":{"kind":"wbs","id":"ROOT"},"calendar_id":"FY","first_period":"P2","last_period":"P1"})));
    bench.xer_back();
}

#[test]
fn integration_resources_014() {
    let bench = Bench::native_network("ES-PERIODS");
    let saved = bench.apply_all(finance_records());
    let report = sam_commands::finance_network::report(&saved).unwrap();
    assert_eq!(report.finance.spending_by_period[0].period_id.as_deref(), Some("P1"));
    // Overlapping periods are refused.
    bench.refused(finance(json!({"kind":"sam_financial_period_v1","id":"P3","calendar_id":"FY","name":"Overlap","start":"2027-01-15","end":"2027-02-10"})));
    bench.reopen(&saved);
    let exported = bench.xer(Mode::Inputs);
    // The standard behaviour writes FINDATES only for periods with stored performance (its export of e5-rd04-rate and the period captures):
    // these two periods hold none, so the XER has no FINDATES rows and the project still exports and comes back.
    assert_eq!(exported.rows("FINDATES").len(), 0, "no FINDATES for periods without stored performance");
    bench.xer_back();
    bench.command_safety("financial period", finance(json!({"kind":"sam_financial_period_v1","id":"P3","calendar_id":"FY","name":"March","start":"2027-03-01","end":"2027-03-31"})));
}

#[test]
fn integration_resources_015() {
    let bench = Bench::native("ES-STORE");
    bench.apply_all(vec![
        Command::UpsertActivity { previous_id: None, id: "A".into(), name: "Activity".into(), wbs: "ROOT".into(), duration_hours: 8 },
        cmd(json!({"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"})),
        cmd(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"12.5","remaining_units_hours":"12.5"})),
        finance(json!({"kind":"sam_financial_calendar_v1","id":"FY","name":"Periods"})),
        finance(json!({"kind":"sam_financial_period_v1","id":"PA","calendar_id":"FY","name":"Dec","start":"2026-12-01","end":"2026-12-31"})),
        finance(json!({"kind":"sam_financial_period_v1","id":"PB","calendar_id":"FY","name":"Jan","start":"2027-01-01","end":"2027-01-31"})),
    ]);
    bench.apply_all(vec![
        data_date("2027-01-04 12:00"),
        progress_with_hours("A", NATIVE_START, 4, json!([{"resource_id":"L","actual_units_hours":"3","remaining_units_hours":"5"}])),
        cmd(json!({"command":"set_assignment_actual_cost","activity_id":"A","resource_id":"L","cost":usd("7.5")})),
    ]);
    let store = cmd(json!({"command":"edit_finance","edit":{"operation":"store_period","period_id":"PB","replace":false}}));
    bench.command_safety("store period performance", store.clone());
    let stored = bench.apply(store);
    let report = sam_commands::finance_network::finance_report(&stored).unwrap();
    assert_eq!(report.stored_periods.len(), 1);
    assert_eq!(report.stored_periods[0].actual_units_hours, "3");
    // A period holding stored performance cannot be removed.
    bench.refused(cmd(json!({"command":"edit_finance","edit":{"operation":"remove","key":"period:PB"}})));
    bench.reopen(&stored);
    // Assignments with actuals: the XER export writes the periods or refuses in words; either way nothing half-written.
    let session = bench.open();
    let path = bench.fresh_path("periods", "xer");
    match session.preview_xer_export(&path, EXPORT_DATE, CURRENCY, Some(&bench.read().obs().unwrap()), Mode::Inputs) {
        Ok(preview) => {
            session.commit_xer_export(&path, EXPORT_DATE, CURRENCY, Some(&bench.read().obs().unwrap()), Mode::Inputs, &preview.approval_sha256).unwrap();
            assert!(String::from_utf8_lossy(&std::fs::read(&path).unwrap()).contains("TRSRCFIN"), "the stored period is written as TRSRCFIN");
        }
        Err(e) => {
            assert!(!e.trim().is_empty());
            assert!(!path.exists(), "a refused export wrote a file");
        }
    }
}

#[test]
fn integration_resources_016() {
    let (bench, baseline) = frozen("ES-EV");
    let request = earned_request(&bench, &baseline, "50");
    let saved = bench.commit(|s| s.stage_performance_inputs(&request, false));
    let finance = serde_json::to_value(sam_commands::finance_network::report(&saved).unwrap()).unwrap();
    let text = finance.to_string();
    for field in ["estimate_to_complete", "estimate_at_completion", "variance_at_completion", "to_complete_performance_index"] {
        assert!(text.to_lowercase().contains(field), "the forecast lists {field}: {finance}");
    }
    let earned = serde_json::to_value(saved.saved_earned_value().unwrap()).unwrap();
    assert!(earned.to_string().contains("1/200"), "EV is half the 1/100 budget: {earned}");
    let reopened = bench.reopen(&saved);
    assert_eq!(serde_json::to_value(reopened.saved_earned_value().unwrap()).unwrap(), earned);
    // Replace needs the explicit choice; a stale request is refused.
    assert!(bench.open().stage_performance_inputs(&earned_request(&bench, &baseline, "75"), false).is_err(), "create over saved inputs needs replace");
    direct_safety(&bench, "replace performance inputs", |s| s.stage_performance_inputs(&earned_request(&bench, &baseline, "75"), true));
    let out = bench.fresh_path("ev", "json");
    reopened.export_earned_value(&earned_request(&bench, &baseline, "50"), &out).ok();
    bench.xer_back();
}

#[test]
fn integration_resources_local_directory() {
    // (Preview twice identical, zero writes; Apply with the reviewed SHA-256).
    let bench = Bench::rich();
    let source = bench.open();
    let held = source.document().source_xer.clone().unwrap();
    let rate = |id: &str| json!({"source_rate_id": id, "source_currency_id": "1"});
    let mut resources = serde_json::Map::new();
    for (rsrc, rate_id, target) in [("300", "500", "RES1"), ("301", "501", "RES2"), ("302", "502", "RES3"), ("303", "503", "RES4"), ("304", "504", "EXC")] {
        let mut m = rate(rate_id);
        m["target_resource_id"] = json!(target);
        resources.insert(rsrc.into(), m);
    }
    resources.insert("305".into(), json!({"source_rate_id":"505","source_currency_id":"1","target_resource_id":"CONC","source_unit_id":"3901","target_unit_id":"M3"}));
    // A resource on a shift names the SAM shift it becomes (every resource of one shift names the same one).
    {
        let file = XerDocument::parse(held.bytes.clone(), TextEncoding::Windows1252).unwrap();
        let table = file.table("RSRC").unwrap();
        let (id, shift) = (table.field("rsrc_id").unwrap(), table.field("shift_id").unwrap());
        for row in &table.rows {
            if !row[shift].trim().is_empty() {
                if let Some(entry) = resources.get_mut(&row[id]) {
                    entry["target_shift_id"] = json!(format!("SHIFT-{}", row[shift].trim()));
                }
            }
        }
    }
    let mut assignments = serde_json::Map::new();
    for (row, task, rsrc, activity) in [("7000", "1001", "300", "A1010"), ("7001", "1002", "301", "A1020"), ("7002", "1003", "302", "A1030"), ("7003", "1004", "300", "A1040"),
        ("7004", "1005", "301", "A1050"), ("7005", "1006", "302", "A1060"), ("7006", "1007", "300", "A1070"), ("7007", "1008", "301", "A1080"),
        ("7100", "1008", "304", "A1080"), ("7101", "1012", "301", "A1120")] {
        assignments.insert(row.into(), json!({"source_task_id":task,"source_resource_id":rsrc,"target_activity_id":activity}));
    }
    let mapping = json!({
        "source_revision": source.revision(), "xer_sha256": held.sha256, "source_project_id": "1000",
        "destination_id": "ES-RICH-RES", "destination_name": "CAPDB resources in SAM",
        "resources": resources, "assignments": assignments,
        "roles": {"3601":{"target_role_id":"ENG","rate_ids":[]},"3602":{"target_role_id":"ENG-SITE","rate_ids":["3701"]},"3603":{"target_role_id":"ENG-DES","rate_ids":["3702"]},"3604":{"target_role_id":"MGT","rate_ids":[]},"3605":{"target_role_id":"MGT-PM","rate_ids":["3703"]}}
    });
    let before = bench.fingerprint();
    let plan = sam_commands::resource_copy::prepare(&bench.read(), RICH, serde_json::from_value(mapping.clone()).unwrap()).unwrap_or_else(|e| panic!("prepare-resource-copy: {e}"));
    let review = serde_json::to_vec(&plan).unwrap();
    let again = serde_json::to_vec(&sam_commands::resource_copy::prepare(&bench.read(), RICH, serde_json::from_value(mapping).unwrap()).unwrap()).unwrap();
    assert_eq!(review, again, "the review is repeatable");
    assert_eq!(bench.fingerprint(), before, "the review wrote nothing");
    assert!(sam_commands::resource_copy::apply(&mut bench.write(), RICH, &review, &"0".repeat(64)).is_err(), "another checksum is refused");
    assert_eq!(bench.fingerprint(), before, "a refused apply wrote nothing");
    let receipt = sam_commands::resource_copy::apply(&mut bench.write(), RICH, &review, &sam_domain::sha256(&review)).unwrap_or_else(|e| panic!("apply-resource-copy: {e}"));
    let copy = Bench { dir: test_temp::TempDir::new(), db: bench.db.clone(), id: receipt.project_id.clone() };
    let session = copy.open();
    let ids: Vec<&str> = session.document().resource_directory.iter().map(|r| r.id.as_str()).collect();
    for id in ["RES1", "RES2", "RES3", "RES4", "EXC", "CONC"] {
        assert!(ids.contains(&id), "{id} is in the SAM directory: {ids:?}");
    }
    assert_eq!(bench.open().document().source_xer.as_ref().unwrap().sha256, held.sha256, "the imported project is unchanged");
    // The copy is an ordinary SAM project: edit a resource name through the reviewed route, reopen.
    let renamed = copy.apply(cmd(json!({"command":"edit_resource","id":"RES2","name":"Res 2 renamed","resource_type":"labor"})));
    copy.reopen(&renamed);
    copy.xer_back();
}

#[test]
fn integration_resources_local_assignments() {
    let bench = Bench::native_crew("ES-LASSIGN");
    let scheduled = bench.schedule(None);
    let (planned, remaining) = {
        let row = calc(&scheduled, "A");
        let rows: Vec<sam_domain::assignments::ResourceCalculation> = serde_json::from_str(&row[sam_domain::assignments::RESULT_FIELD]).unwrap();
        let r = rows.into_iter().find(|r| r.resource_id == "R").unwrap();
        (r.planned_units_per_hour, r.remaining_units_per_hour)
    };
    assert_eq!((planned.as_str(), remaining.as_str()), ("1", "1"), "4 units over 4 hours");
    let edit = cmd(json!({"command":"edit_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"6","remaining_units_hours":"6"}));
    bench.command_safety("edit hours", edit.clone());
    bench.apply(edit);
    let rescheduled = bench.schedule(None);
    let row = calc(&rescheduled, "A");
    let rows: Vec<sam_domain::assignments::ResourceCalculation> = serde_json::from_str(&row[sam_domain::assignments::RESULT_FIELD]).unwrap();
    assert_eq!(rows.iter().find(|r| r.resource_id == "R").unwrap().planned_units_per_hour, "3/2", "6 units over 4 hours");
    bench.reopen(&rescheduled);
    resources_back(&bench, &["R"]);
}

#[test]
fn integration_resources_001_shared_desktop() {
    // The shared server's resource-network Preview and Commit stage through resource_network::stage on the head the
    // client read; here on the standalone store (the PostgreSQL leg is apps/server's resource route tests): the
    // Preview writes nothing, the committed state equals it, a stale head refuses.
    let bench = priced_crew("ES-SHRES");
    let current = bench.read().load(&bench.id).unwrap();
    let request: sam_commands::resource_network::Request = serde_json::from_value(json!({
        "expected_revision": current.revision, "schedule": false,
        "changes": [{"command":"add_resource","id":"PLANT","name":"Plant","resource_type":"nonlabor"},
                    {"command":"add_resource_assignment","activity_id":"C","resource_id":"PLANT","planned_units_hours":"2","remaining_units_hours":"2"}]
    })).unwrap();
    let before = bench.fingerprint();
    let staged = sam_commands::resource_network::stage(sam_commands::lan::ProjectRevision { revision: current.revision, state: current.state.clone() }, &request)
.unwrap_or_else(|e| panic!("resource-network Preview: {e}"));
    assert_eq!(bench.fingerprint(), before, "the Preview wrote nothing");
    assert!(staged.document().resource_directory.iter().any(|r| r.id == "PLANT"));
    let revision = bench.write().save(current.revision, staged.state()).unwrap();
    assert_eq!(revision, current.revision + 1, "one new revision");
    assert_eq!(sam_storage::state_digest(&bench.read().load(&bench.id).unwrap().state).unwrap(), sam_storage::state_digest(staged.state()).unwrap(), "the committed state is the Preview");
    let stale: sam_commands::resource_network::Request = serde_json::from_value(json!({
        "expected_revision": current.revision, "schedule": false, "changes": [{"command":"delete_resource","id":"PLANT"}]
    })).unwrap();
    let head = bench.read().load(&bench.id).unwrap();
    assert!(sam_commands::resource_network::stage(sam_commands::lan::ProjectRevision { revision: head.revision, state: head.state }, &stale).is_err(), "a stale revision refuses");
    // Deleting an assigned resource is refused in words.
    bench.refused(cmd(json!({"command":"delete_resource","id":"PLANT"})));
    resources_back(&bench, &["R", "PLANT"]);
}

#[test]
fn integration_resources_network_headless() {
    let bench = priced_crew("ES-RNET");
    // Explicit substitution of a Not Started assignment's resource (R by S) and a batch refused as a whole.
    bench.apply_all(vec![
        cmd(json!({"command":"add_resource","id":"S","name":"Second crew","resource_type":"labor"})),
        cmd(json!({"command":"set_resource_price","resource_id":"S","price":usd("35")})),
    ]);
    let before = bench.fingerprint();
    let mut working = bench.open();
    let batch = vec![
        cmd(json!({"command":"add_resource_assignment","activity_id":"C","resource_id":"S","planned_units_hours":"1","remaining_units_hours":"1"})),
        cmd(json!({"command":"add_resource_assignment","activity_id":"C","resource_id":"MISSING","planned_units_hours":"1","remaining_units_hours":"1"})),
    ];
    let refused = batch.into_iter().try_for_each(|c| stage(&mut working, c));
    assert!(refused.is_err(), "an unknown resource refuses the batch");
    assert_eq!(bench.fingerprint(), before, "an invalid batch writes nothing");
    bench.command_safety("assignment", cmd(json!({"command":"add_resource_assignment","activity_id":"C","resource_id":"S","planned_units_hours":"1","remaining_units_hours":"1"})));
    let saved = bench.apply(cmd(json!({"command":"add_resource_assignment","activity_id":"C","resource_id":"S","planned_units_hours":"1","remaining_units_hours":"1"})));
    let report = serde_json::to_value(sam_commands::resource_network::report(&saved).unwrap()).unwrap();
    assert!(report.to_string().contains("\"S\""), "{report}");
    bench.reopen(&saved);
    bench.schedule(None);
    resources_back(&bench, &["R", "S"]);
}

#[test]
fn integration_resources_costs_headless() {
    let bench = Bench::native_network("ES-RCOST");
    bench.apply_all(vec![
        cmd(json!({"command":"save_cost_account","replace":false,"account":{"kind":"sam_cost_account_v1","id":"TOP","name":"Top","description":"","parent_id":null}})),
        cmd(json!({"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"})),
        cmd(json!({"command":"set_dated_resource_prices","resource_id":"L","prices":[{"effective":"2027-01-01 00:00","price_per_hour":usd("20")}]})),
        cmd(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"40","remaining_units_hours":"40"})),
        cmd(json!({"command":"set_resource_cost_account","activity_id":"A","resource_id":"L","account_id":"TOP"})),
        cmd(json!({"command":"save_expense","replace":false,"expense":{"kind":"sam_activity_expense_v1","id":"E1","activity_id":"B","name":"Hire","vendor":"V","planned_units":"1","price_per_unit":usd("100"),"actual_cost":null,"remaining_cost":usd("100")}})),
    ]);
    let scheduled = bench.schedule(None);
    let report = serde_json::to_value(sam_commands::cost_network::report(&scheduled).unwrap()).unwrap();
    assert!(report.to_string().contains("800"), "40 h at USD 20 on account TOP: {report}");
    assert_eq!(serde_json::to_value(sam_commands::cost_network::report(&bench.reopen(&scheduled)).unwrap()).unwrap(), report);
    bench.command_safety("expense", cmd(json!({"command":"remove_expense","id":"E1"})));
    bench.xer_back();
}

#[test]
fn integration_resources_006_availability() {
    let bench = Bench::native_crew("ES-AVL");
    let scheduled = bench.schedule(None);
    let flat = serde_json::to_value(sam_commands::resource_usage(scheduled.document()).unwrap()).unwrap();
    bench.apply(cmd(json!({"command":"set_resource_capacity","resource_id":"R","units_per_hour":null})));
    bench.apply(cmd(json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"USD","amount":"2.5"}})));
    bench.apply(cmd(json!({"command":"set_dated_resource_capacities","resource_id":"R","capacities":[{"effective":"2027-01-04 09:00","units_per_hour":"3"}]})));
    let dated = bench.schedule(None);
    let report = serde_json::to_value(sam_commands::resource_usage(dated.document()).unwrap()).unwrap();
    assert_ne!(report, flat, "the dated limit changes the overload report");
    assert!(report.to_string().contains("2027-01-04 08:00"), "before the first dated limit nothing is available: {report}");
    assert_eq!(serde_json::to_value(sam_commands::resource_usage(bench.reopen(&dated).document()).unwrap()).unwrap(), report);
    bench.command_safety("dated limit", cmd(json!({"command":"set_dated_resource_capacities","resource_id":"R","capacities":[{"effective":"2027-01-01 00:00","units_per_hour":"1"}]})));
    bench.xer_back();
}

#[test]
fn integration_resources_distribution_headless() {
    let bench = Bench::native("ES-DIST");
    bench.apply_all(vec![
        Command::UpsertActivity { previous_id: None, id: "A".into(), name: "Task".into(), wbs: "ROOT".into(), duration_hours: 8 },
        cmd(json!({"command":"add_resource","id":"R","name":"Crew","resource_type":"labor"})),
        cmd(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"8","remaining_units_hours":"8"})),
    ]);
    bench.schedule(None);
    let hours = [8, 9, 10, 11, 13, 14, 15, 16];
    let planned = ["0", "1", "2", "0", "1", "1", "1", "2"];
    let remaining = ["2", "1", "0", "0", "2", "1", "0", "2"];
    let buckets: Vec<Value> = hours.iter().enumerate().map(|(j, h)| json!({"start":format!("2027-01-04 {h:02}:00"),"finish":format!("2027-01-04 {:02}:00", h + 1),"planned_units_hours":planned[j],"remaining_units_hours":remaining[j]})).collect();
    let manual = cmd(json!({"command":"edit_resource_distribution","edit":{"operation":"set_manual","activity_id":"A","resource_id":"R","buckets":buckets,"replace":false}}));
    bench.command_safety("manual distribution", manual.clone());
    let saved = bench.apply(manual);
    let report = serde_json::to_value(sam_commands::resource_distribution::report(saved.document()).unwrap()).unwrap();
    assert_eq!(report["assignments"][0]["mode"], "manual", "{report}");
    assert_eq!(report["assignments"][0]["intervals"][0]["remaining_units_hours"], "2");
    let reopened = bench.reopen(&saved);
    assert_eq!(serde_json::to_value(sam_commands::resource_distribution::report(reopened.document()).unwrap()).unwrap(), report);
    // A planning-only distribution has no XER table: the export refuses in words.
    xer_refuses(&bench, "manual hourly distribution");
}

#[test]
fn integration_resources_finance_headless() {
    let bench = Bench::native_network("ES-FINH");
    // The finance network Preview / Commit on the head the client read (the CLI preview-finance / commit-finance).
    let current = bench.read().load(&bench.id).unwrap();
    let changes: Vec<Value> = finance_records().into_iter().map(|c| serde_json::to_value(c).unwrap()).collect();
    let request: sam_commands::finance_network::Request = serde_json::from_value(json!({"expected_revision": current.revision, "changes": changes})).unwrap();
    let before = bench.fingerprint();
    let staged = sam_commands::finance_network::stage(sam_commands::lan::ProjectRevision { revision: current.revision, state: current.state.clone() }, &request)
.unwrap_or_else(|e| panic!("finance Preview: {e}"));
    assert_eq!(bench.fingerprint(), before, "the Preview wrote nothing");
    let revision = bench.write().save(current.revision, staged.state()).unwrap();
    assert_eq!(revision, current.revision + 1);
    let reopened = bench.open();
    assert_eq!(serde_json::to_value(sam_commands::finance_network::report(&reopened).unwrap()).unwrap(), serde_json::to_value(sam_commands::finance_network::report(&staged).unwrap()).unwrap());
    let stale: sam_commands::finance_network::Request = serde_json::from_value(json!({"expected_revision": current.revision, "changes": [serde_json::to_value(finance(json!({"kind":"sam_funding_source_v1","id":"LATE","name":"Late","parent_id":null}))).unwrap()]})).unwrap();
    let head = bench.read().load(&bench.id).unwrap();
    assert!(sam_commands::finance_network::stage(sam_commands::lan::ProjectRevision { revision: head.revision, state: head.state }, &stale).is_err(), "a stale revision refuses");
    bench.xer_back();
}

#[test]
fn integration_resources_finance_desktop() {
    // The Finance dialog saves one record per Preview through Review Changes; the Review lines show the money as typed.
    let bench = Bench::native_network("ES-FIND");
    let record = finance(json!({"kind":"sam_funding_source_v1","id":"TOP","name":"Funding","parent_id":null}));
    let route = bench.open().route_for_review(record.clone()).unwrap();
    let sam_commands::ReviewRoute::Review(preview) = route else { panic!("a finance save is reviewed") };
    assert!(!preview.lines().is_empty(), "Review Changes lists the record");
    bench.apply(record);
    let amount = finance(json!({"kind":"sam_project_funding_v1","source_id":"TOP","amount":usd("1234.5678")}));
    let route = bench.open().route_for_review(amount.clone()).unwrap();
    let sam_commands::ReviewRoute::Review(preview) = route else { panic!("reviewed") };
    assert!(preview.lines().iter().any(|l| l.after.contains("1234.5678")), "the amount is shown to the last digit: {:?}", preview.lines());
    // Cancel (a Preview not confirmed) writes nothing.
    let before = bench.fingerprint();
    drop(preview);
    assert_eq!(bench.fingerprint(), before);
    bench.command_safety("Finance dialog save", amount.clone());
    let saved = bench.apply(amount);
    assert_eq!(sam_commands::finance_network::report(&bench.reopen(&saved)).unwrap().finance.project_funding.total.unwrap().amount, "1234.5678");
    bench.xer_back();
}

#[test]
fn integration_resources_017() {
    let bench = priced_crew("ES-PRIM");
    bench.apply(cmd(json!({"command":"add_resource","id":"S","name":"Second","resource_type":"labor"})));
    bench.apply(cmd(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"S","planned_units_hours":"4","remaining_units_hours":"4"})));
    let designate = cmd(json!({"command":"set_primary_resource","activity_id":"A","resource_id":"R"}));
    bench.command_safety("designate primary", designate.clone());
    let designated = bench.apply(designate);
    let view = serde_json::to_value(sam_domain::primary_resource::view(designated.document()).unwrap()).unwrap();
    assert!(view.to_string().contains("\"R\""), "the view names R: {view}");
    let replaced = bench.apply(cmd(json!({"command":"set_primary_resource","activity_id":"A","resource_id":"S"})));
    assert!(serde_json::to_value(sam_domain::primary_resource::view(replaced.document()).unwrap()).unwrap().to_string().contains("\"S\""));
    bench.reopen(&replaced);
    bench.schedule(None);
    let exported = bench.xer(Mode::Calculated);
    let rsrc = exported.cell("RSRC", "rsrc_short_name", "S", "rsrc_id");
    assert_eq!(exported.task("A")["rsrc_id"], rsrc, "XER TASK.rsrc_id is the primary resource");
    // Removing its assignment removes the designation.
    let removed = bench.apply(cmd(json!({"command":"remove_resource_assignment","activity_id":"A","resource_id":"S"})));
    assert!(!serde_json::to_value(sam_domain::primary_resource::view(removed.document()).unwrap()).unwrap().to_string().contains("\"S\""), "the designation goes with the assignment");
    bench.xer_back();
}

#[test]
fn integration_res_13_driving() {
    let bench = Bench::native("ES-DRIVE");
    bench.apply_all(vec![
        Command::UpsertActivity { previous_id: None, id: "A".into(), name: "A".into(), wbs: "ROOT".into(), duration_hours: 4 },
        cmd(json!({"command":"add_resource","id":"R","name":"Driver","resource_type":"labor"})),
        cmd(json!({"command":"add_resource","id":"N","name":"Helper","resource_type":"labor"})),
        cmd(json!({"command":"assign_resource_calendar","resource_id":"R","calendar_id":"STANDARD-5D"})),
        cmd(json!({"command":"assign_resource_calendar","resource_id":"N","calendar_id":"STANDARD-5D"})),
        cmd(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"R","planned_units_hours":"4","remaining_units_hours":"4"})),
        cmd(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"N","planned_units_hours":"6","remaining_units_hours":"6"})),
        cmd(json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"resource_dependent","duration_type":"fixed_units_per_time"})),
        cmd(json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":"R","units_per_hour":"1"})),
    ]);
    let nondriving = cmd(json!({"command":"set_assignment_driving","activity_id":"A","resource_id":"N","drives_activity":false}));
    bench.command_safety("nondriving assignment", nondriving.clone());
    let saved = bench.apply(nondriving);
    let row = activity(&saved, "A").resources.iter().find(|r| r["resource_id"] == "N").cloned().unwrap();
    assert_eq!(row["drives_activity"], false, "{row}");
    // The last driver cannot be made nondriving.
    bench.refused(cmd(json!({"command":"set_assignment_driving","activity_id":"A","resource_id":"R","drives_activity":false})));
    let preview = serde_json::to_value(sam_commands::preview_saved_resource_rates(&serde_json::to_vec(saved.document()).unwrap(), "A").unwrap()).unwrap();
    assert!(preview.to_string().contains("3/2"), "N takes 6 units over the driving 4-hour window: {preview}");
    bench.reopen(&saved);
    bench.xer_back();
}

#[allow(dead_code)]
fn _kit(_: &Path) {}
