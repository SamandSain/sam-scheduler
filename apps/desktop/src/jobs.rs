//! Background work written once for the desktop and the browser (SAM in the browser, stage 4).
//!
//! On the desktop a background job runs on its own named thread, exactly as before. The browser has no threads and
//! must not block on the network, so there the same job runs as an async task and every call to the SAM server is
//! awaited. A job is written once with three macros, and on the desktop they expand to the code that was there:
//!
//! - `job!(move { body })`: the job. Desktop: `move || { body }`. Browser: `async move { body }`.
//! - `wait!(call)`: a call to the SAM server (`sam_lan_client::Client`), whose methods block on the desktop and are
//!   async in the browser. Desktop: `call`. Browser: `call.await`.
//! - `attempt!({ body })`: an inner block whose `?` stops at the block, not the job (what `(|| {... })` did).
//!   Desktop: `(|| { body })`. Browser: `async { body }.await`.
//!
//! `spawn(name, ctx, job)` starts a job and returns the receiver its answer arrives on; `ctx` is repainted when it does.
//! The desktop's job must be `Send` (it runs on another thread); the browser's need not be.
//!
//! Example (lan.rs):
//!
//! ```ignore
//! self.lan.start(ctx, job!(move {
//!     let client = Client::from_env(&origin)?;
//!     Reply::Refresh(wait!(client.open_visible(&id)))
//! }))
//! ```
use eframe::egui;
use std::sync::mpsc::{self, Receiver};

#[cfg(not(target_arch = "wasm32"))]
macro_rules! job {
    (move $body:block) => {
        move || $body
    };
}
#[cfg(target_arch = "wasm32")]
macro_rules! job {
    (move $body:block) => {
        async move $body
    };
}
pub(crate) use job;

#[cfg(not(target_arch = "wasm32"))]
macro_rules! wait {
    ($call:expr) => {
        $call
    };
}
#[cfg(target_arch = "wasm32")]
macro_rules! wait {
    ($call:expr) => {
        $call.await
    };
}
pub(crate) use wait;

#[cfg(not(target_arch = "wasm32"))]
macro_rules! attempt {
    ($body:block) => {
        (|| $body)()
    };
}
#[cfg(target_arch = "wasm32")]
macro_rules! attempt {
    ($body:block) => {
        async $body.await
    };
}
pub(crate) use attempt;

/// Start `job` on a thread named `name` and return the receiver its answer arrives on; `ctx` repaints when it arrives.
/// The error is the thread's own (callers keep their own sentence around it).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn spawn<T: Send + 'static>(
    name: &str, ctx: &egui::Context, job: impl FnOnce() -> T + Send + 'static,
) -> std::io::Result<Receiver<T>> {
    let (tx, rx) = mpsc::channel();
    let context = ctx.clone();
    std::thread::Builder::new().name(name.into()).spawn(move || {
        let _ = tx.send(job());
        context.request_repaint();
    })?;
    Ok(rx)
}

/// Start `job` as a browser task and return the receiver its answer arrives on; `ctx` repaints when it arrives.
#[cfg(target_arch = "wasm32")]
pub(crate) fn spawn<T: 'static>(
    _name: &str, ctx: &egui::Context, job: impl std::future::Future<Output = T> + 'static,
) -> std::io::Result<Receiver<T>> {
    let (tx, rx) = mpsc::channel();
    let context = ctx.clone();
    wasm_bindgen_futures::spawn_local(async move {
        let _ = tx.send(job.await);
        context.request_repaint();
    });
    Ok(rx)
}
