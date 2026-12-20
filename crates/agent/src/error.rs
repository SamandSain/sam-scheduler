//! Stable machine error codes and the JSON error body.
//!
//! The shared server's codes (apps/server/src/api.rs, `Failure::into_response`) keep their exact names, so an agent
//! handles one list whether it works on a local workspace or on the shared server. The agent's own codes cover what
//! only a local call or the registry can refuse. Every code belongs to one class, and the class gives the command
//! line's exit code.
use serde_json::{Value, json};

/// One stable error code. `as_str` is the wire name; it never changes once released (`sam.agent.v1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Code {
    // The shared server's codes, unchanged.
    Unauthorized,
    InvalidPassword,
    PasswordBusy,
    ProjectCheckerDisabled,
    ReadOnly,
    PrivilegeRequired,
    ResourceAccess,
    RouteNotMapped,
    EpsManagementRequired,
    RevisionConflict,
    AccountRevisionConflict,
    ProfileRevisionConflict,
    PreferencesRevisionConflict,
    MailRevisionConflict,
    CurrencyRevisionConflict,
    CategoriesRevisionConflict,
    FundingDictionaryRevisionConflict,
    EpsRevisionConflict,
    LayoutRevisionConflict,
    ProjectLocked,
    AdministratorRequired,
    GlobalPrivilegeRequired,
    PreviewMismatch,
    ConsentRequired,
    ProjectNotFound,
    InvalidEdit,
    ServerError,
    RequestTooLarge,
    RequestBodyBusy,
    RequestBodyTimeout,
    // The agent's own codes.
    InvalidRequest,
    UnknownOperation,
    NotAllowed,
    NotSupported,
    NotFound,
    NoChange,
    FileExists,
    SignInRequired,
    ServerUnavailable,
    OutcomeUnknown,
    IoError,
    Internal,
}

/// What kind of failure a code is. The command line's exit code is the class's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// The request is wrong or the change is refused by the rules (fix the request).
    Invalid,
    /// The project or record does not exist.
    NotFound,
    /// Something changed in between, or someone holds the project (read again, Preview again).
    Conflict,
    /// Not allowed for this person, this agent scope or this target.
    Refused,
    /// The operation failed or its outcome is unknown (check before trying again).
    Failed,
}

impl Class {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Invalid => "invalid",
            Self::NotFound => "not_found",
            Self::Conflict => "conflict",
            Self::Refused => "refused",
            Self::Failed => "failed",
        }
    }
    /// `sam-scheduler call` exits with this code (0 is success).
    pub const fn exit_code(self) -> u8 {
        match self {
            Self::Invalid => 2,
            Self::NotFound => 3,
            Self::Conflict => 4,
            Self::Refused => 5,
            Self::Failed => 6,
        }
    }
    pub const ALL: [Class; 5] = [Self::Invalid, Self::NotFound, Self::Conflict, Self::Refused, Self::Failed];
}

impl Code {
    pub const ALL: [Code; 42] = [
        Self::Unauthorized, Self::InvalidPassword, Self::PasswordBusy, Self::ProjectCheckerDisabled, Self::ReadOnly,
        Self::PrivilegeRequired, Self::ResourceAccess, Self::RouteNotMapped, Self::EpsManagementRequired,
        Self::RevisionConflict, Self::AccountRevisionConflict, Self::ProfileRevisionConflict,
        Self::PreferencesRevisionConflict, Self::MailRevisionConflict, Self::CurrencyRevisionConflict,
        Self::CategoriesRevisionConflict, Self::FundingDictionaryRevisionConflict, Self::EpsRevisionConflict,
        Self::LayoutRevisionConflict, Self::ProjectLocked, Self::AdministratorRequired, Self::GlobalPrivilegeRequired,
        Self::PreviewMismatch, Self::ConsentRequired, Self::ProjectNotFound, Self::InvalidEdit, Self::ServerError,
        Self::RequestTooLarge, Self::RequestBodyBusy, Self::RequestBodyTimeout,
        Self::InvalidRequest, Self::UnknownOperation, Self::NotAllowed, Self::NotSupported, Self::NotFound,
        Self::NoChange, Self::FileExists, Self::SignInRequired, Self::ServerUnavailable, Self::OutcomeUnknown,
        Self::IoError, Self::Internal,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unauthorized => "unauthorized",
            Self::InvalidPassword => "invalid_password",
            Self::PasswordBusy => "password_busy",
            Self::ProjectCheckerDisabled => "project_checker_disabled",
            Self::ReadOnly => "read_only",
            Self::PrivilegeRequired => "privilege_required",
            Self::ResourceAccess => "resource_access",
            Self::RouteNotMapped => "route_not_mapped",
            Self::EpsManagementRequired => "eps_management_required",
            Self::RevisionConflict => "revision_conflict",
            Self::AccountRevisionConflict => "account_revision_conflict",
            Self::ProfileRevisionConflict => "profile_revision_conflict",
            Self::PreferencesRevisionConflict => "preferences_revision_conflict",
            Self::MailRevisionConflict => "mail_revision_conflict",
            Self::CurrencyRevisionConflict => "currency_revision_conflict",
            Self::CategoriesRevisionConflict => "categories_revision_conflict",
            Self::FundingDictionaryRevisionConflict => "funding_dictionary_revision_conflict",
            Self::EpsRevisionConflict => "eps_revision_conflict",
            Self::LayoutRevisionConflict => "layout_revision_conflict",
            Self::ProjectLocked => "project_locked",
            Self::AdministratorRequired => "administrator_required",
            Self::GlobalPrivilegeRequired => "global_privilege_required",
            Self::PreviewMismatch => "preview_mismatch",
            Self::ConsentRequired => "consent_required",
            Self::ProjectNotFound => "project_not_found",
            Self::InvalidEdit => "invalid_edit",
            Self::ServerError => "server_error",
            Self::RequestTooLarge => "request_too_large",
            Self::RequestBodyBusy => "request_body_busy",
            Self::RequestBodyTimeout => "request_body_timeout",
            Self::InvalidRequest => "invalid_request",
            Self::UnknownOperation => "unknown_operation",
            Self::NotAllowed => "not_allowed",
            Self::NotSupported => "not_supported",
            Self::NotFound => "not_found",
            Self::NoChange => "no_change",
            Self::FileExists => "file_exists",
            Self::SignInRequired => "sign_in_required",
            Self::ServerUnavailable => "server_unavailable",
            Self::OutcomeUnknown => "outcome_unknown",
            Self::IoError => "io_error",
            Self::Internal => "internal",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|code| code.as_str() == name)
    }

    /// True for the codes the shared server itself sends.
    pub const fn is_server_code(self) -> bool {
        !matches!(self, Self::InvalidRequest | Self::UnknownOperation | Self::NotAllowed | Self::NotSupported
            | Self::NotFound | Self::NoChange | Self::FileExists | Self::SignInRequired | Self::ServerUnavailable
            | Self::OutcomeUnknown | Self::IoError | Self::Internal)
    }

    pub const fn class(self) -> Class {
        match self {
            Self::InvalidRequest | Self::UnknownOperation | Self::InvalidEdit | Self::NoChange | Self::FileExists
            | Self::RequestTooLarge => Class::Invalid,
            Self::ProjectNotFound | Self::NotFound => Class::NotFound,
            Self::RevisionConflict | Self::AccountRevisionConflict | Self::ProfileRevisionConflict
            | Self::PreferencesRevisionConflict | Self::MailRevisionConflict | Self::CurrencyRevisionConflict
            | Self::CategoriesRevisionConflict | Self::FundingDictionaryRevisionConflict | Self::EpsRevisionConflict
            | Self::LayoutRevisionConflict | Self::PreviewMismatch | Self::ProjectLocked | Self::PasswordBusy
            | Self::RequestBodyBusy => Class::Conflict,
            Self::Unauthorized | Self::InvalidPassword | Self::ProjectCheckerDisabled | Self::ReadOnly
            | Self::PrivilegeRequired | Self::ResourceAccess | Self::RouteNotMapped | Self::EpsManagementRequired
            | Self::AdministratorRequired | Self::GlobalPrivilegeRequired | Self::ConsentRequired | Self::NotAllowed
            | Self::NotSupported | Self::SignInRequired => Class::Refused,
            Self::ServerError | Self::RequestBodyTimeout | Self::ServerUnavailable | Self::OutcomeUnknown
            | Self::IoError | Self::Internal => Class::Failed,
        }
    }

    /// One plain line on what the code means and what to do next (`help --json`).
    pub const fn meaning(self) -> &'static str {
        match self {
            Self::Unauthorized => "The saved sign-in was refused or has ended. The person signs in again in a console.",
            Self::InvalidPassword => "The server refused a password. Agents never send passwords; the person signs in in a console.",
            Self::PasswordBusy => "The server is busy with sign-ins. Try again shortly.",
            Self::ProjectCheckerDisabled => "The Project Checker is turned off on this server.",
            Self::ReadOnly => "Nothing can be changed here: the agent scope or the account is read-only.",
            Self::PrivilegeRequired => "The signed-in account's profile lacks a privilege this change needs.",
            Self::ResourceAccess => "The change touches a resource outside the account's resource access.",
            Self::RouteNotMapped => "The server has no authorization entry for this request.",
            Self::EpsManagementRequired => "The change needs EPS management rights.",
            Self::RevisionConflict => "The project moved to another revision (current_revision). Read it again and Preview again.",
            Self::AccountRevisionConflict | Self::ProfileRevisionConflict | Self::PreferencesRevisionConflict
            | Self::MailRevisionConflict | Self::CurrencyRevisionConflict | Self::CategoriesRevisionConflict
            | Self::FundingDictionaryRevisionConflict | Self::EpsRevisionConflict | Self::LayoutRevisionConflict =>
                "A shared record moved to another revision (current_revision). Read it again and Preview again.",
            Self::ProjectLocked => "Someone else holds the project exclusively or has it checked out. Nothing was written.",
            Self::AdministratorRequired => "Only an administrator can do this; agents do no administration.",
            Self::GlobalPrivilegeRequired => "The account lacks a global privilege this needs.",
            Self::PreviewMismatch => "The fingerprint or the change lines differ from a fresh Preview. Preview again.",
            Self::ConsentRequired => "The person must accept the server's consent notice first.",
            Self::ProjectNotFound => "No such project in this workspace or on this server.",
            Self::InvalidEdit => "SAM's rules refused the change; the message says why. Nothing was written.",
            Self::ServerError => "The server failed. Check whether a commit was stored before trying again.",
            Self::RequestTooLarge => "The request is too large. Split the change.",
            Self::RequestBodyBusy => "The server is busy with uploads. Try again shortly.",
            Self::RequestBodyTimeout => "The request body did not arrive in time. Try again.",
            Self::InvalidRequest => "The request does not match the operation's schema or rules.",
            Self::UnknownOperation => "No operation of that name. `sam-scheduler help --json` lists them.",
            Self::NotAllowed => "Outside this agent's scope (the configured scope or the registered folders and servers).",
            Self::NotSupported => "This operation does not serve that target (local workspace or shared server).",
            Self::NotFound => "A named record (activity, file, preview) does not exist.",
            Self::NoChange => "The change makes no difference to the project.",
            Self::FileExists => "The output file already exists. Outputs are create-only; choose a new name.",
            Self::SignInRequired => "No saved sign-in for this server. The person runs `sam-scheduler lan sign-in ORIGIN USERNAME` once in a console.",
            Self::ServerUnavailable => "The server could not be reached. Nothing was sent.",
            Self::OutcomeUnknown => "The request may have reached the server but no answer came back. Read the project before trying again.",
            Self::IoError => "A file or workspace could not be read or written.",
            Self::Internal => "SAM failed unexpectedly.",
        }
    }
}

/// An error an operation returns: a stable code, a plain message, and for conflicts the revision now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentError {
    pub code: Code,
    pub message: String,
    pub current_revision: Option<i64>,
    pub project_id: Option<String>,
}

/// r19-cli: the command layer words some refusals with its own terms ("retained source", "source-backed"). Every message an
/// agent or the command line shows goes through here, so each says it in the planner's words: a project imported from a
/// file, or made in SAM.
pub fn plain_words(message: &str) -> String {
    let mut text = sam_domain::file_messages::library_words(message);
    for (from, to) in [
        ("; retained source schedule stays unchanged", ". The imported file is unchanged"),
        ("; retained source stays unchanged", ". The imported file is unchanged"),
        ("on a source-backed project is unavailable", "is not available on a project imported from a file"),
        ("accept local documents only", "work only on a project made in SAM"),
        ("accepts local documents only", "works only on a project made in SAM"),
        ("accept native SAM documents only", "work only on a project made in SAM"),
        ("require native SAM documents", "need a project made in SAM"),
        ("requires native SAM documents", "needs a project made in SAM"),
        ("source-backed", "imported"),
        ("retained source file", "imported file"),
        ("retained source", "imported file"),
    ] {
        text = text.replace(from, to);
    }
    text
}

impl AgentError {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self { code, message: plain_words(&message.into()), current_revision: None, project_id: None }
    }
    pub fn with_revision(mut self, revision: i64) -> Self {
        self.current_revision = Some(revision);
        self
    }
    pub fn with_project(mut self, project: impl Into<String>) -> Self {
        self.project_id = Some(project.into());
        self
    }
    pub fn class(&self) -> Class {
        self.code.class()
    }
    pub fn exit_code(&self) -> u8 {
        self.code.class().exit_code()
    }
    /// The JSON error body: the server's field names (`error` is the code in the server's own body; here it is
    /// `code`, with `class` beside it).
    pub fn to_json(&self) -> Value {
        let mut body = json!({
            "code": self.code.as_str(),
            "class": self.code.class().as_str(),
            "message": self.message,
        });
        if let Some(revision) = self.current_revision {
            body["current_revision"] = revision.into();
        }
        if let Some(project) = &self.project_id {
            body["project_id"] = project.clone().into();
        }
        body
    }

    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::new(Code::InvalidRequest, message)
    }

    /// An error from the reviewed command layer while staging or applying a change.
    pub(crate) fn from_command(message: String) -> Self {
        let code = if message.contains("makes no difference") {
            Code::NoChange
        } else if is_lock_refusal(&message) {
            Code::ProjectLocked
        } else if message.contains("Save conflict") {
            Code::RevisionConflict
        } else if message.contains("differs from the Preview") || message.contains("changed since preview")
            || message.contains("changed after Preview") {
            Code::PreviewMismatch
        } else {
            Code::InvalidEdit
        };
        Self::new(code, message)
    }

    /// An error from the workspace (opening, reading or saving).
    pub(crate) fn from_storage(message: String) -> Self {
        let code = if is_lock_refusal(&message) {
            Code::ProjectLocked
        } else if message.contains("Save conflict") {
            Code::RevisionConflict
        } else {
            Code::IoError
        };
        Self::new(code, message)
    }

    /// A refusal from the shared server, with the server's own code when it sent one.
    pub(crate) fn from_server(error: &sam_lan_client::RequestError) -> Self {
        let text = error.to_string();
        let (code, message) = match server_code(&text) {
            Some((name, message)) => (Code::from_name(name).unwrap_or_else(|| by_status(error.status)), message.to_owned()),
            None => match error.status {
                None if text.contains("may have reached the server") => (Code::OutcomeUnknown, text.clone()),
                None => (Code::ServerUnavailable, text.clone()),
                status => (by_status(status), text.clone()),
            },
        };
        let mut agent = Self::new(code, message);
        agent.current_revision = error.current_revision;
        agent
    }

    /// The saved sign-in is missing or unreadable.
    pub(crate) fn sign_in(origin: &str, detail: String) -> Self {
        Self::new(Code::SignInRequired, format!(
            "No saved sign-in for {origin}. The person signs in once in a console: sam-scheduler lan sign-in {origin} USERNAME. \
             Agents use only that saved, encrypted session; no password or token goes in a request. ({detail})"
))
    }
}

impl From<AgentError> for String {
    fn from(error: AgentError) -> Self {
        format!("{} ({})", error.message, error.code.as_str())
    }
}

fn is_lock_refusal(message: &str) -> bool {
    message.contains("is open exclusively by") || message.contains("is checked out by")
}

/// The code and message of a server refusal as the client words it: "SAM LAN 409 revision_conflict. Message...".
fn server_code(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix("SAM LAN ")?;
    let (_status, rest) = rest.split_once(' ')?;
    let (code, message) = rest.split_once('.')?;
    if code.is_empty() || !code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
        return None;
    }
    Some((code, message.trim_start()))
}

fn by_status(status: Option<u16>) -> Code {
    match status {
        Some(401) => Code::Unauthorized,
        Some(403) => Code::PrivilegeRequired,
        Some(404) => Code::ProjectNotFound,
        Some(409) => Code::RevisionConflict,
        Some(413) => Code::RequestTooLarge,
        Some(422) => Code::InvalidEdit,
        Some(423) => Code::ProjectLocked,
        None => Code::ServerUnavailable,
        Some(_) => Code::ServerError,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_refusals_keep_the_server_code() {
        let error = sam_lan_client::RequestError::new(Some(409), Some(12), "SAM LAN 409 revision_conflict. Project P changed. Current revision 12.");
        let agent = AgentError::from_server(&error);
        assert_eq!(agent.code, Code::RevisionConflict);
        assert_eq!(agent.current_revision, Some(12));
        assert!(agent.message.starts_with("Project P changed"));
        let error = sam_lan_client::RequestError::new(Some(423), None, "SAM LAN 423 project_locked. Held by B.");
        assert_eq!(AgentError::from_server(&error).code, Code::ProjectLocked);
        let error = sam_lan_client::RequestError::new(None, None, "Connect to SAM LAN: timed out The request may have reached the server.");
        assert_eq!(AgentError::from_server(&error).code, Code::OutcomeUnknown);
    }

    #[test]
    fn every_code_has_one_name_and_a_class() {
        let mut names: Vec<_> = Code::ALL.iter().map(|code| code.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Code::ALL.len());
        for code in Code::ALL {
            assert_eq!(Code::from_name(code.as_str()), Some(code));
            assert!(!code.meaning().is_empty());
            assert!((2..=6).contains(&code.class().exit_code()));
        }
    }
}
