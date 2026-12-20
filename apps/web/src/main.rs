//! The browser entry point. The page (`index.html`) holds one canvas; `sam_web::start` draws SAM on it.
//! No macros from wasm-bindgen are used here, so the workspace's `unsafe_code = forbid` holds.

#[cfg(target_arch = "wasm32")]
fn main() {
    wasm_bindgen_futures::spawn_local(sam_web::start());
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!("sam-web is the browser build. Build it for wasm32-unknown-unknown (see apps/web/README.md).");
}
