//! The two steps for a command-line change that has no Preview of its own (round-2 finding R5-2): the first run shows what
//! would change and an approval code and writes nothing; the second run repeats the command with the code and saves exactly
//! that. The code is a SHA-256 over what the command would act on (the project and its revision, the names, the file or
//! backup it reads), so it fits only this command on this state: anything that moved in between refuses the save and asks
//! for a new Preview. The agent (MCP) operations of the same actions have their own Preview and Commit; the desktop asks
//! in a dialog.
use serde::Serialize;
use sha2::{Digest, Sha256};

/// The approval code for `kind` over `binding`.
pub fn code(kind: &str, binding: &impl Serialize) -> Result<String, String> {
    let bytes = serde_json::to_vec(&("sam-direct-review-v1", kind, binding)).map_err(|e| e.to_string())?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

/// The words every refused approval code gets (one message for every command).
pub const REFUSED: &str = "That approval code does not fit this command on what is saved now: the project, the file or the request changed since the Preview, or the code belongs to another command. Nothing was saved. Run the command again without the code for a new Preview.";

/// True for a word shaped like an approval code SAM prints: 64 lowercase letters a-f and digits.
pub fn is_code(word: &str) -> bool {
    word.len() == 64 && word.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// while `--approve banana` said it is no code; now every command says the second).
pub fn not_a_code(word: &str) -> String {
    format!("{word:?} is not the approval code the Preview printed (64 lowercase letters and digits). Nothing was saved. Run the command without the code for a new Preview, then add its code with --approve CODE at the end.")
}

/// The words for an option that needs a value and got none; `--approve` with nothing after it is the commonest, and says what
/// goes there and that nothing was saved.
pub fn needs_value(option: &str) -> String {
    if option == "--approve" {
        "--approve needs the approval code the Preview printed. Nothing was saved. Run the command without --approve for a new Preview.".into()
    } else {
        format!("{option} needs a value.")
    }
}

/// An approval word checked: a code-shaped word passes, anything else is refused in the same words by every command.
pub fn check_shape(word: &str) -> Result<(), String> {
    if is_code(word) { Ok(()) } else { Err(not_a_code(word)) }
}

/// The Preview every two-step command prints: what would change, the approval code, and the one way to use it.
pub fn print_preview(lines: &[String], code: &str) -> Result<(), String> {
    super::print_json(&serde_json::json!({
        "preview": lines,
        "preview_sha256": code,
        "approval_code": code,
        "saved": false,
        "next": format!("Nothing was saved. To save exactly this, run the same command again with --approve {code} added at the end."),
    }))
}

/// Without an approval: print what would change and the code, write nothing, and return false (the caller stops). With the
/// matching approval: return true (the caller saves now). With another one: refuse in plain words.
pub fn confirmed(kind: &str, lines: &[String], binding: &impl Serialize, approval: Option<&str>) -> Result<bool, String> {
    let expected = code(kind, binding)?;
    match approval {
        None => {
            print_preview(lines, &expected)?;
            Ok(false)
        }
        Some(given) if given == expected => Ok(true),
        Some(given) if !is_code(given) => Err(not_a_code(given)),
        Some(_) => Err(REFUSED.into()),
    }
}

/// passed and the save then said "Save conflict... Your edits remain open", the desktop's words).
pub fn require_new_project(workspace: &str, project: &str) -> Result<(), String> {
    let store = sam_storage::Workspace::open_read_only(std::path::Path::new(workspace))?;
    if store.list()?.iter().any(|row| row.id == project) {
        return Err(format!("This workspace already holds a project {project}, so the file was not imported and nothing was saved. Import a file with another Project ID, or use import-xer-actions with a replace choice to save the file as a new revision of {project}."));
    }
    Ok(())
}

/// command line wrote a 130-character name and a file named just ".xer"; the agent refused both): a file name of 1 to 120
/// characters before the dot, ending in.xer.
pub fn check_xer_file_name(file: &str) -> Result<(), String> {
    let name = std::path::Path::new(file).file_name().and_then(|n| n.to_str()).unwrap_or("");
    if name.is_empty() {
        return Err(format!("{file:?} is not a file name an XER export can write: a Windows device such as NUL, or a folder, is not a file. Give a new file name that ends in .xer, such as plan.xer. Nothing was saved."));
    }
    let lower = name.to_ascii_lowercase();
    if !lower.ends_with(".xer") {
        return Err(format!("{name:?} does not end in .xer. An XER export writes only .xer files: name the file with .xer at the end. Nothing was saved."));
    }
    if name.len() <= ".xer".len() {
        return Err("The file is named just \".xer\", with nothing before the dot. Give it a name such as plan.xer. Nothing was saved.".into());
    }
    if name.chars().count() > 120 {
        return Err(format!("The file name {name:?} is longer than 120 characters. Choose a shorter name. Nothing was saved."));
    }
    Ok(())
}
