use crate::{authz::{authorize_active, authorize_active_for_write, authorize_admin}, error::Failure, store::{Account, Store}};
use sam_commands::lan::PreviewCommit;
use sam_domain::planner_profiles::{self as profiles, Listing, Preview, Request, Scope};
use tokio_postgres::{IsolationLevel, Transaction};

pub(crate) const LOCK: i64 = 0x5341_4d50_5033_5052;

pub(crate) async fn read(tx: &Transaction<'_>, actor: &Account) -> Result<Listing, Failure> {
    let mut listing = Listing::default();
    let rows = tx.query("SELECT account_id, payload FROM sam_planner_profiles WHERE account_id IN ('', $1)", &[&actor.id]).await?;
    for row in rows {
        let book = sam_domain::strict_json::parse(&serde_json::to_vec(&row.get::<_, serde_json::Value>(1))?)
.map_err(Failure::Invalid)?;
        if row.get::<_, &str>(0).is_empty() { listing.everyone = book; } else { listing.personal = book; }
    }
    Ok(listing)
}

async fn stage(tx: &Transaction<'_>, actor: &Account, request: &Request, lock: bool) -> Result<Preview, Failure> {
    if lock {
        authorize_active_for_write(tx, actor).await?;
    } else {
        authorize_active(tx, actor).await?;
    }
    if request.scope == Scope::Everyone {
        let mut publisher = actor.clone();
        publisher.global = Some(request.change.global_privilege());
        authorize_admin(tx, &publisher, lock).await?;
    }
    profiles::preview(&read(tx, actor).await?, &actor.id, true, request).map_err(Failure::Invalid)
}

impl Store {
    pub(crate) async fn read_planner_profiles(&self, actor: &Account) -> Result<Listing, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_active(&tx, actor).await?;
        let listing = read(&tx, actor).await?;
        tx.commit().await?;
        Ok(listing)
    }

    pub(crate) async fn preview_planner_profiles(&self, actor: &Account, request: &Request) -> Result<Preview, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let preview = stage(&tx, actor, request, false).await?;
        tx.commit().await?;
        Ok(preview)
    }

    pub(crate) async fn commit_planner_profiles(&self, actor: &Account, approval: &PreviewCommit<Request>) -> Result<Preview, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&LOCK]).await?;
        if approval.request.scope == Scope::Everyone {
            tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&crate::global_security::LOCK]).await?;
        }
        let preview = stage(&tx, actor, &approval.request, true).await?;
        if preview.preview_sha256 != approval.preview_sha256 { return Err(Failure::PreviewMismatch); }
        let owner = match approval.request.scope { Scope::Everyone => "", Scope::CurrentUser => &actor.id };
        let bytes = serde_json::to_vec(&preview.after)?;
        if bytes.len() > 4 << 20 { return Err(Failure::Invalid("The saved profiles exceed 4 MiB.".into())); }
        let payload: serde_json::Value = serde_json::from_slice(&bytes)?;
        tx.execute(
            "INSERT INTO sam_planner_profiles (account_id, payload) VALUES ($1, $2)
             ON CONFLICT (account_id) DO UPDATE SET payload=excluded.payload",
            &[&owner, &payload],
).await?;
        tx.commit().await?;
        Ok(preview)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authz::Need;
    use sam_domain::{layouts::FilterOperator, planner_profiles::{Change, Column, Layout, ProjectFilter, Selection, View}};

    /// The token digest carries the process id, so a rerun on the same prepared database provisions new accounts.
    fn account(id: String, token: u8) -> Account {
        let mut token_digest = [token; 32];
        token_digest[..4].copy_from_slice(&std::process::id().to_be_bytes());
        Account {
            id, token_digest, need: Need::Authenticated, global: None,
            also: Vec::new(), also_items: Vec::new(), resources: Vec::new(),
        }
    }

    #[tokio::test]
    async fn private_layout_is_account_owned_and_lost_publish_privilege_writes_nothing() {
        let Ok(url) = std::env::var("SAM_TEST_DATABASE_URL") else { return; };
        let store = Store::connect(&url).unwrap();
        let alice = account(format!("u3-alice-{}", std::process::id()), 121);
        let bob = account(format!("u3-bob-{}", std::process::id()), 122);
        for user in [&alice, &bob] { store.provision_account(&user.id, user.token_digest).await.unwrap(); }
        let client = store.pool().get().await.unwrap();
        client.execute("INSERT INTO sam_admins (account_id) VALUES ($1) ON CONFLICT DO NOTHING", &[&alice.id]).await.unwrap();
        let name = format!("Weekly U3 {}", std::process::id());
        let mut layout = Layout {
            columns: vec![Column::Name, Column::Eps, Column::ProjectCount],
            group: Some(Column::Eps), group_then: vec![Column::Name], ..Layout::standard(View::Projects)
        };
        layout.project_filters.insert("Current EPS".into(), ProjectFilter {
            field: Column::EpsName, operator: FilterOperator::Equals, value: "Capital".into(), high_value: String::new(),
        });
        layout.active_project_filter = Some("Current EPS".into());
        let request = |scope, revision| Request {
            scope, expected_revision: revision,
            change: Change::SaveLayout {
                view: View::Projects, name: name.clone(), layout: layout.clone(), replace: false,
            },
        };
        let starting = store.read_planner_profiles(&alice).await.unwrap();
        let personal = request(Scope::CurrentUser, starting.personal.revision);
        let review = store.preview_planner_profiles(&alice, &personal).await.unwrap();
        let mismatch = PreviewCommit { request: personal.clone(), preview_sha256: "wrong".into() };
        assert!(matches!(store.commit_planner_profiles(&alice, &mismatch).await, Err(Failure::PreviewMismatch)));
        assert_eq!(store.read_planner_profiles(&alice).await.unwrap().personal, starting.personal);
        let approval = PreviewCommit { request: personal, preview_sha256: review.preview_sha256.clone() };
        assert_eq!(store.commit_planner_profiles(&alice, &approval).await.unwrap(), review);
        assert!(store.commit_planner_profiles(&alice, &approval).await.is_err());
        assert_eq!(store.read_planner_profiles(&alice).await.unwrap().personal, review.after);
        let own = Selection { scope: Scope::CurrentUser, name: name.clone() };
        assert_eq!(store.read_planner_profiles(&alice).await.unwrap().layout(View::Projects, &own), Some(&layout));
        assert!(store.read_planner_profiles(&bob).await.unwrap().layout(View::Projects, &own).is_none());
        let publish = request(Scope::Everyone, starting.everyone.revision);
        let review = store.preview_planner_profiles(&alice, &publish).await.unwrap();
        client.execute("DELETE FROM sam_admins WHERE account_id = $1", &[&alice.id]).await.unwrap();
        let approval = PreviewCommit { request: publish, preview_sha256: review.preview_sha256 };
        assert!(matches!(store.commit_planner_profiles(&alice, &approval).await, Err(Failure::AdminRequired)));
        let shared = Selection { scope: Scope::Everyone, name };
        assert!(store.read_planner_profiles(&bob).await.unwrap().layout(View::Projects, &shared).is_none());
    }
}
