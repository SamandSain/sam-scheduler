//! The browser try-out: SAM in the browser with no account. One module holds the mode and everything the try-out adds, so
//! the rest of the app makes one call each (app.rs, dialogs.rs, new_project_ui.rs and main.rs call the functions of the
//! `web` part below; nothing here runs on the desktop).
//!
//! The mode is read once from the page: `<body data-sam-mode="tryout">` (set by tools/package-tryout.sh), never from a
//! server. In the mode SAM skips the sign-in, opens the Maple Grove 1 March sample scheduled, works on projects held in
//! memory with no workspace, keeps the open projects in the browser's IndexedDB as they change (restored on the next
//! visit), and answers anything that needs a workspace or a server with one plain sentence (`locked`).
//!
//! The first part (the page's mode switch, the sample list, the record kept in IndexedDB, the save delay) is plain code
//! that also builds for the unit tests. The second part (`web`) is the browser's.
#![allow(dead_code)]

/// The attribute of the page's body that turns the try-out on, and its value.
pub(crate) const MODE_ATTRIBUTE: &str = "data-sam-mode";
pub(crate) const MODE_VALUE: &str = "tryout";

/// Whether the page's mode attribute (None when the body has none) names the try-out.
pub(crate) fn mode_from_attribute(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim().eq_ignore_ascii_case(MODE_VALUE))
}

/// Whether the page's address (its part from "?") says that SAM is shown in a window on another page: `/try/?window`. samandsain.com shows
/// the real program that way. It holds the sample and nothing of anybody's: what this browser keeps from the full try-out is neither shown
/// nor changed there, and a file of one's own opens in the full try-out, in a tab of its own.
pub(crate) fn window_from_address(search: &str) -> bool {
    search.trim_start_matches('?').split('&').any(|part| part.split('=').next() == Some("window"))
}

/// A sample project the page holds in its own examples folder (the same files as the public examples).
pub(crate) struct Sample {
    /// What File > Samples shows.
    pub name: &'static str,
    /// The file's name in the page's examples folder (and the name a file window finds it by, once fetched).
    pub file: &'static str,
}

/// The samples, in the order File > Samples lists them; the first one opens at the start.
pub(crate) const SAMPLES: [Sample; 2] = [
    Sample { name: "Maple Grove, 1 March update", file: "Maple Grove - 1 March.xer" },
    Sample { name: "Maple Grove, 29 March update", file: "Maple Grove - 29 March.xer" },
];

/// The folder of the samples, beside the page.
pub(crate) const EXAMPLES_FOLDER: &str = "examples";

/// Percent-encodes a file name for an address (spaces, commas and the like); letters, digits and `-_.~` stay.
pub(crate) fn encode_file_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len() * 2);
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The address a sample is fetched from, relative to the page (so a page served at /try/ asks /try/examples/...).
pub(crate) fn sample_address(sample: &Sample) -> String {
    format!("{EXAMPLES_FOLDER}/{}", encode_file_name(sample.file))
}

// ---------------------------------------------------------------- what is kept in the browser

/// The IndexedDB database, its one object store and the key of the one record the try-out keeps.
pub(crate) const DB_NAME: &str = "sam-tryout";
pub(crate) const DB_VERSION: u32 = 1;
pub(crate) const STORE: &str = "kv";
pub(crate) const KEY: &str = "state";

/// What the record says it is, and its layout version. A record of another version is not read (SAM starts from the
/// sample instead), never half-read.
pub(crate) const RECORD_FORMAT: &str = "sam-tryout";
pub(crate) const RECORD_VERSION: u64 = 1;

/// One open project as it is kept: its ID, its revision and its whole state as JSON text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeptProject {
    pub id: String,
    pub revision: i64,
    pub state: String,
}

/// Everything the try-out keeps: which project is the active one, whether the person has started their own project
/// (the pop-up shows once), and the open projects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Kept {
    pub active: String,
    pub own_started: bool,
    pub projects: Vec<KeptProject>,
}

/// What waits in the same store, left by one of the site's own pages for another: the file of a schedule that was checked at /check/,
/// which SAM opens here, and the person's project on its way to SAM Cloud, which the plans page names and their new company's Home
/// brings in (samandsain-cloud, portal/src/lib/brought.ts reads it: the two must agree). It stays in this browser until then.
pub(crate) const LEFT_FOR_SAM: &str = "open";
pub(crate) const LEFT_FOR_THE_CLOUD: &str = "bring";

/// The record as text for IndexedDB.
pub(crate) fn encode_record(kept: &Kept) -> String {
    let projects: Vec<serde_json::Value> = kept
.projects
.iter()
.map(|p| serde_json::json!({ "id": p.id, "revision": p.revision, "state": p.state }))
.collect();
    serde_json::json!({
        "format": RECORD_FORMAT,
        "version": RECORD_VERSION,
        "active": kept.active,
        "own_started": kept.own_started,
        "projects": projects,
    })
.to_string()
}

/// The record read back; a plain sentence when it is not one of SAM's or is of another version.
pub(crate) fn decode_record(text: &str) -> Result<Kept, String> {
    const UNREADABLE: &str = "What this browser kept for SAM could not be read.";
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| UNREADABLE.to_owned())?;
    if value.get("format").and_then(|v| v.as_str()) != Some(RECORD_FORMAT) {
        return Err(UNREADABLE.to_owned());
    }
    if value.get("version").and_then(|v| v.as_u64()) != Some(RECORD_VERSION) {
        return Err("What this browser kept for SAM was made by another version.".to_owned());
    }
    let active = value.get("active").and_then(|v| v.as_str()).unwrap_or_default().to_owned();
    let own_started = value.get("own_started").and_then(|v| v.as_bool()).unwrap_or(false);
    let mut projects = Vec::new();
    for entry in value.get("projects").and_then(|v| v.as_array()).ok_or_else(|| UNREADABLE.to_owned())? {
        let id = entry.get("id").and_then(|v| v.as_str()).ok_or_else(|| UNREADABLE.to_owned())?.to_owned();
        let revision = entry.get("revision").and_then(|v| v.as_i64()).ok_or_else(|| UNREADABLE.to_owned())?;
        let state = entry.get("state").and_then(|v| v.as_str()).ok_or_else(|| UNREADABLE.to_owned())?.to_owned();
        projects.push(KeptProject { id, revision, state });
    }
    Ok(Kept { active, own_started, projects })
}

/// How long after the latest change the open projects are written to IndexedDB (a run of edits is one write).
pub(crate) const SAVE_DELAY_SECONDS: f64 = 1.5;

/// Whether a change made at `changed_at` is old enough to write at `now` (both in seconds on the same clock).
pub(crate) fn save_due(changed_at: f64, now: f64) -> bool {
    now - changed_at >= SAVE_DELAY_SECONDS
}

// ---------------------------------------------------------------- the words

pub(crate) const OWN_PROJECT_LINE: &str = "Your own project is open. SAM keeps it in this browser as you work. Save keeps it in SAM Cloud or on your computer.";
/// The same in a window on another page.
pub(crate) const WINDOW_LINE: &str = "Your changes are gone when you leave this page.";
pub(crate) const SAVE_LINE: &str = "Your work is kept in this browser as you go. Save keeps it in SAM Cloud or on your computer too.";
/// Why a file was not handed over: the pop-up that opens with it offers the two ways (`keeps_in`).
pub(crate) const STAYS_LINE: &str = "Your project stays in this browser until you save it.";

/// The one page that may hand a file over: the free viewer on the company's website (its button "Edit this file in SAM").
pub(crate) const VIEWER: &str = "https://samandsain.com";

/// The endings of the schedule files the try-out opens at once, when one is dropped on the page or handed over.
pub(crate) fn opens_at_once(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ending)| ["xer", "zip", "mpp", "mpx"].iter().any(|e| ending.eq_ignore_ascii_case(e)))
}

/// A schedule named by a link, `/try/?open=/assets/templates/road-job.xer`: only a schedule file under samandsain.com/assets/, so a link
/// that somebody else wrote opens nothing but the company's own files. Gives the file's full address and its name.
pub(crate) fn schedule_from_address(search: &str) -> Option<(String, String)> {
    let mut named = search.trim_start_matches('?').split('&').filter_map(|part| part.strip_prefix("open="));
    let path = named.next()?.replace("%2F", "/").replace("%2f", "/");
    let plain = |part: &str| !part.is_empty() && !part.starts_with('.') && part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    if named.next().is_some() || path.len() > 200 || !path.strip_prefix("/assets/")?.split('/').all(plain) {
        return None;
    }
    let name = path.rsplit('/').next().filter(|name| opens_at_once(name))?.to_owned();
    Some((format!("{VIEWER}{path}"), name))
}

pub(crate) const SHARED_PROJECT: &str = "Opening a shared project";
pub(crate) const ACCOUNTS: &str = "Using SAM accounts";
pub(crate) const ACCESS: &str = "Setting project access";
pub(crate) const OFFLINE: &str = "Working offline";
pub(crate) const DATABASE: &str = "Connecting to a database";
pub(crate) const TIMESHEETS: &str = "Using timesheets";
pub(crate) const AGENT: &str = "Connecting an AI agent";
pub(crate) const WEBSITE: &str = "Publishing a project website";
pub(crate) const UNDO_IMPORT: &str = "Undoing an import";
pub(crate) const IMPORT_OBS: &str = "Importing the organization chart";
pub(crate) const COPY_DELETE: &str = "Copying and deleting projects";
pub(crate) const REFLECTIONS: &str = "Using reflection projects";

/// Only the shared services need a subscription. Unlisted features and file
/// operations use the free app, including messages from the browser store.
pub(crate) fn locked_kind(what: &str) -> crate::tryout_popups::Kind<'_> {
    use crate::tryout_popups::Kind;
    match what {
        SHARED_PROJECT | ACCOUNTS | ACCESS | OFFLINE | TIMESHEETS => Kind::Cloud(what),
        // What SAM in the browser cannot do for a company either (command_reasons::browser_reason): the cloud is not promised for it.
        DATABASE | WEBSITE | UNDO_IMPORT | IMPORT_OBS | COPY_DELETE | REFLECTIONS => Kind::App(what),
        _ => Kind::Full(what),
    }
}

pub(crate) fn locked_line(what: &str) -> String {
    // The title of its pop-up is what the languages know; with a full stop after it nothing was found (31 Dec 2026).
    let title = crate::lang::trs(crate::tryout_popups::words(locked_kind(what)).title);
    format!("{title}{}", if matches!(crate::lang::spoken(), "zh-CN" | "ja") { "。" } else { "." })
}

/// What every "not part of the try-out" sentence contains (the pop-up is raised for a message that holds it).
pub(crate) const LOCKED_MARK: &str = " is not part of the browser try-out.";

/// Whether a message is one of the desktop's words about a workspace or a server, which a person in the try-out has
/// neither of: it is shown as the try-out's own sentence instead.
pub(crate) fn mentions_workspace_or_server(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "no workspace",
        "a workspace first",
        "a local workspace",
        "local workspace",
        "workspace is open",
        "workspace is closed",
        "no local workspace",
        "sign in to the server",
        "sign in to a sam server",
        "open shared project",
        "file > open project",
        "company's sam server",
        "the company's server",
        "is not available in the browser",
        "cannot be made in the browser",
    ]
.iter()
.any(|marker| lower.contains(marker))
}

/// What a part of a sentence says about Commit, which the try-out has not: it keeps the work as it goes.
const COMMITS: &[&str] = &["F10 commits", "F10 to commit", "Commit saves", "Commit keeps", "Commit to keep", "Commit (F10) saves", "Commit Changes (F10) saves", "Commit Changes (F10) to save"];

/// What stands there instead, a sentence of its own after the others.
pub(crate) const KEPT: &str = "Your work is kept in this browser.";

/// A text cut after every sentence, and with `parts` after every part that ends in a semicolon. "Max. units" is no end.
fn cut(text: &str, parts: bool) -> Vec<&str> {
    let mut out = vec![];
    let (mut from, mut chars) = (0, text.char_indices().peekable());
    while let Some((at, c)) = chars.next() {
        let rest = &text[at + c.len_utf8()..];
        let next = rest.trim_start_matches(' ');
        let ends = match c {
            '。' | '！' | '？' => true,
            '；' => parts,
            '.' | '!' | '?' | '؟' => (rest.is_empty() || rest.starts_with(' ')) && !next.starts_with(char::is_lowercase),
            ';' | '؛' => parts && (rest.is_empty() || rest.starts_with(' ')),
            _ => false,
        };
        if ends {
            let end = text.len() - next.len();
            out.push(&text[from..end]);
            from = end;
            while chars.peek().is_some_and(|(at, _)| *at < end) { chars.next(); }
        }
    }
    if from < text.len() { out.push(&text[from..]); }
    out
}

/// `told`, SAM's words for `english` in the language spoken, without what they say about Commit. Both have the same parts in the same order;
/// where a language joins two of them, the whole sentence goes. None when the two cannot be laid beside each other.
fn without_commit(english: &str, told: &str) -> Option<String> {
    let commits = |part: &str| COMMITS.iter().any(|mark| part.contains(mark));
    let (english_parts, told_parts) = [true, false].iter().map(|parts| (cut(english, *parts), cut(told, *parts))).find(|(a, b)| a.len() == b.len())?;
    let mut out = String::new();
    let mut begins = false;
    for (part, words) in english_parts.iter().zip(told_parts) {
        if commits(part) {
            // What came before it ends here, or the next part begins the sentence.
            begins = true;
            continue;
        }
        if std::mem::take(&mut begins) && !out.trim_end().ends_with([';', '；', '؛']) {
            let mut letters = words.chars();
            match letters.next() {
                Some('i') if crate::lang::spoken() == "tr" => out.push('İ'),
                Some(first) => out.extend(first.to_uppercase()),
                None => {}
            }
            out.push_str(letters.as_str());
        } else {
            out.push_str(words);
        }
    }
    let kept = out.trim_end();
    let bare = kept.trim_end_matches([';', '؛', '；']).trim_end();
    let full = if kept.ends_with('；') { "。" } else if bare.len() < kept.len() || !kept.ends_with(['.', '!', '?', '。', '！', '？', '؟']) { "." } else { "" };
    Some(if bare.is_empty() { String::new() } else { format!("{bare}{full}") })
}

/// A status line in the try-out's words and in the language spoken. The desktop's "F10 commits" and "Commit saves it" become one sentence
/// at its end: the try-out keeps the work as it goes, and there is nothing to commit. (Until 31 Dec 2026 the English parts were
/// exchanged one by one: "your work is kept in this browser their results together", and no language had words for what came out.)
pub(crate) fn tryout_words(text: &str) -> String {
    if !COMMITS.iter().any(|mark| text.contains(mark)) { return text.to_owned(); }
    let told = crate::lang::answer(text);
    match without_commit(text, &told) {
        Some(kept) if kept.is_empty() => tr(KEPT).to_owned(),
        Some(kept) => format!("{kept}{}{}", if kept.ends_with('。') { "" } else { " " }, tr(KEPT)),
        None => told.into_owned(),
    }
}

/// The commands the try-out leaves out, and what each is called in its sentence. None for a command that works.
pub(crate) fn locked_command(cmd: crate::menus::Cmd) -> Option<&'static str> {
    use crate::menus::Cmd;
    Some(match cmd {
        Cmd::OpenShared => SHARED_PROJECT,
        Cmd::ManageAccounts => ACCOUNTS,
        Cmd::ProjectAccess => ACCESS,
        Cmd::NewWorkspace | Cmd::OpenWorkspace | Cmd::BackupWorkspace | Cmd::WorkspaceAdmin => "Managing projects and backups",
        Cmd::UndoLastImport => UNDO_IMPORT,
        Cmd::ImportObsXer | Cmd::ImportObsXml => IMPORT_OBS,
        Cmd::Website => WEBSITE,
        Cmd::OpenCompatDatabase | Cmd::BringDatabase | Cmd::DatabaseConnectionSettings | Cmd::EppmConnections | Cmd::StatusUpdates => DATABASE,
        Cmd::WorkOffline => OFFLINE,
        Cmd::ConnectAiAgent => AGENT,
        Cmd::ProjectCopyDelete => COPY_DELETE,
        Cmd::Reflections => REFLECTIONS,
        Cmd::AdminPreferences | Cmd::AdminCategories | Cmd::MailSettings | Cmd::GlobalSecurity | Cmd::JobServices | Cmd::ExchangeTemplates => "Using the administration settings",
        Cmd::UserPreferences => "Setting user preferences",
        Cmd::Currencies | Cmd::UnitsOfMeasure | Cmd::FundingDictionary | Cmd::FinancialPeriodCalendars | Cmd::CompanyCalendars => "Using the company's shared lists",
        Cmd::EnterpriseObs | Cmd::Eps | Cmd::ProjectPortfolios | Cmd::SelectProjectPortfolio => "Using the company's project structure",
        Cmd::Timesheets => TIMESHEETS,
        Cmd::SummarizeAll => "Summarizing all your projects",
        Cmd::RevisionHistory => "Using revision history",
        _ => return None,
    })
}

// ================================================================ the browser

use crate::lang::{told, tr};
#[cfg(target_arch = "wasm32")]
pub(crate) use web::*;

#[cfg(target_arch = "wasm32")]
mod web {
    use super::*;
    use crate::app::{Action, App};
    use eframe::egui;
    use sam_commands::Session;
    use std::cell::{Cell, RefCell};
    use std::sync::mpsc::{Receiver, TryRecvError};
    use wasm_bindgen::{JsCast, JsValue, closure::Closure};
    use wasm_bindgen_futures::{JsFuture, spawn_local};

    /// app shows the matching one-line notice.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) enum Popup {
        /// The person pressed Commit / Save (F10).
        Save,
        /// Something the try-out locks; the text names what was tried ("Opening a shared project"), for the pop-up's title.
        Locked(String),
        /// Another project is about to take the place of the person's own (its name): what opens waits in `State::waiting`.
        Replace(String),
    }

    /// A project that waits for the person's word, because their own is open: this browser keeps one at a time.
    pub(crate) enum Waiting {
        Document(Box<sam_domain::workspace::ProjectDocument>),
        Sample(usize, Vec<u8>),
        New(Box<sam_domain::new_project::Request>),
    }

    /// What the start read: the kept record (or why it could not be read) and each sample's bytes.
    struct Started {
        kept: Result<Option<String>, String>,
        /// A file the check page left for SAM.
        left: Option<(String, Vec<u8>)>,
        /// The schedule a link names (`?open=`), or why it did not come.
        linked: Option<Result<(String, Vec<u8>), String>>,
        samples: Vec<Result<Vec<u8>, String>>,
    }

    #[derive(Default)]
    struct State {
        loading: Option<Receiver<Started>>,
        sample_fetch: Option<(usize, Receiver<Result<Vec<u8>, String>>)>,
        /// The person has opened their own file or made their own project (kept in the record).
        own_started: bool,
        popup: Option<Popup>,
        waiting: Option<Waiting>,
        /// The person said yes: what opens now asks no more.
        replacing: bool,
        /// The open project is one of the samples, which nobody has to keep.
        sample_open: bool,
        /// A file dropped on the page or handed over by the viewer, until the start is done.
        brought: Option<(String, Vec<u8>)>,
        /// What was brought is the ready schedule a link names; then its project's ID until it is open. It is ours, so SAM schedules it as a sample.
        from_link: bool,
        ready_made: Option<String>,
        line: Option<String>,
        /// The open project and change stamp the analyses were last given (Window Analysis and Time Impact read it).
        held: Option<(String, u64)>,
        /// Writing to IndexedDB is allowed (the start is done and the browser keeps data for this page).
        ready: bool,
        /// The projects and change stamps the last frame saw.
        seen: Vec<(String, u64)>,
        /// When the latest change was seen (egui time).
        pending: Option<f64>,
        force_save: bool,
        confirm_start_over: bool,
        starting_over: bool,
        /// The red message showing and the (egui) time it was first seen, for `fade_stale_error`.
        error_seen: Option<(String, f64)>,
    }

    thread_local! {
        static MODE: Cell<Option<bool>> = const { Cell::new(None) };
        static WINDOW: Cell<bool> = const { Cell::new(false) };
        static OPENING_SAMPLE: Cell<bool> = const { Cell::new(false) };
        static LEAVING: Cell<bool> = const { Cell::new(false) };
        static STATE: RefCell<State> = RefCell::new(State::default());
        /// The page that gave a file to work on and wants it back (the practice job of the course "Scheduling Basics"), for "Hand In".
        static HANDS_TO: RefCell<Option<JsValue>> = const { RefCell::new(None) };
    }

    /// How long a red message may stay in the status line (seconds on the page's clock) before it is cleared.
    const STALE_ERROR_SECONDS: f64 = 12.;

    const NO_STORE: &str = "This browser would not keep your work for SAM (private browsing can do this). SAM works, but nothing is kept when you leave.";

    // ------------------------------------------------------------ the mode

    /// Reads the page's mode once (the first call); later calls keep the first answer.
    pub(crate) fn init() {
        if MODE.with(Cell::get).is_some() {
            return;
        }
        let attribute = web_sys::window()
.and_then(|window| window.document())
.and_then(|document| document.body())
.and_then(|body| body.get_attribute(MODE_ATTRIBUTE));
        let on = mode_from_attribute(attribute.as_deref());
        MODE.with(|mode| mode.set(Some(on)));
        let search = web_sys::window().and_then(|window| window.location().search().ok()).unwrap_or_default();
        WINDOW.with(|window| window.set(on && window_from_address(&search)));
        // The stand-in storage crate then answers "no workspace" in the try-out's words.
        sam_storage::set_tryout(on);
        if on {
            // Window Analysis and Time Impact read the files the person brought into the page.
            sam_commands::window_analysis::set_file_reader(|path| crate::files::read(path));
        }
    }

    /// Whether this page is the try-out.
    pub(crate) fn active() -> bool {
        MODE.with(Cell::get).unwrap_or(false)
    }

    /// Whether SAM is shown in a window on another page (`window_from_address`).
    pub(crate) fn in_window() -> bool {
        WINDOW.with(Cell::get)
    }

    /// The full try-out in a tab of its own, for a file or a project of the person's own.
    fn open_in_own_tab(ctx: &egui::Context) {
        ctx.open_url(egui::OpenUrl::new_tab("/try/"));
    }

    // ------------------------------------------------------------ the hooks

    fn raise(popup: Popup, line: String) {
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            state.popup = Some(popup);
            state.line = Some(line);
        });
    }

    /// The person opened their own file or made a new project: the first time only. Nothing stands in front of their schedule then:
    /// the strip under the menu offers to keep it (tryout_popups.rs).
    pub(crate) fn own_project_started() {
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            if !state.own_started {
                state.own_started = true;
                state.force_save = true;
                state.line = Some(OWN_PROJECT_LINE.to_owned());
            }
        });
    }

    /// Whether the open project is the person's own, and not a sample.
    pub(crate) fn own_project_open() -> bool {
        STATE.with(|state| {
            let state = state.borrow();
            state.own_started && !state.sample_open
        })
    }

    /// Leaves the person's project in this browser for the cloud site's pages, as `LEFT_FOR_THE_CLOUD` says. Nothing is sent.
    pub(crate) fn leave_for_the_cloud(file: &str, id: &str, name: &str, activities: usize, bytes: &[u8]) {
        let left = web_sys::js_sys::Object::new();
        let set = |key: &str, value: &JsValue| { let _ = web_sys::js_sys::Reflect::set(&left, &JsValue::from_str(key), value); };
        set("file", &JsValue::from_str(file));
        set("id", &JsValue::from_str(id));
        set("name", &JsValue::from_str(name));
        set("activities", &JsValue::from_f64(activities as f64));
        set("at", &web_sys::js_sys::Date::new_0().to_iso_string());
        set("bytes", &web_sys::js_sys::Uint8Array::from(bytes));
        // When this browser keeps nothing, the plans page opens all the same and names no schedule.
        spawn_local(async move { let _ = db_put_value(LEFT_FOR_THE_CLOUD, &left).await; });
    }

    /// The file the check page left, taken once.
    async fn take_left() -> Option<(String, Vec<u8>)> {
        let left = db_get_value(LEFT_FOR_SAM).await.ok().filter(|v| v.is_object())?;
        let _ = db_delete(LEFT_FOR_SAM).await;
        let field = |name: &str| web_sys::js_sys::Reflect::get(&left, &JsValue::from_str(name)).ok();
        let name = field("file")?.as_string().filter(|n| opens_at_once(n))?;
        Some((name, web_sys::js_sys::Uint8Array::new(&field("bytes")?).to_vec()))
    }

    /// The schedule the page's address names, fetched once: the address is plain again before SAM shows it, so loading the page again
    /// brings back the person's own work and not the file.
    async fn take_linked() -> Option<Result<(String, Vec<u8>), String>> {
        let window = web_sys::window()?;
        let (address, name) = schedule_from_address(&window.location().search().ok()?)?;
        if let (Ok(history), Ok(page)) = (window.history(), window.location().pathname()) {
            let _ = history.replace_state_with_url(&JsValue::NULL, "", Some(&page));
        }
        Some(match fetch_bytes(&address).await {
            Ok(bytes) if bytes.len() <= crate::files::MAX_UPLOAD_BYTES => Ok((name, bytes)),
            _ => Err(format!("{name} could not be fetched from samandsain.com. Open the link again, or open a file of your own.")),
        })
    }

    /// The person pressed Commit / Save (F10) in the try-out.
    pub(crate) fn save_requested() {
        raise(Popup::Save, if in_window() { WINDOW_LINE } else { SAVE_LINE }.to_owned());
    }

    /// Whether a file must stay here: in the try-out everything that would be a download (an export, a PDF, a report, a table) opens the
    /// pop-up instead, unless the pop-up itself is what hands it over (`leaving`).
    pub(crate) fn keeps_in() -> bool {
        let keeps = active() && !LEAVING.with(Cell::get);
        if keeps {
            save_requested();
        }
        keeps
    }

    /// Lets what `write` downloads go: the project beside the installer, and a problem report.
    pub(crate) fn leaving<T>(write: impl FnOnce() -> T) -> T {
        LEAVING.with(|on| on.set(true));
        let done = write();
        LEAVING.with(|on| on.set(false));
        done
    }

    /// Something the try-out locks (`what` starts the sentence, for example "Opening a shared project"). Returns the
    /// sentence so a flow can use it as its error.
    pub(crate) fn locked(what: &str) -> String {
        let line = locked_line(what);
        raise(Popup::Locked(what.to_owned()), line.clone());
        line
    }

    /// Whether opening `waiting` must wait for the person's word: it takes the place of their own project, which is kept nowhere
    /// but in this browser. The pop-up asks (tryout_popups.rs), and `replace` goes on.
    pub(crate) fn ask_before_replacing(app: &App, waiting: impl FnOnce() -> Waiting) -> bool {
        let ask = app.session.is_some() && STATE.with(|state| {
            let state = state.borrow();
            !state.replacing && state.own_started && !state.sample_open
        });
        if ask {
            let waiting = waiting();
            let name = match &waiting {
                Waiting::Document(document) => if document.name.trim().is_empty() { document.input.project.id.clone() } else { document.name.clone() },
                Waiting::Sample(index, _) => SAMPLES[*index].name.to_owned(),
                Waiting::New(request) => request.name.clone(),
            };
            STATE.with(|state| {
                let mut state = state.borrow_mut();
                state.waiting = Some(waiting);
                state.popup = Some(Popup::Replace(name));
            });
        }
        ask
    }

    /// The person's word on `Popup::Replace`: open what waits, or (false) keep the project that is open.
    pub(crate) fn replace(app: &mut App, ctx: &egui::Context, yes: bool) {
        let Some(waiting) = STATE.with(|state| state.borrow_mut().waiting.take()).filter(|_| yes) else {
            STATE.with(|state| state.borrow_mut().ready_made = None);
            return;
        };
        STATE.with(|state| state.borrow_mut().replacing = true);
        match waiting {
            Waiting::Document(document) => app.request(Action::ImportDocument(document), ctx),
            Waiting::Sample(index, bytes) => open_sample_bytes(app, ctx, index, bytes),
            Waiting::New(request) => {
                if let Err(error) = new_project(app, &request) {
                    app.report(Err(error));
                }
            }
        }
        STATE.with(|state| state.borrow_mut().replacing = false);
    }

    /// Whether the person has opened their own file or made their own project (the Install button then downloads it).
    pub(crate) fn own_started() -> bool {
        STATE.with(|state| state.borrow().own_started)
    }

    /// The pop-up waiting to be shown, if any.
    pub(crate) fn popup() -> Option<Popup> {
        STATE.with(|state| state.borrow().popup.clone())
    }

    /// The pop-up has been shown or dismissed.
    pub(crate) fn dismiss_popup() {
        STATE.with(|state| state.borrow_mut().popup = None);
    }

    /// Commands the try-out answers itself. True when `cmd` was handled (the caller does nothing more).
    pub(crate) fn intercept(app: &mut App, cmd: crate::menus::Cmd, ctx: &egui::Context) -> bool {
        use crate::menus::Cmd;
        if !active() {
            return false;
        }
        if in_window() && matches!(cmd, Cmd::Open | Cmd::Import | Cmd::New) {
            open_in_own_tab(ctx);
            return true;
        }
        let what = match cmd {
            // Every way a project leaves the browser starts here; what is written elsewhere (a report, a PDF) meets `keeps_in`.
            Cmd::Commit | Cmd::Export | Cmd::ExportSource | Cmd::SendProject | Cmd::ExportProgressSheet | Cmd::ExportToExcel => {
                save_requested();
                return true;
            }
            Cmd::Open => {
                // No workspace to open from: bringing a file is how a project comes in.
                app.run(Cmd::Import, ctx);
                return true;
            }
            Cmd::Refresh => {
                app.message = "Nothing to refresh: the project is held in this browser.".into();
                app.failure = false;
                return true;
            }
            Cmd::PrintSetup => {
                app.run(Cmd::PageSetup, ctx);
                return true;
            }
            Cmd::Exit => {
                app.message = "Close this browser tab to leave SAM. Your work is kept in this browser.".into();
                app.failure = false;
                return true;
            }
            _ => match locked_command(cmd) {
                Some(what) => what,
                None => return false,
            },
        };
        app.message = locked(what);
        app.failure = false;
        true
    }

    // ------------------------------------------------------------ opening projects

    /// The projects of an XER (a ZIP of one is unpacked) as documents, read the way the shared import reads them.
    fn documents_from_bytes(bytes: Vec<u8>, encoding: sam_exchange::TextEncoding) -> Result<Vec<sam_domain::workspace::ProjectDocument>, String> {
        let bytes = sam_exchange::xer_zip::unpack_if_zip(bytes)?;
        sam_exchange::check_incoming_xer(&bytes, Some(encoding))?;
        let previews = sam_exchange::project_import::preview_workspace(bytes, encoding, crate::exchange_formats_ui::default_context())?;
        for preview in &previews {
            sam_exchange::require_whole_file(&preview.report.notes)?;
        }
        Ok(previews.into_iter().map(|preview| preview.document).collect())
    }

    fn documents_from_xer(bytes: Vec<u8>) -> Result<Vec<sam_domain::workspace::ProjectDocument>, String> {
        documents_from_bytes(bytes, sam_exchange::TextEncoding::Windows1252)
    }

    /// The projects of a file by its name's ending: Microsoft Project's own.mpp and.mpx, else an XER or a ZIP of one.
    fn documents_from_file(name: &str, bytes: Vec<u8>) -> Result<Vec<sam_domain::workspace::ProjectDocument>, String> {
        use sam_exchange::msp_xml::Format;
        let kind = match name.rsplit_once('.').map(|(_, ending)| ending.to_ascii_lowercase()).as_deref() {
            Some("mpp") => Format::Mpp,
            Some("mpx") => Format::Mpx,
            _ => return documents_from_xer(bytes),
        };
        // Its dates move by themselves after a change, as they do in Microsoft Project (exchange_formats_ui.rs does the same).
        let context = sam_exchange::project_import::ImportContext { automatic_scheduling: true, ..crate::exchange_formats_ui::default_context() };
        sam_commands::msp_exchange::import_check(Format::of_file(&bytes, kind), bytes, context).map(|(imported, _)| vec![imported.document])
    }

    /// The Import window's Preview in the try-out: the chosen file (brought with Browse...) as one project. A file of
    /// several projects needs the workspace's import review, so it is locked here.
    pub(crate) fn import_xer_file(path: &std::path::Path, encoding: &str) -> Result<sam_domain::workspace::ProjectDocument, String> {
        let encoding = sam_exchange::TextEncoding::parse(encoding)?;
        let bytes = crate::files::read_xer(path)?;
        let mut documents = documents_from_bytes(bytes, encoding)?.into_iter();
        match (documents.next(), documents.next()) {
            (Some(document), None) => Ok(document),
            (Some(_), Some(_)) => Err(locked("Importing a file of several projects at once")),
            (None, _) => Err("The file holds no project. Nothing was imported.".into()),
        }
    }

    /// Several projects arriving together (a file of several): the try-out opens one project at a time.
    pub(crate) fn open_first(app: &mut App, documents: Vec<sam_domain::workspace::ProjectDocument>) -> Result<(), String> {
        let mut documents = documents.into_iter();
        match (documents.next(), documents.next()) {
            (Some(document), None) => app.stage_import(document),
            (Some(_), Some(_)) => Err(locked("Importing a file of several projects at once")),
            (None, _) => Err("No projects to import".into()),
        }
    }

    /// Called at the end of an import (App::stage_import): a project the person brought is their own; a sample is not.
    pub(crate) fn imported(app: &mut App) {
        let sample = OPENING_SAMPLE.with(Cell::get);
        STATE.with(|state| state.borrow_mut().sample_open = sample);
        if sample {
            return;
        }
        own_project_started();
        let ready = STATE.with(|state| state.borrow_mut().ready_made.take());
        let opened = app.session.as_ref().map(|session| (session.document().input.project.id.clone(), session.document().name.clone()));
        if let (Some(ready), Some((id, name))) = (ready, opened) && ready == id {
            let line = schedule_opened(app, &name);
            STATE.with(|state| state.borrow_mut().line = Some(line));
        }
    }

    // ------------------------------------------------------------ files that come by themselves

    /// Keeps a file dropped on the page or handed over by the viewer; `tick` opens it once SAM has started.
    pub(crate) fn bring(name: String, bytes: Vec<u8>) {
        STATE.with(|state| state.borrow_mut().brought = Some((name, bytes)));
    }

    fn open_brought(app: &mut App, ctx: &egui::Context, name: &str, bytes: Vec<u8>) {
        if in_window() {
            // It waits in this browser as the check page's file does, and the full try-out takes it.
            let left = web_sys::js_sys::Object::new();
            let _ = web_sys::js_sys::Reflect::set(&left, &JsValue::from_str("file"), &JsValue::from_str(name));
            let _ = web_sys::js_sys::Reflect::set(&left, &JsValue::from_str("bytes"), &web_sys::js_sys::Uint8Array::from(bytes.as_slice()));
            let ctx = ctx.clone();
            spawn_local(async move {
                if db_put_value(LEFT_FOR_SAM, &left).await.is_ok() {
                    open_in_own_tab(&ctx);
                    ctx.request_repaint();
                }
            });
            return;
        }
        let opened = documents_from_file(name, bytes).and_then(|documents| {
            let mut documents = documents.into_iter();
            match (documents.next(), documents.next()) {
                (Some(document), None) => Ok(document),
                (Some(_), Some(_)) => Err(locked("Importing a file of several projects at once")),
                (None, _) => Err("The file holds no project. Nothing was imported.".into()),
            }
        });
        let from_link = STATE.with(|state| std::mem::take(&mut state.borrow_mut().from_link));
        match opened {
            Ok(document) => {
                STATE.with(|state| state.borrow_mut().ready_made = from_link.then(|| document.input.project.id.clone()));
                app.request(Action::ImportDocument(Box::new(document)), ctx);
            }
            Err(error) => app.report(Err(format!("{name} could not be opened: {error}"))),
        }
    }

    /// The viewer on samandsain.com opens this page beside itself and hands over the file it shows, from one browser tab to the
    /// other, so the file never leaves the computer. This page says it is ready; the viewer answers with
    /// `{sam: "open", name, bytes}` (bytes an ArrayBuffer). One file is taken, and nothing from any other address. With `hand: true` it wants
    /// the finished schedule back: `hand_in`.
    fn listen_to_the_viewer(ctx: &egui::Context) {
        let Some(window) = web_sys::window() else { return };
        let Some(opener) = window.opener().ok().filter(|o| !o.is_null() && !o.is_undefined()) else { return };
        let (ctx, mut one) = (ctx.clone(), false);
        let taken = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |event: web_sys::MessageEvent| {
            let field = |name: &str| web_sys::js_sys::Reflect::get(&event.data(), &JsValue::from_str(name)).ok();
            if one || event.origin() != VIEWER || field("sam").and_then(|v| v.as_string()).as_deref() != Some("open") {
                return;
            }
            let name = field("name").and_then(|v| v.as_string()).filter(|n| opens_at_once(n));
            let bytes = field("bytes").and_then(|v| v.dyn_into::<web_sys::js_sys::ArrayBuffer>().ok());
            if let (Some(name), Some(bytes)) = (name, bytes)
                && bytes.byte_length() as usize <= crate::files::MAX_UPLOAD_BYTES
            {
                one = true;
                if field("hand").and_then(|v| v.as_bool()) == Some(true) {
                    HANDS_TO.with(|page| *page.borrow_mut() = web_sys::window().and_then(|w| w.opener().ok()).filter(|o| o.is_object()));
                }
                bring(name, web_sys::js_sys::Uint8Array::new(&bytes).to_vec());
                ctx.request_repaint();
            }
        });
        let _ = window.add_event_listener_with_callback("message", taken.as_ref().unchecked_ref());
        taken.forget();
        // The browser gives this to the opener only while it still shows a page of that address.
        let ready = web_sys::js_sys::Object::new();
        let _ = web_sys::js_sys::Reflect::set(&ready, &JsValue::from_str("sam"), &JsValue::from_str("ready"));
        if let Ok(post) = web_sys::js_sys::Reflect::get(&opener, &JsValue::from_str("postMessage"))
            && let Ok(post) = post.dyn_into::<web_sys::js_sys::Function>()
        {
            let _ = post.call2(&opener, &ready, &JsValue::from_str(VIEWER));
        }
    }

    /// Whether the page this file came from takes the finished schedule.
    pub(crate) fn hands_in() -> bool {
        HANDS_TO.with(|page| page.borrow().is_some())
    }

    /// Gives the schedule to the page it came from, from one browser tab to the other: `{sam: "handed", name, bytes}`. The browser delivers it
    /// only while that tab still shows a page of samandsain.com.
    pub(crate) fn hand_in(name: &str, bytes: &[u8]) -> Result<String, String> {
        const GONE: &str = "The page you came from is closed. Open the exercise there again.";
        let page = HANDS_TO.with(|page| page.borrow().clone()).ok_or(GONE)?;
        let of = |key: &str| web_sys::js_sys::Reflect::get(&page, &JsValue::from_str(key)).ok();
        if of("closed").and_then(|v| v.as_bool()) != Some(false) { return Err(GONE.into()); }
        let post = of("postMessage").and_then(|v| v.dyn_into::<web_sys::js_sys::Function>().ok()).ok_or(GONE)?;
        let handed = web_sys::js_sys::Object::new();
        let set = |key: &str, value: &JsValue| { let _ = web_sys::js_sys::Reflect::set(&handed, &JsValue::from_str(key), value); };
        set("sam", &JsValue::from_str("handed"));
        set("name", &JsValue::from_str(name));
        set("bytes", &web_sys::js_sys::Uint8Array::from(bytes).buffer());
        post.call2(&page, &handed, &JsValue::from_str(VIEWER)).map_err(|_| GONE.to_owned())?;
        Ok("Handed in. The page you came from has your schedule.".into())
    }

    /// File > New in the try-out, after the wizard's review: the new project opens in memory.
    /// False: it waits for the person's word (`ask_before_replacing`).
    pub(crate) fn new_project(app: &mut App, request: &sam_domain::new_project::Request) -> Result<bool, String> {
        if ask_before_replacing(app, || Waiting::New(Box::new(request.clone()))) {
            return Ok(false);
        }
        let state = sam_commands::new_project::state(request)?;
        let session = Session::new(state.document)?;
        app.open_projects = Default::default();
        app.show_local_session(session);
        app.message = format!("Created {}. It is kept in this browser as you work.", request.id);
        app.failure = false;
        STATE.with(|state| state.borrow_mut().sample_open = false);
        own_project_started();
        Ok(true)
    }

    /// The wizard's review lines for a new project (nothing is saved by it).
    pub(crate) fn preview_new_project(request: &sam_domain::new_project::Request) -> Result<sam_domain::new_project::Preview, String> {
        sam_commands::new_project::state(request)?;
        let lines = vec![
            format!("Project {} \u{b7} {}", request.id, request.name),
            format!("Planned Start and initial Data Date: {}", request.planned_start),
            format!("Must Finish By: {}", request.must_finish_by.as_deref().unwrap_or("None")),
            "It is kept in this browser as you work.".to_owned(),
        ];
        let preview_sha256 = sam_domain::sha256(lines.join("\n").as_bytes());
        Ok(sam_domain::new_project::Preview { lines, preview_sha256 })
    }

    /// Opens a sample from its bytes and schedules it.
    fn open_sample_bytes(app: &mut App, ctx: &egui::Context, index: usize, bytes: Vec<u8>) {
        if ask_before_replacing(app, || Waiting::Sample(index, bytes.clone())) {
            return;
        }
        let name = SAMPLES[index].name;
        let document = match documents_from_xer(bytes).and_then(|docs| docs.into_iter().next().ok_or_else(|| "The sample holds no project.".to_owned())) {
            Ok(document) => document,
            Err(error) => {
                app.report(Err(format!("{name} could not be opened: {error}")));
                return;
            }
        };
        let id = document.input.project.id.clone();
        OPENING_SAMPLE.with(|flag| flag.set(true));
        app.request(Action::ImportDocument(Box::new(document)), ctx);
        OPENING_SAMPLE.with(|flag| flag.set(false));
        let opened = app.session.as_ref().is_some_and(|session| session.document().input.project.id == id);
        if !opened {
            return;
        }
        app.message = schedule_opened(app, name);
        app.failure = false;
    }

    /// A sample, or the ready schedule of a link, is scheduled as it opens. Gives the line that says so.
    fn schedule_opened(app: &mut App, name: &str) -> String {
        let scheduled = app.session.as_mut().map(Session::schedule);
        app.refresh_rows();
        match scheduled {
            Some(Ok(())) | None => format!("{name} is open and scheduled. Everything here works on your own copy, kept in this browser."),
            Some(Err(error)) => format!("{name} is open. It could not be scheduled yet: {error}"),
        }
    }

    /// File > Samples: opens sample `index` (fetched from the page's examples folder when not held yet).
    pub(crate) fn open_sample(app: &mut App, ctx: &egui::Context, index: usize) {
        let Some(sample) = SAMPLES.get(index) else { return };
        if let Ok(bytes) = crate::files::read(crate::files::upload_path(sample.file)) {
            open_sample_bytes(app, ctx, index, bytes);
            return;
        }
        let address = sample_address(sample);
        match crate::jobs::spawn("tryout-sample", ctx, async move { fetch_bytes(&address).await }) {
            Ok(receiver) => {
                STATE.with(|state| state.borrow_mut().sample_fetch = Some((index, receiver)));
                app.message = format!("Opening {}\u{2026}", sample.name);
                app.failure = false;
            }
            Err(error) => app.report(Err(format!("The sample could not be fetched: {error}"))),
        }
    }

    // ------------------------------------------------------------ the browser's storage and files

    use crate::browser_storage::fetch_bytes;

    /// Waits for an IndexedDB request and gives its result.
    async fn request_result(request: &web_sys::IdbRequest) -> Result<JsValue, String> {
        let promise = web_sys::js_sys::Promise::new(&mut |resolve, reject| {
            let source = request.clone();
            let done = Closure::once(move |_event: web_sys::Event| {
                let _ = resolve.call1(&JsValue::NULL, &source.result().unwrap_or(JsValue::UNDEFINED));
            });
            let failed = Closure::once(move |_event: web_sys::Event| {
                let _ = reject.call1(&JsValue::NULL, &JsValue::from_str("failed"));
            });
            request.set_onsuccess(Some(done.as_ref().unchecked_ref()));
            request.set_onerror(Some(failed.as_ref().unchecked_ref()));
            done.forget();
            failed.forget();
        });
        JsFuture::from(promise).await.map_err(|_| NO_STORE.to_owned())
    }

    /// Waits for an IndexedDB transaction to finish (the write is then kept).
    async fn transaction_done(transaction: &web_sys::IdbTransaction) -> Result<(), String> {
        let promise = web_sys::js_sys::Promise::new(&mut |resolve, reject| {
            let reject_again = reject.clone();
            let done = Closure::once(move |_event: web_sys::Event| {
                let _ = resolve.call0(&JsValue::NULL);
            });
            let failed = Closure::once(move |_event: web_sys::Event| {
                let _ = reject.call1(&JsValue::NULL, &JsValue::from_str("failed"));
            });
            let stopped = Closure::once(move |_event: web_sys::Event| {
                let _ = reject_again.call1(&JsValue::NULL, &JsValue::from_str("stopped"));
            });
            transaction.set_oncomplete(Some(done.as_ref().unchecked_ref()));
            transaction.set_onerror(Some(failed.as_ref().unchecked_ref()));
            transaction.set_onabort(Some(stopped.as_ref().unchecked_ref()));
            done.forget();
            failed.forget();
            stopped.forget();
        });
        JsFuture::from(promise).await.map(|_| ()).map_err(|_| NO_STORE.to_owned())
    }

    async fn open_db() -> Result<web_sys::IdbDatabase, String> {
        let factory = web_sys::window()
.and_then(|window| window.indexed_db().ok().flatten())
.ok_or_else(|| NO_STORE.to_owned())?;
        let request = factory.open_with_u32(DB_NAME, DB_VERSION).map_err(|_| NO_STORE.to_owned())?;
        let source = request.clone();
        let upgrade = Closure::once(move |_event: web_sys::Event| {
            if let Ok(result) = source.result()
                && let Ok(db) = result.dyn_into::<web_sys::IdbDatabase>()
            {
                let _ = db.create_object_store(STORE);
            }
        });
        request.set_onupgradeneeded(Some(upgrade.as_ref().unchecked_ref()));
        upgrade.forget();
        let result = request_result(&request).await?;
        result.dyn_into::<web_sys::IdbDatabase>().map_err(|_| NO_STORE.to_owned())
    }

    async fn db_get(key: &str) -> Result<Option<String>, String> {
        Ok(db_get_value(key).await?.as_string())
    }

    async fn db_get_value(key: &str) -> Result<JsValue, String> {
        let db = open_db().await?;
        let transaction = db.transaction_with_str(STORE).map_err(|_| NO_STORE.to_owned())?;
        let store = transaction.object_store(STORE).map_err(|_| NO_STORE.to_owned())?;
        let request = store.get(&JsValue::from_str(key)).map_err(|_| NO_STORE.to_owned())?;
        let value = request_result(&request).await;
        db.close();
        value
    }

    async fn db_put(key: &str, value: &str) -> Result<(), String> {
        db_put_value(key, &JsValue::from_str(value)).await
    }

    async fn db_put_value(key: &str, value: &JsValue) -> Result<(), String> {
        let db = open_db().await?;
        let transaction = db
.transaction_with_str_and_mode(STORE, web_sys::IdbTransactionMode::Readwrite)
.map_err(|_| NO_STORE.to_owned())?;
        let store = transaction.object_store(STORE).map_err(|_| NO_STORE.to_owned())?;
        store.put_with_key(value, &JsValue::from_str(key)).map_err(|_| NO_STORE.to_owned())?;
        let done = transaction_done(&transaction).await;
        db.close();
        done
    }

    async fn db_delete(key: &str) -> Result<(), String> {
        let db = open_db().await?;
        let transaction = db
.transaction_with_str_and_mode(STORE, web_sys::IdbTransactionMode::Readwrite)
.map_err(|_| NO_STORE.to_owned())?;
        let store = transaction.object_store(STORE).map_err(|_| NO_STORE.to_owned())?;
        store.delete(&JsValue::from_str(key)).map_err(|_| NO_STORE.to_owned())?;
        let done = transaction_done(&transaction).await;
        db.close();
        done
    }

    // ------------------------------------------------------------ start

    /// Starts the try-out: no sign-in. Reads what this browser kept and fetches the samples as one job; `tick` finishes
    /// the start when the job answers.
    pub(crate) fn start(app: &mut App, ctx: &egui::Context) {
        // There is no workspace to read preferences from: durations show in days, as in every new workspace, and not in hours
        // beside a Status form in days.
        crate::rate_display::set_display(&Default::default(), &sam_domain::admin_preferences::Settings::default().time_periods);
        let job = async move {
            let window = in_window();
            let kept = if window { Ok(None) } else { db_get(KEY).await };
            let left = if window { None } else { take_left().await };
            let linked = if window { None } else { take_linked().await };
            let mut samples = Vec::new();
            for sample in &SAMPLES {
                samples.push(fetch_bytes(&sample_address(sample)).await);
            }
            Started { kept, left, linked, samples }
        };
        match crate::jobs::spawn("tryout-start", ctx, job) {
            Ok(receiver) => STATE.with(|state| state.borrow_mut().loading = Some(receiver)),
            Err(error) => app.report(Err(format!("SAM could not start the try-out: {error}"))),
        }
        app.message = "Opening the sample\u{2026}".into();
        app.failure = false;
    }

    /// Puts a record's projects back (the active one shown, the others held open).
    fn restore(app: &mut App, kept: &Kept) -> Result<(), String> {
        let mut sessions = Vec::new();
        for project in &kept.projects {
            let state: sam_domain::workspace::ProjectState = serde_json::from_str(&project.state).map_err(|e| e.to_string())?;
            sessions.push((project.id.clone(), Session::from_persisted_state(state, project.revision)?));
        }
        if sessions.is_empty() {
            return Err("Nothing was kept.".into());
        }
        let at = sessions.iter().position(|(id, _)| *id == kept.active).unwrap_or(0);
        let (_, active) = sessions.remove(at);
        app.open_projects = Default::default();
        for (id, session) in sessions {
            app.open_projects.other.insert(id, session);
        }
        app.show_local_session(active);
        Ok(())
    }

    fn finish_start(app: &mut App, ctx: &egui::Context, started: Started) {
        for (sample, bytes) in SAMPLES.iter().zip(started.samples) {
            if let Ok(bytes) = bytes {
                crate::files::keep_upload(sample.file, bytes);
            }
        }
        // In a window on another page nothing is kept.
        let storage_ok = started.kept.is_ok() && !in_window();
        let mut note = started.kept.as_ref().err().cloned();
        let mut restored = false;
        if let Ok(Some(text)) = &started.kept {
            match decode_record(text).and_then(|kept| restore(app, &kept).map(|()| kept)) {
                Ok(kept) => {
                    STATE.with(|state| state.borrow_mut().own_started = kept.own_started);
                    app.message = "Welcome back. Your work is restored from this browser.".into();
                    app.failure = false;
                    restored = true;
                }
                Err(error) => note = Some(format!("{error} SAM opened the sample instead.")),
            }
        }
        if !restored {
            open_sample(app, ctx, 0);
        }
        if let Some(note) = note {
            app.message = note;
        }
        let seen = fingerprint(app);
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            state.ready = storage_ok;
            state.seen = seen;
        });
        if let Some((name, bytes)) = started.left {
            bring(name, bytes);
        }
        match started.linked {
            Some(Ok((name, bytes))) => {
                STATE.with(|state| state.borrow_mut().from_link = true);
                bring(name, bytes);
            }
            Some(Err(error)) => app.report(Err(error)),
            None => {}
        }
        listen_to_the_viewer(ctx);
    }

    // ------------------------------------------------------------ keeping work

    /// Each open project's ID and change stamp: it moves when the project changes.
    fn fingerprint(app: &App) -> Vec<(String, u64)> {
        let mut out = Vec::new();
        if let Some(session) = &app.session {
            out.push((session.document().input.project.id.clone(), session.change_stamp()));
        }
        for (id, session) in &app.open_projects.other {
            out.push((id.clone(), session.change_stamp()));
        }
        out
    }

    /// The open projects as the record kept in IndexedDB.
    fn collect(app: &App, own_started: bool) -> Kept {
        let mut projects = Vec::new();
        let mut add = |id: &str, session: &Session| {
            if let Ok(state) = serde_json::to_string(session.state()) {
                projects.push(KeptProject { id: id.to_owned(), revision: session.revision(), state });
            }
        };
        let mut active = String::new();
        if let Some(session) = &app.session {
            active = session.document().input.project.id.clone();
            add(&active, session);
        }
        for (id, session) in &app.open_projects.other {
            add(id, session);
        }
        Kept { active, own_started, projects }
    }

    fn autosave(app: &mut App, ctx: &egui::Context) {
        let now = ctx.input(|input| input.time);
        let (ready, starting_over) = STATE.with(|state| {
            let state = state.borrow();
            (state.ready, state.starting_over)
        });
        if !ready || starting_over {
            return;
        }
        let current = fingerprint(app);
        let due = STATE.with(|state| {
            let mut state = state.borrow_mut();
            if current != state.seen || state.force_save {
                state.seen = current;
                state.force_save = false;
                state.pending = Some(now);
            }
            match state.pending {
                Some(at) if save_due(at, now) => {
                    state.pending = None;
                    Some(state.own_started)
                }
                Some(_) => {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(SAVE_DELAY_SECONDS));
                    None
                }
                None => None,
            }
        });
        if let Some(own_started) = due {
            let text = encode_record(&collect(app, own_started));
            spawn_local(async move {
                if let Err(error) = db_put(KEY, &text).await {
                    STATE.with(|state| state.borrow_mut().line = Some(error));
                }
            });
        }
    }

    /// Called every frame by App::ui in the try-out: finishes the start, finishes a sample fetch, shows the one-line
    /// notices and keeps the work.
    pub(crate) fn tick(app: &mut App, ctx: &egui::Context) {
        if !active() {
            return;
        }
        let started = STATE.with(|state| state.borrow().loading.as_ref().map(|receiver| receiver.try_recv()));
        match started {
            Some(Ok(started)) => {
                STATE.with(|state| state.borrow_mut().loading = None);
                finish_start(app, ctx, started);
            }
            Some(Err(TryRecvError::Disconnected)) => {
                STATE.with(|state| state.borrow_mut().loading = None);
                app.report(Err("SAM could not open the sample. Reload the page.".into()));
            }
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        let fetched = STATE.with(|state| state.borrow().sample_fetch.as_ref().map(|(index, receiver)| (*index, receiver.try_recv())));
        match fetched {
            Some((index, Ok(answer))) => {
                STATE.with(|state| state.borrow_mut().sample_fetch = None);
                match answer {
                    Ok(bytes) => {
                        crate::files::keep_upload(SAMPLES[index].file, bytes.clone());
                        open_sample_bytes(app, ctx, index, bytes);
                    }
                    Err(error) => app.report(Err(error)),
                }
            }
            Some((_, Err(TryRecvError::Disconnected))) => {
                STATE.with(|state| state.borrow_mut().sample_fetch = None);
                app.report(Err("The sample could not be fetched.".into()));
            }
            Some((_, Err(TryRecvError::Empty))) | None => {}
        }
        let brought = STATE.with(|state| {
            let mut state = state.borrow_mut();
            // One question at a time: a file that comes while SAM asks something waits.
            if state.loading.is_none() && state.popup.is_none() { state.brought.take() } else { None }
        });
        if let Some((name, bytes)) = brought {
            open_brought(app, ctx, &name, bytes);
        }
        if let Some(line) = STATE.with(|state| state.borrow_mut().line.take()) {
            app.message = line;
            app.failure = false;
        }
        plain_message(app);
        fade_stale_error(app, ctx);
        hold_open_project(app);
        autosave(app, ctx);
    }

    /// A red message does not stay for ever: after a while with the same words showing, the line is cleared, so an old
    /// error is not left beside later work.
    fn fade_stale_error(app: &mut App, ctx: &egui::Context) {
        let now = ctx.input(|input| input.time);
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            if !app.failure || app.message.is_empty() {
                state.error_seen = None;
                return;
            }
            let same = state.error_seen.as_ref().is_some_and(|(text, _)| *text == app.message);
            if !same {
                state.error_seen = Some((app.message.clone(), now));
                ctx.request_repaint_after(std::time::Duration::from_secs(STALE_ERROR_SECONDS as u64 + 1));
                return;
            }
            let since = state.error_seen.as_ref().map_or(now, |(_, since)| *since);
            if now - since >= STALE_ERROR_SECONDS {
                app.message.clear();
                app.failure = false;
                state.error_seen = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs(1));
            }
        });
    }

    /// Whatever put a sentence in the status line, the person in the try-out never reads about a workspace or a server:
    /// the desktop's words for those become the try-out's sentence (with its pop-up), and a "not part of the try-out"
    /// sentence from the stand-in crates raises the pop-up once and is not shown in red.
    fn plain_message(app: &mut App) {
        // The error a window shows inside itself reads the same way.
        if app.dialog_error.as_deref().is_some_and(|text| mentions_workspace_or_server(text) && !text.contains(LOCKED_MARK)) {
            app.dialog_error = Some(locked("Using this feature"));
        }
        // A file that stayed here is no error: its pop-up is open.
        if app.dialog_error.as_deref().is_some_and(|text| text.contains(STAYS_LINE)) {
            app.dialog_error = None;
        }
        if app.message.contains(STAYS_LINE) {
            app.message = if in_window() { WINDOW_LINE } else { SAVE_LINE }.to_owned();
            app.failure = false;
        }
        if app.message.is_empty() {
            return;
        }
        if mentions_workspace_or_server(&app.message) && !app.message.contains(LOCKED_MARK) {
            app.message = locked("Using this feature");
            app.failure = false;
            return;
        }
        if app.message.contains(LOCKED_MARK) {
            // Replace the store marker so the same message opens the pop-up only once.
            let what = app.message.split(LOCKED_MARK).next().unwrap_or("Using this feature").to_owned();
            let line = locked_line(&what);
            raise(Popup::Locked(what), line.clone());
            app.message = line;
            app.failure = false;
            return;
        }
        // Last, because it is in the language spoken from here on.
        let kept_words = tryout_words(&app.message);
        if kept_words != app.message { app.message = kept_words; }
    }

    /// Gives the analyses (Window Analysis, Time Impact) the open project as it is now, when it has changed: with no
    /// workspace, "the open project" is the page's own copy.
    fn hold_open_project(app: &mut App) {
        let now = app.session.as_ref().map(|session| (session.document().input.project.id.clone(), session.change_stamp()));
        let (changed, other_project) = STATE.with(|state| {
            let mut state = state.borrow_mut();
            if state.held == now {
                (false, false)
            } else {
                let other = state.held.as_ref().map(|(id, _)| id) != now.as_ref().map(|(id, _)| id);
                state.held = now;
                (true, other)
            }
        });
        if changed {
            sam_commands::window_analysis::hold_open_project(app.session.as_ref().map(|session| session.state().clone()));
            // The Projects window lists the project held in memory (there is no workspace to list).
            if other_project {
                app.projects = Default::default();
            }
            app.update_open_project_row();
        }
    }

    // ------------------------------------------------------------ File menu

    /// The try-out's own rows at the end of the File menu: Samples, and Start over.
    pub(crate) fn file_menu_rows(app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.separator();
        ui.menu_button(tr("Samples"), |ui| {
            for (index, sample) in SAMPLES.iter().enumerate() {
                if ui.button(sample.name).clicked() {
                    ui.close();
                    open_sample(app, ctx, index);
                }
            }
        });
        let confirming = STATE.with(|state| state.borrow().confirm_start_over);
        let caption = if confirming { "Start over: choose again to clear this browser's copy" } else { "Start over\u{2026}" };
        if ui.button(told(caption)).clicked() {
            ui.close();
            if in_window() { open_sample(app, ctx, 0) } else { start_over(app) }
        }
    }

    /// File > Start over: the first choice asks, the second clears what this browser kept and reloads the page, which
    /// opens the sample again.
    fn start_over(app: &mut App) {
        let confirmed = STATE.with(|state| std::mem::replace(&mut state.borrow_mut().confirm_start_over, true));
        if !confirmed {
            app.message = "Choose File > Start over again to clear everything this browser keeps for SAM. Nothing is cleared yet.".into();
            app.failure = false;
            return;
        }
        STATE.with(|state| state.borrow_mut().starting_over = true);
        app.message = "Clearing what this browser kept\u{2026}".into();
        app.failure = false;
        spawn_local(async move {
            let _ = db_delete(KEY).await;
            if let Some(window) = web_sys::window() {
                let _ = window.location().reload();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mode_is_on_only_for_the_tryout_value() {
        assert!(mode_from_attribute(Some("tryout")));
        assert!(mode_from_attribute(Some("  TryOut ")));
        assert!(!mode_from_attribute(None));
        assert!(!mode_from_attribute(Some("")));
        assert!(!mode_from_attribute(Some("try")));
        assert!(!mode_from_attribute(Some("server")));
    }

    #[test]
    fn a_window_on_another_page_is_named_by_the_address() {
        for yes in ["?window", "?window=1", "?a=b&window"] {
            assert!(window_from_address(yes), "{yes}");
        }
        for no in ["", "?", "?windows", "?a=window"] {
            assert!(!window_from_address(no), "{no}");
        }
    }

    #[test]
    fn the_sample_list_names_the_two_maple_grove_files() {
        assert_eq!(SAMPLES.len(), 2);
        assert_eq!(SAMPLES[0].file, "Maple Grove - 1 March.xer");
        assert_eq!(SAMPLES[1].file, "Maple Grove - 29 March.xer");
        for sample in &SAMPLES {
            assert!(sample.file.ends_with(".xer"));
            assert!(!sample.name.is_empty());
        }
    }

    #[test]
    fn a_sample_is_fetched_from_the_pages_own_examples_folder() {
        assert_eq!(sample_address(&SAMPLES[0]), "examples/Maple%20Grove%20-%201%20March.xer");
        assert_eq!(encode_file_name("a b,c.xer"), "a%20b%2Cc.xer");
        assert_eq!(encode_file_name("plain-name_1.xer"), "plain-name_1.xer");
    }

    fn kept() -> Kept {
        Kept {
            active: "MG1".into(),
            own_started: true,
            projects: vec![
                KeptProject { id: "MG1".into(), revision: 3, state: "{\"a\":\"quote \\\" and \\\\ slash\"}".into() },
                KeptProject { id: "MG2".into(), revision: 0, state: "{}".into() },
            ],
        }
    }

    #[test]
    fn a_file_that_comes_by_itself_opens_when_it_is_an_xer() {
        for name in ["Tower.xer", "TOWER.XER", "a.b.zip", "House.mpp", "Old.MPX"] {
            assert!(opens_at_once(name), "{name}");
        }
        for name in ["Tower.xml", "xer", "Tower", "Tower.xer.exe", ""] {
            assert!(!opens_at_once(name), "{name}");
        }
        assert_eq!(VIEWER, "https://samandsain.com");
    }

    #[test]
    fn a_link_opens_only_a_schedule_of_the_companys_own_site() {
        let road = Some(("https://samandsain.com/assets/templates/road-job.xer".to_owned(), "road-job.xer".to_owned()));
        for link in ["?open=/assets/templates/road-job.xer", "?a=b&open=%2Fassets%2Ftemplates%2froad-job.xer"] {
            assert_eq!(schedule_from_address(link), road, "{link}");
        }
        for no in ["", "?open", "?open=", "?open=/assets/", "?open=road-job.xer", "?open=/other/road-job.xer", "?open=/assets/readme.txt",
            "?open=https://example.com/assets/a.xer", "?open=//example.com/assets/a.xer", "?open=/assets//example.com/a.xer", "?open=/assets/../private/a.xer",
            "?open=/assets/%2e%2e/a.xer", "?open=/assets/a%00.xer", "?open=/assets/a.xer#b", "?open=/assets/a.xer?b=c.xer", "?open=/assets\\a.xer",
            "?open=/assets/@example.com/a.xer", "?open=/assets/a.xer&open=/assets/b.xer", "?reopen=/assets/a.xer"] {
            assert_eq!(schedule_from_address(no), None, "{no}");
        }
    }

    #[test]
    fn the_kept_record_reads_back_exactly() {
        let record = kept();
        assert_eq!(decode_record(&encode_record(&record)), Ok(record));
    }

    #[test]
    fn the_kept_record_names_its_format_and_version() {
        let value: serde_json::Value = serde_json::from_str(&encode_record(&kept())).unwrap();
        assert_eq!(value["format"], RECORD_FORMAT);
        assert_eq!(value["version"], RECORD_VERSION);
        assert_eq!(DB_NAME, "sam-tryout");
        assert_eq!(KEY, "state");
    }

    #[test]
    fn a_record_that_is_not_samss_or_is_another_version_is_refused() {
        assert!(decode_record("not json").is_err());
        assert!(decode_record("{}").is_err());
        assert!(decode_record("{\"format\":\"other\",\"version\":1,\"projects\":[]}").is_err());
        let newer = encode_record(&kept()).replace("\"version\":1", "\"version\":2");
        assert!(decode_record(&newer).unwrap_err().contains("another version"));
        let broken = "{\"format\":\"sam-tryout\",\"version\":1,\"projects\":[{\"id\":\"A\"}]}";
        assert!(decode_record(broken).is_err());
    }

    #[test]
    fn an_empty_record_has_no_projects() {
        let empty = Kept { active: String::new(), own_started: false, projects: vec![] };
        assert_eq!(decode_record(&encode_record(&empty)), Ok(empty));
    }

    #[test]
    fn a_change_is_written_after_the_delay_not_before() {
        assert!(!save_due(10.0, 10.0));
        assert!(!save_due(10.0, 11.4));
        assert!(save_due(10.0, 11.5));
        assert!(save_due(10.0, 30.0));
    }

    #[test]
    fn the_desktops_words_about_a_workspace_or_server_are_caught() {
        assert!(mentions_workspace_or_server("No workspace is open"));
        assert!(mentions_workspace_or_server("Open a workspace first: the calendars are kept in it."));
        assert!(mentions_workspace_or_server("There is no local workspace in the browser."));
        assert!(mentions_workspace_or_server("Sign in to the server first (File > Open Shared Project...)."));
        assert!(!mentions_workspace_or_server("Scheduled. Review Status, then F10 commits the results."));
        assert!(!mentions_workspace_or_server(&locked_line("Workspaces and backups")));
        assert!(!locked_line("X").contains(LOCKED_MARK));
    }

    #[test]
    fn the_commands_the_tryout_leaves_out_are_named_and_the_others_work() {
        use crate::menus::Cmd;
        assert_eq!(locked_command(Cmd::OpenShared), Some("Opening a shared project"));
        assert!(locked_command(Cmd::ManageAccounts).is_some());
        assert!(locked_command(Cmd::Schedule).is_none());
        assert!(locked_command(Cmd::LevelResources).is_none());
        assert!(locked_command(Cmd::TimeImpact).is_none());
        assert!(locked_command(Cmd::WindowAnalysis).is_none());
        assert!(locked_command(Cmd::CheckSchedule).is_none());
    }

    #[test]
    fn the_desktops_commit_words_become_kept_in_this_browser() {
        for (desktop, here) in [
            ("Scheduled. Review Status, then F10 commits the results.", "Scheduled. Your work is kept in this browser."),
            ("Layout applied. Commit to keep it.", "Layout applied. Your work is kept in this browser."),
            ("Code changed. Commit saves it; Undo and Redo are available.", "Code changed. Undo and Redo are available. Your work is kept in this browser."),
            ("Calendar assigned. F9 recalculates; F10 commits.", "Calendar assigned. F9 recalculates. Your work is kept in this browser."),
            ("Document removed; Commit saves", "Document removed. Your work is kept in this browser."),
            ("Commit saves the inputs; a preview changes nothing.", "A preview changes nothing. Your work is kept in this browser."),
            ("Scheduled 3 projects. F10 commits their results together.", "Scheduled 3 projects. Your work is kept in this browser."),
            ("Commit to keep it.", "Your work is kept in this browser."),
            ("Nothing to say.", "Nothing to say."),
        ] {
            assert_eq!(tryout_words(desktop), here);
        }
    }

    /// Every status line of SAM's that speaks of Commit, in every language: what is left of it is that language's, and so is what is said
    /// instead. A line whose translation has other parts than the English one would tell the person to commit.
    #[test]
    fn what_the_tryout_says_instead_of_commit_is_said_in_every_language() {
        let texts: Vec<String> = include_str!("../../../crates/lang/lang/es.txt").replace("\r\n", "\n").split("\n\n")
.filter_map(|entry| entry.lines().find(|l| !l.is_empty() && !l.starts_with("# name: ")))
            // The long ones are paragraphs of windows, not lines of the status bar.
.filter(|l| l.len() < 200 && COMMITS.iter().any(|mark| l.contains(mark))).map(|l| l.replace("{}", "A1010").replace("\\n", "\n")).collect();
        assert!(texts.len() > 120, "{}", texts.len());
        let mut wrong = vec![];
        for language in crate::lang::LANGUAGES.iter().filter(|l| **l != crate::lang::ENGLISH) {
            crate::lang::speak(language.code);
            if !crate::lang::has(KEPT) { wrong.push(format!("{}: {KEPT}", language.code)); }
            for text in &texts {
                let told = crate::lang::answer(text);
                if told == *text || without_commit(text, &told).is_none() { wrong.push(format!("{}: {text} | {told}", language.code)); }
            }
        }
        crate::lang::speak("en");
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// The sentences the try-out has of its own.
    #[test]
    fn the_tryouts_own_sentences_have_words_in_every_language() {
        let own = [SAVE_LINE, WINDOW_LINE, OWN_PROJECT_LINE, STAYS_LINE, KEPT];
        let locks = [SHARED_PROJECT, ACCOUNTS, ACCESS, UNDO_IMPORT, IMPORT_OBS, WEBSITE, DATABASE, OFFLINE, AGENT, COPY_DELETE, REFLECTIONS, TIMESHEETS, "Using this feature", "Using revision history", "Using the administration settings", "Setting user preferences", "Importing a file of several projects at once"];
        let english: Vec<String> = locks.iter().map(|what| locked_line(what)).collect();
        let mut wrong = vec![];
        for language in crate::lang::LANGUAGES.iter().filter(|l| **l != crate::lang::ENGLISH) {
            crate::lang::speak(language.code);
            wrong.extend(own.iter().filter(|line| crate::lang::answer(line) == **line).map(|line| format!("{}: {line}", language.code)));
            wrong.extend(locks.iter().zip(&english).filter(|(what, line)| { let said = locked_line(what); said == **line || said.contains(**what) }).map(|(_, line)| format!("{}: {line}", language.code)));
        }
        crate::lang::speak("en");
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn every_locked_name_reads_as_a_subject_that_takes_one_verb() {
        use crate::menus::Cmd;
        for cmd in [Cmd::ManageAccounts, Cmd::Currencies, Cmd::Timesheets, Cmd::AdminPreferences, Cmd::ProjectCopyDelete] {
            let what = locked_command(cmd).unwrap();
            assert!(!what.contains("workspace"), "{what}");
            assert!(what.split(' ').next().unwrap_or("").ends_with("ing"), "{what}");
        }
    }

    #[test]
    fn the_cloud_comes_first_wherever_it_has_the_feature_and_is_not_promised_where_it_has_not() {
        use crate::menus::Cmd;
        use crate::tryout_popups::{Action, words};
        let offers = |cmd| words(locked_kind(locked_command(cmd).unwrap())).actions.iter().map(|a| a.0).collect::<Vec<_>>();
        for cmd in [Cmd::OpenShared, Cmd::ManageAccounts, Cmd::ProjectAccess, Cmd::WorkOffline, Cmd::Timesheets] {
            assert!(locked_line(locked_command(cmd).unwrap()).ends_with("comes with SAM Cloud."));
            assert_eq!(offers(cmd), [Action::Cloud]);
        }
        for cmd in [Cmd::BackupWorkspace, Cmd::Currencies, Cmd::UserPreferences, Cmd::RevisionHistory, Cmd::ConnectAiAgent] {
            assert_eq!(offers(cmd), [Action::Cloud, Action::Install]);
        }
        for cmd in [Cmd::Website, Cmd::DatabaseConnectionSettings, Cmd::UndoLastImport, Cmd::ImportObsXer, Cmd::Reflections, Cmd::ProjectCopyDelete] {
            assert!(locked_line(locked_command(cmd).unwrap()).ends_with("comes with the app."));
            assert_eq!(offers(cmd), [Action::Install]);
        }
        assert_eq!(locked_line(AGENT), "Connect an AI agent.");
        assert_eq!(locked_line("Using this feature"), "Using this feature comes with the full SAM.");
    }
}
