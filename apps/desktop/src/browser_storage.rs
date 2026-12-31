//! The settings the desktop keeps in files, kept in the browser's own storage (localStorage) instead. A small key and
//! value store: get, set and remove by key. Keys are kept apart from other pages' by a "sam." prefix. The account's
//! preferences stay on the SAM server as they do on the desktop; this holds only what the desktop writes to its
//! settings folder (the list of recent projects, window choices and the like). Browser only (main.rs declares it).
use web_sys::Storage;

const PREFIX: &str = "sam.";

fn storage() -> Option<Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

fn full(key: &str) -> String {
    format!("{PREFIX}{key}")
}

/// The value kept under `key`, or None when there is none or the browser gives this page no storage.
pub(crate) fn get(key: &str) -> Option<String> {
    storage()?.get_item(&full(key)).ok().flatten()
}

/// Keeps `value` under `key`. The error is a plain sentence for a browser that refuses (private browsing, a full store).
pub(crate) fn set(key: &str, value: &str) -> Result<(), String> {
    let store = storage().ok_or_else(|| "This browser does not keep settings for this page.".to_owned())?;
    store.set_item(&full(key), value).map_err(|_| "This browser would not keep the setting.".to_owned())
}

/// Forgets `key`.
pub(crate) fn remove(key: &str) {
    if let Some(store) = storage() {
        let _ = store.remove_item(&full(key));
    }
}

/// Where this tab keeps one sign-in while the person is away at the cloud site. sessionStorage: this tab only, gone with it.
const AWAY: &str = "sam.cloud-sign-in";

fn this_tab() -> Option<Storage> {
    web_sys::window()?.session_storage().ok().flatten()
}

/// What this tab opens after that sign-in: the "#" part of the address the person came with.
const OPEN_AFTER: &str = "sam.open-after";

/// What the page's address points at: a project's link or a project.
pub(crate) fn address_target() -> Option<sam_domain::sharing::Target> {
    sam_domain::sharing::read_fragment(&web_sys::window()?.location().hash().ok()?)
}

/// Shows the open project in the page's address, so a reload, a bookmark or a copied address opens it again. The address of a
/// link stays while somebody only visits it.
pub(crate) fn show_address(origin: &str, project: Option<&str>, visiting: bool) {
    if visiting && project.is_some() { return; }
    let address = project.map_or_else(|| "/".to_owned(), |project| sam_domain::sharing::project_address(origin, project));
    if let Some(history) = web_sys::window().and_then(|window| window.history().ok()) {
        let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&address));
    }
}

/// Sends this page to the cloud site to sign in. The page is replaced, so nothing after this matters unless it fails.
pub(crate) fn leave_to_sign_in(origin: &str, site: &str, target: Option<&sam_domain::sharing::Target>) -> Result<(), String> {
    const CANNOT: &str = "This browser would not start the sign-in. Try another browser, or use a SAM password.";
    let window = web_sys::window().ok_or(CANNOT)?;
    let mut random = [0_u8; 64];
    window.crypto().and_then(|crypto| crypto.get_random_values_with_u8_array(&mut random)).map_err(|_| CANNOT)?;
    let (url, kept) = sam_lan_client::cloud_sign_in::leave(origin, site, &random)?;
    let store = this_tab().ok_or(CANNOT)?;
    store.set_item(AWAY, &kept).map_err(|_| CANNOT)?;
    let after = target.map(|target| match target {
        sam_domain::sharing::Target::Link(token) => sam_domain::sharing::link_address("", token),
        sam_domain::sharing::Target::Project(id) => sam_domain::sharing::project_address("", id),
    });
    let _ = match after { Some(after) => store.set_item(OPEN_AFTER, after.trim_start_matches('/')), None => store.remove_item(OPEN_AFTER) };
    window.location().assign(&url).map_err(|_| CANNOT.to_owned())
}

/// Whether this tab has not asked for a sign-in by itself yet; from now on it has. After Sign Out, or back from the cloud site without an
/// answer, the person decides.
pub(crate) fn first_sign_in_of_this_tab() -> bool {
    const ASKED: &str = "sam.asked-by-itself";
    let Some(store) = this_tab() else { return false };
    matches!(store.get_item(ASKED), Ok(None)) && store.set_item(ASKED, "1").is_ok()
}

/// What the cloud site sent back and what this tab kept, once: both are cleared here, and the code leaves the address bar.
/// None when this page was opened in any other way.
pub(crate) fn back_from_sign_in() -> Option<(String, String, Option<sam_domain::sharing::Target>)> {
    let window = web_sys::window()?;
    let fragment = window.location().hash().ok()?.strip_prefix('#')?.to_owned();
    if !fragment.contains("code=") {
        return None;
    }
    let _ = window.history().and_then(|history| history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some("/")));
    let store = this_tab()?;
    let kept = store.get_item(AWAY).ok().flatten();
    let target = store.get_item(OPEN_AFTER).ok().flatten().and_then(|after| sam_domain::sharing::read_fragment(&after));
    let _ = (store.remove_item(AWAY), store.remove_item(OPEN_AFTER));
    Some((fragment, kept?, target))
}

/// This tab's SAM session, kept so a reload of the page does not sign the person out. sessionStorage only: this tab, gone
/// with it, never localStorage and never a password. It holds the server address, the session token, the account name and
/// the project that was open.
const KEPT_SESSION: &str = "sam.session";

pub(crate) struct KeptSession {
    pub(crate) origin: String,
    pub(crate) token: String,
    pub(crate) account: String,
    pub(crate) project: Option<String>,
}

pub(crate) fn keep_session(origin: &str, account: &str) {
    let Some(token) = sam_lan_client::Client::session_token(origin) else { return };
    let project = kept_session().filter(|kept| kept.origin == origin).and_then(|kept| kept.project);
    write_kept(&KeptSession { origin: origin.to_owned(), token, account: account.to_owned(), project });
}

fn write_kept(kept: &KeptSession) {
    let text = serde_json::json!({"origin": kept.origin, "token": kept.token, "account": kept.account, "project": kept.project}).to_string();
    if let Some(store) = this_tab() {
        let _ = store.set_item(KEPT_SESSION, &text);
    }
}

/// The project open now (None once it is closed), kept with the session.
pub(crate) fn keep_project(project: Option<&str>) {
    if let Some(mut kept) = kept_session() {
        kept.project = project.map(str::to_owned);
        write_kept(&kept);
    }
}

pub(crate) fn kept_session() -> Option<KeptSession> {
    let value: serde_json::Value = serde_json::from_str(&this_tab()?.get_item(KEPT_SESSION).ok().flatten()?).ok()?;
    let text = |key: &str| value.get(key).and_then(|v| v.as_str()).map(str::to_owned);
    Some(KeptSession { origin: text("origin")?, token: text("token")?, account: text("account")?, project: text("project") })
}

pub(crate) fn forget_session() {
    if let Some(store) = this_tab() {
        let _ = store.remove_item(KEPT_SESSION);
    }
}

/// True while the page is back from the cloud site with a sign-in answer to finish (the address carries `code=`).
pub(crate) fn back_from_sign_in_pending() -> Option<()> {
    web_sys::window()?.location().hash().ok()?.contains("code=").then_some(())
}

/// The page's own address (for example `https://acme.example`): the SAM server this page was served from.
pub(crate) fn page_origin() -> Option<String> {
    web_sys::window()?.location().origin().ok().filter(|origin| !origin.is_empty() && origin != "null")
}

/// Tells the page whether there are unsaved changes (the `data-unsaved` attribute on the body), so its leave-page
/// question (index.html) is asked only then.
pub(crate) fn set_unsaved(on: bool) {
    if let Some(body) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.body()) {
        let _ = if on { body.set_attribute("data-unsaved", "1") } else { body.remove_attribute("data-unsaved") };
    }
}

/// A file of this site: a sample project, the words of a language.
pub(crate) async fn fetch_bytes(address: &str) -> Result<Vec<u8>, String> {
    let cannot = || format!("The browser could not fetch {address}.");
    use wasm_bindgen::JsCast as _;
    use wasm_bindgen_futures::JsFuture;
    let window = web_sys::window().ok_or_else(cannot)?;
    let response = JsFuture::from(window.fetch_with_str(address)).await.map_err(|_| cannot())?;
    let response: web_sys::Response = response.dyn_into().map_err(|_| cannot())?;
    if !response.ok() {
        return Err(cannot());
    }
    let buffer = JsFuture::from(response.array_buffer().map_err(|_| cannot())?).await.map_err(|_| cannot())?;
    Ok(web_sys::js_sys::Uint8Array::new(&buffer).to_vec())
}
