//! the export it is compared against, and the leveling request built from the case's own Level settings;
//! values the standard behaviour writes that SAM still differs on are listed under excluded_still_different, not asserted).
//! - Order: Activity Leveling Priority, then Activity ID; an empty priority list levels in Activity ID order.
//! - A dated Max Units/Time (RSRCRATE) limits each interval, and a blank first rate date is effective from the start.
//! - A Resource Dependent activity starts where its activity and resource calendars both work.
//! - Within float, an activity that would pass its late start stays at its release.
//! - Preserve scheduled dates off: late dates from a backward leveling pass, floats from them.
//! - Selected resources limit Level; RSRC.level_flag N does not.
//! - An assignment above every limit stays where it is.
//! The retained-source contract: preview and accept never change the imported document or its retained file, and
//! an accepted scenario's calculated XER export holds the leveled dates.
use sam_exchange::{TextEncoding, XerDocument, project_import};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn dir() -> String {
    format!("{}/tests/fixtures/level-compat", env!("CARGO_MANIFEST_DIR"))
}

fn expected() -> Value {
    serde_json::from_slice(&std::fs::read(format!("{}/expected.json", dir())).unwrap()).unwrap()
}

fn context(e: &Value) -> project_import::ImportContext {
    serde_json::from_value(e["import_context"].clone()).unwrap_or(project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    })
}

/// The imported, scheduled project and its leveling report for fixture `name`.
fn level(name: &str, e: &Value) -> (sam_commands::Session, sam_domain::leveling::LevelingReport, Vec<u8>) {
    let bytes = std::fs::read(format!("{}/{name}.xer", dir())).unwrap();
    assert_eq!(sam_domain::sha256(&bytes).to_uppercase(), e["input_sha256"].as_str().unwrap(), "{name} input pin");
    let preview = project_import::preview_source(bytes.clone(), TextEncoding::Windows1252, context(e)).unwrap();
    let mut session = sam_commands::Session::new(preview.document).unwrap();
    session.schedule().unwrap();
    let document = serde_json::to_vec(session.document()).unwrap();
    let mut request = e["request"].clone();
    request["document_sha256"] = json!(sam_domain::sha256(&document));
    let report = sam_commands::preview_leveling(&document, &serde_json::to_vec(&request).unwrap()).unwrap();
    (session, report, bytes)
}

fn rows_of(xer: &XerDocument, table: &str) -> Vec<BTreeMap<String, String>> {
    xer.table(table).map(|t| t.rows.iter().map(|r| t.fields.iter().cloned().zip(r.iter().cloned()).collect()).collect()).unwrap_or_default()
}

/// Every value of `xer` keyed as the fixture keys them: TASK by Activity ID, TASKRSRC by "activity|resource",
/// PROJECT by "$project".
fn keyed(xer: &XerDocument) -> BTreeMap<(String, String), BTreeMap<String, String>> {
    let tasks = rows_of(xer, "TASK");
    let codes: BTreeMap<String, String> = tasks.iter().map(|r| (r["task_id"].clone(), r["task_code"].clone())).collect();
    let resources: BTreeMap<String, String> = rows_of(xer, "RSRC").iter().map(|r| (r["rsrc_id"].clone(), r["rsrc_short_name"].clone())).collect();
    let mut out = BTreeMap::new();
    for r in tasks {
        out.insert(("TASK".to_owned(), r["task_code"].clone()), r);
    }
    for r in rows_of(xer, "TASKRSRC") {
        let key = format!("{}|{}", codes.get(&r["task_id"]).cloned().unwrap_or_default(), resources.get(&r["rsrc_id"]).cloned().unwrap_or_default());
        out.insert(("TASKRSRC".to_owned(), key), r);
    }
    for r in rows_of(xer, "PROJECT") {
        out.insert(("PROJECT".to_owned(), "$project".to_owned()), r);
    }
    out
}

/// The XER SAM writes for the leveled project: its calculation with the leveling scenario's results.
fn leveled_export(session: &sam_commands::Session, report: &sam_domain::leveling::LevelingReport) -> XerDocument {
    let schedule = report.compat_schedule.as_ref().expect("an imported project levels on the standard rules");
    let mut calc = session.state().calculation.clone().unwrap();
    calc.activities.clone_from(&schedule.activities);
    calc.project_finish_v1.clone_from(&schedule.scheduled_finish);
    let export = sam_exchange::source_schedule::export(session.document(), Some(&calc)).unwrap();
    XerDocument::parse_as_compat_loads(export.bytes, TextEncoding::Windows1252).unwrap().0
}

fn check(only: &[&str]) {
    let expected = expected();
    let mut seen = 0;
    for (name, e) in expected.as_object().unwrap() {
        if !only.contains(&name.as_str()) {
            continue;
        }
        seen += 1;
        let (session, report, _) = level(name, e);
        let values = keyed(&leveled_export(&session, &report));
        let mut compared = 0;
        for (table, table_rows) in e["tables"].as_object().unwrap() {
            for (key, fields) in table_rows.as_object().unwrap() {
                let row = values.get(&(table.clone(), key.clone())).unwrap_or_else(|| panic!("{name} {table} {key}"));
                for (field, value) in fields.as_object().unwrap() {
                    let (sam, compat) = (row.get(field).map(String::as_str).unwrap_or(""), value.as_str().unwrap());
                    let numeric = ["_cost", "_qty", "_hr_cnt", "_per_hr"].iter().any(|s| field.ends_with(s));
                    match (numeric, sam.parse::<f64>(), compat.parse::<f64>()) {
                        (true, Ok(a), Ok(b)) => assert!((a - b).abs() < 1e-9, "{name} {table} {key} {field}: SAM {sam}, the standard behaviour {compat}"),
                        _ => assert_eq!(sam, compat, "{name} {table} {key} {field}"),
                    }
                    compared += 1;
                }
            }
        }
        assert!(compared > 0, "{name}");
        // The standard Level log names the activities it could not level; SAM's report names the same.
        if let Some(unable) = e.get("unable_to_level").filter(|v| !v.is_null()) {
            let unable: Vec<String> = serde_json::from_value(unable.clone()).unwrap();
            assert_eq!(report.unable_to_level, unable, "{name} unable to level");
        }
    }
    assert_eq!(seen, only.len(), "fixtures named in the test are in expected.json");
}

#[test]
fn activities_level_in_activity_id_order_without_priorities() {
    check(&["default", "rd_default"]);
}

#[test]
fn activity_leveling_priority_orders_before_activity_id() {
    check(&["activity_priority"]);
}

#[test]
fn preserve_off_levels_late_dates_backward_and_floats_follow() {
    check(&["keep_dates_no", "rd_keep_dates_no"]);
}

#[test]
fn within_float_leaves_an_activity_that_cannot_fit_at_its_release() {
    check(&["within_float", "rd_within_float"]);
}

#[test]
fn dated_max_units_and_a_blank_first_rate_date() {
    check(&["max_units_dated", "rd_max_units_dated"]);
}

#[test]
fn resource_dependent_starts_where_both_calendars_work() {
    check(&["rd_rcal"]);
}

/// levrd: a not-started Resource Dependent activity's Remaining Duration after Level is its activity calendar's time
/// across its leveled remaining dates (a reference case: 24 h before Level, 32 h after as expected;
/// every fixture now asserts remain_drtn_hr_cnt and target_drtn_hr_cnt).
#[test]
fn a_leveled_resource_dependent_activity_takes_its_leveled_remaining_duration() {
    check(&["rd_rcal_01"]);
}

#[test]
fn selected_resources_limit_level_and_level_flag_does_not() {
    check(&["rd_selected", "resource_excluded"]);
}

#[test]
fn an_assignment_above_every_limit_stays_where_it_is() {
    check(&["above_limit"]);
}

/// The retained-source contract: Level of an imported project reads it and writes nothing to it. Preview leaves the
/// session and the retained file as they were; Accept saves the scenario in the project's revision; the original
/// file exports byte for byte; the calculated XER export holds the leveled dates (the standard after Level).
#[test]
fn level_keeps_the_retained_compat_file_and_exports_the_accepted_leveled_dates() {
    use sam_storage::Workspace;
    let expected = expected();
    let e = &expected["default"];
    let (mut session, report, input) = level("default", e);
    let held = session.document().source_xer.clone().unwrap();
    assert_eq!(held.sha256, sam_domain::sha256(&held.bytes));
    let tmp = std::env::temp_dir().join(format!("sam-level-compat-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let mut store = Workspace::create(&tmp.join("work.db")).unwrap();
    session.save(&mut store).unwrap();
    let mut session = sam_commands::Session::open(&store, &session.document().input.project.id).unwrap();
    let mut request = e["request"].clone();
    request["document_sha256"] = json!(sam_domain::sha256(&serde_json::to_vec(session.document()).unwrap()));
    let before = serde_json::to_vec(session.state()).unwrap();
    let proposal = session.prepare_leveling(&serde_json::to_vec(&request).unwrap()).unwrap();
    assert_eq!(serde_json::to_vec(session.state()).unwrap(), before, "a proposal changes nothing");
    assert_eq!(proposal.report, report, "the workspace proposal is the pure preview");
    session.accept_leveling(&mut store, &serde_json::to_vec(&proposal).unwrap(), &tmp.join("backup.db")).unwrap();
    let reopened = sam_commands::Session::open(&store, &session.document().input.project.id).unwrap();
    let source = reopened.document().source_xer.as_ref().unwrap();
    assert_eq!((&source.sha256, &source.bytes), (&held.sha256, &held.bytes), "the retained source file is unchanged");
    assert!(reopened.state().accepted_leveling.is_some(), "the scenario is in the saved revision");
    reopened.export_original_xer(&tmp.join("original.xer")).unwrap();
    assert_eq!(std::fs::read(tmp.join("original.xer")).unwrap(), input, "the original file exports byte for byte");
    reopened.export_xer(&tmp.join("leveled.xer"), "2027-03-15", "USD").unwrap();
    let (xer, _) = XerDocument::parse_as_compat_loads(std::fs::read(tmp.join("leveled.xer")).unwrap(), TextEncoding::Windows1252).unwrap();
    let values = keyed(&xer);
    // a reference case: levels it to 7 Apr to 13 Apr 2027 and keeps its early dates.
    let a1090 = &values[&("TASK".to_owned(), "A1090".to_owned())];
    assert_eq!((a1090["restart_date"].as_str(), a1090["reend_date"].as_str()), ("2027-04-07 08:00", "2027-04-13 17:00"));
    assert_eq!(a1090["early_start_date"], "2027-03-16 08:00");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Level resources during scheduling on an imported project levels on the standard Level settings instead of refusing.
#[test]
fn level_during_scheduling_levels_an_imported_project() {
    let expected = expected();
    let e = &expected["during_scheduling"];
    let bytes = std::fs::read(format!("{}/during_scheduling.xer", dir())).unwrap();
    let preview = project_import::preview_source(bytes, TextEncoding::Windows1252, context(e)).unwrap();
    let mut session = sam_commands::Session::new(preview.document).unwrap();
    session.schedule().unwrap();
    let scenario = session.state().accepted_leveling.as_ref().expect("Schedule saved a leveling scenario");
    let schedule = scenario.proposal.report.compat_schedule.as_ref().expect("on the standard rules");
    let by_id: BTreeMap<&str, &sam_domain::ActivityResult> = schedule.activities.iter().map(|r| (r.key.activity.as_str(), r)).collect();
    for (key, fields) in e["tables"]["TASK"].as_object().unwrap() {
        for field in ["restart_date", "reend_date"] {
            if let Some(compat) = fields.get(field) {
                assert_eq!(by_id[key.as_str()].values.get(field).map(String::as_str).unwrap_or(""), compat.as_str().unwrap(), "{key} {field}");
            }
        }
    }
}

/// A course file (24 Dec 2026) gave its crew a calendar the project owns. Such a file schedules; Level Resources must see its crews too.
#[test]
fn a_crew_on_a_calendar_of_the_project_is_leveled_like_one_on_a_shared_calendar() {
    let all = expected();
    // Task Dependent, Resource Dependent, and a crew on a calendar of its own.
    for name in ["default", "rd_default", "rd_rcal"] {
        let e = &all[name];
        let (_, shared, bytes) = level(name, e);
        let (mut table, mut fields, mut out) = (String::new(), Vec::new(), Vec::new());
        let project = rows_of(&XerDocument::parse(bytes.clone(), TextEncoding::Windows1252).unwrap(), "PROJECT")[0]["proj_id"].clone();
        for line in String::from_utf8(bytes).unwrap().split("\r\n") {
            let mut cells: Vec<String> = line.split('\t').map(str::to_owned).collect();
            match cells[0].as_str() {
                "%T" => table = cells[1].clone(),
                "%F" => fields = cells.clone(),
                "%R" if table == "CALENDAR" => {
                    for (field, value) in [("clndr_type", "CA_Project"), ("proj_id", project.as_str())] {
                        let at = fields.iter().position(|f| f == field).unwrap();
                        cells[at] = value.into();
                    }
                }
                _ => {}
            }
            out.push(cells.join("\t"));
        }
        let preview = project_import::preview_source(out.join("\r\n").into_bytes(), TextEncoding::Windows1252, context(e)).unwrap();
        let mut session = sam_commands::Session::new(preview.document).unwrap();
        session.schedule().unwrap();
        let document = serde_json::to_vec(session.document()).unwrap();
        let mut request = e["request"].clone();
        request["document_sha256"] = json!(sam_domain::sha256(&document));
        let own = sam_commands::preview_leveling(&document, &serde_json::to_vec(&request).unwrap()).unwrap();
        assert_eq!(json!(own.activities), json!(shared.activities), "{name}");
        assert!(shared.activities.iter().any(|a| a.proposed_start != a.baseline_start), "the case delays an activity");
    }
}
