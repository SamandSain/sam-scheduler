//! Secrets the shared server keeps and must be able to use again (today one: each account's E-Mail SMTP password,
//! INTERFACE-034), encrypted at rest. This matches the expected result, which encrypts the secrets it keeps (its database logins and
//! saved connections, with a built-in key or a custom key file) and leaves backups to disk or database-server
//! encryption.
//!
//! SAM's other server secrets need no key: account passwords are kept as PBKDF2 verifiers and tokens as SHA-256
//! digests, and the TLS private key is a file outside the database named by SAM_TLS_KEY_PEM. A secret SAM must read
//! back cannot be a verifier, so it is sealed with AES-256-GCM under one server key that is configured the same way
//! as the TLS key: SAM_SECRET_KEY_FILE names a file outside the database holding 64 hexadecimal characters (32 random
//! bytes; `sam-server new-secret-key FILE` writes one). There is no built-in key: a key inside the program would
//! protect nothing from anyone who has the program.
//!
//! A sealed value is `v1:<key id>:<hex of nonce, ciphertext and tag>`. The key id is the first 8 bytes of the key's
//! SHA-256, so a value sealed under another key is named as such rather than failing obscurely. The associated data
//! binds each value to its purpose and owner, so a value copied into another account's row does not open. Nothing
//! here prints, logs or returns a secret, and a key's Debug shows only its id.
use crate::error::Failure;
use ring::{aead, rand::{SecureRandom, SystemRandom}};
use sha2::{Digest, Sha256};
use std::{fmt, fs, io::Write, path::Path};

/// The environment variable that names the server's secret key file.
pub(crate) const KEY_ENV: &str = "SAM_SECRET_KEY_FILE";
/// The purpose an E-Mail SMTP password is sealed for (part of the associated data).
pub(crate) const MAIL_PASSWORD: &str = "sam_mail_settings.password";
const VERSION: &str = "v1";
const KEY_BYTES: usize = 32;

pub(crate) struct SecretKey {
    key: aead::LessSafeKey,
    id: String,
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f, "SecretKey({})", self.id) }
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || !text.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

/// Binds a sealed value to what it is and whose it is. PostgreSQL text never holds NUL, so the parts cannot run together.
fn associated(purpose: &str, owner: &str) -> Vec<u8> {
    [VERSION.as_bytes(), b"\0", purpose.as_bytes(), b"\0", owner.as_bytes()].concat()
}

/// The key id a sealed value names, when it has the sealed form.
pub(crate) fn key_id_of(sealed: &str) -> Option<&str> {
    let mut parts = sealed.splitn(3, ':');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(VERSION), Some(id), Some(_)) => Some(id),
        _ => None,
    }
}

impl SecretKey {
    fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let unbound = aead::UnboundKey::new(&aead::AES_256_GCM, bytes)
.map_err(|_| format!("The secret key must be {KEY_BYTES} bytes."))?;
        let id = to_hex(&Sha256::digest(bytes)[..8]);
        Ok(Self { key: aead::LessSafeKey::new(unbound), id })
    }

    /// A key from the text of a key file: 64 hexadecimal characters, surrounding white space ignored.
    pub(crate) fn from_hex(text: &str) -> Result<Self, String> {
        let bytes = from_hex(text.trim()).filter(|bytes| bytes.len() == KEY_BYTES)
.ok_or_else(|| format!("The secret key file named by {KEY_ENV} must hold 64 hexadecimal characters (32 random bytes). Create one with sam-server new-secret-key FILE."))?;
        Self::from_bytes(&bytes)
    }

    /// The server's key, when SAM_SECRET_KEY_FILE is set. A set but unreadable or malformed file is refused, so a
    /// misconfigured server stops instead of running without its key.
    pub(crate) fn from_env() -> Result<Option<Self>, Failure> {
        let Some(path) = std::env::var_os(KEY_ENV) else { return Ok(None) };
        let text = fs::read_to_string(&path).map_err(|error| Failure::Invalid(format!(
            "The secret key file {} named by {KEY_ENV} could not be read: {error}", Path::new(&path).display())))?;
        Self::from_hex(&text).map(Some).map_err(Failure::Invalid)
    }

    /// The key's public name: the first 8 bytes of its SHA-256, in hex.
    pub(crate) fn id(&self) -> &str { &self.id }

    /// Seals `secret` for `purpose` and `owner` under a fresh random nonce. Two seals of one secret differ.
    pub(crate) fn seal(&self, purpose: &str, owner: &str, secret: &str) -> Result<String, Failure> {
        let mut nonce = [0u8; aead::NONCE_LEN];
        SystemRandom::new().fill(&mut nonce).map_err(|_| Failure::Invariant("SAM could not generate secure random bytes."))?;
        let mut sealed = secret.as_bytes().to_vec();
        self.key.seal_in_place_append_tag(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::from(associated(purpose, owner)), &mut sealed)
.map_err(|_| Failure::Invariant("SAM could not encrypt a secret."))?;
        let mut stored = nonce.to_vec();
        stored.extend_from_slice(&sealed);
        Ok(format!("{VERSION}:{}:{}", self.id, to_hex(&stored)))
    }

    /// Opens a value `seal` made for the same purpose and owner under this key. Real mail delivery (EX-15 Send
    /// Project, CTL-32 Notify) is the first server use; until it is built only the tests open a stored password.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn open(&self, purpose: &str, owner: &str, sealed: &str) -> Result<String, Failure> {
        let mut parts = sealed.splitn(3, ':');
        let (Some(VERSION), Some(id), Some(body)) = (parts.next(), parts.next(), parts.next()) else {
            return Err(Failure::Invariant("A stored secret is not in a form this server can read."));
        };
        if id != self.id {
            return Err(Failure::Invalid(format!(
                "This secret was encrypted with the secret key {id}, and this server's key is {}. Configure the key it was saved with, or save the secret again.", self.id)));
        }
        let bytes = from_hex(body).filter(|bytes| bytes.len() > aead::NONCE_LEN + aead::AES_256_GCM.tag_len())
.ok_or(Failure::Invariant("A stored secret is cut short or is not hexadecimal."))?;
        let (nonce, rest) = bytes.split_at(aead::NONCE_LEN);
        let nonce = aead::Nonce::try_assume_unique_for_key(nonce).map_err(|_| Failure::Invariant("A stored secret has a damaged nonce."))?;
        let mut rest = rest.to_vec();
        let plain = self.key.open_in_place(nonce, aead::Aad::from(associated(purpose, owner)), &mut rest)
.map_err(|_| Failure::Invariant("A stored secret did not open: it was changed, or it belongs to another account or purpose."))?;
        String::from_utf8(plain.to_vec()).map_err(|_| Failure::Invariant("A stored secret is not text."))
    }
}

/// Writes a new random key into `path`, which must not exist yet (a key that sealed values need is never replaced).
/// Returns the new key's id.
pub(crate) fn write_new_key(path: &Path) -> Result<String, String> {
    let mut bytes = [0u8; KEY_BYTES];
    SystemRandom::new().fill(&mut bytes).map_err(|_| "SAM could not generate secure random bytes.".to_string())?;
    let key = SecretKey::from_bytes(&bytes)?;
    let mut file = fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(|error| format!(
        "The key file {} could not be created; an existing key file is never replaced: {error}", path.display()))?;
    file.write_all(to_hex(&bytes).as_bytes()).and_then(|()| file.sync_all())
.map_err(|error| format!("The key file {} could not be written: {error}", path.display()))?;
    Ok(key.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE_KEY: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
    const OTHER_KEY: &str = "ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100";
    const PLAIN: &str = "fixture smtp password";

    /// The same value with its last hex digit changed.
    fn tampered(sealed: &str) -> String {
        let mut text = sealed.to_string();
        let last = text.pop().unwrap();
        text.push(if last == '0' { '1' } else { '0' });
        text
    }

    #[test]
    fn a_sealed_value_opens_only_with_its_key_purpose_and_owner() {
        let key = SecretKey::from_hex(FIXTURE_KEY).unwrap();
        let sealed = key.seal(MAIL_PASSWORD, "planner", PLAIN).unwrap();
        assert!(sealed.starts_with(&format!("v1:{}:", key.id())));
        assert_eq!(key_id_of(&sealed), Some(key.id()));
        assert!(!sealed.contains(PLAIN) && !sealed.contains(&to_hex(PLAIN.as_bytes())));
        assert_eq!(key.open(MAIL_PASSWORD, "planner", &sealed).unwrap(), PLAIN);
        assert!(key.open(MAIL_PASSWORD, "someone-else", &sealed).is_err(), "bound to its owner");
        assert!(key.open("another purpose", "planner", &sealed).is_err(), "bound to its purpose");
        let other = SecretKey::from_hex(OTHER_KEY).unwrap();
        assert_ne!(other.id(), key.id());
        let refused = other.open(MAIL_PASSWORD, "planner", &sealed).unwrap_err().to_string();
        assert!(refused.contains(key.id()) && refused.contains(other.id()) && !refused.contains(PLAIN), "{refused}");
    }

    #[test]
    fn each_seal_uses_a_fresh_nonce_and_a_changed_value_does_not_open() {
        let key = SecretKey::from_hex(FIXTURE_KEY).unwrap();
        let first = key.seal(MAIL_PASSWORD, "planner", PLAIN).unwrap();
        let second = key.seal(MAIL_PASSWORD, "planner", PLAIN).unwrap();
        assert_ne!(first, second);
        assert!(key.open(MAIL_PASSWORD, "planner", &tampered(&first)).is_err());
        assert!(key.open(MAIL_PASSWORD, "planner", &format!("v1:{}:00", key.id())).is_err(), "too short");
        assert!(key.open(MAIL_PASSWORD, "planner", PLAIN).is_err(), "plain text is not a sealed value");
        assert_eq!(key_id_of(PLAIN), None);
    }

    #[test]
    fn key_files_hold_exactly_64_hex_characters_and_debug_shows_only_the_id() {
        assert!(SecretKey::from_hex(&format!("{FIXTURE_KEY}\r\n")).is_ok(), "a trailing line end is ignored");
        assert!(SecretKey::from_hex(&FIXTURE_KEY.to_uppercase()).is_ok());
        assert!(SecretKey::from_hex(&FIXTURE_KEY[..62]).is_err());
        assert!(SecretKey::from_hex(&format!("{FIXTURE_KEY}00")).is_err());
        assert!(SecretKey::from_hex(&FIXTURE_KEY.replace('a', "g")).is_err());
        let key = SecretKey::from_hex(FIXTURE_KEY).unwrap();
        let shown = format!("{key:?}");
        assert_eq!(shown, format!("SecretKey({})", key.id()));
        assert!(!shown.contains(&FIXTURE_KEY[..16]));
    }

    #[test]
    fn a_new_key_file_is_written_once_and_never_replaced() {
        let dir = std::env::temp_dir().join(format!("sam-sealing-key-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("server.key");
        let id = write_new_key(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let key = SecretKey::from_hex(&text).unwrap();
        assert_eq!(key.id(), id);
        assert!(write_new_key(&path).unwrap_err().contains("never replaced"));
        assert_eq!(fs::read_to_string(&path).unwrap(), text, "the existing key is untouched");
        let _ = fs::remove_dir_all(&dir);
    }
}
