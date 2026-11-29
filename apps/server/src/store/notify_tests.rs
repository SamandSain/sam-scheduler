//! Issue Notify (CONTROLS-017), against a disposable PostgreSQL schema that `sam-server migrate` already prepared:
//! set SAM_TEST_DATABASE_URL (loopback only). Without it they pass without running. Written in the build phase; they
//! run at the end of the whole build. Nothing here sends mail: Notify only writes the local capture and history.
use super::{Account, Store, token_digest};
use crate::error::Failure;
use sam_commands::{Session, new_document};
use sam_domain::{
    issue_notify::Notify,
    mail_settings::{Change, PasswordChange, Protocol, Security, Settings},
};
use serde_json::json;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(1);

fn test_store() -> Option<Store> {
    std::env::var("SAM_TEST_DATABASE_URL").ok().map(|url| Store::connect(&url).unwrap())
}

struct Lab { store: Store, project: String, pid: u32 }

impl Lab {
    async fn new(store: Store) -> Self {
        let pid = std::process::id();
        let project = format!("NT{pid}x{}", NEXT.fetch_add(1, Ordering::SeqCst));
        let mut s = Session::new(new_document(&project, "Notify", "2027-01-04 08:00").unwrap()).unwrap();
        s.allow_direct_family_editing();
        s.execute(serde_json::from_value(json!({"command":"save_issue","issue":{"id":"ISS-1","title":"Crane late","description":"Needs a date.","status":"open"},"replace":false})).unwrap()).unwrap();
        s.schedule().unwrap();
        store.seed(s.state().clone()).await.unwrap();
        Self { store, project, pid }
    }

    async fn viewer(&self, tag: &str) -> Account {
        let name = format!("Viewer {tag} {} {}", self.pid, NEXT.fetch_add(1, Ordering::SeqCst));
        self.store.pool().get().await.unwrap()
.execute("INSERT INTO sam_security_profiles (profile_name, builtin, privileges) VALUES ($1, false, $2)", &[&name, &vec!["view".to_string()]]).await.unwrap();
        let id = format!("nt-{tag}-{}-{}", self.pid, NEXT.fetch_add(1, Ordering::SeqCst));
        let token = format!("{:064x}", (0x6eu128 << 100) | ((self.pid as u128) << 40) | NEXT.fetch_add(1, Ordering::SeqCst) as u128);
        let digest = token_digest(&token).unwrap();
        self.store.provision_account(&id, digest).await.unwrap();
        self.store.set_profile(&self.project, &id, &name).await.unwrap();
        self.store.account(digest).await.unwrap()
    }

    async fn smtp(&self, who: &Account, sender: &str) {
        let settings = Settings { protocol: Protocol::Smtp, sender: sender.into(), smtp_host: "mail.example.invalid".into(),
            port: 587, security: Security::StartTls, username: String::new() };
        self.store.save_mail_settings(who, &Change { expected_revision: 0, settings, password: PasswordChange::Keep }).await.unwrap();
    }

    fn request(&self, to: &[&str]) -> Notify {
        Notify { issue_id: "ISS-1".into(), to: to.iter().map(|a| a.to_string()).collect(), subject: "Issue ISS-1: Crane late".into(), body: "Please look.".into() }
    }
}

#[tokio::test]
async fn notify_needs_the_senders_smtp_settings_and_records_nothing_without_them() {
    let Some(store) = test_store() else { return };
    let lab = Lab::new(store).await;
    let who = lab.viewer("a").await;
    let refused = lab.store.notify_issue(&who, &lab.project, &lab.request(&["x@example.invalid"])).await;
    assert!(matches!(&refused, Err(Failure::Invalid(m)) if m.contains("E-Mail settings")), "{refused:?}");
    let history = lab.store.issue_notifications(&who, &lab.project, "ISS-1").await.unwrap();
    assert!(history["history"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn notify_records_one_capture_row_per_recipient_and_a_history_entry_and_sends_nothing() {
    let Some(store) = test_store() else { return };
    let lab = Lab::new(store).await;
    let who = lab.viewer("a").await;
    lab.smtp(&who, "planner@example.invalid").await;
    let done = lab.store.notify_issue(&who, &lab.project, &lab.request(&["x@example.invalid", " X@Example.invalid ", "y@example.invalid"])).await.unwrap();
    assert_eq!(done["sent"], false);
    assert_eq!(done["seq"], 1);
    assert_eq!(done["captured"].as_array().unwrap().len(), 2, "a duplicate address is recorded once");
    let again = lab.store.notify_issue(&who, &lab.project, &lab.request(&["z@example.invalid"])).await.unwrap();
    assert_eq!(again["seq"], 2);
    let history = lab.store.issue_notifications(&who, &lab.project, "ISS-1").await.unwrap();
    let rows = history["history"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["seq"], 2, "newest first");
    assert_eq!(rows[1]["from"], "planner@example.invalid");
    assert_eq!(rows[1]["to"], json!(["x@example.invalid", "y@example.invalid"]));
    let captured = lab.store.list_captured_messages(&who).await.unwrap();
    assert_eq!(captured["messages"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn notify_refuses_bad_requests_unknown_issues_and_accounts_without_a_grant() {
    let Some(store) = test_store() else { return };
    let lab = Lab::new(store).await;
    let who = lab.viewer("a").await;
    lab.smtp(&who, "planner@example.invalid").await;
    assert!(matches!(lab.store.notify_issue(&who, &lab.project, &lab.request(&[])).await, Err(Failure::Invalid(_))));
    assert!(matches!(lab.store.notify_issue(&who, &lab.project, &lab.request(&["nobody"])).await, Err(Failure::Invalid(_))));
    let unknown = Notify { issue_id: "NOPE".into(), ..lab.request(&["x@example.invalid"]) };
    assert!(matches!(lab.store.notify_issue(&who, &lab.project, &unknown).await, Err(Failure::Invalid(_))));
    let stranger_id = format!("nt-stranger-{}-{}", lab.pid, NEXT.fetch_add(1, Ordering::SeqCst));
    let digest = token_digest(&format!("{:064x}", (0x6fu128 << 100) | ((lab.pid as u128) << 40) | NEXT.fetch_add(1, Ordering::SeqCst) as u128)).unwrap();
    lab.store.provision_account(&stranger_id, digest).await.unwrap();
    let stranger = lab.store.account(digest).await.unwrap();
    assert!(lab.store.notify_issue(&stranger, &lab.project, &lab.request(&["x@example.invalid"])).await.is_err());
    assert!(lab.store.notify_members(&stranger, &lab.project).await.is_err());
}

#[tokio::test]
async fn the_member_selector_offers_an_address_only_for_members_with_smtp_settings() {
    let Some(store) = test_store() else { return };
    let lab = Lab::new(store).await;
    let with = lab.viewer("with").await;
    let without = lab.viewer("without").await;
    lab.smtp(&with, "with@example.invalid").await;
    let members = lab.store.notify_members(&without, &lab.project).await.unwrap();
    let list = members["members"].as_array().unwrap();
    let find = |id: &str| list.iter().find(|m| m["account_id"] == id).unwrap().clone();
    assert_eq!(find(&with.id)["address"], "with@example.invalid");
    assert!(find(&without.id)["address"].is_null());
}
