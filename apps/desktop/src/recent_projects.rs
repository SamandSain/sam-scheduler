//! File > Recent Projects kept between sessions. The 25.12 release lists the user's last opened projects, newest
//! File > Recent Projects > "1 EC00515"... "4 MFG00772"); SAM kept its list only while running. The list is the
//! user's, kept with the desktop's user settings (the application data folder, beside recent-workspaces.txt), never
//! in the workspace file: one list per workspace, since SAM's list names that workspace's projects (U2). A project
//! that is no longer in the workspace leaves the list when the list is read against the workspace's projects (the standard behaviour keeps
//! its list in its database, where a deleted project's entry goes with it), and a click on one that disappeared since
//! is refused with a message and drops it.
use serde_json::{json, Value};
use std::collections::BTreeMap;
#[cfg_attr(target_arch = "wasm32", allow(unused_imports))]
use std::path::{Path, PathBuf};

/// Most workspaces the file remembers (the least recently used go first).
const MAX_WORKSPACES: usize = 32;

/// A project on a server, when it was the last one opened: the Welcome window offers it (welcome_ui.rs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LastShared { pub(crate) origin: String, pub(crate) id: String, pub(crate) name: String }

/// The settings file's contents: {"workspaces": {path: [IDs]}, "order": [paths], "shared": the last project, when it was on a server}.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Book {
    /// Workspace file path -> its recent project IDs, newest first.
    workspaces: BTreeMap<String, Vec<String>>,
    /// Workspace paths, most recently written last (which to forget beyond MAX_WORKSPACES).
    order: Vec<String>,
    shared: Option<LastShared>,
}
impl Book {
    fn from_value(v: &Value) -> Self {
        let strings = |v: &Value| -> Vec<String> {
            v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect()).unwrap_or_default()
        };
        let workspaces = v
.get("workspaces")
.and_then(Value::as_object)
.map(|m| m.iter().map(|(k, ids)| (k.clone(), strings(ids))).collect())
.unwrap_or_default();
        Self { workspaces, order: v.get("order").map(strings).unwrap_or_default(), shared: v.get("shared").and_then(|s| {
            let text = |key: &str| s.get(key).and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_owned);
            Some(LastShared { origin: text("origin")?, id: text("id")?, name: text("name")? })
        }) }
    }
    fn to_value(&self) -> Value {
        json!({ "workspaces": self.workspaces, "order": self.order, "shared": self.shared.as_ref().map(|s| json!({ "origin": s.origin, "id": s.id, "name": s.name })) })
    }
}

#[cfg(test)]
thread_local! {
    /// Tests never touch the user's settings: a test names its own file (or none).
    static TEST_FILE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Tests: keep the list in `file` (None: keep nothing) on this thread.
#[cfg(test)]
pub(crate) fn use_file_for_test(file: Option<PathBuf>) {
    TEST_FILE.with(|f| *f.borrow_mut() = file);
}

/// The browser keeps the same settings text in the browser's storage under this key (browser_storage.rs).
#[cfg(target_arch = "wasm32")]
const STORAGE_KEY: &str = "recent-projects.json";

/// The settings file: recent-projects.json in SAM's settings folder (sam_storage::platform).
#[cfg(not(target_arch = "wasm32"))]
fn settings_file() -> Option<PathBuf> {
    #[cfg(test)]
    {
        // SAM_MAC_CHECK=1 (the macOS path check, mac_paths_check.rs) uses SAM's real settings folder.
        TEST_FILE.with(|f| f.borrow().clone()).or_else(|| std::env::var_os("SAM_MAC_CHECK").and_then(|_| sam_storage::platform::config_file("recent-projects.json")))
    }
    #[cfg(not(test))]
    {
        sam_storage::platform::config_file("recent-projects.json")
    }
}

fn key(workspace: &Path) -> String {
    workspace.display().to_string()
}

#[cfg(not(target_arch = "wasm32"))]
fn read_book(file: &Path) -> Book {
    std::fs::read_to_string(file)
.ok()
.and_then(|text| serde_json::from_str::<Value>(&text).ok())
.map(|v| Book::from_value(&v))
.unwrap_or_default()
}

/// The workspace's list from `book`, at most the standard four.
fn list_in(book: &Book, workspace: &Path) -> Vec<String> {
    let mut list = book.workspaces.get(&key(workspace)).cloned().unwrap_or_default();
    list.retain(|id| !id.is_empty());
    list.truncate(crate::menu_commands::RECENT_LIMIT);
    list
}

/// `book` with the workspace's list replaced (an empty list removes the workspace), forgetting the least recently
/// written workspaces beyond MAX_WORKSPACES.
fn with_list(mut book: Book, workspace: &Path, list: &[String]) -> Book {
    let k = key(workspace);
    book.order.retain(|w| *w != k);
    if list.is_empty() {
        book.workspaces.remove(&k);
    } else {
        book.workspaces.insert(k.clone(), list.iter().take(crate::menu_commands::RECENT_LIMIT).cloned().collect());
        book.order.push(k);
    }
    while book.order.len() > MAX_WORKSPACES {
        let old = book.order.remove(0);
        book.workspaces.remove(&old);
    }
    book.workspaces.retain(|w, _| book.order.contains(w));
    book
}

/// The recent list of `workspace` kept from earlier sessions (empty when there is none or the file is unreadable).
pub(crate) fn load(workspace: &Path) -> Vec<String> {
    #[cfg(target_arch = "wasm32")]
    {
        browser_book().map(|book| list_in(&book, workspace)).unwrap_or_default()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        settings_file().map(|f| list_in(&read_book(&f), workspace)).unwrap_or_default()
    }
}

/// The book kept in the browser's storage (None when there is none or it cannot be read).
#[cfg(target_arch = "wasm32")]
fn browser_book() -> Option<Book> {
    let text = crate::browser_storage::get(STORAGE_KEY)?;
    serde_json::from_str::<Value>(&text).ok().map(|v| Book::from_value(&v))
}

/// Keeps `list` as the workspace's recent list. A failure to write is not reported: the list is a convenience of the
/// menu, never a record (as recent-workspaces.txt).
pub(crate) fn save(workspace: &Path, list: &[String]) {
    #[cfg(target_arch = "wasm32")]
    {
        let book = with_list(browser_book().unwrap_or_default(), workspace, list);
        if let Ok(text) = serde_json::to_string_pretty(&book.to_value()) {
            let _ = crate::browser_storage::set(STORAGE_KEY, &text);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    save_to_file(workspace, list);
}

#[cfg(not(target_arch = "wasm32"))]
fn save_to_file(workspace: &Path, list: &[String]) {
    let Some(file) = settings_file() else { return };
    write_book(&file, &with_list(read_book(&file), workspace, list));
}

#[cfg(not(target_arch = "wasm32"))]
fn write_book(file: &Path, book: &Book) {
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(&book.to_value()) {
        let _ = std::fs::write(file, text);
    }
}

/// The project on a server that was opened last; None when a project of this computer was opened after it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn last_shared() -> Option<LastShared> { read_book(&settings_file()?).shared }

/// Notes which one was opened last: this one on a server, or one of this computer (None).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn opened(shared: Option<&LastShared>) {
    let Some(file) = settings_file() else { return };
    let mut book = read_book(&file);
    if book.shared.as_ref() != shared {
        book.shared = shared.cloned();
        write_book(&file, &book);
    }
}

/// The list without the projects the workspace no longer has; true when one was dropped.
pub(crate) fn drop_missing(list: &mut Vec<String>, exists: impl Fn(&str) -> bool) -> bool {
    let before = list.len();
    list.retain(|id| exists(id));
    list.len() != before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_workspace_keeps_its_own_four_newest_first() {
        let a = Path::new("D:/w/a.db");
        let b = Path::new("D:/w/b.db");
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let book = with_list(Book::default(), a, &ids(&["P5", "P4", "P3", "P2", "P1"]));
        let book = with_list(book, b, &ids(&["X"]));
        assert_eq!(list_in(&book, a), ids(&["P5", "P4", "P3", "P2"]), "The lists four");
        assert_eq!(list_in(&book, b), ids(&["X"]));
        let book = with_list(book, b, &[]);
        assert!(list_in(&book, b).is_empty() && !book.order.contains(&key(b)));
        assert_eq!(Book::from_value(&book.to_value()), book);
    }

    #[test]
    fn the_last_project_may_be_on_a_server() {
        let shared = Some(LastShared { origin: "https://harbour.example".into(), id: "HS".into(), name: "Harbour Street".into() });
        let book = with_list(Book { shared: shared.clone(), ..Book::default() }, Path::new("D:/w/a.db"), &["P".into()]);
        assert_eq!(Book::from_value(&book.to_value()).shared, shared, "a list written again keeps it");
        assert_eq!(Book::from_value(&json!({"workspaces": {}, "order": []})).shared, None, "a file of an earlier SAM");
    }

    #[test]
    fn the_oldest_workspaces_are_forgotten_beyond_the_limit() {
        let mut book = Book::default();
        for n in 0..=MAX_WORKSPACES {
            book = with_list(book, Path::new(&format!("D:/w/{n}.db")), &["P".to_string()]);
        }
        assert_eq!(book.workspaces.len(), MAX_WORKSPACES);
        assert!(list_in(&book, Path::new("D:/w/0.db")).is_empty());
        assert_eq!(list_in(&book, Path::new(&format!("D:/w/{MAX_WORKSPACES}.db"))), ["P"]);
    }

    #[test]
    fn a_project_no_longer_in_the_workspace_leaves_the_list() {
        let mut list = vec!["A".to_string(), "GONE".to_string(), "B".to_string()];
        assert!(drop_missing(&mut list, |id| id != "GONE"));
        assert_eq!(list, ["A", "B"]);
        assert!(!drop_missing(&mut list, |_| true));
    }

    #[test]
    fn the_list_survives_a_restart_through_the_settings_file() {
        let dir = crate::test_dir::TestDir::new();
        let file = dir.join("recent-projects.json");
        use_file_for_test(Some(file.clone()));
        let ws = dir.join("ws.db");
        save(&ws, &["NEW".to_string(), "OLD".to_string()]);
        assert!(file.exists(), "kept with the user's settings");
        assert_eq!(load(&ws), ["NEW", "OLD"]);
        assert!(load(&dir.join("other.db")).is_empty(), "another workspace has its own list");
        use_file_for_test(None);
        assert!(load(&ws).is_empty(), "with no settings file nothing is read");
    }
}
