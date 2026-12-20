//! The only file that names the browser's server client. Everything else in
//! this crate works with the plain types below, so a change in the client reaches one file.
//!
//! The calls follow the client's list: `new(origin)`, `sign_in(account, password)`, `projects`, `open_project(id)`
//! (persisted state, revision, role), `layouts(id)`, `preferences` and `sign_out`.
use sam_domain::{layouts::ActivityLayout, user_preferences::Settings, workspace::ProjectState};
use sam_lan_client::{RequestError, Role, web::WebClient};
use std::{cell::RefCell, rc::Rc};

/// What went wrong, in the person's words, and how the window should react.
#[derive(Clone, Debug)]
pub struct Fail {
    pub kind: FailKind,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailKind {
    /// The sign-in is no longer good: ask for the password again.
    SessionEnded,
    /// The server understood and said no (wrong password, no access, a limit).
    Refused,
    /// The server could not be reached.
    Unreachable,
    Other,
}

impl Fail {
    fn new(kind: FailKind, text: impl Into<String>) -> Self {
        Self { kind, text: text.into() }
    }

    pub fn from_error(error: RequestError) -> Self {
        match error.status {
            Some(401) => Self::new(FailKind::SessionEnded, "Your sign-in has ended. Sign in again."),
            Some(403) => Self::new(FailKind::Refused, format!("The server refused this: {error}")),
            Some(_) => Self::new(FailKind::Other, error.to_string()),
            None => Self::new(FailKind::Unreachable, format!("Could not reach the SAM server. Check the connection and try again. ({error})")),
        }
    }

    /// A refusal at the sign-in itself is a wrong name or password, not an ended session.
    fn at_sign_in(error: RequestError) -> Self {
        match error.status {
            Some(401 | 403) => Self::new(FailKind::Refused, "The account name or password was not accepted."),
            _ => Self::from_error(error),
        }
    }
}

/// One project the account may open.
#[derive(Clone, Debug)]
pub struct ProjectChoice {
    pub id: String,
    pub name: String,
}

/// A layout the server holds for this account (all users' or handed to it), by name.
#[derive(Clone, Debug)]
pub struct NamedLayout {
    pub name: String,
    pub layout: ActivityLayout,
}

/// A project as the server saved it, with the account's role on it.
pub struct Opened {
    pub state: ProjectState,
    pub revision: i64,
    pub role: Option<Role>,
}

/// The client sits in a shared cell. No borrow is ever held across an `.await`: each call works on a clone (the HTTP
/// client inside is shared and the token is a short string), and the calls that change the sign-in store the clone back.
#[derive(Clone)]
pub struct Api {
    client: Rc<RefCell<WebClient>>,
}

impl Api {
    /// A client for the server at the page's own address.
    pub async fn connect(origin: &str) -> Result<Self, Fail> {
        Ok(Self { client: Rc::new(RefCell::new(WebClient::new(origin))) })
    }

    fn current(&self) -> WebClient {
        self.client.borrow().clone()
    }

    pub async fn sign_in(&self, account: &str, password: &str) -> Result<(), Fail> {
        let mut client = self.current();
        client.sign_in(account, password).await.map_err(Fail::at_sign_in)?;
        *self.client.borrow_mut() = client;
        Ok(())
    }

    pub async fn sign_out(&self) {
        // The window is already back at the sign-in; a refusal here changes nothing the person can act on.
        let mut client = self.current();
        client.sign_out().await;
        *self.client.borrow_mut() = client;
    }

    pub async fn projects(&self) -> Result<Vec<ProjectChoice>, Fail> {
        let projects = self.current().projects().await.map_err(Fail::from_error)?;
        Ok(projects.into_iter().map(|project| ProjectChoice { id: project.id, name: project.name }).collect())
    }

    pub async fn open_project(&self, id: &str) -> Result<Opened, Fail> {
        let opened = self.current().open_project(id).await.map_err(Fail::from_error)?;
        let role = opened.role;
        let (state, revision) = opened.into_persisted().map_err(Fail::from_error)?;
        Ok(Opened { state, revision, role })
    }

    /// The layouts the server offers this account for the project. A server that cannot say gives none: the project's own
    /// layouts are still there.
    pub async fn layouts(&self, id: &str) -> Vec<NamedLayout> {
        match self.current().layouts(id).await {
            Ok(layouts) => layouts.into_iter().map(|entry| NamedLayout { name: entry.name, layout: entry.layout }).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// The account's own display choices (date format, units). Without them SAM's defaults are used.
    pub async fn preferences(&self) -> Option<Settings> {
        self.current().preferences().await.ok().map(|preferences| preferences.settings)
    }
}
