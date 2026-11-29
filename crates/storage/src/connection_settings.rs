//! Reviewed workspace connection metadata. D1/D4 can reuse the typed setting
//! when it supplies alias storage and driver-specific read policy.
use crate::{Workspace, error, locks::local_actor};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sam_domain::sha256;
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;

/// SHA-256 of one SQL Server's end-entity (leaf) certificate in DER form. When set, SAM accepts only that certificate for the
/// SQL Server connection (no chain, name or date check) instead of validating against the system trust store. Off by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CertificatePin([u8; 32]);

impl CertificatePin {
    /// 64 hex digits; spaces and colons between bytes are ignored (the way certificate viewers print a thumbprint).
    pub fn parse(input: &str) -> Result<Self, String> {
        let digits: String = input.chars().filter(|c| !c.is_whitespace() && *c != ':').collect();
        let bad = || "Certificate SHA-256 must be 64 hexadecimal digits.".to_owned();
        if digits.len() != 64 || !digits.is_ascii() {
            return Err(bad());
        }
        let mut bytes = [0u8; 32];
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&digits[index * 2..index * 2 + 2], 16).map_err(|_| bad())?;
        }
        Ok(Self(bytes))
    }

    pub fn hex(self) -> String {
        self.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// Whether this DER certificate is the pinned one.
    pub fn matches(self, certificate_der: &[u8]) -> bool {
        sha256(certificate_der) == self.hex()
    }
}

impl Serialize for CertificatePin {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.hex())
    }
}

impl<'de> Deserialize<'de> for CertificatePin {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub read_timeout_seconds: Option<NonZeroU32>,
    #[serde(default)]
    pub trusted_certificate: Option<CertificatePin>,
}

/// Shown beside the setting wherever a person can change it (CLI and dialogs).
pub const CERTIFICATE_PIN_WARNING: &str = "Certificate pin: SAM will trust only the SQL Server certificate with this SHA-256, with no chain, name or expiry check. Use it only for a server you control whose certificate no trusted authority signed; if the server's certificate is replaced the connection is refused until the pin is changed.";

impl Settings {
    pub fn parse_read_timeout(input: &str) -> Result<Self, String> {
        let input = input.trim();
        let read_timeout_seconds = if input.is_empty() {
            None
        } else {
            Some(input.parse().map_err(|_| "Read Timeout must be a positive whole number of seconds or blank for the profile default.")?)
        };
        Ok(Self {
            read_timeout_seconds,
            trusted_certificate: None,
        })
    }

    /// The same settings with the certificate pin parsed from text (blank clears it).
    pub fn with_certificate_pin(self, input: &str) -> Result<Self, String> {
        let input = input.trim();
        let trusted_certificate = if input.is_empty() { None } else { Some(CertificatePin::parse(input)?) };
        Ok(Self { trusted_certificate, ..self })
    }

    pub fn certificate_pin_label(self) -> String {
        self.trusted_certificate.map_or_else(|| "Off (system trust store)".into(), |pin| format!("Only {}", pin.hex()))
    }

    pub fn read_timeout_label(self) -> String {
        self.read_timeout_seconds.map_or_else(
            || "Profile default".into(),
            |seconds| format!("{seconds} seconds"),
)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Preview {
    pub workspace: String,
    pub actor: String,
    pub revision: i64,
    pub before: Settings,
    pub after: Settings,
}

impl Preview {
    pub fn digest(&self) -> Result<String, String> {
        serde_json::to_vec(self)
.map(|bytes| sha256(&bytes))
.map_err(error)
    }
}

fn read(connection: &Connection) -> Result<(i64, Settings), String> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='connection_settings')",
        [], |row| row.get(0),
).map_err(error)?;
    let has_pin = exists
        && connection
.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('connection_settings') WHERE name='trusted_certificate_sha256')",
                [],
                |row| row.get::<_, bool>(0),
)
.map_err(error)?;
    let row =
        if exists {
            let sql = if has_pin {
                "SELECT revision,read_timeout_seconds,trusted_certificate_sha256 FROM connection_settings WHERE singleton=1"
            } else {
                "SELECT revision,read_timeout_seconds,NULL FROM connection_settings WHERE singleton=1"
            };
            connection.query_row(
            sql,
            [], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<u32>>(1)?, row.get::<_, Option<String>>(2)?)),
).optional().map_err(error)?
        } else {
            None
        };
    let (revision, value, pin) = row.unwrap_or((0, None, None));
    let trusted_certificate = pin.map(|text| CertificatePin::parse(&text)).transpose()?;
    let read_timeout_seconds = value
.map(|seconds| NonZeroU32::new(seconds).ok_or("Stored Read Timeout is invalid."))
.transpose()?;
    Ok((
        revision,
        Settings {
            read_timeout_seconds,
            trusted_certificate,
        },
))
}

impl Workspace {
    pub fn connection_settings(&self) -> Result<Settings, String> {
        read(&self.connection).map(|(_, settings)| settings)
    }

    pub fn preview_connection_settings(&self, after: Settings) -> Result<Preview, String> {
        let (revision, before) = read(&self.connection)?;
        Ok(Preview {
            workspace: self.workspace_identity()?,
            actor: local_actor(),
            revision,
            before,
            after,
        })
    }

    pub fn commit_connection_settings(
        &mut self,
        approved: &Preview,
        digest: &str,
) -> Result<Settings, String> {
        if approved.digest()? != digest
            || self.workspace_identity()? != approved.workspace
            || local_actor() != approved.actor
        {
            return Err("Connection Settings changed since Preview.".into());
        }
        let tx = self
.connection
.transaction_with_behavior(TransactionBehavior::Immediate)
.map_err(error)?;
        if read(&tx)? != (approved.revision, approved.before) {
            return Err("Connection Settings changed since Preview.".into());
        }
        if approved.before != approved.after {
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS connection_settings (
                    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
                    revision INTEGER NOT NULL CHECK(revision>0),
                    read_timeout_seconds INTEGER CHECK(read_timeout_seconds BETWEEN 1 AND 4294967295),
                    trusted_certificate_sha256 TEXT CHECK(trusted_certificate_sha256 IS NULL OR length(trusted_certificate_sha256)=64)
) STRICT;"
).map_err(error)?;
            let has_pin: bool = tx
.query_row(
                    "SELECT EXISTS(SELECT 1 FROM pragma_table_info('connection_settings') WHERE name='trusted_certificate_sha256')",
                    [],
                    |row| row.get(0),
)
.map_err(error)?;
            if !has_pin {
                tx.execute_batch("ALTER TABLE connection_settings ADD COLUMN trusted_certificate_sha256 TEXT")
.map_err(error)?;
            }
            let next = approved
.revision
.checked_add(1)
.ok_or("Connection Settings revision limit reached.")?;
            let seconds = approved.after.read_timeout_seconds.map(NonZeroU32::get);
            let pin = approved.after.trusted_certificate.map(CertificatePin::hex);
            tx.execute(
                "INSERT INTO connection_settings (singleton,revision,read_timeout_seconds,trusted_certificate_sha256) VALUES (1,?1,?2,?3)
                 ON CONFLICT(singleton) DO UPDATE SET revision=excluded.revision,read_timeout_seconds=excluded.read_timeout_seconds,trusted_certificate_sha256=excluded.trusted_certificate_sha256",
                params![next, seconds, pin],
).map_err(error)?;
        }
        tx.commit().map_err(error)?;
        Ok(approved.after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_timeout_is_optional_and_accepts_only_positive_whole_seconds() {
        assert_eq!(
            Settings::parse_read_timeout("").unwrap(),
            Settings::default()
);
        assert_eq!(
            Settings::parse_read_timeout("900")
.unwrap()
.read_timeout_seconds,
            NonZeroU32::new(900)
);
        for bad in ["0", "-1", "1.5", "4294967296"] {
            assert!(Settings::parse_read_timeout(bad).is_err(), "accepted {bad}");
        }
    }

    #[test]
    fn certificate_pin_accepts_the_matching_certificate_refuses_a_wrong_one_and_is_off_without_a_pin() {
        let certificate = b"a server certificate in DER form";
        let pin = CertificatePin::parse(&sha256(certificate)).unwrap();
        assert!(pin.matches(certificate), "match accepted");
        assert!(!pin.matches(b"another certificate"), "wrong refused");
        assert!(Settings::default().trusted_certificate.is_none(), "no pin: nothing is pinned");
        let spaced = sha256(certificate).to_uppercase().as_bytes().chunks(2).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join(":");
        assert_eq!(CertificatePin::parse(&spaced).unwrap(), pin);
        for bad in ["", "abc", &"g".repeat(64), &"a".repeat(63)] {
            assert!(CertificatePin::parse(bad).is_err(), "accepted {bad}");
        }
    }

    #[test]
    fn certificate_pin_is_saved_with_the_connection_settings_and_old_tables_gain_the_column() {
        let path = crate::tests::path("certificate-pin");
        let mut store = Workspace::create(&path).unwrap();
        let pin = sha256(b"lab certificate");
        let value = Settings::parse_read_timeout("30").unwrap().with_certificate_pin(&pin).unwrap();
        let preview = store.preview_connection_settings(value).unwrap();
        store.commit_connection_settings(&preview, &preview.digest().unwrap()).unwrap();
        assert_eq!(Workspace::open_read_only(&path).unwrap().connection_settings().unwrap(), value);
        let clear = store.preview_connection_settings(Settings::default()).unwrap();
        store.commit_connection_settings(&clear, &clear.digest().unwrap()).unwrap();
        assert_eq!(store.connection_settings().unwrap(), Settings::default());
    }

    #[test]
    fn configuration_refuses_mismatched_stale_and_read_only_saves() {
        let path = crate::tests::path("read-timeout");
        let mut store = Workspace::create(&path).unwrap();
        let mut reader = Workspace::open_read_only(&path).unwrap();
        let value = Settings::parse_read_timeout("120").unwrap();
        let preview = reader.preview_connection_settings(value).unwrap();
        let digest = preview.digest().unwrap();
        assert!(store.commit_connection_settings(&preview, "wrong").is_err());
        assert!(
            reader
.commit_connection_settings(&preview, &digest)
.is_err()
);
        assert_eq!(reader.connection_settings().unwrap(), Settings::default());
        assert_eq!(
            store.commit_connection_settings(&preview, &digest).unwrap(),
            value
);
        assert!(store.commit_connection_settings(&preview, &digest).is_err());
        assert_eq!(
            Workspace::open_read_only(&path)
.unwrap()
.connection_settings()
.unwrap(),
            value
);
        let clear = store
.preview_connection_settings(Settings::default())
.unwrap();
        store
.commit_connection_settings(&clear, &clear.digest().unwrap())
.unwrap();
        assert_eq!(reader.connection_settings().unwrap(), Settings::default());
    }
}
