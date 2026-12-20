//! Sign-in with a Sam&Sain Cloud account.
//!
//! The cloud site signs the person in and gives SAM a pass: a short signed note that names one SAM account on one server.
//! This server checks the signature itself with the site's public key, so it makes no call out and keeps no password. A pass
//! works once, for two minutes at most, on the server it names. It carries no rights: seat, role and project access are
//! always read from this server's own database. Without SAM_CLOUD_SIGNIN_KEYS the sign-in is off and nothing changes.
//!
//! A pass is `sc1.<claims, hex>.<signature, hex>`: Ed25519 over a fixed prefix and the claims' exact bytes. The kind of
//! signature is fixed here and never read from the pass.
use crate::{accounts::ACCOUNT_LOCK, error::Failure, passwords::{Session, issue_session, valid_username}, settings, store::Store};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::Deserialize;

const VERSION: &str = "sc1";
const SIGNED_PREFIX: &[u8] = b"samandsain-cloud-pass-v1\n";
/// The longest life a pass may claim, and how far the two clocks may disagree, in seconds.
const MAX_LIFE: i64 = 120;
const CLOCK_SKEW: i64 = 30;
/// Two keys, so the site can change its key without anybody being locked out.
const MAX_KEYS: usize = 2;
pub(crate) const MAX_PASS_BYTES: usize = 4096;
const DEFAULT_SITE: &str = "https://cloud.samandsain.com";

#[derive(Clone, Debug)]
pub(crate) struct Config {
    keys: Vec<[u8; 32]>,
    /// The cloud site, which is also who a pass must say it comes from.
    pub(crate) site: String,
    /// This server's own web address, which a pass must name.
    pub(crate) address: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Claims {
    iss: String,
    aud: String,
    sub: String,
    jti: String,
    iat: i64,
    exp: i64,
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) { return None; }
    text.as_bytes().chunks_exact(2).map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()).collect()
}

/// An https address with no path, as the site and this server name themselves.
fn plain_https(value: &str) -> Option<String> {
    let host = value.trim().trim_end_matches('/').strip_prefix("https://")?;
    let fine = !host.is_empty() && host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-' | b':'));
    fine.then(|| format!("https://{host}"))
}

fn parse_config(keys: Option<String>, address: Option<String>, site: Option<String>) -> Result<Option<Config>, String> {
    let Some(keys) = keys.filter(|value| !value.trim().is_empty()) else { return Ok(None) };
    let keys = keys.split(',').map(|key| unhex(key.trim()).and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())).collect::<Option<Vec<_>>>()
.filter(|keys| keys.len() <= MAX_KEYS)
.ok_or("SAM_CLOUD_SIGNIN_KEYS must be one or two public keys of 64 lowercase hexadecimal characters, separated by a comma.")?;
    let address = address.as_deref().and_then(plain_https)
.ok_or("SAM_CLOUD_SIGNIN_ADDRESS must be this server's own address, for example https://acme.cloud.samandsain.com, when SAM_CLOUD_SIGNIN_KEYS is set.")?;
    let site = match site.as_deref().filter(|value| !value.trim().is_empty()) {
        Some(site) => plain_https(site).ok_or("SAM_CLOUD_SIGNIN_SITE must be an https address, for example https://cloud.samandsain.com.")?,
        None => DEFAULT_SITE.into(),
    };
    Ok(Some(Config { keys, site, address }))
}

/// `None` when the sign-in is off.
pub(crate) fn config() -> Result<Option<Config>, Failure> {
    parse_config(settings::var("SAM_CLOUD_SIGNIN_KEYS"), settings::var("SAM_CLOUD_SIGNIN_ADDRESS"), settings::var("SAM_CLOUD_SIGNIN_SITE"))
.map_err(Failure::Invalid)
}

/// A plain-words problem with these settings, for `sam-server check-settings`; `None` when they are fine.
pub(crate) fn settings_problem() -> Option<String> {
    match config() { Err(Failure::Invalid(message)) => Some(message), _ => None }
}

/// The pass's claims, when everything about it is right at `now` (seconds since 1970). Every refusal is the same one, so a
/// pass that is almost right tells nobody what to fix.
fn check(config: &Config, pass: &str, now: i64) -> Result<Claims, Failure> {
    let open = || {
        if pass.len() > MAX_PASS_BYTES { return None; }
        let mut parts = pass.split('.');
        let (version, claims, signature) = (parts.next()?, unhex(parts.next()?)?, unhex(parts.next()?)?);
        if version != VERSION || parts.next().is_some() { return None; }
        let mut signed = SIGNED_PREFIX.to_vec();
        signed.extend_from_slice(&claims);
        // The signature comes first: nothing a stranger wrote is read any further.
        if !config.keys.iter().any(|key| UnparsedPublicKey::new(&ED25519, key).verify(&signed, &signature).is_ok()) { return None; }
        let claims: Claims = serde_json::from_slice(&claims).ok()?;
        let in_time = claims.iat <= now + CLOCK_SKEW && claims.exp > now && claims.exp > claims.iat && claims.exp - claims.iat <= MAX_LIFE;
        let named = claims.iss == config.site && claims.aud == config.address && valid_username(&claims.sub);
        let id = (16..=64).contains(&claims.jti.len()) && claims.jti.bytes().all(|b| b.is_ascii_alphanumeric());
        (in_time && named && id).then_some(claims)
    };
    open().ok_or(Failure::CloudPassRefused)
}

/// What a sign-in window may offer on this server, for anybody who asks. It names the cloud site only when a pass from it works.
pub(crate) fn methods() -> Result<serde_json::Value, Failure> {
    Ok(serde_json::json!({ "password": true, "cloud": config()?.map(|c| serde_json::json!({ "site": c.site, "address": c.address })) }))
}

impl Store {
    pub(crate) async fn cloud_login(&self, pass: &str) -> Result<Session, Failure> {
        let config = config()?.ok_or_else(|| Failure::Invalid("Sign-in with Sam&Sain Cloud is off on this server. Sign in with a SAM password.".into()))?;
        self.cloud_login_at(&config, pass, chrono::Utc::now().timestamp()).await
    }

    async fn cloud_login_at(&self, config: &Config, pass: &str, now: i64) -> Result<Session, Failure> {
        let claims = check(config, pass, now)?;
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&ACCOUNT_LOCK]).await?;
        // Used once: the second try finds the row. Rows outlive every pass, so clearing old ones never lets one back in.
        tx.execute("DELETE FROM sam_cloud_passes WHERE expires_at <= statement_timestamp()", &[]).await?;
        let first = tx.execute(
            "INSERT INTO sam_cloud_passes (pass_id, expires_at) VALUES ($1, statement_timestamp() + interval '10 minutes') ON CONFLICT DO NOTHING",
            &[&claims.jti],
).await?;
        if first != 1 { return Err(Failure::CloudPassRefused); }
        // The account as it is now: somebody switched off a moment ago is not let in by a pass made before that.
        let row = tx.query_opt(
            "SELECT account_id, revision FROM sam_accounts WHERE lower(account_id) = lower($1) AND NOT disabled AND deleted_at IS NULL FOR UPDATE",
            &[&claims.sub],
).await?.ok_or(Failure::CloudPassRefused)?;
        let session = issue_session(&tx, &row.get::<_, String>(0), row.get(1), "Signed in with Sam&Sain Cloud.").await?;
        tx.commit().await?;
        Ok(session)
    }
}

#[cfg(test)]
mod tests;
