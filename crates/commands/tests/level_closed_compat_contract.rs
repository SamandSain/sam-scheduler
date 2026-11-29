//! project imported from the standard behaviour (the standard rules, `sam_engine::level_compat`). The other project's remaining assignments on the
//! shared resources are fixed demand the target's activities are placed around (the standard behaviour 25.x help, Level Resources dialog
//! box: "Assignments in closed projects are considered").
//!
//! allocation threshold"): LPBK, project priority 5, holds 80 h on crew LV-XCREW-A from 1 Jan 2025 08:00 to 14 Jan
//! 16:00. LPO5 levels with other projects at 5 and LPO4 at 4 (their own SCHEDOPTIONS); each was opened alone. The standard
//! leveled remaining dates are LPO5-scheduled.xer and LPO4-scheduled.xer (TASK restart_date / reend_date). Crew B
//! (C1010, C1020, D2010) is the unaffected control. The fixtures are byte copies of the staged inputs LPO4.xer,
use sam_commands::Session;
use sam_domain::leveling::{LevelingReport, WorkspaceLevelingProposal};
use sam_exchange::{TextEncoding, project_import};
use sam_storage::Workspace;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

static NEXT: AtomicUsize = AtomicUsize::new(0);
fn path(ext: &str) -> PathBuf {
    std::env::temp_dir().join(format!("sam-level-closed-compat-{}-{}.{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed), ext))
}

fn fixture(name: &str, sha256: &str) -> Vec<u8> {
    let bytes = std::fs::read(format!("{}/tests/fixtures/level-closed/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    assert_eq!(sam_domain::sha256(&bytes).to_uppercase(), sha256, "{name} pin");
    bytes
}

const LPBK: (&str, &str) = ("LPBK.xer", "52A6CBE218CB691F4F4AD398D238AF1C2381591AF026518C1735C2544F429C84");
const LPB2: (&str, &str) = ("LPB2.xer", "FF803FC476D3EA01DADE6FAEB382A66E4F7AF294C571F44AB23344241800539C");
const LPB3: (&str, &str) = ("LPB3.xer", "AC4A72875D71347D15026F5BC1EE69641622514E2AC83F1E829F27EE2827C2C5");
const LPO4: (&str, &str) = ("LPO4.xer", "E0507D1759F2A6E781DBB482F1DB1DFED2AABB90823B52F8E11C60FCB4AF2AC2");
const LPO5: (&str, &str) = ("LPO5.xer", "9FDADFEDB252D03D897BB682B0392FBA725A8A4E3350187159F9F144E97CFA93");

/// Imports one file as a project of the workspace, unedited, and opens it saved.
fn import(store: &mut Workspace, (name, sha256): (&str, &str)) -> Session {
    let context = project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    };
    let preview = project_import::preview_source(fixture(name, sha256), TextEncoding::Windows1252, context).unwrap();
    let id = preview.document.input.project.id.clone();
    let mut session = Session::new(preview.document).unwrap();
    session.save(store).unwrap();
    Session::open(store, &id).unwrap()
}

/// Levels `target` with Consider assignments in other projects at `cutoff`, on the project's own Level settings.
fn level(target: &Session, store: &Workspace, cutoff: u8) -> WorkspaceLevelingProposal {
    level_with(target, store, cutoff, "LPBK", "990600")
}

fn level_with(target: &Session, store: &Workspace, cutoff: u8, peer: &str, rsrc_id: &str) -> WorkspaceLevelingProposal {
    let scope = target.other_projects_scope(store, cutoff).unwrap().expect("the peer shares the crews by Resource ID");
    assert_eq!(scope.projects.len(), 1);
    assert_eq!(scope.projects[0].project_id, peer);
    assert_eq!(scope.projects[0].resource_ids.get(rsrc_id).map(String::as_str), Some("LV-XCREW-A"));
    let mut request = target.held_leveling_request().expect("the retained SCHEDOPTIONS");
    request.closed_projects = Some(scope);
    request.document_sha256 = sam_domain::sha256(&serde_json::to_vec(target.document()).unwrap());
    target.prepare_workspace_leveling(store, &serde_json::to_vec(&request).unwrap()).unwrap()
}

/// Each activity's leveled remaining dates as the standard behaviour writes them (restart_date, reend_date).
fn remaining(report: &LevelingReport, id: &str) -> (String, String) {
    let schedule = report.compat_schedule.as_ref().expect("an imported project levels on the standard rules");
    let row = schedule.activities.iter().find(|r| r.key.activity == id).unwrap_or_else(|| panic!("{id} is leveled"));
    (row.values["restart_date"].clone(), row.values["reend_date"].clone())
}

fn check(report: &LevelingReport, expected: &[(&str, &str, &str)]) {
    for (id, start, finish) in expected {
        assert_eq!(remaining(report, id), (start.to_string(), finish.to_string()), "{id}");
        let row = report.activities.iter().find(|r| r.activity_id == *id).unwrap();
        assert_eq!((row.proposed_start.as_str(), row.proposed_finish.as_str()), (*start, *finish), "{id} report row");
    }
}

#[test]
fn an_imported_project_levels_around_another_projects_assignment_at_or_above_the_priority() {
    let mut store = Workspace::create(&path("db")).unwrap();
    let peer = import(&mut store, LPBK);
    let mut target = import(&mut store, LPO5);
    let peer_before = serde_json::to_vec(peer.state()).unwrap();
    // The standard behaviour opens Level Resources on the project's own settings: LPO5's say consider other projects at 5, LPBK's do not.
    assert_eq!((target.held_other_projects_priority(), peer.held_other_projects_priority()), (Some(5), None));
    let proposal = level(&target, &store, 5);
    let frozen = &proposal.closed_project_demand[0];
    assert_eq!((frozen.project_id.as_str(), frozen.priority, frozen.reservations.len()), ("LPBK", 5, 1));
    let x = &frozen.reservations[0];
    assert_eq!(
        (x.resource_id.as_str(), x.start.as_str(), x.finish.as_str(), x.units_per_hour.as_str(), x.remaining_units.as_str()),
        ("LV-XCREW-A", "2025-01-01 08:00", "2025-01-14 16:00", "1", "80"),
);
    // The 22.12 release LPO5-scheduled.xer: crew A waits for LPBK's A1010; crew B levels as without it.
    check(&proposal.report, &[
        ("A1010", "2025-01-15 08:00", "2025-01-28 16:00"),
        ("A1020", "2025-01-29 08:00", "2025-02-24 16:00"),
        ("B2010", "2025-02-25 08:00", "2025-02-26 16:00"),
        ("C1010", "2025-01-01 08:00", "2025-01-14 16:00"),
        ("C1020", "2025-01-15 08:00", "2025-02-10 16:00"),
        ("D2010", "2025-02-11 08:00", "2025-02-12 16:00"),
    ]);
    assert!(proposal.report.unable_to_level.is_empty(), "{:?}", proposal.report.unable_to_level);
    assert!(proposal.report.closed_project_demand_sha256.is_some());
    // Accept recomputes the same scenario from the frozen demand and leaves the other project as it was.
    target.accept_leveling(&mut store, &serde_json::to_vec(&proposal).unwrap(), &path("backup.db")).unwrap();
    assert!(target.state().accepted_leveling.is_some());
    assert_eq!(serde_json::to_vec(Session::open(&store, "LPBK").unwrap().state()).unwrap(), peer_before);
}

#[test]
fn another_project_below_the_priority_holds_nothing() {
    let mut store = Workspace::create(&path("db")).unwrap();
    import(&mut store, LPBK);
    let target = import(&mut store, LPO4);
    let proposal = level(&target, &store, 4);
    assert_eq!(proposal.closed_project_demand[0].priority, 5);
    assert!(proposal.closed_project_demand[0].reservations.is_empty());
    // The 22.12 release LPO4-scheduled.xer: both crews level alike.
    check(&proposal.report, &[
        ("A1010", "2025-01-01 08:00", "2025-01-14 16:00"),
        ("A1020", "2025-01-15 08:00", "2025-02-10 16:00"),
        ("B2010", "2025-02-11 08:00", "2025-02-12 16:00"),
        ("C1010", "2025-01-01 08:00", "2025-01-14 16:00"),
        ("C1020", "2025-01-15 08:00", "2025-02-10 16:00"),
        ("D2010", "2025-02-11 08:00", "2025-02-12 16:00"),
    ]);
}

#[test]
fn leveling_during_scheduling_says_it_levels_alone_when_the_compat_settings_consider_other_projects() {
    // LPO5's SCHEDOPTIONS: level_outer_assign_flag Y at 5. Schedule's leveling has no workspace to read, so its log
    // says the project was leveled on its own and where to level it around the other projects.
    let context = project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: true,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    };
    let (name, sha256) = LPO5;
    let preview = project_import::preview_source(fixture(name, sha256), TextEncoding::Windows1252, context.clone()).unwrap();
    let mut session = Session::new(preview.document).unwrap();
    session.schedule().unwrap();
    assert!(session.state().accepted_leveling.is_some());
    assert!(session.notices().iter().any(|n| n.contains("consider assignments in other projects") && n.contains("Tools > Level Resources")),
        "{:?}", session.notices());
    // LPBK's own settings do not (level_outer_assign_flag N): no such words.
    let (name, sha256) = LPBK;
    let preview = project_import::preview_source(fixture(name, sha256), TextEncoding::Windows1252, context).unwrap();
    let mut session = Session::new(preview.document).unwrap();
    session.schedule().unwrap();
    assert!(!session.notices().iter().any(|n| n.contains("consider assignments in other projects")), "{:?}", session.notices());
}

#[test]
fn a_frozen_demand_with_another_priority_does_not_recompute() {
    let mut store = Workspace::create(&path("db")).unwrap();
    import(&mut store, LPBK);
    let mut target = import(&mut store, LPO5);
    let mut forged = level(&target, &store, 5);
    forged.closed_project_demand[0].priority = 3;
    let refused = target.accept_leveling(&mut store, &serde_json::to_vec(&forged).unwrap(), &path("backup.db"));
    assert!(refused.is_err(), "{refused:?}");
    assert!(target.state().accepted_leveling.is_none());
}

/// The 25.12 release behaviour: the other project
/// is LPBK with A1010 started (LPB2: 1 Jan, 40 h actual + 40 h remaining at data date 8 Jan 08:00) or Resource Dependent on
/// crew calendar 597 (LPB3). The fixtures are the peers' the 25.12 release exports; LPO5 (cutoff 5) levels exactly as with LPBK.
fn level_around(peer: (&str, &str), id: &str, rsrc_id: &str, expected: (&str, &str, &str, &str)) {
    let mut store = Workspace::create(&path("db")).unwrap();
    import(&mut store, peer);
    let target = import(&mut store, LPO5);
    let proposal = level_with(&target, &store, 5, id, rsrc_id);
    let x = &proposal.closed_project_demand[0].reservations[0];
    assert_eq!(
        (x.calendar_id.as_str(), x.start.as_str(), x.finish.as_str(), x.remaining_units.as_str()),
        (expected.0, expected.1, expected.2, expected.3),
);
    check(&proposal.report, &[
        ("A1010", "2025-01-15 08:00", "2025-01-28 16:00"),
        ("A1020", "2025-01-29 08:00", "2025-02-24 16:00"),
        ("B2010", "2025-02-25 08:00", "2025-02-26 16:00"),
        ("C1010", "2025-01-01 08:00", "2025-01-14 16:00"),
        ("C1020", "2025-01-15 08:00", "2025-02-10 16:00"),
        ("D2010", "2025-02-11 08:00", "2025-02-12 16:00"),
    ]);
}

#[test]
fn a_started_peer_activity_holds_its_remaining_window() {
    level_around(LPB2, "LPB2", "1316", ("Calendar 639: Synthetic 5-Day", "2025-01-08 08:00", "2025-01-14 16:00", "40"));
}

#[test]
fn a_resource_dependent_peer_activity_holds_its_window_on_the_crew_calendar() {
    level_around(LPB3, "LPB3", "1316", ("Calendar 597: Standard 5 Day Workweek", "2025-01-01 08:00", "2025-01-14 17:00", "80"));
}
