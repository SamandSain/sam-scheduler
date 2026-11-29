//! can type a new code"; "General tab - Resource Details", Resource ID "You can type a new ID"; "Project Checker",
//! unique keys; the standard ID rule of 40 and 255 characters), and the Activity ID rename SAM already had, checked against
//! the same rules. Each runs on a stored project (as the desktop opens it): Review Changes stages it, Confirm applies
//! it as one Undo step, every record naming the old value follows, and a refused rename changes nothing.
use sam_commands::{Command, ReviewRoute, Session, lan::ProjectRevision, new_document};
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use serde_json::json;
use sam_storage::Workspace;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A stored project: WBS ZONE (child ZONE.1) under the root, activities A100 (ZONE) and B200 (ZONE.1) linked A100 -> B200,
/// resource CR1 assigned to A100 as its primary resource, and a child resource CR1.A under CR1.
fn stored() -> (Workspace, Session) {
    let path = std::env::temp_dir().join(format!("renames-{}-{}.db", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_file(&path);
    let mut w = Workspace::create(&path).unwrap();
    let mut s = Session::new(new_document("REN", "Renames", "2170-02-05 08:00").unwrap()).unwrap();
    for v in [
        json!({"command":"add_wbs","id":"ZONE","name":"Zone one","parent":"ROOT"}),
        json!({"command":"add_wbs","id":"ZONE.1","name":"Zone one, part 1","parent":"ZONE"}),
        json!({"command":"upsert_activity","previous_id":null,"id":"A100","name":"Pour footings","wbs":"ZONE","duration_hours":8}),
        json!({"command":"upsert_activity","previous_id":null,"id":"B200","name":"Frame walls","wbs":"ZONE.1","duration_hours":16}),
        json!({"command":"link","predecessor":"A100","successor":"B200"}),
        json!({"command":"add_resource","id":"CR1","name":"Crane","resource_type":"labor"}),
        json!({"command":"add_resource","id":"CR1.A","name":"Crane crew","resource_type":"labor"}),
        json!({"command":"set_resource_parent","resource_id":"CR1.A","parent_id":"CR1"}),
        json!({"command":"add_resource_assignment","activity_id":"A100","resource_id":"CR1","planned_units_hours":"8","remaining_units_hours":"8"}),
        json!({"command":"set_primary_resource","activity_id":"A100","resource_id":"CR1"}),
    ] {
        reviewed_seed::run(&mut s, v);
    }
    s.save(&mut w).unwrap();
    let s = Session::open(&w, "REN").unwrap();
    (w, s)
}

/// Review Changes, then Confirm: the desktop's route for a reviewed change.
fn reviewed(s: &mut Session, command: Command) -> Result<(), String> {
    match s.route_for_review(command.clone())? {
        ReviewRoute::Review(preview) => s.apply_review_preview(preview),
        ReviewRoute::Direct => s.execute(command),
    }
}

fn snapshot(s: &Session) -> serde_json::Value {
    serde_json::to_value(s.document()).unwrap()
}

#[test]
fn a_new_wbs_code_carries_the_tree_its_activities_and_its_name_with_one_undo() {
    let (_w, mut s) = stored();
    let before = snapshot(&s);
    let rename = Command::RenameWbsCode { id: "ZONE".into(), new_id: "Z-01 (north)".into() };
    // On a stored project the plain route refuses an unreviewed WBS change; the desktop's Review route stages it.
    assert!(s.execute(rename.clone()).is_err());
    assert!(matches!(s.route_for_review(rename.clone()).unwrap(), ReviewRoute::Review(_)), "a WBS code change is reviewed");
    reviewed(&mut s, rename).unwrap();
    let d = s.document();
    assert!(d.input.wbs.iter().any(|w| w.id == "Z-01 (north)" && w.parent.as_deref() == Some("ROOT")));
    assert!(!d.input.wbs.iter().any(|w| w.id == "ZONE"));
    assert_eq!(d.input.wbs.iter().find(|w| w.id == "ZONE.1").unwrap().parent.as_deref(), Some("Z-01 (north)"), "the child follows");
    assert_eq!(d.input.activities.iter().find(|a| a.id == "A100").unwrap().wbs, "Z-01 (north)", "the activity follows");
    assert_eq!(d.input.activities.iter().find(|a| a.id == "B200").unwrap().wbs, "ZONE.1");
    assert_eq!(d.wbs_names["Z-01 (north)"], "Zone one");
    assert!(!d.wbs_names.contains_key("ZONE"));
    assert!(s.undo());
    assert_eq!(snapshot(&s), before, "one Undo takes the whole rename back");
}

#[test]
fn a_wbs_code_rename_is_refused_whole_where_reference_rules_or_sams_keys_forbid_it() {
    let (_w, mut s) = stored();
    let before = snapshot(&s);
    let refusals = [
        (Command::RenameWbsCode { id: "ZONE".into(), new_id: "ZONE.1".into() }, "already exists"),
        (Command::RenameWbsCode { id: "ROOT".into(), new_id: "TOP".into() }, "named by the project"),
        (Command::RenameWbsCode { id: "ZONE".into(), new_id: "x".repeat(41) }, "1–40 characters"),
        (Command::RenameWbsCode { id: "ZONE".into(), new_id: " ZONE2".into() }, "outer spaces"),
        (Command::RenameWbsCode { id: "NONE".into(), new_id: "N2".into() }, "Unknown WBS"),
    ];
    for (command, words) in refusals {
        let error = reviewed(&mut s, command).unwrap_err();
        assert!(error.contains(words), "{words}: {error}");
        assert_eq!(snapshot(&s), before, "a refused rename changes nothing");
    }
}

#[test]
fn a_new_resource_id_carries_assignments_the_primary_mark_and_the_child_resource() {
    let (_w, mut s) = stored();
    let before = snapshot(&s);
    // The standard behaviour allows any character but control characters, up to 255 (real files hold "&", "/" and accents).
    let new_id = "CR-1 / Grue & Ø";
    reviewed(&mut s, Command::RenameResource { id: "CR1".into(), new_id: new_id.into() }).unwrap();
    let d = s.document();
    assert!(d.resource_directory.iter().any(|r| r.id == new_id && r.name == "Crane"));
    assert!(!d.resource_directory.iter().any(|r| r.id == "CR1"));
    assert_eq!(d.resource_directory.iter().find(|r| r.id == "CR1.A").unwrap().parent_id.as_deref(), Some(new_id), "the child resource follows");
    let a = d.input.activities.iter().find(|a| a.id == "A100").unwrap();
    let rows: Vec<_> = a.resources.iter().filter_map(|v| sam_domain::assignments::ResourceAssignment::read(v).ok()).collect();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].resource_id.as_str(), rows[0].planned_units_hours.as_str()), (new_id, "8"), "the assignment follows with its hours");
    assert_eq!(sam_domain::primary_resource::primary_of(a).unwrap().as_deref(), Some(new_id), "the primary resource mark follows");
    assert!(s.undo());
    assert_eq!(snapshot(&s), before, "one Undo takes the whole rename back");
    // Refused whole: an ID in use, one past the standard 255 characters, a control character.
    for (new_id, words) in [("CR1.A".to_owned(), "already exists"), ("r".repeat(256), "1–255 characters"), ("CR\t1".to_owned(), "control characters")] {
        let error = reviewed(&mut s, Command::RenameResource { id: "CR1".into(), new_id }).unwrap_err();
        assert!(error.contains(words), "{words}: {error}");
        assert_eq!(snapshot(&s), before);
    }
}

#[test]
fn an_activity_id_rename_keeps_reference_rules_relationships_follow_and_duplicates_are_refused() {
    let (_w, mut s) = stored();
    let edit = |id: &str| Command::UpsertActivityPrecise {
        previous_id: Some("A100".into()), id: id.into(), name: "Pour footings".into(), wbs: "ZONE".into(),
        duration_hours: sam_domain::schedule::Hours::parse("8").unwrap(), activity_type: None,
    };
    let before = snapshot(&s);
    for (id, words) in [("b200", "already exists"), (&"a".repeat(41)[..], "1–40 characters")] {
        let error = reviewed(&mut s, edit(id)).unwrap_err();
        assert!(error.contains(words), "{words}: {error}");
        assert_eq!(snapshot(&s), before);
    }
    reviewed(&mut s, edit("A100/1")).unwrap();
    let d = s.document();
    assert!(d.input.relationships.iter().any(|r| r.predecessor == "A100/1" && r.successor == "B200"), "the relationship follows");
    let a = d.input.activities.iter().find(|a| a.id == "A100/1").unwrap();
    assert_eq!(a.resources.iter().filter_map(|v| sam_domain::assignments::ResourceAssignment::read(v).ok()).next().unwrap().resource_id, "CR1");
    assert_eq!(d.activity_names["A100/1"], "Pour footings");
}

#[test]
fn the_shared_wbs_and_resource_routes_stage_the_same_renames() {
    let (_w, s) = stored();
    let current = || ProjectRevision { revision: s.revision(), state: s.state().clone() };
    let request: sam_commands::wbs::Request = serde_json::from_value(json!({
        "expected_revision": s.revision(), "changes": [{"command":"rename_wbs_code","id":"ZONE","new_id":"Z1"}],
    })).unwrap();
    let staged = sam_commands::wbs::stage(current(), &request).unwrap();
    assert_eq!(staged.document().input.activities.iter().find(|a| a.id == "A100").unwrap().wbs, "Z1");
    let request: sam_commands::resource_network::Request = serde_json::from_value(json!({
        "expected_revision": s.revision(), "changes": [{"command":"rename_resource","id":"CR1","new_id":"CR9"}],
    })).unwrap();
    let staged = sam_commands::resource_network::stage(current(), &request).unwrap();
    assert!(staged.document().resource_directory.iter().any(|r| r.id == "CR9"));
}

#[test]
fn a_code_or_id_that_is_also_an_activity_id_renames_only_the_element_or_resource() {
    let (_w, mut s) = stored();
    reviewed(&mut s, Command::AddWbs { id: "B200".into(), name: "Same as an activity".into(), parent: "ROOT".into() }).unwrap();
    reviewed(&mut s, Command::AddResource { id: "A100".into(), name: "Same as an activity".into(), resource_type: sam_domain::workspace::ResourceType::Labor }).unwrap();
    reviewed(&mut s, Command::RenameWbsCode { id: "B200".into(), new_id: "W-B200".into() }).unwrap();
    reviewed(&mut s, Command::RenameResource { id: "A100".into(), new_id: "R-A100".into() }).unwrap();
    let d = s.document();
    assert!(d.input.wbs.iter().any(|w| w.id == "W-B200") && d.resource_directory.iter().any(|r| r.id == "R-A100"));
    assert!(d.input.activities.iter().any(|a| a.id == "A100") && d.input.activities.iter().any(|a| a.id == "B200"), "the activities keep their IDs");
    assert!(d.input.relationships.iter().any(|r| r.predecessor == "A100" && r.successor == "B200"));
}
