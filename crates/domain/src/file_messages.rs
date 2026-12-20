//! Plain words for a file that cannot be opened, shared by every command that reads a file the user names, so the message
//! always says which file and what to do (r38: a missing XER said only "The system cannot find the file specified").
use std::{io::ErrorKind, path::Path};

/// A path as people write it: without the `\\?\` start Windows adds to a full path.
fn shown(path: &Path) -> String {
    let text = path.display().to_string();
    if crate::safe_files::first_hidden(&text).is_some() {
        return crate::safe_files::quoted(&text);
    }
    text.strip_prefix(r"\\?\").map(str::to_owned).unwrap_or(text)
}

/// Append this only for a definite refusal, never after an uncertain save.
pub fn nothing_saved(error: String) -> String {
    let text = error.trim_end().trim_end_matches("Nothing was changed.").trim_end();
    if text.is_empty() {
        return "Nothing was saved.".into();
    }
    if text.to_ascii_lowercase().ends_with("nothing was saved.") {
        return text.to_owned();
    }
    let stop = if text.ends_with(['.', '!', '?']) { "" } else { "." };
    format!("{text}{stop} Nothing was saved.")
}

/// The message for a file that could not be opened or read.
pub fn cannot_open(path: &Path, error: &std::io::Error) -> String {
    let shown = shown(path);
    // A folder where a file was named is said to be a folder, not "locked by another program".
    if path.is_dir() {
        return format!("{shown} is a folder, not a file. Name the file inside it.");
    }
    match error.kind() {
        ErrorKind::NotFound => format!("The file {shown} was not found. Check the name and the folder."),
        ErrorKind::PermissionDenied => {
            format!("The file {shown} cannot be opened: access was refused. Check that another program has not locked it.")
        }
        _ => format!("The file {shown} cannot be read: {error}"),
    }
}

/// filename"): it says what is wrong, the file or its folder, and what to do.
pub fn cannot_create(path: &Path, error: &std::io::Error) -> String {
    let shown = shown(path);
    match error.kind() {
        ErrorKind::AlreadyExists => format!("{shown} already exists. Choose a new filename; SAM never replaces a file."),
        ErrorKind::NotFound => format!("The folder for {shown} does not exist. Make the folder first, or choose a file in a folder that exists."),
        ErrorKind::PermissionDenied => format!("SAM cannot write {shown}: access was refused. Choose a folder this account may write to."),
        _ => format!("{shown} cannot be created: {}. Choose another filename or folder.", library_words(&error.to_string())),
    }
}

/// What kind of file the first bytes show, in words with their article ("an XER file"), or None when they show no kind SAM
/// be cut off, an SDEF file given to one said a header is missing, an XML file given to the SDEF reader showed "<?xm").
pub fn kind_of_file(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        return Some("UTF-16 text");
    }
    if bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
        return Some("a Microsoft Project .mpp file");
    }
    if bytes.starts_with(b"SQLite format 3\0") {
        return Some("a SQLite database");
    }
    if bytes.starts_with(b"%PDF") {
        return Some("a PDF document");
    }
    if bytes.starts_with(b"PK\x03\x04") {
        return Some("a zip package (an Excel workbook or an archive)");
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(2048)]).to_ascii_lowercase();
    let start = head.trim_start_matches('\u{feff}').trim_start();
    if start.starts_with("<!doctype html") || start.starts_with("<html") {
        Some("a web page (HTML)")
    } else if start.starts_with('<') {
        Some(if start.contains("schemas.microsoft.com/project") { "a Microsoft Project XML file" } else { "an XML file" })
    } else if start.starts_with('{') || start.starts_with('[') {
        Some("a JSON file")
    } else if start.starts_with("ermhdr") {
        Some("an XER file")
    } else if start.starts_with("mpx,") {
        Some("an MPX file")
    } else if start.starts_with("volm") || start.starts_with("proj ") {
        Some("an SDEF file")
    } else {
        None
    }
}

/// The words for a file that is plainly another kind than the one a reader takes (`own`, such as "an XER file"); None when
/// the file is of that kind or of no kind SAM knows (the reader then says what is wrong inside it).
pub fn not_kind_words(bytes: &[u8], own: &str) -> Option<String> {
    let kind = kind_of_file(bytes)?;
    if kind == own {
        return None;
    }
    Some(format!("This file is {kind}, not {own}. Use the command made for that kind of file (sam-scheduler help all lists them), or choose {own}."))
}

/// The message for a file that is not valid JSON, naming the file and what to do.
pub fn not_json(file: &str, error: &dyn std::fmt::Display, bytes: &[u8]) -> String {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return format!("The file {file} is empty. It must hold the JSON this command reads; sam-scheduler help all shows the form.");
    }
    format!("The file {file} is not valid JSON ({error}). It must hold the JSON this command reads; sam-scheduler help all shows the form.")
}

/// A project ID the workspace does not hold: says so and lists the IDs it does hold.
pub fn no_such_project(id: &str, held: &[String]) -> String {
    if held.is_empty() {
        return format!("There is no project with the ID {id} in this workspace, and the workspace holds no projects yet.");
    }
    format!("There is no project with the ID {id} in this workspace. It holds: {}.", held.join(", "))
}

/// locked, unwritable or deleted workspace said only "unable to open database file", with "(os error N)").
pub fn workspace_not_opened(path: &Path, detail: &str) -> String {
    let shown = shown(path);
    if !path.exists() {
        let folder_missing = path.parent().is_some_and(|folder| !folder.as_os_str().is_empty() && !folder.exists());
        if folder_missing {
            return format!("The workspace {shown} cannot be opened or made: its folder does not exist. Check the path, or make the folder first.");
        }
        return format!("The workspace {shown} was not found. Check the name and the folder; `workspace create` makes a new one.");
    }
    if path.is_dir() {
        return format!("{shown} is a folder, not a workspace file. Name the workspace file itself (for example {shown}\\plans.sam).");
    }
    if detail.contains("not a database") || detail.contains("malformed") {
        return format!("The file {shown} is not a SAM workspace that can be read: it is another kind of file or it is damaged. Check the name; if it is your workspace, restore it from a backup (the automatic ones are in the backups\\automatic folder beside it).");
    }
    if detail.contains("readonly") || detail.contains("read-only") {
        return format!("The workspace {shown} is read-only, so SAM cannot change it. Make the file and its folder writable, or work on a copy.");
    }
    format!("The workspace {shown} cannot be opened. Another program may have it locked, or this account may not be allowed to use its folder. Close the other program or check the folder's permissions, then try again.")
}

/// "EOCD", "missing field", "Query returned no rows", "attempt to write a readonly database", "(os error N)" reached
/// people). Every message a person reads passes through here, so each kind is mapped once; text without these words is
/// returned unchanged.
pub fn library_words(message: &str) -> String {
    let mut text = strip_os_errors(message);
    // Keep original byte offsets for diagnostic callers. The line is what a reader
    // can use to find the problem in the file.
    if text.contains("XML line ") && let Some(start) = text.find(" [byte ")
        && let Some((digits, _)) = text[start + 7..].split_once(']')
        && digits.bytes().all(|b| b.is_ascii_digit())
    {
        let end = start + 8 + digits.len();
        text.replace_range(start..end, "");
    }
    if crate::safe_files::first_hidden(&text).is_some() {
        let mut visible = String::new();
        for c in text.chars() {
            if !matches!(c, '\n' | '\r' | '\t') && crate::safe_files::is_hidden_or_control(c) {
                visible.push_str(&format!("<U+{:04X}>", u32::from(c)));
            } else {
                visible.push(c);
            }
        }
        text = visible;
    }
    text = unknown_variant(&text);
    text = invalid_type(&text);
    text = missing_field(&text);
    for (from, to) in [
        ("expected f64", "expected a number"),
        ("expected f32", "expected a number"),
        ("expected u8", "expected a whole number"),
        ("expected u16", "expected a whole number"),
        ("expected u32", "expected a whole number"),
        ("expected u64", "expected a whole number"),
        ("expected usize", "expected a whole number"),
        ("expected i8", "expected a whole number"),
        ("expected i16", "expected a whole number"),
        ("expected i32", "expected a whole number"),
        ("expected i64", "expected a whole number"),
        ("expected isize", "expected a whole number"),
        ("expected bool", "expected true or false"),
        ("expected ident", "the text is not valid JSON (a word without quotes, or a missing bracket)"),
        ("EOF while parsing", "the file ends too early while reading"),
        ("invalid digit found in string", "a whole number was expected, but the text has other characters in it"),
        ("cannot parse integer from empty string", "a whole number was expected, but nothing was given"),
        ("number too large to fit in target type", "the number is too large"),
        ("invalid float literal", "a number was expected, but the text is not one"),
        ("invalid Zip archive: Could not find EOCD", "the file is damaged or is not a workbook (it is not a zip package); save it again from the spreadsheet program as an .xlsx workbook"),
        ("invalid Zip archive: Unexpected end of zip::format::blocks::Zip32CDEBlock", "the workbook file is cut off or damaged (it ends before its last part); save it again from the spreadsheet program"),
        ("Invalid XML: syntax error: tag not closed: `>` not found before end of input", "The XML file may be cut off (it ends in the middle of a tag); export it again and use the new file"),
        ("Invalid XML: syntax error: tag not closed", "The XML file may be cut off (a tag is not closed); export it again and use the new file"),
        ("Empty XML document", "The XML file is empty: it holds no XML"),
        ("This is not a supported SAM workspace (application 0, schema 0). File left unchanged.", "This file is empty (0 bytes) or is not a SAM workspace. File left unchanged; name your workspace file, or restore it from a backup (the automatic ones are in the backups\\automatic folder beside it)"),
        ("Workspace integrity check failed:", "The workspace file is damaged; restore it from a backup (the automatic ones are in the backups\\automatic folder beside it). The check said:"),
        ("File not found '_rels/.rels'", "the file is a zip package but not an Excel workbook (it holds no workbook parts); save the spreadsheet again as an .xlsx workbook"),
        ("Could not find EOCD", "the file is damaged or is not the kind of file this command reads"),
        ("attempt to write a readonly database", "the workspace is read-only, so nothing could be saved; make the file and its folder writable, or work on a copy"),
        ("file is not a database", "the file is not a SAM workspace: it is another kind of file or it is damaged; check the name, or restore the workspace from a backup"),
        ("database disk image is malformed", "the workspace file is damaged; restore it from a backup (the automatic ones are in the backups\\automatic folder beside it)"),
        ("database is locked", "the workspace is in use by another program; close it there, or try again"),
        ("database table is locked", "the workspace is in use by another program; close it there, or try again"),
        ("unable to open database file", "the workspace file could not be opened (it is missing, locked by another program, or in a folder this account cannot use)"),
        ("Query returned no rows", "SAM holds nothing stored for that request; check the project ID and the revision number (`workspace list` and `workspace history` show them)"),
    ] {
        text = text.replace(from, to);
    }
    text
}

/// Removes every " (os error N)" the operating system's text carries.
fn strip_os_errors(message: &str) -> String {
    let mut text = message.to_owned();
    while let Some(start) = text.find(" (os error ") {
        let Some(length) = text[start..].find(')') else { break };
        text.replace_range(start..start + length + 1, "");
    }
    text
}

/// "unknown variant `x`, expected one of `a`, `b`" said as the values it accepts.
fn unknown_variant(text: &str) -> String {
    const MARK: &str = "unknown variant `";
    let Some(start) = text.find(MARK) else { return text.to_owned() };
    let after = &text[start + MARK.len()..];
    let Some(end) = after.find('`') else { return text.to_owned() };
    let value = &after[..end];
    let rest = &after[end + 1..];
    let (list, tail) = match rest.strip_prefix(", expected ") {
        Some(expected) => {
            let expected = expected.strip_prefix("one of ").unwrap_or(expected);
            let stop = expected.find(" at line ").unwrap_or(expected.len());
            (expected[..stop].replace('`', ""), &expected[stop..])
        }
        None => (String::new(), rest),
    };
    let said = if list.is_empty() {
        format!("`{value}` is not a value this accepts")
    } else {
        format!("`{value}` is not a value this accepts; the values it accepts are: {list}")
    };
    format!("{}{}{}", &text[..start], said, tail)
}

/// "invalid type: sequence, expected a map" said as what was found and what is needed.
fn invalid_type(text: &str) -> String {
    const MARK: &str = "invalid type: ";
    let Some(start) = text.find(MARK) else { return text.to_owned() };
    let after = &text[start + MARK.len()..];
    let Some(split) = after.find(", expected ") else { return text.to_owned() };
    let found = &after[..split];
    let rest = &after[split + ", expected ".len()..];
    let stop = rest.find(" at line ").unwrap_or(rest.len());
    let (wanted, tail) = (&rest[..stop], &rest[stop..]);
    format!("{}{} was found where {} is needed{}", &text[..start], describe_found(found), describe_wanted(wanted), tail)
}

fn describe_found(found: &str) -> String {
    match found {
        "sequence" => "a list".to_owned(),
        "map" => "an object (curly brackets)".to_owned(),
        "null" | "unit value" => "an empty value".to_owned(),
        other if other.starts_with("string ") => format!("the text {}", &other["string ".len()..]),
        other if other.starts_with("integer ") || other.starts_with("floating point ") => {
            format!("the number {}", other.split_once(' ').map(|(_, number)| number).unwrap_or(other))
        }
        other if other.starts_with("boolean ") => "true or false".to_owned(),
        other => other.to_owned(),
    }
}

fn describe_wanted(wanted: &str) -> String {
    match wanted {
        "a map" => "an object (curly brackets)".to_owned(),
        "a sequence" => "a list".to_owned(),
        "a string" | "a borrowed string" => "text".to_owned(),
        "f64" | "f32" => "a number".to_owned(),
        "u8" | "u16" | "u32" | "u64" | "usize" | "i8" | "i16" | "i32" | "i64" | "isize" => "a whole number".to_owned(),
        "a boolean" | "bool" => "true or false".to_owned(),
        other if other.starts_with("struct ") => "an object (curly brackets)".to_owned(),
        other => other.to_owned(),
    }
}

/// "missing field `enabled`" said as the field to add.
fn missing_field(text: &str) -> String {
    const MARK: &str = "missing field `";
    let Some(start) = text.find(MARK) else { return text.to_owned() };
    let after = &text[start + MARK.len()..];
    let Some(end) = after.find('`') else { return text.to_owned() };
    format!("{}the field `{}` is missing; add it{}", &text[..start], &after[..end], &after[end + 1..])
}

#[cfg(test)]
mod library_words_tests {
    use super::*;

    #[test]
    fn library_wording_is_said_in_plain_words() {
        assert_eq!(library_words("XML line 2: invalid tag [byte 16]"), "XML line 2: invalid tag");
        assert_eq!(library_words("A\u{200b}B\nC"), "A<U+200B>B\nC");
        let said = library_words("unknown variant `overwrite`, expected one of `replace`, `create_new`, `exclude`");
        assert!(said.contains("`overwrite` is not a value this accepts"), "{said}");
        assert!(said.contains("replace, create_new, exclude"), "{said}");
        assert!(!said.contains("unknown variant"), "{said}");
        let said = library_words("invalid type: sequence, expected a map at line 1 column 1");
        assert_eq!(said, "a list was found where an object (curly brackets) is needed at line 1 column 1");
        let said = library_words("missing field `enabled` at line 3 column 1");
        assert_eq!(said, "the field `enabled` is missing; add it at line 3 column 1");
        assert!(library_words("expected f64 at line 1 column 58").contains("expected a number"));
        assert!(library_words("invalid digit found in string").contains("whole number"));
        let said = library_words("x.json is not a fragment file: expected ident at line 1 column 2");
        assert!(!said.contains("ident") && said.contains("not valid JSON") && said.contains("line 1 column 2"), "{said}");
        assert!(!library_words("EOF while parsing an object at line 3 column 0").contains("EOF"));
        let said = library_words("Not an XLSX workbook: invalid Zip archive: Could not find EOCD");
        assert!(!said.contains("EOCD") && said.contains("workbook"), "{said}");
        assert!(!library_words("Query returned no rows").contains("no rows"));
        assert!(library_words("attempt to write a readonly database").contains("read-only"));
        assert!(library_words("unable to open database file: x.db").contains("could not be opened"));
        assert_eq!(library_words("The file x cannot be read: Access is denied. (os error 5)"), "The file x cannot be read: Access is denied.");
    }

    #[test]
    fn plain_text_passes_through_unchanged() {
        let plain = "There is no project with the ID X in this workspace. It holds: A, B.";
        assert_eq!(library_words(plain), plain);
    }

    #[test]
    fn a_workspace_that_is_missing_names_the_file_or_the_folder() {
        let dir = std::env::temp_dir().join("sam-file-messages-test-folder-that-is-absent");
        let missing_folder = dir.join("x.db");
        let hidden = Path::new("MG\u{200b}CC.db");
        assert!(workspace_not_opened(hidden, "").contains("MG<U+200B>CC.db"));
        let said = workspace_not_opened(&missing_folder, "unable to open database file");
        assert!(said.contains("folder does not exist"), "{said}");
        let said = workspace_not_opened(&std::env::temp_dir().join("sam-file-messages-test-absent.db"), "unable to open database file");
        assert!(said.contains("was not found"), "{said}");
    }
}
