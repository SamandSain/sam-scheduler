//! User e-mail (SMTP) settings for SAM's shared server (INTERFACE-034, workflow MAIN-19): the settings the standard behaviour keeps under
//! Edit > User Preferences > E-Mail (protocol, sender address, SMTP host, port, security, credentials), one revisioned
//! record per signed-in account. The controls follow the 22.12 release help "Enter E-Mail Settings" (documented, not
//! captured); the validation bounds are SAM's. SAM stands alone: nothing here reads or writes or the database.
//!
//! The password is write-only. It is never part of the settings document, never returned by a read (only whether one
//! is set) and never printed by Debug. This module builds and checks settings and the local mail capture request; it
//! never connects to a mail server. A "test message" is recorded in SAM's own capture list and goes nowhere.
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    /// E-mail is off for this account (the default).
    None,
    Smtp,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Security {
    None,
    StartTls,
    Tls,
}

impl Protocol {
    pub const ALL: [Protocol; 2] = [Self::None, Self::Smtp];
    pub fn word(self) -> &'static str { match self { Self::None => "None", Self::Smtp => "SMTP" } }
}

impl Security {
    pub const ALL: [Security; 3] = [Self::None, Self::StartTls, Self::Tls];
    pub fn word(self) -> &'static str {
        match self { Self::None => "None", Self::StartTls => "STARTTLS", Self::Tls => "SSL/TLS" }
    }
    /// The port a server of this security kind customarily listens on; a hint for the dialog, never enforced.
    pub fn customary_port(self) -> u32 { match self { Self::None => 25, Self::StartTls => 587, Self::Tls => 465 } }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub protocol: Protocol,
    /// The account's own e-mail address, used as the sender.
    pub sender: String,
    pub smtp_host: String,
    /// 1 to 65535 (held wider so that an out-of-range value is reported, not wrapped).
    pub port: u32,
    pub security: Security,
    /// Empty means the server needs no sign-in.
    pub username: String,
}

/// What a read returns: the settings, their revision and only whether a password is stored.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Mail {
    pub revision: i64,
    pub settings: Settings,
    pub password_set: bool,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum PasswordChange {
    Keep,
    Clear,
    Set { value: String },
}

impl fmt::Debug for PasswordChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self { Self::Keep => "Keep", Self::Clear => "Clear", Self::Set { .. } => "Set(..)" })
    }
}

/// A reviewed save: the revision the user last saw, the complete new settings and what to do with the password.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub expected_revision: i64,
    pub settings: Settings,
    pub password: PasswordChange,
}

/// A request to record a test message in SAM's local mail capture. Nothing is sent.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TestMessage {
    pub to: String,
}

/// One message held in the local capture list.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Captured {
    pub id: i64,
    pub from: String,
    pub to: String,
    pub subject: String,
    pub body: String,
    pub host: String,
    pub port: u32,
    pub security: Security,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { protocol: Protocol::None, sender: String::new(), smtp_host: String::new(), port: 587, security: Security::StartTls, username: String::new() }
    }
}

impl Default for Mail {
    fn default() -> Self { Mail { revision: 0, settings: Settings::default(), password_set: false } }
}

pub const MAX_PASSWORD: usize = 256;

fn plain(label: &str, value: &str, max: usize) -> Result<(), String> {
    if value.chars().count() > max {
        return Err(format!("E-Mail: {label} may not be longer than {max} characters."));
    }
    if value.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(format!("E-Mail: {label} may not contain spaces or control characters."));
    }
    Ok(())
}

fn dotted_labels_ok(domain: &str) -> bool {
    domain.split('.').all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && !l.starts_with('-') && !l.ends_with('-'))
}

/// A deliberately plain address check (one @, a dotted domain); SAM does not try to accept every RFC form.
pub fn check_address(label: &str, value: &str) -> Result<(), String> {
    if value.is_empty() { return Err(format!("E-Mail: {label} is required.")); }
    plain(label, value, 254)?;
    let Some((local, domain)) = value.split_once('@') else {
        return Err(format!("E-Mail: {label} must look like name@example.com."));
    };
    if local.is_empty() || local.len() > 64 || domain.contains('@') || !domain.contains('.') || !dotted_labels_ok(domain) {
        return Err(format!("E-Mail: {label} must look like name@example.com."));
    }
    Ok(())
}

impl Settings {
    /// Checks the settings alone. With protocol None nothing is required, but whatever is stored must still be sane.
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=65535).contains(&self.port) {
            return Err("E-Mail: the port must be between 1 and 65535.".into());
        }
        plain("the SMTP host", &self.smtp_host, 253)?;
        plain("the user name", &self.username, 254)?;
        if self.protocol == Protocol::None {
            if !self.sender.is_empty() { plain("the sender address", &self.sender, 254)?; }
            return Ok(());
        }
        check_address("the sender address", &self.sender)?;
        if self.smtp_host.is_empty() { return Err("E-Mail: the SMTP host is required.".into()); }
        if !dotted_labels_ok(&self.smtp_host) {
            return Err("E-Mail: the SMTP host must be a host name such as mail.example.com.".into());
        }
        Ok(())
    }

    /// Plain-words lines naming each setting that differs from `before`. The password is never named by value.
    pub fn lines_against(&self, before: &Settings) -> Vec<String> {
        let mut lines = Vec::new();
        let mut note = |label: &str, old: String, new: String| {
            if old != new { lines.push(format!("{label}: \"{old}\" becomes \"{new}\".")); }
        };
        note("E-Mail > Protocol", before.protocol.word().into(), self.protocol.word().into());
        note("E-Mail > Sender address", before.sender.clone(), self.sender.clone());
        note("E-Mail > SMTP host", before.smtp_host.clone(), self.smtp_host.clone());
        note("E-Mail > Port", before.port.to_string(), self.port.to_string());
        note("E-Mail > Security", before.security.word().into(), self.security.word().into());
        note("E-Mail > User name", before.username.clone(), self.username.clone());
        lines
    }
}

impl PasswordChange {
    pub fn validate(&self) -> Result<(), String> {
        if let Self::Set { value } = self {
            if value.is_empty() { return Err("E-Mail: the password may not be empty; choose Clear to remove it.".into()); }
            if value.chars().count() > MAX_PASSWORD || value.chars().any(|c| c.is_control()) {
                return Err(format!("E-Mail: the password may not be longer than {MAX_PASSWORD} characters or contain control characters."));
            }
        }
        Ok(())
    }

    /// Whether a password is stored after this change, given whether one was stored before.
    pub fn is_set_after(&self, was_set: bool) -> bool {
        match self { Self::Keep => was_set, Self::Clear => false, Self::Set { .. } => true }
    }
}

impl Mail {
    /// Checks a whole change against what is stored, and returns the saved result with plain-words lines.
    /// A user name needs a password and a password needs a user name; an unchanged save is refused.
    pub fn apply(&self, change: &Change) -> Result<(Mail, Vec<String>), String> {
        change.settings.validate()?;
        change.password.validate()?;
        let password_set = change.password.is_set_after(self.password_set);
        if change.settings.protocol == Protocol::Smtp {
            if !change.settings.username.is_empty() && !password_set {
                return Err("E-Mail: a user name needs a password. Enter one or clear the user name.".into());
            }
            if change.settings.username.is_empty() && password_set {
                return Err("E-Mail: a password needs a user name. Enter one or clear the password.".into());
            }
        }
        let mut lines = change.settings.lines_against(&self.settings);
        match (&change.password, self.password_set) {
            (PasswordChange::Set { .. }, false) => lines.push("E-Mail > Password: set.".into()),
            (PasswordChange::Set { .. }, true) => lines.push("E-Mail > Password: replaced.".into()),
            (PasswordChange::Clear, true) => lines.push("E-Mail > Password: cleared.".into()),
            _ => {}
        }
        if lines.is_empty() { return Err("The E-Mail settings are unchanged.".into()); }
        let revision = self.revision.checked_add(1).ok_or("The E-Mail settings revision is exhausted.")?;
        Ok((Mail { revision, settings: change.settings.clone(), password_set }, lines))
    }

    /// The subject and body a capture request records, or why it cannot be recorded. Needs SMTP to be set up.
    pub fn test_message(&self, request: &TestMessage) -> Result<(String, String), String> {
        if self.settings.protocol != Protocol::Smtp {
            return Err("E-Mail is off for this account. Choose the SMTP protocol and save the settings first.".into());
        }
        check_address("the recipient address", &request.to)?;
        Ok((
            "SAM test message".into(),
            "This is a test message from SAM. It was recorded in SAM's local mail capture and was not sent.".into(),
))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn smtp() -> Settings {
        Settings { protocol: Protocol::Smtp, sender: "planner@example.invalid".into(), smtp_host: "mail.example.invalid".into(),
            port: 587, security: Security::StartTls, username: String::new() }
    }
    fn change(settings: Settings, password: PasswordChange) -> Change { Change { expected_revision: 0, settings, password } }

    #[test]
    fn default_is_off_and_valid() {
        assert!(Settings::default().validate().is_ok());
        assert_eq!(Mail::default().settings.protocol, Protocol::None);
    }

    #[test]
    fn smtp_needs_a_sender_and_host_and_a_sane_port() {
        assert!(smtp().validate().is_ok());
        assert!(Settings { sender: "nobody".into(), ..smtp() }.validate().is_err());
        assert!(Settings { sender: "a@b".into(), ..smtp() }.validate().is_err());
        assert!(Settings { sender: "a b@example.invalid".into(), ..smtp() }.validate().is_err());
        assert!(Settings { smtp_host: String::new(), ..smtp() }.validate().is_err());
        assert!(Settings { smtp_host: "bad host".into(), ..smtp() }.validate().is_err());
        assert!(Settings { smtp_host: "-bad.example.invalid".into(), ..smtp() }.validate().is_err());
        assert!(Settings { port: 0, ..smtp() }.validate().is_err());
        assert!(Settings { port: 65536, ..smtp() }.validate().is_err());
        assert!(Settings { port: 65535, ..smtp() }.validate().is_ok());
    }

    #[test]
    fn protocol_none_keeps_any_sane_values_without_requiring_them() {
        let off = Settings { protocol: Protocol::None, ..Settings::default() };
        assert!(off.validate().is_ok());
        assert!(Settings { port: 0, ..off }.validate().is_err());
    }

    #[test]
    fn a_user_name_and_a_password_go_together() {
        let mail = Mail::default();
        let with_user = Settings { username: "planner".into(), ..smtp() };
        assert!(mail.apply(&change(with_user.clone(), PasswordChange::Keep)).is_err());
        assert!(mail.apply(&change(smtp(), PasswordChange::Set { value: "x".into() })).is_err());
        let (saved, lines) = mail.apply(&change(with_user, PasswordChange::Set { value: "placeholder-value".into() })).unwrap();
        assert_eq!(saved.revision, 1);
        assert!(saved.password_set);
        assert!(lines.iter().any(|l| l == "E-Mail > Password: set."));
        assert!(lines.iter().all(|l| !l.contains("placeholder-value")));
    }

    #[test]
    fn password_is_never_printed_or_returned() {
        let set = PasswordChange::Set { value: "placeholder-value".into() };
        assert!(!format!("{set:?}").contains("placeholder-value"));
        let mail = Mail { revision: 1, settings: smtp(), password_set: true };
        assert!(!serde_json::to_string(&mail).unwrap().contains("\"password\":\""));
        assert!(PasswordChange::Set { value: String::new() }.validate().is_err());
        assert!(PasswordChange::Set { value: "a\nb".into() }.validate().is_err());
    }

    #[test]
    fn keep_clear_and_set_track_whether_a_password_is_stored() {
        assert!(PasswordChange::Keep.is_set_after(true));
        assert!(!PasswordChange::Keep.is_set_after(false));
        assert!(!PasswordChange::Clear.is_set_after(true));
        assert!(PasswordChange::Set { value: "x".into() }.is_set_after(false));
    }

    #[test]
    fn an_unchanged_save_is_refused_and_a_change_names_each_setting() {
        let before = Mail { revision: 3, settings: smtp(), password_set: false };
        assert!(before.apply(&change(smtp(), PasswordChange::Keep)).is_err());
        let (after, lines) = before.apply(&change(Settings { port: 465, security: Security::Tls, ..smtp() }, PasswordChange::Keep)).unwrap();
        assert_eq!(after.revision, 4);
        assert_eq!(lines.len(), 2);
    }

    #[test]
    fn a_test_message_needs_smtp_and_a_valid_recipient_and_sends_nothing() {
        let off = Mail::default();
        assert!(off.test_message(&TestMessage { to: "a@example.invalid".into() }).is_err());
        let on = Mail { revision: 1, settings: smtp(), password_set: false };
        assert!(on.test_message(&TestMessage { to: "nobody".into() }).is_err());
        let (subject, body) = on.test_message(&TestMessage { to: "a@example.invalid".into() }).unwrap();
        assert!(!subject.is_empty() && body.contains("not sent"));
    }

    #[test]
    fn unknown_fields_and_actions_are_refused() {
        let text = r#"{"expected_revision":0,"settings":{"protocol":"smtp","sender":"a@example.invalid","smtp_host":"mail.example.invalid","port":25,"security":"none","username":"","extra":1},"password":{"action":"keep"}}"#;
        assert!(crate::strict_json::parse::<Change>(text.as_bytes()).is_err());
        assert!(crate::strict_json::parse::<PasswordChange>(br#"{"action":"reveal"}"#).is_err());
    }
}
