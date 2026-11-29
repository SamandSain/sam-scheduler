use sam_domain::{
    global_change::Rule,
    layouts::FilterOperator,
    planner_profiles::{self as profiles, Change, Column, Layout, Listing, ProjectFilter, Request, Scope, Selection, View},
};
use sam_storage::Workspace;
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }

fn rule(name: &str) -> Rule {
    serde_json::from_value(serde_json::json!({
        "id": "RENAME", "name": name, "match_mode": "all",
        "then": [{"field": "activity_name", "operator": "append", "value": "!"}]
    })).unwrap()
}

#[test]
fn layout_views_reopen_with_their_own_columns_group_and_page_setup() {
    let temp = test_temp::TempDir::new();
    let file = temp.path().join("u3-profiles.db");
    let mut workspace = Workspace::create(&file).unwrap();
    let mut saved = Vec::new();
    for (index, view) in [View::Projects, View::Wbs, View::Assignments].into_iter().enumerate() {
        let mut layout = Layout::standard(view);
        layout.columns.reverse();
        layout.group = layout.columns.first().copied();
        if view == View::Projects {
            layout.group_then.push(Column::Eps);
            layout.columns.push(Column::ProjectCount);
            layout.project_filters.insert("October".into(), ProjectFilter {
                field: Column::DateAdded, operator: FilterOperator::IsBetween,
                value: "2026-10-01".into(), high_value: "2026-10-31".into(),
            });
            layout.active_project_filter = Some("October".into());
        }
        layout.grand_totals = true;
        layout.page.landscape = index % 2 == 0;
        let request = Request {
            scope: Scope::CurrentUser, expected_revision: index as i64,
            change: Change::SaveLayout { view, name: "Weekly".into(), layout: layout.clone(), replace: false },
        };
        let review = workspace.preview_planner_profiles(&request).unwrap();
        assert_eq!(workspace.planner_profiles().unwrap().personal.revision, index as i64);
        assert!(workspace.commit_planner_profiles(&request, "different").is_err());
        assert_eq!(workspace.planner_profiles().unwrap().personal.revision, index as i64);
        assert_eq!(workspace.commit_planner_profiles(&request, &review.preview_sha256).unwrap(), review);
        assert!(workspace.commit_planner_profiles(&request, &review.preview_sha256).is_err());
        assert_eq!(workspace.planner_profiles().unwrap().personal, review.after);
        saved.push((view, layout));
    }
    drop(workspace);
    let listing = Workspace::open_read_only(&file).unwrap().planner_profiles().unwrap();
    let selected = Selection { scope: Scope::CurrentUser, name: "Weekly".into() };
    for (view, layout) in saved {
        assert_eq!(listing.layout(view, &selected), Some(&layout));
    }
}

#[test]
fn personal_rule_shadows_global_for_one_user_and_lost_publish_permission_refuses() {
    let request = |scope, name| Request {
        scope, expected_revision: 0, change: Change::SaveRules { rules: vec![rule(name)], replace: false },
    };
    let blank = Listing::default();
    let publish = request(Scope::Everyone, "Global");
    let preview = profiles::preview(&blank, "alice", true, &publish).unwrap();
    assert!(profiles::preview(&blank, "alice", false, &publish).is_err());
    assert!(blank.everyone.rules.is_empty());
    let mut bob = Listing { personal: Default::default(), everyone: preview.after };
    let mut alice = bob.clone();
    let personal = request(Scope::CurrentUser, "Personal");
    alice.personal = profiles::preview(&alice, "alice", false, &personal).unwrap().after;
    assert_eq!(alice.rule("rename").unwrap().name, "Personal");
    assert_eq!(bob.rule("RENAME").unwrap().name, "Global");
    let stale = Request { scope: Scope::Everyone, expected_revision: 0, change: Change::DeleteRule { id: "RENAME".into() } };
    assert!(profiles::preview(&bob, "bob", true, &stale).is_err());
    bob.personal = Default::default();
    assert_eq!(bob.rule("RENAME"), Some(&rule("Global")));
}
