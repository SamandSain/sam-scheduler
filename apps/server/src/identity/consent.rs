//! The consent notice (ADMINISTRATION-012, SAM's own specification following the standard Admin Preferences > Consent
//! Notice: an Enable Consent Notice switch and a Consent Message). Every saved change of the switch or the message
//! is a new version; an account must acknowledge the version in force, so a changed message is acknowledged again.
//! Pure rules; identity/mod.rs reads and writes the rows.
use serde::{Deserialize, Serialize};

pub(crate) const MAX_MESSAGE_CHARS: usize = 4000;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Notice {
    /// 0 when no notice was ever saved.
    pub(crate) version: i64,
    pub(crate) enabled: bool,
    pub(crate) message: String,
}

impl Notice {
    pub(crate) fn none() -> Self { Self { version: 0, enabled: false, message: String::new() } }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    /// The version in force now (0 when none was saved).
    pub(crate) expected_revision: i64,
    pub(crate) enabled: bool,
    pub(crate) message: String,
}

/// The message rule: not empty after trimming, at most 4000 characters, and no control character except a newline
/// or tab.
pub(crate) fn valid_message(message: &str) -> Result<(), String> {
    if message.trim().is_empty() {
        return Err("The consent message must not be empty.".into());
    }
    if message.chars().count() > MAX_MESSAGE_CHARS {
        return Err(format!("The consent message must be at most {MAX_MESSAGE_CHARS} characters."));
    }
    if message.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err("The consent message must not contain control characters other than a newline or tab.".into());
    }
    Ok(())
}

/// The notice after `request`, and what it does in plain words. A request that changes nothing is refused.
pub(crate) fn plan(before: &Notice, request: &Request) -> Result<(Notice, Vec<String>), String> {
    let message = request.message.replace("\r\n", "\n");
    let message = message.trim_end().to_string();
    // A disabled notice keeps its last message; switching it off needs no new text.
    if request.enabled || !message.is_empty() { valid_message(&message)?; }
    if message == before.message && request.enabled == before.enabled {
        return Err("This is the notice already in force. Change the message or the switch first.".into());
    }
    let after = Notice { version: before.version + 1, enabled: request.enabled, message };
    let mut effects = vec![format!("Saves the consent notice as version {}.", after.version)];
    if after.enabled {
        effects.push(format!("Every enabled account must acknowledge version {} at its next request; until then the server refuses everything except reading and acknowledging the notice and reading its own personal information.", after.version));
        if before.enabled && before.message != after.message {
            effects.push("The message changed, so accounts that acknowledged an earlier version acknowledge again.".into());
        }
    } else {
        effects.push("Switches the notice off: no account is asked to acknowledge anything. Earlier acknowledgements stay on record.".into());
    }
    Ok((after, effects))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(expected: i64, enabled: bool, message: &str) -> Request {
        Request { expected_revision: expected, enabled, message: message.into() }
    }

    #[test]
    fn a_new_notice_is_version_one_and_a_changed_message_is_the_next_version() {
        let (one, effects) = plan(&Notice::none(), &request(0, true, "Use of SAM is logged.")).unwrap();
        assert_eq!((one.version, one.enabled), (1, true));
        assert!(effects.iter().any(|e| e.contains("acknowledge version 1")));
        let (two, effects) = plan(&one, &request(1, true, "Use of SAM is logged and reviewed.")).unwrap();
        assert_eq!(two.version, 2);
        assert!(effects.iter().any(|e| e.contains("acknowledge again")));
    }

    #[test]
    fn switching_off_is_a_version_and_keeps_the_message() {
        let (one, _) = plan(&Notice::none(), &request(0, true, "Text")).unwrap();
        let (off, effects) = plan(&one, &request(1, false, "Text")).unwrap();
        assert_eq!((off.version, off.enabled, off.message.as_str()), (2, false, "Text"));
        assert!(effects.iter().any(|e| e.contains("off")));
    }

    #[test]
    fn nothing_changed_and_bad_messages_are_refused() {
        let (one, _) = plan(&Notice::none(), &request(0, true, "Text")).unwrap();
        assert!(plan(&one, &request(1, true, "Text\r\n")).is_err());
        assert!(plan(&Notice::none(), &request(0, true, "   ")).is_err());
        assert!(plan(&Notice::none(), &request(0, true, &"x".repeat(MAX_MESSAGE_CHARS + 1))).is_err());
        assert!(plan(&Notice::none(), &request(0, true, "a\u{7}b")).is_err());
        assert!(valid_message("two\nlines\tok").is_ok());
    }
}
