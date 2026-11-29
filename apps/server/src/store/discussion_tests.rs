//! Activity Discussion and activity owner (ACTIVITIES-020, part 1 of ACTIVITIES-021), against a disposable
//! PostgreSQL schema that `sam-server migrate` already prepared: set SAM_TEST_DATABASE_URL (loopback only).
//! Without it they pass without running. Written in the build phase; they run at the end of the whole build.
use super::{Account, Store, token_digest};
use crate::error::Failure;
use sam_commands::{Session, new_document};
use sam_domain::discussions::{MarkRead, NewPost, OwnerRequest};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(1);

fn test_store() -> Option<Store> {
    std::env::var("SAM_TEST_DATABASE_URL").ok().map(|url| Store::connect(&url).unwrap())
}

struct Lab {
    store: Store,
    project: String,
    pid: u32,
}

impl Lab {
    async fn new(store: Store) -> Self {
        let pid = std::process::id();
        let project = format!("DS{pid}x{}", NEXT.fetch_add(1, Ordering::SeqCst));
        let mut s = Session::new(new_document(&project, "Discussion", "2027-01-04 08:00").unwrap()).unwrap();
        s.allow_direct_family_editing();
        for activity in ["A", "B"] {
            s.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":activity,"name":activity,"wbs":"ROOT","duration_hours":8})).unwrap()).unwrap();
        }
        s.schedule().unwrap();
        store.seed(s.state().clone()).await.unwrap();
        Self { store, project, pid }
    }

    async fn profile(&self, tag: &str, privileges: &[&str]) -> String {
        let name = format!("{tag} {} {}", self.pid, NEXT.fetch_add(1, Ordering::SeqCst));
        let list: Vec<String> = privileges.iter().map(|p| p.to_string()).collect();
        self.store.pool().get().await.unwrap()
.execute("INSERT INTO sam_security_profiles (profile_name, builtin, privileges) VALUES ($1, false, $2)", &[&name, &list]).await.unwrap();
        name
    }

    async fn user(&self, tag: &str, profile: &str) -> Account {
        let id = format!("ds-{tag}-{}-{}", self.pid, NEXT.fetch_add(1, Ordering::SeqCst));
        let token = format!("{:064x}", (0x5du128 << 100) | ((self.pid as u128) << 40) | NEXT.fetch_add(1, Ordering::SeqCst) as u128);
        let digest = token_digest(&token).unwrap();
        self.store.provision_account(&id, digest).await.unwrap();
        self.store.set_profile(&self.project, &id, profile).await.unwrap();
        self.store.account(digest).await.unwrap()
    }

    async fn post(&self, who: &Account, activity: &str, body: &str) -> Result<sam_domain::discussions::Post, Failure> {
        self.store.post_comment(who, &self.project, &NewPost { activity_id: activity.into(), body: body.into() }).await
    }

    async fn view(&self, who: &Account, activity: &str, filter: &str, sort: &str) -> Value {
        self.store.read_discussion(who, &self.project, activity, filter, sort).await.unwrap()
    }
}

fn bodies(view: &Value) -> Vec<&str> {
    view["posts"].as_array().unwrap().iter().map(|p| p["body"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn posting_needs_the_item_and_each_account_has_its_own_unread_filter_sort_and_persistence() {
    let Some(store) = test_store() else { return };
    let lab = Lab::new(store).await;
    let poster = lab.profile("Poster", &["view", "post_comments"]).await;
    let reader = lab.profile("Reader", &["view"]).await;
    let (ann, bob, carol) = (lab.user("ann", &poster).await, lab.user("bob", &poster).await, lab.user("carol", &reader).await);

    // Posting is gated by the access item; reading is not.
    assert!(matches!(lab.post(&carol, "A", "not allowed").await, Err(Failure::AccessItemRequired { .. })));
    assert_eq!(lab.view(&carol, "A", "all", "newest").await["can_post"], json!(false));
    lab.post(&ann, "A", "one").await.unwrap();
    lab.post(&bob, "A", "two").await.unwrap();
    lab.post(&ann, "A", "three").await.unwrap();
    assert!(matches!(lab.post(&ann, "A", "   ").await, Err(Failure::Invalid(_))), "empty comment");
    assert!(matches!(lab.post(&ann, "ZZ", "no such activity").await, Err(Failure::Invalid(_))), "unknown activity");
    assert_eq!(lab.view(&ann, "A", "all", "newest").await["can_post"], json!(true));

    // Received / Sent and Newest / Oldest follow the viewer.
    let all = lab.view(&ann, "A", "all", "oldest").await;
    assert_eq!(bodies(&all), ["one", "two", "three"]);
    assert_eq!(bodies(&lab.view(&ann, "A", "all", "newest").await), ["three", "two", "one"]);
    assert_eq!(bodies(&lab.view(&ann, "A", "received", "oldest").await), ["two"]);
    assert_eq!(bodies(&lab.view(&ann, "A", "sent", "newest").await), ["three", "one"]);
    assert_eq!(bodies(&lab.view(&bob, "A", "received", "newest").await), ["three", "one"]);

    // Unread is per account: ann's own posts are never unread; bob has two unread from ann; carol has three.
    assert_eq!(all["unread"], json!(1));
    assert_eq!(lab.view(&bob, "A", "all", "newest").await["unread"], json!(2));
    assert_eq!(lab.view(&carol, "A", "all", "newest").await["unread"], json!(3));
    let summary = lab.store.discussion_summary(&bob, &lab.project).await.unwrap();
    assert_eq!(summary["unread"], json!({"A": 2}));

    // Reading marks nothing; mark_read moves only this account's position, never back and never past the latest.
    let latest = all["latest_seq"].as_i64().unwrap();
    assert_eq!(lab.view(&bob, "A", "all", "newest").await["unread"], json!(2));
    assert!(matches!(lab.store.mark_discussion_read(&bob, &lab.project, &MarkRead { activity_id: "A".into(), through_seq: latest + 1 }).await, Err(Failure::Invalid(_))));
    lab.store.mark_discussion_read(&bob, &lab.project, &MarkRead { activity_id: "A".into(), through_seq: latest }).await.unwrap();
    assert_eq!(lab.view(&bob, "A", "all", "newest").await["unread"], json!(0));
    let back = lab.store.mark_discussion_read(&bob, &lab.project, &MarkRead { activity_id: "A".into(), through_seq: 0 }).await.unwrap();
    assert_eq!(back["last_read_seq"], json!(latest), "a position never moves back");
    assert_eq!(lab.view(&ann, "A", "all", "newest").await["unread"], json!(1), "ann's position is her own");
    lab.post(&ann, "A", "four").await.unwrap();
    assert_eq!(lab.view(&bob, "A", "all", "newest").await["unread"], json!(1), "a new post is unread again");

    // Persistence: a new connection (reopen) shows the same posts and positions.
    let reopened = Store::connect(&std::env::var("SAM_TEST_DATABASE_URL").unwrap()).unwrap();
    let again = reopened.read_discussion(&bob, &lab.project, "A", "all", "oldest").await.unwrap();
    assert_eq!(bodies(&again), ["one", "two", "three", "four"]);
    assert_eq!(again["unread"], json!(1));
    // Another activity is separate.
    assert_eq!(lab.view(&bob, "B", "all", "newest").await["total"], json!(0));
}

#[tokio::test]
async fn the_owner_is_assigned_changed_and_cleared_with_edit_activities_and_a_grant() {
    let Some(store) = test_store() else { return };
    let lab = Lab::new(store).await;
    let editor = lab.profile("Owner editor", &["view", "edit_activities"]).await;
    let reader = lab.profile("Owner reader", &["view"]).await;
    let (ann, bob, carol) = (lab.user("ann", &editor).await, lab.user("bob", &editor).await, lab.user("carol", &reader).await);
    let request = |owner: Option<&Account>, expected: Option<&Account>| OwnerRequest {
        activity_id: "A".into(), owner: owner.map(|a| a.id.clone()), expected_owner: expected.map(|a| a.id.clone()),
    };

    // Without edit_activities the account is refused (at the door in HTTP; here by the transaction's own check).
    assert!(matches!(lab.store.set_activity_owner(&carol, &lab.project, &request(Some(&bob), None)).await, Err(Failure::PrivilegeRequired { .. })));
    lab.store.set_activity_owner(&ann, &lab.project, &request(Some(&bob), None)).await.unwrap();
    assert_eq!(lab.view(&carol, "A", "all", "newest").await["owner"], json!(bob.id));
    assert_eq!(lab.store.discussion_summary(&carol, &lab.project).await.unwrap()["owners"], json!({"A": bob.id}));
    // A stale expectation is refused and nothing changes.
    assert!(matches!(lab.store.set_activity_owner(&ann, &lab.project, &request(Some(&ann), None)).await, Err(Failure::Invalid(_))));
    lab.store.set_activity_owner(&ann, &lab.project, &request(Some(&ann), Some(&bob))).await.unwrap();
    assert_eq!(lab.view(&bob, "A", "all", "newest").await["owner"], json!(ann.id));
    // The owner must hold a grant on this project and be enabled.
    let stranger_id = format!("ds-stranger-{}-{}", lab.pid, NEXT.fetch_add(1, Ordering::SeqCst));
    // The process id keeps the token unique when the tests run again on the same prepared database.
    let digest = token_digest(&format!("{:064x}", (0x5eu128 << 100) | ((lab.pid as u128) << 40) | NEXT.fetch_add(1, Ordering::SeqCst) as u128)).unwrap();
    lab.store.provision_account(&stranger_id, digest).await.unwrap();
    let stranger = OwnerRequest { activity_id: "A".into(), owner: Some(stranger_id), expected_owner: Some(ann.id.clone()) };
    assert!(matches!(lab.store.set_activity_owner(&ann, &lab.project, &stranger).await, Err(Failure::Invalid(_))));
    // Clearing, and an unknown activity.
    lab.store.set_activity_owner(&ann, &lab.project, &request(None, Some(&ann))).await.unwrap();
    assert_eq!(lab.view(&ann, "A", "all", "newest").await["owner"], Value::Null);
    let unknown = OwnerRequest { activity_id: "ZZ".into(), owner: Some(bob.id.clone()), expected_owner: None };
    assert!(matches!(lab.store.set_activity_owner(&ann, &lab.project, &unknown).await, Err(Failure::Invalid(_))));
}
