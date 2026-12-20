//! Update Progress against the 25.12 release's own captures: the fixture project (every
//! activity of one duration type: Fixed Duration & Units/Time, Fixed Duration & Units, Fixed Units, Fixed Units/Time)
//! is imported, Update Progress for all highlighted activities runs to 19 Apr 2027 08:00 through the reviewed
//! preview-network route, and the XER SAM writes back must hold the standard progress values: the Data Date, each activity's
//! status, actual dates, remaining duration and work, each assignment's actual and remaining units and cost, and each
//! expense's actual and remaining cost. The standard results are equal for all four duration types and both remaining-duration
//! choices on this input, so one expected set serves all four inputs. Update Progress must not save a calculation (
use sam_commands::{Session, activity_network, lan::ProjectRevision, xer_export::Mode};
use sam_exchange::{TextEncoding, XerDocument, project_import::ImportContext};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/updprog-compat").join(name)
}

fn context() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}

fn export(s: &Session, label: &str) -> XerDocument {
    let dir = std::env::temp_dir().join(format!("sam-updprog-compat-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{label}.xer"));
    let _ = std::fs::remove_file(&path);
    let date = s.document().input.project.data_date[..10].to_string();
    let preview = s.preview_xer_export(&path, &date, "USD", None, Mode::Calculated).unwrap_or_else(|e| panic!("export preview: {e}"));
    s.commit_xer_export(&path, &date, "USD", None, Mode::Calculated, &preview.approval_sha256).unwrap_or_else(|e| panic!("export: {e}"));
    XerDocument::parse(std::fs::read(&path).unwrap(), TextEncoding::Windows1252).unwrap()
}

type Rows = Vec<BTreeMap<String, String>>;
fn rows(x: &XerDocument, name: &str) -> Rows {
    x.table(name).map(|t| t.rows.iter().map(|r| t.fields.iter().cloned().zip(r.iter().cloned()).collect()).collect()).unwrap_or_default()
}
fn cell(r: &BTreeMap<String, String>, k: &str) -> String {
    r.get(k).cloned().unwrap_or_default()
}

fn same(a: &str, b: &str) -> bool {
    match (a.parse::<f64>(), b.parse::<f64>()) {
        (Ok(x), Ok(y)) => (x - y).abs() < 1e-6,
        _ => a == b,
    }
}

/// The values the fixture holds, keyed as expected.json keys them (task code; task code and resource; task code and cost name).
fn values(x: &XerDocument, expected: &Value) -> (BTreeMap<String, Vec<String>>, String) {
    let tasks: BTreeMap<String, String> = rows(x, "TASK").iter().map(|r| (cell(r, "task_id"), cell(r, "task_code"))).collect();
    let resources: BTreeMap<String, String> = rows(x, "RSRC").iter().map(|r| (cell(r, "rsrc_id"), cell(r, "rsrc_short_name"))).collect();
    let cols = |key: &str| -> Vec<String> { expected[key].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect() };
    let (task_cols, assignment_cols, expense_cols) = (cols("task_cols"), cols("assignment_cols"), cols("expense_cols"));
    let mut out = BTreeMap::new();
    for r in rows(x, "TASK") {
        out.insert(format!("task|{}", cell(&r, "task_code")), task_cols.iter().map(|c| cell(&r, c)).collect());
    }
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for r in rows(x, "TASKRSRC") {
        let k = format!("{}|{}", tasks[&cell(&r, "task_id")], resources.get(&cell(&r, "rsrc_id")).cloned().unwrap_or_default());
        let n = seen.entry(k.clone()).or_default();
        out.insert(format!("assignment|{k}#{n}"), assignment_cols.iter().map(|c| cell(&r, c)).collect());
        *n += 1;
    }
    for r in rows(x, "PROJCOST") {
        out.insert(format!("expense|{}|{}", tasks[&cell(&r, "task_id")], cell(&r, "cost_name")), expense_cols.iter().map(|c| cell(&r, c)).collect());
    }
    let date = rows(x, "PROJECT").first().map(|r| cell(r, "last_recalc_date")).unwrap_or_default();
    (out, date)
}

fn expected_map(side: &Value) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    for kind in ["task", "assignment", "expense"] {
        for (k, v) in side[kind].as_object().unwrap() {
            out.insert(format!("{kind}|{k}"), v.as_array().unwrap().iter().map(|c| c.as_str().unwrap().to_string()).collect());
        }
    }
    out
}

/// before the planned-date and calculated-export fixes, these remain). A new difference outside this list fails the test.
/// (progressops2,: all seven closed with the progressops captures; the list stays for the next one found.)
const KNOWN_DIFFERENCES: &[(&str, &str)] = &[];

/// SAM schedules after Update Progress (above), the standard row 61 export has no Schedule after it. The progress values the standard Schedule
/// changes are compared with the standard values after that Schedule (then-sched capture: the row 61 input, Update Progress to 19 Apr, then
/// Schedule; only the WBS Summary A1110 changes, re-derived from its members: 29-Mar to 13-Apr instead of the Data Date).
fn after_compat_schedule(want: &mut BTreeMap<String, Vec<String>>, expected: &Value) {
    let read = |file: &str| XerDocument::parse(std::fs::read(fixture("cases").join("then-sched").join(file)).unwrap(), TextEncoding::Windows1252).unwrap();
    let (post, _) = values(&read("compat-post.xer"), expected);
    let (scheduled, _) = values(&read("compat-postsched.xer"), expected);
    for (key, value) in scheduled {
        if post.get(&key) != Some(&value) && want.contains_key(&key) {
            want.insert(key, value);
        }
    }
}

/// Every difference from the standard values, as readable lines.
fn replay(duration_type: &str) -> (Vec<String>, usize) {
    let expected: Value = serde_json::from_slice(&std::fs::read(fixture("expected.json")).unwrap()).unwrap();
    let mut want = expected_map(&expected["post"]);
    after_compat_schedule(&mut want, &expected);
    replay_against(duration_type, &fixture(duration_type).join("input.xer"), false, &want, expected["post"]["data_date"].as_str().unwrap())
}

/// The same replay of `input` against the standard values `want` and the standard Data Date afterwards (the New Data Date Update Progress ran to);
/// `schedule_first` schedules the imported project before Update Progress, as the standard behaviour did in that capture.
fn replay_against(duration_type: &str, input: &std::path::Path, schedule_first: bool, want: &BTreeMap<String, Vec<String>>, want_date: &str) -> (Vec<String>, usize) {
    replay_command(duration_type, input, schedule_first, want, want_date, "update_progress")
}

/// `replay_against` for either command ("update_progress" or "apply_actuals"); the command runs to `want_date`.
fn replay_command(duration_type: &str, input: &std::path::Path, schedule_first: bool, want: &BTreeMap<String, Vec<String>>, want_date: &str, command: &str) -> (Vec<String>, usize) {
    let expected: Value = serde_json::from_slice(&std::fs::read(fixture("expected.json")).unwrap()).unwrap();
    let preview = sam_commands::preview_workspace_xer(input, TextEncoding::Windows1252, context())
.unwrap_or_else(|e| panic!("{duration_type}: import: {e}"))
.remove(0);
    let mut s = Session::new(preview.document).unwrap();
    if schedule_first {
        s.schedule().unwrap_or_else(|e| panic!("{duration_type}: schedule before Update Progress: {e}"));
    }
    let request = json!({"expected_revision": s.revision(), "changes": [if command == "apply_actuals" { json!({"command": command, "data_date": want_date}) } else { json!({"command": command, "data_date": want_date, "activity_ids": null}) }]});
    let revision = ProjectRevision { revision: s.revision(), state: s.state().clone() };
    let staged = activity_network::stage(revision, &serde_json::from_value(request).unwrap()).unwrap_or_else(|e| panic!("{duration_type}: {command}: {e}"));
    assert!(command == "apply_actuals" || schedule_first || staged.state().calculation.is_none(), "{duration_type}: Update Progress saves no calculation (the standard behaviour leaves the early and late dates as they were)");
    // The export of an imported project with assignments needs a calculation (it recalculates their quantities and costs), so the
    // project is scheduled after Update Progress, as a planner would; only the standard progress columns are compared.
    let mut staged = staged;
    staged.schedule().unwrap_or_else(|e| panic!("{duration_type}: schedule: {e}"));
    let (got, date) = values(&export(&staged, duration_type), &expected);
    let mut differences = vec![];
    let mut known_hits = std::collections::BTreeSet::new();
    if date != want_date {
        differences.push(format!("Data Date: The standard behaviour {want_date}, SAM {date}"));
    }
    for (key, want_values) in want {
        match got.get(key) {
            None => differences.push(format!("{key}: SAM writes no row")),
            Some(have) => {
                for (i, (w, g)) in want_values.iter().zip(have).enumerate() {
                    if !same(w, g) {
                        if let Some((prefix, _)) = KNOWN_DIFFERENCES.iter().find(|(prefix, _)| key.starts_with(prefix)) {
                            known_hits.insert(*prefix);
                            eprintln!("{duration_type}: known difference {key} value {i}: The standard behaviour {w:?}, SAM {g:?}");
                            continue;
                        }
                        differences.push(format!("{key} value {i}: The standard behaviour {w:?}, SAM {g:?}"));
                    }
                }
            }
        }
    }
    (differences, want.len())
}

#[test]
fn update_progress_gives_reference_progress_values_for_every_duration_type() {
    for duration_type in ["fdu", "fdut", "fu", "fut"] {
        let (differences, compared) = replay(duration_type);
        assert!(differences.is_empty(), "{duration_type}: {} of {compared} rows differ from the expected result:\n{}", differences.len(), differences.join("\n"));
    }
}

/// h2-batch-20261124-progressops-ref5): each folder under updprog-compat/cases holds the input and the standard export after Update Progress
/// (compat-post.xer); every progress value of every activity, assignment and expense in the standard export must be SAM's, as above.
/// - ms-before / ms-at / ms-after: the start milestone A1000 a plain Not Started milestone planned 29-Mar, 12-Apr (the Data Date) and
///   14-Apr: The standard behaviour leaves the one planned before the Data Date Not Started and finishes the others on their planned date.
/// - sched-N / sched-Y: row 61's input Scheduled first, Auto Compute Actuals N and Y on every activity: Update Progress completes the
///   Level of Effort A1100 (planned 12-Apr) and the WBS Summary A1110 (planned 29-Mar to 13-Apr) at their planned dates whatever the flag.
/// - rd2: the Resource Dependent A1120 with a second assignment, and A1130 (64 h, two assignments) across the new Data Date: finished
///   like a task (both assignments all actual) and started like a task (32 of 64 h left, each assignment's units by the same share);
///   compared after the standard Schedule (compat-postsched.xer), as SAM schedules.
/// An unscheduled variant without its own Schedule export takes the standard post-Schedule values where the standard Schedule changes them (`after_compat_schedule`).
const CAPTURED: &[(&str, bool, &str)] = &[
    ("ms-before", false, "compat-post.xer"), ("ms-at", false, "compat-post.xer"), ("ms-after", false, "compat-post.xer"),
    ("sched-N", true, "compat-post.xer"), ("sched-Y", true, "compat-post.xer"), ("rd2", false, "compat-postsched.xer"),
];

#[test]
fn update_progress_gives_reference_progress_values_on_the_captured_variants() {
    let expected: Value = serde_json::from_slice(&std::fs::read(fixture("expected.json")).unwrap()).unwrap();
    for (case, schedule_first, file) in CAPTURED {
        let folder = fixture("cases").join(case);
        let compat = XerDocument::parse(std::fs::read(folder.join(file)).unwrap(), TextEncoding::Windows1252).unwrap();
        let (mut want, want_date) = values(&compat, &expected);
        if !schedule_first && *file == "compat-post.xer" {
            after_compat_schedule(&mut want, &expected);
        }
        let (differences, compared) = replay_against(case, &folder.join("input.xer"), *schedule_first, &want, &want_date);
        assert!(differences.is_empty(), "{case}: {} of {compared} rows differ from the expected result:
{}", differences.len(), differences.join("
"));
    }
}

/// Data Date 28-Apr-27 08:00, every resource set to Auto Compute Actuals) is Scheduled (compat-sched.xer) and Update Progress runs to
/// 3-May-27 08:00 for all highlighted activities (compat-post.xer); "Based on activity duration type" and "Always recalculate" gave the
/// same export, so the -dt captures stand for both.
/// - rsn-dt: four In Progress activities, one per duration type, started 26-Apr with 40 of 80 h left (80 units, Front Loaded, the
///   Fixed Units/Time one Bell Shaped): 40 h left after the update (to the Planned Finish 7-May 17:00, not the early finish 4-May),
///   52 actual and 28 remaining units at 0.7 an hour (Bell Shaped: 40 and 40 at 1), priced 3120 and 1680; A1040 (Not Started, 8
///   units Back Loaded, planned 28-Apr) finished with a Remaining Units/Time of 0.325.
/// - rsq-hi-dt: the same with A1050 started 20-Apr (Planned Finish 3-May 17:00): 8 h left, 37.2 actual and 2.8 remaining at 0.35.
/// - rsp-hi-dt: shorter activities whose Planned Finish 28-Apr 17:00 has passed: all finished there with their Planned Units actual.
const CURVED: &[&str] = &["rsn-dt", "rsq-hi-dt", "rsp-hi-dt"];

#[test]
fn update_progress_gives_reference_values_on_curved_assignments() {
    let expected: Value = serde_json::from_slice(&std::fs::read(fixture("expected.json")).unwrap()).unwrap();
    let mut report = vec![];
    for case in CURVED {
        let folder = fixture("cases").join(case);
        let compat = XerDocument::parse(std::fs::read(folder.join("compat-post.xer")).unwrap(), TextEncoding::Windows1252).unwrap();
        let (want, want_date) = values(&compat, &expected);
        let (differences, compared) = replay_against(case, &folder.join("input.xer"), true, &want, &want_date);
        if !differences.is_empty() {
            report.push(format!("{case}: {} of {compared} rows differ from the expected result:\n{}", differences.len(), differences.join("\n")));
        }
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}

/// The values the standard Schedule gives the curved assignments before Update Progress (compat-sched.xer of the same cases) that SAM does not:
/// lengthens a Fixed Units or Fixed Units/Time activity's Remaining Duration to its remaining units over its Units/Time (rsn A1080
/// 50.28 h, A1030 71.32 h), which the export cannot do after the calculation (updprog NOTES, "Left"). Key prefix and value index.
/// (Updprog 3: none left; `duration_from_units` writes the lengthened Remaining Duration, A1080 50.28 h and A1030 71.32 h.)
const SCHEDULE_KNOWN: &[(&str, &str, usize)] = &[];

/// Updprog: The 25.12 release's Schedule of the same inputs before Update Progress (compat-sched.xer): a curved In Progress assignment's
/// units follow the curve over the actual start to the Remaining Duration's end (rsn: 16 of 56 h, 29.71 of 80 actual), and the
/// remaining side follows the duration type (Fixed Duration and Units 50.29 at 1.25714285714286, Fixed Duration and Units/Time 40 at
/// its 1, Fixed Units and Fixed Units/Time 50.29 and 71.31 at their 1); the costs stay as the file prices them (2400 and 2400).
#[test]
fn schedule_spreads_curved_units_as_compat_does() {
    let expected: Value = serde_json::from_slice(&std::fs::read(fixture("expected.json")).unwrap()).unwrap();
    let mut report = vec![];
    for case in CURVED {
        let folder = fixture("cases").join(case);
        let compat = XerDocument::parse(std::fs::read(folder.join("compat-sched.xer")).unwrap(), TextEncoding::Windows1252).unwrap();
        let (want, want_date) = values(&compat, &expected);
        let preview = sam_commands::preview_workspace_xer(&folder.join("input.xer"), TextEncoding::Windows1252, context())
.unwrap_or_else(|e| panic!("{case}: import: {e}"))
.remove(0);
        let mut s = Session::new(preview.document).unwrap();
        s.schedule().unwrap_or_else(|e| panic!("{case}: schedule: {e}"));
        let (got, date) = values(&export(&s, &format!("{case}-sched")), &expected);
        if date != want_date {
            report.push(format!("{case}: Data Date: The standard behaviour {want_date}, SAM {date}"));
        }
        for (key, want_values) in &want {
            let Some(have) = got.get(key) else {
                report.push(format!("{case}: {key}: SAM writes no row"));
                continue;
            };
            for (i, (w, g)) in want_values.iter().zip(have).enumerate() {
                if !same(w, g) && !SCHEDULE_KNOWN.iter().any(|(c, k, at)| c == case && key == k && *at == i) {
                    report.push(format!("{case}: {key} value {i}: The standard behaviour {w:?}, SAM {g:?}"));
                }
            }
        }
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}

#[test]
fn every_duration_type_has_its_fixture() {
    for case in CURVED {
        for file in ["input.xer", "compat-sched.xer", "compat-post.xer"] {
            assert!(fixture("cases").join(case).join(file).exists(), "{case} {file}");
        }
    }
    for duration_type in ["fdu", "fdut", "fu", "fut"] {
        assert!(fixture(duration_type).join("input.xer").exists(), "{duration_type}");
    }
    assert!(fixture("expected.json").exists());
    for (case, _, file) in CAPTURED {
        for file in ["input.xer", *file] {
            assert!(fixture("cases").join(case).join(file).exists(), "{case} {file}");
        }
    }
    for file in ["compat-post.xer", "compat-postsched.xer"] {
        assert!(fixture("cases").join("then-sched").join(file).exists(), "then-sched {file}");
    }
}

/// F49-1 (review2): the prices Update Progress holds come from a throwaway Schedule, so nothing of Schedule's reaches the
/// committed project: no calculation, no activity transition (the Level of Effort and WBS Summary activities stay as they
/// were, the standard behaviour leaves them to Schedule), no planned finishes, no leveling scenario, no notices, and only the activities the
/// plan lists change.
#[test]
fn update_progress_commits_none_of_schedules_side_effects() {
    let expected: Value = serde_json::from_slice(&std::fs::read(fixture("expected.json")).unwrap()).unwrap();
    let preview = sam_commands::preview_workspace_xer(&fixture("fu").join("input.xer"), TextEncoding::Windows1252, context()).unwrap().remove(0);
    let before = Session::new(preview.document).unwrap();
    let plan = sam_commands::update_progress::plan(before.state(), expected["new_data_date"].as_str().unwrap(), None).unwrap();
    let changed: Vec<&str> = plan.rows.iter().map(|r| r.activity_id.as_str()).collect();
    let request = json!({"expected_revision": before.revision(), "changes": [{"command": "update_progress", "data_date": expected["new_data_date"], "activity_ids": null}]});
    let revision = ProjectRevision { revision: before.revision(), state: before.state().clone() };
    let after = activity_network::stage(revision, &serde_json::from_value(request).unwrap()).unwrap();
    assert!(after.state().calculation.is_none());
    assert!(after.notices().is_empty(), "{:?}", after.notices());
    assert_eq!(json!(after.state().accepted_leveling), json!(before.state().accepted_leveling));
    assert_eq!(json!(after.state().prior_options_schedule_v1), json!(before.state().prior_options_schedule_v1));
    assert_eq!(after.document().activity_planned_finishes, before.document().activity_planned_finishes);
    for (b, a) in before.document().input.activities.iter().zip(&after.document().input.activities) {
        if !changed.contains(&b.id.as_str()) {
            assert_eq!(json!(a), json!(b), "activity {} is not in the plan, so Update Progress leaves it as it was", b.id);
        }
    }
}

/// Updprog 2: The 25.12 release's Update Progress on the
/// COV-RS-CURVES-02 input (Data Date 28-Apr-27 08:00, Scheduled first: compat-sched.xer; then Update Progress, highlighted, "based on duration
/// type": compat-post.xer), each case's own new Data Date (the export's last recalculation date).
/// - upp1: ahead of plan (Front Loaded Fixed Duration and Units, 16 h left, to 29-Apr 08:00): the Remaining Duration becomes the Planned
///   Finish less the Data Date (56, an increase); 31.2 actual and 48.8 remaining at 0.8714 (F = 24 / (24 + 56)).
/// - upp2-fu / -fut / -fdut / -front: a Not Started activity finished by Update Progress: Fixed Units, Fixed Units/Time and Fixed Duration
///   and Units/Time keep their Remaining Units/Time (1); Front Loaded Fixed Duration and Units gives 0.28.
/// - upp3: no curve (10 actual, 70 remaining of 80, 40 h left): 40 actual and 40 remaining, rate 1.75 kept, Remaining Duration = remaining
///   units over the rate (22.85, not the Planned Finish less the Data Date).
/// - upp4: Auto Compute Actuals off: Update Progress leaves the units as Schedule computed them; durations and dates move, costs repriced.
/// - upp5: Not Started and started by Update Progress: Remaining Duration 32 (Planned Finish - Data Date), 31.2 actual and 24.8 remaining.
const CURVED2: &[&str] = &["upp1", "upp2-fu", "upp2-fut", "upp2-fdut", "upp2-front", "upp3", "upp4", "upp5"];

#[test]
fn update_progress_gives_reference_values_on_the_probe2_cases() {
    let expected: Value = serde_json::from_slice(&std::fs::read(fixture("expected.json")).unwrap()).unwrap();
    let mut report = vec![];
    for case in CURVED2 {
        let folder = fixture("cases").join(case);
        let compat = XerDocument::parse(std::fs::read(folder.join("compat-post.xer")).unwrap(), TextEncoding::Windows1252).unwrap();
        let (want, want_date) = values(&compat, &expected);
        // The Remaining Duration the standard behaviour gives as remaining units over the Units/Time kept (upp3 A1020 22.85 h, upp4 A1080 50.28 h) is SAM's too
        // (`duration_from_units`, updprog3).
        let (differences, compared) = replay_against(case, &folder.join("input.xer"), true, &want, &want_date);
        if !differences.is_empty() {
            report.push(format!("{case}: {} of {compared} rows differ from the expected result:\n{}", differences.len(), differences.join("\n")));
        }
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}

/// Updprog 3: The 25.12 release's Tools > Apply Actuals on the same COV-RS-CURVES-02 input
/// (Scheduled first: compat-sched.xer; then Apply Actuals: compat-post.xer). The dialog's typed date (3-May-27) did not move the standard Data Date: the
/// export keeps 28-Apr-27 08:00 and evaluated the actuals there (actual start 26-Apr: 16 h done), so the case runs Apply Actuals to
/// 28-Apr-27 08:00. Remaining Duration = Planned Finish (7-May 17:00) less that Data Date, 64 h, for all four duration types (the early
/// finish would give 40 / 71.3 / 40 / 50.28); units act = target x the curve's share of 16 / (16 + 64): 20.8 and 59.2 at 0.925 (Front
/// Loaded), 3.2 and 76.8 at 1.2 (Bell Shaped); costs repriced. The same Planned Finish rule as Update Progress.
#[test]
fn apply_actuals_gives_reference_values_on_the_upcompat_case() {
    let expected: Value = serde_json::from_slice(&std::fs::read(fixture("expected.json")).unwrap()).unwrap();
    let folder = fixture("cases").join("upcompat");
    let compat = XerDocument::parse(std::fs::read(folder.join("compat-post.xer")).unwrap(), TextEncoding::Windows1252).unwrap();
    let (want, want_date) = values(&compat, &expected);
    assert_eq!(want_date, "2027-04-28 08:00", "The standard Data Date did not move");
    let (differences, compared) = replay_command("upcompat", &folder.join("input.xer"), true, &want, &want_date, "apply_actuals");
    assert!(differences.is_empty(), "upcompat: {} of {compared} rows differ from the expected result:
{}", differences.len(), differences.join("
"));
}

/// whose curve spreads its units (rsp-hi-dt A1030 12 h, not the 16 h it held; rsn-dt A1030 71.3167 h): the activity the Activities table
/// shows after Schedule, the saved project and the calculated export agree, and the early dates and float stay what the calculation
/// gave. Every In Progress Task Dependent activity of the three curved cases is compared with the reference's compat-sched.xer.
#[test]
fn schedule_carries_the_reference_remaining_duration_into_the_activity() {
    let expected: Value = serde_json::from_slice(&std::fs::read(fixture("expected.json")).unwrap()).unwrap();
    let (mut report, mut compared) = (vec![], 0);
    for case in CURVED {
        let folder = fixture("cases").join(case);
        let compat = XerDocument::parse(std::fs::read(folder.join("compat-sched.xer")).unwrap(), TextEncoding::Windows1252).unwrap();
        let preview = sam_commands::preview_workspace_xer(&folder.join("input.xer"), TextEncoding::Windows1252, context())
.unwrap_or_else(|e| panic!("{case}: import: {e}"))
.remove(0);
        let mut s = Session::new(preview.document).unwrap();
        s.schedule().unwrap_or_else(|e| panic!("{case}: schedule: {e}"));
        let shown = s.state().displayed_calculation().expect("Schedule's results are shown");
        for row in rows(&compat, "TASK").iter().filter(|r| cell(r, "status_code") == "TK_Active" && cell(r, "task_type") == "TT_Task") {
            let code = cell(row, "task_code");
            let activity = s.document().input.activities.iter().find(|a| a.id == code).unwrap_or_else(|| panic!("{case}: {code} is not in the project"));
            let want = (cell(row, "remain_drtn_hr_cnt").parse::<f64>().unwrap() * 60.0).round() as i64;
            let on_screen = i64::from(activity.remaining_duration_hours.unwrap_or(activity.duration_hours).minutes());
            let result = shown.activities.iter().find(|r| r.key.activity == code).and_then(|r| r.values.get("remain_drtn_hr_cnt")).map(|v| (v.parse::<f64>().unwrap() * 60.0).round() as i64);
            compared += 1;
            if on_screen != want || result != Some(want) {
                report.push(format!("{case} {code}: the reference holds {want} min, the Activities table {on_screen} min, Schedule's result {result:?}"));
            }
        }
        // The export reads that value: the same Remaining Duration in the calculated XER, beside the early dates the calculation gave.
        let (got, _) = values(&export(&s, &format!("{case}-carried")), &expected);
        let (want, _) = values(&compat, &expected);
        for (key, want_values) in want.iter().filter(|(k, _)| k.starts_with("task|")) {
            if let Some(have) = got.get(key)
                && want_values.iter().zip(have).any(|(w, g)| !same(w, g))
            {
                report.push(format!("{case}: {key}: reference {want_values:?}, SAM {have:?}"));
            }
        }
    }
    assert!(compared >= 8, "only {compared} activities were compared");
    assert!(report.is_empty(), "{}", report.join("\n"));
}

#[test]
fn curved_xml_keeps_the_first_finish_and_does_not_spread_remaining_units_twice() {
    let preview = sam_commands::preview_workspace_xer(&fixture("cases/upp1/input.xer"), TextEncoding::Windows1252, context()).unwrap().remove(0);
    let mut session = Session::new(preview.document).unwrap();
    session.schedule().unwrap();
    let xml = session.export_xml_bytes().unwrap().bytes;
    let text = std::str::from_utf8(&xml).unwrap();
    let activity = text.split("<Activity>").skip(1).map(|a| a.split("</Activity>").next().unwrap())
.find(|a| a.contains("<Id>A1030</Id>")).unwrap();
    assert!(activity.contains("<RemainingEarlyFinishDate>2027-05-04T17:00:00</RemainingEarlyFinishDate>"));
    let imported = sam_exchange::xml_import::preview(xml, context()).unwrap();
    let mut reopened = Session::new(imported.document).unwrap();
    reopened.schedule().unwrap();
    let task = reopened.document().input.activities.iter().find(|a| a.id == "A1030").unwrap();
    assert_eq!(task.remaining_duration_hours.unwrap().minutes(), 4279);
}
