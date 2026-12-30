//! The live access removed by a reviewed account deletion. Authored records keep the account key. The account's own
//! E-Mail settings (with the sealed SMTP password), its captured test messages, its User Preferences and its account
//! information (display name, e-mail address) are removed too: the account row is kept for history, so those tables'
//! decision,).
use crate::{error::Failure, global_security, passwords};
use sam_domain::global_security::UserObs;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio_postgres::{Row, Transaction};

#[derive(Serialize)]
struct OfflineSession {
    project_id: String,
    base_revision: i64,
}

#[derive(Serialize)]
struct ProjectLock {
    project_id: String,
    kind: String,
    base_revision: i64,
}

#[derive(Serialize)]
pub(super) struct Access {
    pub(super) reviewed_by: String,
    password_sessions: usize,
    #[serde(skip)]
    pub(super) session_fingerprint: [u8; 32],
    global_profile: Option<String>,
    obs_assignments: Vec<UserObs>,
    eps_namespaces: Vec<String>,
    offline_eligible: bool,
    offline_sessions: Vec<OfflineSession>,
    project_locks: Vec<ProjectLock>,
    /// The account's E-Mail settings row (INTERFACE-034), and whether it holds a stored (sealed) SMTP password.
    mail_settings: bool,
    mail_password: bool,
    /// Test messages in SAM's local mail capture for the account.
    captured_messages: usize,
    /// The account's saved User Preferences, and its account information (display name and e-mail address).
    user_preferences: bool,
    account_info: bool,
}

// The target account is already locked on Commit. This also pins existing access rows
// against concurrent revocation, changes to permissions, and project removal.
async fn rows(tx: &Transaction<'_>, query: &str, id: &str, lock: bool) -> Result<Vec<Row>, Failure> {
    let suffix = if lock { " FOR UPDATE" } else { "" };
    Ok(tx.query(&format!("{query}{suffix}"), &[&id]).await?)
}

pub(super) async fn stage(
    tx: &Transaction<'_>, id: &str, actor: &str, lock: bool,
) -> Result<Access, Failure> {
    let sessions = rows(tx,
        "SELECT token_digest FROM sam_password_sessions
         WHERE account_id = $1 AND expires_at > statement_timestamp() ORDER BY token_digest",
        id, lock).await?;
    let mut fingerprint = Sha256::new();
    for session in &sessions {
        fingerprint.update(session.get::<_, &[u8]>(0));
    }
    let settings = global_security::load(tx, false).await?;
    let eps_namespaces = rows(tx,
        "SELECT source_namespace FROM sam_eps_managers WHERE account_id = $1 ORDER BY source_namespace COLLATE \"C\"",
        id, lock).await?.iter().map(|r| r.get(0)).collect();
    let offline_eligible = !rows(tx, "SELECT 1 FROM sam_offline_accounts WHERE account_id = $1", id, lock)
.await?.is_empty();
    let offline_sessions = rows(tx,
        "SELECT project_id, base_revision FROM sam_offline_sessions WHERE account_id = $1 ORDER BY project_id COLLATE \"C\"",
        id, lock).await?.iter().map(|r| OfflineSession { project_id: r.get(0), base_revision: r.get(1) }).collect();
    let project_locks = rows(tx,
        "SELECT project_id, kind, base_revision FROM sam_project_locks WHERE holder_account_id = $1 ORDER BY project_id COLLATE \"C\"",
        id, lock).await?.iter().map(|r| ProjectLock { project_id: r.get(0), kind: r.get(1), base_revision: r.get(2) }).collect();
    // A plain-text password left by an earlier build counts as stored too (the server refuses to start with one).
    let mail = rows(tx,
        "SELECT password_sealed IS NOT NULL OR password IS NOT NULL FROM sam_mail_settings WHERE account_id = $1",
        id, lock).await?;
    let captured_messages = rows(tx, "SELECT capture_id FROM sam_mail_capture WHERE account_id = $1", id, lock).await?.len();
    let user_preferences = !rows(tx, "SELECT 1 FROM sam_user_preferences WHERE account_id = $1", id, lock).await?.is_empty();
    let account_info = !rows(tx, "SELECT 1 FROM sam_account_info WHERE account_id = $1", id, lock).await?.is_empty();
    Ok(Access {
        reviewed_by: actor.into(),
        password_sessions: sessions.len(),
        session_fingerprint: fingerprint.finalize().into(),
        global_profile: settings.accounts.get(id).cloned(),
        obs_assignments: settings.user_obs.into_iter().filter(|assignment| assignment.account == id).collect(),
        eps_namespaces,
        offline_eligible,
        offline_sessions,
        project_locks,
        mail_settings: !mail.is_empty(),
        mail_password: mail.first().is_some_and(|row| row.get::<_, bool>(0)),
        captured_messages,
        user_preferences,
        account_info,
    })
}

impl Access {
    pub(super) fn describe(&self, id: &str, before: &super::AccountView, effects: &mut Vec<String>) {
        effects.push(format!("Permanently removes {id}'s access to the shared server and reserves the account name for history."));
        if before.has_token { effects.push("Revokes the SAM service token.".into()); }
        if before.has_password { effects.push("Removes the stored SAM password verifier.".into()); }
        effects.push(format!("Ends {} active password session(s).", self.password_sessions));
        if before.administrator { effects.push("Removes the SAM administrator role.".into()); }
        if let Some(profile) = &self.global_profile {
            effects.push(format!("Removes the global security profile assignment {profile}."));
        }
        for assignment in &self.obs_assignments {
            effects.push(format!("Removes the OBS assignment {} with project profile {}.", assignment.obs, assignment.profile));
        }
        for grant in &before.grants {
            effects.push(format!("Removes the {} membership on project {}.", grant.profile, grant.project_id));
        }
        for namespace in &self.eps_namespaces {
            effects.push(format!("Removes EPS management access for {namespace}."));
        }
        if self.offline_eligible { effects.push("Removes permission to start offline work.".into()); }
        for session in &self.offline_sessions {
            effects.push(format!("Ends the offline session for project {} (base revision {}).", session.project_id, session.base_revision));
        }
        for lock in &self.project_locks {
            effects.push(format!("Releases the {} lock on project {} (base revision {}).", lock.kind, lock.project_id, lock.base_revision));
        }
        if self.mail_settings {
            effects.push(if self.mail_password {
                "Deletes the account's E-Mail settings and its stored SMTP password.".to_string()
            } else {
                "Deletes the account's E-Mail settings.".to_string()
            });
        }
        if self.captured_messages > 0 {
            effects.push(format!("Deletes {} test message(s) in SAM's local mail capture.", self.captured_messages));
        }
        if self.user_preferences {
            effects.push("Deletes the account's saved User Preferences.".into());
        }
        if self.account_info {
            effects.push("Deletes the account's display name and e-mail address.".into());
        }
        effects.push(format!("Project revisions, audit and consent history, discussions and assignments, offline reconciliation history, and other saved records keep {id}'s name wherever they already record it."));
    }
}

pub(super) async fn commit(tx: &Transaction<'_>, id: &str, actor: &str) -> Result<(), Failure> {
    let mut settings = global_security::load(tx, false).await?;
    let assigned_profile = settings.accounts.remove(id).is_some();
    let assigned_obs = settings.user_obs.iter().any(|assignment| assignment.account == id);
    if assigned_profile || assigned_obs {
        settings.user_obs.retain(|assignment| assignment.account != id);
        settings.revision += 1;
        global_security::save(tx, &settings, actor).await?;
    }
    passwords::revoke_sessions(tx, id).await?;
    for table in [
        "sam_admins", "sam_project_memberships", "sam_eps_managers", "sam_offline_accounts", "sam_offline_sessions",
        "sam_project_shares", "sam_guests", "sam_exercise_copies", "sam_exercise_members", "sam_class_links",
        // The account's own E-Mail settings, its sealed SMTP password and its captured test messages, its User
        // Preferences and its account information.
        "sam_mail_settings", "sam_mail_capture", "sam_user_preferences", "sam_account_info",
    ] {
        tx.execute(&format!("DELETE FROM {table} WHERE account_id = $1"), &[&id]).await?;
    }
    tx.execute("DELETE FROM sam_project_locks WHERE holder_account_id = $1", &[&id]).await?;
    tx.execute(
        "UPDATE sam_accounts SET disabled = true, deleted_at = statement_timestamp(), token_digest = NULL,
         password_algorithm = NULL, password_iterations = NULL, password_salt = NULL, password_hash = NULL,
         revision = revision + 1 WHERE account_id = $1",
        &[&id],
).await?;
    Ok(())
}
