//! The names the desktop application uses from `sam_storage`, for the browser build (main.rs renames this crate to
//! `sam_storage` on wasm32, so every `sam_storage::...` path resolves unchanged). The browser has no local workspace:
//! shared projects live on the SAM server. `Workspace` can never exist here, so every method on it is unreachable, and
//! every constructor or file helper answers with a sentence the callers already show.

pub mod crash_report;
pub mod run_log;
pub mod drafts;
pub mod locks;
pub mod platform;
pub mod export_base;
mod workspace;

pub use workspace::Workspace;

/// The sentence for anything that needs a local workspace.
const NO_WORKSPACE_LINE: &str = "There is no local workspace in the browser.";

/// What the browser try-out says instead (a person there has no workspace to be told about): the same sentence the
/// desktop app's try-out pop-up gives for anything it leaves out (apps/desktop/src/tryout.rs `locked_line`).
pub const TRYOUT_LINE: &str = "Using this feature is not part of the browser try-out. Install SAM for free to use it.";

static TRYOUT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Called once when the page is the try-out (tryout.rs `init`): the sentences below then read as the try-out's.
pub fn set_tryout(on: bool) {
    TRYOUT.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Whether the page is the try-out.
pub fn tryout() -> bool {
    TRYOUT.load(std::sync::atomic::Ordering::Relaxed)
}

/// The answer for anything that needs a local workspace: written `Err(NO_WORKSPACE.into)`, it becomes the sentence of
/// the page it is asked in (the try-out's, or the company server's browser build's).
#[derive(Clone, Copy, Debug)]
pub struct NoWorkspace;

impl From<NoWorkspace> for String {
    fn from(_: NoWorkspace) -> String {
        if tryout() { TRYOUT_LINE.to_owned() } else { NO_WORKSPACE_LINE.to_owned() }
    }
}

pub const NO_WORKSPACE: NoWorkspace = NoWorkspace;

/// Whether `text` is the answer above (either page's wording).
pub fn is_no_workspace(text: &str) -> bool {
    text == NO_WORKSPACE_LINE || text == TRYOUT_LINE
}

use sam_domain::{schedule::Calendar, workspace::ProjectState};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct ProjectSummary {
    pub id: String,
    pub name: String,
    pub revision: i64,
}

pub struct Record {
    pub revision: i64,
    pub state: ProjectState,
}

#[derive(Clone, Debug)]
pub struct GlobalCalendar {
    pub revision: i64,
    pub calendar: Option<Calendar>,
    pub bindings: BTreeMap<String, String>,
}
