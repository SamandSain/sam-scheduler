//! Apply Actuals against the 25.12 release's recapture (opdiffaa-ref3: od-aa-same-N and od-aa-same-Y, "Use the same new data
//! at one duration type; the Y case sets Auto Compute Actuals on every activity in the file, the N case leaves it off. progresses
//! the tasks whatever the flag says; with it on it also completes the due milestone A1000 and, at their planned (target) dates, the
//! Level of Effort A1100 (12-Apr 08:00 to 12-Apr 08:00) and the WBS Summary A1110 (29-Mar 08:00 to 13-Apr 17:00), although a member
use sam_commands::{Session, activity_network, lan::ProjectRevision};
use sam_exchange::{TextEncoding, project_import::ImportContext};
use serde_json::json;
use std::path::PathBuf;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/updprog-compat").join(name)
}

fn context() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}

/// The fixture file with every TASK row's auto_compute_act_flag set to `flag`, written beside the fixtures' scratch folder.
fn with_flag(flag: &str) -> PathBuf {
    let bytes = std::fs::read(fixture("fu").join("input.xer")).unwrap();
    let text: String = bytes.iter().map(|b| char::from(*b)).collect();
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let (mut table, mut column) = (String::new(), None);
    let mut lines = vec![];
    for line in text.split(eol) {
        let mut cells: Vec<String> = line.split('\t').map(str::to_owned).collect();
        match cells[0].as_str() {
            "%T" => table = cells.get(1).cloned().unwrap_or_default(),
            "%F" if table == "TASK" => column = cells.iter().position(|c| c == "auto_compute_act_flag"),
            "%R" if table == "TASK" => {
                if let Some(at) = column {
                    cells[at] = flag.to_owned();
                }
            }
            _ => {}
        }
        lines.push(cells.join("\t"));
    }
    let out: Vec<u8> = lines.join(eol).chars().map(|c| c as u8).collect();
    let dir = std::env::temp_dir().join(format!("sam-apply-actuals-compat-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // One file per call: the tests run side by side in one process and two writing one path read it half written ("Empty XER").
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = dir.join(format!("auto-{flag}-{call}.xer"));
    std::fs::write(&path, out).unwrap();
    path
}

fn applied(flag: &str) -> Session {
    let preview = sam_commands::preview_workspace_xer(&with_flag(flag), TextEncoding::Windows1252, context()).unwrap().remove(0);
    let mut s = Session::new(preview.document).unwrap();
    s.schedule().unwrap();
    let request = json!({"expected_revision": s.revision(), "changes": [{"command": "apply_actuals", "data_date": "2027-04-19 08:00"}]});
    let revision = ProjectRevision { revision: s.revision(), state: s.state().clone() };
    activity_network::stage(revision, &serde_json::from_value(request).unwrap()).unwrap_or_else(|e| panic!("apply actuals ({flag}): {e}"))
}

fn the(s: &Session, id: &str) -> sam_domain::schedule::Activity {
    s.document().input.activities.iter().find(|a| a.id == id).unwrap().clone()
}

fn progress(s: &Session, id: &str) -> (String, Option<String>, Option<String>) {
    let a = the(s, id);
    (a.status, a.actual_start, a.actual_finish)
}

#[test]
fn with_auto_compute_actuals_on_a_due_milestone_a_level_of_effort_and_a_wbs_summary_complete_at_their_planned_dates() {
    let s = applied("Y");
    assert_eq!(s.document().input.project.data_date, "2027-04-19 08:00", "The standard behaviour moves the Data Date to the typed date");
    assert_eq!(progress(&s, "A1000").0, "completed", "the due milestone");
    assert_eq!(progress(&s, "A1100"), ("completed".into(), Some("2027-04-12 08:00".into()), Some("2027-04-12 08:00".into())), "the Level of Effort at its planned dates");
    assert_eq!(progress(&s, "A1110"), ("completed".into(), Some("2027-03-29 08:00".into()), Some("2027-04-13 17:00".into())), "the WBS Summary at its planned dates");
    assert_eq!(progress(&s, "A1070").0, "not_started", "a member that is not due keeps its status");
    assert_eq!(progress(&s, "A1060").0, "completed", "tasks progress either way");
}

#[test]
fn without_auto_compute_actuals_the_milestone_stays_not_started() {
    let s = applied("N");
    assert_eq!(s.document().input.project.data_date, "2027-04-19 08:00");
    assert_eq!(progress(&s, "A1000").0, "not_started", "The standard behaviour leaves the milestone Not Started");
    assert_eq!(progress(&s, "A1060").0, "completed", "tasks progress either way");
    // Known difference: The standard behaviour leaves the Level of Effort A1100 and the WBS Summary A1110 as stored (Active) until the next Schedule,
    // although all A1110's members are complete; SAM schedules inside Apply Actuals, so its summary is already Completed.
    assert_eq!(progress(&s, "A1110").0, "completed", "A1110's members (A1010, A1020, A1030) are all complete");
}

/// E-1 (review2): the stamp Apply Actuals writes is the minute it was staged, and a Commit restages, so the preview identity must not
/// depend on it: Preview at minute N and Commit at minute N+1 give the same identity (and the stamp is there, to the minute).
#[test]
fn the_apply_actuals_stamp_does_not_change_the_preview_identity() {
    let s = applied("Y");
    let stamp = s.document().assignment_pricing.as_ref().and_then(|p| p.apply_actuals_date.clone()).expect("a retained-source project is stamped");
    assert_eq!(stamp.len(), 16, "{stamp}");
    let first = sam_commands::lan::preview_identity([(s.revision(), s.state())]).unwrap();
    let mut later = s.state().clone();
    later.document.assignment_pricing.as_mut().unwrap().apply_actuals_date = Some("2000-01-01 00:00".into());
    assert_eq!(sam_commands::lan::preview_identity([(s.revision(), &later)]).unwrap(), first, "a different minute, the same identity");
    later.document.input.project.data_date = "2027-04-20 08:00".into();
    assert_ne!(sam_commands::lan::preview_identity([(s.revision(), &later)]).unwrap(), first, "any other change still changes it");
}
