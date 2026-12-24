//! Local password verification and session issuance. Other identity providers can issue the
//! same account-bound sessions after proving a mapped identity.
use crate::{accounts::ACCOUNT_LOCK, authz, error::Failure, identity::record_audit, store::{Account, Store, token_digest}};
use ring::{pbkdf2, rand::{SecureRandom, SystemRandom}};
use std::{collections::HashMap, future::Future, net::IpAddr, num::NonZeroU32, sync::{Arc, Mutex}, time::{Duration, Instant}};
use tokio::sync::Semaphore;
use tokio_postgres::Row;

const ALGORITHM: &str = "pbkdf2-hmac-sha256";
const MIN_ITERATIONS: i32 = 600_000;
const ITERATIONS: i32 = 600_000;
const MAX_PASSWORD_BYTES: usize = 1024;
const STAGE_LIFETIME: Duration = Duration::from_secs(600);
const MAX_STAGED: usize = 128;
/// How many sign-in names are paced at once. A full table drops the entry that is closest to expiring; it never refuses a
/// real user because someone else sent many names.
const MAX_TRACKED_NAMES: usize = 1024;
/// Failed sign-ins one address may make in one window before further sign-ins from it are refused until the window ends.
pub(crate) const ADDRESS_FAILURES: u32 = 10;
pub(crate) const ADDRESS_WINDOW: Duration = Duration::from_secs(300);
/// How many addresses are tracked at once; a full table drops the one whose window started first.
const MAX_TRACKED_ADDRESSES: usize = 4096;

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

pub(crate) fn random_bytes() -> Result<[u8; 32], Failure> {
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
    by_address: Mutex<AddressThrottle>,
}

impl Default for State {
    fn default() -> Self {
        Self { staged: Mutex::default(), work: Arc::new(Semaphore::new(2)), next_attempt: Mutex::default(), by_address: Mutex::default() }
    }
}

/// The address a failed sign-in is counted against: an IPv6 address stands for its whole /64, because one subscriber
/// usually holds a whole /64.
pub(crate) fn throttle_key(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V6(v6) => {
            let mut octets = v6.octets();
            octets[8..].fill(0);
            IpAddr::V6(octets.into())
        }
        v4 => v4,
    }
}

/// Failed sign-ins per address in a fixed window that starts at the address's first failure.
#[derive(Default)]
pub(crate) struct AddressThrottle {
    windows: HashMap<IpAddr, (Instant, u32)>,
}

impl AddressThrottle {
    fn forget_expired(&mut self, now: Instant) {
        self.windows.retain(|_, (started, _)| *started + ADDRESS_WINDOW > now);
    }

    /// True while the address has used up its failures in the current window.
    pub(crate) fn blocked(&mut self, address: IpAddr, now: Instant) -> bool {
        self.forget_expired(now);
        self.windows.get(&throttle_key(address)).is_some_and(|(_, failures)| *failures >= ADDRESS_FAILURES)
    }

    /// Counts one failed sign-in; returns true when this one used up the address's failures.
    pub(crate) fn failed(&mut self, address: IpAddr, now: Instant) -> bool {
        self.forget_expired(now);
        let key = throttle_key(address);
        if !self.windows.contains_key(&key) && self.windows.len() >= MAX_TRACKED_ADDRESSES {
            if let Some(oldest) = self.windows.iter().min_by_key(|(_, (started, _))| *started).map(|(key, _)| *key) {
                self.windows.remove(&oldest);
            }
        }
        let entry = self.windows.entry(key).or_insert((now, 0));
        entry.1 += 1;
        entry.1 == ADDRESS_FAILURES
    }
}

impl State {
    async fn calculate<T: Send + 'static>(
        &self, work: impl FnOnce() -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
        // Two at a time, because each check takes memory on purpose; the next one waits its turn for up to ten seconds.
        let permit = tokio::time::timeout(Duration::from_secs(10), self.work.clone().acquire_owned()).await
.ok().and_then(Result::ok).ok_or(Failure::PasswordBusy)?;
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
        if next.contains_key(user) { return Err(Failure::PasswordBusy); }
        // A flood of different names must not lock real users out: make room by dropping the entry nearest to expiry.
        while next.len() >= MAX_TRACKED_NAMES {
            let Some(oldest) = next.iter().min_by_key(|(_, until)| **until).map(|(name, _)| name.clone()) else { break };
            next.remove(&oldest);
        }
        next.insert(user.to_owned(), now + Duration::from_secs(1));
        Ok(())
    }

    /// Refuses a sign-in from an address that has failed too often in the current window. No address (a request whose
    /// origin is unknown) is not limited here.
    pub(crate) fn check_address(&self, address: Option<IpAddr>) -> Result<(), Failure> {
        let Some(address) = address else { return Ok(()) };
        let mut throttle = self.by_address.lock().map_err(|_| Failure::Invariant("SAM could not check the sign-in limit."))?;
        if throttle.blocked(address, Instant::now()) { return Err(Failure::PasswordBusy); }
        Ok(())
    }

    /// Counts one failed sign-in against the address and logs it.
    pub(crate) fn note_failure(&self, address: Option<IpAddr>) {
        let Some(address) = address else { return };
        let reached = match self.by_address.lock() {
            Ok(mut throttle) => throttle.failed(address, Instant::now()),
            Err(_) => false,
        };
        crate::logging::line(&format!("Failed SAM sign-in from {address}."));
        if reached {
            crate::logging::line(&format!("Sign-in limit reached for {address}: further sign-ins from it are refused for up to {} minutes.", ADDRESS_WINDOW.as_secs() / 60));
        }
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
    /// Runs a sign-in attempt under the per-address limit (in addition to the per-name pacing the attempt does itself):
    /// refused at once when the address has used up its failures, and a wrong password counts as one failure.
    pub(crate) async fn limited_by_address<T>(&self, address: Option<IpAddr>, attempt: impl Future<Output = Result<T, Failure>>) -> Result<T, Failure> {
        self.passwords.check_address(address)?;
        let result = attempt.await;
        if matches!(result, Err(Failure::InvalidPassword)) { self.passwords.note_failure(address); }
        result
    }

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
    tx.execute("DELETE FROM sam_agent_codes WHERE account_id = $1", &[&id]).await?;
    tx.execute("DELETE FROM sam_agent_grants WHERE account_id = $1", &[&id]).await?;
    tx.execute("DELETE FROM sam_password_sessions WHERE account_id = $1", &[&id]).await?;
    Ok(())
}

/// Ends every password session of the account except the one whose token digest is `keep` (the sign-in that changed the
/// password). When `keep` is not a session (a script token made the change) every session ends, as `revoke_sessions`.
pub(crate) async fn revoke_other_sessions(tx: &tokio_postgres::Transaction<'_>, id: &str, keep: &[u8; 32]) -> Result<(), Failure> {
    tx.execute("DELETE FROM sam_agent_codes WHERE account_id = $1", &[&id]).await?;
    tx.execute("DELETE FROM sam_agent_grants WHERE account_id = $1", &[&id]).await?;
    tx.execute("DELETE FROM sam_password_sessions WHERE account_id = $1 AND token_digest <> $2", &[&id, &keep.as_slice()]).await?;
    Ok(())
}

#[cfg(test)]
mod tests;
