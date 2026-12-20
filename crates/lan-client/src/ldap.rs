//! LDAP sign-in settings on SAM's shared server. The rules are the server's
//! (apps/server/src/ldap.rs); these are its wire shapes and the administrator's calls. The search account's password
//! is sent only inside a reviewed save and never read back; nothing here prints or stores it.
use super::{Client, RequestError};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt};

/// One directory server, as the standard LDAP configuration lists them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LdapServer {
    pub url: String,
    pub base_dn: String,
    #[serde(default)]
    pub bind_dn: String,
    #[serde(default = "default_attribute")]
    pub user_attribute: String,
    #[serde(default)]
    pub chase_referrals: bool,
    #[serde(default = "default_timeout")]
    pub timeout_seconds: u16,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ca_certificate_file: String,
}

fn default_attribute() -> String {
    "uid".into()
}
fn default_timeout() -> u16 {
    10
}

impl LdapServer {
    /// A new server row with the standard usual defaults (port 636 over SSL, uid as USER_NAME, ten seconds).
    pub fn new_row() -> Self {
        Self { url: "ldaps://".into(), user_attribute: default_attribute(), timeout_seconds: default_timeout(), ..Self::default() }
    }
    /// The standard "Use SSL": the URL's scheme.
    pub fn uses_ssl(&self) -> bool {
        self.url.trim().to_ascii_lowercase().starts_with("ldaps://")
    }
    pub fn set_ssl(&mut self, ssl: bool) {
        let rest = self.url.trim().split_once("://").map_or(self.url.trim().to_owned(), |(_, rest)| rest.to_owned());
        self.url = format!("{}://{rest}", if ssl { "ldaps" } else { "ldap" });
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LdapSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub servers: Vec<LdapServer>,
}

/// What the server answers to a read: never the search account's password, only whether one is saved.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct LdapReading {
    pub revision: i64,
    pub settings: LdapSettings,
    pub bind_password_saved: bool,
    #[serde(default)]
    pub accounts: BTreeMap<String, String>,
    #[serde(default)]
    pub tls_client: bool,
}

/// What a save does with the search account's password.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum BindPassword {
    Keep,
    Clear,
    Set { value: String },
}

impl fmt::Debug for BindPassword {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Keep => "Keep",
            Self::Clear => "Clear",
            Self::Set { .. } => "Set(<hidden>)",
        })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct LdapRequest {
    pub expected_revision: i64,
    pub settings: LdapSettings,
    pub bind_password: BindPassword,
    pub accounts: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct LdapPreview {
    pub lines: Vec<String>,
    pub preview_sha256: String,
}

#[derive(Serialize)]
struct Commit<'a> {
    request: &'a LdapRequest,
    preview_sha256: &'a str,
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    /// Administrator: the LDAP settings and the accounts that sign in through the directory.
    pub async fn ldap_settings(&self) -> Result<LdapReading, RequestError> {
        self.admin_get("/api/v1/admin/ldap").await
    }

    /// Administrator: review a change; nothing is saved.
    pub async fn preview_ldap(&self, request: &LdapRequest) -> Result<LdapPreview, RequestError> {
        self.admin_post("/api/v1/admin/ldap-preview", request).await
    }

    /// Administrator: save exactly the reviewed change (refused on another digest, revision or a lost administrator).
    pub async fn commit_ldap(&self, request: &LdapRequest, preview_sha256: &str) -> Result<(), RequestError> {
        self.admin_post::<serde::de::IgnoredAny>("/api/v1/admin/ldap", &Commit { request, preview_sha256 }).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_password_travels_in_the_save_and_never_in_debug_text() {
        let set = BindPassword::Set { value: "s3cret".into() };
        assert_eq!(serde_json::to_value(&set).unwrap(), serde_json::json!({"action": "set", "value": "s3cret"}));
        assert_eq!(serde_json::to_value(BindPassword::Keep).unwrap(), serde_json::json!({"action": "keep"}));
        let request = LdapRequest { expected_revision: 2, settings: LdapSettings::default(), bind_password: set, accounts: BTreeMap::new() };
        assert!(!format!("{request:?}").contains("s3cret"));
    }

    #[test]
    fn use_ssl_is_the_url_scheme() {
        let mut server = LdapServer::new_row();
        server.url = "ldap://dc1.example.com:389".into();
        assert!(!server.uses_ssl());
        server.set_ssl(true);
        assert_eq!(server.url, "ldaps://dc1.example.com:389");
        server.set_ssl(false);
        assert_eq!(server.url, "ldap://dc1.example.com:389");
        let reading: LdapReading = serde_json::from_value(serde_json::json!({
            "revision": 0, "settings": {"enabled": false, "servers": []}, "bind_password_saved": false,
            "accounts": {}, "tls_client": true,
        })).unwrap();
        assert!(!reading.settings.enabled);
    }
}
