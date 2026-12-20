//! SAM Scheduler in the browser, stage 3: the viewer. A person signs in to the company's SAM server (the page's own
//! address), picks a project, and sees its activity table and Gantt chart, read-only, drawn by the same code as the
//! desktop application (`sam-ui-kit`).
//!
//! Layout: `api` is the only file that names the server client; `inbox` carries answers from async work back to the
//! frame loop; `app` is the window (sign-in, project list, notices); `viewer` is one open project; `status` writes to the
//! page's own message line when SAM cannot start.
#![cfg(target_arch = "wasm32")]

mod api;
mod app;
mod inbox;
mod status;
mod viewer;

use wasm_bindgen::JsCast as _;

/// The id of the page's canvas (see `index.html`).
const CANVAS_ID: &str = "sam_canvas";

/// Starts SAM on the page's canvas. A start that fails (no canvas, no WebGL) says so on the page.
pub async fn start() {
    let canvas = web_sys::window()
.and_then(|window| window.document())
.and_then(|document| document.get_element_by_id(CANVAS_ID))
.and_then(|element| element.dyn_into::<web_sys::HtmlCanvasElement>().ok());
    let Some(canvas) = canvas else {
        status::show("SAM could not find its drawing area on this page. Reload the page. If this keeps happening, tell your administrator.");
        return;
    };
    let runner = eframe::WebRunner::new();
    let started = runner
.start(canvas, eframe::WebOptions::default(), Box::new(|cc| Ok(Box::new(app::WebApp::new(cc)))))
.await;
    match started {
        Ok(()) => status::hide_loading(),
        Err(error) => status::show(&status::start_failed(&format!("{error:?}"))),
    }
}
