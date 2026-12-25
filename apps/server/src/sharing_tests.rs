//! What a guest may ask for, route by route.
use super::*;
use crate::authz::route_need;

fn may(guest: Guest, method: Method, pattern: &str) -> bool { admit(guest, route_need(pattern).unwrap(), pattern, &method).is_ok() }

#[test]
fn a_guest_has_projects_and_nothing_else_of_the_company() {
    use Guest::{Link, Person};
    let (get, post) = (Method::GET, Method::POST);
    for (method, pattern, person, link) in [
        (&get, "/api/v1/projects", true, true),
        (&get, "/api/v1/projects/{id}", true, true),
        (&get, "/api/v1/projects/{id}/live", true, true),
        (&get, "/api/v1/projects/{id}/sharing", true, true),
        (&get, "/api/v1/projects/{id}/layouts", true, true),
        (&get, "/api/v1/projects/{id}/discussion", true, false),
        (&get, "/api/v1/projects/{id}/discussion-summary", true, false),
        (&get, "/api/v1/projects/{id}/revisions", true, false),
        (&get, "/api/v1/projects/{id}/revisions/{revision}", true, false),
        (&post, "/api/v1/projects/{id}/check-schedule", true, true),
        (&post, "/api/v1/projects/{id}/activity-network", true, false),
        (&post, "/api/v1/projects/{id}/activity-network-preview", true, false),
        (&post, "/api/v1/projects/{id}/undo", true, false),
        (&post, "/api/v1/projects/{id}/sharing", true, false),
        (&post, "/api/v1/projects/{id}/discussion", true, false),
        (&post, "/api/v1/projects/{id}/layouts-own", true, false),
        (&post, "/api/v1/projects/{id}/copy", false, false),
        (&post, "/api/v1/projects/{id}/copy-preview", false, false),
        (&post, "/api/v1/projects/{id}/lock-exclusive", false, false),
        (&get, "/api/v1/projects/{id}/lock", true, true),
        (&get, "/api/v1/projects/{id}/issue-notify-members", false, false),
        (&post, "/api/v1/projects/{id}/rename", false, false),
        (&post, "/api/v1/projects/{id}/delete", false, false),
        (&post, "/api/v1/links/open", true, false),
        (&get, "/api/v1/me/preferences", true, true),
        (&post, "/api/v1/me/preferences", true, false),
        (&post, "/api/v1/session/logout", true, true),
        (&get, "/api/v1/currencies", true, true),
        (&get, "/api/v1/obs", false, false),
        (&get, "/api/v1/enterprise-codes", false, false),
        (&get, "/api/v1/funding-dictionary", false, false),
        (&get, "/api/v1/portfolios", false, false),
        (&get, "/api/v1/eps", false, false),
        (&post, "/api/v1/new-project", false, false),
        (&post, "/api/v1/new-project-file", false, false),
        (&post, "/api/v1/projects/{id}/revisions/{revision}/restore", true, false),
        (&post, "/api/v1/xlsx-import", false, false),
        (&get, "/api/v1/admin/accounts", false, false),
        (&get, "/api/v1/admin/shares", false, false),
        (&post, "/api/v1/project-groups/open", true, false),
    ] {
        assert_eq!((may(Person, method.clone(), pattern), may(Link, method.clone(), pattern)), (person, link), "{method} {pattern}");
    }
}

/// A new route of a project is open to guests by its privileges alone, so each one whose name says it is about the team or
/// about other projects has to be named here or in TEAM_ONLY.
#[test]
fn whoever_opened_a_link_can_send_only_questions() {
    let source = include_str!("api.rs");
    let sends: Vec<&str> = source.lines().filter(|line| line.contains(".route(\"/api/v1/projects/{id}") && line.contains("post("))
.filter_map(|line| line.split('"').nth(1)).filter(|pattern| may(Guest::Link, Method::POST, pattern)).collect();
    let mut asked: Vec<String> = LINK_POSTS.iter().map(|part| format!("/api/v1/projects/{{id}}/{part}")).collect();
    let mut sends: Vec<String> = sends.into_iter().map(str::to_owned).collect();
    (asked.sort(), sends.sort());
    assert_eq!(sends, asked);
}

#[test]
fn the_setting_is_on_or_off() {
    assert_eq!((parse(" On "), parse("0")), (Ok(true), Ok(false)));
    assert!(parse("guests").is_err());
}
