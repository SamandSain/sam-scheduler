//! The 0.4 features' records on a shared project (r25, migration 075), against a disposable PostgreSQL schema that
//! `sam-server migrate` already prepared: set SAM_TEST_DATABASE_URL (loopback only). Without it they pass without
//! running. Written in the build phase; they run at the end of the whole build.
use super::{Account, Store, token_digest};
use crate::authz::{Need, Privilege};
use crate::error::Failure;
use sam_commands::shared_records::{self as sr, DeleteRequest, Kind, WriteRequest};
use sam_commands::{Session, new_document};
use serde_json::json;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(1);

struct Lab {
    store: Store,
    project: String,
    pid: u32,
}

impl Lab {
    async fn new(store: Store) -> Self {
        let pid = std::process::id();
        let project = format!("SR{pid}x{}", NEXT.fetch_add(1, Ordering::SeqCst));
        let mut s = Session::new(new_document(&project, "Records", "2027-01-04 08:00").unwrap()).unwrap();
        s.allow_direct_family_editing();
        s.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8})).unwrap()).unwrap();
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
        let id = format!("sr-{tag}-{}-{}", self.pid, NEXT.fetch_add(1, Ordering::SeqCst));
        let token = format!("{:064x}", (0x5eu128 << 100) | ((self.pid as u128) << 40) | NEXT.fetch_add(1, Ordering::SeqCst) as u128);
        let digest = token_digest(&token).unwrap();
        self.store.provision_account(&id, digest).await.unwrap();
        self.store.set_profile(&self.project, &id, profile).await.unwrap();
        self.store.account(digest).await.unwrap()
    }

    async fn write(&self, who: &Account, kind: Kind, name: &str, expected: Option<i64>, body: serde_json::Value, file: Option<&[u8]>) -> Result<sr::Receipt, Failure> {
        let request = WriteRequest { kind, name: name.into(), expected_revision: expected, body, attachment_base64: file.map(sr::encode) };
        // The route table gives /shared-record-write the activity-editing privilege.
        self.store.shared_records_write(&self.project, &who.needing(Need::Project(Privilege::EditActivities)), request).await
    }

    async fn delete(&self, who: &Account, kind: Kind, name: &str, revision: i64) -> Result<sr::Receipt, Failure> {
        let request = DeleteRequest { kind, name: name.into(), expected_revision: revision };
        self.store.shared_records_delete(&self.project, &who.needing(Need::Project(Privilege::EditActivities)), request).await
    }

    async fn logged(&self) -> Vec<(String, String, String, i64, String)> {
        self.store.pool().get().await.unwrap()
.query("SELECT kind, name, action, revision, account_id FROM sam_shared_record_log WHERE project_id = $1 ORDER BY log_id", &[&self.project]).await.unwrap()
.iter().map(|r| (r.get(0), r.get(1), r.get(2), r.get(3), r.get(4))).collect()
    }
}

fn test_store() -> Option<Store> {
    std::env::var("SAM_TEST_DATABASE_URL").ok().map(|url| Store::connect(&url).unwrap())
}

#[tokio::test]
async fn a_team_shares_records_with_privileges_stale_refusal_and_an_audit_log() {
    let Some(store) = test_store() else { return };
    let lab = Lab::new(store).await;
    let editor = lab.profile("Editor", &["view", "edit_activities"]).await;
    let viewer = lab.profile("Viewer", &["view"]).await;
    let (ana, bo, cy) = (lab.user("ana", &editor).await, lab.user("bo", &editor).await, lab.user("cy", &viewer).await);

    // An editor records a submission with its schedule copy; a viewer reads it, and cannot write.
    let body = json!({"version": 1, "name": "UP04, May 2027", "project_id": lab.project, "data_date": "2027-05-02"});
    let receipt = lab.write(&ana, Kind::Submission, "UP04, May 2027", None, body.clone(), Some(b"ERMHDR\t8.4\n")).await.unwrap();
    assert_eq!(receipt.revision, 1);
    let listing = lab.store.shared_records_list(&lab.project, &cy, Some(Kind::Submission)).await.unwrap();
    assert_eq!(listing.records.len(), 1);
    assert_eq!(listing.records[0].updated_by, ana.id);
    assert_eq!(listing.records[0].attachment_bytes, 11);
    assert!(listing.records[0].attachment_base64.is_none(), "a listing carries no files");
    let read = lab.store.shared_records_read(&lab.project, &cy, Kind::Submission, "UP04, May 2027").await.unwrap().unwrap();
    assert_eq!(sr::decode(read.attachment_base64.as_deref().unwrap()).unwrap(), b"ERMHDR\t8.4\n");
    assert_eq!(read.body, body, "the body comes back as it went in");
    assert!(lab.store.shared_records_read(&lab.project, &cy, Kind::Submission, "UP99").await.unwrap().is_none());
    assert!(lab.write(&cy, Kind::HealthMarks, sr::MARKS_NAME, None, json!({"version": 1}), None).await.is_err(), "a viewer cannot write");
    assert!(lab.delete(&cy, Kind::Submission, "UP04, May 2027", 1).await.is_err(), "a viewer cannot delete");

    // A stale write is refused in plain words; a pack name already recorded is refused.
    lab.write(&ana, Kind::PackSettings, sr::SETTINGS_NAME, None, json!({"version": 1, "zip": true}), None).await.unwrap();
    lab.write(&ana, Kind::PackSettings, sr::SETTINGS_NAME, Some(1), json!({"version": 1, "zip": false}), None).await.unwrap();
    let stale = lab.write(&bo, Kind::PackSettings, sr::SETTINGS_NAME, Some(1), json!({"version": 1, "zip": true}), None).await.unwrap_err();
    assert!(matches!(&stale, Failure::LayoutStale { current: 2, message } if message.starts_with("Someone else changed this since you opened it")), "{stale}");
    let again = lab.write(&bo, Kind::Submission, "UP04, May 2027", None, body.clone(), None).await.unwrap_err();
    assert!(again.to_string().contains("already recorded"), "{again}");
    // Size and shape limits refuse with nothing kept.
    let big = vec![0u8; sr::MAX_ATTACHMENT_BYTES + 1];
    assert!(matches!(lab.write(&ana, Kind::Submission, "UP05", None, body.clone(), Some(&big)).await, Err(Failure::Invalid(_))));
    assert!(matches!(lab.write(&ana, Kind::PackSettings, "other", None, json!({"version": 1}), None).await, Err(Failure::Invalid(_))));
    assert!(matches!(lab.write(&ana, Kind::TimeImpact, "A", None, json!({"version": 2}), None).await, Err(Failure::Invalid(_))), "a newer SAM's body is refused");
    assert_eq!(lab.store.shared_records_list(&lab.project, &cy, None).await.unwrap().records.len(), 2);

    // Delete, stale delete, and the audit log of every write and delete.
    assert!(matches!(lab.delete(&bo, Kind::PackSettings, sr::SETTINGS_NAME, 1).await, Err(Failure::LayoutStale { .. })));
    lab.delete(&bo, Kind::PackSettings, sr::SETTINGS_NAME, 2).await.unwrap();
    assert_eq!(lab.store.shared_records_list(&lab.project, &cy, Some(Kind::PackSettings)).await.unwrap().records.len(), 0);
    let log = lab.logged().await;
    let actions: Vec<(&str, &str, i64)> = log.iter().map(|(k, _, a, r, _)| (k.as_str(), a.as_str(), *r)).collect();
    assert_eq!(actions, [("submission", "write", 1), ("pack-settings", "write", 1), ("pack-settings", "write", 2), ("pack-settings", "delete", 0)]);
    assert_eq!(log[3].4, bo.id, "the log names who deleted it");
}

#[tokio::test]
async fn a_person_who_cannot_see_the_whole_project_reads_no_records() {
    let Some(store) = test_store() else { return };
    let lab = Lab::new(store).await;
    let editor = lab.profile("Editor", &["view", "edit_activities"]).await;
    let ana = lab.user("ana", &editor).await;
    lab.write(&ana, Kind::HealthMarks, sr::MARKS_NAME, None, json!({"version": 1, "project": lab.project, "marks": []}), None).await.unwrap();
    // An account with no membership at all is told nothing about the project.
    let outsider_token = token_digest(&format!("{:064x}", (0x5fu128 << 100) | ((lab.pid as u128) << 40) | NEXT.fetch_add(1, Ordering::SeqCst) as u128)).unwrap();
    lab.store.provision_account(&format!("sr-out-{}-{}", lab.pid, NEXT.fetch_add(1, Ordering::SeqCst)), outsider_token).await.unwrap();
    let outsider = lab.store.account(outsider_token).await.unwrap();
    assert!(matches!(lab.store.shared_records_list(&lab.project, &outsider, None).await, Err(Failure::NotFound)));
    assert!(matches!(lab.store.shared_records_read(&lab.project, &outsider, Kind::HealthMarks, sr::MARKS_NAME).await, Err(Failure::NotFound)));
}

#[test]
fn the_route_table_gives_reads_view_and_writes_the_activity_editing_privilege() {
    use crate::authz::route_need;
    for read in ["/api/v1/projects/{id}/shared-records", "/api/v1/projects/{id}/shared-record"] {
        assert_eq!(route_need(read), Some(Need::Project(Privilege::View)), "{read}");
    }
    for write in ["/api/v1/projects/{id}/shared-record-write", "/api/v1/projects/{id}/shared-record-delete"] {
        assert_eq!(route_need(write), Some(Need::Project(Privilege::EditActivities)), "{write}");
    }
}
