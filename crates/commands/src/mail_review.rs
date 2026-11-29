//! Reviewed E-Mail settings (Admin > E-Mail Settings, shared server only). The server saves the settings in one
//! request with a revision check; this module gives the same save a Preview and Commit, computed on the client from
//! the settings the server holds now. The Preview names every changed setting in plain words and binds the change
//! (a password's value is never part of it, only whether one is set, replaced or cleared) to the settings it was
//! reviewed against. A Commit recomputes the Preview from a fresh read and refuses to send if it differs.
use crate::lan::PreviewCommit;
use sam_domain::mail_settings::{Change, Mail, PasswordChange};
use serde::{Deserialize, Serialize};

pub type Request = Change;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Preview {
    pub before: Mail,
    pub after: Mail,
    pub lines: Vec<String>,
    pub preview_sha256: String,
}

/// Bind the change and the exact settings it was reviewed against. The password value is left out on purpose.
pub fn identity(change: &Change, before: &Mail) -> Result<String, String> {
    let password = match &change.password {
        PasswordChange::Keep => "keep",
        PasswordChange::Clear => "clear",
        PasswordChange::Set { .. } => "set",
    };
    let mut input = serde_json::to_value(("sam-mail-preview-v1", before, change.expected_revision, &change.settings, password))
.map_err(|e| e.to_string())?;
    input.sort_all_objects();
    Ok(sam_domain::sha256(&serde_json::to_vec(&input).map_err(|e| e.to_string())?))
}

/// Review a change against the settings the server holds now (nothing is saved).
pub fn preview_against(before: &Mail, change: &Change) -> Result<Preview, String> {
    if change.expected_revision != before.revision {
        return Err(format!(
            "The E-Mail settings are at revision {} but the change was written for revision {}. Read them again and rewrite the change.",
            before.revision, change.expected_revision
));
    }
    let (after, lines) = before.apply(change)?;
    let preview_sha256 = identity(change, before)?;
    Ok(Preview { before: before.clone(), after, lines, preview_sha256 })
}

/// True when the approved Preview still holds for the settings read just now.
pub fn check_commit(before: &Mail, commit: &PreviewCommit<Change>) -> Result<(), String> {
    let current = preview_against(before, &commit.request)?;
    if current.preview_sha256 != commit.preview_sha256 {
        return Err("The E-Mail settings changed since this Preview. Review the change again. Nothing was saved.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::mail_settings::{Protocol, Security, Settings};

    fn smtp() -> Settings {
        Settings { protocol: Protocol::Smtp, sender: "planner@example.invalid".into(), smtp_host: "mail.example.invalid".into(),
            port: 587, security: Security::StartTls, username: String::new() }
    }

    #[test]
    fn preview_binds_the_settings_and_never_the_password_value() {
        let before = Mail::default();
        let change = Change { expected_revision: 0, settings: smtp(), password: PasswordChange::Keep };
        let preview = preview_against(&before, &change).unwrap();
        assert_eq!(preview.after.revision, 1);
        check_commit(&before, &PreviewCommit { request: change.clone(), preview_sha256: preview.preview_sha256.clone() }).unwrap();
        let moved = Mail { revision: 1, ..before.clone() };
        assert!(preview_against(&moved, &change).is_err());
        let with_user = Settings { username: "planner".into(), ..smtp() };
        let a = Change { expected_revision: 0, settings: with_user.clone(), password: PasswordChange::Set { value: "pw-Zq7-first".into() } };
        let b = Change { expected_revision: 0, settings: with_user, password: PasswordChange::Set { value: "pw-Zq7-second".into() } };
        let (pa, pb) = (preview_against(&before, &a).unwrap(), preview_against(&before, &b).unwrap());
        assert_eq!(pa.preview_sha256, pb.preview_sha256);
        assert!(!serde_json::to_string(&pa).unwrap().contains("pw-Zq7"));
    }

    #[test]
    fn a_wrong_fingerprint_is_refused() {
        let before = Mail::default();
        let change = Change { expected_revision: 0, settings: smtp(), password: PasswordChange::Keep };
        let refused = check_commit(&before, &PreviewCommit { request: change, preview_sha256: "0".repeat(64) });
        assert!(refused.unwrap_err().contains("Nothing was saved"));
    }
}
