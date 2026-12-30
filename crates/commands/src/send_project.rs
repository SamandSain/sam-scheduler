//! File > Send Project (EXCHANGE-016): an unsent email draft holding the open project's XER as an attachment, with
//! the project's name as the subject. SAM writes a standard `.eml` draft (header `X-Unsent: 1`, so a mail program
//! opens it as a message to finish and send) and the desktop hands it to the computer's mail program. SAM never
//! sends the message itself and holds no mail credentials.
//!
//! The 22.12 release behaviour taken from the standard help page "Export and email an XER project" (documentation, not observed):
//! File > Send Project creates an XER export, opens the computer's email system with the file attached and the
//! subject filled with the project name; with no email system a Create a Mail Profile wizard opens, and cancelling it
//! leaves the XER in the Temp folder. SAM's equivalents: the draft file is always written first (a create-only file in
//! No project open means no draft (the menu line is disabled and the call refuses). The standard exact file name and
//! subject text beyond the project name are not established.
use crate::{Result, Session, write_new, xer_batch::{self, Route}};
use sam_lang::{tr, trs};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Where a person without SAM looks at a schedule: the file opens in the browser and is sent nowhere.
pub const OPEN_IN_BROWSER: &str = "https://cloud.samandsain.com/try/";

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Draft {
    pub subject: String,
    pub attachment_name: String,
    pub attachment_bytes: usize,
    pub attachment_sha256: String,
    /// The whole `.eml` message.
    #[serde(skip)]
    pub eml: Vec<u8>,
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() { out.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char); } else { out.push('='); }
        }
    }
    out
}

fn wrapped(encoded: &str) -> String {
    encoded.as_bytes().chunks(76).map(|line| format!("{}\r\n", String::from_utf8_lossy(line))).collect()
}

/// A header value: plain when it is printable ASCII, otherwise one RFC 2047 encoded word per 30 characters.
fn header_text(text: &str) -> String {
    let clean: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    if clean.is_ascii() { return clean; }
    let chars: Vec<char> = clean.chars().collect();
    chars.chunks(30).map(|part| format!("=?UTF-8?B?{}?=", base64(part.iter().collect::<String>().as_bytes()))).collect::<Vec<_>>().join("\r\n ")
}

/// A file-name-safe form of the project ID (letters, digits, dot, dash, underscore).
pub fn safe_name(id: &str) -> String {
    let name: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' }).collect();
    if name.is_empty() || name.starts_with('.') { format!("project{name}") } else { name }
}

/// A recipient is optional (the planner can type it in the mail program). One address, no spaces or controls.
pub fn check_recipient(to: &str) -> Result<()> {
    let to = to.trim();
    if to.is_empty() { return Ok(()); }
    let ok = to.len() <= 254 && !to.chars().any(|c| c.is_control() || c.is_whitespace() || matches!(c, ',' | ';' | '<' | '>'))
        && to.split_once('@').is_some_and(|(local, domain)| !local.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.'));
    if ok { Ok(()) } else { Err("Type one email address like name@example.com, or leave it empty and choose the recipient in your mail program.".into()) }
}

/// The draft for the open project. `export_date` and `currency` are needed only by a project created in SAM. With
/// `how_to_open` the message also says how to look at the file without SAM.
pub fn build(session: &Session, to: &str, export_date: Option<&str>, currency: Option<&str>, how_to_open: bool) -> Result<Draft> {
    check_recipient(to)?;
    let scratch = std::env::temp_dir().join(format!("sam-send-project-{}-{}.xer", std::process::id(), safe_name(&session.document().input.project.id)));
    let _ = std::fs::remove_file(&scratch);
    let exported = xer_batch::export_session(session, Route::Schedule, export_date, currency, &scratch);
    let bytes = exported.and_then(|()| std::fs::read(&scratch).map_err(|e| e.to_string()));
    let _ = std::fs::remove_file(&scratch);
    let bytes = bytes?;
    Ok(assemble(&session.document().name, &session.document().input.project.id, to.trim(), &bytes, how_to_open))
}

/// The message itself, from a project name, its ID and the XER bytes.
pub fn assemble(project_name: &str, project_id: &str, to: &str, xer: &[u8], how_to_open: bool) -> Draft {
    let subject = if project_name.trim().is_empty() { project_id.to_owned() } else { project_name.to_owned() };
    let attachment_name = format!("{}.xer", safe_name(project_id));
    let sha = sam_domain::sha256(xer);
    let boundary = format!("sam-send-project-{}", &sha[..24]);
    let id: String = project_id.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let mut body = trs(format!("The XER file for project {id} is attached."));
    if how_to_open {
        body.push_str(&format!("\r\n\r\n{}\r\n{OPEN_IN_BROWSER}", tr("To look at it without SAM, save the file and choose it on this page. It opens in your browser and stays on your computer.")));
    }
    let eml = message(&subject, to, &body, &attachment_name, xer, &boundary);
    Draft { subject, attachment_name, attachment_bytes: xer.len(), attachment_sha256: sha, eml }
}

/// An unsent message (`X-Unsent: 1`: a mail program opens it to be finished and sent) with one file attached.
pub fn message(subject: &str, to: &str, body: &str, attachment_name: &str, attachment: &[u8], boundary: &str) -> Vec<u8> {
    let mut eml = String::new();
    eml.push_str("X-Unsent: 1\r\n");
    eml.push_str(&format!("To: {}\r\n", header_text(to)));
    eml.push_str(&format!("Subject: {}\r\n", header_text(subject)));
    eml.push_str("MIME-Version: 1.0\r\n");
    eml.push_str(&format!("Content-Type: multipart/mixed; boundary=\"{boundary}\"\r\n\r\n"));
    let (encoding, text) = if body.is_ascii() { ("7bit", format!("{body}\r\n")) } else { ("base64", wrapped(&base64(body.as_bytes()))) };
    eml.push_str(&format!("--{boundary}\r\nContent-Type: text/plain; charset=\"utf-8\"\r\nContent-Transfer-Encoding: {encoding}\r\n\r\n{text}\r\n"));
    eml.push_str(&format!("--{boundary}\r\nContent-Type: application/octet-stream; name=\"{attachment_name}\"\r\n"));
    eml.push_str(&format!("Content-Disposition: attachment; filename=\"{attachment_name}\"\r\nContent-Transfer-Encoding: base64\r\n\r\n"));
    eml.push_str(&wrapped(&base64(attachment)));
    eml.push_str(&format!("\r\n--{boundary}--\r\n"));
    eml.into_bytes()
}

/// Write the draft as `<folder>/<project>-draft.eml`, create-only: an existing draft is never replaced.
pub fn write_draft(folder: &Path, project_id: &str, draft: &Draft) -> Result<PathBuf> {
    if !folder.is_dir() { return Err(format!("{} is not a folder. Choose an existing folder for the draft.", folder.display())); }
    let path = folder.join(format!("{}-draft.eml", safe_name(project_id)));
    write_new(&path, &draft.eml)?;
    Ok(path)
}

/// True when the computer has a program registered for `.eml` drafts (the check SAM can make for "a mail profile").
pub fn mail_program_available() -> bool {
    use std::process::{Command, Stdio};
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        Command::new("cmd").args(["/C", "assoc", ".eml"]).creation_flags(0x0800_0000)
.stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    }
    #[cfg(not(windows))]
    {
        Command::new("xdg-mime").args(["query", "default", "message/rfc822"]).stderr(Stdio::null()).output()
.is_ok_and(|o| o.status.success() && !o.stdout.iter().all(u8::is_ascii_whitespace))
    }
}

/// Hand the saved draft to the computer's mail program. The draft file stays either way.
pub fn open_in_mail_program(path: &Path) -> Result<()> {
    use std::process::{Command, Stdio};
    if !mail_program_available() {
        return Err(format!("No mail program is set up to open drafts. The draft is saved at {}; open it from there once a mail program is set up, or attach the XER yourself.", path.display()));
    }
    #[cfg(windows)]
    let spawned = {
        use std::os::windows::process::CommandExt;
        Command::new("cmd").args(["/C", "start", ""]).arg(path).creation_flags(0x0800_0000).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
    };
    #[cfg(not(windows))]
    let spawned = Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }).arg(path).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    spawned.map(|_| ()).map_err(|e| format!("The mail program could not be started ({e}). The draft is saved at {}.", path.display()))
}
