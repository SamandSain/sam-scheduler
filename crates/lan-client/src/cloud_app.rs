//! SAM Cloud: this computer's own sign-in with Sam&Sain Cloud, made by the small program of that name (apps/cloud) and used by
//! SAM Scheduler for the cloud places in Open Project.
//!
//! The person signs in once, on the cloud site in their browser. The program keeps what the site gives it with the operating
//! system, and a list of the companies in a small file without anything private to open them. SAM shows cloud places only while
//! that file is there. For a company's server SAM asks the site for a pass at that moment, so somebody who was signed out, or taken
//! off a team, has nothing left that works.
#[cfg(not(target_os = "macos"))]
use crate::agent_login::vault;
use crate::{Client, RequestError, cloud_sign_in::{browser_answer, https, random_text}, http_client};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::Url;
use sam_commands::lan::ProjectCatalog;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{io::ErrorKind, net::{Ipv4Addr, TcpListener}, path::PathBuf, sync::atomic::{AtomicBool, Ordering}, time::{Duration, Instant}};

const SITE: &str = "https://cloud.samandsain.com";
const KEY: &str = "sam-cloud";
const FILE: &str = "cloud.json";
const WAIT: Duration = Duration::from_secs(10 * 60);
const UNREACHABLE: &str = "Sam&Sain Cloud could not be reached. Check your connection and try again.";
/// What `places` and the calls below answer when the sign-in has ended.
pub const SIGNED_OUT: &str = "You are signed out of Sam&Sain Cloud. Open SAM Cloud and sign in again.";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person { pub name: String, pub email: String }

/// A company whose team the person is on. `closed` says why its projects cannot be opened now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Company { pub slug: String, pub name: String, pub address: String, #[serde(default)] pub closed: Option<String> }

/// A project of a company the person is not on the team of. `address` opens it (sam_domain::sharing::read_address).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shared { pub company: String, pub project: String, pub role: String, pub shared_by: String, pub address: String }

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Places { pub person: Person, pub companies: Vec<Company>, pub shared: Vec<Shared> }

/// The site this computer signs in to. Another one is only for tests and Sam&Sain's own trials.
fn site() -> Result<Url, String> {
    let named = std::env::var("SAM_CLOUD_SITE").ok();
    https(named.as_deref().unwrap_or(SITE)).ok_or_else(|| "SAM_CLOUD_SITE must be an https address.".into())
}

fn file() -> Option<PathBuf> { sam_commands::local_folder().map(|folder| folder.join(FILE)) }

/// The places as they were when SAM last heard of them; None when this computer is not connected. Read from a file, at once.
pub fn known() -> Option<Places> { serde_json::from_slice(&std::fs::read(file()?).ok()?).ok() }

fn keep(places: &Places) -> Result<(), String> {
    let path = file().ok_or("This computer has no folder for SAM's settings.")?;
    let write = || -> std::io::Result<()> {
        if let Some(folder) = path.parent() { std::fs::create_dir_all(folder)?; }
        // Another program may be reading it: the whole file changes at once.
        let new = path.with_extension(format!("json.{}", std::process::id()));
        std::fs::write(&new, serde_json::to_vec_pretty(places)?)?;
        std::fs::rename(&new, &path)
    };
    write().map_err(|error| format!("SAM could not write {}: {error}", path.display()))
}

/// The sign-in, kept with the operating system. SAM and SAM Cloud are two programs: macOS would ask for the person's password when
/// one of them reads what the other one kept, and again after every new version. Apple's own tool keeps and reads it for both; what
/// is private goes to it over a pipe, never in its command line.
#[cfg(target_os = "macos")]
fn vault(key: &str, op: &str, value: &str) -> Result<Option<String>, String> {
    use std::{io::Write as _, process::{Command, Stdio}};
    const TOOL: &str = "/usr/bin/security";
    const FAILED: &str = "The Mac's keychain did not answer. Unlock it and try again.";
    const NOT_THERE: i32 = 44;
    let named = ["-a", key, "-s", "SAM Cloud"];
    if op == "write" {
        // Only letters, digits, "-" and "_" come from the site, so the value needs no quotation marks.
        if value.is_empty() || !value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) { return Err("The answer from Sam&Sain Cloud was not valid.".into()); }
        let mut tool = Command::new(TOOL).arg("-i").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|_| FAILED)?;
        tool.stdin.take().ok_or(FAILED)?.write_all(format!("add-generic-password -U -a {key} -s \"SAM Cloud\" -w {value}\n").as_bytes()).map_err(|_| FAILED)?;
        // The tool answers 0 whatever its command did, so what it kept is read back.
        tool.wait().map_err(|_| FAILED)?;
        return if vault(key, "read", "")?.as_deref() == Some(value) { Ok(None) } else { Err(FAILED.into()) };
    }
    let mut tool = Command::new(TOOL);
    tool.arg(if op == "delete" { "delete-generic-password" } else { "find-generic-password" }).args(named);
    if op != "delete" { tool.arg("-w"); }
    let out = tool.stdin(Stdio::null()).stderr(Stdio::null()).output().map_err(|_| FAILED)?;
    match out.status.code() {
        Some(0) if op == "delete" => Ok(None),
        Some(0) => Ok(Some(String::from_utf8(out.stdout).map_err(|_| FAILED)?.trim_end().to_owned())),
        Some(NOT_THERE) => Ok(None),
        _ => Err(FAILED.into()),
    }
}

fn forget() {
    let _ = vault(KEY, "delete", "");
    if let Some(path) = file() { let _ = std::fs::remove_file(path); }
}

/// One sign-in under way. Open `url` in the person's browser, then call `finish`.
pub struct Connecting { pub url: String, site: Url, state: String, verifier: String, listener: TcpListener }

impl Connecting {
    pub fn begin(device: &str) -> Result<Self, String> {
        const DEAF: &str = "SAM could not listen for the answer from your browser.";
        let (site, state, verifier) = (site()?, random_text()?, random_text()?);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).and_then(|l| l.set_nonblocking(true).map(|()| l)).map_err(|_| DEAF)?;
        let port = listener.local_addr().map_err(|_| DEAF)?.port();
        let mut url = site.join("/connect/app").map_err(|_| "The cloud site's address is not valid.")?;
        url.query_pairs_mut()
.append_pair("challenge", &URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())))
.append_pair("state", &state)
.append_pair("redirect", &format!("http://127.0.0.1:{port}/signed-in"))
.append_pair("device", device);
        Ok(Self { url: url.into(), site, state, verifier, listener })
    }

    /// Waits for the browser, keeps the sign-in and reads the places. Setting `cancelled` ends the wait.
    pub fn finish(self, cancelled: &AtomicBool) -> Result<Places, String> {
        #[derive(Deserialize)]
        struct Token { token: String }
        let until = Instant::now() + WAIT;
        let code = loop {
            if cancelled.load(Ordering::Relaxed) { return Err("The sign-in was cancelled.".into()); }
            if Instant::now() >= until { return Err("The sign-in was not finished in the browser. Choose Sign In again.".into()); }
            match self.listener.accept() {
                Ok((stream, _)) => if let Some(code) = browser_answer(stream, &self.state) { break code? },
                Err(error) if error.kind() == ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
                Err(_) => return Err("SAM could not listen for the answer from your browser.".into()),
            }
        };
        drop(self.listener);
        let response = http_client()?.post(self.site.join("/api/app/token").map_err(|_| UNREACHABLE)?)
.json(&serde_json::json!({ "code": code, "verifier": self.verifier })).send().map_err(|_| UNREACHABLE)?;
        if !response.status().is_success() { return Err("Sam&Sain Cloud did not accept the sign-in. Choose Sign In again.".into()); }
        let Token { token } = response.json().map_err(|_| "The answer from Sam&Sain Cloud was not valid.")?;
        vault(KEY, "write", &token)?;
        places()
    }
}

fn token() -> Result<String, String> { vault(KEY, "read", "")?.ok_or_else(|| { forget(); SIGNED_OUT.into() }) }

/// One question to the site with this computer's sign-in.
fn ask<T: DeserializeOwned>(path: &str, body: Option<serde_json::Value>) -> Result<T, String> {
    let (http, url, token) = (http_client()?, site()?.join(path).map_err(|_| UNREACHABLE)?, token()?);
    let request = match &body { Some(body) => http.post(url).json(body), None => http.get(url) };
    let response = request.bearer_auth(token).send().map_err(|_| UNREACHABLE)?;
    match response.status().as_u16() {
        200 => response.json().map_err(|_| "The answer from Sam&Sain Cloud was not valid.".into()),
        // Signed out on the site, a new password, or a closed account: nothing of the cloud stays on this computer.
        401 => { forget(); Err(SIGNED_OUT.into()) }
        403 => Err("This company's projects cannot be opened with your account now. Open SAM Cloud to see why.".into()),
        429 => Err("Too many tries. Wait a few minutes and try again.".into()),
        status => Err(format!("Sam&Sain Cloud answered with an error ({status}). Try again in a moment.")),
    }
}

/// The places as the site knows them now, kept for the next time.
pub fn places() -> Result<Places, String> {
    let places: Places = ask("/api/app/me", None)?;
    keep(&places)?;
    Ok(places)
}

/// Signs in to one company's server with a pass from the site. The server's session is kept like any other sign-in.
pub fn sign_in(address: &str) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Answer { pass: String, address: String }
    let wanted = https(address).ok_or("This is not the address of a company in Sam&Sain Cloud.")?;
    let org = wanted.host_str().and_then(|host| host.split('.').next()).unwrap_or_default().to_owned();
    let Answer { pass, address } = ask("/api/app/pass", Some(serde_json::json!({ "org": org })))?;
    // A pass for one server is never sent to another.
    if !https(&address).is_some_and(|address| address.origin() == wanted.origin()) { return Err("This sign-in is for another server, so SAM did not use it.".into()); }
    Client::sign_in_with_pass(wanted.as_str(), &pass, None)
}

/// Asks a company's server with the sign-in there is, and once more with a new one when that has ended.
pub fn with_server<T>(address: &str, mut call: impl FnMut(&Client) -> Result<T, RequestError>) -> Result<T, String> {
    if let Ok(client) = Client::from_saved_session(address) {
        match call(&client) {
            Ok(answer) => return Ok(answer),
            Err(error) if error.status == Some(401) => {}
            Err(error) => return Err(error.plain().to_owned()),
        }
    }
    sign_in(address)?;
    call(&Client::from_saved_session(address)?).map_err(|error| error.plain().to_owned())
}

/// Whether `address` is the server of a company this person opens projects of with SAM Cloud.
pub fn knows(address: &str) -> bool {
    known().is_some_and(|places| places.companies.iter().any(|company| company.closed.is_none() && company.address == address)
        || places.shared.iter().any(|shared| sam_domain::sharing::read_address(&shared.address).is_some_and(|(origin, _)| origin == address)))
}

/// The projects this person can open on a company's server.
pub fn catalog(address: &str) -> Result<ProjectCatalog, String> { with_server(address, Client::project_catalog) }

/// Ends this computer's sign-in: on the site, on every company's server SAM signed in to with it, and here.
pub fn sign_out() -> Result<(), String> {
    let places = known().unwrap_or_default();
    let addresses = places.companies.iter().map(|company| company.address.clone())
.chain(places.shared.iter().filter_map(|shared| sam_domain::sharing::read_address(&shared.address).map(|(origin, _)| origin)));
    let ended = ask::<serde_json::Value>("/api/app/sign-out", Some(serde_json::json!({})));
    for address in addresses.collect::<std::collections::BTreeSet<_>>() { let _ = Client::sign_out(&address); }
    forget();
    match ended { Err(error) if error == UNREACHABLE => Err("You are signed out on this computer. Sam&Sain Cloud could not be reached, so sign out there too: open your account page and choose Sign out everywhere else.".into()), _ => Ok(()) }
}

/// SAM Scheduler notes where it is when it starts, so SAM Cloud can open it (the installer lets people choose the folder).
const PROGRAM: &str = "sam-scheduler.path";

pub fn note_program() {
    let (Some(folder), Ok(here)) = (sam_commands::local_folder(), std::env::current_exe()) else { return };
    let (note, here) = (folder.join(PROGRAM), here.display().to_string());
    if std::fs::read_to_string(&note).is_ok_and(|noted| noted == here) { return; }
    let _ = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(note, here));
}

/// Starts SAM Scheduler.
pub fn open_program() -> Result<(), String> {
    const MISSING: &str = "SAM Scheduler was not found on this computer. Install it, open it once, and try again. Its download page opens in your browser.";
    let noted = sam_commands::local_folder().and_then(|folder| std::fs::read_to_string(folder.join(PROGRAM)).ok()).map(PathBuf::from).filter(|path| path.is_file()).ok_or(MISSING)?;
    #[cfg(target_os = "macos")]
    let started = {
        // The program in "SAM Scheduler.app/Contents/MacOS" is started as its app, which macOS then brings to the front.
        let app = noted.ancestors().find(|path| path.extension().is_some_and(|end| end == "app")).unwrap_or(&noted);
        std::process::Command::new("/usr/bin/open").arg(app).spawn()
    };
    #[cfg(not(target_os = "macos"))]
    let started = std::process::Command::new(&noted).spawn();
    started.map(|_| ()).map_err(|_| MISSING.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browser_is_sent_to_the_program_s_own_page() {
        let one = Connecting::begin("DESKTOP-1 & co").unwrap();
        let url = Url::parse(&one.url).unwrap();
        let value = |name: &str| url.query_pairs().find(|(key, _)| key == name).unwrap().1.into_owned();
        assert_eq!((url.host_str(), url.path()), (Some("cloud.samandsain.com"), "/connect/app"));
        assert_eq!(value("challenge"), URL_SAFE_NO_PAD.encode(Sha256::digest(one.verifier.as_bytes())));
        assert_eq!((value("device"), value("state")), ("DESKTOP-1 & co".into(), one.state.clone()));
        assert_eq!(value("redirect"), format!("http://127.0.0.1:{}/signed-in", one.listener.local_addr().unwrap().port()));
        assert!(!one.url.contains(&one.verifier), "the verifier stays on this computer");
        let cancelled = AtomicBool::new(true);
        assert_eq!(one.finish(&cancelled).unwrap_err(), "The sign-in was cancelled.");
    }

    #[test]
    fn what_the_site_answers_is_read() {
        let places: Places = serde_json::from_value(serde_json::json!({
            "person": {"name": "Dana Reid", "email": "dana@example.org"},
            "companies": [{"slug": "maple", "name": "Maple Grove Builders", "address": "https://maple.cloud.samandsain.com", "closed": null}],
            "shared": [{"company": "Pier Works", "project": "North Pier", "role": "commenter", "shared_by": "Omar", "address": "https://pier.cloud.samandsain.com/#project=NP%201"}],
        })).unwrap();
        assert_eq!((places.companies[0].closed.as_deref(), places.shared[0].role.as_str()), (None, "commenter"));
        assert!(sam_domain::sharing::read_address(&places.shared[0].address).is_some());
    }
}
