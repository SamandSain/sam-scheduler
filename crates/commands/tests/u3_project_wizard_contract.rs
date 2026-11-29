use sam_commands::{new_project, Session};
use sam_domain::{
    eps, obs,
    new_project::{Placement, Request},
    project_record::effective,
};
use sam_storage::Workspace;
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }

#[test]
fn new_project_requires_confirmation_and_commits_only_the_reviewed_directory_and_dates() {
    let temp = test_temp::TempDir::new();
    let file = temp.path().join("u3-project.db");
    let mut workspace = Workspace::create(&file).unwrap();
    let eps_node = |name: &str| eps::Node { name: name.into(), parent_source_id: None };
    let eps_change = |expected_revision, name| eps::Change {
        expected_revision,
        nodes: [("PORTFOLIO".into(), eps_node(name))].into(),
        placements: Default::default(), remove_nodes: vec![], remove_placements: vec![], order: None,
    };
    workspace.apply_eps(eps_change(0, "Portfolio")).unwrap();
    workspace.apply_obs(&obs::Change {
        upsert: [("MGR".into(), obs::Node { name: "Delivery".into(), ..Default::default() })].into(),
..Default::default()
    }).unwrap();
    let mut request = Request {
        id: "WIZARD".into(), name: "Reviewed project".into(),
        planned_start: "2027-02-02 08:00".into(), confirmed_start: String::new(),
        must_finish_by: Some("2027-04-01 17:00".into()),
        placement: Some(Placement { namespace: None, node: "PORTFOLIO".into() }),
        manager: Some("MGR".into()), rate_type: 4,
    };
    assert!(new_project::state(&request).is_err());
    request.confirmed_start.clone_from(&request.planned_start);
    let state = new_project::state(&request).unwrap();
    let first = workspace.preview_new_project(&request, &state).unwrap();
    assert!(workspace.list().unwrap().is_empty());
    assert!(workspace.commit_new_project(&request, &state, "mismatch").is_err());
    workspace.apply_eps(eps_change(1, "Capital works")).unwrap();
    assert!(workspace.commit_new_project(&request, &state, &first.preview_sha256).is_err());
    assert!(workspace.list().unwrap().is_empty());
    assert!(workspace.eps_directory().unwrap().placements.is_empty());
    assert!(workspace.local_project_creation_dates().unwrap().is_empty());
    let latest = workspace.preview_new_project(&request, &state).unwrap();
    let receipt = workspace.commit_new_project(&request, &state, &latest.preview_sha256).unwrap();
    assert_eq!(receipt.revision, 1);
    assert!(workspace.commit_new_project(&request, &state, &latest.preview_sha256).is_err());
    drop(workspace);
    let workspace = Workspace::open_read_only(&file).unwrap();
    let saved = Session::open(&workspace, &receipt.project).unwrap();
    let project = &saved.document().input.project;
    assert_eq!(project.planned_start, request.confirmed_start);
    assert_eq!(project.data_date, request.confirmed_start);
    assert_eq!(project.must_finish_by, request.must_finish_by);
    assert_eq!(effective(saved.document()).default_rate_type, Some(4));
    assert_eq!(effective(saved.document()).responsible_managers["project"], "MGR");
    assert_eq!(workspace.eps_directory().unwrap().placements["WIZARD"], "PORTFOLIO");
    let dates = workspace.local_project_creation_dates().unwrap();
    let creation = sam_domain::planner_profiles::ProjectCreation::from_source(None, Some(&dates["WIZARD"]));
    assert!(creation.date_added.is_some());
}
