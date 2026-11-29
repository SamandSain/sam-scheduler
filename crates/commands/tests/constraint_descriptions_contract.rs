//! N19: descriptions on the primary and secondary constraints with who changed them and when (the 26.10 release, built
//! from the standard release notes "descriptions on primary and secondary constraints, with who changed them and
//! when"; unconfirmed until SAM is compared with the 26.10 release). Written for the end-of-build testing; not run when
//! written. Calendar: Monday to Friday 08:00-12:00 and 13:00-17:00; Data Date Monday 2027-01-04 08:00.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use sam_commands::{activity_network, constraint_descriptions, lan::{preview_identity, ProjectRevision}, new_document, Command, ReviewRoute, Session};
use sam_domain::activity_details;
use serde_json::{json, Value};

type Slots = [Option<(String, String, String)>; 2];

/// A standard-rules project with tasks A and B, not yet saved.
fn seeded() -> Session {
    let mut doc = new_document("CD", "Descriptions", "2027-01-04 08:00").unwrap();
    doc.settings.calculation_rules = Some(sam_engine::compat::RULES.into());
    doc.settings.origin = "Hand written project".into();
    let mut s = Session::new(doc).unwrap();
    for id in ["A", "B"] {
        reviewed_seed::run(&mut s, json!({"command":"upsert_typed_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":16,"activity_type":"task_dependent"}));
    }
    s
}
/// The same project as saved revision 1.
fn base() -> Session {
    Session::from_persisted_state(seeded().state().clone(), 1).unwrap()
}
/// The reviewed activity-network route as `actor`.
fn stage(s: &Session, actor: &str, changes: Value) -> Result<Session, String> {
    let request: activity_network::Request =
        serde_json::from_value(json!({"expected_revision": s.revision(), "changes": changes})).unwrap();
    constraint_descriptions::with_actor(actor, || {
        activity_network::stage(ProjectRevision { revision: s.revision(), state: s.state().clone() }, &request)
    })
}
/// A staged session as the next saved revision.
fn saved(s: Session) -> Session {
    Session::from_persisted_state(s.state().clone(), s.revision() + 1).unwrap()
}
fn described(s: &Session, id: &str) -> Slots {
    constraint_descriptions::of_activity(s.document(), id).unwrap()
}
fn set(id: &str, primary: Value, secondary: Value) -> Value {
    json!([{"command": "set_activity_constraints", "id": id, "primary": primary, "secondary": secondary}])
}
fn after(date: &str, description: Option<&str>) -> Value {
    let mut v = json!({"kind": "start_on_or_after", "date": date});
    if let Some(text) = description { v["description"] = json!(text); }
    v
}
fn before(date: &str, description: Option<&str>) -> Value {
    let mut v = json!({"kind": "finish_on_or_before", "date": date});
    if let Some(text) = description { v["description"] = json!(text); }
    v
}
/// A with a described primary and secondary, saved, as planner-a.
fn with_pair() -> Session {
    saved(stage(&base(), "planner-a", set("A", after("2027-01-06 08:00", Some("Crane booked")),
        before("2027-01-12 17:00", Some("Client deadline\nsee letter 14")))).unwrap())
}

#[test]
fn descriptions_are_kept_per_slot_with_who_changed_them_and_when() {
    let s = with_pair();
    let [primary, secondary] = described(&s, "A");
    let (text, by, at) = primary.unwrap();
    assert_eq!((text.as_str(), by.as_str()), ("Crane booked", "planner-a"));
    assert!(chrono::NaiveDateTime::parse_from_str(&at, "%Y-%m-%dT%H:%M:%SZ").is_ok(), "{at}");
    assert_eq!(secondary.unwrap().0, "Client deadline\nsee letter 14");
    // A type or date change without a description keeps the description and who changed it.
    let kept = described(&s, "A");
    let s = saved(stage(&s, "planner-b", set("A", after("2027-01-07 08:00", None), before("2027-01-12 17:00", None))).unwrap());
    assert_eq!(described(&s, "A"), kept);
    // The same text again records nothing new; a new text records its author.
    let s = saved(stage(&s, "planner-b", set("A", after("2027-01-07 08:00", Some("Crane booked")), before("2027-01-12 17:00", None))).unwrap());
    assert_eq!(described(&s, "A"), kept);
    let s = saved(stage(&s, "planner-b", set("A", after("2027-01-07 08:00", Some("Crane moved")), before("2027-01-12 17:00", None))).unwrap());
    let [primary, secondary] = described(&s, "A");
    assert_eq!(primary.as_ref().map(|p| (p.0.as_str(), p.1.as_str())), Some(("Crane moved", "planner-b")));
    assert_eq!(secondary, kept[1]);
    // An empty text clears one description; dropping the secondary removes its description; no primary clears both.
    let s = saved(stage(&s, "planner-c", set("A", after("2027-01-07 08:00", Some("")), before("2027-01-12 17:00", None))).unwrap());
    let [primary, secondary] = described(&s, "A");
    assert!(primary.is_none() && secondary.is_some());
    let s = saved(stage(&s, "planner-c", set("A", after("2027-01-07 08:00", None), Value::Null)).unwrap());
    assert_eq!(described(&s, "A"), [None, None]);
    let s = saved(stage(&s, "planner-c", set("A", after("2027-01-07 08:00", Some("Again")), Value::Null)).unwrap());
    let s = saved(stage(&s, "planner-c", set("A", Value::Null, Value::Null)).unwrap());
    assert_eq!(described(&s, "A"), [None, None]);
    assert!(s.document().input.activities.iter().find(|a| a.id == "A").unwrap().constraints.is_empty());
}

#[test]
fn single_constraint_commands_keep_or_drop_descriptions_with_their_slots() {
    let s = with_pair();
    // Moving the Start On or After keeps a secondary that still pairs, and both descriptions.
    let s = saved(stage(&s, "planner-b", json!([{"command": "start_on_or_after", "id": "A", "date": "2027-01-08 08:00"}])).unwrap());
    assert!(described(&s, "A").iter().all(Option::is_some));
    // Start On takes no secondary: the secondary and its description go, the primary's description stays.
    let s = saved(stage(&s, "planner-b", json!([{"command": "start_on", "id": "A", "date": "2027-01-08 08:00"}])).unwrap());
    let [primary, secondary] = described(&s, "A");
    assert_eq!(primary.map(|p| p.0), Some("Crane booked".to_owned()));
    assert!(secondary.is_none());
    // No date clears the constraint and its description.
    let s = saved(stage(&s, "planner-b", json!([{"command": "start_on", "id": "A", "date": null}])).unwrap());
    assert_eq!(described(&s, "A"), [None, None]);
}

#[test]
fn refusals_stage_nothing() {
    let s = with_pair();
    let state = json!(s.state());
    for (changes, needle) in [
        (set("B", after("2027-01-06 08:00", Some("x".repeat(4001).as_str())), Value::Null), "4000 bytes"),
        (set("B", after("2027-01-06 08:00", Some("bell\u{7}")), Value::Null), "control characters"),
        (json!([{"command": "edit_activity_details", "edit": {"operation": "save", "replace": false, "record": {
            "kind": "sam_constraint_description_v1", "activity_id": "B", "slot": "primary", "description": "Forged",
            "changed_by": "someone-else", "changed_at": "2027-01-01T00:00:00Z"}}}]), "with its constraint"),
    ] {
        let e = stage(&s, "planner-a", changes).err().unwrap_or_else(|| panic!("expected a refusal containing {needle:?}"));
        assert!(e.contains(needle), "{needle:?} not in {e:?}");
        assert_eq!(json!(s.state()), state);
    }
    // The ordinary route cannot change a description: it is an activity detail only a reviewed stage may write.
    let mut generic = Session::from_persisted_state(s.state().clone(), s.revision()).unwrap();
    let command: Command = serde_json::from_value(json!({"command": "set_activity_constraints", "id": "A",
        "primary": after("2027-01-06 08:00", Some("Changed directly")), "secondary": before("2027-01-12 17:00", None)})).unwrap();
    assert!(generic.execute(command).is_err());
    assert_eq!(json!(generic.state()), state);
    // A description needs its slot's constraint, and a project with a retained source keeps none.
    let mut orphan = s.document().clone();
    orphan.activity_details.push(json!({"kind": "sam_constraint_description_v1", "activity_id": "B", "slot": "primary",
        "description": "No constraint", "changed_by": "planner-a", "changed_at": "2027-01-01T00:00:00Z"}));
    assert!(activity_details::validate(&orphan).unwrap_err().contains("no primary constraint"));
    let mut sourced = s.document().clone();
    let bytes = b"ERMHDR\t22.12\r\n%T\tPROJECT\r\n%F\tproj_id\r\n%R\t1\r\n%E\r\n".to_vec();
    sourced.source_xer = Some(sam_domain::workspace::XerSource { encoding: "utf8".into(), sha256: sam_domain::sha256(&bytes), bytes });
    assert_eq!(activity_details::validate(&sourced).unwrap_err(), activity_details::CONSTRAINT_DESCRIPTION_SOURCE_REFUSAL);
}

#[test]
fn preview_identity_leaves_out_who_and_when_but_not_the_text() {
    let s = base();
    let request = set("A", after("2027-01-06 08:00", Some("Crane booked")), Value::Null);
    let a = stage(&s, "planner-a", request.clone()).unwrap();
    let b = stage(&s, "planner-b", request).unwrap();
    assert_ne!(described(&a, "A")[0].as_ref().unwrap().1, described(&b, "A")[0].as_ref().unwrap().1);
    let identity = |x: &Session| preview_identity([(x.revision(), x.state())]).unwrap();
    assert_eq!(identity(&a), identity(&b));
    let c = stage(&s, "planner-a", set("A", after("2027-01-06 08:00", Some("Crane moved")), Value::Null)).unwrap();
    assert_ne!(identity(&a), identity(&c));
}

#[test]
fn preview_commit_and_reopen_keep_the_description_and_a_stale_request_writes_nothing() {
    let tmp = test_temp::TempDir::new();
    let mut db = sam_storage::Workspace::create(&tmp.path().join("cd.db")).unwrap();
    let mut initial = seeded();
    initial.save(&mut db).unwrap();
    let s = Session::open(&db, "CD").unwrap();
    let request: activity_network::Request = serde_json::from_value(json!({"expected_revision": s.revision(),
        "changes": set("A", after("2027-01-06 08:00", Some("Crane booked")), Value::Null)})).unwrap();
    let current = || ProjectRevision { revision: s.revision(), state: s.state().clone() };
    // Preview, then Commit restages (as the server and the CLI do) as the same account, later.
    let preview = constraint_descriptions::with_actor("planner-a", || activity_network::stage(current(), &request)).unwrap();
    let preview_sha = preview_identity([(preview.revision(), preview.state())]).unwrap();
    let mut commit = constraint_descriptions::with_actor("planner-a", || activity_network::stage(current(), &request)).unwrap();
    assert_eq!(preview_identity([(commit.revision(), commit.state())]).unwrap(), preview_sha);
    let approved = serde_json::to_vec(commit.state()).unwrap();
    commit.save(&mut db).unwrap();
    let reopened = Session::open(&db, "CD").unwrap();
    assert_eq!(serde_json::to_vec(reopened.state()).unwrap(), approved);
    assert_eq!(described(&reopened, "A")[0].as_ref().map(|p| (p.0.as_str(), p.1.as_str())), Some(("Crane booked", "planner-a")));
    // The same request is now stale: refused before anything is staged, and the store keeps its history.
    let history = db.history("CD").unwrap();
    assert!(activity_network::stage(ProjectRevision { revision: reopened.revision(), state: reopened.state().clone() }, &request).is_err());
    assert_eq!(db.history("CD").unwrap(), history);
}

#[test]
fn the_desktop_review_applies_a_description_after_time_moves_on() {
    let s = base();
    let command: Command = serde_json::from_value(json!({"command": "set_activity_constraints", "id": "A",
        "primary": after("2027-01-06 08:00", Some("Crane booked"))})).unwrap();
    let mut desktop = Session::from_persisted_state(s.state().clone(), s.revision()).unwrap();
    let ReviewRoute::Review(preview) = desktop.route_for_review(command).unwrap() else {
        panic!("a description goes through Review Changes")
    };
    // Apply reruns the command, which records the time again; the review identity leaves it out.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    desktop.apply_review_preview(preview).unwrap();
    assert_eq!(described(&desktop, "A")[0].as_ref().map(|p| p.0.as_str()), Some("Crane booked"));
}

#[test]
fn a_description_only_change_leaves_the_schedule_as_it_was() {
    let mut plain = saved(stage(&base(), "planner-a", set("A", after("2027-01-06 08:00", None), Value::Null)).unwrap());
    plain.schedule().unwrap();
    let plain = saved(plain);
    let mut described_ = saved(stage(&plain, "planner-a", set("A", after("2027-01-06 08:00", Some("Crane booked")), Value::Null)).unwrap());
    described_.schedule().unwrap();
    let results = |s: &Session| json!(s.state().calculation.as_ref().unwrap().activities);
    assert_eq!(results(&described_), results(&plain));
}

#[test]
fn descriptions_follow_an_id_change_and_go_with_a_deleted_activity() {
    let s = with_pair();
    let s = saved(stage(&s, "planner-a", json!([{"command": "upsert_activity_precise", "previous_id": "A", "id": "A2",
        "name": "A", "wbs": "ROOT", "duration_hours": 16, "activity_type": null}])).unwrap());
    assert!(described(&s, "A2").iter().all(Option::is_some));
    assert_eq!(described(&s, "A"), [None, None]);
    let s = saved(stage(&s, "planner-a", json!([{"command": "delete_activity", "id": "A2"}])).unwrap());
    assert!(!s.document().activity_details.iter().any(|v| v["kind"] == activity_details::CONSTRAINT_DESCRIPTION_KIND));
}

#[test]
fn the_new_project_xer_leaves_descriptions_out_and_says_so() {
    let mut s = with_pair();
    s.schedule().unwrap();
    let written = sam_exchange::project_export::export(s.document(), "2027-01-04", "USD").unwrap();
    assert!(written.report.warnings.iter().any(|w| w.contains("2 constraint descriptions")), "{:?}", written.report.warnings);
    assert!(!String::from_utf8_lossy(&written.bytes).contains("Crane booked"));
}
