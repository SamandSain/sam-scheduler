//! How SAM looks to the person at this computer: the language, the text size, High Contrast, the Status Bar. These choices belong to the
//! person and not to a database, so they stand in SAM's own settings folder (sam_storage::platform), in the browser in its storage.
//!
//! Until 0.5.4 they stood only beside the workspace, and only when that was a folder. The usual database is one file, so nothing was kept and
//! every start began in the computer's language at the standard size (found on a clean Windows 11, 30 Dec 2026). A workspace that is a folder
//! still has its own, and it wins.
use std::path::Path;

#[cfg(all(test, not(target_arch = "wasm32")))]
thread_local! {
    /// Tests have no settings folder of the person's; one that needs it names its own.
    pub(crate) static TEST_FOLDER: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

#[cfg(not(target_arch = "wasm32"))]
fn settings_file(name: &str) -> Option<std::path::PathBuf> {
    #[cfg(test)]
    { TEST_FOLDER.with(|f| f.borrow().as_ref().map(|folder| folder.join(name))) }
    #[cfg(not(test))]
    { sam_storage::platform::config_file(name) }
}

fn parsed(text: &str) -> Option<serde_json::Value> { serde_json::from_str::<serde_json::Value>(text).ok().filter(serde_json::Value::is_object) }

/// The person's choices of file `name`, whatever database is open; None when none were made or the file is damaged.
pub(crate) fn of_the_person(name: &str) -> Option<serde_json::Value> {
    #[cfg(target_arch = "wasm32")]
    { parsed(&crate::browser_storage::get(name)?) }
    #[cfg(not(target_arch = "wasm32"))]
    { parsed(&std::fs::read_to_string(settings_file(name)?).ok()?) }
}

/// The choices for `workspace`: its own when it is a folder that has some, else the person's.
pub(crate) fn read(workspace: &Path, name: &str) -> Option<serde_json::Value> {
    let own = workspace.is_dir().then(|| std::fs::read_to_string(workspace.join(name)).ok()).flatten();
    match own { Some(text) => parsed(&text), None => of_the_person(name) }
}

/// Keeps the choices for the person, and in the workspace too when it is a folder.
pub(crate) fn write(workspace: &Path, name: &str, value: &serde_json::Value) -> Result<(), String> {
    let text = value.to_string();
    #[cfg(target_arch = "wasm32")]
    crate::browser_storage::set(name, &text)?;
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(path) = settings_file(name) {
        if let Some(folder) = path.parent() { std::fs::create_dir_all(folder).map_err(|e| e.to_string())?; }
        std::fs::write(path, &text).map_err(|e| e.to_string())?;
    }
    if workspace.is_dir() { std::fs::write(workspace.join(name), text).map_err(|e| e.to_string())?; }
    Ok(())
}
