//! Files and names that are safe on Windows, shared by every command that makes a file or saves a name.
//!
//! - `check_output_path`: one check of a file path a command is asked to create: no reserved device name (`CON`, `NUL`,
//!   `COM1`...), no colon after the drive (it would write into a hidden stream of an existing file), no
//!   right-to-left override or other text-direction or hidden formatting characters, no character Windows refuses.
//! - `check_name`, `refuse_hidden`: the same checks for one name (a saved layout, report, baseline or analysis name).
//! - `write_new`: a new file is written under a temporary name beside it, flushed, and only then given its own name, so a
//!   program stopped half way leaves no partial file under the final name. An existing file is never replaced.
//! - `write_replace`: the same for SAM's own small state files, which are replaced whole.
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// What a file name may hold, in words, for every refusal.
pub const ALLOWED: &str = "Use letters, digits, spaces, dashes, underscores, dots and round brackets.";

/// True for a character that changes how text is shown, is invisible, or looks like a space or like nothing: control
/// characters, right-to-left and left-to-right overrides, embeddings and isolates, direction marks, zero-width
/// characters, the byte-order mark, the soft hyphen, the combining grapheme joiner, Hangul and braille fillers, Khmer
/// inherent vowels, Mongolian free variation selectors, line and paragraph separators, variation selectors, the
/// interlinear annotation and object replacement characters, tag characters, private-use characters, and every space
/// other than the plain one (no-break, en, em, thin, ideographic...). This is the one list for IDs and for every name
/// that becomes a file name (`first_hidden`); display texts use the shorter `first_disguising`.
pub fn is_hidden_or_control(c: char) -> bool {
    c.is_control()
        || is_format_character(c)
        || is_noncharacter(c)
        || matches!(
            c,
            '\u{00A0}'
                | '\u{00AD}'
                | '\u{034F}'
                | '\u{061C}'
                | '\u{115F}'
                | '\u{1160}'
                | '\u{1680}'
                | '\u{17B4}'
                | '\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{2000}'..='\u{200F}'
                | '\u{2028}'..='\u{202F}'
                | '\u{205F}'..='\u{2064}'
                | '\u{2066}'..='\u{206F}'
                | '\u{2800}'
                | '\u{3000}'
                | '\u{3164}'
                | '\u{E000}'..='\u{F8FF}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{FFF9}'..='\u{FFFF}'
                | '\u{E0000}'..='\u{E007F}'
                | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0100}'..='\u{E01EF}'
                | '\u{F0000}'..='\u{10FFFF}'
)
}

/// True for every Unicode format character (general category Cf), the complete list as of Unicode 16.0 (the Cf set is
/// unchanged from 15.1; the ranges are written out here so no dependency is needed). These draw nothing or change how the
/// text around them is drawn: the soft hyphen, the Arabic number signs and end-of-ayah mark, the Arabic letter mark, the
/// Syriac abbreviation mark, the Arabic disputed end of ayah, the Mongolian vowel separator, the zero-width and direction
/// characters, the invisible operators, the byte-order mark, the interlinear annotation anchors, the Kaithi and Brahmi
/// number joiners, the Egyptian hieroglyph format controls, the shorthand format controls, the musical symbol format
/// controls and the tag characters. Part of `is_hidden_or_control`, so every new ID and file name refuses them.
pub fn is_format_character(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{0600}'..='\u{0605}'
            | '\u{061C}'
            | '\u{06DD}'
            | '\u{070F}'
            | '\u{0890}'..='\u{0891}'
            | '\u{08E2}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{110BD}'
            | '\u{110CD}'
            | '\u{13430}'..='\u{1343F}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0001}'
            | '\u{E0020}'..='\u{E007F}'
)
}

/// True for a Unicode noncharacter: U+FDD0 to U+FDEF and the last two code points of every plane (U+FFFE, U+FFFF,
/// U+1FFFE... U+10FFFF). They are never text, and many programs drop or replace them.
pub fn is_noncharacter(c: char) -> bool {
    let n = u32::from(c);
    matches!(n, 0xFDD0..=0xFDEF) || (n & 0xFFFE) == 0xFFFE
}

/// True for a combining mark of the large combining blocks (Unicode general categories Mn, Mc and Me of the blocks below):
/// the combining diacritical marks and their extensions, the Cyrillic, Hebrew and Arabic marks and points, the Syriac,
/// Thaana and NKo marks, the Devanagari signs and vowel signs, the Thai marks, the combining marks for symbols (U+20DD
/// the enclosing circle), the CJK and half marks. A mark has nothing to draw on when it starts an ID, so a new ID that
/// starts with one is refused (`workspace::check_compat_id`).
pub fn is_combining_mark(c: char) -> bool {
    matches!(
        c,
        '\u{0300}'..='\u{036F}'
            | '\u{0483}'..='\u{0489}'
            | '\u{0591}'..='\u{05BD}'
            | '\u{05BF}'
            | '\u{05C1}'..='\u{05C2}'
            | '\u{05C4}'..='\u{05C5}'
            | '\u{05C7}'
            | '\u{0610}'..='\u{061A}'
            | '\u{064B}'..='\u{065F}'
            | '\u{0670}'
            | '\u{06D6}'..='\u{06DC}'
            | '\u{06DF}'..='\u{06E4}'
            | '\u{06E7}'..='\u{06E8}'
            | '\u{06EA}'..='\u{06ED}'
            | '\u{0711}'
            | '\u{0730}'..='\u{074A}'
            | '\u{07A6}'..='\u{07B0}'
            | '\u{07EB}'..='\u{07F3}'
            | '\u{0900}'..='\u{0903}'
            | '\u{093A}'..='\u{093C}'
            | '\u{093E}'..='\u{094F}'
            | '\u{0951}'..='\u{0957}'
            | '\u{0962}'..='\u{0963}'
            | '\u{0E31}'
            | '\u{0E34}'..='\u{0E3A}'
            | '\u{0E47}'..='\u{0E4E}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{302A}'..='\u{302F}'
            | '\u{3099}'..='\u{309A}'
            | '\u{FE20}'..='\u{FE2F}'
            | '\u{1D167}'..='\u{1D169}'
)
}

/// A text or path as people write it, in quotes, for a refusal: without the `\\?\` start Windows adds to a full path (the
/// debug form doubled every backslash), and each invisible or control character named as `<U+XXXX>` instead of printed raw
///.
pub fn quoted(text: &str) -> String {
    let text = text.strip_prefix(r"\\?\").unwrap_or(text);
    let mut out = String::from("\"");
    for c in text.chars() {
        if is_hidden_or_control(c) {
            out.push_str(&format!("<U+{:04X}>", u32::from(c)));
        } else {
            out.push(c);
        }
    }
    out.push('"');
    out
}

/// The first hidden or control character of a text, if it has one.
pub fn first_hidden(text: &str) -> Option<char> {
    text.chars().find(|c| is_hidden_or_control(*c))
}

/// True for a character that can disguise a display name: a control character, a text-direction override, embedding or
/// isolate (U+202A-U+202E, U+2066-U+2069) or the byte-order mark (U+FEFF).
pub fn is_disguising(c: char) -> bool {
    c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

/// The first character of a display name that can disguise it (`is_disguising`). Direction marks, the Arabic letter mark,
/// zero-width joiners and U+200B are allowed here, because Arabic, Hebrew, Persian, Thai and Indic names hold them (decided
/// 19 Dec 2026: an imported schedule's activity, project and resource names must keep reading in, so only the disguising
/// characters are refused in display names; IDs and file names keep the full `first_hidden` rule).
pub fn first_disguising(text: &str) -> Option<char> {
    text.chars().find(|c| is_disguising(*c))
}

/// Refuse a display text (a baseline, layout, report or analysis name, an event or a reason) that holds a disguising
/// character. `what` starts the sentence ("The baseline name").
pub fn refuse_disguising(what: &str, text: &str) -> Result<(), String> {
    match first_disguising(text) {
        Some(c) => Err(format!(
            "{what} {} holds the character U+{:04X}, which changes how text is shown or is a control character, and is not allowed. Remove it and try again.",
            quoted(text),
            u32::from(c)
)),
        None => Ok(()),
    }
}

/// Refuse a free text with room for line breaks (an analysis note): the characters of `refuse_disguising` are refused, except
/// a bell character and any length, and the bell made the saved analysis impossible to write to a workbook later).
pub fn refuse_disguising_note(what: &str, text: &str, max: usize) -> Result<(), String> {
    if let Some(c) = text.chars().find(|c| is_disguising(*c) && !matches!(c, '\n' | '\r' | '\t')) {
        return Err(format!(
            "{what} holds the character U+{:04X}, which changes how text is shown or is a control character, and is not allowed. Remove it and try again.",
            u32::from(c)
));
    }
    let length = text.chars().count();
    if length > max {
        return Err(format!("{what} is {length} characters long; at most {max} are kept. Shorten it and try again."));
    }
    Ok(())
}

/// Refuse a display text of more than `max` characters, or one that disguises (see `refuse_disguising`).
pub fn refuse_disguising_limited(what: &str, text: &str, max: usize) -> Result<(), String> {
    refuse_disguising(what, text)?;
    let length = text.chars().count();
    if length > max {
        return Err(format!("{what} is {length} characters long; at most {max} are kept. Shorten it and try again."));
    }
    Ok(())
}

/// Refuse a text that holds a hidden formatting or control character (a saved name, a file name).
pub fn refuse_hidden(what: &str, text: &str) -> Result<(), String> {
    match first_hidden(text) {
        Some(c) => Err(format!(
            "{what} {} holds the hidden character U+{:04X}, which changes how text is shown and is not allowed. {ALLOWED}",
            quoted(text),
            u32::from(c)
)),
        None => Ok(()),
    }
}

/// The one rule for a saved name or ID (a project, WBS or activity ID, a project, activity, baseline or layout name, a
/// pack name): no hidden formatting or control character. `what` starts the sentence ("The project ID"). Every command,
/// the agent, the desktop and the server reach this through the domain's checks (`workspace::compat_short_id`, the commands'
/// `name`), so there is one answer.
pub fn check_saved_text(what: &str, text: &str) -> Result<(), String> {
    refuse_hidden(what, text)
}

/// A name that becomes a file name keeps only letters, digits, spaces and the characters in `extra`: any other character
/// is refused and named, never silently changed to another (so `a:b` does not become `a_b` behind the person's back).
pub fn refuse_changed_characters(what: &str, text: &str, extra: &[char]) -> Result<(), String> {
    refuse_hidden(what, text)?;
    match text.trim().chars().find(|c| !(c.is_alphanumeric() || *c == ' ' || extra.contains(c))) {
        Some(c) => Err(format!(
            "{what} {} has the character {c:?}, which a name kept as a file cannot hold. Nothing was changed. {ALLOWED}",
            quoted(text)
)),
        None => Ok(()),
    }
}

fn is_reserved_device(stem: &str) -> bool {
    let upper = stem.trim_end_matches([' ', '.']).to_uppercase();
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return true;
    }
    let mut chars = upper.chars();
    let head: String = chars.by_ref().take(3).collect();
    let digit = chars.next();
    (head == "COM" || head == "LPT") && chars.next().is_none() && matches!(digit, Some('1'..='9' | '\u{00B9}' | '\u{00B2}' | '\u{00B3}'))
}

/// One file or folder name (no separators): the checks above, plus no character Windows refuses and no dot or space at
/// the end.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err(format!("A file name cannot be empty. {ALLOWED}"));
    }
    refuse_hidden("The name", name)?;
    if let Some(c) = name.chars().find(|c| "<>:\"/\\|?*".contains(*c)) {
        return Err(format!("The name {} has the character {c:?}, which a file name cannot hold. {ALLOWED}", quoted(name)));
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Err(format!("The name {} ends with a dot or a space, which Windows removes. Choose a name that ends with a letter or digit.", quoted(name)));
    }
    let stem = name.split('.').next().unwrap_or("");
    if is_reserved_device(stem) {
        return Err(format!("{} is a name Windows reserves for a device (CON, PRN, AUX, NUL, COM1 to COM9, LPT1 to LPT9). Choose another name.", quoted(name)));
    }
    Ok(())
}

/// The path of a file a command is asked to create: every folder and file name in it passes `check_name`, and a colon
/// is allowed only right after a drive letter. Nothing is touched.
pub fn check_output_path(path: &Path) -> Result<(), String> {
    let Some(text) = path.to_str() else {
        return Err(format!("The file name {} is not plain text. {ALLOWED}", path.display()));
    };
    refuse_hidden("The file path", text)?;
    if text.starts_with(r"\\.\") || text.starts_with("//./") {
        return Err(format!("The file name {} names a Windows device (such as NUL or COM1), not a file. Choose the name of a new file in a folder.", quoted(text)));
    }
    let rest = text.strip_prefix(r"\\?\").unwrap_or(text);
    let rest = match rest.as_bytes() {
        [letter, b':', ..] if letter.is_ascii_alphabetic() => &rest[2..],
        _ => rest,
    };
    if rest.contains(':') {
        return Err(format!(
            "The file name {} has a colon after the drive. A colon would write into a hidden part of a file instead of making a new one. {ALLOWED}",
            quoted(text)
));
    }
    for part in path.components() {
        if let Component::Normal(name) = part {
            let Some(name) = name.to_str() else { continue };
            // A refusal that already begins with the quoted name (a reserved device name) is not given the path first, which
            // repeated the name: `NUL.json "NUL.json" is a name Windows reserves`.
            check_name(name).map_err(|e| if e.starts_with(&quoted(name)) { e } else { format!("{} {e}", path.display()) })?;
        }
    }
    check_path_length(path)
}

/// The longest whole path Windows takes in an ordinary path, and the longest single name in it (in characters).
pub const MAX_PATH_CHARS: usize = 259;
pub const MAX_NAME_CHARS: usize = 255;

/// The length of the path a command is asked to create: a name of more than 255 characters, or a whole path of more than
/// 259 (not counting a `\\?\` start, which lifts that limit), fails in Windows with a raw "syntax is incorrect". Refused here,
/// in words, before anything is written, so a Preview that passes is a build that can write its files.
pub fn check_path_length(path: &Path) -> Result<(), String> {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let text = absolute.to_string_lossy();
    let long_form = text.starts_with(r"\\?\");
    let whole = text.chars().count();
    if let Some(name) = path.file_name().and_then(|n| n.to_str()).filter(|n| n.chars().count() > MAX_NAME_CHARS) {
        return Err(format!(
            "The file name {} is {} characters long; a name can hold at most {MAX_NAME_CHARS}. Nothing was written. Choose a shorter name.",
            quoted(name),
            name.chars().count()
));
    }
    if !long_form && whole > MAX_PATH_CHARS {
        return Err(format!(
            "The file path {} is {whole} characters long; Windows takes at most {MAX_PATH_CHARS} for the folder and the file name together. Nothing was written. Choose a shorter name or a folder closer to the drive's top.",
            quoted(&text)
));
    }
    Ok(())
}

/// The running program's number for a temporary name. The browser build has no process (and no file system), so it answers 0
/// there instead of asking.
fn process_number() -> u32 {
    #[cfg(target_arch = "wasm32")]
    return 0;
    #[cfg(not(target_arch = "wasm32"))]
    std::process::id()
}

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A new temporary file beside `path`: `.<name>.<process>-<n>.partial`. Returns its path and the open file. A leftover of a
/// stopped program is never reused (the name carries the process and a counter) and is ignored by everything that reads.
pub fn create_staged(path: &Path) -> Result<(PathBuf, File), String> {
    create_staged_with(path, |staged| OpenOptions::new().write(true).create_new(true).open(staged))
}

/// A program killed while writing leaves its hidden temporary file: `.<name>.<process>-<n>.partial` (SAM's writers) or
/// `.sam-xer-<process>-<n>.partial` (the XER export), with a `-journal`, `-shm` or `-wal` file beside it when it was a
/// database. At the next write into a folder, and when a workspace is opened for writing, every such leftover of SAM's own
/// backups, imports and exports left files nothing removed). On Windows a file nobody has written to for a minute is
/// tried with no sharing allowed: a program still writing holds it open, so the try fails and the file is left alone; a leftover nobody
/// holds opens and is removed.
/// Elsewhere nothing is removed. This never touches a file under a final name.
pub fn remove_stale_leftovers(parent: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let Ok(entries) = fs::read_dir(parent) else { return };
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let Some(text) = file_name.to_str() else { continue };
            let mut base = text;
            for companion in ["-journal", "-shm", "-wal"] {
                if let Some(stripped) = text.strip_suffix(companion) {
                    base = stripped;
                }
            }
            let Some(middle) = base.strip_suffix(".partial") else { continue };
            if !middle.starts_with('.') {
                continue;
            }
            let numbers = match middle.strip_prefix(".sam-xer-") {
                Some(rest) => rest,
                None => match middle.rsplit_once('.') {
                    Some((_, tail)) => tail,
                    None => continue,
                },
            };
            let Some((process, counter)) = numbers.split_once('-') else { continue };
            let (Ok(process), Ok(_)) = (process.parse::<u32>(), counter.parse::<u64>()) else { continue };
            if process == process_number() {
                continue;
            }
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            // Another SAM at work lets go of its file for a moment between two steps (30 Dec 2026: of three workspaces made at
            // the same time in one folder, one lost its file so): only what nobody has written to for a minute is left over.
            let still = entry.metadata().and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok()).is_some_and(|age| age.as_secs() >= 60);
            if !still {
                continue;
            }
            if let Ok(held) = OpenOptions::new().read(true).write(true).share_mode(0).open(&path) {
                drop(held);
                let _ = fs::remove_file(&path);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = parent;
    }
}

/// `create_staged` with the caller's way of making the new file (the server makes its key and certificate key files
/// already locked down to the account that runs it; the staged file and the file published from it keep that).
pub fn create_staged_with(path: &Path, open: impl Fn(&Path) -> std::io::Result<File>) -> Result<(PathBuf, File), String> {
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    remove_stale_leftovers(parent);
    loop {
        let staged = parent.join(format!(".{name}.{}-{}.partial", process_number(), NEXT.fetch_add(1, Ordering::Relaxed)));
        match open(staged.as_path()) {
            Ok(file) => return Ok((staged, file)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(crate::file_messages::cannot_create(path, &error)),
        }
    }
}

/// Give a finished temporary file its final name, refusing an existing file, and remove the temporary name. A hard link
/// publishes the whole file at once; where the folder does not support links, a check and a rename do.
pub fn publish_staged(staged: &Path, path: &Path) -> Result<(), String> {
    let published = match fs::hard_link(staged, path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Err(crate::file_messages::cannot_create(path, &error)),
        Err(_) => {
            if fs::symlink_metadata(path).is_ok() {
                Err(crate::file_messages::cannot_create(path, &std::io::Error::from(ErrorKind::AlreadyExists)))
            } else {
                fs::rename(staged, path).map_err(|e| crate::file_messages::cannot_create(path, &e))
            }
        }
    };
    let _ = fs::remove_file(staged);
    published
}

/// A new file: refuses a bad name or an existing file, writes and flushes a temporary file beside it, then renames it
/// into place. A failure removes the temporary file; a stopped program leaves no partial file under the final name.
pub fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_new_with(path, bytes, |staged| OpenOptions::new().write(true).create_new(true).open(staged))
}

/// `write_new` with the caller's way of making the temporary file (see `create_staged_with`).
pub fn write_new_with(path: &Path, bytes: &[u8], open: impl Fn(&Path) -> std::io::Result<File>) -> Result<(), String> {
    check_output_path(path)?;
    if fs::symlink_metadata(path).is_ok() {
        return Err(crate::file_messages::cannot_create(path, &std::io::Error::from(ErrorKind::AlreadyExists)));
    }
    let (staged, mut file) = create_staged_with(path, open)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(error) = written {
        let _ = fs::remove_file(&staged);
        return Err(format!("{}: the file could not be written ({error}). Nothing was left behind; check the free space and try again.", path.display()));
    }
    publish_staged(&staged, path)
}

/// SAM's own state file, replaced whole: written beside it under a temporary name, flushed, then renamed over the old one.
pub fn write_replace(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let (staged, mut file) = create_staged(path)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(error) = written {
        let _ = fs::remove_file(&staged);
        return Err(format!("{}: the file could not be written ({error}).", path.display()));
    }
    fs::rename(&staged, path).map_err(|error| {
        let _ = fs::remove_file(&staged);
        format!("{}: the file could not be saved ({error}).", path.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Names keep the marks right-to-left and Indic scripts need (an imported schedule's names read in); the disguising
    /// direction overrides and control characters are refused; IDs keep the full rule.
    #[test]
    fn a_display_name_keeps_script_marks_and_refuses_disguising_characters() {
        for kept in ["\u{645}\u{634}\u{631}\u{648}\u{639}\u{200F} 1", "\u{6A9}\u{627}\u{631}\u{200C}\u{62E}\u{627}\u{646}\u{647}", "Pump station \u{061C}"] {
            assert_eq!(first_disguising(kept), None, "{kept:?}");
        }
        for refused in ["Pump\u{202E}station", "Pump\tstation", "Pump\u{2066}station", "\u{FEFF}Pump"] {
            assert!(first_disguising(refused).is_some(), "{refused:?}");
        }
        assert!(first_hidden("A\u{200F}1").is_some(), "an ID keeps the full rule");
    }

    #[test]
    fn a_reserved_file_name_is_named_once() {
        let error = check_output_path(Path::new("NUL.json")).unwrap_err();
        assert!(error.starts_with("\"NUL.json\" is a name Windows reserves"), "{error}");
        assert_eq!(error.matches("NUL.json").count(), 1, "{error}");
    }

    /// Round 5, M-A: one list for IDs and file names refuses every invisible or look-alike character; a saved ID from an
    /// earlier build still passes the saved-ID rule and gets a note naming the character.
    #[test]
    fn ids_and_file_names_refuse_every_invisible_or_look_alike_character() {
        let bad = [
            '\u{00AD}', '\u{034F}', '\u{115F}', '\u{1160}', '\u{17B4}', '\u{17B5}', '\u{180B}', '\u{180E}', '\u{180F}', '\u{2028}', '\u{2029}',
            '\u{2800}', '\u{3164}', '\u{FFA0}', '\u{FE00}', '\u{FE0F}', '\u{FFF9}', '\u{FFFC}', '\u{E0001}', '\u{E0041}', '\u{E0100}',
            '\u{E000}', '\u{F8FF}', '\u{F0000}', '\u{10FFFD}', '\u{1D173}', '\u{00A0}', '\u{1680}', '\u{2000}', '\u{2003}', '\u{200A}',
            '\u{202F}', '\u{205F}', '\u{3000}', '\u{200B}', '\u{FEFF}', '\u{202E}',
        ];
        for c in bad {
            let id = format!("SO{c}FT");
            assert!(crate::workspace::check_compat_id(&id).is_err(), "ID U+{:04X}", u32::from(c));
            assert!(crate::workspace::check_compat_resource_id(&id).is_err(), "resource ID U+{:04X}", u32::from(c));
            assert!(check_name(&format!("copy{c}.json")).is_err(), "file name U+{:04X}", u32::from(c));
            assert!(check_output_path(Path::new(&format!("out\\copy{c}.json"))).is_err(), "path U+{:04X}", u32::from(c));
            assert!(crate::workspace::check_saved_compat_id(&id).is_ok(), "a saved ID U+{:04X} still opens", u32::from(c));
            if !c.is_control() {
                let note = crate::workspace::hidden_saved_id_note(&id).unwrap();
                assert!(note.contains(&format!("U+{:04X}", u32::from(c))) && note.contains("rename"), "{note}");
            }
        }
        for good in ["BEW/1000", "NORTHSTAR GRID", "caf\u{E9}-1", "\u{645}\u{634}\u{631}\u{648}\u{639}1"] {
            assert!(crate::workspace::check_compat_id(good).is_ok(), "{good}");
        }
        assert!(crate::workspace::check_saved_compat_id("A\u{9}1").is_err(), "a control character is still refused in a saved ID");
    }

    /// Round 6, R-B 1 and 2: a new ID refuses every Unicode format character, a combining mark at its start, fullwidth and
    /// halfwidth forms and a mix of Latin with Cyrillic or Greek letters, naming the character; a saved ID with any of them
    /// still passes the saved-ID rule, and one script's letters are fine.
    #[test]
    fn a_new_id_refuses_format_characters_leading_marks_and_look_alikes_but_a_saved_id_keeps_working() {
        let format_characters = [
            '\u{070F}', '\u{1BCA0}', '\u{1BCA1}', '\u{1BCA2}', '\u{1BCA3}', '\u{13430}', '\u{13437}', '\u{1343F}', '\u{0600}', '\u{0601}',
            '\u{0602}', '\u{0603}', '\u{0604}', '\u{0605}', '\u{06DD}', '\u{0890}', '\u{0891}', '\u{08E2}', '\u{110BD}', '\u{110CD}', '\u{180E}',
            '\u{2060}', '\u{2064}', '\u{206F}', '\u{FFF9}', '\u{FFFB}', '\u{1D173}', '\u{1D17A}', '\u{E0001}', '\u{E0020}', '\u{E007F}',
        ];
        for c in format_characters {
            assert!(is_format_character(c) && is_hidden_or_control(c), "U+{:04X}", u32::from(c));
            let id = format!("MG{c}CC");
            let error = crate::workspace::check_compat_id(&id).unwrap_err();
            assert!(error.contains(&format!("U+{:04X}", u32::from(c))), "{error}");
            assert!(crate::workspace::check_compat_resource_id(&id).is_err(), "resource U+{:04X}", u32::from(c));
            assert!(crate::workspace::check_saved_compat_id(&id).is_ok(), "saved U+{:04X}", u32::from(c));
            assert!(crate::workspace::check_saved_compat_resource_id(&id).is_ok(), "saved resource U+{:04X}", u32::from(c));
        }
        for mark in ['\u{0300}', '\u{20DD}', '\u{0301}', '\u{064B}', '\u{093E}', '\u{0E31}'] {
            let id = format!("{mark}A1");
            let error = crate::workspace::check_compat_id(&id).unwrap_err();
            assert!(error.contains("combining mark") && error.contains(&format!("U+{:04X}", u32::from(mark))), "{error}");
            assert!(crate::workspace::check_saved_compat_id(&id).is_ok());
        }
        assert!(crate::workspace::check_compat_id("A\u{0301}1").is_ok(), "a mark after a letter is an accented letter");
        let mixed = crate::workspace::check_compat_id("MG\u{410}CC").unwrap_err();
        assert!(mixed.contains("Latin") && mixed.contains("Cyrillic") && mixed.contains("U+0410"), "{mixed}");
        let greek = crate::workspace::check_compat_resource_id("MG\u{391}CC").unwrap_err();
        assert!(greek.contains("Latin") && greek.contains("Greek") && greek.contains("U+0391"), "{greek}");
        // Greek used as a symbol beside Latin is no look-alike (decided 19 Dec 2026).
        for symbol in ["\u{394}CHG-01", "\u{3A3}-total", "\u{3A9}-ohm", "\u{3B1}\u{3B2}-01"] {
            assert!(crate::workspace::check_compat_id(symbol).is_ok(), "{symbol}");
        }
        // Round 7: the three look-alikes the testers found, and noncharacters, are refused in a new ID and kept in a saved one.
        for lookalike in ["MG\u{3B1}CC", "\u{3B1}\u{3B2}-test", "MG\u{4CF}CC", "MG\u{417}CC"] {
            assert!(crate::workspace::check_compat_id(lookalike).is_err(), "{lookalike}");
            assert!(crate::workspace::check_compat_resource_id(lookalike).is_err(), "{lookalike}");
            assert!(crate::workspace::check_saved_compat_id(lookalike).is_ok(), "{lookalike}");
        }
        for bad in ['\u{FDD0}', '\u{FDEF}', '\u{FFFE}', '\u{1FFFE}', '\u{10FFFF}'] {
            let id = format!("MG{bad}CC");
            let error = crate::workspace::check_compat_id(&id).unwrap_err();
            assert!(error.contains(&format!("U+{:04X}", u32::from(bad))), "{error}");
            assert!(crate::workspace::check_compat_resource_id(&id).is_err());
            assert!(crate::workspace::check_saved_compat_id(&id).is_ok());
        }
        for wide in ['\u{FF21}', '\u{FF11}', '\u{FF76}', '\u{FFE1}'] {
            let error = crate::workspace::check_compat_id(&format!("A{wide}")).unwrap_err();
            assert!(error.contains("width") && error.contains(&format!("U+{:04X}", u32::from(wide))), "{error}");
            assert!(crate::workspace::check_saved_compat_id(&format!("A{wide}")).is_ok());
        }
        assert!(crate::workspace::check_saved_compat_id("MG\u{410}CC").is_ok(), "a saved mixed-script ID still works");
        for fine in ["\u{410}\u{411}\u{412}-1", "\u{391}\u{392}\u{393}2", "MGACC", "caf\u{E9}-1", "\u{645}\u{634}\u{631}1", "A1/2 (x)"] {
            assert!(crate::workspace::check_compat_id(fine).is_ok(), "{fine}");
            assert!(crate::workspace::check_compat_resource_id(fine).is_ok(), "{fine}");
        }
    }

    /// A display name keeps zero-width joiners, U+200B and direction marks, and refuses overrides, isolates and U+FEFF.
    #[test]
    fn a_display_text_refuses_only_the_disguising_characters() {
        assert!(refuse_disguising("The event name", "Delay\u{200B}notice \u{200F}").is_ok());
        for bad in ["Evil\u{202E}fdp", "\u{FEFF}Name", "a\u{2066}b"] {
            let e = refuse_disguising("The event name", bad).unwrap_err();
            assert!(e.contains("U+"), "{e}");
        }
    }

    /// Round 6: a refusal shows a path as people write it and names an invisible character instead of printing it.
    #[test]
    fn a_refusal_shows_paths_plainly_and_names_invisible_characters() {
        assert_eq!(quoted(r"\\?\D:\plans\x.json"), "\"D:\\plans\\x.json\"");
        assert_eq!(quoted("a\u{2800}b"), "\"a<U+2800>b\"");
        let e = refuse_hidden("The name", "x\u{FFFC}y").unwrap_err();
        assert!(e.contains("<U+FFFC>") && e.contains("U+FFFC"), "{e}");
        assert!(refuse_disguising_note("The note", "line one\nline two", 100).is_ok());
        assert!(refuse_disguising_note("The note", "bell\u{7}", 100).is_err());
        assert!(refuse_disguising_note("The note", "bom\u{FEFF}", 100).is_err());
        assert!(refuse_disguising_note("The note", &"x".repeat(101), 100).is_err());
        assert!(refuse_disguising_limited("The name", "Event\u{202E}", 100).is_err());
    }

    /// A name over 255 characters, or a path over 259, is refused in words before anything is written.
    #[test]
    fn a_path_too_long_for_windows_is_refused_in_words() {
        let long = "a".repeat(256);
        let e = check_path_length(Path::new(&format!("{long}.zip"))).unwrap_err();
        assert!(e.contains("Nothing was written"), "{e}");
        assert!(check_path_length(Path::new("short.zip")).is_ok());
        let deep = format!("D:\\{}\\x.zip", "b".repeat(260));
        assert!(check_path_length(Path::new(&deep)).is_err());
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sam-safe-files-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn device_names_colons_and_hidden_characters_are_refused() {
        for bad in ["CON.json", "con", "NUL.txt", "lpt1.xer", "COM9.json", "aux.", "a\u{202E}txt.xer", "a\u{200F}b", "x ", "y.", "a:b", "a*b"] {
            assert!(check_name(bad).is_err(), "{bad}");
        }
        for good in ["plan.xer", "CONTROL.json", "COM10.json", "Report (2).html", "console.txt"] {
            assert!(check_name(good).is_ok(), "{good}");
        }
        assert!(check_output_path(Path::new("existing.out:evil")).is_err());
        assert!(check_output_path(Path::new("D:\\plans\\x.out:evil")).is_err());
        // Only Windows reads D: as a drive; elsewhere it is a name with a colon in it.
        assert_eq!(check_output_path(Path::new("D:\\plans\\x.out")).is_ok(), cfg!(windows));
        assert!(check_output_path(Path::new("out\\CON.json")).is_err());
        assert!(check_output_path(Path::new("out\\a\u{202E}txt.xer")).is_err());
    }

    #[test]
    fn device_paths_and_changed_characters_are_refused_in_plain_words() {
        let device = check_output_path(Path::new("\\\\.\\NUL")).unwrap_err();
        assert!(device.contains("device"), "{device}");
        assert!(check_output_path(Path::new("\\\\.\\COM1")).is_err());
        let changed = refuse_changed_characters("The analysis name", "a:b", &['-']).unwrap_err();
        assert!(changed.contains("':'") && changed.contains("Nothing was changed"), "{changed}");
        assert!(refuse_changed_characters("The analysis name", "a\u{202E}b", &[]).is_err());
        assert!(refuse_changed_characters("The analysis name", "Event 12-b", &['-']).is_ok());
        assert!(check_saved_text("The project ID", "A\u{200B}1").is_err());
        assert!(crate::workspace::check_compat_id("A\u{202E}1").is_err());
        assert!(crate::workspace::check_compat_id("BEW/1000 (a)").is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn a_leftover_of_a_stopped_program_is_removed_at_the_next_write_into_the_folder() {
        let dir = folder("stale");
        let names = [
            ".out.json.4000000-0.partial",
            ".other.json.4000000-0.partial",
            ".out.sambackup.4000001-3.partial",
            ".out.sambackup.4000001-3.partial-journal",
            ".out.sambackup.4000001-3.partial-wal",
            ".sam-xer-4000002-1.partial",
        ];
        for name in names {
            fs::write(dir.join(name), b"half").unwrap();
            OpenOptions::new().write(true).open(dir.join(name)).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(120)).unwrap();
        }
        // Another program's, written a moment ago: it is at work.
        let fresh = dir.join(".out.json.4000003-0.partial");
        fs::write(&fresh, b"half").unwrap();
        // Not SAM's naming: never touched.
        let mine = dir.join(".notes.partial");
        fs::write(&mine, b"keep").unwrap();
        write_new(&dir.join("out.json"), b"{}").unwrap();
        for name in names {
            assert!(!dir.join(name).exists(), "{name} is cleaned");
        }
        assert!(mine.exists(), "a file that is not SAM's naming is not touched");
        assert!(fresh.exists(), "a file somebody is writing is not a leftover");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_file_appears_whole_under_its_own_name_and_an_existing_one_is_kept() {
        let dir = folder("write");
        let target = dir.join("out.json");
        write_new(&target, b"{\"a\":1}").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"{\"a\":1}");
        let again = write_new(&target, b"other").unwrap_err();
        assert!(again.contains("already exists"), "{again}");
        assert_eq!(fs::read(&target).unwrap(), b"{\"a\":1}");
        let leftovers: Vec<_> = fs::read_dir(&dir).unwrap().filter_map(Result::ok).filter(|e| e.file_name().to_string_lossy().ends_with(".partial")).collect();
        assert!(leftovers.is_empty(), "a temporary file was left behind");
        assert!(write_new(&dir.join("NUL.json"), b"x").is_err());
        assert!(write_new(&dir.join("missing-folder").join("x.json"), b"x").unwrap_err().contains("folder"));
        write_replace(&target, b"new").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        let _ = fs::remove_dir_all(&dir);
    }
}
