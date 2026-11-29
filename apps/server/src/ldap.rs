//! LDAP sign-in for SAM's shared server. OFF by default.
//!
//! The standard documented model (the standard Administration guides, "authentication modes" and "LDAP"): the
//! authentication mode is Native or LDAP; LDAP keeps one or more directory servers, each with its URL, SSL use, whether
//! referrals are chased, the base directory node searched for users, the account that searches, and the field that
//! maps the standard USER_NAME to a directory attribute; an user still exists in and signs in with the directory's
//! password. SAM keeps the same shape: `Settings` (servers tried in order), a SAM account mapped to its directory
//! name (`sam_ldap_accounts`), and a sign-in that finds the user's entry with the search account, binds as that entry
//! with the typed password, and on success issues the same account-bound session as a SAM password
//! (`passwords::issue_session`). SAM never stores or forwards the user's directory password; the search account's
//! password is sealed at rest like the SMTP password (`sealing`).
//!
//! The protocol is LDAPv3 (RFC 4511) simple bind and an equality search, written here in BER without an LDAP crate.
//! Transport: ldaps:// runs over TLS (rustls with the ring provider, the
//! versions already compiled into the server through axum-server). The directory's certificate is verified against
//! the CA certificate file the settings name (`ca_certificate_file`, PEM) and the URL's host name; there is no option
//! to skip verification. Plain ldap:// is accepted only to this machine (a loopback address), so a directory password
//! never crosses the network unencrypted. SAM does not follow referrals.
//! Unverified until compared with the expected result and a real directory: The standard exact settings names and defaults, referral handling,
//! whether searches with the bind account or binds by a DN template, and how matches USER_NAME case.
use crate::{
    accounts::ACCOUNT_LOCK,
    authz::authorize_admin,
    error::Failure,
    passwords::{Session, issue_session, valid_username},
    store::{Account, Store},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, net::IpAddr, time::Duration};
use std::sync::Arc;
use tokio::{io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt}, net::TcpStream};

/// The purpose the search account's password is sealed for (part of the associated data).
pub(crate) const BIND_PASSWORD: &str = "sam_ldap_settings.bind_password";
pub(crate) const MAX_SERVERS: usize = 8;
const MAX_MESSAGE_BYTES: usize = 1 << 20;
const MAX_PASSWORD_BYTES: usize = 1024;

/// One directory server, as lists them.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Server {
    /// ldap://host[:port] (ldaps:// is refused until the server has a TLS client).
    pub url: String,
    /// The base directory node searched for users.
    pub base_dn: String,
    /// The account that searches; empty searches anonymously.
    #[serde(default)]
    pub bind_dn: String,
    /// The directory attribute the standard USER_NAME maps to (for example uid or sAMAccountName).
    #[serde(default = "default_attribute")]
    pub user_attribute: String,
    /// Kept as expected; SAM does not follow referrals either way (unverified).
    #[serde(default)]
    pub chase_referrals: bool,
    #[serde(default = "default_timeout")]
    pub timeout_seconds: u16,
    /// ldaps:// only: the PEM file of the certificate authority that signed the directory's certificate (the standard LDAP
    /// SSL settings take the directory's certificate trust the same way). Required for ldaps://.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ca_certificate_file: String,
}

fn default_attribute() -> String {
    "uid".into()
}
fn default_timeout() -> u16 {
    10
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Settings {
    /// LDAP sign-in on; OFF by default.
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub servers: Vec<Server>,
}

/// What a save does with the search account's password.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum BindPassword {
    Keep,
    Clear,
    Set { value: String },
}

/// Administrator change: the settings, the search account's password and the SAM accounts that sign in through
/// LDAP (SAM account -> directory name).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    pub expected_revision: i64,
    pub settings: Settings,
    pub bind_password: BindPassword,
    #[serde(default)]
    pub accounts: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Commit {
    pub request: Request,
    pub preview_sha256: String,
}

/// A parsed ldap:// or ldaps:// address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Address {
    pub host: String,
    pub port: u16,
    /// ldaps://: TLS from the first byte.
    pub tls: bool,
}

pub(crate) fn address(url: &str) -> Result<Address, String> {
    let url = url.trim();
    let lower = url.to_ascii_lowercase();
    let (tls, rest) = if lower.starts_with("ldaps://") {
        (true, &url[8..])
    } else if lower.starts_with("ldap://") {
        (false, &url[7..])
    } else {
        return Err(format!("{url} is not an ldap:// or ldaps:// address."));
    };
    let rest = rest.trim_end_matches('/');
    let (host, port) = if let Some(v6) = rest.strip_prefix('[') {
        let (host, after) = v6.split_once(']').ok_or_else(|| format!("{url} has an unclosed IPv6 address."))?;
        (host.to_owned(), after.strip_prefix(':').map(str::to_owned))
    } else {
        match rest.rsplit_once(':') {
            Some((host, port)) => (host.to_owned(), Some(port.to_owned())),
            None => (rest.to_owned(), None),
        }
    };
    let port = match port {
        Some(text) => text.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(|| format!("{url} has no valid port."))?,
        None if tls => 636,
        None => 389,
    };
    if host.is_empty() || host.contains('/') || host.contains('@') {
        return Err(format!("{url} has no valid host."));
    }
    Ok(Address { host, port, tls })
}

fn dn_ok(text: &str, what: &str, required: bool) -> Result<(), String> {
    if (required && text.trim().is_empty()) || text.len() > 1024 || text.chars().any(char::is_control) {
        return Err(format!("{what} is {}up to 1,024 characters without control characters.", if required { "required: " } else { "" }));
    }
    Ok(())
}

impl Settings {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.servers.len() > MAX_SERVERS {
            return Err(format!("List at most {MAX_SERVERS} LDAP servers."));
        }
        if self.enabled && self.servers.is_empty() {
            return Err("Turning LDAP sign-in on needs at least one LDAP server.".into());
        }
        for server in &self.servers {
            let at = address(&server.url)?;
            if at.tls && server.ca_certificate_file.trim().is_empty() {
                return Err(format!("{} needs the CA certificate file that signed the directory's certificate.", server.url));
            }
            if server.ca_certificate_file.len() > 1024 || server.ca_certificate_file.chars().any(char::is_control) {
                return Err("The CA certificate file is a path of up to 1,024 characters.".into());
            }
            dn_ok(&server.base_dn, "The base directory node", true)?;
            dn_ok(&server.bind_dn, "The search account", false)?;
            let attribute = &server.user_attribute;
            let valid = attribute.len() <= 64
                && attribute.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                && attribute.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
            if !valid {
                return Err(format!("{attribute:?} is not a directory attribute name (letters, digits and hyphens)."));
            }
            if !(1..=60).contains(&server.timeout_seconds) {
                return Err("An LDAP server's time limit is 1 to 60 seconds.".into());
            }
        }
        Ok(())
    }
}

// ---- BER (RFC 4511 messages SAM sends and reads) -----------------------------------------------------------------

mod ber {
    fn length(out: &mut Vec<u8>, n: usize) {
        if n < 0x80 {
            out.push(n as u8);
        } else {
            let bytes: Vec<u8> = n.to_be_bytes().iter().copied().skip_while(|b| *b == 0).collect();
            out.push(0x80 | bytes.len() as u8);
            out.extend(bytes);
        }
    }

    pub(super) fn tlv(tag: u8, content: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        length(&mut out, content.len());
        out.extend_from_slice(content);
        out
    }

    pub(super) fn integer(tag: u8, value: i64) -> Vec<u8> {
        let bytes = value.to_be_bytes();
        let mut start = 0;
        while start < 7
            && ((bytes[start] == 0 && bytes[start + 1] & 0x80 == 0) || (bytes[start] == 0xFF && bytes[start + 1] & 0x80 != 0))
        {
            start += 1;
        }
        tlv(tag, &bytes[start..])
    }

    pub(super) fn sequence(tag: u8, parts: &[Vec<u8>]) -> Vec<u8> {
        tlv(tag, &parts.concat())
    }

    /// One element: (tag, content, the bytes after it).
    pub(super) fn read(input: &[u8]) -> Result<(u8, &[u8], &[u8]), String> {
        let bad = || "The LDAP server sent a message SAM cannot read.".to_string();
        let (&tag, rest) = input.split_first().ok_or_else(bad)?;
        let (&first, rest) = rest.split_first().ok_or_else(bad)?;
        let (len, rest) = if first & 0x80 == 0 {
            (usize::from(first), rest)
        } else {
            let count = usize::from(first & 0x7F);
            if count == 0 || count > 4 || rest.len() < count {
                return Err(bad());
            }
            (rest[..count].iter().fold(0usize, |n, b| (n << 8) | usize::from(*b)), &rest[count..])
        };
        if rest.len() < len {
            return Err(bad());
        }
        Ok((tag, &rest[..len], &rest[len..]))
    }

    pub(super) fn children(mut content: &[u8]) -> Result<Vec<(u8, &[u8])>, String> {
        let mut out = Vec::new();
        while !content.is_empty() {
            let (tag, value, rest) = read(content)?;
            out.push((tag, value));
            content = rest;
        }
        Ok(out)
    }

    pub(super) fn int(content: &[u8]) -> Result<i64, String> {
        if content.is_empty() || content.len() > 8 {
            return Err("The LDAP server sent a number SAM cannot read.".into());
        }
        let negative = content[0] & 0x80 != 0;
        Ok(content.iter().fold(if negative { -1i64 } else { 0 }, |n, b| (n << 8) | i64::from(*b)))
    }
}

pub(crate) fn bind_request(id: i64, dn: &str, password: &str) -> Vec<u8> {
    ber::sequence(0x30, &[
        ber::integer(0x02, id),
        ber::sequence(0x60, &[ber::integer(0x02, 3), ber::tlv(0x04, dn.as_bytes()), ber::tlv(0x80, password.as_bytes())]),
    ])
}

/// An equality search for one user under `base` (whole subtree, at most two entries, no attributes returned). The
/// value travels as BER bytes, so no filter-string escaping is involved.
pub(crate) fn search_request(id: i64, base: &str, attribute: &str, value: &str, time_limit: u16) -> Vec<u8> {
    ber::sequence(0x30, &[
        ber::integer(0x02, id),
        ber::sequence(0x63, &[
            ber::tlv(0x04, base.as_bytes()),
            ber::integer(0x0A, 2),
            ber::integer(0x0A, 0),
            ber::integer(0x02, 2),
            ber::integer(0x02, i64::from(time_limit)),
            ber::tlv(0x01, &[0x00]),
            ber::sequence(0xA3, &[ber::tlv(0x04, attribute.as_bytes()), ber::tlv(0x04, value.as_bytes())]),
            ber::sequence(0x30, &[ber::tlv(0x04, b"1.1")]),
        ]),
    ])
}

fn unbind_request(id: i64) -> Vec<u8> {
    ber::sequence(0x30, &[ber::integer(0x02, id), ber::tlv(0x42, &[])])
}

/// What one reply says: its operation tag and, for a result, the result code; for an entry, its DN.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Reply {
    Result { op: u8, code: i64 },
    Entry { dn: String },
    Reference,
}

pub(crate) fn parse_reply(message: &[u8], expected_id: i64) -> Result<Reply, String> {
    let (tag, content, _) = ber::read(message)?;
    if tag != 0x30 {
        return Err("The LDAP server sent a message SAM cannot read.".into());
    }
    let parts = ber::children(content)?;
    let [(0x02, id), (op, body), ..] = parts.as_slice() else {
        return Err("The LDAP server sent a message SAM cannot read.".into());
    };
    if ber::int(id)? != expected_id {
        return Err("The LDAP server answered another request.".into());
    }
    match *op {
        0x64 => {
            let fields = ber::children(body)?;
            let Some((0x04, dn)) = fields.first() else { return Err("The LDAP server sent an entry without a name.".into()) };
            Ok(Reply::Entry { dn: String::from_utf8_lossy(dn).into_owned() })
        }
        0x73 => Ok(Reply::Reference),
        0x61 | 0x65 | 0x78 => {
            let fields = ber::children(body)?;
            let Some((0x0A, code)) = fields.first() else { return Err("The LDAP server sent a result without a code.".into()) };
            Ok(Reply::Result { op: *op, code: ber::int(code)? })
        }
        _ => Err("The LDAP server sent an answer SAM did not ask for.".into()),
    }
}

/// Why a directory sign-in did not succeed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Denied {
    /// The server could not be used (unreachable, refused the search account, sent an unreadable answer): the next
    /// server is tried.
    Unavailable(String),
    /// The user was not found exactly once, or the password was wrong: no other server is tried.
    Credentials,
}

async fn read_message<S: AsyncRead + Unpin>(stream: &mut S) -> Result<Vec<u8>, String> {
    let mut head = [0u8; 2];
    stream.read_exact(&mut head).await.map_err(|e| format!("The LDAP server closed the connection: {e}"))?;
    let mut message = head.to_vec();
    let len = if head[1] & 0x80 == 0 {
        usize::from(head[1])
    } else {
        let count = usize::from(head[1] & 0x7F);
        if count == 0 || count > 4 {
            return Err("The LDAP server sent a message SAM cannot read.".into());
        }
        let mut bytes = vec![0u8; count];
        stream.read_exact(&mut bytes).await.map_err(|e| format!("The LDAP server closed the connection: {e}"))?;
        message.extend_from_slice(&bytes);
        bytes.iter().fold(0usize, |n, b| (n << 8) | usize::from(*b))
    };
    if len > MAX_MESSAGE_BYTES {
        return Err("The LDAP server sent a message larger than SAM reads.".into());
    }
    let mut body = vec![0u8; len];
    stream.read_exact(&mut body).await.map_err(|e| format!("The LDAP server closed the connection: {e}"))?;
    message.extend(body);
    Ok(message)
}

async fn exchange<S: AsyncWrite + Unpin>(stream: &mut S, request: &[u8]) -> Result<(), String> {
    stream.write_all(request).await.map_err(|e| format!("The LDAP server could not be written to: {e}"))?;
    stream.flush().await.map_err(|e| format!("The LDAP server could not be written to: {e}"))
}

/// The TLS client for one ldaps:// server: the CA certificates of its file as the only roots, ring's provider and the
/// default protocol versions. rustls verifies the certificate chain and the host name; nothing here relaxes either.
fn tls_connector(server: &Server) -> Result<tokio_rustls::TlsConnector, String> {
    use rustls::pki_types::{CertificateDer, pem::PemObject};
    let path = server.ca_certificate_file.trim();
    let bytes = std::fs::read(path).map_err(|e| format!("The CA certificate file {path} could not be read: {e}"))?;
    if bytes.len() > MAX_MESSAGE_BYTES {
        return Err(format!("The CA certificate file {path} is larger than a certificate file."));
    }
    let mut roots = rustls::RootCertStore::empty();
    for certificate in CertificateDer::pem_slice_iter(&bytes) {
        let certificate = certificate.map_err(|e| format!("The CA certificate file {path} is not PEM certificates: {e}"))?;
        roots.add(certificate).map_err(|e| format!("A certificate in {path} cannot be a trust root: {e}"))?;
    }
    if roots.is_empty() {
        return Err(format!("The CA certificate file {path} holds no certificate."));
    }
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
.with_safe_default_protocol_versions()
.map_err(|e| format!("TLS could not be set up: {e}"))?
.with_root_certificates(roots)
.with_no_client_auth();
    Ok(tokio_rustls::TlsConnector::from(Arc::new(config)))
}

/// Connect to a loopback ldap:// address, find `user` by the server's attribute with the search account, and bind as
/// the entry found with `password`.
pub(crate) async fn authenticate(server: &Server, bind_password: Option<&str>, user: &str, password: &str) -> Result<(), Denied> {
    if password.is_empty() || password.len() > MAX_PASSWORD_BYTES {
        // An empty password would be an unauthenticated bind, which many directories accept: never sent.
        return Err(Denied::Credentials);
    }
    let unavailable = Denied::Unavailable;
    let address = address(&server.url).map_err(unavailable)?;
    let limit = Duration::from_secs(u64::from(server.timeout_seconds));
    let work = async {
        let stream = TcpStream::connect((address.host.as_str(), address.port)).await
.map_err(|e| Denied::Unavailable(format!("{} could not be reached: {e}", server.url)))?;
        if address.tls {
            let connector = tls_connector(server).map_err(unavailable)?;
            let name = rustls::pki_types::ServerName::try_from(address.host.clone())
.map_err(|_| Denied::Unavailable(format!("{} has no host name TLS can verify.", server.url)))?;
            let mut stream = connector.connect(name, stream).await
.map_err(|e| Denied::Unavailable(format!("{} failed TLS verification or the handshake: {e}", server.url)))?;
            return converse(&mut stream, server, bind_password, user, password).await;
        }
        let peer = stream.peer_addr().map_err(|e| Denied::Unavailable(e.to_string()))?;
        if !loopback(peer.ip()) {
            return Err(Denied::Unavailable(format!(
                "{} is not on this machine; SAM sends directory passwords over plain ldap:// only to a loopback address. Use ldaps:// with the directory's CA certificate.", server.url
)));
        }
        let mut stream = stream;
        converse(&mut stream, server, bind_password, user, password).await
    };
    tokio::time::timeout(limit, work).await
.map_err(|_| Denied::Unavailable(format!("{} did not answer within {} seconds.", server.url, server.timeout_seconds)))?
}

/// The LDAP conversation on an open stream (TLS or loopback): bind the search account, find the user, bind as them.
async fn converse<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S, server: &Server, bind_password: Option<&str>, user: &str, password: &str,
) -> Result<(), Denied> {
    let unavailable = Denied::Unavailable;
    let mut stream = stream;
    {
        let mut id = 1;
        if !server.bind_dn.is_empty() {
            let secret = bind_password.unwrap_or_default();
            if secret.is_empty() {
                return Err(Denied::Unavailable("The search account has no password saved.".into()));
            }
            exchange(&mut stream, &bind_request(id, &server.bind_dn, secret)).await.map_err(unavailable)?;
            match parse_reply(&read_message(&mut stream).await.map_err(unavailable)?, id).map_err(unavailable)? {
                Reply::Result { op: 0x61, code: 0 } => {}
                Reply::Result { code, .. } => return Err(Denied::Unavailable(format!("The directory refused the search account (result {code})."))),
                _ => return Err(Denied::Unavailable("The LDAP server sent an answer SAM did not ask for.".into())),
            }
            id += 1;
        }
        exchange(&mut stream, &search_request(id, &server.base_dn, &server.user_attribute, user, server.timeout_seconds)).await
.map_err(unavailable)?;
        let mut found = Vec::new();
        loop {
            match parse_reply(&read_message(&mut stream).await.map_err(unavailable)?, id).map_err(unavailable)? {
                Reply::Entry { dn } => found.push(dn),
                Reply::Reference => {}
                Reply::Result { op: 0x65, code } => {
                    // 4 is sizeLimitExceeded: more than one entry matched.
                    if code == 4 || found.len() > 1 {
                        return Err(Denied::Credentials);
                    }
                    if code != 0 {
                        return Err(Denied::Unavailable(format!("The directory search failed (result {code}).")));
                    }
                    break;
                }
                Reply::Result { .. } => return Err(Denied::Unavailable("The LDAP server sent an answer SAM did not ask for.".into())),
            }
        }
        let [dn] = found.as_slice() else { return Err(Denied::Credentials) };
        id += 1;
        exchange(&mut stream, &bind_request(id, dn, password)).await.map_err(unavailable)?;
        let answer = parse_reply(&read_message(&mut stream).await.map_err(unavailable)?, id).map_err(unavailable)?;
        let _ = exchange(&mut stream, &unbind_request(id + 1)).await;
        match answer {
            Reply::Result { op: 0x61, code: 0 } => Ok(()),
            Reply::Result { op: 0x61, code: 49 } => Err(Denied::Credentials),
            Reply::Result { code, .. } => Err(Denied::Unavailable(format!("The directory refused the sign-in (result {code})."))),
            _ => Err(Denied::Unavailable("The LDAP server sent an answer SAM did not ask for.".into())),
        }
    }
}

fn loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()),
    }
}

// ---- Store: settings, review and sign-in -------------------------------------------------------------------------

struct Saved {
    revision: i64,
    settings: Settings,
    bind_password_sealed: Option<String>,
    accounts: BTreeMap<String, String>,
}

async fn load(tx: &tokio_postgres::Transaction<'_>, lock: bool) -> Result<Saved, Failure> {
    let lock_clause = if lock { " FOR UPDATE" } else { "" };
    let row = tx.query_opt(&format!("SELECT revision, settings, bind_password_sealed FROM sam_ldap_settings WHERE only_row{lock_clause}"), &[]).await?;
    let (revision, settings, bind_password_sealed) = match row {
        Some(row) => (row.get::<_, i64>(0), serde_json::from_value::<Settings>(row.get::<_, Value>(1))?, row.get::<_, Option<String>>(2)),
        None => (0, Settings::default(), None),
    };
    let accounts = tx.query("SELECT account_id, directory_name FROM sam_ldap_accounts ORDER BY account_id COLLATE \"C\"", &[]).await?
.iter().map(|row| (row.get::<_, String>(0), row.get::<_, String>(1))).collect();
    Ok(Saved { revision, settings, bind_password_sealed, accounts })
}

fn password_word(change: &BindPassword) -> &'static str {
    match change {
        BindPassword::Keep => "kept",
        BindPassword::Clear => "removed",
        BindPassword::Set { .. } => "replaced",
    }
}

/// Validate a request against the saved settings and the live accounts: the review lines and the digest Commit
/// repeats. The new search password itself is bound by its SHA-256 and never returned.
async fn review(tx: &tokio_postgres::Transaction<'_>, actor: &Account, before: &Saved, request: &Request) -> Result<(Vec<String>, String), Failure> {
    if request.expected_revision != before.revision {
        return Err(Failure::Invalid(format!("The LDAP settings are now at revision {}. Review them again before saving.", before.revision)));
    }
    request.settings.validate().map_err(Failure::Invalid)?;
    if let BindPassword::Set { value } = &request.bind_password
        && (value.is_empty() || value.len() > MAX_PASSWORD_BYTES)
    {
        return Err(Failure::Invalid("The search account's password is 1 to 1,024 bytes.".into()));
    }
    for (account, directory_name) in &request.accounts {
        if directory_name.trim().is_empty() || directory_name.len() > 256 || directory_name.chars().any(char::is_control) {
            return Err(Failure::Invalid(format!("The directory name of {account} is 1 to 256 characters without control characters.")));
        }
        let live = tx.query_opt("SELECT 1 FROM sam_accounts WHERE account_id = $1 AND deleted_at IS NULL FOR SHARE", &[account]).await?;
        if live.is_none() {
            return Err(Failure::Invalid(format!("{account} is not a SAM account.")));
        }
    }
    let mut lines = Vec::new();
    if request.settings.enabled != before.settings.enabled {
        lines.push(format!("LDAP sign-in: {}", if request.settings.enabled { "on" } else { "off" }));
    }
    if request.settings.servers != before.settings.servers {
        lines.push(format!("LDAP servers: {}", request.settings.servers.iter().map(|s| s.url.as_str()).collect::<Vec<_>>().join(", ")));
    }
    if request.bind_password != BindPassword::Keep {
        lines.push(format!("Search account password {}", password_word(&request.bind_password)));
    }
    for (account, name) in &request.accounts {
        if before.accounts.get(account) != Some(name) {
            lines.push(format!("{account} signs in as {name} in the directory"));
        }
    }
    for account in before.accounts.keys().filter(|a| !request.accounts.contains_key(*a)) {
        lines.push(format!("{account} no longer signs in through LDAP"));
    }
    if lines.is_empty() {
        return Err(Failure::Invalid("There are no changes to save.".into()));
    }
    let secret_digest = match &request.bind_password {
        BindPassword::Set { value } => Some(sam_domain::sha256(value.as_bytes())),
        _ => None,
    };
    let mut input = json!(["sam-ldap-settings-v1", actor.id, before.revision, request.settings, password_word(&request.bind_password), secret_digest, request.accounts, lines]);
    input.sort_all_objects();
    Ok((lines, sam_domain::sha256(&serde_json::to_vec(&input)?)))
}

impl Store {
    /// Administrator: the LDAP settings (never the search account's password) and the accounts that use them.
    pub(crate) async fn read_ldap(&self, actor: &Account) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        authorize_admin(&tx, actor, false).await?;
        let saved = load(&tx, false).await?;
        tx.commit().await?;
        Ok(json!({
            "revision": saved.revision, "settings": saved.settings, "bind_password_saved": saved.bind_password_sealed.is_some(),
            "accounts": saved.accounts, "tls_client": true,
        }))
    }

    /// Administrator Preview: the review lines and digest; writes nothing.
    pub(crate) async fn preview_ldap(&self, actor: &Account, request: &Request) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        authorize_admin(&tx, actor, false).await?;
        let before = load(&tx, false).await?;
        let (lines, preview_sha256) = review(&tx, actor, &before, request).await?;
        tx.rollback().await?;
        Ok(json!({"lines": lines, "preview_sha256": preview_sha256}))
    }

    /// Administrator Commit of exactly the reviewed change; nothing on a stale revision, another digest or a lost
    /// administrator. A new search password is sealed under the server's key before it reaches the database.
    pub(crate) async fn commit_ldap(&self, actor: &Account, commit: &Commit) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        authorize_admin(&tx, actor, true).await?;
        let before = load(&tx, true).await?;
        let (lines, preview_sha256) = review(&tx, actor, &before, &commit.request).await?;
        if preview_sha256 != commit.preview_sha256 {
            return Err(Failure::PreviewMismatch);
        }
        let sealed = match &commit.request.bind_password {
            BindPassword::Keep => before.bind_password_sealed.clone(),
            BindPassword::Clear => None,
            BindPassword::Set { value } => {
                let key = self.secret_key().ok_or_else(|| Failure::Invalid(
                    "The server has no secret key (SAM_SECRET_KEY_FILE), so it cannot keep the search account's password. Nothing was saved.".into()))?;
                Some(key.seal(BIND_PASSWORD, "ldap", value)?)
            }
        };
        let revision = before.revision.checked_add(1).ok_or(Failure::Invariant("LDAP settings revisions exhausted."))?;
        tx.execute(
            "INSERT INTO sam_ldap_settings (only_row, revision, settings, bind_password_sealed, updated_by) VALUES (true, $1, $2, $3, $4)
             ON CONFLICT (only_row) DO UPDATE SET revision = excluded.revision, settings = excluded.settings,
                 bind_password_sealed = excluded.bind_password_sealed, updated_by = excluded.updated_by, updated_at = statement_timestamp()",
            &[&revision, &serde_json::to_value(&commit.request.settings)?, &sealed, &actor.id],
).await?;
        tx.execute("DELETE FROM sam_ldap_accounts", &[]).await?;
        for (account, name) in &commit.request.accounts {
            tx.execute("INSERT INTO sam_ldap_accounts (account_id, directory_name) VALUES ($1, $2)", &[account, name]).await?;
        }
        tx.commit().await?;
        Ok(json!({"revision": revision, "lines": lines, "saved": true}))
    }

    /// Sign in through the directory: the account must be mapped, enabled and not deleted, LDAP sign-in on, and one
    /// configured server must find the user exactly once and accept the password. Issues a SAM password session.
    pub(crate) async fn ldap_login(&self, username: &str, password: String) -> Result<Session, Failure> {
        if !valid_username(username) || password.is_empty() || password.len() > MAX_PASSWORD_BYTES {
            return Err(Failure::InvalidPassword);
        }
        self.passwords.throttle_verification(&format!("ldap:{}", username.to_lowercase()))?;
        let (settings, sealed, mapped) = {
            let mut client = self.pool().get().await?;
            let tx = client.build_transaction().read_only(true).start().await?;
            let saved = load(&tx, false).await?;
            let mapped = tx.query_opt(
                "SELECT a.account_id, a.revision, l.directory_name FROM sam_ldap_accounts l JOIN sam_accounts a USING (account_id)
                 WHERE lower(a.account_id) = lower($1) AND NOT a.disabled AND a.deleted_at IS NULL", &[&username],
).await?.map(|row| (row.get::<_, String>(0), row.get::<_, i64>(1), row.get::<_, String>(2)));
            tx.commit().await?;
            (saved.settings, saved.bind_password_sealed, mapped)
        };
        if !settings.enabled {
            return Err(Failure::Invalid("LDAP sign-in is off on this server. Sign in with a SAM password or token.".into()));
        }
        let (id, revision, directory_name) = mapped.ok_or(Failure::InvalidPassword)?;
        let bind_password = match &sealed {
            Some(sealed) => Some(self.secret_key().ok_or_else(|| Failure::Invalid(
                "The server has no secret key (SAM_SECRET_KEY_FILE), so it cannot open the search account's password.".into()))?
.open(BIND_PASSWORD, "ldap", sealed)?),
            None => None,
        };
        let mut reasons = Vec::new();
        let mut accepted = false;
        for server in &settings.servers {
            match authenticate(server, bind_password.as_deref(), &directory_name, &password).await {
                Ok(()) => {
                    accepted = true;
                    break;
                }
                Err(Denied::Credentials) => return Err(Failure::InvalidPassword),
                Err(Denied::Unavailable(reason)) => reasons.push(reason),
            }
        }
        if !accepted {
            return Err(Failure::Invalid(format!("No LDAP server could check the sign-in: {}", reasons.join(" "))));
        }
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&ACCOUNT_LOCK]).await?;
        // The mapping and the account as they are now: a change since the directory answered signs nobody in.
        let live = tx.query_opt(
            "SELECT a.revision FROM sam_ldap_accounts l JOIN sam_accounts a USING (account_id)
             WHERE a.account_id = $1 AND l.directory_name = $2 AND NOT a.disabled AND a.deleted_at IS NULL FOR UPDATE OF a",
            &[&id, &directory_name],
).await?;
        if live.map(|row| row.get::<_, i64>(0)) != Some(revision) {
            return Err(Failure::InvalidPassword);
        }
        let session = issue_session(&tx, &id, revision, "Signed in through LDAP.").await?;
        tx.commit().await?;
        Ok(session)
    }
}

#[cfg(test)]
mod tests;
