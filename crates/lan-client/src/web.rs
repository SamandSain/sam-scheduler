//! SAM's client for the browser (wasm32 only). There is ONE client, `Client` in `lib.rs`, whose methods are `async` on
//! this target (the same source is blocking elsewhere). This file holds what is the browser's alone: the sign-in that
//! keeps the token in memory (`Client::from_env`, `Client::sign_in`, `Client::sign_in_ldap`, `Client::sign_out`, the
//! desktop's names and argument lists) and `WebClient`, a thin wrapper over `Client` that the viewer uses.
//!
//! The page and the server share one address, so a `WebClient` is made from the page's own origin
//! (`window.location.origin`) and sends every request to it with the browser's `fetch`. The request addresses, the size
//! limit, the sign-in answers, the project read (role, access, baseline match, deferred large text) and the error
//! sentences are the same functions the blocking client uses (`project_url_at`, `request_too_large`,
//! `visible_from_response`, `error_for_failure` in `lib.rs`), so the two clients cannot drift apart.
//!
//! The API, as the viewer uses it (all `async`, none blocks; the token lives in memory only and is sent as a bearer token):
//!
//! - `WebClient::new(origin: &str) -> WebClient`: `origin` is the page's own address, for example `https://acme.example`.
//!   A bad origin does not fail here; every call then answers with the error "Invalid SAM server URL".
//! - `sign_in(&mut self, account: &str, password: &str) -> Result<SignedIn, WebError>`: `POST /api/v1/session/login`.
//! - `projects(&self) -> Result<Vec<CatalogProject>, WebError>`: the projects this account can open
//!   (`catalog` gives the whole `ProjectCatalog`, with the EPS nodes).
//! - `open_project(&self, project_id: &str) -> Result<OpenedProject, WebError>`: the read the desktop's
//!   `open_visible_deferred` gives. `OpenedProject::into_persisted` returns `(ProjectState, revision)` for
//!   `Session::from_persisted_state(state, revision)`; `role` is the account's role on this project.
//! - `layouts(&self, project_id: &str) -> Result<Vec<shared_layouts::Record>, WebError>`: the layouts this account can see
//!   (`layout_listing` also gives the account's role and the project id).
//! - `preferences(&self) -> Result<Preferences, WebError>`: this account's saved preferences.
//! - `sign_out(&mut self)`: ends the session on the server (a failure is ignored) and forgets the token.
use super::{Client, OpenedVisibleProject, RequestError, Role, server_origin};
use reqwest::Url;
use sam_commands::lan::{CatalogProject, ProjectCatalog, ProjectRead};
use sam_commands::shared_layouts::{Listing, Record};
use sam_domain::{user_preferences::Preferences, workspace::ProjectState};
use serde::{Deserialize, Serialize, de::{DeserializeOwned, IgnoredAny}};
use std::{collections::BTreeMap, sync::Mutex};

/// What every call can fail with: the same error the blocking client has (its `status` is the HTTP status when the server
/// answered, `None` when it did not; `Display` is the sentence to show). Status 401 means the sign-in ended.
pub type WebError = RequestError;

/// The sign-ins this page holds: server address to account token. Memory only; a reload signs in again.
static SESSIONS: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

fn remember(origin: &Url, token: Option<&str>) {
    if let Ok(mut sessions) = SESSIONS.lock() {
        match token {
            Some(token) => { sessions.insert(origin.as_str().to_owned(), token.to_owned()); }
            None => { sessions.remove(origin.as_str()); }
        }
    }
}

fn remembered(origin: &Url) -> Option<String> {
    SESSIONS.lock().ok()?.get(origin.as_str()).cloned()
}

#[derive(Serialize)]
struct Login<'a> {
    username: &'a str,
    password: &'a str,
}

#[derive(Deserialize)]
struct Session {
    token: String,
    account_id: String,
    #[serde(default)]
    project: Option<String>,
}

#[derive(Deserialize)]
struct Refusal {
    message: String,
}

impl Client {
    /// A client for the server at `origin` that has not signed in (it sends no token): for `sign_in` and the calls that
    /// need none.
    pub fn unsigned(origin: &str) -> Result<Client, String> {
        Ok(Client { http: reqwest::Client::new(), origin: server_origin(origin)?, token: String::new() })
    }

    /// The desktop's constructor: the client for `origin` with the token this page holds for it (kept by `sign_in`).
    pub fn from_env(origin: &str) -> Result<Client, String> {
        let url = server_origin(origin)?;
        let token = remembered(&url).ok_or("Sign in with Sam&Sain.")?;
        Client::with_token(url.as_str(), &token)
    }

    /// The token this page holds for `origin`, so the page can keep it for this tab (sessionStorage) across a reload.
    pub fn session_token(origin: &str) -> Option<String> {
        remembered(&server_origin(origin).ok()?)
    }

    /// Puts back a token the page kept for this tab. The server still decides: an ended session answers 401.
    pub fn restore_session(origin: &str, token: &str) {
        if let Ok(url) = server_origin(origin) {
            remember(&url, Some(token));
        }
    }

    /// Signs in with a SAM account name and password; the token is kept in memory for `from_env`. Returns the account id.
    pub async fn sign_in(origin: &str, username: &str, password: &str) -> Result<String, String> {
        Self::sign_in_at(origin, "/api/v1/session/login", username, password).await
    }

    /// Signs in with the company directory's password; the session is kept exactly as `sign_in` keeps it.
    pub async fn sign_in_ldap(origin: &str, username: &str, password: &str) -> Result<String, String> {
        Self::sign_in_at(origin, "/api/v1/session/ldap-login", username, password).await
    }

    async fn sign_in_at(origin: &str, path: &str, username: &str, password: &str) -> Result<String, String> {
        let client = Client::unsigned(origin)?;
        let session = client.login(path, username, password).await.map_err(|error| error.to_string())?;
        client.keep_session(session).await
    }

    /// Signs in with a pass from Sam&Sain Cloud (cloud_sign_in.rs); the session is kept exactly as `sign_in` keeps it.
    pub(crate) async fn sign_in_with_pass(origin: &str, pass: &str, link: Option<&str>) -> Result<String, String> {
        // A server without project links does not know the word, so it is only sent with one.
        let body = match link { Some(link) => serde_json::json!({ "pass": pass, "link": link }), None => serde_json::json!({ "pass": pass }) };
        Ok(Self::sign_in_for(origin, "/api/v1/session/cloud-login", &body).await?.0)
    }

    /// Opens a project's link without signing in: a session that looks at that one project. Returns its account and the project.
    pub async fn visit_link(origin: &str, token: &str) -> Result<(String, String), String> {
        let (account, project) = Self::sign_in_for(origin, "/api/v1/session/link", &serde_json::json!({ "token": token })).await?;
        Ok((account, project.ok_or("The SAM sign-in response was invalid.")?))
    }

    /// A sign-in that carries no password. The server's own sentence says why it was refused.
    async fn sign_in_for(origin: &str, path: &str, body: &serde_json::Value) -> Result<(String, Option<String>), String> {
        let client = Client::unsigned(origin)?;
        let url = client.origin.join(path).map_err(|_| "Invalid SAM sign-in URL.")?;
        let response = client.http.post(url).json(body).send().await.map_err(|_| "The SAM server could not be reached.")?;
        let status = response.status().as_u16();
        if status != 200 {
            let refusal: Option<Refusal> = response.json().await.ok();
            return Err(refusal.map_or_else(|| format!("SAM sign-in failed with HTTP {status}."), |r| r.message));
        }
        let mut session: Session = response.json().await.map_err(|_| "The SAM sign-in response was invalid.")?;
        let project = session.project.take();
        Ok((client.keep_session(session).await?, project))
    }

    /// Keeps a new session for this server in memory and ends the one it replaces.
    async fn keep_session(self, session: Session) -> Result<String, String> {
        let client = self;
        let previous = remembered(&client.origin);
        remember(&client.origin, Some(&session.token));
        if let Some(previous) = previous
            && previous != session.token
            && let Ok(previous) = Client::with_token(client.origin.as_str(), &previous) {
            let _ = previous.end_session().await;
        }
        Ok(session.account_id)
    }

    /// The sign-in request itself: the token and account id, or the sentence to show. Sets nothing.
    async fn login(&self, path: &str, username: &str, password: &str) -> Result<Session, RequestError> {
        let ldap = path.ends_with("ldap-login");
        let url = self.origin.join(path).map_err(|_| RequestError::new(None, None, "Invalid SAM sign-in URL."))?;
        let response = self.send(self.http.post(url).json(&Login { username, password })).await?;
        let status = response.status().as_u16();
        match status {
            200 => response.json().await.map_err(|_| RequestError::new(Some(200), None, "The SAM sign-in response was invalid.")),
            401 if ldap => Err(RequestError::new(Some(401), None, "The username or directory password is incorrect.")),
            401 => Err(RequestError::new(Some(401), None, "The SAM username or password is incorrect.")),
            429 | 503 => Err(RequestError::new(Some(status), None, "SAM is processing password requests. Wait a moment and retry.")),
            400 | 422 if ldap => {
                let refusal: Option<Refusal> = response.json().await.ok();
                Err(RequestError::new(Some(status), None, refusal.map_or_else(|| format!("SAM directory sign-in failed with HTTP {status}."), |r| r.message)))
            }
            _ => Err(RequestError::new(Some(status), None, format!("SAM sign-in failed with HTTP {status}."))),
        }
    }

    async fn end_session(&self) -> Result<(), RequestError> {
        let url = self.origin.join("/api/v1/session/logout").map_err(|_| RequestError::new(None, None, "Invalid SAM sign-out URL."))?;
        let response = self.send(self.http.post(url)).await?;
        self.project_response::<IgnoredAny>(response).await.map(|_| ())
    }

    /// Ends the session this page holds for `origin` on the server and forgets the token.
    pub async fn sign_out(origin: &str) -> Result<(), String> {
        let client = Client::from_env(origin)?;
        let ended = client.end_session().await;
        remember(&client.origin, None);
        match ended {
            Ok(()) => Ok(()),
            Err(error) if error.status == Some(401) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }

    /// Commit the reviewed password change; it ended this session, so the token is forgotten.
    pub async fn commit_own_password<T: DeserializeOwned>(&self, approval: &impl Serialize) -> Result<T, RequestError> {
        let receipt = self.account_post("/api/v1/me/password", approval).await?;
        remember(&self.origin, None);
        Ok(receipt)
    }
}

/// The account that signed in. The token stays inside the client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedIn {
    pub account_id: String,
}

/// A project as the server gave it to this account (see `lib.rs` `OpenedVisibleProject`).
pub struct OpenedProject {
    /// The project's persisted state and revision: `ProjectRead::Full`, or `Scoped` when the account's profile limits
    /// what it may see.
    pub read: ProjectRead,
    /// The account's role on this project; `None` from a server that does not say.
    pub role: Option<Role>,
    /// What the account's profile holds on this project; `None` from an older server.
    pub access: Option<sam_commands::privilege_templates::ReaderAccess>,
    pub baseline_match: sam_domain::baselines::MatchMode,
    /// Set when the server left large text out of this read; the project is then read-only until the text is read.
    pub large_text: Option<sam_commands::project_payload::Deferral>,
}

impl OpenedProject {
    /// The revision of the read.
    pub fn revision(&self) -> i64 {
        match &self.read {
            ProjectRead::Full(project) => project.revision,
            ProjectRead::Scoped(scoped) => scoped.revision,
        }
    }

    /// The persisted state and revision `Session::from_persisted_state` builds the project from. A scoped read (an account
    /// whose profile hides part of the project) has no whole state and is refused in plain words.
    pub fn into_persisted(self) -> Result<(ProjectState, i64), WebError> {
        match self.read {
            ProjectRead::Full(project) => Ok((project.state, project.revision)),
            ProjectRead::Scoped(_) => Err(RequestError::new(None, None, "This account sees only part of the project, which the browser cannot open as a whole yet.")),
        }
    }
}

impl From<OpenedVisibleProject> for OpenedProject {
    fn from(opened: OpenedVisibleProject) -> Self {
        Self { read: opened.read, role: opened.role, access: opened.access, baseline_match: opened.baseline_match, large_text: opened.large_text }
    }
}

/// The viewer's client: a thin wrapper over `Client` (the one code path). A bad origin does not fail `new`; every call
/// then answers with the error "Invalid SAM server URL".
#[derive(Clone)]
pub struct WebClient {
    client: Result<Client, String>,
}

impl WebClient {
    /// A client for the server at `origin` (the page's own address), not yet signed in.
    pub fn new(origin: &str) -> WebClient {
        WebClient { client: Client::unsigned(origin) }
    }

    /// The underlying client, for every call `Client` has (all `async` in the browser).
    pub fn client(&self) -> Result<&Client, WebError> {
        self.client.as_ref().map_err(|message| RequestError::new(None, None, message.clone()))
    }

    /// Signs in with a SAM account name and password. The token is kept in memory for the later calls.
    pub async fn sign_in(&mut self, account: &str, password: &str) -> Result<SignedIn, WebError> {
        let client = self.client()?.clone();
        let session = client.login("/api/v1/session/login", account, password).await?;
        remember(&client.origin, Some(&session.token));
        if let Ok(own) = self.client.as_mut() {
            own.token = session.token;
        }
        Ok(SignedIn { account_id: session.account_id })
    }

    /// The projects this account can open.
    pub async fn projects(&self) -> Result<Vec<CatalogProject>, WebError> {
        Ok(self.catalog().await?.projects)
    }

    /// The projects and the EPS nodes this account can see.
    pub async fn catalog(&self) -> Result<ProjectCatalog, WebError> {
        self.client()?.project_catalog().await
    }

    /// Opens a project for reading: the same read as the desktop's `open_visible_deferred`.
    pub async fn open_project(&self, project_id: &str) -> Result<OpenedProject, WebError> {
        self.client()?.open_visible_deferred(project_id).await.map(OpenedProject::from)
    }

    /// The layouts this account can see on the project: the ones shared with the project and its own.
    pub async fn layouts(&self, project_id: &str) -> Result<Vec<Record>, WebError> {
        Ok(self.layout_listing(project_id).await?.records)
    }

    /// `layouts` with the account's role and the project id the server named.
    pub async fn layout_listing(&self, project_id: &str) -> Result<Listing, WebError> {
        self.client()?.shared_layouts(project_id).await
    }

    /// This account's saved preferences.
    pub async fn preferences(&self) -> Result<Preferences, WebError> {
        self.client()?.account_get("/api/v1/me/preferences").await
    }

    /// Ends the session on the server (an answer that fails is ignored: the token is dropped either way).
    pub async fn sign_out(&mut self) {
        if let Ok(client) = self.client.as_mut() {
            if !client.token.is_empty() {
                let _ = client.end_session().await;
            }
            remember(&client.origin, None);
            client.token = String::new();
        }
    }
}
