//! The signed-in account's own User Preferences on SAM's server (INTERFACE-019 part 1). Any enabled account reads
//! and saves its own record and nobody else's: the account is the one the request authenticated as, never a
//! parameter. A save names the revision the account last read; revision 0 is the built-in defaults.
use crate::{authz::authorize_active, error::Failure, store::{Account, Store}};
use sam_domain::user_preferences::{Change, Preferences, Preview};
use serde_json::{Value, json};
use tokio_postgres::{IsolationLevel, Transaction};

pub(crate) async fn load(tx: &Transaction<'_>, account: &str, lock: bool) -> Result<Preferences, Failure> {
    let suffix = if lock { " FOR UPDATE" } else { "" };
    let Some(row) = tx.query_opt(
        &format!("SELECT revision, payload, sha256 FROM sam_user_preferences WHERE account_id = $1{suffix}"), &[&account]).await?
    else {
        return Ok(Preferences::default());
    };
    let (revision, payload, digest): (i64, Value, String) = (row.get(0), row.get(1), row.get(2));
    let saved: Preferences = sam_domain::strict_json::parse(&serde_json::to_vec(&payload)?).map_err(Failure::Invalid)?;
    if saved.revision != revision || digest != sam_domain::sha256(&serde_json::to_vec(&saved)?) {
        return Err(Failure::Invariant("The saved User Preferences failed their integrity check."));
    }
    saved.validate().map_err(Failure::Invalid)?;
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::user_preferences::RoleLimitSource;

    #[tokio::test]
    async fn resource_and_text_preference_commit_rechecks_result_revision_and_account() {
        let Ok(url) = std::env::var("SAM_TEST_DATABASE_URL") else { return };
        let store = Store::connect(&url).unwrap();
        let pid = std::process::id();
        let id = format!("preferences-{pid}");
        let digest = crate::store::token_digest(&format!("{:064x}", (0x705_u64 << 32) | u64::from(pid))).unwrap();
        store.provision_account(&id, digest).await.unwrap();
        let actor = store.account(digest).await.unwrap();
        let defaults = store.read_user_preferences(&actor).await.unwrap();
        let mut settings = Preferences::default().settings;
        settings.role_limit_source = RoleLimitSource::ActivePrimaryResources;
        settings.application.defer_large_text = true;
        let request = Change { expected_revision: 0, settings };
        let shown = store.preview_user_preferences(&actor, &request).await.unwrap();
        assert_eq!(store.read_user_preferences(&actor).await.unwrap(), defaults);
        assert!(store.save_user_preferences(&actor, &request, None).await.is_err());
        assert!(store.save_user_preferences(&actor, &request, Some("wrong")).await.is_err());
        assert_eq!(store.read_user_preferences(&actor).await.unwrap(), defaults);
        let db = store.pool().get().await.unwrap();
        db.execute("UPDATE sam_accounts SET disabled = true WHERE account_id = $1", &[&id]).await.unwrap();
        assert!(store.save_user_preferences(&actor, &request, Some(&shown.preview_sha256)).await.is_err());
        db.execute("UPDATE sam_accounts SET disabled = false WHERE account_id = $1", &[&id]).await.unwrap();
        drop(db);
        assert_eq!(store.read_user_preferences(&actor).await.unwrap(), defaults);
        let saved = store.save_user_preferences(&actor, &request, Some(&shown.preview_sha256)).await.unwrap();
        assert_eq!(saved["preferences"], json!(shown.preferences));
        assert!(matches!(store.save_user_preferences(&actor, &request, Some(&shown.preview_sha256)).await,
            Err(Failure::PreferencesConflict(1))));
        assert_eq!(store.read_user_preferences(&actor).await.unwrap(), saved["preferences"]);
    }
}

impl Store {
    pub(crate) async fn baseline_match_mode(&self, actor: &Account) -> Result<sam_domain::baselines::MatchMode, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let mode = load(&tx, &actor.id, false).await?.settings.baseline_match;
        tx.commit().await?;
        Ok(mode)
    }
    pub(crate) async fn preview_user_preferences(&self, actor: &Account, change: &Change) -> Result<Preview, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_active(&tx, actor).await?;
        let before = load(&tx, &actor.id, false).await?;
        if change.expected_revision != before.revision {
            return Err(Failure::PreferencesConflict(before.revision));
        }
        let preview = before.preview(change).map_err(Failure::Invalid)?;
        tx.commit().await?;
        Ok(preview)
    }

    pub(crate) async fn read_user_preferences(&self, actor: &Account) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_active(&tx, actor).await?;
        let saved = load(&tx, &actor.id, false).await?;
        tx.commit().await?;
        Ok(json!(saved))
    }

    /// Saves nothing unless the account is still enabled, the preferences are at the expected revision, the settings
    /// are valid and something changed.
    pub(crate) async fn save_user_preferences(&self, actor: &Account, change: &Change, approval: Option<&str>) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        // One account's saves are serialised; the row may not exist yet, so lock by key rather than by row.
        tx.query_one("SELECT pg_advisory_xact_lock(hashtextextended($1, 41))", &[&actor.id]).await?;
        crate::authz::authorize_active_for_write(&tx, actor).await?;
        let before = load(&tx, &actor.id, true).await?;
        if change.expected_revision != before.revision {
            return Err(Failure::PreferencesConflict(before.revision));
        }
        let preview = before.approved(change, approval).map_err(Failure::Invalid)?;
        let (after, lines) = (preview.preferences, preview.lines);
        let payload = serde_json::to_value(&after)?;
        let digest = sam_domain::sha256(&serde_json::to_vec(&after)?);
        tx.execute(
            "INSERT INTO sam_user_preferences (account_id, revision, payload, sha256) VALUES ($1, $2, $3, $4)
             ON CONFLICT (account_id) DO UPDATE SET revision = excluded.revision, payload = excluded.payload,
                 sha256 = excluded.sha256, updated_at = statement_timestamp()",
            &[&actor.id, &after.revision, &payload, &digest],
).await?;
        tx.commit().await?;
        Ok(json!({"preferences": after, "lines": lines, "saved": true}))
    }
}
