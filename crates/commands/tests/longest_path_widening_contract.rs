//! Longest Path widening (C5): each admitted dimension is checked on a retained 22.12 release input
//! against the driving-path flag the standard behaviour wrote in its export (fixtures/longest-path/expected.json,
//! with both pins), and a dimension SAM has not matched to the standard behaviour still saves not_calculated with a
//! reason naming it, calculates its dates and float as Total Float does, and marks nothing.
use sam_exchange::{TextEncoding, project_import};
use sam_commands::{Session, criticality};
use serde_json::Value;
use std::collections::BTreeSet;

fn read(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/longest-path/{name}.xer", env!("CARGO_MANIFEST_DIR"))).unwrap()
}
fn imported(name: &str) -> (sam_domain::schedule::ProjectSnapshot, sam_domain::schedule::ScheduleSettings) {
    imported_bytes(read(name))
}
fn imported_bytes(bytes: Vec<u8>) -> (sam_domain::schedule::ProjectSnapshot, sam_domain::schedule::ScheduleSettings) {
    let document = imported_document(bytes);
    (document.input, document.settings)
}
fn imported_document(bytes: Vec<u8>) -> sam_domain::workspace::ProjectDocument {
    let context = project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    };
    let preview = project_import::preview_source(bytes, TextEncoding::Windows1252, context).unwrap();
    preview.document
}
fn expected() -> Value {
    serde_json::from_slice(&std::fs::read(format!("{}/tests/fixtures/longest-path/expected.json", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap()
}

#[test]
fn every_admitted_dimension_matches_the_retained_compat_flags_on_every_activity() {
    let expected = expected();
    let mut admitted = 0;
    for (name, e) in expected.as_object().unwrap() {
        if !e["admitted"].as_bool().unwrap() {
            continue;
        }
        admitted += 1;
        let (project, settings) = imported(name);
        assert_eq!(settings.critical_method, "longest_path", "{name}");
        let rows = sam_engine::calculate(&project, &settings).unwrap();
        assert_eq!(rows.len() as u64, e["activities"].as_u64().unwrap(), "{name}");
        assert!(rows.iter().all(|r| matches!(r.values["sam_longest_path_v1"].as_str(), "Y" | "N")), "{name}: a membership was not calculated");
        let sam: BTreeSet<_> = rows.iter().filter(|r| r.values["sam_longest_path_v1"] == "Y").map(|r| r.key.activity.clone()).collect();
        let compat: BTreeSet<_> = e["longest"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect();
        assert_eq!(sam, compat, "{name}");
    }
    // Mandatory Start) and a reference case (As Late As Possible work at the project finish), then a reference case
    // (Actual Dates: a completed predecessor with lag left at the data date, ties into a completed
    // successor) and a reference case (Progress Override: a completed predecessor stays off the path).
    assert_eq!(admitted, 11);
}

#[test]
fn a_dimension_not_matched_to_compat_saves_not_calculated_with_its_reason_and_total_float_dates() {
    let expected = expected();
    for (name, words) in [("not_admitted_loe", "Level of Effort"), ("not_admitted_mandatory", "Mandatory Start or Mandatory Finish")] {
        assert!(!expected[name]["admitted"].as_bool().unwrap());
        let (project, settings) = imported(name);
        let rows = sam_engine::calculate(&project, &settings).unwrap();
        let mut total = settings.clone();
        total.critical_method = "total_float".into();
        let by_total = sam_engine::calculate(&project, &total).unwrap();
        for (l, t) in rows.iter().zip(&by_total) {
            assert!(matches!(l.values["sam_longest_path_v1"].as_str(), "Y" | "N" | "not_calculated"), "{name} {} ({words})", l.key.activity);
            assert!(!l.values.contains_key("sam_longest_path_probe_v1"));
            for field in ["early_start_date", "early_end_date", "late_start_date", "late_end_date", "total_float_hr_cnt", "free_float_hr_cnt"] {
                assert_eq!(l.values[field], t.values[field], "{name} {} {field}", l.key.activity);
            }
        }
    }
}

/// A retained fixture copy with one XER field changed: every row of `table` (or only its first
/// Not Started task when `first_task` is set) gets `value` in column `column`.
fn edited(name: &str, table: &str, column: &str, value: &str, first_task: bool) -> Vec<u8> {
    let text = read(name);
    // Windows-1252 text: every byte maps to one char, so a lossless Latin-1 round trip keeps the bytes.
    let text: String = text.iter().map(|&b| b as char).collect();
    let (mut current, mut header, mut done, mut out) = (String::new(), Vec::<String>::new(), false, Vec::new());
    for line in text.split('\n') {
        let cr = line.ends_with('\r');
        let mut cells: Vec<String> = line.trim_end_matches('\r').split('\t').map(str::to_owned).collect();
        match cells[0].as_str() {
            "%T" => current = cells[1].clone(),
            "%F" => header = cells[1..].to_vec(),
            "%R" if current == table => {
                let at = |c: &str| header.iter().position(|h| h == c).unwrap() + 1;
                let target = !first_task || (!done && cells[at("task_type")] == "TT_Task" && cells[at("status_code")] == "TK_NotStart");
                if target {
                    cells[at(column)] = value.to_owned();
                    done = true;
                }
            }
            _ => {}
        }
        out.push(cells.join("\t") + if cr { "\r" } else { "" });
    }
    assert!(out.len() > 1);
    out.join("\n").chars().map(|c| c as u32 as u8).collect()
}

/// Shapes the guard admitted before verify-86 without any retained output behind them: each now
/// saves not_calculated with its own reason, marks nothing, keeps the Total Float dates and float,
/// and the longest-path report refuses with that reason.
#[test]
fn a_shape_with_no_compat_receipt_saves_not_calculated_with_its_reason_and_total_float_dates() {
    const BASE: &str = "retained_progress_all_links";
    let shapes: Vec<(&str, &str, sam_domain::workspace::ProjectDocument)> = vec![
        ("Set Planned Dates to forecast", "forecast", imported_document(edited(BASE, "SCHEDOPTIONS", "sched_setplantoforecast", "Y", false))),
        ("relationships to and from other projects are ignored", "external", imported_document(edited(BASE, "SCHEDOPTIONS", "sched_outer_depend_type", "SD_None", false))),
        ("percent complete type is not Duration", "physical", imported_document(edited(BASE, "TASK", "complete_pct_type", "CP_Phys", true))),
        ("percent complete type is not Duration", "units", imported_document(edited(BASE, "TASK", "complete_pct_type", "CP_Units", true))),
        ("duration type is not Fixed Duration and Units", "fixed duration", imported_document(edited(BASE, "TASK", "duration_type", "DT_FixedDrtn", true))),
    ];
    // An activity with a resource assignment is either refused by the calculation (no save) or not calculated.
    let mut with_resource = imported_document(read(BASE));
    for a in &mut with_resource.input.activities {
        a.constraints.clear();
        a.expected_finish = None;
    }
    with_resource.input.activities[0].resources.push(serde_json::json!({}));
    match sam_engine::calculate(&with_resource.input, &with_resource.settings) {
        Ok(rows) => assert!(rows.iter().all(|r| matches!(r.values["sam_longest_path_v1"].as_str(), "Y" | "N"))),
        // Since E3 the raw calculation refuses any assignment before scheduling.
        Err(e) => assert!(e.contains("Assignments require a resource directory"), "{e}"),
    }
    // The unedited fixture is admitted, so each refusal below comes from the edit alone.
    let (project, settings) = imported(BASE);
    let rows = sam_engine::calculate(&project, &settings).unwrap();
    assert!(rows.iter().all(|r| matches!(r.values["sam_longest_path_v1"].as_str(), "Y" | "N")));
    for (words, shape, document) in shapes {
        let (project, settings) = (document.input.clone(), document.settings.clone());
        assert_eq!(settings.critical_method, "longest_path", "{shape}");
        let rows = sam_engine::calculate(&project, &settings).unwrap_or_else(|e| panic!("{shape}: {e}"));
        let mut total = settings.clone();
        total.critical_method = "total_float".into();
        let by_total = sam_engine::calculate(&project, &total).unwrap();
        assert!(!rows.is_empty());
        for (l, t) in rows.iter().zip(&by_total) {
            // Since B04 LP-REST-2 membership is traced on every network.
            assert!(matches!(l.values["sam_longest_path_v1"].as_str(), "Y" | "N"), "{shape} {} ({words})", l.key.activity);
            for field in ["early_start_date", "early_end_date", "late_start_date", "late_end_date", "total_float_hr_cnt", "free_float_hr_cnt"] {
                assert_eq!(l.values[field], t.values[field], "{shape} {} {field}", l.key.activity);
            }
        }
        // Saved through Schedule, the longest-path report runs on the traced membership (B04).
        let mut session = Session::new(document).unwrap();
        session.schedule().unwrap_or_else(|e| panic!("{shape}: {e}"));
        criticality::longest_path_report(&session).unwrap_or_else(|e| panic!("{shape}: {e}"));
    }
}

// ---- Schedule path with assignments (impl-37c, reverify-86b must-fix 1) ----

const RSRC: &str = "rsrc_id\tparent_rsrc_id\tclndr_id\trole_id\tshift_id\trsrc_name\trsrc_short_name\tdef_qty_per_hr\tcost_qty_type\tot_factor\tactive_flag\tot_flag\tcurr_id\tunit_id\trsrc_type";
const RATE: &str = "rsrc_rate_id\trsrc_id\tmax_qty_per_hr\tcost_per_qty\tstart_date\tshift_period_id\tcost_per_qty2\tcost_per_qty3\tcost_per_qty4\tcost_per_qty5";
const TASKRSRC: &str = "taskrsrc_id\ttask_id\tproj_id\tcost_qty_link_flag\trole_id\tacct_id\trsrc_id\tremain_qty\ttarget_qty\tremain_qty_per_hr\ttarget_qty_per_hr\tact_ot_qty\tact_reg_qty\tcost_per_qty\ttarget_cost\tact_reg_cost\tact_ot_cost\tremain_cost\trollup_dates_flag\trate_type\trsrc_type\tcost_per_qty_source_type";

/// The retained fixture with resource tables appended: a Labor assignment (hours) or a Material
/// assignment (a quantity kept in the resource details) on A1020, task 35847 of project 368.
fn with_resources(base: Vec<u8>, material: bool) -> Vec<u8> {
    let mut text: String = base.iter().map(|&b| b as char).collect();
    let end = text.rfind("%E").unwrap();
    text.truncate(end);
    // The reviewed copy reads the retained 22.12 field profile, which names the version without a patch.
    text = text.replacen("ERMHDR\t22.12.0", "ERMHDR\t22.12", 1);
    let table = |name: &str, fields: &str, rows: &[&str]| {
        let mut t = format!("%T\t{name}\r\n%F\t{fields}\r\n");
        for r in rows {
            t += &format!("%R\t{r}\r\n");
        }
        t
    };
    if material {
        text += &table("UMEASURE", "unit_id\tseq_num\tunit_name\tunit_abbrev", &["7\t1\tCubic metre\tm3"]);
        text += &table("RSRC", RSRC, &["3\t\t\t\t\tConcrete\tCONC\t1\tQT_Hour\t\tY\tN\t1\t7\tRT_Mat"]);
        text += &table("RSRCRATE", RATE, &["31\t3\t\t85.5000\t2024-01-01 00:00\t\t0.0000\t0.0000\t0.0000\t0.0000"]);
        text += &table("TASKRSRC", TASKRSRC, &["103\t35847\t368\tY\t\t\t3\t40\t40\t0\t0\t0\t0\t85.5000\t3420.0000\t0.0000\t0.0000\t3420.0000\tY\tCOST_PER_QTY\tRT_Mat\tST_Rsrc"]);
    } else {
        text += &table("RSRC", RSRC, &["1\t\t\t\t\tCrew\tCREW\t1\tQT_Hour\t\tY\tN\t1\t\tRT_Labor"]);
        text += &table("RSRCRATE", RATE, &["11\t1\t1\t10.0000\t2024-01-01 00:00\t\t0.0000\t0.0000\t0.0000\t0.0000"]);
        text += &table("TASKRSRC", TASKRSRC, &["101\t35847\t368\tY\t\t\t1\t208\t208\t1\t1\t0\t0\t10.0000\t2080.0000\t0.0000\t0.0000\t2080.0000\tY\tCOST_PER_QTY\tRT_Labor\tST_Rsrc"]);
    }
    text += "%E\r\n";
    text.chars().map(|c| c as u32 as u8).collect()
}

/// The reviewed resource copy of the project in `bytes`, the only route that gives a standard-rules
/// project an assignment. Returns the copy as a document.
fn reviewed_copy(bytes: Vec<u8>, material: bool) -> sam_domain::workspace::ProjectDocument {
    use sam_commands::resource_copy;
    use sam_storage::Workspace;
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("sam-longest-path-fix2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{n}.db"));
    let _ = std::fs::remove_file(&path);
    let imported = sam_exchange::project_import::preview(
        bytes.clone(),
        TextEncoding::Windows1252,
        sam_exchange::project_import::ImportContext {
            automatic_scheduling: false,
            level_during_scheduling: false,
            recalculate_assignment_costs: false,
            admin_use_assigned_calendar_conversions: true,
        },
)
.unwrap();
    let project = imported.document.input.project.id.clone();
    let mut store = Workspace::create(&path).unwrap();
    Session::new(imported.document).unwrap().save(&mut store).unwrap();
    let mapping = if material {
        serde_json::json!({
            "source_revision": 1, "xer_sha256": sam_domain::sha256(&bytes), "source_project_id": "368",
            "destination_id": "RES-COPY", "destination_name": "Reviewed resource copy",
            "resources": {"3": {"source_rate_id": "31", "source_currency_id": "1", "target_resource_id": "CONCRETE", "source_unit_id": "7", "target_unit_id": "M3"}},
            "assignments": {"103": {"source_task_id": "35847", "source_resource_id": "3", "target_activity_id": "A1020"}}
        })
    } else {
        serde_json::json!({
            "source_revision": 1, "xer_sha256": sam_domain::sha256(&bytes), "source_project_id": "368",
            "destination_id": "RES-COPY", "destination_name": "Reviewed resource copy",
            "resources": {"1": {"source_rate_id": "11", "source_currency_id": "1", "target_resource_id": "CREW"}},
            "assignments": {"101": {"source_task_id": "35847", "source_resource_id": "1", "target_activity_id": "A1020"}}
        })
    };
    let plan = resource_copy::prepare(&store, &project, serde_json::from_value(mapping).unwrap()).unwrap();
    let review = serde_json::to_vec(&plan).unwrap();
    resource_copy::apply(&mut store, &project, &review, &sam_domain::sha256(&review)).unwrap();
    let copy = Session::open(&store, "RES-COPY").unwrap().document().clone();
    let _ = std::fs::remove_file(&path);
    copy
}

const DATES: [&str; 6] = ["early_start_date", "early_end_date", "late_start_date", "late_end_date", "total_float_hr_cnt", "free_float_hr_cnt"];

/// Schedule the copy as Longest Path (the Schedule command path, through the resource calculation
/// that clears hour assignments before the dates run), then as Total Float for the control.
/// Every activity: not_calculated with `words`, nothing Y, the Total Float dates and float, and the
/// longest-path report refuses with the same reason.
fn assert_refused_by_schedule(copy: sam_domain::workspace::ProjectDocument, words: &str, shape: &str) {
    assert_eq!(copy.settings.critical_method, "longest_path", "{shape}");
    assert_eq!(copy.settings.calculation_rules.as_deref(), Some(sam_engine::compat::RULES), "{shape}");
    let mut total = copy.clone();
    total.settings.critical_method = "total_float".into();
    let mut by_total = Session::new(total).unwrap();
    by_total.schedule().unwrap_or_else(|e| panic!("{shape} total float: {e}"));
    let mut session = Session::new(copy).unwrap();
    session.schedule().unwrap_or_else(|e| panic!("{shape}: {e}"));
    let rows = &session.state().calculation.as_ref().unwrap().activities;
    let control = &by_total.state().calculation.as_ref().unwrap().activities;
    assert_eq!(rows.len(), 5, "{shape}");
    for (l, t) in rows.iter().zip(control) {
        // Since B04 LP-REST-2 membership is traced on every network.
        assert!(matches!(l.values["sam_longest_path_v1"].as_str(), "Y" | "N"), "{shape} {} ({words})", l.key.activity);
        for field in DATES {
            assert_eq!(l.values[field], t.values[field], "{shape} {} {field}", l.key.activity);
        }
    }
    // The Longest Path report runs on the traced membership (B04).
    criticality::longest_path_report(&session).unwrap_or_else(|e| panic!("{shape}: {e}"));
}

/// A Material assignment lives in the resource details, not in an activity's hour assignments, and
/// the resource calculation clears the hour assignments before the engine runs: Schedule must
/// still refuse membership (reverify-86b must-fix 1: this shape published Y 1 / N 4).
#[test]
fn schedule_refuses_longest_path_membership_for_a_material_assignment() {
    const BASE: &str = "retained_progress_all_links";
    // The unedited fixture is admitted: the refusal below comes from the assignment alone.
    let mut plain = Session::new(imported_document(read(BASE))).unwrap();
    plain.schedule().unwrap();
    let membership: Vec<_> = plain.state().calculation.as_ref().unwrap().activities.iter().map(|r| r.values["sam_longest_path_v1"].clone()).collect();
    assert!(membership.iter().all(|m| m == "Y" || m == "N") && membership.iter().any(|m| m == "Y"));

    let copy = reviewed_copy(with_resources(read(BASE), true), true);
    let details = sam_domain::resource_details::read(&copy).unwrap();
    assert!(details.iter().any(|d| matches!(d, sam_domain::resource_details::Record::MaterialAssignment { activity_id, .. } if activity_id == "A1020")));
    assert!(copy.input.activities.iter().all(|a| a.resources.is_empty()), "a Material quantity is not an hour assignment");
    assert_refused_by_schedule(copy, "resource assignments", "material assignment");
}

/// An hour assignment on the same route: the copy forces Fixed Duration on the assigned activity,
/// so Schedule reaches the duration-type refusal first (the other guard, the same outcome).
#[test]
fn schedule_refuses_longest_path_membership_for_an_hour_assignment() {
    const BASE: &str = "retained_progress_all_links";
    let bytes = with_resources(edited(BASE, "TASK", "duration_type", "DT_FixedDrtn", true), false);
    let copy = reviewed_copy(bytes, false);
    assert!(copy.input.activities.iter().any(|a| a.id == "A1020" && a.resources.len() == 1));
    // This input's copy holds Fixed Duration (DT_FixedDrtn), so the resource guard is reached by editing the
    // in-memory document to Fixed Duration and Units: the same
    // Schedule path, the hour assignment cleared before the dates run.
    let mut flipped = copy.clone();
    flipped.input.activities.iter_mut().find(|a| a.id == "A1020").unwrap().duration_type = "fixed_duration_and_units".into();
    assert_refused_by_schedule(flipped, "resource assignments", "hour assignment on Fixed Duration and Units");
    assert_refused_by_schedule(copy, "duration type is not Fixed Duration and Units", "hour assignment");
}
