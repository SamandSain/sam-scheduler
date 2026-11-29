//! External EPPM aliases: named connections the desktop and CLI share.
//!
//! An alias names a provider (database, REST or SOAP), its address, the database or instance,
//! the login and the authentication mode. It never holds a password, token or cookie: those
//! are asked for when the alias is opened and kept only for that session. The alias book is a
//! JSON file the person chooses; SAM refuses one that carries a secret-looking key.

use super::contract::ProviderKind;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthMode {
    /// REST `/login` session (database name, user, password).
    Session,
    /// OAuth access token (REST or SOAP; cloud servers).
    OAuthToken,
    /// SOAP WS-Security UsernameToken.
    UsernameToken,
    /// SOAP Authentication service Login (on-premises cookie session).
    Cookie,
    /// Database: SQL Server login, Windows integrated, the database user, or a SQLite file.
    SqlLogin,
    Windows,
    SqliteFile,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hosting {
    OnPremises,
    Cloud,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alias {
    pub name: String,
    pub provider: ProviderKind,
    /// REST base (`https://host/refws/restapi`), Web Services base (`https://host/refws`), a SQL
    /// Server `HOST[:PORT]`, an the database easy-connect string, or a SQLite file path.
    pub endpoint: String,
    /// REST DatabaseName, SOAP DatabaseInstanceId, or the SQL Server database.
    #[serde(default)]
    pub database: Option<String>,
    pub user: String,
    pub auth: AuthMode,
    pub hosting: Hosting,
    /// The EPPM release the company runs, as the person states it (for example 25.12).
    #[serde(default)]
    pub release: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AliasBook {
    pub aliases: Vec<Alias>,
}

const SECRET_KEYS: &[&str] = &["password", "passwd", "token", "secret", "cookie", "credential"];

impl Alias {
    pub fn check(&self) -> Result<(), String> {
        if self.name.trim().is_empty() || self.name.len() > 80 {
            return Err("Name the alias (1 to 80 characters)".into());
        }
        if self.user.trim().is_empty() && self.auth != AuthMode::Windows && self.auth != AuthMode::SqliteFile {
            return Err(format!("{}: enter the source login", self.name));
        }
        let allowed: &[AuthMode] = match self.provider {
            ProviderKind::Rest => &[AuthMode::Session, AuthMode::OAuthToken],
            ProviderKind::Database => &[AuthMode::SqlLogin, AuthMode::Windows, AuthMode::SqliteFile],
        };
        if !allowed.contains(&self.auth) {
            return Err(format!("{}: {:?} is not a sign-in for this provider", self.name, self.auth));
        }
        match self.provider {
            ProviderKind::Rest => {
                super::rest::check_base(&self.endpoint).map_err(String::from)?;
                if self.hosting == Hosting::Cloud && self.auth == AuthMode::Cookie {
                    return Err(format!("{}: cookie sessions are on-premises only; use an OAuth token for cloud", self.name));
                }
                if self.provider == ProviderKind::Rest && self.auth == AuthMode::Session && self.database.as_deref().is_none_or(|d| d.trim().is_empty()) {
                    return Err(format!("{}: a REST session needs the EPPM database name", self.name));
                }
            }
            ProviderKind::Database => {
                if self.hosting == Hosting::Cloud {
                    return Err(format!("{}: EPPM cloud databases are reached through REST or SOAP, not directly", self.name));
                }
                if self.endpoint.trim().is_empty() {
                    return Err(format!("{}: enter the database address", self.name));
                }
            }
        }
        Ok(())
    }
}

impl AliasBook {
    pub fn check(&self) -> Result<(), String> {
        let mut names: Vec<String> = Vec::new();
        for alias in &self.aliases {
            alias.check()?;
            let key = alias.name.trim().to_lowercase();
            if names.contains(&key) {
                return Err(format!("Two aliases are named {}", alias.name));
            }
            names.push(key);
        }
        Ok(())
    }

    pub fn find(&self, name: &str) -> Option<&Alias> {
        self.aliases.iter().find(|alias| alias.name.eq_ignore_ascii_case(name.trim()))
    }

    /// Reads a book, refusing any secret-looking key anywhere in the file.
    pub fn parse(text: &str) -> Result<Self, String> {
        let value: serde_json::Value = serde_json::from_str(text).map_err(|error| format!("The alias book is not valid JSON: {error}"))?;
        fn scan(value: &serde_json::Value) -> Result<(), String> {
            match value {
                serde_json::Value::Object(map) => {
                    for (key, child) in map {
                        let lower = key.to_lowercase();
                        if SECRET_KEYS.iter().any(|secret| lower.contains(secret)) {
                            return Err(format!("The alias book holds a {key} entry. SAM never stores secrets; remove it."));
                        }
                        scan(child)?;
                    }
                    Ok(())
                }
                serde_json::Value::Array(items) => items.iter().try_for_each(scan),
                _ => Ok(()),
            }
        }
        scan(&value)?;
        let book: Self = serde_json::from_value(value).map_err(|error| format!("The alias book is not valid: {error}"))?;
        book.check()?;
        Ok(book)
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!("Could not read the alias book: {error}")),
        }
    }

    /// Writes the book through a temporary file so a failed save leaves the old one.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.check()?;
        let text = serde_json::to_string_pretty(self).map_err(|error| error.to_string())?;
        let temporary = path.with_extension("json.saving");
        std::fs::write(&temporary, text).map_err(|error| format!("Could not save the alias book: {error}"))?;
        std::fs::rename(&temporary, path).map_err(|error| format!("Could not save the alias book: {error}"))
    }

    /// Adds or replaces the alias with the same name.
    pub fn put(&mut self, alias: Alias) -> Result<(), String> {
        alias.check()?;
        self.aliases.retain(|existing| !existing.name.eq_ignore_ascii_case(alias.name.trim()));
        self.aliases.push(alias);
        self.aliases.sort_by_key(|alias| alias.name.to_lowercase());
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> bool {
        let before = self.aliases.len();
        self.aliases.retain(|alias| !alias.name.eq_ignore_ascii_case(name.trim()));
        before != self.aliases.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rest() -> Alias {
        Alias {
            name: "Head office".into(),
            provider: ProviderKind::Rest,
            endpoint: "https://eppm.example/refws/restapi".into(),
            database: Some("PMDB".into()),
            user: "ann".into(),
            auth: AuthMode::Session,
            hosting: Hosting::OnPremises,
            release: Some("25.12".into()),
        }
    }

    #[test]
    fn books_refuse_secrets_duplicates_and_wrong_modes() {
        assert!(AliasBook::parse(r#"{"aliases": [], "password": "x"}"#).is_err());
        let mut book = AliasBook::default();
        book.put(rest()).unwrap();
        book.put(rest()).unwrap();
        assert_eq!(book.aliases.len(), 1);
        let mut cloud = rest();
        cloud.name = "Cloud".into();
        cloud.provider = ProviderKind::Database;
        cloud.hosting = Hosting::Cloud;
        cloud.auth = AuthMode::SqlLogin;
        assert!(book.put(cloud).is_err());
        let mut plain = rest();
        plain.endpoint = "http://eppm.example/refws/restapi".into();
        assert!(plain.check().is_err());
        let text = serde_json::to_string(&book).unwrap();
        assert_eq!(AliasBook::parse(&text).unwrap(), book);
    }
}
