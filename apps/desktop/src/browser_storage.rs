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

/// Sends this page to the cloud site to sign in. The page is replaced, so nothing after this matters unless it fails.
pub(crate) fn leave_to_sign_in(origin: &str, site: &str) -> Result<(), String> {
    const CANNOT: &str = "This browser would not start the sign-in. Try another browser, or use a SAM password.";
    let window = web_sys::window().ok_or(CANNOT)?;
    let mut random = [0_u8; 64];
    window.crypto().and_then(|crypto| crypto.get_random_values_with_u8_array(&mut random)).map_err(|_| CANNOT)?;
    let (url, kept) = sam_lan_client::cloud_sign_in::leave(origin, site, &random)?;
    this_tab().and_then(|store| store.set_item(AWAY, &kept).ok()).ok_or(CANNOT)?;
    window.location().assign(&url).map_err(|_| CANNOT.to_owned())
}

/// What the cloud site sent back and what this tab kept, once: both are cleared here, and the code leaves the address bar.
/// None when this page was opened in any other way.
pub(crate) fn back_from_sign_in() -> Option<(String, String)> {
    let window = web_sys::window()?;
    let fragment = window.location().hash().ok()?.strip_prefix('#')?.to_owned();
    if !fragment.contains("code=") {
        return None;
    }
    let _ = window.history().and_then(|history| history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some("/")));
    let store = this_tab()?;
    let kept = store.get_item(AWAY).ok().flatten();
    let _ = store.remove_item(AWAY);
    Some((fragment, kept?))
}

/// The page's own address (for example `https://acme.example`): the SAM server this page was served from.
pub(crate) fn page_origin() -> Option<String> {
    web_sys::window()?.location().origin().ok().filter(|origin| !origin.is_empty() && origin != "null")
}
