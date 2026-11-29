//! Rdalap: a not-started Resource Dependent As Late As Possible activity with a start-origin
//! successor (SS, SF). The 25.12 release does not hold its start at the successor's bound: the bound plus the activity's current
//! duration on its own calendar becomes a finish bound, each driving assignment ends at its resource calendar's last working
//! time before it and works backward, and a later placement is done once more with its own duration (two passes).
//! The fixtures reproduce public corpus probe files
//! whose the 25.12 release answers are in the corpus captures: sk1, qb4 / qb6 / qb5, rb2.
use sam_commands::{Session, xer_export::Mode};
use sam_exchange::{TextEncoding, XerDocument, project_import};
use sam_storage::Workspace;
use std::path::{Path, PathBuf};

fn context() -> project_import::ImportContext {
    project_import::ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sam-rdalap-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn schedule(name: &str) -> XerDocument {
    let dir = dir(name);
    let bytes = std::fs::read(format!("{}/tests/fixtures/rdalap/{name}.xer", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let file = dir.join("input.xer");
    std::fs::write(&file, &bytes).unwrap();
    let previews = sam_commands::preview_workspace_xer(&file, TextEncoding::Windows1252, context()).unwrap();
    let mut store = Workspace::create(&dir.join("workspace.db")).unwrap();
    sam_commands::import_workspace_projects(&mut store, previews.iter().map(|p| p.document.clone()).collect()).unwrap();
    let id = previews[0].document.input.project.id.clone();
    let exported = export(&mut store, &id, &dir.join("calculated.xer"));
    XerDocument::parse(exported, TextEncoding::Windows1252).unwrap()
}

fn export(store: &mut Workspace, id: &str, path: &Path) -> Vec<u8> {
    let mut session = Session::open(store, id).unwrap();
    let preview = session.preview_schedule(Some(store), None).unwrap();
    session.apply_review_preview(preview).unwrap();
    session.save(store).unwrap();
    let session = Session::open(store, id).unwrap();
    let _ = std::fs::remove_file(path);
    let preview = session.preview_xer_export(path, "2026-11-24", "USD", None, Mode::Calculated).unwrap();
    session.commit_xer_export(path, "2026-11-24", "USD", None, Mode::Calculated, &preview.approval_sha256).unwrap();
    std::fs::read(path).unwrap()
}

fn early_dates(x: &XerDocument, code: &str) -> (String, String) {
    let t = x.table("TASK").unwrap();
    let row = t.rows.iter().find(|r| r[t.field("task_code").unwrap()] == code).unwrap();
    (row[t.field("early_start_date").unwrap()].clone(), row[t.field("early_end_date").unwrap()].clone())
}

#[test]
fn an_unstarted_resource_dependent_alap_activity_places_a_start_bound_as_compat_does() {
    for (name, start, finish) in [
        // SS 4 h from a successor held to Fri 5 Mar 07:00 (bound Thu 13:00), Monday-Thursday crew: the window fits before the
        // crew's Thursday close instead of starting at the bound and running into Monday (corpus sk1).
        ("rdalap-ss4", "2027-03-04 09:00", "2027-03-04 16:00"),
        // SS 0 from a successor held to Tue 13:00 / 14:00: bound plus the 6 h forward duration ends after the crew's Tuesday
        // close, so the window is Tue 10:00-16:00 (corpus qb4, qb6).
        ("rdalap-held13", "2027-03-02 10:00", "2027-03-02 16:00"),
        ("rdalap-held14", "2027-03-02 10:00", "2027-03-02 16:00"),
        // Held to Tue 15:00: the first pass gives Tue 11:00 to Wed 09:00 (10 h), the second pass with 10 h starts at the bound
        // (corpus qb5).
        ("rdalap-held15", "2027-03-02 15:00", "2027-03-03 13:00"),
        // Every-day activity, Monday-Thursday crew, SS 0 from Mon 8 Mar 06:00: the first pass (15 h) gives Thu 4 Mar 14:00 to
        // Tue 9 Mar 09:00 (55 h), the second pass Wed 10 Mar 13:00 to Thu 11 Mar 16:00, past the successor's start (corpus rb2).
        ("rdalap-second-pass", "2027-03-10 13:00", "2027-03-11 16:00"),
    ] {
        let x = schedule(name);
        assert_eq!(early_dates(&x, "F"), (start.to_string(), finish.to_string()), "{name}");
    }
}

/// follows the As Late As Possible move instead of deciding it, its lag after the first time both calendars work from the
/// activity's new start. The fixture reproduces the shape of corpus probe a reference case ZZ-CPP-ALZ, whose the 25.12 release answers these
/// are: A1 is not moved (its first crew already ends at the successor's bound from the forward pass), the second crew kept
/// at the early start Mon 14 Dec 11:30; A2 moves to Wed 16 Dec 06:00 (first crew 10:00-18:00 less its 4 h lag), the second
/// crew at its 07:00; A4's second crew, 2 h of lag, at 09:00. Written, not run.
#[test]
fn a_crew_without_import_window_work_follows_the_alap_move_as_compat_does() {
    let x = schedule("rdalap-zero-follow");
    for (code, start, finish, crew_two) in [
        ("A1", "2026-12-14 11:30", "2026-12-15 18:00", "2026-12-14 11:30"),
        ("A2", "2026-12-16 06:00", "2026-12-16 18:00", "2026-12-16 07:00"),
        ("A4", "2026-12-16 06:00", "2026-12-16 18:00", "2026-12-16 09:00"),
    ] {
        assert_eq!(early_dates(&x, code), (start.to_string(), finish.to_string()), "{code}");
        let tasks = x.table("TASK").unwrap();
        let task_id = tasks.rows.iter().find(|r| r[tasks.field("task_code").unwrap()] == code).unwrap()[tasks.field("task_id").unwrap()].clone();
        let rsrc = x.table("RSRC").unwrap();
        let ru = rsrc.rows.iter().find(|r| r[rsrc.field("rsrc_short_name").unwrap()] == "ZF-RU").unwrap()[rsrc.field("rsrc_id").unwrap()].clone();
        let t = x.table("TASKRSRC").unwrap();
        let row = t.rows.iter().find(|r| r[t.field("task_id").unwrap()] == task_id && r[t.field("rsrc_id").unwrap()] == ru).unwrap();
        assert_eq!(
            (row[t.field("restart_date").unwrap()].as_str(), row[t.field("reend_date").unwrap()].as_str()),
            (crew_two, crew_two),
            "{code} second crew"
);
    }
}

/// those assignments' import windows and spans them, not by its own duration. The fixture reproduces corpus a reference case a reference case,
/// whose the 25.12 release answers these are: the Tuesday-Saturday crew does not work its Monday import window, so it is a point at the
/// activity's start Thu; the 24-hour crew's 13 h of lag put it at 21:00, where the activity ends (9 h, not its 8).
/// Written, not run.
#[test]
fn an_activity_whose_crews_all_lack_units_spans_their_import_windows_as_compat_does() {
    let x = schedule("rdalap-unitless-all");
    assert_eq!(early_dates(&x, "A"), ("2026-11-12 08:00".to_string(), "2026-11-12 21:00".to_string()));
    let tasks = x.table("TASK").unwrap();
    let task_id = tasks.rows.iter().find(|r| r[tasks.field("task_code").unwrap()] == "A").unwrap()[tasks.field("task_id").unwrap()].clone();
    let rsrc = x.table("RSRC").unwrap();
    let t = x.table("TASKRSRC").unwrap();
    for (crew, at) in [("UA-R8", "2026-11-12 08:00"), ("UA-R9", "2026-11-12 21:00")] {
        let id = rsrc.rows.iter().find(|r| r[rsrc.field("rsrc_short_name").unwrap()] == crew).unwrap()[rsrc.field("rsrc_id").unwrap()].clone();
        let row = t.rows.iter().find(|r| r[t.field("task_id").unwrap()] == task_id && r[t.field("rsrc_id").unwrap()] == id).unwrap();
        assert_eq!((row[t.field("restart_date").unwrap()].as_str(), row[t.field("reend_date").unwrap()].as_str()), (at, at), "{crew}");
    }
}
