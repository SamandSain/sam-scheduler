//! The signed-in account's own E-Mail settings on SAM's server (INTERFACE-034) and SAM's local mail capture. Any enabled
//! account reads and saves its own record and nobody else's: the account is the one the request authenticated as, never
//! a parameter. A save names the revision the account last read; revision 0 is the built-in defaults (e-mail off).
//! The password is kept encrypted (sealing.rs, column `password_sealed`) and is never returned or logged: a read says
//! only whether one is stored. Nothing here opens a connection to a mail server: a test message is only recorded in
//! `sam_mail_capture`.
use crate::{authz::authorize_active, error::Failure, sealing::{KEY_ENV, MAIL_PASSWORD, SecretKey}, store::{Account, Store}};
use sam_domain::mail_settings::{Captured, Change, Mail, PasswordChange, Settings, TestMessage};
use serde_json::{Value, json};
use tokio_postgres::{IsolationLevel, Transaction};

#[cfg(test)]
mod tests;

/// The newest captured messages one account can list.
const CAPTURE_LIST: i64 = 50;

const PLAIN_LEFT: &str = "An E-Mail password is still stored unencrypted. Run sam-server migrate with SAM_SECRET_KEY_FILE set.";

pub(crate) async fn load(tx: &Transaction<'_>, account: &str, lock: bool) -> Result<Mail, Failure> {
    let suffix = if lock { " FOR UPDATE" } else { "" };
    let Some(row) = tx.query_opt(
        &format!("SELECT revision, payload, sha256, password_sealed IS NOT NULL, password IS NOT NULL FROM sam_mail_settings WHERE account_id = $1{suffix}"),
        &[&account]).await?
    else {
        return Ok(Mail::default());
    };
    // The upgrade and restore empty the plain-text column; a value there means something bypassed them.
    if row.get::<_, bool>(4) {
        return Err(Failure::Invariant(PLAIN_LEFT));
    }
    let (revision, payload, digest, password_set): (i64, Value, String, bool) = (row.get(0), row.get(1), row.get(2), row.get(3));
    let settings: Settings = sam_domain::strict_json::parse(&serde_json::to_vec(&payload)?).map_err(Failure::Invalid)?;
    if digest != sam_domain::sha256(&serde_json::to_vec(&settings)?) {
        return Err(Failure::Invariant("The saved E-Mail settings failed their integrity check."));
    }
    settings.validate().map_err(Failure::Invalid)?;
    Ok(Mail { revision, settings, password_set })
}

fn security_word(settings: &Settings) -> Result<String, Failure> {
    Ok(serde_json::to_value(settings.security)?.as_str().unwrap_or("none").to_string())
}

fn no_key() -> Failure {
    Failure::Invalid(format!(
        "This SAM server has no secret key, so it cannot store an E-Mail password. The server administrator sets {KEY_ENV} \
         (sam-server new-secret-key FILE writes one) and restarts the server. Nothing was saved."))
}

/// Encrypts every E-Mail password that a build before encryption at rest stored as plain text, in the caller's
/// transaction (an upgrade or a restore), and empties the plain-text column. Returns how many it encrypted. When there
/// is something to encrypt and no key, it refuses, so the caller's transaction writes nothing. The settings revision
/// and digest are unchanged: the settings did not change, only how the password is kept.
pub(crate) async fn seal_plaintext_passwords(tx: &Transaction<'_>, key: Option<&SecretKey>) -> Result<u64, Failure> {
    let rows = tx.query(
        "SELECT account_id, password FROM sam_mail_settings WHERE password IS NOT NULL ORDER BY account_id FOR UPDATE", &[]).await?;
    if rows.is_empty() {
        return Ok(0);
    }
    let Some(key) = key else {
        return Err(Failure::Invalid(format!(
            "{} stored E-Mail password(s) are kept as plain text by an earlier SAM build and must be encrypted now. Set {KEY_ENV} \
             to the server's secret key file (sam-server new-secret-key FILE writes one) and run this again. Nothing was changed.",
            rows.len())));
    };
    for row in &rows {
        let (account, plain): (String, String) = (row.get(0), row.get(1));
        let sealed = key.seal(MAIL_PASSWORD, &account, &plain)?;
        tx.execute("UPDATE sam_mail_settings SET password = NULL, password_sealed = $2 WHERE account_id = $1",
            &[&account, &sealed]).await?;
    }
    Ok(rows.len() as u64)
}

/// What a starting server must know about the stored E-Mail passwords. A plain-text password left over refuses the
/// start (run migrate with the key). Passwords sealed under a key this server does not hold are kept and reported:
/// they cannot be opened here, and an account that saves a new password replaces its own.
pub(crate) async fn check_stored_passwords(store: &Store) -> Result<Option<String>, Failure> {
    let client = store.pool().get().await?;
    let plain: i64 = client.query_one("SELECT count(*) FROM sam_mail_settings WHERE password IS NOT NULL", &[]).await?.get(0);
    if plain > 0 {
        return Err(Failure::Invalid(format!(
            "{plain} stored E-Mail password(s) are not encrypted. Run sam-server migrate with {KEY_ENV} set; the server does not start until they are encrypted.")));
    }
    let sealed = client.query("SELECT password_sealed FROM sam_mail_settings WHERE password_sealed IS NOT NULL", &[]).await?;
    let held = store.secret_key().map(SecretKey::id);
    let elsewhere = sealed.iter().filter(|row| crate::sealing::key_id_of(row.get(0)) != held).count();
    Ok((elsewhere > 0).then(|| match held {
        None => format!("{elsewhere} stored E-Mail password(s) are encrypted and this server has no secret key ({KEY_ENV}). They are kept; saving a new E-Mail password needs the key."),
        Some(id) => format!("{elsewhere} stored E-Mail password(s) were encrypted with another secret key than this server's ({id}). They are kept but cannot be opened here; an account that saves a new password replaces its own."),
    }))
}

impl Store {
    pub(crate) async fn read_mail_settings(&self, actor: &Account) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_active(&tx, actor).await?;
        let saved = load(&tx, &actor.id, false).await?;
        tx.commit().await?;
        Ok(json!(saved))
    }

    /// Saves nothing unless the account is still enabled, the settings are at the expected revision, the change is
    /// valid and something changed.
    pub(crate) async fn save_mail_settings(&self, actor: &Account, change: &Change) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        // One account's saves are serialised; the row may not exist yet, so lock by key rather than by row.
        tx.query_one("SELECT pg_advisory_xact_lock(hashtextextended($1, 47))", &[&actor.id]).await?;
        crate::authz::authorize_active_for_write(&tx, actor).await?;
        let before = load(&tx, &actor.id, true).await?;
        if change.expected_revision != before.revision {
            return Err(Failure::MailConflict(before.revision));
        }
        let (after, lines) = before.apply(change).map_err(Failure::Invalid)?;
        let payload = serde_json::to_value(&after.settings)?;
        let digest = sam_domain::sha256(&serde_json::to_vec(&after.settings)?);
        // Keep leaves the stored password as it is; Clear removes it; Set replaces it with the new one sealed under the
        // server's key, so the plain text never reaches the database. No key refuses the save before anything is written.
        let (replace, new_password): (bool, Option<String>) = match &change.password {
            PasswordChange::Keep => (false, None),
            PasswordChange::Clear => (true, None),
            PasswordChange::Set { value } => {
                let key = self.secret_key().ok_or_else(no_key)?;
                (true, Some(key.seal(MAIL_PASSWORD, &actor.id, value)?))
            }
        };
        tx.execute(
            "INSERT INTO sam_mail_settings (account_id, revision, payload, sha256, password_sealed) VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (account_id) DO UPDATE SET revision = excluded.revision, payload = excluded.payload,
                 sha256 = excluded.sha256, updated_at = statement_timestamp(),
                 password_sealed = CASE WHEN $6 THEN excluded.password_sealed ELSE sam_mail_settings.password_sealed END",
            &[&actor.id, &after.revision, &payload, &digest, &new_password, &replace],
).await?;
        tx.commit().await?;
        Ok(json!({"mail": after, "lines": lines, "saved": true}))
    }

    /// Records a test message in the local mail capture. The account's saved settings must have e-mail turned on.
    /// Nothing is sent: there is no connection to any mail server.
    pub(crate) async fn capture_test_message(&self, actor: &Account, request: &TestMessage) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        crate::authz::authorize_active_for_write(&tx, actor).await?;
        let saved = load(&tx, &actor.id, true).await?;
        let (subject, body) = saved.test_message(request).map_err(Failure::Invalid)?;
        let settings = &saved.settings;
        let (port, security) = (i32::try_from(settings.port).map_err(|_| Failure::Invariant("The saved E-Mail port is out of range."))?, security_word(settings)?);
        let id: i64 = tx.query_one(
            "INSERT INTO sam_mail_capture (account_id, from_address, to_address, subject, body, host, port, security)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING capture_id",
            &[&actor.id, &settings.sender, &request.to, &subject, &body, &settings.smtp_host, &port, &security],
).await?.get(0);
        tx.commit().await?;
        Ok(json!({"captured": true, "sent": false, "id": id}))
    }

    pub(crate) async fn list_captured_messages(&self, actor: &Account) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_active(&tx, actor).await?;
        let rows = tx.query(
            "SELECT capture_id, from_address, to_address, subject, body, host, port, security FROM sam_mail_capture
             WHERE account_id = $1 ORDER BY capture_id DESC LIMIT $2", &[&actor.id, &CAPTURE_LIST]).await?;
        tx.commit().await?;
        let mut messages = Vec::with_capacity(rows.len());
        for row in rows {
            let (port, security): (i32, String) = (row.get(6), row.get(7));
            messages.push(Captured {
                id: row.get(0), from: row.get(1), to: row.get(2), subject: row.get(3), body: row.get(4), host: row.get(5),
                port: u32::try_from(port).map_err(|_| Failure::Invariant("A captured message has an out-of-range port."))?,
                security: serde_json::from_value(Value::String(security))?,
            });
        }
        Ok(json!({"messages": messages}))
    }
}
