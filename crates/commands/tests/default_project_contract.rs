//! STRUCTURE-018: the default project of an open project group. Written for the end-of-build
//! testing; not run while building.
use sam_commands::{Session, new_document, project_group};

fn member(id: &str, date: &str) -> Session {
    Session::new(new_document(id, id, date).unwrap()).unwrap()
}

#[test]
fn a_default_needs_two_open_projects_and_must_be_one_of_them() {
    assert!(project_group::set_default_project(&["A"], "A").unwrap_err().contains("at least two"));
    assert!(project_group::set_default_project(&["A", "B"], "C").unwrap_err().contains("not an open project"));
    assert_eq!(project_group::set_default_project(&["A", "B"], "B").unwrap(), "B");
}

#[test]
fn the_default_falls_back_when_its_project_closes_and_returns_to_first_open() {
    assert_eq!(project_group::default_after_change(&["A", "B", "C"], Some("B")).as_deref(), Some("B"));
    assert_eq!(project_group::default_after_change(&["A", "C"], Some("B")).as_deref(), Some("A"));
    assert_eq!(project_group::default_after_change(&["C", "A"], None).as_deref(), Some("C"));
    assert_eq!(project_group::default_after_change(&[], Some("B")), None);
}

#[test]
fn the_report_names_each_members_own_dates_and_option_agreement_and_changes_nothing() {
    let a = member("A", "2036-03-03 08:00");
    let mut b = member("B", "2036-04-07 08:00");
    let mut doc = b.document().clone();
    doc.settings.float_end_date = "all_projects".into();
    b = Session::new(doc).unwrap();
    let before = (serde_json::to_vec(a.state()).unwrap(), serde_json::to_vec(b.state()).unwrap());
    let report = project_group::default_report(&[&a, &b], "A").unwrap();
    assert_eq!(report.default_project, "A");
    assert_eq!(report.members.len(), 2);
    assert!(report.members[0].is_default && report.members[0].options_match_default);
    assert!(!report.members[1].is_default && !report.members[1].options_match_default);
    assert_eq!(report.members[1].data_date, "2036-04-07 08:00");
    assert_eq!(report.members[1].edits_owned_by, "B");
    // The other default gives the opposite agreement.
    let other = project_group::default_report(&[&a, &b], "B").unwrap();
    assert!(!other.members[0].options_match_default && other.members[1].options_match_default);
    assert_eq!(before, (serde_json::to_vec(a.state()).unwrap(), serde_json::to_vec(b.state()).unwrap()));
    // Each project's own default_project stays its own ID.
    assert_eq!(a.document().settings.default_project, "A");
    assert_eq!(b.document().settings.default_project, "B");
}

#[test]
fn a_single_project_gets_no_report() {
    let a = member("A", "2036-03-03 08:00");
    assert!(project_group::default_report(&[&a], "A").is_err());
}
