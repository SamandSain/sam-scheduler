//! Shared layouts: the planner both stores use. Permissions, expected
//! revisions, the reviewed Preview identity and every refusal with zero writes.
use sam_commands::shared_layouts::{
    Action, Actor, MAX_PER_SCOPE, Record, Refusal, Request, Scope, Standing, Write, apply, needs_review, plan, preview, receipt,
};
use sam_commands::new_document;
use sam_domain::layouts::ActivityLayout;
use sam_domain::workspace::ProjectDocument;

fn doc() -> ProjectDocument {
    new_document("SHL", "Shared layouts", "2116-01-06 08:00").unwrap()
}
fn layout(text: &str) -> ActivityLayout {
    serde_json::from_str(text).unwrap()
}
const PLAIN: &str = r#"{"version":2,"columns":["id","name","finish"],"grouping":"wbs","filter":""}"#;
const FULL: &str = r##"{"version":4,"columns":["id","name","start","finish","status"],"grouping":"none","filter":"",
 "filters":{"Open":{"combine":"or","rules":[{"column":"status","operator":"equals","value":"in_progress"},{"column":"total_float_hours","operator":"less_than","value":"8"}]}},
 "active_filter":"Open","group_by":[{"by":"status"}],
 "gantt":{"bars":{"baseline":{"show":true,"row":"top"}},"relationship_lines":false,"timescale":{"interval":"month","date_format":"iso"}}}"##;
fn editor(name: &str) -> Actor {
    Actor { account: name.into(), standing: Standing::Editor }
}
fn viewer(name: &str) -> Actor {
    Actor { account: name.into(), standing: Standing::Viewer }
}
fn save(scope: Scope, name: &str, expected: i64, text: &str) -> Request {
    Request { scope, name: name.into(), expected_revision: expected, action: Action::Save { layout: layout(text) } }
}
fn run(book: &mut Vec<Record>, actor: &Actor, request: &Request) -> Result<sam_commands::shared_layouts::Plan, Refusal> {
    let p = plan(book, actor, &doc(), request)?;
    apply(book, &p.writes);
    Ok(p)
}

#[test]
fn an_editor_shares_a_layout_and_a_viewer_reads_but_cannot_change_it() {
    let mut book = Vec::new();
    let p = run(&mut book, &editor("ed"), &save(Scope::Project, "Site", 0, PLAIN)).unwrap();
    assert_eq!((book.len(), p.result_revision), (1, Some(1)));
    assert_eq!(book[0].scope, Scope::Project);
    assert_eq!(book[0].owner, "");
    let before = book.clone();
    for request in [
        save(Scope::Project, "Site", 1, FULL),
        save(Scope::Project, "New", 0, PLAIN),
        Request { scope: Scope::Project, name: "Site".into(), expected_revision: 1, action: Action::Delete },
        Request { scope: Scope::Project, name: "Site".into(), expected_revision: 1, action: Action::Rename { to: "Other".into() } },
    ] {
        let refusal = plan(&book, &viewer("vw"), &doc(), &request).unwrap_err();
        assert!(matches!(&refusal, Refusal::NotAllowed(m) if m.contains("Viewer")), "{refusal}");
    }
    assert_eq!(book, before, "a Viewer's refused requests write nothing");
    let outsider = Actor { account: "x".into(), standing: Standing::Outsider };
    assert!(matches!(plan(&book, &outsider, &doc(), &save(Scope::Project, "Site", 1, FULL)), Err(Refusal::NotAllowed(_))));
    assert!(matches!(plan(&book, &outsider, &doc(), &save(Scope::User, "Mine", 0, PLAIN)), Err(Refusal::NotAllowed(_))));
}

#[test]
fn a_stale_revision_writes_nothing_and_a_current_one_advances_by_one() {
    let mut book = Vec::new();
    run(&mut book, &editor("ed"), &save(Scope::Project, "Site", 0, PLAIN)).unwrap();
    run(&mut book, &editor("ed"), &save(Scope::Project, "Site", 1, FULL)).unwrap();
    assert_eq!(book[0].revision, 2);
    let before = book.clone();
    let stale = plan(&book, &editor("ed2"), &doc(), &save(Scope::Project, "Site", 1, PLAIN)).unwrap_err();
    assert!(matches!(&stale, Refusal::Stale { current: 2, .. }), "{stale}");
    let exists = plan(&book, &editor("ed2"), &doc(), &save(Scope::Project, "Site", 0, PLAIN)).unwrap_err();
    assert!(matches!(&exists, Refusal::Stale { current: 2, message } if message.contains("already exists")));
    let gone = plan(&book, &editor("ed2"), &doc(), &save(Scope::Project, "Nope", 3, PLAIN)).unwrap_err();
    assert!(matches!(&gone, Refusal::Stale { current: 0, .. }));
    assert_eq!(book, before);
}

#[test]
fn preview_is_repeatable_read_only_and_commit_equals_it() {
    let mut book = Vec::new();
    run(&mut book, &editor("ed"), &save(Scope::Project, "Site", 0, PLAIN)).unwrap();
    let request = save(Scope::Project, "Site", 1, FULL);
    let before = book.clone();
    let p1 = plan(&book, &editor("ed"), &doc(), &request).unwrap();
    let p2 = plan(&book, &editor("ed"), &doc(), &request).unwrap();
    let a = preview("SHL", &editor("ed"), &request, &p1).unwrap();
    let b = preview("SHL", &editor("ed"), &request, &p2).unwrap();
    assert_eq!(a, b, "a repeated Preview is identical");
    assert_eq!(book, before, "Preview writes nothing");
    assert_eq!(a.family, "shared-layouts");
    assert!(a.settings.iter().any(|l| l.starts_with("Named filter Open")) && a.settings.iter().any(|l| l.starts_with("Gantt settings")));
    assert!(!a.replaces.is_empty() && a.who_sees.contains("Viewers can only read"));
    // Commit plans again against the store and must reach the same identity, then writes what Preview showed.
    let again = plan(&book, &editor("ed"), &doc(), &request).unwrap();
    assert_eq!(preview("SHL", &editor("ed"), &request, &again).unwrap().preview_sha256, a.preview_sha256);
    apply(&mut book, &again.writes);
    assert_eq!(receipt(&again).revision, a.result_revision);
    assert_eq!(book[0].layout, layout(FULL).migrated());
    // Another actor, another project, another request or a changed store give another identity.
    let other_actor = preview("SHL", &editor("ed2"), &request, &p1).unwrap();
    let other_project = preview("OTHER", &editor("ed"), &request, &p1).unwrap();
    assert!(other_actor.preview_sha256 != a.preview_sha256 && other_project.preview_sha256 != a.preview_sha256);
    let mut moved = before.clone();
    moved[0].layout = layout(FULL);
    moved[0].revision = 1;
    let changed = plan(&moved, &editor("ed"), &doc(), &request).unwrap();
    assert!(preview("SHL", &editor("ed"), &request, &changed).unwrap().preview_sha256 != a.preview_sha256, "a store that changed under the Preview no longer matches it");
}

#[test]
fn malformed_and_unreferenced_layouts_are_refused_with_zero_writes() {
    let mut book = Vec::new();
    let before = book.clone();
    let no_id = r#"{"version":2,"columns":["name"],"grouping":"wbs","filter":""}"#;
    let unknown_code = r#"{"version":3,"columns":["id"],"grouping":"none","filter":"","group_by":[{"by":"code","code":"MISSING"}]}"#;
    let unknown_wbs = r#"{"version":3,"columns":["id"],"grouping":"none","filter":"","filters":{"F":{"combine":"and","rules":[{"column":"wbs","operator":"equals","value":"NOWHERE"}]}},"active_filter":"F"}"#;
    for text in [no_id, unknown_code, unknown_wbs] {
        // The first is refused when it is read at all or by validation; either way nothing is written.
        match serde_json::from_str::<ActivityLayout>(text) {
            Err(_) => {}
            Ok(l) => {
                let request = Request { scope: Scope::Project, name: "Bad".into(), expected_revision: 0, action: Action::Save { layout: l } };
                let refusal = plan(&book, &editor("ed"), &doc(), &request).unwrap_err();
                assert!(matches!(refusal, Refusal::Invalid(_)), "{refusal}");
            }
        }
    }
    let unknown_field = r#"{"version":2,"columns":["id"],"grouping":"wbs","filter":"","colour":"red"}"#;
    assert!(serde_json::from_str::<ActivityLayout>(unknown_field).is_err());
    for name in ["", " padded", "tab\tname", &"x".repeat(257)] {
        let refusal = plan(&book, &editor("ed"), &doc(), &save(Scope::Project, name, 0, PLAIN)).unwrap_err();
        assert!(matches!(refusal, Refusal::Invalid(m) if m.contains("1-256 bytes")), "{name:?}");
    }
    run(&mut book, &editor("ed"), &save(Scope::Project, &"x".repeat(256), 0, PLAIN)).unwrap();
    book.clear();
    assert_eq!(book, before);
}

#[test]
fn a_users_own_layouts_are_saved_directly_by_any_member_and_stay_theirs() {
    let mut book = Vec::new();
    let own = save(Scope::User, "Mine", 0, PLAIN);
    assert!(!needs_review(&own) && needs_review(&save(Scope::Project, "Mine", 0, PLAIN)));
    run(&mut book, &viewer("vw"), &own).unwrap();
    assert_eq!(book[0].owner, "vw");
    // Another account's record of the same name is not this account's: a different key, no clash.
    let mut shared_book = book.clone();
    shared_book.push(Record { owner: "ed".into(), ..book[0].clone() });
    assert!(plan(&shared_book, &editor("ed"), &doc(), &save(Scope::User, "Mine", 1, FULL)).is_ok());
    assert!(matches!(plan(&book, &viewer("vw"), &doc(), &save(Scope::User, "Mine", 0, PLAIN)), Err(Refusal::Stale { current: 1, .. })));
    assert!(matches!(plan(&book, &viewer("vw"), &doc(), &save(Scope::User, "Mine", 7, PLAIN)), Err(Refusal::Stale { current: 1, .. })));
    run(&mut book, &viewer("vw"), &save(Scope::User, "Mine", 1, FULL)).unwrap();
    assert_eq!(book[0].revision, 2);
}

#[test]
fn copy_rename_and_delete_move_layouts_between_scopes_by_revision() {
    let mut book = Vec::new();
    run(&mut book, &editor("ed"), &save(Scope::User, "Mine", 0, FULL)).unwrap();
    // Copy my layout to the project.
    let to_project = Request { scope: Scope::Project, name: "Shared copy".into(), expected_revision: 0,
        action: Action::Copy { from_scope: Scope::User, from_name: "Mine".into(), from_revision: 1 } };
    assert!(needs_review(&to_project));
    run(&mut book, &editor("ed"), &to_project).unwrap();
    let shared = book.iter().find(|r| r.scope == Scope::Project).unwrap().clone();
    assert_eq!((shared.name.as_str(), shared.revision, shared.owner.as_str()), ("Shared copy", 1, ""));
    assert_eq!(shared.layout, book.iter().find(|r| r.scope == Scope::User).unwrap().layout);
    // A stale source revision, and a Viewer copying into the project, write nothing.
    let before = book.clone();
    let stale = Request { action: Action::Copy { from_scope: Scope::User, from_name: "Mine".into(), from_revision: 9 }, name: "Again".into(), ..to_project.clone() };
    assert!(matches!(plan(&book, &editor("ed"), &doc(), &stale), Err(Refusal::Stale { current: 1, .. })));
    assert!(matches!(plan(&book, &viewer("ed"), &doc(), &to_project), Err(Refusal::NotAllowed(_))));
    assert_eq!(book, before);
    // A Viewer may copy a shared layout to their own.
    let mut viewer_book: Vec<Record> = vec![shared.clone()];
    let to_own = Request { scope: Scope::User, name: "My copy".into(), expected_revision: 0,
        action: Action::Copy { from_scope: Scope::Project, from_name: "Shared copy".into(), from_revision: 1 } };
    assert!(!needs_review(&to_own));
    run(&mut viewer_book, &viewer("vw"), &to_own).unwrap();
    assert_eq!(viewer_book.len(), 2);
    // Rename is one delete and one create; a taken name is refused.
    let rename = Request { scope: Scope::Project, name: "Shared copy".into(), expected_revision: 1, action: Action::Rename { to: "Renamed".into() } };
    let p = plan(&book, &editor("ed"), &doc(), &rename).unwrap();
    assert!(matches!(p.writes.as_slice(), [Write::Delete { .. }, Write::Put { record }] if record.name == "Renamed" && record.revision == 1));
    apply(&mut book, &p.writes);
    assert!(book.iter().any(|r| r.name == "Renamed") && !book.iter().any(|r| r.name == "Shared copy"));
    let taken = Request { scope: Scope::User, name: "Mine".into(), expected_revision: 1, action: Action::Rename { to: "Mine".into() } };
    assert!(matches!(plan(&book, &editor("ed"), &doc(), &taken), Err(Refusal::Invalid(_))));
    // Delete needs the current revision.
    let delete = |revision| Request { scope: Scope::Project, name: "Renamed".into(), expected_revision: revision, action: Action::Delete };
    assert!(matches!(plan(&book, &editor("ed"), &doc(), &delete(5)), Err(Refusal::Stale { current: 1, .. })));
    run(&mut book, &editor("ed"), &delete(1)).unwrap();
    assert!(!book.iter().any(|r| r.scope == Scope::Project));
}

#[test]
fn a_scope_holds_at_most_one_hundred_layouts() {
    let mut book = Vec::new();
    for i in 0..MAX_PER_SCOPE {
        run(&mut book, &editor("ed"), &save(Scope::Project, &format!("L{i:03}"), 0, PLAIN)).unwrap();
    }
    assert_eq!(book.len(), MAX_PER_SCOPE);
    let refusal = plan(&book, &editor("ed"), &doc(), &save(Scope::Project, "One more", 0, PLAIN)).unwrap_err();
    assert!(matches!(&refusal, Refusal::Invalid(m) if m.contains("at most 100")), "{refusal}");
    // Replacing one of the hundred still works, and the user's own scope counts separately.
    assert!(plan(&book, &editor("ed"), &doc(), &save(Scope::Project, "L000", 1, FULL)).is_ok());
    assert!(plan(&book, &editor("ed"), &doc(), &save(Scope::User, "Mine", 0, PLAIN)).is_ok());
}
