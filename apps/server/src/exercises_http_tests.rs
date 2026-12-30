//! Exercises of a class over the real routes and a database: who sees what, the copies, handing in, and the comparison.
use super::*;
use sam_commands::exercises::{Changed, Exercises, Groups, Results, Way, Work};

const EXERCISES: &str = "/api/v1/exercises";

async fn listed(app: &Router, token: &str) -> (Exercises, String) {
    let (status, value) = call(app, Method::GET, EXERCISES, Some(token), None).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    (serde_json::from_value(value.clone()).unwrap(), value.to_string())
}

async fn ask(app: &Router, token: &str, change: Value) -> Result<Changed, (StatusCode, String)> {
    let (status, value) = post(app, EXERCISES, token, change).await;
    if status == StatusCode::OK { Ok(serde_json::from_value(value).unwrap()) } else { Err((status, value["message"].as_str().unwrap_or_default().to_owned())) }
}

async fn results(app: &Router, token: &str, id: i64) -> Results {
    let (status, value) = call(app, Method::GET, &format!("/api/v1/admin/exercises/{id}"), Some(token), None).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    serde_json::from_value(value).unwrap()
}

async fn member(app: &Router, admin: &str, name: &str, seat: &str) -> String {
    let (_, preview) = post(app, "/api/v1/admin/accounts-preview", admin, account_with("create", name, 0, Some(seat))).await;
    let (status, made) = post(app, ACCOUNTS, admin, approval(&preview)).await;
    assert_eq!(status, StatusCode::OK, "{made}");
    made["token"].as_str().unwrap().to_string()
}

/// A project of three activities, in a row when `linked`.
async fn bridge(store: &Store, id: &str, linked: bool) {
    let mut s = sam_commands::Session::new(sam_commands::new_document(id, "Riverside Footbridge", "2027-01-04 08:00").unwrap()).unwrap();
    let mut run = |command: Value| s.execute(serde_json::from_value(command).unwrap()).unwrap();
    for (id, name) in [("A1000", "Excavate"), ("A1010", "Pour footings"), ("A1020", "Set beams")] { run(json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": name, "wbs": "ROOT", "duration_hours": 16})); }
    if linked { for (before, after) in [("A1000", "A1010"), ("A1010", "A1020")] { run(json!({"command": "link", "predecessor": before, "successor": after})); } }
    s.schedule().unwrap();
    store.seed(s.state().clone()).await.unwrap();
}

async fn revision(app: &Router, token: &str, project: &str) -> (StatusCode, Value) {
    let (status, value) = call(app, Method::GET, &format!("/api/v1/projects/{project}"), Some(token), None).await;
    (status, value["revision"].clone())
}

/// Saves relationships in a project and schedules it.
async fn link(app: &Router, token: &str, project: &str, links: &[(&str, &str)]) {
    let changes: Vec<Value> = links.iter().map(|(before, after)| json!({"command": "add_relationship", "predecessor": before, "successor": after, "lag_hours": 0})).collect();
    let request = json!({"expected_revision": revision(app, token, project).await.1, "schedule": true, "changes": changes});
    let (status, preview) = post(app, &format!("/api/v1/projects/{project}/activity-network-preview"), token, request.clone()).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let (status, saved) = post(app, &format!("/api/v1/projects/{project}/activity-network"), token, json!({"request": request, "preview_sha256": preview["preview_sha256"]})).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
}

#[tokio::test]
async fn a_class_works_on_copies_of_its_own_and_only_the_teacher_sees_them_all() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "d7".repeat(32);
    seat_admin(&store, &boss, "BRIDGE").await;
    let client = store.pool().get().await.unwrap();
    client.batch_execute("SET session_replication_role = replica; DELETE FROM sam_project_memberships; DELETE FROM sam_project_revisions; DELETE FROM sam_projects; SET session_replication_role = origin").await.unwrap();
    drop(client);
    crate::team_access::TEST_ON.scope(false, crate::team_access::TEST_ADMINISTRATORS.scope(true, async {
        for (id, linked) in [("BRIDGE", false), ("ANSWER", true)] { bridge(&store, id, linked).await; }
        crate::team_access::apply(&store).await.unwrap();
        let (ana, bilal, vera) = (member(&app, &boss, "ana", "editor").await, member(&app, &boss, "bilal", "editor").await, member(&app, &boss, "vera", "viewer").await);
        let put_up = json!({"save": {"id": null, "name": "Exercise 4", "start": "BRIDGE", "answer": "ANSWER"}});

        // Only a teacher puts one up.
        assert_eq!(ask(&app, &ana, put_up.clone()).await.unwrap_err().0, StatusCode::FORBIDDEN);
        assert!(ask(&app, &boss, json!({"save": {"id": null, "name": "Exercise 4", "start": "BRIDGE", "answer": "BRIDGE"}})).await.unwrap_err().1.contains("a project of its own"));
        assert!(ask(&app, &boss, json!({"save": {"id": null, "name": " ", "start": "BRIDGE", "answer": null}})).await.is_err());
        assert!(ask(&app, &boss, json!({"save": {"id": null, "name": "X", "start": "NOWHERE", "answer": null}})).await.unwrap_err().1.contains("that you can open"));
        let made = ask(&app, &boss, put_up).await.unwrap();
        assert_eq!(made.message, "Exercise 4 is there for the class now.", "nobody of the class can open the answer");
        assert!(made.exercises.teacher);

        // The class is told what there is to do, and not which projects are behind it.
        let (seen, text) = listed(&app, &ana).await;
        assert!(!seen.teacher && seen.exercises.len() == 1 && seen.exercises[0].open && seen.exercises[0].yours.is_none());
        assert!(!text.contains("ANSWER") && !text.contains("BRIDGE") && !text.contains("teaching"), "{text}");
        assert_eq!(call(&app, Method::GET, "/api/v1/admin/exercises/1", Some(&ana), None).await.0, StatusCode::FORBIDDEN);

        // A copy each, theirs alone and the teacher's.
        let started = ask(&app, &ana, json!({"start": {"id": 1}})).await.unwrap();
        assert_eq!(started.project.as_deref(), Some("EX1-ANA"));
        assert_eq!(ask(&app, &ana, json!({"start": {"id": 1}})).await.unwrap().project.as_deref(), Some("EX1-ANA"), "started twice is one copy");
        assert_eq!(ask(&app, &bilal, json!({"start": {"id": 1}})).await.unwrap().project.as_deref(), Some("EX1-BILAL"));
        assert_eq!(ask(&app, &vera, json!({"start": {"id": 1}})).await.unwrap_err().0, StatusCode::UNPROCESSABLE_ENTITY, "a viewer cannot do an exercise");
        for (token, project, sees) in [(&ana, "EX1-ANA", true), (&boss, "EX1-ANA", true), (&bilal, "EX1-ANA", false), (&ana, "EX1-BILAL", false), (&ana, "BRIDGE", false), (&ana, "ANSWER", false), (&bilal, "ANSWER", false)] {
            assert_eq!(revision(&app, token, project).await.0 == StatusCode::OK, sees, "{project}");
        }

        // Handing in: what is saved then counts, whatever is saved later.
        link(&app, &ana, "EX1-ANA", &[("A1000", "A1010"), ("A1010", "A1020")]).await;
        link(&app, &bilal, "EX1-BILAL", &[("A1000", "A1010"), ("A1000", "A1020")]).await;
        assert!(ask(&app, &bilal, json!({"hand_in": {"project": "EX1-ANA"}})).await.unwrap_err().1.contains("not an exercise of yours"));
        let handed = ask(&app, &ana, json!({"hand_in": {"project": "EX1-ANA"}})).await.unwrap();
        assert!(handed.message.starts_with("Handed in. ") && !handed.message.contains("no dates"), "{}", handed.message);
        assert!(handed.exercises.exercises[0].yours.as_ref().unwrap().handed_in.is_some());
        assert!(ask(&app, &ana, json!({"hand_in": {"project": "EX1-ANA"}})).await.unwrap_err().1.contains("nothing has changed"));
        let first = results(&app, &boss, 1).await;
        let names: Vec<(&str, bool, bool)> = first.students.iter().map(|s| (s.name.as_str(), s.project.is_some(), s.handed_in.is_some())).collect();
        assert_eq!(names, [("ana", true, true), ("bilal", true, false)], "neither the teacher nor a viewer is of the class");
        let found = first.students[0].found.clone().unwrap();
        assert_eq!((found.different.unwrap().words(), found.finish.clone()), ("nothing".into(), first.answer_finish.clone()));
        assert!(found.finish.is_some() && first.students[1].found.is_none() && first.waiting == 0);

        ask(&app, &bilal, json!({"hand_in": {"project": "EX1-BILAL"}})).await.unwrap();
        for _ in 0..2 {
            let second = results(&app, &boss, 1).await;
            assert_eq!(second.students[1].found.as_ref().unwrap().different.as_ref().unwrap().words(), "2 relationships", "worked out, then kept");
        }
        // The answer is another one now: compared again. A new name of a project is followed.
        link(&app, &boss, "ANSWER", &[("A1000", "A1020")]).await;
        assert_eq!(results(&app, &boss, 1).await.students[0].found.as_ref().unwrap().different.as_ref().unwrap().words(), "1 relationship");
        let request = json!({"expected_revision": revision(&app, &boss, "ANSWER").await.1, "new_id": "ANSWER-4"});
        let (status, preview) = post(&app, "/api/v1/projects/ANSWER/rename-preview", &boss, request.clone()).await;
        assert_eq!(status, StatusCode::OK, "{preview}");
        let (status, renamed) = post(&app, "/api/v1/projects/ANSWER/rename", &boss, json!({"request": request, "preview_sha256": preview["preview_sha256"]})).await;
        assert_eq!(status, StatusCode::OK, "{renamed}");
        assert_eq!(listed(&app, &boss).await.0.exercises[0].teaching.as_ref().unwrap().answer.as_deref(), Some("ANSWER-4"));

        // Saved again after handing in: said to both, and the first version still counts.
        link(&app, &ana, "EX1-ANA", &[("A1000", "A1020")]).await;
        let later = results(&app, &boss, 1).await;
        assert!(later.students[0].changed);
        assert_eq!(later.students[0].found.as_ref().unwrap().different.as_ref().unwrap().words(), "1 relationship");
        assert!(ask(&app, &ana, json!({"hand_in": {"project": "EX1-ANA"}})).await.unwrap().message.starts_with("Handed in again."));
        assert_eq!(results(&app, &boss, 1).await.students[0].found.as_ref().unwrap().different.as_ref().unwrap().words(), "nothing");

        // Closed: nobody starts or hands in, and whoever has a copy still sees the exercise.
        ask(&app, &boss, json!({"open": {"id": 1, "open": false}})).await.unwrap();
        link(&app, &bilal, "EX1-BILAL", &[("A1010", "A1020")]).await;
        assert!(ask(&app, &bilal, json!({"hand_in": {"project": "EX1-BILAL"}})).await.unwrap_err().1.contains("is closed"));
        let chen = member(&app, &boss, "chen", "editor").await;
        assert!(listed(&app, &chen).await.0.exercises.is_empty() && listed(&app, &ana).await.0.exercises.len() == 1);
        assert!(ask(&app, &chen, json!({"start": {"id": 1}})).await.is_err());

        // A copy that is deleted is one that was never started. The exercise goes, the copies stay.
        let (_, preview) = post(&app, "/api/v1/projects/EX1-BILAL/delete-preview", &boss, json!({"project": "EX1-BILAL"})).await;
        let (status, deleted) = post(&app, "/api/v1/projects/EX1-BILAL/delete", &boss, json!({"request": {"project": "EX1-BILAL"}, "preview_sha256": preview["preview_sha256"]})).await;
        assert_eq!(status, StatusCode::OK, "{deleted}");
        assert!(results(&app, &boss, 1).await.students.iter().find(|s| s.name == "bilal").unwrap().project.is_none());
        assert!(ask(&app, &boss, json!({"remove": {"id": 1}})).await.unwrap().exercises.exercises.is_empty());
        assert_eq!(revision(&app, &ana, "EX1-ANA").await.0, StatusCode::OK);
    })).await;
    // Where everybody opens every project, the answer would be no secret.
    crate::team_access::TEST_ON.scope(true, async {
        assert!(ask(&app, &boss, json!({"save": {"id": null, "name": "Exercise 5", "start": "BRIDGE", "answer": null}})).await.unwrap_err().1.contains("Everybody here can open every project"));
    }).await;
    lab.finish().await;
}

/// A class of Sam&Sain Cloud: groups with one schedule each, handed in once; who did what; and who may send links.
#[tokio::test]
async fn a_class_works_in_groups_and_the_teacher_says_who_sends_links() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "c4".repeat(32);
    seat_admin(&store, &boss, "BRIDGE").await;
    let client = store.pool().get().await.unwrap();
    client.batch_execute("SET session_replication_role = replica; DELETE FROM sam_project_memberships; DELETE FROM sam_project_revisions; DELETE FROM sam_projects; SET session_replication_role = origin").await.unwrap();
    drop(client);
    crate::class::TEST.scope(Some("Riverside College | Project Planning"), crate::sharing::TEST_OUTSIDE.scope(true, async {
        for (id, linked) in [("BRIDGE", false), ("ANSWER", true)] { bridge(&store, id, linked).await; }
        crate::team_access::apply(&store).await.unwrap();
        let mut tokens = std::collections::BTreeMap::new();
        for name in ["ana", "bilal", "chen", "dora"] { tokens.insert(name, member(&app, &boss, name, "editor").await); }
        let (ana, bilal, chen, dora) = (tokens["ana"].clone(), tokens["bilal"].clone(), tokens["chen"].clone(), tokens["dora"].clone());
        for name in ["Exercise 1", "Exercise 2"] { ask(&app, &boss, json!({"save": {"id": null, "name": name, "start": "BRIDGE", "answer": "ANSWER"}})).await.unwrap(); }

        // What a class is, and what it does not have.
        let class = listed(&app, &ana).await.0.class.unwrap();
        assert_eq!((class.mark().as_str(), class.links, class.own_projects), ("Made in class at Riverside College: Project Planning", false, false));
        for route in ["/api/v1/home", "/api/v1/pool", "/api/v1/standards", "/api/v1/updates", "/api/v1/organization", "/api/v1/table-link", "/api/v1/projects/BRIDGE/owner-link"] {
            let (status, value) = call(&app, Method::GET, route, Some(&boss), None).await;
            assert!(status == StatusCode::UNPROCESSABLE_ENTITY && value["message"].as_str().unwrap().contains("this is a class"), "{route}: {status} {value}");
        }

        // Only the teacher makes groups; a group needs that way of working.
        assert_eq!(ask(&app, &ana, json!({"way": {"id": 1, "way": "groups"}})).await.unwrap_err().0, StatusCode::FORBIDDEN);
        assert_eq!(call(&app, Method::GET, "/api/v1/admin/exercises/1/groups", Some(&ana), None).await.0, StatusCode::FORBIDDEN);
        assert!(ask(&app, &boss, json!({"group": {"id": 1, "account": "ana", "group": 1}})).await.unwrap_err().1.contains("In groups first"));
        assert!(ask(&app, &boss, json!({"way": {"id": 1, "way": "groups"}})).await.unwrap().message.contains("works alone"));
        for (who, group) in [("ana", 1), ("bilal", 1), ("chen", 2)] { ask(&app, &boss, json!({"group": {"id": 1, "account": who, "group": group}})).await.unwrap(); }
        let told = ask(&app, &boss, json!({"group": {"id": 1, "account": "bilal", "group": 1}})).await.unwrap();
        assert_eq!(told.message, "ana, bilal work in one schedule and hand in together.");
        let groups = told.groups.unwrap();
        assert_eq!(groups.members.iter().map(|m| (m.name.as_str(), m.group)).collect::<Vec<_>>(), [("ana", Some(1)), ("bilal", Some(1)), ("chen", Some(2)), ("dora", None)]);
        assert_eq!(listed(&app, &ana).await.0.exercises[1].with, ["bilal"]);

        // One copy for the group, open to all of them at once, and to nobody else.
        assert_eq!(ask(&app, &ana, json!({"start": {"id": 1}})).await.unwrap().project.as_deref(), Some("EX1-GROUP1"));
        assert_eq!(listed(&app, &bilal).await.0.exercises[1].yours.as_ref().unwrap().project, "EX1-GROUP1", "he has it without pressing Start");
        assert_eq!(ask(&app, &bilal, json!({"start": {"id": 1}})).await.unwrap().project.as_deref(), Some("EX1-GROUP1"));
        assert_eq!(ask(&app, &dora, json!({"start": {"id": 1}})).await.unwrap().project.as_deref(), Some("EX1-DORA"), "in no group: alone");
        for (token, sees) in [(&ana, true), (&bilal, true), (&boss, true), (&chen, false), (&dora, false)] { assert_eq!(revision(&app, token, "EX1-GROUP1").await.0 == StatusCode::OK, sees); }
        assert!(ask(&app, &boss, json!({"way": {"id": 1, "way": "alone"}})).await.unwrap_err().1.contains("has started Exercise 1 already"));
        let (_, copy) = call(&app, Method::GET, "/api/v1/projects/EX1-GROUP1", Some(&ana), None).await;
        assert!(copy.to_string().contains("Made in class at Riverside College: Project Planning"), "the copy says where it was made");

        // Both change it, and one hands in for both.
        link(&app, &ana, "EX1-GROUP1", &[("A1000", "A1010")]).await;
        link(&app, &bilal, "EX1-GROUP1", &[("A1010", "A1020")]).await;
        assert!(ask(&app, &chen, json!({"hand_in": {"project": "EX1-GROUP1"}})).await.unwrap_err().1.contains("not an exercise of yours"));
        assert!(ask(&app, &bilal, json!({"hand_in": {"project": "EX1-GROUP1"}})).await.unwrap().message.starts_with("Handed in for all of you."));
        assert!(ask(&app, &ana, json!({"hand_in": {"project": "EX1-GROUP1"}})).await.unwrap_err().1.contains("handed in already"));
        for _ in 0..2 {
            let all = results(&app, &boss, 1).await;
            let seen: Vec<_> = all.students.iter().map(|s| (s.name.as_str(), s.group, s.handed_in.is_some(), s.saves)).collect();
            assert_eq!(seen, [("ana", Some(1), true, 1), ("bilal", Some(1), true, 1), ("chen", Some(2), false, 0), ("dora", None, false, 0)]);
            for n in [0, 1] { assert_eq!(all.students[n].found.as_ref().unwrap().different.as_ref().unwrap().words(), "nothing"); }
        }
        let (status, value) = call(&app, Method::GET, "/api/v1/admin/exercises/1/work/EX1-GROUP1", Some(&boss), None).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        let work: Work = serde_json::from_value(value).unwrap();
        assert_eq!(work.did.iter().map(|d| (d.name.as_str(), d.saves, d.changes > 0)).collect::<Vec<_>>(), [("bilal", 1, true), ("ana", 1, true)], "the newest first, without the copy as it was made");
        assert_eq!(call(&app, Method::GET, "/api/v1/admin/exercises/1/work/ANSWER", Some(&boss), None).await.0, StatusCode::UNPROCESSABLE_ENTITY, "only copies of the exercise");
        assert_eq!(call(&app, Method::GET, "/api/v1/admin/exercises/1/work/EX1-GROUP1", Some(&ana), None).await.0, StatusCode::FORBIDDEN);

        // Moved to the other group: out of the one schedule at once.
        ask(&app, &boss, json!({"group": {"id": 1, "account": "bilal", "group": 2}})).await.unwrap();
        assert_ne!(revision(&app, &bilal, "EX1-GROUP1").await.0, StatusCode::OK);
        assert_eq!(ask(&app, &chen, json!({"start": {"id": 1}})).await.unwrap().project.as_deref(), Some("EX1-GROUP2"));
        assert_eq!(revision(&app, &bilal, "EX1-GROUP2").await.0, StatusCode::OK);

        // The whole class in one, and groups by chance.
        ask(&app, &boss, json!({"way": {"id": 2, "way": "everybody"}})).await.unwrap();
        for token in [&dora, &chen] { assert_eq!(ask(&app, token, json!({"start": {"id": 2}})).await.unwrap().project.as_deref(), Some("EX2-CLASS")); }
        assert!(ask(&app, &chen, json!({"hand_in": {"project": "EX2-CLASS"}})).await.is_ok());
        ask(&app, &boss, json!({"save": {"id": null, "name": "Exercise 3", "start": "BRIDGE", "answer": null}})).await.unwrap();
        let mixed: Groups = ask(&app, &boss, json!({"mix": {"id": 3, "size": 2}})).await.unwrap().groups.unwrap();
        assert!(mixed.way == Way::Groups && mixed.members.iter().all(|m| matches!(m.group, Some(1 | 2))));

        // Links: nobody at first, then whom the teacher lets, and an end to them all when that is taken back.
        let sharing = "/api/v1/projects/EX1-GROUP2/sharing";
        let open_link = json!({"link": {"role": "viewer"}});
        let (status, value) = post(&app, sharing, &chen, open_link.clone()).await;
        assert!(status == StatusCode::UNPROCESSABLE_ENTITY && value["message"].as_str().unwrap().contains("Your teacher decides"), "{status} {value}");
        assert_eq!(ask(&app, &chen, json!({"links": {"account": "chen", "on": true}})).await.unwrap_err().0, StatusCode::FORBIDDEN);
        assert_eq!(ask(&app, &boss, json!({"links": {"account": "chen", "on": true}})).await.unwrap().message, "chen can send links now.");
        let (status, value) = post(&app, sharing, &chen, open_link).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        let token = value["sharing"]["token"].as_str().unwrap().to_owned();
        assert_eq!(call(&app, Method::POST, "/api/v1/session/link", None, Some(json!({"token": token}))).await.0, StatusCode::OK);
        // Not a way round the groups: another student only looks at it with the link, and nobody of the class is added by name.
        let (status, opened) = post(&app, "/api/v1/links/open", &ana, json!({"token": token})).await;
        assert!(status == StatusCode::OK && opened["role"] != "editor", "{opened}");
        let (status, value) = post(&app, sharing, &chen, json!({"add": {"who": "dora", "role": "editor"}})).await;
        assert!(status == StatusCode::UNPROCESSABLE_ENTITY && value["message"].as_str().unwrap().contains("who works together"), "{value}");
        assert!(ask(&app, &boss, json!({"links": {"account": null, "on": false}})).await.unwrap().message.starts_with("Nobody in the class"));
        assert_ne!(call(&app, Method::POST, "/api/v1/session/link", None, Some(json!({"token": token}))).await.0, StatusCode::OK, "the link has stopped");
        assert_ne!(revision(&app, &ana, "EX1-GROUP2").await.0, StatusCode::OK, "whoever came by it no longer has the project");

        // Projects of their own only when the teacher allows them.
        assert!(!listed(&app, &ana).await.0.class.unwrap().own_projects);
        assert!(ask(&app, &boss, json!({"own_projects": {"on": true}})).await.unwrap().exercises.class.unwrap().own_projects);
    })).await;
    // Anywhere else there is nothing of a class.
    assert!(listed(&app, &boss).await.0.class.is_none());
    assert!(ask(&app, &boss, json!({"links": {"account": null, "on": true}})).await.unwrap_err().1.contains("server of a class"));
    lab.finish().await;
}

/// The week of a server, as the cloud site asks for it on Mondays: what changed, by whom, what is due, and who has the project.
#[tokio::test]
async fn the_week_is_told_to_the_service_account_only() {
    let Some(lab) = Lab::new().await else { return };
    let store = lab.store();
    store.migrate().await.unwrap();
    let app = crate::api::router(store.clone());
    let boss = "e8".repeat(32);
    seat_admin(&store, &boss, "OLD").await;
    bridge(&store, "BRIDGE", true).await;
    crate::team_access::TEST_ON.scope(true, async {
        crate::team_access::apply(&store).await.unwrap();
        let ana = member(&app, &boss, "ana", "editor").await;
        // The project came two weeks ago, and has not been touched since; the other one is older than anybody remembers.
        let client = store.pool().get().await.unwrap();
        client.execute("UPDATE sam_project_revisions SET saved_at = CASE project_id WHEN 'OLD' THEN timestamptz '2026-01-01' ELSE statement_timestamp() - interval '14 days' END", &[]).await.unwrap();
        client.execute("INSERT INTO sam_account_info (account_id, display_name, email) VALUES ('ana', 'Ana Silva', 'ana@example.com')", &[]).await.unwrap();
        drop(client);
        let week = async |token: &str, today: &str, zone: &str| call(&app, Method::GET, &format!("/api/v1/admin/week?today={today}&zone={zone}"), Some(token), None).await;
        // By the calendar of the project: it starts on 4 January 2027.
        let quiet = |value: &Value| value.as_array().unwrap().is_empty();
        assert_eq!(week(&ana, "2027-01-04", "America/Toronto").await.0, StatusCode::FORBIDDEN);
        assert_eq!(week(&boss, "2027-01-04", "Nowhere/Land").await.0, StatusCode::UNPROCESSABLE_ENTITY);
        let today = chrono::Utc::now().date_naive();
        let (status, nothing) = week(&boss, &today.to_string(), "America/Toronto").await;
        assert_eq!(status, StatusCode::OK, "{nothing}");
        assert!(quiet(&nothing) || today >= chrono::NaiveDate::from_ymd_opt(2026, 12, 29).unwrap(), "nothing changed, and nothing is due yet: {nothing}");
        link(&app, &ana, "BRIDGE", &[("A1000", "A1020")]).await;
        let tomorrow = (today + chrono::Duration::days(1)).to_string();
        let (_, told) = week(&boss, &tomorrow, "America/Toronto").await;
        let one = &told.as_array().unwrap()[0];
        assert_eq!((told.as_array().unwrap().len(), &one["project"], &one["name"], &one["by"], &one["changes"]), (1, &json!("BRIDGE"), &json!("Riverside Footbridge"), &json!(["Ana Silva"]), &json!(1)), "{told}");
        assert!(one["driver"].is_null() && one.get("driver_by").is_none(), "one more relationship made nothing longer: {told}");
        // Somebody else makes the last activity longer, then renames another: it is Bilal who moved the finish.
        let bilal = member(&app, &boss, "bilal", "editor").await;
        for (id, name, hours) in [("A1020", "Set beams", 40), ("A1000", "Excavate deeper", 16)] {
            let who = if id == "A1020" { &bilal } else { &ana };
            let request = json!({"expected_revision": revision(&app, who, "BRIDGE").await.1, "schedule": true, "changes": [{"command": "upsert_activity_precise", "previous_id": id, "id": id, "name": name, "wbs": "ROOT", "duration_hours": hours, "activity_type": null}]});
            let (_, preview) = post(&app, "/api/v1/projects/BRIDGE/activity-network-preview", who, request.clone()).await;
            let (status, saved) = post(&app, "/api/v1/projects/BRIDGE/activity-network", who, json!({"request": request, "preview_sha256": preview["preview_sha256"]})).await;
            assert_eq!(status, StatusCode::OK, "{saved}");
        }
        let (_, told) = week(&boss, &tomorrow, "America/Toronto").await;
        let one = &told.as_array().unwrap()[0];
        assert_eq!((&one["driver"], &one["driver_by"], &one["by"]), (&json!({"activity": "A1020", "name": "Set beams", "tenths": 30}), &json!("bilal"), &json!(["Ana Silva", "bilal"])), "{told}");
        assert!(one["finish_moved"].is_array(), "{told}");
        assert!(one["people"].as_array().unwrap().iter().any(|p| p == &json!({"account": "ana", "email": "ana@example.com", "guest": false})), "{told}");
    }).await;
    lab.finish().await;
}
