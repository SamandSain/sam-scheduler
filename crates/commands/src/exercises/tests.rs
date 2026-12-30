use super::*;
use crate::{Session, new_document};
use serde_json::{Value, json};

fn run(s: &mut Session, command: Value) { s.execute(serde_json::from_value(command).unwrap()).unwrap(); }

/// A project of activities (ID, name, hours) and finish-to-start relationships.
fn project(id: &str, activities: &[(&str, &str, u32)], links: &[(&str, &str)]) -> Session {
    let mut s = Session::new(new_document(id, "Riverside Footbridge", "2027-01-04 08:00").unwrap()).unwrap();
    for (id, name, hours) in activities { run(&mut s, json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": name, "wbs": "ROOT", "duration_hours": hours})); }
    for (before, after) in links { run(&mut s, json!({"command": "link", "predecessor": before, "successor": after})); }
    s.schedule().unwrap();
    s
}

const WORK: [(&str, &str, u32); 4] = [("A1000", "Excavate", 40), ("A1010", "Pour footings", 24), ("A1020", "Set beams", 16), ("A1030", "Lay deck", 32)];
const LINKS: [(&str, &str); 3] = [("A1000", "A1010"), ("A1010", "A1020"), ("A1020", "A1030")];

fn found(answer: &Session, handed: &Session) -> Different { compare(Some(answer.state()), handed.state()).unwrap().different.unwrap() }
fn rows(found: &Different) -> Vec<(&str, &str, &str, &str)> { found.rows.iter().map(|r| (r.activity.as_str(), r.what.as_str(), r.before.as_str(), r.after.as_str())).collect() }

#[test]
fn the_same_work_with_other_numbers_is_the_same() {
    let answer = project("ANSWER", &WORK, &LINKS);
    // Entered in another order, so every ID stands for something else, and a name with a capital letter and a space more.
    let handed = project("EX4-ANA", &[("A1000", "Lay  Deck", 32), ("A1010", "Excavate", 40), ("A1020", "Set beams", 16), ("A1030", "Pour footings", 24)],
        &[("A1010", "A1030"), ("A1030", "A1020"), ("A1020", "A1000")]);
    let same = found(&answer, &handed);
    assert_eq!((same.words().as_str(), rows(&same)), ("nothing", vec![]));
    let all = compare(Some(answer.state()), handed.state()).unwrap();
    assert_eq!(all.finish, finish(answer.state()));
    assert!(all.finish.is_some());
}

#[test]
fn nobody_is_left_alone_when_the_groups_are_mixed() {
    let sizes = |people: usize, size: u32| { let mut n = std::collections::BTreeMap::new(); for g in mixed(people, size) { *n.entry(g).or_insert(0) += 1; } n.into_values().collect::<Vec<usize>>() };
    assert_eq!((sizes(9, 4), sizes(12, 3), sizes(3, 4), sizes(5, 2), sizes(1, 3)), (vec![5, 4], vec![3, 3, 3, 3], vec![3], vec![3, 2], vec![1]));
    for people in 2..60 { for size in 2..8 { assert!(sizes(people, size).iter().all(|n| *n >= 2), "{people} people in groups of {size}: {:?}", sizes(people, size)); } }
    assert!(mixed(0, 3).is_empty());
}

#[test]
fn a_copy_made_in_a_class_says_so_in_its_notebook() {
    let start = project("BRIDGE", &WORK, &LINKS);
    let mark = Class { school: "Riverside College".into(), course: String::new(), links: false, own_projects: false }.mark();
    let copy = own_copy(start.state(), "EX1-DANA", "Exercise 1: Dana", Some(&mark)).unwrap();
    assert_eq!((mark_of(&copy.document).as_deref(), mark_of(&start.state().document)), (Some("Made in class at Riverside College"), None));
    // And it goes along in the file other programs read.
    let xer = String::from_utf8_lossy(&sam_exchange::project_export::export(&copy.document, "2027-01-04", "USD").unwrap().bytes).into_owned();
    assert!(xer.contains("Made in class at Riverside College"), "in the notebook of the XER");
    // How the class works on it is not said while everybody works alone, so servers and programs of before read it as they did.
    let alone = Exercise { id: 1, name: "Exercise 1".into(), by: "rana".into(), open: true, way: Way::Alone, with: vec![], yours: None, teaching: None };
    assert_eq!(serde_json::to_value(&alone).unwrap(), json!({"id": 1, "name": "Exercise 1", "by": "rana", "open": true}));
}

#[test]
fn what_differs_is_counted_by_kind_and_named() {
    let answer = project("ANSWER", &WORK, &LINKS);
    // A name with a mistake in it is known by its ID; one relationship leads elsewhere, one has a lag.
    let mut handed = project("EX4-BILAL", &[("A1000", "Excavate", 40), ("A1010", "Poor footings", 32), ("A1020", "Set beams", 16), ("A1030", "Lay deck", 32)], &[("A1000", "A1010"), ("A1000", "A1020")]);
    run(&mut handed, json!({"command": "add_relationship", "predecessor": "A1020", "successor": "A1030", "relationship_type": "SS", "lag_hours": 8}));
    let bilal = found(&answer, &handed);
    assert_eq!(bilal.words(), "3 relationships, 1 duration, 1 name");
    assert_eq!(rows(&bilal), [
        ("A1010", "Original Duration", "24 h", "32 h"), ("A1010", "Activity Name", "Pour footings", "Poor footings"),
        ("A1020", "Relationship", "", "Excavate FS"), ("A1020", "Relationship", "Pour footings FS", ""), ("A1030", "Relationship", "Set beams FS", "Set beams SS +8 h"),
    ]);
}

#[test]
fn missing_and_extra_activities_keep_their_own_numbers() {
    let answer = project("ANSWER", &WORK, &LINKS);
    // Pour footings is missing. Its number belongs to something the answer does not have.
    let handed = project("EX4-CHEN", &[("A1000", "Excavate", 40), ("A1010", "Order steel", 8), ("A1020", "Set beams", 16), ("A1030", "Lay deck", 32)], &[("A1000", "A1020"), ("A1020", "A1030")]);
    let chen = found(&answer, &handed);
    // The number is the only thing the two have in common, and it is enough: the name and the duration are other ones.
    assert_eq!(chen.words(), "3 relationships, 1 duration, 1 name");
    let fewer = project("EX4-DORA", &[("A1000", "Excavate", 40), ("A1020", "Set beams", 16), ("A1030", "Lay deck", 32), ("B1", "Order steel", 8)], &[("A1000", "A1020"), ("A1020", "A1030")]);
    let dora = found(&answer, &fewer);
    assert_eq!(dora.words(), "2 activities, 3 relationships");
    assert_eq!(rows(&dora)[..1], [("A1010", "Missing", "", "")]);
    assert_eq!(rows(&dora).last().unwrap(), &("B1", "Added", "", ""));
}

#[test]
fn without_an_answer_there_is_only_the_finish() {
    let mut handed = project("EX4-ANA", &WORK, &LINKS);
    let all = compare(None, handed.state()).unwrap();
    assert!(all.finish.is_some() && all.different.is_none());
    run(&mut handed, json!({"command": "upsert_activity", "previous_id": "A1000", "id": "A1000", "name": "Excavate", "wbs": "ROOT", "duration_hours": 8}));
    assert_eq!(compare(None, handed.state()).unwrap().finish, None, "changed and not scheduled again");
}

#[test]
fn a_copy_is_named_after_the_exercise_and_the_person() {
    assert_eq!(copy_id(4, "bilal.haddad", 20, 0), "EX4-BILALHADDAD");
    assert_eq!(copy_id(4, "bilal.haddad", 20, 1), "EX4-BILALHADDAD-2");
    assert_eq!(copy_id(12, "a-very-long-account-name", 12, 0), "EX12-AVERYLO");
    assert_eq!(copy_id(12, "a-very-long-account-name", 12, 9), "EX12-AVER-10");
    assert_eq!([copy_id(3, "\u{5f20}", 20, 0), copy_id(3, "\u{5f20}", 20, 1)], ["EX3-1", "EX3-2"]);
}

#[test]
fn a_copy_of_an_imported_project_belongs_to_nobody_else() {
    let xer = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/tests/fixtures/maple-grove-1-march.xer");
    let context = sam_exchange::project_import::ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true };
    let mut start = Session::new(crate::preview_workspace_xer(&xer, sam_exchange::TextEncoding::Windows1252, context).unwrap().remove(0).document).unwrap();
    start.schedule().unwrap();
    let copy = own_copy(start.state(), "EX1-DANA", "Exercise 1: Dana", None).unwrap();
    assert_eq!((copy.document.input.project.id.as_str(), copy.document.name.as_str()), ("EX1-DANA", "Exercise 1: Dana"));
    assert!(crate::lan::project_read_scope(&copy).unwrap().is_empty(), "a student who has only this project can open it");
    // It is the same work, with its dates, and can be scheduled and copied again.
    assert_eq!(compare(Some(start.state()), &copy).unwrap(), Found { finish: finish(start.state()), different: Some(Different::default()) });
    let mut own = Session::from_persisted_state(copy, 1).unwrap();
    own.schedule().unwrap();
    assert_eq!(finish(own.state()), finish(start.state()));
    assert!(crate::lan::project_read_scope(&own_copy(own.state(), "EX2-DANA", "Again", None).unwrap()).unwrap().is_empty());
}
