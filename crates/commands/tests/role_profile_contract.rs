//! Role Profile Options: a role's usage profile is the demand of its primary resources, carries the role's
//! end-of-build testing.
use sam_commands::{Command, Session, lan::ProjectRevision, new_document, resource_network::{self, Request}};
use sam_domain::usage_grid::Timescale;
use sam_domain::usage_profile::{Measure, ProfileRequest, Subject};
use sam_domain::user_preferences::{Change, Preferences, RoleLimitSource, RoleProfileOptions, Settings};
use serde_json::{Value, json};

fn save(record: Value) -> Value {
    json!({"command":"edit_resource_details","edit":{"operation":"save","record":record,"replace":false}})
}
fn setup() -> Session {
    let mut s = Session::new(new_document("RP", "Role profile", "2025-01-06 08:00").unwrap()).unwrap();
    s.execute(Command::UpsertActivity { previous_id: None, id: "A".into(), name: "A".into(), wbs: "ROOT".into(), duration_hours: 16 }).unwrap();
    let r: Request = serde_json::from_value(json!({"expected_revision": s.revision(), "schedule": false, "changes": [
        {"command":"add_resource","id":"L","name":"Labor","resource_type":"labor"},
        {"command":"add_resource","id":"M","name":"Cement","resource_type":"material"},
        {"command":"add_resource_assignment","activity_id":"A","resource_id":"L","planned_units_hours":"16","remaining_units_hours":"16"},
        save(json!({"kind":"sam_resource_role_v1","id":"WELD","name":"Welder"})),
        save(json!({"kind":"sam_resource_proficiency_v1","resource_id":"L","role_id":"WELD","proficiency":"master"})),
        save(json!({"kind":"sam_resource_primary_role_v1","resource_id":"L","role_id":"WELD"}))
    ]})).unwrap();
    let staged = resource_network::stage(ProjectRevision { revision: s.revision(), state: s.state().clone() }, &r).unwrap();
    staged
}

#[test]
fn a_role_profile_is_its_primary_resources_demand_with_the_limit_beside_it() {
    let s = setup();
    let role = ProfileRequest::new(Subject::Role { role_id: "WELD".into() }, Measure::Planned, Timescale::Day);
    let by_role = sam_commands::usage_profile::report_with(s.document(), &role, RoleLimitSource::Dictionary).unwrap();
    let own = ProfileRequest::new(Subject::Resource { resource_id: "L".into() }, Measure::Planned, Timescale::Day);
    let by_resource = sam_commands::usage_profile::report(s.document(), &own).unwrap();
    let a: Vec<_> = by_role.points.iter().map(|p| p.units_hours.clone()).collect();
    let b: Vec<_> = by_resource.points.iter().map(|p| p.units_hours.clone()).collect();
    assert_eq!(a, b);
    assert_eq!(by_role.limit_hours.as_ref().unwrap().len(), by_role.points.len());
    assert_eq!(by_role.over_limit.len(), by_role.points.len());
    assert_eq!(by_role.contributors.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["L"]);
    // A resource profile carries no limit.
    assert!(by_resource.limit_hours.is_none() && by_resource.over_limit.is_empty());
}

#[test]
fn an_unknown_role_is_refused_and_reads_are_read_only() {
    let s = setup();
    let before = s.revision();
    let request = ProfileRequest::new(Subject::Role { role_id: "NOPE".into() }, Measure::Remaining, Timescale::Week);
    assert!(sam_commands::usage_profile::report_with(s.document(), &request, RoleLimitSource::Dictionary).unwrap_err().contains("role"));
    assert_eq!(s.revision(), before);
}

#[test]
fn role_profile_options_change_only_through_preview_and_commit() {
    let saved = Preferences { revision: 0, settings: Settings::default() };
    let mut next = saved.settings.clone();
    next.role_profile = RoleProfileOptions { show_limit: false, show_cumulative: true, ..RoleProfileOptions::default() };
    let change = Change { expected_revision: 0, settings: next };
    let err = saved.approved(&change, None).unwrap_err();
    assert!(err.contains("Preview and Commit"), "{err}");
    let preview = saved.preview(&change).unwrap();
    assert!(preview.lines.iter().any(|l| l.starts_with("Role Profile Options")));
    let committed = saved.approved(&change, Some(&preview.preview_sha256)).unwrap();
    assert!(!committed.preferences.settings.role_profile.show_limit);
    // A wrong hash and a stale revision write nothing.
    assert!(saved.approved(&change, Some("wrong")).is_err());
    let stale = Change { expected_revision: 3, ..change };
    assert!(saved.preview(&stale).is_err());
}
