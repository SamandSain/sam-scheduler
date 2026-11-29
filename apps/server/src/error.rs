use std::error::Error;
use std::fmt;

#[derive(Debug)]
pub(crate) enum Failure {
    Unauthorized,
    InvalidPassword,
    PasswordBusy,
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
    MailConflict(i64),
    EpsConflict(i64),
    /// The project is held exclusively by another account or is checked out (ADMINISTRATION-004/005): nothing was written.
    ProjectLocked(String),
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

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unauthorized => formatter.write_str("A valid SAM account token is required."),
            Self::InvalidPassword => formatter.write_str("The SAM username or password is incorrect."),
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
            Self::PreferencesConflict(revision) => write!(formatter, "The Admin Preferences are now at revision {revision}. Review them again before committing."),
            Self::MailConflict(revision) => write!(formatter, "The E-Mail settings are now at revision {revision}. Review them again before saving."),
            Self::CurrencyConflict(revision) => write!(formatter, "The currency dictionary is now at revision {revision}. Review it again before committing."),
            Self::CategoriesConflict(revision) => write!(formatter, "The Admin Categories are now at revision {revision}. Review them again before committing."),
            Self::FundingDictionaryConflict(revision) => write!(formatter, "The funding source dictionary is now at revision {revision}. Review it again before committing."),
            Self::AdminRequired => formatter.write_str("This account is not a SAM administrator."),
            Self::GlobalPrivilegeRequired(label) => write!(formatter, "This action requires the global privilege {label}."),
            Self::EpsForbidden => formatter.write_str("This account has no EPS management grant for the namespace."),
            Self::EpsConflict(revision) => write!(formatter,
                "The EPS directory is now at revision {revision}. Reopen it before saving."),
            Self::ConsentRequired(version) => write!(formatter, "Consent notice version {version} must be acknowledged before this request. Read it at /api/v1/consent and acknowledge it."),
            Self::PreviewMismatch => formatter.write_str("The server result differs from the Preview. Refresh, review the change again and then commit."),
            Self::NotFound => formatter.write_str("The project does not exist or is inaccessible."),
            Self::Conflict(revision) => write!(
                formatter,
                "The project is now at revision {revision}. Reopen it before retrying the edit."
),
            Self::GroupConflict { project, revision } => write!(
                formatter,
                "Project {project} is now at revision {revision}. Reopen the group before scheduling again."
),
            Self::ProjectLocked(message) | Self::Invalid(message) | Self::LayoutDenied(message) | Self::LayoutStale { message, .. } => formatter.write_str(message),
            Self::Internal(error) => write!(formatter, "{error}"),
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

impl From<tokio_postgres::Error> for Failure {
    fn from(error: tokio_postgres::Error) -> Self {
        Self::internal(error)
    }
}

impl From<deadpool_postgres::PoolError> for Failure {
    fn from(error: deadpool_postgres::PoolError) -> Self {
        Self::internal(error)
    }
}

impl From<serde_json::Error> for Failure {
    fn from(error: serde_json::Error) -> Self {
        Self::internal(error)
    }
}
