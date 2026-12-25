//! Sign in with a Sam&Sain Cloud account.
//!
//! The person signs in on the cloud site, which answers with a code that works once. SAM trades the code, with a value only it
//! knows, for a pass, and gives the pass to the server. SAM never sees the person's password.
//!
//! The desktop opens the site in the person's browser and listens for the answer on one loopback port, which nothing but this
//! computer can reach (`CloudSignIn`). SAM in the browser goes to the site itself and gets the answer after the "#" of its own
//! address, which browsers send to no server (`leave`, `come_back`).
use super::{Client, http_client, server_origin};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::Url;
use serde::Deserialize;
use sha2::{Digest, Sha256};
#[cfg(not(target_arch = "wasm32"))]
use std::io::{ErrorKind, Read, Write};
#[cfg(not(target_arch = "wasm32"))]
use std::net::{Ipv4Addr, TcpListener, TcpStream};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};

/// How long SAM waits for the person to finish in the browser.
#[cfg(not(target_arch = "wasm32"))]
const WAIT: Duration = Duration::from_secs(10 * 60);
#[cfg(not(target_arch = "wasm32"))]
const MAX_REQUEST: usize = 8 * 1024;

#[derive(Deserialize)]
struct Methods {
    cloud: Option<Cloud>,
}

#[derive(Deserialize)]
struct Cloud {
    site: String,
    address: String,
}

#[derive(Deserialize)]
struct Answer {
    pass: String,
    address: String,
}

/// One sign-in under way. Open `url` in the person's browser, then call `finish`.
#[cfg(not(target_arch = "wasm32"))]
pub struct CloudSignIn {
    pub url: String,
    origin: Url,
    site: Url,
    state: String,
    verifier: String,
    listener: TcpListener,
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn random_text() -> Result<String, String> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| "This computer could not make a random value for the sign-in.")?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub(crate) fn https(address: &str) -> Option<Url> {
    Url::parse(address).ok().filter(|url| url.scheme() == "https" && url.host_str().is_some() && url.path() == "/" && url.query().is_none())
}

/// The cloud site this server takes sign-ins from, or `None` when it offers none. A server that names an address other than the
/// one SAM is talking to is not offered: a pass for that address must never be sent here.
#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
pub async fn cloud_site(origin: &str) -> Result<Option<String>, String> {
    let origin = server_origin(origin)?;
    let response = http_client()?.get(origin.join("/api/v1/session/methods").map_err(|_| "Invalid SAM sign-in URL.")?).send().await
.map_err(|_| "The SAM server could not be reached.")?;
    // A server older than this sign-in has no such address, which means the same as offering none.
    if !response.status().is_success() { return Ok(None); }
    let Ok(Methods { cloud: Some(cloud) }) = response.json::<Methods>().await else { return Ok(None) };
    let here = https(&cloud.address).is_some_and(|address| address.origin() == origin.origin());
    Ok(https(&cloud.site).filter(|_| here).map(|site| site.origin().ascii_serialization()))
}

/// Where the person signs in. The organization is the first part of the server's address, for example acme in
/// acme.cloud.samandsain.com; the site gets the hash of the verifier, never the verifier.
fn connect_url(origin: &Url, site: &Url, state: &str, verifier: &str, redirect: &str) -> Result<String, String> {
    let organization = origin.host_str().and_then(|host| host.split('.').next()).unwrap_or_default();
    let mut url = site.join("/connect").map_err(|_| "The cloud site's address is not valid.")?;
    url.query_pairs_mut()
.append_pair("org", organization)
.append_pair("challenge", &URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())))
.append_pair("state", state)
.append_pair("redirect", redirect);
    Ok(url.into())
}

/// The code for a session: the site trades it for a pass, the server takes the pass. Returns the SAM account's name. `link` is
/// the secret of the project link the person came with: it lets in somebody the server does not know yet.
#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
async fn trade(origin: &Url, site: &Url, code: &str, verifier: &str, link: Option<&str>) -> Result<String, String> {
    let response = http_client()?.post(site.join("/api/connect/token").map_err(|_| "The cloud site's address is not valid.")?)
.json(&serde_json::json!({ "code": code, "verifier": verifier })).send().await
.map_err(|_| "Sam&Sain Cloud could not be reached. Check your connection and sign in again.")?;
    if !response.status().is_success() { return Err("Sam&Sain Cloud did not accept the sign-in. Choose Sign in with Sam&Sain again.".into()); }
    let Answer { pass, address } = response.json().await.map_err(|_| "The answer from Sam&Sain Cloud was not valid.")?;
    if !https(&address).is_some_and(|address| address.origin() == origin.origin()) {
        return Err("This sign-in is for another server, so SAM did not use it.".into());
    }
    Client::sign_in_with_pass(origin.as_str(), &pass, link).await
}

/// The browser: the page to go to, and what this page must keep (for this tab only) to finish when it comes back. `random` is
/// 64 bytes from the browser's own source.
#[cfg(target_arch = "wasm32")]
pub fn leave(origin: &str, site: &str, random: &[u8; 64]) -> Result<(String, String), String> {
    let origin = server_origin(origin)?;
    let site = https(site).ok_or("The cloud site's address is not valid.")?;
    let (state, verifier) = (URL_SAFE_NO_PAD.encode(&random[..32]), URL_SAFE_NO_PAD.encode(&random[32..]));
    let url = connect_url(&origin, &site, &state, &verifier, &format!("{}/", origin.origin().ascii_serialization()))?;
    Ok((url, format!("{state} {verifier} {}", site.origin().ascii_serialization())))
}

/// The browser, back from the site: `fragment` is what followed "#", `kept` is what `leave` gave. Returns the SAM account's name.
#[cfg(target_arch = "wasm32")]
pub async fn come_back(origin: &str, fragment: &str, kept: &str, link: Option<&str>) -> Result<String, String> {
    const AGAIN: &str = "The sign-in was not finished on this page. Choose Sign in with Sam&Sain again.";
    let origin = server_origin(origin)?;
    let mut parts = kept.split(' ');
    let (Some(state), Some(verifier), Some(site)) = (parts.next(), parts.next(), parts.next().and_then(https)) else { return Err(AGAIN.into()) };
    let code = Url::parse(&format!("http://127.0.0.1/?{fragment}")).ok().and_then(|url| code_of(&url, state)).ok_or(AGAIN)?;
    trade(&origin, &site, &code, verifier, link).await
}

#[cfg(not(target_arch = "wasm32"))]
impl CloudSignIn {
    pub fn begin(origin: &str, site: &str) -> Result<Self, String> {
        let origin = server_origin(origin)?;
        let site = https(site).ok_or("The cloud site's address is not valid.")?;
        let (state, verifier) = (random_text()?, random_text()?);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).and_then(|l| l.set_nonblocking(true).map(|()| l))
.map_err(|_| "SAM could not listen for the answer from your browser.")?;
        let port = listener.local_addr().map_err(|_| "SAM could not listen for the answer from your browser.")?.port();
        let url = connect_url(&origin, &site, &state, &verifier, &format!("http://127.0.0.1:{port}/signed-in"))?;
        Ok(Self { url, origin, site, state, verifier, listener })
    }

    /// Waits for the browser, then signs in. Returns the SAM account's name. Setting `cancelled` ends the wait.
    pub fn finish(self, cancelled: &AtomicBool, link: Option<&str>) -> Result<String, String> {
        let until = Instant::now() + WAIT;
        let code = loop {
            if cancelled.load(Ordering::Relaxed) { return Err("The sign-in was cancelled.".into()); }
            if Instant::now() >= until { return Err("The sign-in was not finished in the browser. Choose Sign in with Sam&Sain again.".into()); }
            match self.listener.accept() {
                // Anything else that knocks on the port (a wrong state, another path) is answered and ignored: it cannot end the wait.
                Ok((stream, _)) => if let Some(code) = answer(stream, &self.state) { break code },
                Err(error) if error.kind() == ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
                Err(_) => return Err("SAM could not listen for the answer from your browser.".into()),
            }
        };
        drop(self.listener);
        trade(&self.origin, &self.site, &code, &self.verifier, link)
    }
}

/// Reads one request and replies. The code, when it is the browser bringing the answer to this very sign-in.
#[cfg(not(target_arch = "wasm32"))]
fn answer(stream: TcpStream, state: &str) -> Option<String> {
    browser_answer(stream, state)?.ok()
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn browser_answer(mut stream: TcpStream, state: &str) -> Option<Result<String, String>> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    stream.set_write_timeout(Some(Duration::from_secs(5))).ok()?;
    let (mut request, mut chunk) = (Vec::new(), [0_u8; 1024]);
    while !request.windows(4).any(|w| w == b"\r\n\r\n") && request.len() < MAX_REQUEST {
        match stream.read(&mut chunk) { Ok(0) | Err(_) => break, Ok(n) => request.extend_from_slice(&chunk[..n]) }
    }
    let text = String::from_utf8_lossy(&request);
    let code = code_in(&text, state);
    let denied = cancelled(&text, state);
    let (status, title, text) = if denied {
        ("200 OK", "Sign-in cancelled", "SAM did not connect the app. You can close this page.")
    } else if code.is_some() {
        ("200 OK", "Go back to SAM Scheduler", "SAM has what it needs. You can close this page.")
    } else {
        ("404 Not Found", "Nothing here", "Go back to SAM Scheduler and choose Sign in with Sam&amp;Sain again.")
    };
    let page = format!("<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>{title}</title><body style=\"font:16px/1.5 sans-serif;max-width:28rem;margin:15vh auto;padding:0 20px;color:#12233b\"><h1 style=\"font-size:24px\">{title}</h1><p>{text}</p>");
    let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{page}", page.len());
    if denied { Some(Err("Sign-in cancelled.".into())) } else { code.map(Ok) }
}

#[cfg(not(target_arch = "wasm32"))]
fn cancelled(request: &str, state: &str) -> bool {
    let Some(target) = request.lines().next().and_then(|line| line.strip_prefix("GET ")).and_then(|s| s.split(' ').next()) else { return false; };
    if !target.starts_with("/signed-in?") { return false; }
    let Ok(url) = Url::parse("http://127.0.0.1").and_then(|base| base.join(target)) else { return false; };
    let mut states = url.query_pairs().filter(|(k,_)| k == "state");
    states.next().is_some_and(|(_,v)| v == state) && states.next().is_none()
        && url.query_pairs().any(|(k,v)| k == "error" && v == "access_denied")
}

#[cfg(not(target_arch = "wasm32"))]
fn code_in(request: &str, state: &str) -> Option<String> {
    let target = request.lines().next()?.strip_prefix("GET ")?.split(' ').next()?;
    let url = Url::parse("http://127.0.0.1").ok()?.join(target).ok()?;
    if url.path() != "/signed-in" || !target.starts_with('/') || target.starts_with("//") { return None; }
    code_of(&url, state)
}

/// The code in an answer that carries exactly this sign-in's state, each of the two named once.
fn code_of(url: &Url, state: &str) -> Option<String> {
    let one = |name: &str| { let mut all = url.query_pairs().filter(|(key, _)| key == name); let first = all.next()?.1.into_owned(); all.next().is_none().then_some(first) };
    (one("state")? == state).then(|| one("code")).flatten().filter(|code| code.len() == 43 && code.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = "0123456789abcdefghijklmnopqrstuvwxyzABCDEFG";

    #[test]
    fn cancellation_only_ends_the_matching_sign_in() {
        let request = "GET /signed-in?error=access_denied&state=one HTTP/1.1";
        assert!(cancelled(request, "one"));
        assert!(!cancelled(request, "two"));
    }

    #[test]
    fn the_browser_is_sent_to_the_site_with_what_it_needs() {
        let attempt = CloudSignIn::begin("https://acme.cloud.samandsain.com", "https://cloud.samandsain.com").unwrap();
        let url = Url::parse(&attempt.url).unwrap();
        let value = |name: &str| url.query_pairs().find(|(key, _)| key == name).unwrap().1.into_owned();
        assert_eq!((url.host_str(), url.path()), (Some("cloud.samandsain.com"), "/connect"));
        assert_eq!(value("org"), "acme");
        assert_eq!(value("challenge"), URL_SAFE_NO_PAD.encode(Sha256::digest(attempt.verifier.as_bytes())));
        assert_eq!(value("state"), attempt.state);
        assert_eq!(value("redirect"), format!("http://127.0.0.1:{}/signed-in", attempt.listener.local_addr().unwrap().port()));
        assert!(!attempt.url.contains(&attempt.verifier), "the verifier stays in SAM");
        let other = CloudSignIn::begin("https://acme.cloud.samandsain.com", "https://cloud.samandsain.com").unwrap();
        assert!(attempt.state != other.state && attempt.verifier != other.verifier);
        for site in ["http://cloud.samandsain.com", "https://cloud.samandsain.com/x", "file:///c:/x", "nonsense"] {
            assert!(CloudSignIn::begin("https://acme.cloud.samandsain.com", site).is_err(), "{site}");
        }
    }

    #[test]
    fn only_the_answer_to_this_sign_in_is_taken() {
        let ask = |target: &str| code_in(&format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"), "mystate");
        assert_eq!(ask(&format!("/signed-in?code={CODE}&state=mystate")).as_deref(), Some(CODE));
        for wrong in [
            format!("/signed-in?code={CODE}&state=other"), format!("/signed-in?code={CODE}"), "/signed-in?state=mystate".into(), "/favicon.ico".into(),
            format!("/other?code={CODE}&state=mystate"), "/signed-in?code=short&state=mystate".into(), format!("/signed-in?code={CODE}&state=mystate&state=mystate"),
            format!("//evil.example/signed-in?code={CODE}&state=mystate"), format!("/signed-in?code={CODE}&code={CODE}&state=mystate"),
        ] {
            assert_eq!(ask(&wrong), None, "{wrong}");
        }
        assert_eq!(code_in(&format!("POST /signed-in?code={CODE}&state=mystate HTTP/1.1\r\n\r\n"), "mystate"), None);
        assert_eq!(code_in("", "mystate"), None);
    }

    #[test]
    fn a_stranger_on_the_port_cannot_end_the_wait_and_cancel_does() {
        let attempt = CloudSignIn::begin("https://acme.cloud.samandsain.com", "https://cloud.samandsain.com").unwrap();
        let port = attempt.listener.local_addr().unwrap().port();
        let cancelled = std::sync::Arc::new(AtomicBool::new(false));
        let waiting = std::thread::spawn({ let cancelled = cancelled.clone(); move || attempt.finish(&cancelled, None) });
        let mut stranger = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        write!(stranger, "GET /signed-in?code={CODE}&state=guess HTTP/1.1\r\n\r\n").unwrap();
        let mut reply = String::new();
        stranger.read_to_string(&mut reply).unwrap();
        assert!(reply.starts_with("HTTP/1.1 404"));
        assert!(!waiting.is_finished());
        cancelled.store(true, Ordering::Relaxed);
        assert_eq!(waiting.join().unwrap().unwrap_err(), "The sign-in was cancelled.");
    }
}
