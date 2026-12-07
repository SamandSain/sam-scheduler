//! Local password verification and session issuance. Other identity providers can issue the
//! same account-bound sessions after proving a mapped identity.
use crate::{accounts::ACCOUNT_LOCK, authz, error::Failure, identity::record_audit, store::{Account, Store, token_digest}};
use ring::{pbkdf2, rand::{SecureRandom, SystemRandom}};
use std::{collections::HashMap, num::NonZeroU32, sync::{Arc, Mutex}, time::{Duration, Instant}};
use tokio::sync::Semaphore;
use tokio_postgres::Row;

const ALGORITHM: &str = "pbkdf2-hmac-sha256";
const MIN_ITERATIONS: i32 = 600_000;
const ITERATIONS: i32 = 600_000;
const MAX_PASSWORD_BYTES: usize = 1024;
const STAGE_LIFETIME: Duration = Duration::from_secs(600);
const MAX_STAGED: usize = 128;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PasswordHash {
    algorithm: String,
    iterations: i32,
    salt: Vec<u8>,
    hash: Vec<u8>,
}

impl PasswordHash {
    fn derive(password: &str) -> Result<Self, Failure> {
        let salt = random_bytes()?;
        let mut hash = [0; 32];
        pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, NonZeroU32::new(ITERATIONS as u32).unwrap(),
            &salt, password.as_bytes(), &mut hash);
        Ok(Self { algorithm: ALGORITHM.into(), iterations: ITERATIONS, salt: salt.to_vec(), hash: hash.to_vec() })
    }

    fn read(row: &Row) -> Option<Self> {
        Some(Self { algorithm: row.get::<_, Option<_>>(2)?, iterations: row.get(3), salt: row.get(4), hash: row.get(5) })
    }

    fn verify(&self, password: &str) -> bool {
        if self.algorithm != ALGORITHM || self.iterations < MIN_ITERATIONS || self.salt.len() != 32 || self.hash.len() != 32 {
            return false;
        }
        pbkdf2::verify(pbkdf2::PBKDF2_HMAC_SHA256, NonZeroU32::new(self.iterations as u32).unwrap(),
            &self.salt, password.as_bytes(), &self.hash).is_ok()
    }

    pub(crate) async fn save(&self, tx: &tokio_postgres::Transaction<'_>, account: &str) -> Result<(), Failure> {
        tx.execute(
            "UPDATE sam_accounts SET password_algorithm = $2, password_iterations = $3, password_salt = $4,
             password_hash = $5 WHERE account_id = $1",
            &[&account, &self.algorithm, &self.iterations, &self.salt, &self.hash],
).await?;
        Ok(())
    }
}

fn random_bytes() -> Result<[u8; 32], Failure> {
    let mut bytes = [0; 32];
    SystemRandom::new().fill(&mut bytes).map_err(|_| Failure::Invariant("SAM could not generate secure random bytes."))?;
    Ok(bytes)
}

/// The password length rule (also checked by `sam-server setup` before it touches the database).
pub(crate) fn check_length(password: &str) -> Result<(), Failure> {
    if password.len() > MAX_PASSWORD_BYTES || password.chars().count() < 15 {
        return Err(Failure::Invalid("Use at least 15 characters and at most 1024 UTF-8 bytes for a SAM password.".into()));
    }
    Ok(())
}

pub(crate) fn valid_username(username: &str) -> bool {
    !username.is_empty() && username.len() <= 1024 && username.trim() == username && !username.contains('\0')
}

pub(crate) fn opaque_id() -> Result<String, Failure> {
    Ok(random_bytes()?.iter().map(|byte| format!("{byte:02x}")).collect())
}

struct Staged {
    actor: String,
    credential: [u8; 32],
    preview_digest: String,
    password: PasswordHash,
    until: Instant,
}

pub(crate) struct State {
    staged: Mutex<HashMap<String, Staged>>,
    work: Arc<Semaphore>,
    next_attempt: Mutex<HashMap<String, Instant>>,
}

impl Default for State {
    fn default() -> Self {
        Self { staged: Mutex::default(), work: Arc::new(Semaphore::new(2)), next_attempt: Mutex::default() }
    }
}

impl State {
    async fn calculate<T: Send + 'static>(
        &self, work: impl FnOnce() -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
        let permit = self.work.clone().try_acquire_owned().map_err(|_| Failure::PasswordBusy)?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            work()
        }).await.map_err(Failure::internal)?
    }

    pub(crate) async fn prepare(&self, password: String) -> Result<PasswordHash, Failure> {
        check_length(&password)?;
        self.calculate(move || PasswordHash::derive(&password)).await
    }

    pub(crate) fn stage(&self, reference: String, actor: &Account, preview_digest: String, password: PasswordHash) -> Result<(), Failure> {
        let now = Instant::now();
        let mut staged = self.staged.lock().map_err(|_| Failure::Invariant("SAM could not stage a password."))?;
        staged.retain(|_, entry| entry.until > now);
        if staged.len() >= MAX_STAGED { return Err(Failure::PasswordBusy); }
        staged.insert(reference, Staged {
            actor: actor.id.clone(), credential: actor.token_digest, preview_digest, password, until: now + STAGE_LIFETIME,
        });
        Ok(())
    }

    pub(crate) fn reviewed(&self, reference: &str, actor: &Account, preview_digest: &str) -> Result<PasswordHash, Failure> {
        let mut staged = self.staged.lock().map_err(|_| Failure::Invariant("SAM could not read the staged password."))?;
        staged.retain(|_, entry| entry.until > Instant::now());
        let entry = staged.get(reference)
.filter(|entry| entry.actor == actor.id && entry.credential == actor.token_digest && entry.preview_digest == preview_digest)
.ok_or(Failure::PreviewMismatch)?;
        Ok(entry.password.clone())
    }

    pub(crate) fn discard(&self, reference: &str) {
        if let Ok(mut staged) = self.staged.lock() { staged.remove(reference); }
    }

    pub(crate) fn throttle_verification(&self, user: &str) -> Result<(), Failure> {
        let now = Instant::now();
        let mut next = self.next_attempt.lock().map_err(|_| Failure::Invariant("SAM could not check the sign-in limit."))?;
        next.retain(|_, until| *until > now);
        if next.len() >= 1024 || next.contains_key(user) { return Err(Failure::PasswordBusy); }
        next.insert(user.to_owned(), now + Duration::from_secs(1));
        Ok(())
    }
}

async fn verify(store: &Store, password: String, hash: Option<PasswordHash>) -> Result<(), Failure> {
    if password.is_empty() || password.len() > MAX_PASSWORD_BYTES { return Err(Failure::InvalidPassword); }
    store.passwords.calculate(move || {
        // Unknown, disabled and token-only accounts still take the password verifier path.
        let valid = match hash {
            Some(hash) => hash.verify(&password),
            None => {
                let dummy = PasswordHash { algorithm: ALGORITHM.into(), iterations: ITERATIONS, salt: vec![0; 32], hash: vec![0; 32] };
                let _ = dummy.verify(&password);
                false
            }
        };
        valid.then_some(()).ok_or(Failure::InvalidPassword)
    }).await
}

const PASSWORD_ROW: &str = "SELECT account_id, revision, password_algorithm, password_iterations, password_salt, password_hash
    FROM sam_accounts WHERE lower(account_id) = lower($1) AND NOT disabled";

#[derive(serde::Serialize)]
pub(crate) struct Session {
    account_id: String,
    token: String,
}

/// The authenticated provider has proved and locked this enabled account in `tx` and
/// holds ACCOUNT_LOCK for the audit record. Sessions carry the SAM account, independent of the provider.
pub(crate) async fn issue_session(
    tx: &tokio_postgres::Transaction<'_>, id: &str, revision: i64, audit_summary: &'static str,
) -> Result<Session, Failure> {
    let token = opaque_id()?;
    let digest = token_digest(&token).ok_or(Failure::Invariant("A generated session credential was invalid."))?;
    tx.execute("DELETE FROM sam_password_sessions WHERE expires_at <= statement_timestamp()", &[]).await?;
    tx.execute(
        "INSERT INTO sam_password_sessions (account_id, token_digest, expires_at)
         VALUES ($1, $2, statement_timestamp() + interval '12 hours')", &[&id, &digest.as_slice()],
).await?;
    record_audit(tx, id, id, "session-login", revision, revision, audit_summary).await?;
    Ok(Session { account_id: id.into(), token })
}

impl Store {
    pub(crate) async fn verify_current_password(&self, actor: &Account, password: String) -> Result<i64, Failure> {
        self.passwords.throttle_verification(&actor.id.to_lowercase())?;
        let row = self.pool().get().await?.query_opt(PASSWORD_ROW, &[&actor.id]).await?;
        verify(self, password, row.as_ref().and_then(PasswordHash::read)).await?;
        row.map(|row| row.get(1)).ok_or(Failure::InvalidPassword)
    }

    pub(crate) async fn password_login(&self, username: &str, password: String) -> Result<Session, Failure> {
        if !valid_username(username) { return Err(Failure::InvalidPassword); }
        self.passwords.throttle_verification(&username.to_lowercase())?;
        let row = self.pool().get().await?.query_opt(PASSWORD_ROW, &[&username]).await?;
        let hash = row.as_ref().and_then(PasswordHash::read);
        verify(self, password, hash.clone()).await?;
        let row = row.ok_or(Failure::InvalidPassword)?;
        let id: String = row.get(0);
        let revision: i64 = row.get(1);
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&ACCOUNT_LOCK]).await?;
        let live = tx.query_opt(&format!("{PASSWORD_ROW} FOR UPDATE"), &[&id]).await?.ok_or(Failure::InvalidPassword)?;
        if live.get::<_, i64>(1) != revision || PasswordHash::read(&live) != hash { return Err(Failure::InvalidPassword); }
        let session = issue_session(&tx, &id, revision, "Signed in with a SAM password.").await?;
        tx.commit().await?;
        Ok(session)
    }

    pub(crate) async fn password_logout(&self, actor: &Account) -> Result<(), Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&ACCOUNT_LOCK]).await?;
        let revision: i64 = tx.query_opt("SELECT revision FROM sam_accounts WHERE account_id = $1 FOR UPDATE", &[&actor.id])
.await?.ok_or(Failure::Unauthorized)?.get(0);
        authz::authorize_active(&tx, actor).await?;
        if tx.execute("DELETE FROM sam_password_sessions WHERE account_id = $1 AND token_digest = $2",
            &[&actor.id, &actor.token_digest.as_slice()]).await? == 0 {
            return Err(Failure::Invalid("This credential is a service token. Manage it in SAM Accounts.".into()));
        }
        record_audit(&tx, &actor.id, &actor.id, "session-logout", revision, revision, "Signed out of a SAM password session.").await?;
        tx.commit().await?;
        Ok(())
    }
}

pub(crate) async fn revoke_sessions(tx: &tokio_postgres::Transaction<'_>, id: &str) -> Result<(), Failure> {
    tx.execute("DELETE FROM sam_password_sessions WHERE account_id = $1", &[&id]).await?;
    Ok(())
}

#[cfg(test)]
mod tests;
