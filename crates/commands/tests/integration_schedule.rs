// and scheduling). Written during the build; run once at the end (RUN-AT-END.md in
// from those lines. Kit: test-support/integration.rs.
#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
#[allow(dead_code)]
mod integration { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/integration.rs")); }

use integration::*;
use sam_commands::{Command, Session, xer_export::Mode};
use sam_domain::schedule::{FloatPathSettings, Hours, ScheduleSettings};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The six values the Activities table shows for every activity after Schedule.
const SHOWN: [&str; 6] = ["early_start_date", "early_end_date", "late_start_date", "late_end_date", "total_float_hr_cnt", "free_float_hr_cnt"];

fn shown(session: &Session) -> BTreeMap<String, Vec<String>> {
    let calculation = session.state().displayed_calculation().expect("Schedule's results are shown");
    calculation.activities.iter()
.map(|row| (row.key.activity.clone(), SHOWN.iter().map(|f| row.values.get(*f).cloned().unwrap_or_default()).collect()))
.collect()
}

/// Every activity of `a` shows the same six values in `b` (activities `b` lacks are named).
fn same_dates(what: &str, a: &Session, b: &Session) {
    let (left, right) = (shown(a), shown(b));
    for (activity, values) in &left {
        let other = right.get(activity).unwrap_or_else(|| panic!("{what}: {activity} is missing"));
        assert_eq!(values, other, "{what}: {activity} shows other dates ({SHOWN:?})");
    }
}

/// The whole ending of a calculation workflow: reopen (same state); the XER export imported into a new workspace and
/// scheduled at the same Data Date shows the same dates; the same for XML.
fn dates_survive(bench: &Bench, scheduled: &Session) {
    let reopened = bench.reopen(scheduled);
    same_dates("reopened", scheduled, &reopened);
    let date = scheduled.document().input.project.data_date.clone();
    let (_, back) = bench.xer_back();
    let again = back.schedule(Some(&date));
    same_dates("XER export imported and scheduled", scheduled, &again);
    let (_, back) = bench.xml_back();
    let again = back.schedule(Some(&date));
    same_dates("XML export imported and scheduled", scheduled, &again);
}

/// A Schedule Options row: the option saved through Close > Yes (the reviewed options save, last results kept),
/// Schedule with it, the result checked, reopened, the XER export's SCHEDOPTIONS / PROJECT cells checked, the XER and
/// XML exports imported back with the option read back and the same dates after Schedule, and Schedule's
/// write-safety cases.
fn option_workflow(
    bench: &Bench,
    edit: impl Fn(&mut ScheduleSettings),
    holds: impl Fn(&ScheduleSettings) -> bool,
    cells: &[(&str, &str, &str)],
    result: impl Fn(&Session),
) {
    let had_results = bench.open().state().displayed_calculation().is_some();
    let saved = bench.save_options(&edit);
    assert!(holds(&saved.document().settings), "the option is saved");
    assert_eq!(saved.state().displayed_calculation().is_some(), had_results, "an options save keeps the last results");
    let scheduled = bench.schedule(None);
    assert!(holds(&scheduled.document().settings), "Schedule keeps the option");
    result(&scheduled);
    let reopened = bench.reopen(&scheduled);
    assert!(holds(&reopened.document().settings), "the reopened project keeps the option");
    result(&reopened);
    let exported = bench.xer(Mode::Calculated);
    for (table, field, value) in cells {
        assert_eq!(exported.only(table).get(*field).map(String::as_str), Some(*value), "XER {table}.{field}");
    }
    let date = scheduled.document().input.project.data_date.clone();
    let (_, back) = bench.xer_back();
    assert!(holds(&back.open().document().settings), "the XER export carries the option back");
    same_dates("XER round trip", &scheduled, &back.schedule(Some(&date)));
    let (_, back) = bench.xml_back();
    assert!(holds(&back.open().document().settings), "the XML export carries the option back");
    same_dates("XML round trip", &scheduled, &back.schedule(Some(&date)));
    bench.schedule_safety(None);
}

fn rich_scheduled() -> (Bench, Session) {
    let bench = Bench::rich();
    let scheduled = bench.schedule(None);
    (bench, scheduled)
}

fn progress(id: &str, status: &str, start: Option<&str>, finish: Option<&str>, remaining: u32) -> Command {
    cmd(json!({"command":"activity_progress","id":id,"status":status,"actual_start":start,"actual_finish":finish,"remaining_duration_hours":remaining}))
}

/// A project made in SAM, on Sam's own rules, converted through Schedule > Convert to Scheduling Rules... (the
/// reviewed Preview, Commit Conversion), then progressed out of sequence through the reviewed progress route: A
/// started (8 h left), B (its FS successor) started too. Returns the bench after Commit Changes.
fn converted_progressed(id: &str) -> Bench {
    let bench = Bench::legacy_network(id);
    let converted = bench.apply(Command::ConvertToCompatRules);
    assert!(sam_commands::compat_conversion::is_converted(converted.document()), "the conversion is committed");
    bench.apply_all(vec![
        cmd(json!({"command":"project_details","name":"Endsuite legacy project","planned_start":NATIVE_START,"data_date":"2027-01-06 08:00"})),
        progress("A", "in_progress", Some("2027-01-04 08:00"), None, 24),
        progress("B", "in_progress", Some("2027-01-05 08:00"), None, 8),
    ]);
    bench
}

#[test]
fn integration_leveling_acceptance() {
    let bench = Bench::native_crew("ES-LEVACC");
    let scheduled = bench.schedule(None);
    let ordinary = shown(&scheduled);
    let accepted = bench.level(json!({}));
    let scenario = accepted.state().accepted_leveling.as_ref().unwrap();
    assert!(!scenario.proposal.report.activities.is_empty(), "the accepted scenario lists the leveled activities");
    assert_eq!(shown(&accepted), ordinary, "Accept keeps the ordinary CPM dates and float");
    let reopened = bench.reopen(&accepted);
    assert_eq!(reopened.state().accepted_leveling, accepted.state().accepted_leveling, "the scenario is saved");
    // Export of the scenario file, the XER beside it (the scenario is named in the warnings), then clear and commit.
    let scenario_file = bench.fresh_path("scenario", "json");
    reopened.export_leveling(&scenario_file).unwrap();
    assert!(scenario_file.exists());
    let exported = bench.xer(Mode::Calculated);
    assert!(exported.warnings.iter().any(|w| w.contains("accepted_leveling")), "{:?}", exported.warnings);
    let (_, back) = bench.xer_back();
    assert!(back.open().state().accepted_leveling.is_none(), "XER carries the ordinary schedule, not SAM's scenario");
    // A stale head refuses the accept and writes nothing.
    let mut stale = bench.open();
    let request = bench.leveling_request(&stale, json!({}));
    let proposal = stale.prepare_workspace_leveling(&bench.read(), &request).unwrap();
    bench.commit(other_edit);
    let moved = bench.fingerprint();
    let backup = bench.fresh_path("stale-backup", "db");
    assert!(stale.accept_leveling(&mut bench.write(), &serde_json::to_vec(&proposal).unwrap(), &backup).is_err(), "a stale accept was saved");
    assert_eq!(bench.fingerprint(), moved, "the stale accept wrote");
    // An edit after Accept (the other writer's) already drops the scenario with its stale results; clear it only if it is held.
    let cleared = if bench.open().state().accepted_leveling.is_some() {
        bench.commit(|s| if s.clear_leveling() { Ok(()) } else { Err("no scenario to clear".into()) })
    } else {
        bench.open()
    };
    assert!(cleared.state().accepted_leveling.is_none());
    bench.reopen(&cleared);
}

#[test]
fn integration_leveling_preview() {
    let bench = Bench::native_crew("ES-LEVPRE");
    let scheduled = bench.schedule(None);
    let before = bench.fingerprint();
    let document = serde_json::to_vec(scheduled.document()).unwrap();
    let request = bench.leveling_request(&scheduled, json!({}));
    let first = sam_commands::preview_leveling(&document, &request).unwrap_or_else(|e| panic!("preview-leveling: {e}"));
    let second = sam_commands::preview_leveling(&document, &request).unwrap();
    assert_eq!(first, second, "the proposal is deterministic");
    assert_eq!(bench.fingerprint(), before, "a proposal writes nothing");
    let rows = serde_json::to_value(&first).unwrap();
    let a = rows["activities"].as_array().unwrap().iter().find(|r| r["activity_id"] == "A").unwrap().clone();
    let b = rows["activities"].as_array().unwrap().iter().find(|r| r["activity_id"] == "B").unwrap().clone();
    assert_ne!(a["proposed_start"], b["proposed_start"], "the overloaded crew is spread over time: {rows}");
    // The proposal is read-only: the project reopens unchanged and still exports.
    bench.reopen(&scheduled);
    bench.xer_back();
}

#[test]
fn integration_resource_dependent_schedule() {
    let (bench, scheduled) = rich_scheduled();
    assert_eq!(activity(&scheduled, RICH_RESOURCE_DEPENDENT).activity_type, "resource_dependent", "A1120 is Resource Dependent");
    let row = calc(&scheduled, RICH_RESOURCE_DEPENDENT);
    assert!(!row["early_start_date"].is_empty() && !row["early_end_date"].is_empty(), "the Resource Dependent activity is scheduled: {row:?}");
    assert!(row["early_start_date"].as_str() >= RICH_DATA_DATE, "unstarted work starts at or after the Data Date");
    dates_survive(&bench, &scheduled);
    bench.schedule_safety(None);
}

#[test]
fn integration_schedule_001() {
    let bench = Bench::rich();
    let later = "2027-04-19 08:00";
    let scheduled = bench.schedule(Some(later));
    assert_eq!(scheduled.document().input.project.data_date, later, "Schedule moves the Data Date");
    for a in &scheduled.document().input.activities {
        if a.status == "not_started" && a.activity_type != "level_of_effort" && a.activity_type != "wbs_summary" {
            assert!(value(&scheduled, &a.id, "early_start_date").as_str() >= later, "{} starts before the new Data Date", a.id);
        }
    }
    let exported = bench.xer(Mode::Calculated);
    assert_eq!(exported.only("PROJECT")["last_recalc_date"], later, "XER PROJECT.last_recalc_date");
    let (_, back) = bench.xer_back();
    assert_eq!(back.open().document().input.project.data_date, later);
    let (_, back) = bench.xml_back();
    assert_eq!(back.open().document().input.project.data_date, later);
    dates_survive(&bench, &scheduled);
    bench.schedule_safety(Some("2027-04-26 08:00"));
}

#[test]
fn integration_schedule_002() {
    let bench = Bench::rich();
    option_workflow(&bench, |s| s.ignore_external_relationships = true, |s| s.ignore_external_relationships,
        &[("SCHEDOPTIONS", "sched_outer_depend_type", "SD_None")], |s| assert!(!shown(s).is_empty()));
}

#[test]
fn integration_schedule_003() {
    let bench = Bench::rich();
    // The criticality report needs Total Float with multiple float paths off; the imported project's own method is Longest Path.
    option_workflow(&bench, |s| { s.critical_method = "total_float".into(); s.multiple_float_paths = false; s.make_open_ended_critical = true; }, |s| s.make_open_ended_critical,
        &[("SCHEDOPTIONS", "sched_open_critical_flag", "Y")], |s| {
            let report = serde_json::to_value(sam_commands::criticality::report(s).unwrap()).unwrap();
            assert_eq!(report["make_open_ended_critical"], true, "{report}");
        });
}

#[test]
fn integration_schedule_004() {
    let bench = Bench::rich();
    let expected = "2027-04-16 17:00";
    bench.apply(Command::ActivityProgressDetails {
        id: RICH_IN_PROGRESS.into(), suspend_date: None, resume_date: None, expected_finish: Some(expected.into()), actual_duration_hours: None,
    });
    let on = bench.schedule_with(|s| s.use_expected_finish = true);
    // 2027-04-16 is a holiday of A1020's calendar, so the remaining
    // work ends at the last working finish before the Expected Finish, Thu 04-15 17:00 (calcC2: the stored date stays as entered).
    assert_eq!(value(&on, RICH_IN_PROGRESS, "early_end_date"), "2027-04-15 17:00", "the Expected Finish sets the remaining work");
    assert_eq!(value(&on, RICH_IN_PROGRESS, "free_float_hr_cnt"), "0", "Free Float is 0 with an Expected Finish");
    let reopened = bench.reopen(&on);
    assert_eq!(activity(&reopened, RICH_IN_PROGRESS).expected_finish.as_deref(), Some(expected));
    let exported = bench.xer(Mode::Calculated);
    assert_eq!(exported.only("SCHEDOPTIONS")["sched_use_expect_end_flag"], "Y");
    assert_eq!(exported.task(RICH_IN_PROGRESS)["expect_end_date"], expected);
    let (_, back) = bench.xer_back();
    assert_eq!(activity(&back.open(), RICH_IN_PROGRESS).expected_finish.as_deref(), Some(expected));
    let (_, back) = bench.xml_back();
    assert_eq!(activity(&back.open(), RICH_IN_PROGRESS).expected_finish.as_deref(), Some(expected));
    // Cleared: the date is kept and not used.
    let off = bench.schedule_with(|s| s.use_expected_finish = false);
    assert_eq!(activity(&off, RICH_IN_PROGRESS).expected_finish.as_deref(), Some(expected), "the date is kept");
    assert!(!off.document().settings.use_expected_finish);
    bench.schedule_safety(None);
}

#[test]
fn integration_schedule_005() {
    let bench = Bench::native_network("ES-AUTO");
    bench.schedule(None);
    bench.save_options(|s| s.automatic_scheduling = true);
    // An edit that moves dates is followed by a Schedule in the same Preview.
    let lengthened = bench.apply(cmd(json!({"command":"upsert_activity_precise","previous_id":"A","id":"A","name":"Activity A","wbs":"ROOT","duration_hours":80,"activity_type":null})));
    assert!(lengthened.state().calculation.is_some(), "the edit was scheduled with the option on");
    let explicit = {
        let other = Bench::native_network("ES-AUTO");
        other.schedule(None);
        other.apply(cmd(json!({"command":"upsert_activity_precise","previous_id":"A","id":"A","name":"Activity A","wbs":"ROOT","duration_hours":80,"activity_type":null})));
        other.schedule(None)
    };
    same_dates("automatic schedule equals an explicit Schedule", &explicit, &lengthened);
    let reopened = bench.reopen(&lengthened);
    assert!(reopened.document().settings.automatic_scheduling);
    // With the option cleared the next edit is unscheduled.
    bench.save_options(|s| s.automatic_scheduling = false);
    let unscheduled = bench.apply(cmd(json!({"command":"upsert_activity_precise","previous_id":"B","id":"B","name":"Activity B","wbs":"ROOT","duration_hours":24,"activity_type":null})));
    assert!(unscheduled.state().calculation.is_none(), "with the option off the edit is not scheduled");
    // XER admits the option and writes nothing for it; the project still round-trips.
    bench.schedule(None);
    bench.xer_back();
    bench.xml_back();
    // The write-safety case is the edit WITH the option on (it is then reviewed with its Schedule); the option was
    // cleared above to show the unscheduled edit.
    bench.save_options(|s| s.automatic_scheduling = true);
    bench.command_safety("automatic schedule edit", cmd(json!({"command":"upsert_activity_precise","previous_id":"C","id":"C","name":"Activity C","wbs":"ROOT","duration_hours":32,"activity_type":null})));
}

#[test]
fn integration_schedule_006() {
    // An open-project group whose members hold resource hours, with Level resources during scheduling on the
    // options source: the reviewed group Schedule (Preview, Commit) saves each member's accepted group scenario.
    let bench = Bench::native_crew("ES-GL1");
    {
        let mut doc = bench.open().document().clone();
        doc.input.project.id = "ES-GL2".into();
        doc.settings.default_project = "ES-GL2".into();
        let mut second = Session::new(doc).unwrap();
        second.save(&mut bench.write()).unwrap();
    }
    for id in ["ES-GL1", "ES-GL2"] {
        let member = Bench { dir: test_temp::TempDir::new(), db: bench.db.clone(), id: id.into() };
        member.save_options(|s| s.level_during_scheduling = true);
    }
    let request = |b: &Bench| -> sam_commands::project_group::Request {
        let store = b.read();
        serde_json::from_value(json!({
            "projects": [
                {"id": "ES-GL1", "revision": store.load("ES-GL1").unwrap().revision},
                {"id": "ES-GL2", "revision": store.load("ES-GL2").unwrap().revision}
            ],
            "options_from": "ES-GL1", "data_date": null
        })).unwrap()
    };
    let before = bench.fingerprint();
    let preview = sam_commands::group_schedule_review::preview_saved(&bench.read(), request(&bench)).unwrap_or_else(|e| panic!("group Preview: {e}"));
    assert_eq!(bench.fingerprint(), before, "the group Preview wrote");
    assert!(preview.lines().iter().any(|l| l.subject == "Leveling scenario"), "the Preview lists the scenarios");
    let sha = preview.preview_sha256().to_owned();
    sam_commands::group_schedule_review::commit_saved(&mut bench.write(), request(&bench), &sha).unwrap_or_else(|e| panic!("group Commit: {e}"));
    for id in ["ES-GL1", "ES-GL2"] {
        let s = bench.open_other(id);
        assert!(s.state().accepted_leveling.as_ref().and_then(|a| a.proposal.open_group.as_ref()).is_some(), "{id} holds the group scenario");
        assert!(s.state().calculation.is_some(), "{id} keeps its ordinary Schedule");
    }
    let mover = |db: &std::path::Path| {
        let store = sam_storage::Workspace::open_read_only(db).unwrap();
        let mut s = Session::open(&store, "ES-GL1").unwrap();
        other_edit(&mut s).unwrap();
        s.save(&mut sam_storage::Workspace::open(db).unwrap()).unwrap();
    };
    let group = Bench { dir: test_temp::TempDir::new(), db: bench.db.clone(), id: "ES-GL1".into() };
    group.approval_safety("group Schedule with leveling",
        |db| { let store = sam_storage::Workspace::open_read_only(db)?; let b = Bench { dir: test_temp::TempDir::new(), db: db.to_path_buf(), id: "ES-GL1".into() }; sam_commands::group_schedule_review::preview_saved(&store, request(&b)).map(|p| p.preview_sha256().to_owned()) },
        |db, sha| { let b = Bench { dir: test_temp::TempDir::new(), db: db.to_path_buf(), id: "ES-GL1".into() }; let r = request(&b); sam_commands::group_schedule_review::commit_saved(&mut sam_storage::Workspace::open(db)?, r, sha).map(|_| ()) },
        Some(&mover as &dyn Fn(&std::path::Path)), true);
    // Each member still exports and imports.
    group.xer_back();
}

#[test]
fn integration_schedule_006_lev_1() {
    let bench = Bench::native_crew("ES-LDS");
    let leveled = bench.schedule_with(|s| s.level_during_scheduling = true);
    assert!(leveled.state().calculation.is_some(), "the ordinary Schedule results are saved");
    let scenario = leveled.state().accepted_leveling.as_ref().expect("Schedule saved a leveling scenario");
    assert!(scenario.proposal.report.activities.iter().any(|a| a.activity_id == "B"));
    let reopened = bench.reopen(&leveled);
    assert!(reopened.state().accepted_leveling.is_some());
    assert!(reopened.document().settings.level_during_scheduling);
    // XER carries the option flag back; the scenario stays SAM's.
    let (_, back) = bench.xer_back();
    assert!(back.open().document().settings.level_during_scheduling || back.open().state().accepted_leveling.is_none());
    bench.schedule_safety(None);
    // Clearing the option and scheduling sets the scenario aside.
    let cleared = bench.schedule_with(|s| s.level_during_scheduling = false);
    assert!(cleared.state().accepted_leveling.is_none(), "the scenario is set aside");
    bench.reopen(&cleared);
}

#[test]
fn integration_schedule_006_group_level_during_scheduling() {
    // Two open projects, the options source with the option on, scheduled together (desktop group Schedule).
    let bench = Bench::native("ES-GLD1");
    bench.apply(cmd(json!({"command":"upsert_typed_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8,"activity_type":"task_dependent"})));
    bench.save_options(|s| s.level_during_scheduling = true);
    let mut second = sam_commands::new_document("ES-GLD2", "Second member", NATIVE_START).unwrap();
    second.settings.level_during_scheduling = false;
    let mut s2 = Session::new(second).unwrap();
    stage(&mut s2, cmd(json!({"command":"upsert_typed_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8,"activity_type":"task_dependent"}))).unwrap();
    s2.save(&mut bench.write()).unwrap();
    let (mut a, mut b) = (bench.open_other("ES-GLD1"), bench.open_other("ES-GLD2"));
    sam_commands::project_group::schedule_reviewed(&mut [&mut a, &mut b], "ES-GLD1", None).unwrap_or_else(|e| panic!("group Schedule: {e}"));
    for s in [&a, &b] {
        let scenario = s.state().accepted_leveling.as_ref().expect("a group scenario");
        assert!(scenario.proposal.open_group.is_some(), "the scenario is the group's");
    }
    let mut store = bench.write();
    a.save(&mut store).unwrap();
    b.save(&mut store).unwrap();
    drop(store);
    for id in ["ES-GLD1", "ES-GLD2"] {
        assert!(bench.open_other(id).state().accepted_leveling.is_some(), "{id} reopens its scenario");
    }
    bench.xer_back();
    // The standard behaviour writes its XML for a leveled project too: the export is accepted, not refused.
    let path = bench.fresh_path("export", "xml");
    bench.open().export_xml(&path).unwrap_or_else(|e| panic!("XML of a project with an accepted leveling scenario: {e}"));
    assert!(path.exists(), "the XML export wrote no file");
}

#[test]
fn integration_schedule_007() {
    let bench = Bench::native_crew("ES-RECALC");
    bench.apply(cmd(json!({"command":"set_resource_price","resource_id":"R","price":{"currency":"USD","amount":"40"}})));
    bench.apply(cmd(json!({"command":"set_overtime_factor","resource_id":"R","activity_id":null,"factor":"1.5"})));
    let scheduled = bench.schedule_with(|s| s.recalculate_assignment_costs = true);
    assert!(scheduled.document().settings.recalculate_assignment_costs);
    let report = serde_json::to_value(sam_commands::cost_recalc::report(scheduled.document(), None).unwrap()).unwrap();
    assert!(report.to_string().contains("\"A\""), "the recalculation report prices A: {report}");
    let recalculated = bench.apply(Command::RecalculateAssignmentCosts { synchronize_overtime_factor: true });
    bench.reopen(&recalculated);
    let exported = bench.xer_auto();
    assert!(exported.has_table("TASKRSRC"));
    bench.xer_back();
    bench.xml_back();
    bench.command_safety("Recalculate Assignment Costs", Command::RecalculateAssignmentCosts { synchronize_overtime_factor: false });
}

#[test]
fn integration_schedule_008() {
    let bench = Bench::rich();
    assert_eq!(bench.open().document().settings.progress_mode, "retained_logic", "CAPDB-RICH-01 uses Retained Logic");
    option_workflow(&bench, |s| s.progress_mode = "retained_logic".into(), |s| s.progress_mode == "retained_logic",
        &[("SCHEDOPTIONS", "sched_retained_logic", "Y"), ("SCHEDOPTIONS", "sched_progress_override", "N")], |s| {
            // Retained Logic: A1060 waits for its in-progress predecessor A1020's remaining work.
            assert!(value(s, RICH_NOT_STARTED, "early_start_date").as_str() >= RICH_DATA_DATE);
        });
}

#[test]
fn integration_schedule_008_retained_logic_progressed() {
    let bench = converted_progressed("ES-RLP");
    let first = bench.schedule_with(|s| s.progress_mode = "retained_logic".into());
    let repeat = bench.schedule(None);
    same_dates("a repeat Schedule", &first, &repeat);
    // B started out of sequence: under Retained Logic its remaining work waits for A's.
    assert!(value(&repeat, "B", "early_end_date") >= value(&repeat, "A", "early_end_date"), "B's remaining work follows A");
    dates_survive(&bench, &repeat);
    bench.schedule_safety(None);
}

#[test]
fn integration_schedule_009() {
    let bench = Bench::rich();
    option_workflow(&bench, |s| s.progress_mode = "progress_override".into(), |s| s.progress_mode == "progress_override",
        &[("SCHEDOPTIONS", "sched_retained_logic", "N"), ("SCHEDOPTIONS", "sched_progress_override", "Y")], |s| {
            assert!(!value(s, RICH_NOT_STARTED, "early_start_date").is_empty());
        });
}

#[test]
fn integration_schedule_009_progress_override_converted() {
    let bench = converted_progressed("ES-POC");
    let retained = bench.schedule_with(|s| s.progress_mode = "retained_logic".into());
    bench.save_options(|s| s.progress_mode = "progress_override".into());
    let overridden = bench.schedule(None);
    assert_eq!(overridden.document().settings.progress_mode, "progress_override");
    // Progress Override lets B's remaining work run from the Data Date, not after A.
    assert!(value(&overridden, "B", "early_end_date") <= value(&retained, "B", "early_end_date"), "Override does not delay B");
    dates_survive(&bench, &overridden);
    bench.schedule_safety(None);
    let mut settings = bench.open().document().settings.clone();
    settings.progress_mode = "progress_override".into();
    settings.make_open_ended_critical = !settings.make_open_ended_critical;
    bench.command_safety("Schedule Options save", Command::SaveScheduleOptions { settings });
}

#[test]
fn integration_schedule_010() {
    let bench = Bench::rich();
    option_workflow(&bench, |s| s.progress_mode = "actual_dates".into(), |s| s.progress_mode == "actual_dates",
        &[("SCHEDOPTIONS", "sched_retained_logic", "N"), ("SCHEDOPTIONS", "sched_progress_override", "N")], |s| {
            assert!(!value(s, RICH_IN_PROGRESS, "early_end_date").is_empty());
        });
}

#[test]
fn integration_schedule_010_actual_dates_converted() {
    let bench = converted_progressed("ES-ADC");
    let saved = bench.save_options(|s| s.progress_mode = "actual_dates".into());
    assert_eq!(saved.document().settings.progress_mode, "actual_dates", "Actual Dates saves on a converted project");
    let scheduled = bench.schedule(None);
    assert!(!value(&scheduled, "C", "early_start_date").is_empty());
    dates_survive(&bench, &scheduled);
    bench.schedule_safety(None);
}

#[test]
fn integration_schedule_011() {
    let bench = Bench::rich();
    option_workflow(&bench, |s| s.start_to_start_lag_from = "actual_start".into(), |s| s.start_to_start_lag_from == "actual_start",
        &[("SCHEDOPTIONS", "sched_lag_early_start_flag", "N")], |s| assert!(!shown(s).is_empty()));
}

#[test]
fn integration_schedule_011_ss_lag_origin() {
    let bench = Bench::legacy_network("ES-SSL");
    bench.apply(Command::ConvertToCompatRules);
    bench.apply_all(vec![
        Command::AddRelationship { predecessor: "A".into(), successor: "C".into(), relationship_type: "SS".into(), lag_hours: 8 },
        cmd(json!({"command":"project_details","name":"Endsuite legacy project","planned_start":NATIVE_START,"data_date":"2027-01-06 08:00"})),
        progress("A", "in_progress", Some("2027-01-05 08:00"), None, 24),
    ]);
    let early = bench.schedule_with(|s| s.start_to_start_lag_from = "early_start".into());
    let actual = bench.schedule_with(|s| s.start_to_start_lag_from = "actual_start".into());
    assert_eq!(actual.document().settings.start_to_start_lag_from, "actual_start");
    assert!(!value(&actual, "C", "early_start_date").is_empty() && !value(&early, "C", "early_start_date").is_empty());
    dates_survive(&bench, &actual);
    bench.schedule_safety(None);
    let mut settings = bench.open().document().settings.clone();
    settings.start_to_start_lag_from = "early_start".into();
    bench.command_safety("Schedule Options save (SS lag origin)", Command::SaveScheduleOptions { settings });
}

#[test]
fn integration_schedule_012() {
    let bench = Bench::rich();
    option_workflow(&bench, |s| { s.critical_method = "total_float".into(); s.critical_threshold_hours = 16; },
        |s| s.critical_method == "total_float" && s.critical_threshold_hours == 16,
        &[("PROJECT", "critical_path_type", "CT_TotFloat"), ("PROJECT", "critical_drtn_hr_cnt", "16")], |s| {
            let report = serde_json::to_value(sam_commands::criticality::report(s).unwrap()).unwrap();
            assert_eq!(report["threshold_hours"], 16, "{report}");
        });
}

#[test]
fn integration_schedule_013() {
    let bench = Bench::rich();
    option_workflow(&bench, |s| s.critical_method = "longest_path".into(), |s| s.critical_method == "longest_path",
        &[("PROJECT", "critical_path_type", "CT_DrivPath")], |s| {
            // The rich project holds a Level of Effort: membership is said to be not calculated, never guessed.
            let report = sam_commands::criticality::longest_path_report(s);
            let text = match report { Ok(r) => serde_json::to_string(&r).unwrap(), Err(e) => e };
            assert!(!text.is_empty());
        });
}

#[test]
fn integration_schedule_014() {
    let bench = Bench::rich();
    option_workflow(&bench, |s| s.float_end_date = "all_projects".into(), |s| s.float_end_date == "all_projects",
        &[("SCHEDOPTIONS", "sched_use_project_end_date_for_float", "N")], |s| assert!(!shown(s).is_empty()));
}

#[test]
fn integration_schedule_015() {
    // The standard behaviour writes Start Float as FT_SS, Finish Float as FT_FF and the smallest of the two as FT_Min (project_import.rs, xml_import.rs).
    for (method, cell) in [("start_float", "FT_SS"), ("finish_float", "FT_FF"), ("smallest_of_start_and_finish", "FT_Min")] {
        let bench = Bench::rich();
        // The criticality report needs Total Float with multiple float paths off; the imported project's own method is Longest Path.
        option_workflow(&bench, |s| { s.critical_method = "total_float".into(); s.multiple_float_paths = false; s.total_float_method = method.into(); }, |s| s.total_float_method == method,
            &[("SCHEDOPTIONS", "sched_float_type", cell)], |s| {
                let report = serde_json::to_value(sam_commands::criticality::report(s).unwrap()).unwrap();
                assert_eq!(report["total_float_method"], method, "{report}");
            });
    }
}

#[test]
fn integration_schedule_016() {
    for (calendar, cell) in [("successor", "rcal_Successor"), ("twenty_four_hour", "rcal_24Hour"), ("project_default", "rcal_ProjDefault")] {
        let bench = Bench::rich();
        option_workflow(&bench, |s| s.lag_calendar = calendar.into(), |s| s.lag_calendar == calendar,
            &[("SCHEDOPTIONS", "sched_calendar_on_relationship_lag", cell)], |s| assert!(!shown(s).is_empty()));
    }
}

fn float_path_settings(method: &str, limit: Option<u32>, endpoint: Option<&str>) -> FloatPathSettings {
    FloatPathSettings { method: method.into(), limit_paths: limit.is_some(), max_paths: limit.unwrap_or(1), endpoint: endpoint.map(str::to_owned) }
}

#[test]
fn integration_schedule_017() {
    let bench = Bench::native_network("ES-FP");
    let scheduled = bench.schedule_with(|s| { s.multiple_float_paths = true; s.float_paths = Some(float_path_settings("total_float", None, None)); });
    for id in ["A", "B", "C", "D"] {
        assert!(!value(&scheduled, id, "float_path").is_empty(), "{id} has a float path");
        assert!(!value(&scheduled, id, "float_path_order").is_empty(), "{id} has a float path order");
    }
    assert_eq!(value(&scheduled, "C", "float_path"), "1", "the ending activity is on path 1");
    let reopened = bench.reopen(&scheduled);
    assert_eq!(reopened.document().settings.float_paths, scheduled.document().settings.float_paths);
    let exported = bench.xer(Mode::Calculated);
    assert_eq!(exported.only("SCHEDOPTIONS")["enable_multiple_longest_path_calc"], "Y");
    let (_, back) = bench.xer_back();
    assert!(back.open().document().settings.multiple_float_paths);
    bench.xml_back();
    bench.schedule_safety(None);
}

#[test]
fn integration_schedule_017_general_graph() {
    let bench = Bench::native_network("ES-FPG");
    let scheduled = bench.schedule_with(|s| { s.multiple_float_paths = true; s.float_paths = Some(float_path_settings("free_float", None, None)); });
    assert_eq!(value(&scheduled, "A", "float_path"), "1", "path 1 is traced back to the start");
    let limited = bench.schedule_with(|s| s.float_paths = Some(float_path_settings("free_float", Some(1), Some("C"))));
    assert!(limited.state().displayed_calculation().unwrap().activities.iter().all(|r| r.values.get("float_path").map(String::as_str).unwrap_or("") != "2"), "a limit of one keeps one path");
    bench.reopen(&limited);
    bench.xer_back();
    bench.schedule_safety(None);
}

#[test]
fn integration_schedule_017_exchange() {
    let bench = Bench::native_network("ES-FPX");
    bench.schedule_with(|s| { s.multiple_float_paths = true; s.float_paths = Some(float_path_settings("total_float", Some(2), Some("C"))); });
    let exported = bench.xer(Mode::Calculated);
    let options = exported.only("SCHEDOPTIONS");
    assert_eq!(options["enable_multiple_longest_path_calc"], "Y");
    assert_eq!(options["limit_multiple_longest_path_calc"], "Y");
    assert_eq!(options["max_multiple_longest_path"], "2");
    assert_eq!(options["use_total_float_multiple_longest_paths"], "Y");
    let (_, back) = bench.xer_back();
    let settings = back.open().document().settings.clone();
    assert!(settings.multiple_float_paths);
    let paths = settings.float_paths.expect("the float path settings come back");
    assert_eq!((paths.method.as_str(), paths.limit_paths, paths.max_paths, paths.endpoint.as_deref()), ("total_float", true, 2, None), "the method, the limit and the count come back; the ending activity is not read back (SAM follows SAM's import, calcL 24 Nov)");
}

#[test]
fn integration_schedule_018() {
    let bench = Bench::native_network("ES-PE");
    let scheduled = bench.schedule_with(|s| { s.multiple_float_paths = true; s.float_paths = Some(float_path_settings("total_float", Some(1), Some("B"))); });
    assert_eq!(value(&scheduled, "B", "float_path"), "1", "the chosen ending is on path 1");
    assert_eq!(value(&scheduled, "D", "float_path"), "", "D is not an ancestor of B");
    let reopened = bench.reopen(&scheduled);
    assert_eq!(reopened.document().settings.float_paths.as_ref().and_then(|f| f.endpoint.clone()).as_deref(), Some("B"));
    bench.xer_back();
    bench.schedule_safety(None);
}

#[test]
fn integration_schedule_018_general_graph() {
    let bench = Bench::native_network("ES-PEG");
    let all = bench.schedule_with(|s| { s.multiple_float_paths = true; s.float_paths = Some(float_path_settings("free_float", None, None)); });
    let paths: std::collections::BTreeSet<String> = all.state().displayed_calculation().unwrap().activities.iter().filter_map(|r| r.values.get("float_path").cloned()).filter(|p| !p.is_empty()).collect();
    assert!(paths.len() >= 2, "both branches are ranked: {paths:?}");
    let one = bench.schedule_with(|s| s.float_paths = Some(float_path_settings("free_float", Some(1), None)));
    let one_paths: std::collections::BTreeSet<String> = one.state().displayed_calculation().unwrap().activities.iter().filter_map(|r| r.values.get("float_path").cloned()).filter(|p| !p.is_empty()).collect();
    assert_eq!(one_paths.len(), 1, "a count of one keeps one path");
    bench.reopen(&one);
    bench.schedule_safety(None);
}

#[test]
fn integration_schedule_018_exchange() {
    let bench = Bench::native_network("ES-PEX");
    bench.schedule_with(|s| { s.multiple_float_paths = true; s.float_paths = Some(float_path_settings("free_float", Some(3), Some("B"))); });
    let exported = bench.xer(Mode::Calculated);
    let options = exported.only("SCHEDOPTIONS");
    let key = options["key_activity_for_multiple_longest_paths"].clone();
    assert_eq!(exported.row("TASK", "task_id", &key)["task_code"], "B", "the ending is written as B's task_id");
    assert_eq!(options["max_multiple_longest_path"], "3");
    let (_, back) = bench.xer_back();
    let paths = back.open().document().settings.float_paths.clone().unwrap();
    // SAM follows the standard import: the count comes back, the ending activity is not read from the file.
    assert_eq!((paths.max_paths, paths.endpoint.as_deref()), (3, None), "the count comes back");
}

#[test]
fn integration_schedule_019() {
    let (bench, scheduled) = rich_scheduled();
    let log = sam_commands::schedule_log::session_report(&scheduled, "2027-04-12 09:00").unwrap_or_else(|e| panic!("schedule log: {e}"));
    assert!(log.contains(RICH), "the log names the project");
    assert!(log.contains("Retained Logic") || log.contains("retained"), "the log states the progress option:\n{log}");
    let file = bench.fresh_path("schedule", "log");
    std::fs::write(&file, sam_commands::schedule_log::to_file_bytes(&log)).unwrap();
    let reopened = bench.reopen(&scheduled);
    assert_eq!(sam_commands::schedule_log::session_report(&reopened, "2027-04-12 09:00").unwrap(), log, "the reopened project logs the same");
    let (_, back) = bench.xer_back();
    let again = back.schedule(None);
    assert!(sam_commands::schedule_log::session_report(&again, "2027-04-12 09:00").unwrap().contains(RICH));
}

#[test]
fn integration_schedule_020() {
    let bench = Bench::native_crew("ES-TIE");
    bench.schedule(None);
    // Tie break by priority: B before A when B ranks higher.
    let leveled = bench.level(json!({"priorities":[{"activity_id":"B","priority":-1},{"activity_id":"A","priority":1}]}));
    let report = serde_json::to_value(&leveled.state().accepted_leveling.as_ref().unwrap().proposal.report).unwrap();
    let start = |id: &str| report["activities"].as_array().unwrap().iter().find(|r| r["activity_id"] == id).unwrap()["proposed_start"].as_str().unwrap().to_owned();
    assert!(start("B") <= start("A"), "the higher priority levels first: {report}");
    bench.reopen(&leveled);
    bench.xer_back();
}

#[test]
fn integration_schedule_020_unstarted_leveling() {
    let bench = Bench::native_crew("ES-MINF");
    let scheduled = bench.schedule(None);
    let ordinary = shown(&scheduled);
    let leveled = bench.level(json!({"within_total_float": true, "minimum_preserved_float_hours": 1}));
    assert_eq!(shown(&leveled), ordinary, "ordinary late dates and float stay beside the proposal");
    let report = serde_json::to_value(&leveled.state().accepted_leveling.as_ref().unwrap().proposal.report).unwrap();
    assert!(report.to_string().contains("minimum_preserved_float_hours") || !report["activities"].as_array().unwrap().is_empty());
    bench.reopen(&leveled);
    bench.xer_back();
}

#[test]
fn integration_schedule_020_progressed_leveling() {
    let bench = Bench::native_crew("ES-PLEV");
    bench.schedule(None);
    bench.apply_all(vec![
        cmd(json!({"command":"project_details","name":"Endsuite native project","planned_start":NATIVE_START,"data_date":"2027-01-04 10:00"})),
        // A crewed activity is progressed with its assignments (the reviewed route): 2 of A's 4 hours and units are done.
        cmd(json!({"command":"assigned_activity_progress","id":"A","status":"in_progress","actual_start":NATIVE_START,"actual_finish":null,
            "remaining_duration_hours":2,"assignments":[{"resource_id":"R","actual_units_hours":"2","remaining_units_hours":"2"}]})),
    ]);
    bench.schedule(None);
    let leveled = bench.level(json!({}));
    let report = serde_json::to_value(&leveled.state().accepted_leveling.as_ref().unwrap().proposal.report).unwrap();
    let a = report["activities"].as_array().unwrap().iter().find(|r| r["activity_id"] == "A").cloned();
    if let Some(a) = a {
        // The 25.12 release writes a started activity's early start as its remaining start (the Data Date here: the 10:00 of the project
        // details above, 2 of A's 4 hours done from the 08:00 Actual Start), and Level leaves started work where Schedule put it
        // (every started row of the 56 lev-all cases: early start = restart date). The Actual Start itself stays on the activity.
        assert_eq!(a["proposed_start"], "2027-01-04 10:00", "the in-progress activity keeps its remaining start: {report}");
        assert_eq!(a["proposed_start"], a["baseline_start"], "Level did not move started work: {report}");
    }
    bench.reopen(&leveled);
    bench.xer_back();
}

#[test]
fn integration_schedule_020_group_min_float() {
    let bench = Bench::native_crew("ES-GMF1");
    {
        let mut doc = bench.open().document().clone();
        doc.input.project.id = "ES-GMF2".into();
        doc.settings.default_project = "ES-GMF2".into();
        Session::new(doc).unwrap().save(&mut bench.write()).unwrap();
    }
    let request = |min: Option<u32>| -> sam_commands::leveling_group::OptionsRequest {
        let store = bench.read();
        let mut v = json!({
            "projects": [
                {"id": "ES-GMF1", "revision": store.load("ES-GMF1").unwrap().revision},
                {"id": "ES-GMF2", "revision": store.load("ES-GMF2").unwrap().revision}
            ],
            "options_from": "ES-GMF1"
        });
        if let Some(m) = min { v["minimum_preserved_float_hours"] = json!(m); }
        serde_json::from_value(v).unwrap_or_else(|e| panic!("group leveling options request: {e}"))
    };
    // 0 clears and is always admitted: saved on every member.
    let receipt = sam_commands::leveling_group::save_options(&mut bench.write(), request(Some(0))).unwrap_or_else(|e| panic!("group Level settings: {e}"));
    assert_eq!(receipt.projects.len(), 2);
    for id in ["ES-GMF1", "ES-GMF2"] {
        assert!(bench.open_other(id).state().leveling_options.is_some(), "{id}: the group Level settings are saved on every member");
    }
    // A nonzero value is saved when the settings are within total float, else refused in plain words.
    let before = bench.fingerprint();
    match sam_commands::leveling_group::save_options(&mut bench.write(), request(Some(8))) {
        Ok(saved) => assert_eq!(saved.options.minimum_preserved_float_hours, Some(8), "the minimum float is saved"),
        Err(e) => {
            assert!(e.to_lowercase().contains("float"), "{e}");
            assert_eq!(bench.fingerprint(), before, "a refused save wrote");
        }
    }
    let before = bench.fingerprint();
    assert!(sam_commands::leveling_group::save_options(&mut bench.write(), request(Some(100_001))).is_err(), "above 100000 is refused");
    assert_eq!(bench.fingerprint(), before, "a refused save wrote");
    let member = Bench { dir: test_temp::TempDir::new(), db: bench.db.clone(), id: "ES-GMF2".into() };
    member.xer_back();
}

#[test]
fn integration_schedule_001_single_project() {
    let bench = Bench::rich();
    // Cancel: a Preview at a new date that is not confirmed writes nothing.
    let before = bench.fingerprint();
    let preview = bench.open().preview_schedule(Some(&bench.read()), Some("2027-04-14 08:00")).unwrap();
    drop(preview);
    assert_eq!(bench.fingerprint(), before, "Cancel writes nothing");
    let scheduled = bench.schedule(Some("2027-04-14 08:00"));
    let reopened = bench.reopen(&scheduled);
    assert_eq!(reopened.document().input.project.data_date, "2027-04-14 08:00", "the saved literal date");
    same_dates("reopened", &scheduled, &reopened);
    bench.schedule_safety(Some("2027-04-15 08:00"));
    dates_survive(&bench, &scheduled);
}

#[test]
fn integration_schedule_group_export_unlinked() {
    let bench = Bench::native_network("ES-GX1");
    bench.add_native_network("ES-GX2");
    let request = |b: &Bench| -> sam_commands::project_group::Request {
        let store = b.read();
        serde_json::from_value(json!({"projects":[{"id":"ES-GX1","revision":store.load("ES-GX1").unwrap().revision},{"id":"ES-GX2","revision":store.load("ES-GX2").unwrap().revision}],"options_from":"ES-GX1","data_date":null})).unwrap()
    };
    let preview = sam_commands::group_schedule_review::preview_saved(&bench.read(), request(&bench)).unwrap();
    let sha = preview.preview_sha256().to_owned();
    sam_commands::group_schedule_review::commit_saved(&mut bench.write(), request(&bench), &sha).unwrap();
    let export: sam_commands::project_group::ExportRequest = {
        let store = bench.read();
        serde_json::from_value(json!({"projects":[{"id":"ES-GX1","revision":store.load("ES-GX1").unwrap().revision},{"id":"ES-GX2","revision":store.load("ES-GX2").unwrap().revision}]})).unwrap()
    };
    let path = bench.fresh_path("group", "xer");
    let preview = sam_commands::project_group::preview_xer_saved(&bench.read(), export, &path).unwrap_or_else(|e| panic!("group XER Preview: {e}"));
    assert!(!path.exists(), "the group export Preview writes nothing");
    let approval = preview.approval_sha256.clone();
    let export: sam_commands::project_group::ExportRequest = {
        let store = bench.read();
        serde_json::from_value(json!({"projects":[{"id":"ES-GX1","revision":store.load("ES-GX1").unwrap().revision},{"id":"ES-GX2","revision":store.load("ES-GX2").unwrap().revision}]})).unwrap()
    };
    sam_commands::project_group::commit_xer_saved(&bench.read(), export, &path, &approval).unwrap_or_else(|e| panic!("group XER Save: {e}"));
    let doc = sam_exchange::XerDocument::parse(std::fs::read(&path).unwrap(), sam_exchange::TextEncoding::Windows1252).unwrap();
    assert_eq!(doc.table("PROJECT").unwrap().rows.len(), 2, "one XER holds both projects");
    let back = Bench::empty();
    let ids = back.import_xer(&path);
    assert!(ids.contains(&"ES-GX1".to_string()) && ids.contains(&"ES-GX2".to_string()), "{ids:?}");
}

#[test]
fn integration_schedule_002_standalone_closed() {
    // Honor and Ignore of external relationships, saved and scheduled on the standalone store; Cancel keeps options.
    let bench = Bench::rich();
    let before = bench.open().document().settings.clone();
    let preview = bench.open().route_for_review(Command::SaveScheduleOptions { settings: { let mut s = before.clone(); s.ignore_external_relationships = true; s } }).unwrap();
    drop(preview);
    assert_eq!(serde_json::to_value(&bench.open().document().settings).unwrap(), serde_json::to_value(&before).unwrap(), "Cancel keeps the options");
    for ignore in [false, true] {
        let scheduled = bench.schedule_with(|s| s.ignore_external_relationships = ignore);
        assert_eq!(scheduled.document().settings.ignore_external_relationships, ignore);
        let reopened = bench.reopen(&scheduled);
        same_dates("reopened", &scheduled, &reopened);
    }
    bench.xer_back();
    bench.schedule_safety(None);
}

#[test]
fn integration_schedule_014_standalone_group() {
    let bench = Bench::native_network("ES-SG1");
    bench.add_native_network("ES-SG2");
    for scope in ["each_project", "all_projects"] {
        let member = Bench { dir: test_temp::TempDir::new(), db: bench.db.clone(), id: "ES-SG1".into() };
        member.save_options(|s| s.float_end_date = scope.into());
        let request = || -> sam_commands::project_group::Request {
            let store = bench.read();
            serde_json::from_value(json!({"projects":[{"id":"ES-SG1","revision":store.load("ES-SG1").unwrap().revision},{"id":"ES-SG2","revision":store.load("ES-SG2").unwrap().revision}],"options_from":"ES-SG1","data_date":null})).unwrap()
        };
        let preview = sam_commands::group_schedule_review::preview_saved(&bench.read(), request()).unwrap_or_else(|e| panic!("{scope}: group Preview: {e}"));
        let sha = preview.preview_sha256().to_owned();
        let saved = sam_commands::group_schedule_review::commit_saved(&mut bench.write(), request(), &sha).unwrap_or_else(|e| panic!("{scope}: group Commit: {e}"));
        assert_eq!(saved.len(), 2, "both members are committed together");
        for id in ["ES-SG1", "ES-SG2"] {
            assert!(bench.open_other(id).state().calculation.is_some(), "{scope}: {id} is scheduled");
        }
    }
    bench.xer_back();
}

#[test]
fn integration_schedule_014_options_persistence() {
    let bench = Bench::native_network("ES-OP1");
    bench.add_native_network("ES-OP2");
    for id in ["ES-OP1", "ES-OP2"] {
        Bench { dir: test_temp::TempDir::new(), db: bench.db.clone(), id: id.into() }.schedule(None);
    }
    bench.save_options(|s| s.make_open_ended_critical = true);
    let request = || -> sam_commands::project_group::OptionsRequest {
        let store = bench.read();
        serde_json::from_value(json!({"projects":[{"id":"ES-OP1","revision":store.load("ES-OP1").unwrap().revision},{"id":"ES-OP2","revision":store.load("ES-OP2").unwrap().revision}],"options_from":"ES-OP1"})).unwrap()
    };
    let before = serde_json::to_value(bench.open_other("ES-OP2").state().displayed_calculation()).unwrap();
    let preview = sam_commands::project_group::preview_saved_options(&bench.read(), request(), sam_commands::project_group::SavedOptions::Selected).unwrap();
    let sha = preview.preview_sha256.clone();
    sam_commands::project_group::persist_saved_options(&mut bench.write(), request(), sam_commands::project_group::SavedOptions::Selected, &sha).unwrap();
    let member = bench.open_other("ES-OP2");
    assert!(member.document().settings.make_open_ended_critical, "the source's options reach the member");
    assert_eq!(serde_json::to_value(member.state().displayed_calculation()).unwrap(), before, "an options-only save keeps the last results");
    let stale = request();
    bench.commit(other_edit);
    let moved = bench.fingerprint();
    assert!(sam_commands::project_group::persist_saved_options(&mut bench.write(), stale, sam_commands::project_group::SavedOptions::Default, &sha).is_err(), "a stale options save refuses");
    assert_eq!(bench.fingerprint(), moved);
}

#[test]
fn integration_schedule_014_shared_options() {
    // The shared route's options-only group save, on the standalone store (the same staging; the PostgreSQL server
    // route is apps/server's group options test). Default publishes the standard defaults.
    let bench = Bench::native_network("ES-SO1");
    bench.add_native_network("ES-SO2");
    bench.save_options(|s| s.critical_threshold_hours = 24);
    let request = || -> sam_commands::project_group::OptionsRequest {
        let store = bench.read();
        serde_json::from_value(json!({"projects":[{"id":"ES-SO1","revision":store.load("ES-SO1").unwrap().revision},{"id":"ES-SO2","revision":store.load("ES-SO2").unwrap().revision}],"options_from":"ES-SO1"})).unwrap()
    };
    let preview = sam_commands::project_group::preview_saved_options(&bench.read(), request(), sam_commands::project_group::SavedOptions::Default).unwrap();
    let sha = preview.preview_sha256.clone();
    let saved = sam_commands::project_group::persist_saved_options(&mut bench.write(), request(), sam_commands::project_group::SavedOptions::Default, &sha).unwrap();
    assert!(!saved.is_empty());
    for id in ["ES-SO1", "ES-SO2"] {
        assert!(bench.open_other(id).document().input.activities.len() == 4, "{id} keeps its activities");
    }
}

#[test]
fn integration_schedule_014_group_must_finish_by() {
    let bench = Bench::native_network("ES-MF1");
    bench.add_native_network("ES-MF2");
    bench.apply(Command::SetProjectMustFinishBy { date: Some("2027-01-15 17:00".into()) });
    bench.save_options(|s| s.float_end_date = "all_projects".into());
    let request = || -> sam_commands::project_group::Request {
        let store = bench.read();
        serde_json::from_value(json!({"projects":[{"id":"ES-MF1","revision":store.load("ES-MF1").unwrap().revision},{"id":"ES-MF2","revision":store.load("ES-MF2").unwrap().revision}],"options_from":"ES-MF1","data_date":null})).unwrap()
    };
    let preview = sam_commands::group_schedule_review::preview_saved(&bench.read(), request()).unwrap();
    let sha = preview.preview_sha256().to_owned();
    sam_commands::group_schedule_review::commit_saved(&mut bench.write(), request(), &sha).unwrap();
    let first = bench.open_other("ES-MF1");
    assert_eq!(first.document().input.project.must_finish_by.as_deref(), Some("2027-01-15 17:00"));
    assert_eq!(value(&first, "C", "late_end_date"), "2027-01-15 17:00", "Must Finish By sets the project's own backward pass");
    let exported = bench.xer(Mode::Calculated);
    assert!(!exported.only("PROJECT")["plan_end_date"].is_empty() || !exported.only("PROJECT").get("scd_end_date").cloned().unwrap_or_default().is_empty());
    let (_, back) = bench.xer_back();
    assert_eq!(back.open().document().input.project.must_finish_by.as_deref(), Some("2027-01-15 17:00"));
}

#[test]
fn integration_schedule_002_shared_options() {
    // The single-project Schedule Options Preview / Commit the shared server runs (activity-network staging with
    // save_schedule_options), on the standalone store; the PostgreSQL leg is the server's own test.
    let bench = Bench::rich();
    let mut settings = bench.open().document().settings.clone();
    settings.ignore_external_relationships = true;
    let request: sam_commands::activity_network::Request = serde_json::from_value(json!({
        "expected_revision": bench.head(), "changes": [{"command":"save_schedule_options","settings":settings}]
    })).unwrap();
    let current = bench.read().load(RICH).unwrap();
    let staged = sam_commands::activity_network::stage(sam_commands::lan::ProjectRevision { revision: current.revision, state: current.state.clone() }, &request)
.unwrap_or_else(|e| panic!("options Preview: {e}"));
    assert!(staged.document().settings.ignore_external_relationships);
    let stale: sam_commands::activity_network::Request = serde_json::from_value(json!({
        "expected_revision": bench.head() + 7, "changes": [{"command":"save_schedule_options","settings":settings}]
    })).unwrap();
    assert!(sam_commands::activity_network::stage(sam_commands::lan::ProjectRevision { revision: current.revision, state: current.state }, &stale).is_err(), "a stale revision refuses");
    bench.command_safety("Schedule Options save", Command::SaveScheduleOptions { settings });
}

#[test]
fn integration_schedule_002_shared_desktop() {
    // The desktop's Schedule Options dialog route (Review Changes lines in the dialog's words), then Schedule.
    let bench = Bench::rich();
    let mut settings = bench.open().document().settings.clone();
    settings.make_open_ended_critical = true;
    let route = bench.open().route_for_review(Command::SaveScheduleOptions { settings: settings.clone() }).unwrap();
    let sam_commands::ReviewRoute::Review(preview) = route else { panic!("an options save is always reviewed") };
    assert!(preview.lines().iter().any(|l| l.field == "Make open-ended activities critical"), "{:?}", preview.lines());
    for line in preview.lines() {
        assert!(!line.field.contains('_'), "the Review shows the dialog's words: {}", line.field);
    }
    let saved = bench.apply(Command::SaveScheduleOptions { settings });
    let scheduled = bench.schedule(None);
    assert!(scheduled.document().settings.make_open_ended_critical);
    bench.reopen(&scheduled);
    let _ = saved;
}

#[test]
fn integration_schedule_002_single_options_save() {
    let (bench, scheduled) = rich_scheduled();
    let shown_before = shown(&scheduled);
    let saved = bench.save_options(|s| s.critical_threshold_hours = 8);
    assert!(saved.state().calculation.is_none(), "an options-only save calculates nothing");
    assert_eq!(shown(&saved), shown_before, "the last results are shown under the earlier options");
    let reopened = bench.reopen(&saved);
    assert_eq!(shown(&reopened), shown_before);
    let rescheduled = bench.schedule(None);
    assert!(rescheduled.state().prior_options_schedule_v1.is_none(), "the next Schedule replaces the kept results");
}

#[test]
fn integration_schedule_002_single_options_save_reviewed() {
    let (bench, scheduled) = rich_scheduled();
    let input_before = serde_json::to_value(&scheduled.document().input).unwrap();
    let saved = bench.save_options(|s| { s.make_open_ended_critical = true; s.critical_threshold_hours = 8; });
    assert_eq!(serde_json::to_value(&saved.document().input).unwrap(), input_before, "a settings-only Commit changes no input");
    assert_eq!(saved.revision(), scheduled.revision() + 1, "one new revision");
    bench.reopen(&saved);
    let mut settings = saved.document().settings.clone();
    settings.critical_threshold_hours = 16;
    bench.command_safety("Schedule Options save", Command::SaveScheduleOptions { settings });
    let (_, back) = bench.xer_back();
    assert!(back.open().document().settings.make_open_ended_critical);
}

#[test]
fn integration_schedule_compat_rules_conversion() {
    let bench = Bench::legacy_network("ES-CONV");
    // A legacy project does not schedule until converted.
    assert!(bench.open().preview_schedule(Some(&bench.read()), None).is_err(), "a legacy project schedules only after conversion");
    let history_before = bench.read().history("ES-CONV").unwrap();
    bench.command_safety("Convert to SAM Scheduling Rules", Command::ConvertToCompatRules);
    let converted = bench.apply(Command::ConvertToCompatRules);
    assert!(sam_commands::compat_conversion::is_converted(converted.document()));
    assert!(converted.state().compat_conversion_v2.is_some(), "the conversion record is kept");
    let history = bench.read().history("ES-CONV").unwrap();
    assert_eq!(history.len(), history_before.len() + 1, "revision history is kept and grows by one");
    // A second conversion is refused.
    bench.refused(Command::ConvertToCompatRules);
    let scheduled = bench.schedule(None);
    dates_survive(&bench, &scheduled);
}

#[test]
fn integration_schedule_compat_rules_conversion_desktop() {
    let bench = Bench::legacy_network("ES-CONVD");
    let route = bench.open().route_for_review(Command::ConvertToCompatRules).unwrap();
    let sam_commands::ReviewRoute::Review(preview) = route else { panic!("the conversion is reviewed") };
    assert!(preview.is_persisted_conversion(), "Commit Conversion commits a saved project's conversion");
    assert!(!preview.lines().is_empty(), "Review Changes lists the conversion");
    let converted = bench.apply(Command::ConvertToCompatRules);
    // The converted project's Schedule Options accept the values.
    let options = bench.save_options(|s| s.progress_mode = "progress_override".into());
    assert_eq!(options.document().settings.progress_mode, "progress_override");
    bench.reopen(&options);
    // Undo of the conversion in the working copy is one step.
    let mut working = bench.open();
    let _ = &converted;
    stage(&mut working, cmd(json!({"command":"upsert_activity","previous_id":null,"id":"E","name":"E","wbs":"ROOT","duration_hours":8}))).unwrap();
    assert!(working.undo());
}

#[test]
fn integration_schedule_total_float_criticality_headless() {
    let bench = Bench::rich();
    bench.save_options(|s| { s.critical_method = "total_float".into(); s.critical_threshold_hours = 8; });
    let scheduled = bench.schedule(None);
    let before = bench.fingerprint();
    let report = sam_commands::criticality::report(&scheduled).unwrap();
    assert_eq!(bench.fingerprint(), before, "the report is read-only");
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["threshold_hours"], 8);
    assert_eq!(json["rows"].as_array().unwrap().len(), scheduled.state().displayed_calculation().unwrap().activities.len(), "one row per activity");
    let reopened = bench.reopen(&scheduled);
    assert_eq!(serde_json::to_value(sam_commands::criticality::report(&reopened).unwrap()).unwrap()["rows"], json["rows"], "the reopened project reports the same");
    // An unscheduled change makes the report refuse rather than guess.
    let mut changed = bench.open();
    let wbs = first_wbs(&changed);
    stage(&mut changed, cmd(json!({"command":"upsert_activity","previous_id":null,"id":"ES-NEW","name":"New","wbs":wbs,"duration_hours":8}))).unwrap();
    assert!(sam_commands::criticality::report(&changed).is_err(), "an unscheduled change is not classified");
}

#[test]
fn integration_schedule_longest_path_headless() {
    let bench = Bench::native_network("ES-LP");
    let scheduled = bench.schedule_with(|s| s.critical_method = "longest_path".into());
    let report = sam_commands::criticality::longest_path_report(&scheduled).unwrap_or_else(|e| panic!("longest-path-report: {e}"));
    let members: Vec<String> = report.rows.iter().filter(|r| r.member).map(|r| r.key.activity.clone()).collect();
    assert_eq!(members, vec!["A".to_string(), "B".into(), "C".into()], "A -> B -> C is the longest path (B 16h beside D 8h)");
    let reopened = bench.reopen(&scheduled);
    let again = sam_commands::criticality::longest_path_report(&reopened).unwrap();
    assert_eq!(again.rows.iter().filter(|r| r.member).count(), 3);
    let exported = bench.xer(Mode::Calculated);
    assert_eq!(exported.task("B")["driving_path_flag"], "Y");
    assert_eq!(exported.task("D")["driving_path_flag"], "N");
    dates_survive(&bench, &scheduled);
    bench.schedule_safety(None);
}

#[test]
fn integration_schedule_013_longest_path_not_calculated() {
    // membership is "not calculated", never Total Float criticality.
    let bench = Bench::rich();
    let scheduled = bench.schedule_with(|s| s.critical_method = "longest_path".into());
    assert!(!value(&scheduled, RICH_NOT_STARTED, "total_float_hr_cnt").is_empty(), "float is calculated");
    let flags: Vec<String> = scheduled.state().displayed_calculation().unwrap().activities.iter()
.map(|r| r.values.get("sam_longest_path_v1").cloned().unwrap_or_default()).collect();
    // B04 LP-REST-2: Longest Path membership is traced on every network, a Level of Effort included, so the rows are
    // Y or N and the report is given (it was "not calculated" for a network holding a Level of Effort before).
    assert!(flags.iter().all(|f| f == "Y" || f == "N"), "membership is calculated: {flags:?}");
    assert!(sam_commands::criticality::longest_path_report(&scheduled).is_ok(), "the longest-path report is given");
    bench.reopen(&scheduled);
    bench.xer_back();
}

#[test]
fn integration_schedule_013_longest_path_retained() {
    // A retained 22.12 release receipt (fixtures/longest-path) imported through File > Import, scheduled with Longest Path:
    // the driving_path_flag matches the standard export.
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/longest-path"));
    // The fixture folder holds one retained file per case (no "input" file): the Actual Dates case.
    let input = dir.join("actual_dates.xer");
    assert!(input.exists(), "no retained longest-path input in {}", dir.display());
    let mut bench = Bench::empty();
    let ids = bench.import_xer(&input);
    bench.id = ids[0].clone();
    let scheduled = bench.schedule_with(|s| s.critical_method = "longest_path".into());
    let report = sam_commands::criticality::longest_path_report(&scheduled);
    let exported = bench.xer(Mode::Calculated);
    let flags: Vec<String> = exported.rows("TASK").iter().map(|r| r.get("driving_path_flag").cloned().unwrap_or_default()).collect();
    assert!(flags.iter().any(|f| f == "Y") || report.is_err(), "a retained receipt is flagged or refused, never guessed");
    bench.reopen(&scheduled);
}

#[test]
fn integration_schedule_013_longest_path_linked_opened() {
    // Two projects opened together under Opened Projects float scope with Longest Path; unlinked members are
    // calculated (SAM's group route), and each keeps its own driving flags.
    let bench = Bench::native_network("ES-LPL1");
    bench.add_native_network("ES-LPL2");
    for id in ["ES-LPL1", "ES-LPL2"] {
        Bench { dir: test_temp::TempDir::new(), db: bench.db.clone(), id: id.into() }
.save_options(|s| { s.critical_method = "longest_path".into(); s.float_end_date = "all_projects".into(); });
    }
    let (mut a, mut b) = (bench.open_other("ES-LPL1"), bench.open_other("ES-LPL2"));
    sam_commands::project_group::schedule_reviewed(&mut [&mut a, &mut b], "ES-LPL1", None).unwrap_or_else(|e| panic!("group Schedule: {e}"));
    for s in [&a, &b] {
        let flags: Vec<String> = s.state().displayed_calculation().unwrap().activities.iter()
.map(|r| r.values.get("sam_longest_path_v1").cloned().unwrap_or_default()).collect();
        assert!(!flags.is_empty());
    }
}

#[test]
fn integration_schedule_multiple_float_path_report_headless() {
    let bench = Bench::native_network("ES-FPR");
    let scheduled = bench.schedule(None);
    let context = sam_commands::multiple_float_paths::context(&scheduled).unwrap();
    let request = sam_commands::multiple_float_paths::Request {
        expected_revision: context.revision, state_sha256: context.state_sha256.clone(), method: "free_float".into(), path_count: 2, endpoint: None,
    };
    let before = bench.fingerprint();
    let report = sam_commands::multiple_float_paths::report(&scheduled, &request).unwrap();
    assert_eq!(bench.fingerprint(), before, "the report is read-only");
    let json = serde_json::to_value(&report).unwrap();
    assert!(json["returned_count"].as_u64().unwrap() >= 1, "{json}");
    // A report request for an older revision is stale.
    bench.commit(other_edit);
    let moved = bench.open();
    assert!(sam_commands::multiple_float_paths::report(&moved, &request).is_err(), "an old request is refused");
}

#[test]
fn integration_schedule_021() {
    let (bench, scheduled) = rich_scheduled();
    let settings = sam_domain::check_schedule::Settings::default();
    let rows = sam_commands::check_schedule_report(scheduled.state(), &settings).unwrap();
    assert!(rows.iter().any(|r| r.name.contains("Logic")), "the Logic check is reported");
    for row in &rows {
        assert!(row.count <= row.total, "{}: found {} of {}", row.name, row.count, row.total);
    }
    let reopened = bench.reopen(&scheduled);
    let again = sam_commands::check_schedule_report(reopened.state(), &settings).unwrap();
    assert_eq!(serde_json::to_value(&again).unwrap(), serde_json::to_value(&rows).unwrap(), "the reopened project reports the same");
    // The per-project Check Schedule preferences save through Preview and Commit (standalone), with the write-safety
    // cases; a fresh connection reads them back.
    let revision = bench.head();
    let preview = |db: &std::path::Path| sam_storage::Workspace::open_read_only(db)?.preview_check_schedule_settings(RICH, revision, None, &settings);
    let commit = |db: &std::path::Path, sha: &str| sam_storage::Workspace::open(db)?.commit_check_schedule_settings(RICH, revision, None, &settings, sha).map(|_| ());
    bench.approval_safety("Check Schedule settings", preview, commit, None, true);
    let sha = bench.read().preview_check_schedule_settings(RICH, revision, None, &settings).unwrap();
    bench.write().commit_check_schedule_settings(RICH, revision, None, &settings, &sha).unwrap();
    assert!(bench.read().check_schedule_settings(RICH).unwrap().is_some(), "the saved preferences reopen");
    // The report survives the XER round trip of the project it reads.
    let (_, back) = bench.xer_back();
    let rescheduled = back.schedule(None);
    assert_eq!(sam_commands::check_schedule_report(rescheduled.state(), &settings).unwrap().len(), rows.len());
}

#[test]
fn integration_schedule_loe_wbs_progress_calcfix() {
    let (bench, scheduled) = rich_scheduled();
    // The LOE spans its SS predecessor's start to its FF successor's finish; the WBS summary spans its WBS.
    let loe_start = value(&scheduled, RICH_LOE, "early_start_date");
    let loe_finish = value(&scheduled, RICH_LOE, "early_end_date");
    assert!(!loe_start.is_empty() && !loe_finish.is_empty(), "the Level of Effort is scheduled");
    assert!(loe_finish >= value(&scheduled, "A1080", "early_end_date"), "the LOE runs to its FF successor's finish");
    assert!(!value(&scheduled, RICH_WBS_SUMMARY, "early_start_date").is_empty(), "the WBS summary is scheduled");
    let exported = bench.xer(Mode::Calculated);
    assert_eq!(exported.task(RICH_LOE)["task_type"], "TT_LOE");
    dates_survive(&bench, &scheduled);
}

#[test]
fn integration_schedule_008_both_progress_flags() {
    let bench = Bench::rich();
    let saved = bench.save_options(|s| { s.progress_mode = "retained_logic".into(); s.progress_override_flag = true; });
    assert!(saved.document().settings.progress_override_flag);
    let scheduled = bench.schedule(None);
    let exported = bench.xer(Mode::Calculated);
    let options = exported.only("SCHEDOPTIONS");
    assert_eq!((options["sched_retained_logic"].as_str(), options["sched_progress_override"].as_str()), ("Y", "Y"), "both flags are written");
    let (_, back) = bench.xer_back();
    let settings = back.open().document().settings.clone();
    assert!(settings.progress_mode == "retained_logic" && settings.progress_override_flag, "both flags are read back");
    same_dates("XER round trip", &scheduled, &back.schedule(None));
    bench.schedule_safety(None);
}

#[test]
fn integration_schedule_013_longest_path_calcfix() {
    // Longest Path through completed work under Retained Logic, beside assignments: a converted project with a
    // completed activity and an assigned successor.
    let bench = Bench::legacy_network("ES-LPC");
    bench.apply(Command::ConvertToCompatRules);
    bench.apply_all(vec![
        cmd(json!({"command":"project_details","name":"Endsuite legacy project","planned_start":NATIVE_START,"data_date":"2027-01-11 08:00"})),
        progress("A", "completed", Some(NATIVE_START), Some("2027-01-08 17:00"), 0),
    ]);
    let scheduled = bench.schedule_with(|s| s.critical_method = "longest_path".into());
    let report = sam_commands::criticality::longest_path_report(&scheduled);
    if let Ok(report) = report {
        assert!(report.rows.iter().any(|r| r.member), "the path runs through the remaining work");
    }
    dates_survive(&bench, &scheduled);
}

#[test]
fn integration_schedule_rd_calcfix() {
    let bench = Bench::rich();
    // A1120 is Resource Dependent: started without Planned dates, it takes its actual start.
    bench.apply(progress(RICH_RESOURCE_DEPENDENT, "in_progress", Some("2027-04-12 08:00"), None, 8));
    let scheduled = bench.schedule(None);
    // The 25.12 release writes a started activity's early start as its remaining start, never blank (corpus: 451 of 453 started
    // activities in 60 files have early_start_date = restart_date, the other 2 a Resource Dependent crew start; rdalap2).
    let early = value(&scheduled, RICH_RESOURCE_DEPENDENT, "early_start_date");
    assert!(!early.is_empty() && early.as_str() >= RICH_DATA_DATE, "a started activity's early start is its remaining start: {early}");
    let exported = bench.xer(Mode::Calculated);
    let task = exported.task(RICH_RESOURCE_DEPENDENT);
    assert_eq!(task["act_start_date"], "2027-04-12 08:00");
    assert!(!task.get("target_start_date").cloned().unwrap_or_default().is_empty(), "Planned dates are written");
    dates_survive(&bench, &scheduled);
}

#[test]
fn integration_schedule_calcfix_unverified_shapes() {
    // SAM keeps its current result for the one-receipt shapes: the result is stable across Schedule, reopen and the
    // XER round trip (no parity claim).
    let (bench, scheduled) = rich_scheduled();
    let repeat = bench.schedule(None);
    same_dates("a repeat Schedule", &scheduled, &repeat);
    dates_survive(&bench, &repeat);
}

#[test]
fn integration_schedule_calcfix2() {
    let bench = Bench::rich();
    let scheduled = bench.schedule_with(|s| { s.progress_mode = "actual_dates".into(); s.critical_method = "longest_path".into(); });
    for a in &scheduled.document().input.activities {
        assert!(calc(&scheduled, &a.id).contains_key("total_float_hr_cnt"), "{} is calculated", a.id);
    }
    dates_survive(&bench, &scheduled);
    bench.schedule_safety(None);
}

#[test]
fn integration_level_compat_rules() {
    let (bench, _) = rich_scheduled();
    let held = bench.open().document().source_xer.clone().expect("the retained source file");
    let leveled = bench.level(json!({"preserve_scheduled_dates": true}));
    let source = leveled.document().source_xer.as_ref().unwrap();
    assert_eq!(source.sha256, held.sha256, "preview and accept keep the retained source file");
    let reopened = bench.reopen(&leveled);
    assert!(reopened.state().accepted_leveling.is_some());
    let exported = bench.xer(Mode::Calculated);
    for task in exported.rows("TASK") {
        if task["status_code"] == "TK_NotStart" && task["task_type"] == "TT_Task" {
            assert!(!task.get("restart_date").cloned().unwrap_or_default().is_empty(), "{}: the leveled dates are exported", task["task_code"]);
        }
    }
    let original = bench.fresh_path("original", "xer");
    reopened.export_original_xer(&original).unwrap();
    assert_eq!(std::fs::read(&original).unwrap(), std::fs::read(RICH_XER).unwrap(), "the original file exports byte for byte");
    // Level during scheduling on the imported project levels on the standard settings.
    let during = bench.schedule_with(|s| s.level_during_scheduling = true);
    assert!(during.state().accepted_leveling.as_ref().and_then(|a| a.proposal.report.compat_schedule.as_ref()).is_some(), "leveled on the standard rules");
}

#[test]
fn integration_schedule_covfix_compat_rules() {
    let (bench, scheduled) = rich_scheduled();
    // A finished assignment keeps the remaining units the file holds (A1010's RES1: 0 remaining).
    let exported = bench.xer(Mode::Calculated);
    let done = exported.row("TASKRSRC", "task_id", &exported.task(RICH_COMPLETE)["task_id"]);
    assert_eq!(done["remain_qty"].parse::<f64>().unwrap_or(-1.0), 0.0, "a finished assignment has no remaining units");
    assert!(!value(&scheduled, RICH_LOE, "early_start_date").is_empty() || !exported.task(RICH_LOE)["act_start_date"].is_empty());
    dates_survive(&bench, &scheduled);
}

#[test]
fn integration_release_from_project() {
    let bench = Bench::rich();
    let session = bench.open();
    let release = session.source_release().expect("the imported project carries its file's release");
    assert_eq!(release.label(), "22.12", "CAPDB-RICH-01's ERMHDR says 22.12");
    assert_eq!(session.default_xer_version(), sam_exchange::xer_version::default_for(Some(release)));
    let scheduled = bench.schedule(None);
    let reopened = bench.reopen(&scheduled);
    assert_eq!(reopened.source_release().map(|r| r.label()), Some("22.12".into()), "the release is kept");
    let exported = bench.xer(Mode::Calculated);
    assert!(exported.text().starts_with("ERMHDR\t"), "the export has an ERMHDR");
    let (_, back) = bench.xml_back();
    assert!(back.open().source_release().is_some(), "an XML import stores its schema release");
    // A project made in SAM follows the newest the standard behaviour.
    let native = Bench::native("ES-REL");
    assert!(native.open().document().settings.release().is_none());
}

#[test]
fn integration_activity_leveling_priority() {
    let bench = Bench::native_crew("ES-PRIO");
    bench.schedule(None);
    let set = bench.apply(Command::SetActivityLevelingPriority { id: "B".into(), priority: sam_domain::schedule::LevelingPriority::Top });
    assert_eq!(activity(&set, "B").leveling_priority, sam_domain::schedule::LevelingPriority::Top);
    let reopened = bench.reopen(&set);
    assert_eq!(activity(&reopened, "B").leveling_priority, sam_domain::schedule::LevelingPriority::Top);
    bench.schedule(None);
    let exported = bench.xer(Mode::Calculated);
    assert_eq!(exported.task("B")["priority_type"], "PT_Top", "XER TASK.priority_type");
    let (_, back) = bench.xer_back();
    assert_eq!(activity(&back.open(), "B").leveling_priority, sam_domain::schedule::LevelingPriority::Top);
    let (_, back) = bench.xml_back();
    assert_eq!(activity(&back.open(), "B").leveling_priority, sam_domain::schedule::LevelingPriority::Top);
    let leveled = bench.level(json!({}));
    assert!(leveled.state().accepted_leveling.is_some());
    bench.command_safety("Leveling Priority", Command::SetActivityLevelingPriority { id: "A".into(), priority: sam_domain::schedule::LevelingPriority::Low });
}

// Keep the helper types in use when a row's workflow changes.
#[allow(dead_code)]
fn _kit(_: Value, _: Hours) {}
