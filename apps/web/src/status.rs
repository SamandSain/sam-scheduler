//! The page's own message line (`sam_status` in `index.html`), for the moments before SAM's window exists.
use web_sys::Element;

fn element(id: &str) -> Option<Element> {
    web_sys::window()?.document()?.get_element_by_id(id)
}

/// Takes the "Opening SAM Scheduler…" text away once the window is up.
pub fn hide_loading() {
    if let Some(loading) = element("sam_loading") {
        loading.remove();
    }
}

/// Shows `text` on the page in place of the loading text.
pub fn show(text: &str) {
    hide_loading();
    if let Some(line) = element("sam_status") {
        line.set_text_content(Some(text));
        let _ = line.remove_attribute("hidden");
    }
}

/// What to tell the person when the drawing area could not be set up. `detail` is the browser's own wording.
pub fn start_failed(detail: &str) -> String {
    let lower = detail.to_ascii_lowercase();
    if lower.contains("webgl") || lower.contains("glow") || lower.contains("context") {
        "SAM could not start because this browser cannot run WebGL, which SAM draws with. Turn on hardware acceleration in the browser's settings, update the browser, or try another one. If you are on a remote desktop, WebGL is often switched off there.".to_owned()
    } else {
        format!("SAM could not start in this browser. Reload the page, or try another browser. ({detail})")
    }
}
