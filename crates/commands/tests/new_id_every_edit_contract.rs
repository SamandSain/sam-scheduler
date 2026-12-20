//! agent routes all end in `Session::execute`), refuses noncharacters and the look-alikes alpha, palochka and Ze, and a
//! project already holding such an ID still edits.
use sam_commands::{Command, Session, new_document};

fn session() -> Session {
    Session::new(new_document("XA", "New IDs", "2025-01-06 08:00").unwrap()).unwrap()
}
fn activity(id: &str) -> Command {
    Command::UpsertActivity { previous_id: None, id: id.into(), name: "Task".into(), wbs: "ROOT".into(), duration_hours: 8 }
}

#[test]
fn a_new_activity_wbs_or_resource_id_passes_the_new_id_rule_on_every_edit() {
    let mut s = session();
    for bad in ["MG\u{200B}CC", "MG\u{FDD0}CC", "MG\u{1FFFE}CC", "MG\u{410}CC", "MG\u{3B1}CC", "MG\u{4CF}CC", "MG\u{417}CC", "MG\u{FF21}CC"] {
        let error = s.execute(activity(bad)).unwrap_err();
        assert!(error.contains("not allowed in a new ID"), "{bad:?}: {error}");
        let wbs = s.execute(Command::AddWbs { id: bad.into(), name: "W".into(), parent: "ROOT".into() });
        assert!(wbs.is_err(), "WBS {bad:?}");
        let resource = s.execute(Command::AddResource { id: bad.into(), name: "R".into(), resource_type: sam_domain::workspace::ResourceType::Labor });
        assert!(resource.is_err(), "resource {bad:?}");
    }
    assert!(s.document().input.activities.is_empty() && s.document().resource_directory.is_empty());
    s.execute(activity("\u{394}CHG-01")).unwrap();
}

#[test]
fn a_project_id_that_is_a_path_is_refused() {
    for bad in [".", "..", "MG/..", "MG\\.."] {
        assert!(sam_domain::workspace::check_new_project_id(bad).is_err(), "{bad}");
    }
    for fine in ["MG/X", "MG.X", "..X", "BEW/1000"] {
        assert!(sam_domain::workspace::check_new_project_id(fine).is_ok(), "{fine}");
    }
}
