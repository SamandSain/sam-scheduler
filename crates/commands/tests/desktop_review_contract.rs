//! The desktop's reviewed step: a Preview is read-only, Cancel writes nothing, Confirm equals
//! the Preview (and the CLI route's own result), a stale Preview refuses, Undo and Redo move
//! one step, and a reopened project holds what was committed.
use sam_commands::{
    Command, ReviewRoute, Session,
    lan::ProjectRevision,
    new_document,
    resource_network::{self, Request},
};
use serde_json::{Value, json};

fn base() -> Session {
    let mut s = Session::new(new_document("DR", "Desktop review", "2025-01-06 08:00").unwrap()).unwrap();
    s.execute(Command::UpsertActivity {
        previous_id: None,
        id: "A".into(),
        name: "A".into(),
        wbs: "ROOT".into(),
        duration_hours: 8,
    })
.unwrap();
    s
}
fn command(v: Value) -> Command {
    serde_json::from_value(v).unwrap()
}
fn add_resource() -> Command {
    command(json!({"command":"add_resource","id":"CREW","name":"Field crew","resource_type":"labor"}))
}
fn preview(s: &Session, c: Command) -> sam_commands::ReviewPreview {
    match s.route_for_review(c).unwrap() {
        ReviewRoute::Review(p) => p,
        ReviewRoute::Direct => panic!("expected a Preview"),
    }
}
fn bytes(s: &Session) -> Vec<u8> {
    serde_json::to_vec(s.state()).unwrap()
}

#[test]
fn the_ordinary_route_still_refuses_and_the_preview_is_read_only() {
    let s = base();
    // No new bypass: the ordinary execute refuses resource data exactly as before.
    let mut plain = base();
    assert!(plain.execute(add_resource()).unwrap_err().contains("Preview and Commit"));
    let before = bytes(&s);
    let (revision, dirty, can_undo) = (s.revision(), s.dirty(), s.can_undo());
    let p = preview(&s, add_resource());
    assert!(!p.lines().is_empty());
    // Reading the Preview, and dropping it, changes nothing at all.
    assert_eq!(bytes(&s), before);
    assert_eq!((s.revision(), s.dirty(), s.can_undo()), (revision, dirty, can_undo));
    drop(p);
    assert_eq!(bytes(&s), before);
    assert!(s.document().resource_directory.is_empty());
}

#[test]
fn the_preview_lists_exact_ids_names_and_amounts_with_currency() {
    let mut s = base();
    let p = preview(&s, add_resource());
    s.apply_review_preview(p).unwrap();
    let p = preview(&s, command(json!({"command":"set_resource_price","resource_id":"CREW","price":{"currency":"CAD","amount":"72.50"}})));
    let line = p.lines().iter().find(|l| l.field == "flat price per hour").expect("price row");
    assert!(line.subject.contains("CREW"), "{line:?}");
    assert_eq!((line.before.as_str(), line.after.as_str()), ("(none)", "72.50 CAD"));
    // Nothing else changes in a price edit.
    assert!(p.lines().iter().all(|l| l.subject.contains("CREW")), "{:?}", p.lines());
}

#[test]
fn confirm_equals_the_preview_and_the_cli_route_and_is_one_undo_step() {
    let mut s = base();
    let p = preview(&s, add_resource());
    // The CLI's own reviewed stage, from the same saved state, gives the same result.
    let mut saved = base();
    let mut store = sam_storage::Workspace::create(&std::env::temp_dir().join(format!("dr-cli-{}.db", std::process::id()))).unwrap();
    saved.save(&mut store).unwrap();
    let cli = resource_network::stage(
        ProjectRevision { revision: saved.revision(), state: saved.state().clone() },
        &serde_json::from_value::<Request>(json!({"expected_revision":saved.revision(),"changes":[{"command":"add_resource","id":"CREW","name":"Field crew","resource_type":"labor"}]})).unwrap(),
)
.unwrap();
    let before = bytes(&s);
    s.apply_review_preview(p).unwrap();
    assert_eq!(serde_json::to_value(s.document()).unwrap(), serde_json::to_value(cli.document()).unwrap());
    let after = bytes(&s);
    assert_ne!(before, after);
    // One Undo returns exactly the state before the confirmed change (so it was one step);
    // one Redo returns exactly the confirmed state.
    assert!(s.undo());
    assert_eq!(bytes(&s), before);
    assert!(s.redo());
    assert_eq!(bytes(&s), after);
    assert!(!s.can_redo());
}

#[test]
fn a_stale_preview_refuses_and_writes_nothing() {
    let mut s = base();
    let stale = preview(&s, add_resource());
    s.execute(Command::UpsertActivity {
        previous_id: None,
        id: "B".into(),
        name: "B".into(),
        wbs: "ROOT".into(),
        duration_hours: 4,
    })
.unwrap();
    let before = bytes(&s);
    let undo = s.can_undo();
    let error = s.apply_review_preview(stale).unwrap_err();
    assert!(error.contains("changed since preview"), "{error}");
    assert_eq!(bytes(&s), before);
    assert_eq!(s.can_undo(), undo);
    assert!(s.document().resource_directory.is_empty());
}

#[test]
fn commit_after_confirm_survives_a_reopen() {
    let dir = std::env::temp_dir().join(format!("dr-reopen-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("w.db");
    let mut store = sam_storage::Workspace::create(&db).unwrap();
    let mut s = base();
    s.save(&mut store).unwrap();
    let p = preview(&s, add_resource());
    s.apply_review_preview(p).unwrap();
    let p = preview(&s, command(json!({"command":"set_resource_capacity","resource_id":"CREW","units_per_hour":"2"})));
    s.apply_review_preview(p).unwrap();
    assert!(s.dirty());
    s.save(&mut store).unwrap();
    drop(store);
    let store = sam_storage::Workspace::open(&db).unwrap();
    let reopened = Session::open(&store, "DR").unwrap();
    let r = &reopened.document().resource_directory;
    assert_eq!((r.len(), r[0].id.as_str(), r[0].capacity_units_per_hour.as_deref()), (1, "CREW", Some("2")));
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_command_that_needs_no_review_stays_direct() {
    let s = base();
    assert!(matches!(
        s.route_for_review(command(json!({"command":"upsert_activity","previous_id":null,"id":"C","name":"C","wbs":"ROOT","duration_hours":2}))).unwrap(),
        ReviewRoute::Direct
));
}

/// A working copy opened from the workspace, as the desktop opens it: no direct family editing.
fn opened_from_workspace() -> (Session, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("dr-family-{}-{:?}", std::process::id(), std::thread::current().id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut store = sam_storage::Workspace::create(&dir.join("w.db")).unwrap();
    let mut s = base();
    s.save(&mut store).unwrap();
    let opened = Session::open(&store, "DR").unwrap();
    (opened, dir)
}

#[test]
fn wbs_calendar_funding_and_global_change_rules_review_and_confirm_in_the_desktop() {
    let (probe, dir) = opened_from_workspace();
    let mut alt = probe.document().input.calendar.clone();
    alt.id = "NIGHT".into();
    let rule = json!({"id":"G","name":"Rule","match_mode":"all","conditions":[{"field":"wbs_id","operator":"within","value":"ROOT"}],"then":[{"field":"activity_name","operator":"append","value":" x"}],"else":[]});
    let fin = json!({"operation":"save","replace":false,"record":{"kind":"sam_funding_source_v1","id":"F","name":"Funding","parent_id":null}});
    let cases = [
        ("wbs", json!({"command":"add_wbs","id":"W","name":"Work","parent":"ROOT"})),
        ("calendar", json!({"command":"add_calendar","calendar":alt})),
        ("funding", json!({"command":"edit_finance","edit":fin})),
        ("global-change rule", json!({"command":"save_global_change","replace":false,"rule":rule})),
    ];
    for (name, v) in cases {
        let (mut s, case_dir) = opened_from_workspace();
        let before = bytes(&s);
        // The ordinary route refuses an unreviewed change to an enforced family.
        assert!(s.execute(command(v.clone())).is_err(), "{name}: ordinary route must refuse");
        assert_eq!(bytes(&s), before);
        let p = preview(&s, command(v.clone()));
        assert!(!p.lines().is_empty(), "{name}");
        assert_eq!(bytes(&s), before, "{name}: Preview is read-only");
        s.apply_review_preview(p).unwrap();
        let after = bytes(&s);
        assert_ne!(after, before, "{name}");
        assert!(s.undo(), "{name}");
        assert_eq!(bytes(&s), before, "{name}: one Undo step");
        let _ = std::fs::remove_dir_all(case_dir);
    }
    let _ = std::fs::remove_dir_all(dir);
}

fn with_hours() -> Session {
    let mut s = base();
    for v in [
        json!({"command":"add_resource","id":"CREW","name":"Field crew","resource_type":"labor"}),
        json!({"command":"add_resource_assignment","activity_id":"A","resource_id":"CREW","planned_units_hours":"12.500","remaining_units_hours":"12.500"}),
    ] {
        let p = preview(&s, command(v));
        s.apply_review_preview(p).unwrap();
    }
    s
}

#[test]
fn paste_and_renumber_with_hours_refuse_on_the_ordinary_route_and_stage_a_preview_equal_to_the_cli_route() {
    use sam_commands::{CopyOptions, RenumberRow, activity_network};
    let rows = |to: &str| vec![RenumberRow { original: "A".into(), proposed: to.into() }];
    let cases = [
        Command::RenumberActivities { rows: rows("B") },
        Command::PasteActivities { ids: vec!["A".into()], cut: true, wbs: "ROOT".into(), rows: rows("B"), options: CopyOptions { resources: true, ..Default::default() } },
        Command::PasteActivities { ids: vec!["A".into()], cut: false, wbs: "ROOT".into(), rows: rows("B"), options: CopyOptions { resources: true, ..Default::default() } },
    ];
    for c in cases {
        // No new bypass: the ordinary route still refuses.
        let mut plain = with_hours();
        assert!(plain.execute(c.clone()).is_err());
        let mut s = with_hours();
        let before = bytes(&s);
        let p = preview(&s, c.clone());
        assert!(p.lines().iter().any(|l| l.subject == "Activity B" && l.field == "Activity ID" && l.after == "B"), "{:?}", p.lines());
        assert_eq!(bytes(&s), before, "the Preview is read-only");
        // The CLI's own reviewed activity-network route yields the same document.
        let change: activity_network::Change = serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        let request = activity_network::Request { expected_revision: s.revision(), changes: vec![change], schedule: false };
        let cli = activity_network::stage(ProjectRevision { revision: s.revision(), state: s.state().clone() }, &request).unwrap();
        s.apply_review_preview(p).unwrap();
        assert_eq!(serde_json::to_value(s.document()).unwrap(), serde_json::to_value(cli.document()).unwrap());
        assert!(s.undo());
        assert_eq!(bytes(&s), before, "one Undo step");
    }
}
