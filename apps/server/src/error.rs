use std::error::Error;
use std::fmt;

#[derive(Debug)]
pub(crate) enum Failure {
    Unauthorized,
    InvalidPassword,
    /// A Sam&Sain Cloud pass that is expired, used, changed, or not for this server or an account on it.
    CloudPassRefused,
    /// A project's link that was closed, or never was one (sharing.rs).
    LinkClosed,
    /// Too many people at once: worth trying again in a moment.
    Busy,
    PasswordBusy,
    /// Giving an account an editor seat would pass SAM_MAX_EDITORS: nothing was written.
    SeatLimit(String),
    /// A viewer seat was asked to hold something only an editor seat may hold (write rights, administrator): nothing was written.
    ViewerSeat(String),
    Forbidden,
    ProjectCheckerDisabled,
    /// The account's project profile lacks a privilege this route needs. `view_only` is true for a profile that can change nothing.
    PrivilegeRequired { profile: String, privilege: crate::authz::Privilege, view_only: bool },
    /// A command in the request writes data that a privilege the profile lacks governs (A5 fix round): the route
    /// itself was allowed. `because` finishes "...needs this because..." in plain words.
    CommandPrivilegeRequired { profile: String, privilege: crate::authz::Privilege, because: String },
    /// A request needs an access item the profile lacks (edit secure codes): nothing was written.
    AccessItemRequired { profile: String, item: sam_domain::privileges::AccessItem, because: String },
    /// A request writes a resource outside the grant's resource access roots: nothing was written.
    ResourceOutsideRoots { profile: String, resources: Vec<String> },
    /// A route with no entry in the authorization table (default deny).
    UnmappedRoute,
    EpsForbidden,
    AdminRequired,
    GlobalPrivilegeRequired(&'static str),
    JobConflict(i64),
    AccountConflict(i64),
    ProfileConflict(i64),
    CurrencyConflict(i64),
    CategoriesConflict(i64),
    FundingDictionaryConflict(i64),
    PreferencesConflict(i64),
    /// A person's own User Preferences moved.
    UserPreferencesConflict(i64),
    MailConflict(i64),
    EpsConflict(i64),
    /// The project is held exclusively by another account or is checked out (ADMINISTRATION-004/005): nothing was written.
    ProjectLocked(String),
    /// A project that was to be added has an ID the server already has: nothing was written.
    ProjectIdTaken(String),
    PreviewMismatch,
    /// The account has not acknowledged the consent notice in force (carries its version).
    ConsentRequired(i64),
    NotFound,
    Conflict(i64),
    GroupConflict { project: String, revision: i64 },
    Invalid(String),
    /// A layout request this account may not make (shared layouts, SAM-only).
    LayoutDenied(String),
    /// A layout changed or is gone since the request was written; carries its revision now.
    LayoutStale { current: i64, message: String },
    Internal(Box<dyn Error + Send + Sync>),
    Invariant(&'static str),
}

/// What somebody is told whose role was given in the Share window (sharing.rs): not the name of a profile they never saw, but
/// what they can do and who can change it.
fn shared_words(profile: &str, what: &str) -> Option<String> {
    match profile {
        "Editor, costs hidden" => Some(format!("You edit this project without seeing its costs, and without them you cannot {what}. Its owner can show them to you. Nothing was changed.")),
        "Viewer who comments" | "Viewer who comments, costs hidden" => Some("You can look at this project and comment on it, but not change it. Its owner can let you edit. Nothing was changed.".into()),
        "Viewer, costs hidden" => Some("You can look at this project, but not change it. Its owner can let you edit. Nothing was changed.".into()),
        _ => None,
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let shared = match self {
            Self::PrivilegeRequired { profile, privilege, .. } | Self::CommandPrivilegeRequired { profile, privilege, .. } => shared_words(profile, privilege.label()),
            Self::AccessItemRequired { profile, item, .. } => shared_words(profile, item.label()),
            _ => None,
        };
        if let Some(words) = shared { return formatter.write_str(&words); }
        match self {
            Self::Unauthorized => formatter.write_str("A valid SAM account token is required."),
            Self::InvalidPassword => formatter.write_str("The SAM username or password is incorrect."),
            Self::CloudPassRefused => formatter.write_str("This sign-in has expired or cannot be used on this server. Sign in again."),
            Self::LinkClosed => formatter.write_str("This link no longer works. Ask the person who sent it for a new one."),
            Self::ProjectIdTaken(id) => write!(formatter, "There is already a project with the ID {id} on this server. Choose another ID. Nothing was copied."),
            Self::Busy => formatter.write_str("SAM is busy with other people's requests. Wait a moment, then try again."),
            Self::PasswordBusy => formatter.write_str("SAM is processing password requests. Wait a moment and retry."),
            Self::ProjectCheckerDisabled => formatter.write_str("Project Checker is disabled on this shared server."),
            Self::Forbidden => formatter.write_str("This account has read-only access."),
            Self::PrivilegeRequired { profile, privilege, view_only: true } => write!(formatter,
                "This account has read-only access: its project profile {profile} does not include the privilege to {}.", privilege.label()),
            Self::PrivilegeRequired { profile, privilege, view_only: false } => write!(formatter,
                "This account's project profile {profile} does not include the privilege to {}. Ask a SAM administrator for a profile that does.", privilege.label()),
            Self::CommandPrivilegeRequired { profile, privilege, because } => write!(formatter,
                "This account's project profile {profile} does not include the privilege to {}, which this request needs because {because}. Nothing was changed. Ask a SAM administrator for a profile that does.", privilege.label()),
            Self::AccessItemRequired { profile, item, because } => write!(formatter,
                "This account's project profile {profile} does not include the privilege to {}, which this request needs because {because}. Nothing was changed. Ask a SAM administrator for a profile that does.", item.label()),
            Self::ResourceOutsideRoots { profile, resources } => write!(formatter,
                "This account's grant (profile {profile}) limits it to named resources, and this request writes {} outside them. Nothing was changed. Ask a SAM administrator to change the grant's resource access.", resources.join(", ")),
            Self::UnmappedRoute => formatter.write_str("This request has no privilege mapping on this server, so it is refused."),
            Self::JobConflict(revision) => write!(formatter, "The job is now at revision {revision}. Preview the change again before committing."),
            Self::AccountConflict(revision) => write!(formatter, "The account is now at revision {revision}. Preview the change again before committing."),
            Self::ProfileConflict(revision) => write!(formatter, "The profile is now at revision {revision}. Preview the change again before committing."),
            Self::UserPreferencesConflict(revision) => write!(formatter, "Your User Preferences are now at revision {revision}. Review them again before committing. Nothing was saved."),
            Self::PreferencesConflict(revision) => write!(formatter, "The Admin Preferences are now at revision {revision}. Review them again before committing."),
            Self::MailConflict(revision) => write!(formatter, "The E-Mail settings are now at revision {revision}. Review them again before saving."),
            Self::CurrencyConflict(revision) => write!(formatter, "The currency dictionary is now at revision {revision}. Review it again before committing."),
            Self::CategoriesConflict(revision) => write!(formatter, "The Admin Categories are now at revision {revision}. Review them again before committing."),
            Self::FundingDictionaryConflict(revision) => write!(formatter, "The funding source dictionary is now at revision {revision}. Review it again before committing."),
            Self::AdminRequired => formatter.write_str("This account is not a SAM administrator, so this was not done. Nothing was saved."),
            Self::GlobalPrivilegeRequired(label) => write!(formatter, "This action requires the global privilege {label}."),
            Self::EpsForbidden => formatter.write_str("This account has no EPS management grant for the namespace."),
            Self::EpsConflict(revision) => write!(formatter,
                "The EPS directory is now at revision {revision}. Reopen it before saving."),
            Self::ConsentRequired(version) => write!(formatter, "Consent notice version {version} must be acknowledged before this request. Read it at /api/v1/consent and acknowledge it."),
            Self::PreviewMismatch => formatter.write_str("The server result differs from the Preview (the project or the request changed since it, or the approval code belongs to another change). Nothing was saved. Refresh, review the change again and then commit."),
            Self::NotFound => formatter.write_str("The project does not exist or is inaccessible."),
            Self::Conflict(revision) => write!(
                formatter,
                "The project is now at revision {revision}. Reopen it before retrying the edit."
),
            Self::GroupConflict { project, revision } => write!(
                formatter,
                "Project {project} is now at revision {revision}. Reopen the group before scheduling again."
),
            // A lock refusal always says nothing was saved, whichever code path built the words.
            Self::ProjectLocked(message) if !message.contains("Nothing was") => write!(formatter, "{} Nothing was saved.", message.trim_end()),
            Self::SeatLimit(message) | Self::ViewerSeat(message) | Self::ProjectLocked(message) | Self::Invalid(message) | Self::LayoutDenied(message) | Self::LayoutStale { message, .. } => formatter.write_str(message),
            Self::Internal(error) => match database_words(error.as_ref()) {
                Some(words) => write!(formatter, "The database answered: {words}"),
                None => write!(formatter, "{error}"),
            },
            Self::Invariant(message) => formatter.write_str(message),
        }
    }
}

impl Failure {
    pub(crate) fn for_group_member(self, project: &str) -> Self {
        match self {
            Self::Conflict(revision) => Self::GroupConflict { project: project.into(), revision },
            error => error,
        }
    }

    pub(crate) fn internal(error: impl Error + Send + Sync + 'static) -> Self {
        Self::Internal(Box::new(error))
    }
}

/// An error and everything it came from.
fn chain<'a>(error: &'a (dyn Error + 'static)) -> impl Iterator<Item = &'a (dyn Error + 'static)> {
    std::iter::successors(Some(error), |&e| e.source())
}

/// PostgreSQL's own words: tokio_postgres prints only "db error" for them.
fn database_words(error: &(dyn Error + 'static)) -> Option<String> {
    chain(error).find_map(|e| e.downcast_ref::<tokio_postgres::error::DbError>()).map(|e| e.message().to_owned())
}

impl Failure {
    /// The database is not there yet: nothing listens, or PostgreSQL is starting or stopping (it says
    /// so, or closes the connection). A wrong password or a missing
    /// database is not that.
    pub(crate) fn database_not_up(&self) -> bool {
        use tokio_postgres::error::{DbError, SqlState};
        let Self::Internal(error) = self else { return false };
        chain(error.as_ref()).any(|e| {
            e.downcast_ref::<DbError>().is_some_and(|e| [&SqlState::CANNOT_CONNECT_NOW, &SqlState::ADMIN_SHUTDOWN, &SqlState::CRASH_SHUTDOWN].contains(&e.code()))
                || e.downcast_ref::<std::io::Error>().is_some_and(|e| {
                    use std::io::ErrorKind::*;
                    matches!(e.kind(), ConnectionRefused | ConnectionReset | ConnectionAborted | BrokenPipe | UnexpectedEof | NotFound)
                })
                || e.downcast_ref::<tokio_postgres::Error>().is_some_and(tokio_postgres::Error::is_closed)
        })
    }
}

impl From<tokio_postgres::Error> for Failure {
    fn from(error: tokio_postgres::Error) -> Self {
        Self::internal(error)
    }
}

impl From<deadpool_postgres::PoolError> for Failure {
    fn from(error: deadpool_postgres::PoolError) -> Self {
        // Every connection to the database was in use for five seconds: many people at once, not a fault (24 Dec 2026, 250 people).
        if matches!(error, deadpool_postgres::PoolError::Timeout(_)) { return Self::Busy; }
        Self::internal(error)
    }
}

impl From<serde_json::Error> for Failure {
    fn from(error: serde_json::Error) -> Self {
        Self::internal(error)
    }
}

#[cfg(test)]
mod round7_words_tests {
    use super::Failure;

    #[test]
    fn a_full_database_pool_is_busy_not_broken() {
        let waited = deadpool_postgres::PoolError::Timeout(deadpool_postgres::TimeoutType::Wait);
        assert!(matches!(Failure::from(waited), Failure::Busy));
        assert!(matches!(Failure::from(deadpool_postgres::PoolError::Closed), Failure::Internal(_)));
    }

    /// Round 7 (X-C): every lock and administrator refusal says nothing was saved, once, and a person's own preferences
    /// are not called Admin Preferences.
    #[test]
    fn lock_and_administrator_refusals_say_nothing_was_saved() {
        let locked = Failure::ProjectLocked("The project is checked out by ivan.".into()).to_string();
        assert!(locked.ends_with("Nothing was saved."), "{locked}");
        let said = Failure::ProjectLocked("Held by ivan. Nothing was saved.".into()).to_string();
        assert_eq!(said.matches("Nothing was saved").count(), 1, "{said}");
        assert!(Failure::AdminRequired.to_string().contains("Nothing was saved"));
        assert!(!Failure::UserPreferencesConflict(2).to_string().contains("Admin"));
    }
}
