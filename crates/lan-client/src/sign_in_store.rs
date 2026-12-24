//! Passwords are sent over the normal SAM transport. Only a revocable session token is kept,
//! encrypted by Windows DPAPI for the current OS user, in an origin-specific registry value.
use super::{Client, RequestError, http_client, server_origin};
use reqwest::Url;
use serde::{Deserialize, Serialize, de::{DeserializeOwned, IgnoredAny}};

#[derive(Serialize)]
struct Login<'a> { username: &'a str, password: &'a str }

#[derive(Deserialize)]
struct Session { token: String, account_id: String, #[serde(default)] project: Option<String> }

#[derive(Deserialize)]
struct Refusal { message: String }

impl Client {
    pub fn from_saved_session(origin: &str) -> Result<Self, String> {
        let url = server_origin(origin)?;
        if let Some(token) = crate::agent_login::access(&url)? {
            return Self::with_token(url.as_str(), &token);
        }
        let token = saved(&url, "read", "")?.ok_or("Sign in with your SAM username and password, or set SAM_LAN_TOKEN.")?;
        Self::with_token(url.as_str(), &token)
    }

    pub fn sign_in(origin: &str, username: &str, password: &str) -> Result<String, String> {
        Self::sign_in_at(origin, "/api/v1/session/login", username, password)
    }

    /// Sign in with the company directory's password. The server checks it against LDAP and
    /// issues the same SAM session as a password sign-in; that session is kept exactly as `sign_in` keeps it.
    pub fn sign_in_ldap(origin: &str, username: &str, password: &str) -> Result<String, String> {
        Self::sign_in_at(origin, "/api/v1/session/ldap-login", username, password)
    }

    fn sign_in_at(origin: &str, path: &str, username: &str, password: &str) -> Result<String, String> {
        let ldap = path.ends_with("ldap-login");
        let origin = server_origin(origin)?;
        let previous = saved(&origin, "read", "")?;
        let http = http_client()?;
        let response = http.post(origin.join(path).map_err(|_| "Invalid SAM sign-in URL.")?)
.json(&Login { username, password }).send()
.map_err(|error| contact_failure(&error))?;
        let status = response.status().as_u16();
        let session: Session = match status {
            200 => response.json().map_err(|_| "The SAM sign-in response was invalid.")?,
            401 if ldap => return Err("The username or directory password is incorrect.".into()),
            401 => return Err("The SAM username or password is incorrect.".into()),
            429 | 503 => return Err("SAM is processing password requests. Wait a moment and retry.".into()),
            // LDAP off, or no directory server could check the sign-in: the server's own sentence.
            400 | 422 if ldap => {
                let refusal: Option<Refusal> = response.json().ok();
                return Err(refusal.map_or_else(|| format!("SAM directory sign-in failed with HTTP {status}."), |r| r.message));
            }
            _ => return Err(format!("SAM sign-in failed with HTTP {status}.")),
        };
        Self::keep_session(&origin, previous, session)
    }

    /// Sign in with a pass from Sam&Sain Cloud (cloud_sign_in.rs). The server checks it and issues the same SAM session as a
    /// password sign-in; that session is kept exactly as `sign_in` keeps it.
    pub(crate) fn sign_in_with_pass(origin: &str, pass: &str, link: Option<&str>) -> Result<String, String> {
        // A server without project links does not know the word, so it is only sent with one.
        let body = match link { Some(link) => serde_json::json!({ "pass": pass, "link": link }), None => serde_json::json!({ "pass": pass }) };
        Self::sign_in_for(origin, "/api/v1/session/cloud-login", &body).map(|(account, _)| account)
    }

    /// Opens a project's link without signing in: a session that looks at that one project. Returns its account and the project.
    pub fn visit_link(origin: &str, token: &str) -> Result<(String, String), String> {
        let (account, project) = Self::sign_in_for(origin, "/api/v1/session/link", &serde_json::json!({ "token": token }))?;
        Ok((account, project.ok_or("The SAM sign-in response was invalid.")?))
    }

    /// A sign-in that carries no password. The server's own sentence says why it was refused.
    fn sign_in_for(origin: &str, path: &str, body: &serde_json::Value) -> Result<(String, Option<String>), String> {
        let origin = server_origin(origin)?;
        let previous = saved(&origin, "read", "")?;
        let response = http_client()?.post(origin.join(path).map_err(|_| "Invalid SAM sign-in URL.")?)
.json(body).send()
.map_err(|error| contact_failure(&error))?;
        let status = response.status().as_u16();
        if status != 200 {
            let refusal: Option<Refusal> = response.json().ok();
            return Err(refusal.map_or_else(|| format!("SAM sign-in failed with HTTP {status}."), |r| r.message));
        }
        let mut session: Session = response.json().map_err(|_| "The SAM sign-in response was invalid.")?;
        let project = session.project.take();
        Ok((Self::keep_session(&origin, previous, session)?, project))
    }

    /// Keeps a new session for this server and ends the one it replaces.
    fn keep_session(origin: &Url, previous: Option<String>, session: Session) -> Result<String, String> {
        let client = Self::with_token(origin.as_str(), &session.token)?;
        if let Err(error) = saved(origin, "write", &session.token) {
            let _ = client.end_session();
            return Err(error);
        }
        if let Some(previous) = previous
            && previous != session.token
            && let Ok(previous) = Self::with_token(origin.as_str(), &previous) {
            let _ = previous.end_session();
        }
        Ok(session.account_id)
    }

    fn end_session(&self) -> Result<(), RequestError> {
        let url = self.origin.join("/api/v1/session/logout").map_err(|_| RequestError::new(None, None, "Invalid SAM sign-out URL."))?;
        let response = self.send(self.http.post(url))?;
        self.project_response::<IgnoredAny>(response).map(|_| ())
    }

    pub fn sign_out(origin: &str) -> Result<(), String> {
        let client = Self::from_saved_session(origin)?;
        match client.end_session() {
            Ok(()) => {}
            Err(error) if error.status == Some(401) => {}
            Err(error) => return Err(error.to_string()),
        }
        saved(&client.origin, "delete-matching", &client.token)?;
        Ok(())
    }

    pub fn commit_own_password<T: DeserializeOwned>(&self, approval: &impl Serialize) -> Result<T, RequestError> {
        let receipt = self.account_post("/api/v1/me/password", approval)?;
        // Commit ended this session. An unrelated login may already have replaced the saved token.
        let _ = saved(&self.origin, "delete-matching", &self.token);
        Ok(receipt)
    }
}

#[cfg(windows)]
fn saved(origin: &Url, operation: &str, token: &str) -> Result<Option<String>, String> {
    use std::{io::Write, os::windows::process::CommandExt, path::PathBuf, process::{Command, Stdio}};
    const STORE: &str = r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Security
$entry = $env:SAM_CREDENTIAL_ENTRY
$path = 'Software\SamScheduler\Sessions'
$encoding = [Text.Encoding]::ASCII
$entropy = $encoding.GetBytes($entry)
$user = [Security.Cryptography.DataProtectionScope]::CurrentUser
$mutex = [Threading.Mutex]::new($false, "Local\SamScheduler.Credential.$entry")
try {
    try { $locked = $mutex.WaitOne(5000) } catch [Threading.AbandonedMutexException] { $locked = $true }
    if (-not $locked) { exit 1 }
    try {
        $operation = $env:SAM_CREDENTIAL_OPERATION
        $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($path, $operation -eq 'delete-matching')
        if ($operation -eq 'write') {
            $token = [Console]::In.ReadToEnd()
            if ($token -cnotmatch '\A[0-9a-f]{64}\z') { exit 1 }
            $sealed = [Security.Cryptography.ProtectedData]::Protect($encoding.GetBytes($token), $entropy, $user)
            $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($path)
            $key.SetValue($entry, $sealed, [Microsoft.Win32.RegistryValueKind]::Binary)
        } elseif ($null -ne $key -and $null -ne ($sealed = $key.GetValue($entry))) {
            $token = $encoding.GetString([Security.Cryptography.ProtectedData]::Unprotect($sealed, $entropy, $user))
            if ($operation -eq 'read') { [Console]::Write($token) }
            elseif ($token -ceq [Console]::In.ReadToEnd()) { $key.DeleteValue($entry, $false) }
        }
    } finally { $mutex.ReleaseMutex() }
} finally { $mutex.Dispose() }
"#;
    let error = || "Could not access the SAM session in the Windows credential store.".to_owned();
    let windows = std::env::var_os("SystemRoot").ok_or_else(error)?;
    let powershell = PathBuf::from(windows).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut child = Command::new(powershell).args(["-NoProfile", "-NonInteractive", "-Command", STORE])
.env("SAM_CREDENTIAL_ENTRY", sam_domain::sha256(origin.as_str().as_bytes()))
.env("SAM_CREDENTIAL_OPERATION", operation)
.creation_flags(0x08000000)
.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_| error())?;
    if !token.is_empty() {
        child.stdin.take().ok_or_else(error)?.write_all(token.as_bytes()).map_err(|_| error())?;
    }
    let output = child.wait_with_output().map_err(|_| error())?;
    if !output.status.success() { return Err(error()); }
    if output.stdout.is_empty() { return Ok(None); }
    let token = String::from_utf8(output.stdout).map_err(|_| error())?;
    Ok(Some(token))
}

/// Why the sign-in request did not reach the server, in words a planner can act on: an untrusted certificate (a company's own
/// or a self-signed one not installed on this computer), a server that did not answer, or anything else.
fn contact_failure(error: &reqwest::Error) -> String {
    let mut chain = String::new();
    let mut source: Option<&dyn std::error::Error> = Some(error);
    while let Some(e) = source {
        chain.push_str(&e.to_string().to_ascii_lowercase());
        chain.push(' ');
        source = e.source();
    }
    if chain.contains("certificate") || chain.contains("unknownissuer") || chain.contains("invalid peer") {
        "This computer does not trust the SAM server's certificate. Ask IT to install the server's certificate (or the company's \
         certificate authority) in this computer's trusted certificates, then sign in again."
.into()
    } else if error.is_timeout() || error.is_connect() {
        "The SAM server did not answer. Check the server address and port, and that this computer can reach it.".into()
    } else {
        "Could not contact the SAM sign-in service.".into()
    }
}

/// Not on Windows: the session is kept in memory while SAM runs, so a password sign-in works on the Mac too; after a
/// restart the planner signs in again. Nothing is written to disk (4 Dec 2026: it refused every sign-in before).
#[cfg(not(windows))]
fn saved(origin: &Url, operation: &str, token: &str) -> Result<Option<String>, String> {
    use std::{collections::HashMap, sync::{Mutex, OnceLock}};
    static SESSIONS: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    let mut sessions = SESSIONS.get_or_init(Default::default).lock().map_err(|_| "Could not read the SAM session.".to_owned())?;
    let key = origin.as_str().to_owned();
    match operation {
        "write" => {
            sessions.insert(key, token.to_owned());
            Ok(None)
        }
        "delete-matching" => {
            if sessions.get(&key).is_some_and(|kept| kept == token) {
                sessions.remove(&key);
            }
            Ok(None)
        }
        _ => Ok(sessions.get(&key).cloned()),
    }
}

#[cfg(all(test, windows))]
#[test]
fn windows_session_storage_is_scoped_by_origin_and_compare_deletes() {
    let pid = std::process::id();
    let origin = server_origin(&format!("https://sam-credential-test-{pid}.invalid")).unwrap();
    let other = server_origin(&format!("https://other-credential-test-{pid}.invalid")).unwrap();
    let token = "a3".repeat(32);
    saved(&origin, "write", &token).unwrap();
    let isolated = saved(&other, "read", "").unwrap().is_none();
    saved(&origin, "delete-matching", &"b3".repeat(32)).unwrap();
    let kept = saved(&origin, "read", "").unwrap().as_deref() == Some(token.as_str());
    saved(&origin, "delete-matching", &token).unwrap();
    assert!(isolated && kept && saved(&origin, "read", "").unwrap().is_none());
}
