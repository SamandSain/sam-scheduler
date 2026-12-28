//! Interactive password input and reviewed password actions on the shared server.
use sam_lan_client::Client;
use serde_json::{Value, json};
use std::path::Path;

const SCRIPTED: &str = "Enter the password at an interactive console, or give it without typing: add --password-stdin and send the \
password as a line on standard input (one line for each prompt), or add --password-file FILE to read it from a file \
(one line for each prompt; a Confirm prompt repeats the line before it). The password is never taken from the command line itself.";

/// Where a scripted run gets its passwords from: standard input, or the lines of a file read once.
enum Scripted {
    Stdin,
    File { lines: std::collections::VecDeque<String>, last: Option<String> },
}

static SCRIPTED_SOURCE: std::sync::Mutex<Option<Scripted>> = std::sync::Mutex::new(None);

fn set_scripted(source: Scripted) {
    *SCRIPTED_SOURCE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(source);
}

/// Removes `--password-stdin` and `--password-file FILE` from a password command and records where the passwords come from.
fn take_password_options<'a>(args: &[&'a str]) -> Result<Vec<&'a str>, String> {
    let mut rest = Vec::new();
    let mut at = 0;
    while at < args.len() {
        match args[at] {
            "--password-stdin" => set_scripted(Scripted::Stdin),
            "--password-file" => {
                at += 1;
                let file = args.get(at).ok_or("--password-file needs the name of a file holding the password.")?;
                let text = sam_domain::text_input::text(&sam_compare::read_bounded(Path::new(file))?)
.map_err(|e| format!("The password file {file}: {e}"))?;
                // A leading byte-order mark (Windows PowerShell 5.1 writes one with -Encoding UTF8) is not part of the password.
                let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
                let lines = text.lines().map(|line| line.trim_end_matches('\r').to_owned()).collect();
                set_scripted(Scripted::File { lines, last: None });
            }
            other => rest.push(other),
        }
        at += 1;
    }
    Ok(rest)
}

/// not say which line was missing).
fn scripted_line(line: &str, prompt: &str) -> Result<String, String> {
    if line.is_empty() {
        return Err(format!(
            "The line for the \"{prompt}\" prompt is empty or missing. {LINES_NEEDED}"
));
    }
    if line.len() > 1024 {
        return Err(format!("The line for the \"{prompt}\" prompt is longer than 1024 bytes. A password is at most 1024 bytes."));
    }
    Ok(line.to_owned())
}

const LINES_NEEDED: &str = "With --password-stdin send one line for each prompt, the Confirm prompt included (a password change is the current password, the new password, then the new password again); with --password-file the Confirm prompt repeats the line before it, so the file holds the current password and the new password only.";

/// The scripted password for this prompt, or None when no scripted source was asked for.
fn scripted_password(prompt: &str) -> Option<Result<String, String>> {
    let mut source = SCRIPTED_SOURCE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if source.is_none() && std::env::var_os("SAM_PASSWORD_STDIN").is_some_and(|v| v == "1") {
        *source = Some(Scripted::Stdin);
    }
    Some(match source.as_mut()? {
        Scripted::Stdin => {
            // A scripted run sends each password as one line on standard
            // input: it is never on a command line or in the environment.
            let mut line = String::new();
            match std::io::stdin().read_line(&mut line) {
                Ok(_) => scripted_line(line.strip_prefix('\u{feff}').unwrap_or(&line).trim_end_matches(['\r', '\n']), prompt),
                Err(_) => Err("Could not read the password from standard input.".into()),
            }
        }
        Scripted::File { lines, last } => {
            if prompt.starts_with("Confirm") && let Some(previous) = last.clone() { return Some(Ok(previous)); }
            match lines.pop_front() {
                Some(line) => scripted_line(&line, prompt).inspect(|line| *last = Some(line.clone())),
                None => Err(format!("The password file has no line left for the \"{prompt}\" prompt. {LINES_NEEDED}")),
            }
        }
    })
}

pub(super) fn run(args: &[&str]) -> Option<Result<u8, String>> {
    if !matches!(args.first(), Some(&("sign-in" | "preview-account-password" | "preview-password-change"))) {
        return run_checked(args);
    }
    let stripped = match take_password_options(args) { Ok(rest) => rest, Err(error) => return Some(Err(error)) };
    run_checked(&stripped)
}

fn run_checked(args: &[&str]) -> Option<Result<u8, String>> {
    Some(match args {
        ["sign-in", origin, username] => sign_in(origin, username),
        ["sign-out", origin] => Client::sign_out(origin).map(|()| {
            println!("Signed out of SAM.");
            0
        }),
        ["preview-account-password", origin, file] => preview_admin(origin, file),
        ["commit-account-password", origin, file] => commit(origin, file, true),
        ["preview-password-change", origin] => preview_own(origin),
        ["commit-password-change", origin, file] => commit(origin, file, false),
        _ => return None,
    })
}

fn sign_in(origin: &str, username: &str) -> Result<u8, String> {
    let password = read_password("Password")?;
    let account = Client::sign_in(origin, username, &password)?;
    println!("Signed in to SAM as {account}.");
    Ok(0)
}

fn read_json(file: &str) -> Result<Value, String> {
    sam_compare::read_json(Path::new(file))
}

fn new_password() -> Result<String, String> {
    let password = read_password("New password")?;
    if password != read_password("Confirm new password")? { return Err("The new passwords do not match.".into()); }
    Ok(password)
}

fn preview_admin(origin: &str, file: &str) -> Result<u8, String> {
    let request = read_json(file)?;
    let client = Client::from_env(origin)?;
    let review: Value = client.preview_account_password(&request, &new_password()?).map_err(|e| e.to_string())?;
    super::print_json(&review)?;
    Ok(0)
}

fn preview_own(origin: &str) -> Result<u8, String> {
    let client = Client::from_env(origin)?;
    let current = read_password("Current password")?;
    let review: Value = client.preview_own_password(&current, &new_password()?).map_err(|e| e.to_string())?;
    super::print_json(&review)?;
    Ok(0)
}

fn commit(origin: &str, file: &str, admin: bool) -> Result<u8, String> {
    let review = read_json(file)?;
    let request = review.get("request").ok_or("Use the saved password Preview JSON.")?;
    let sha = review["preview_sha256"].as_str().ok_or("The password Preview is missing its identity.")?;
    let approval = json!({"request": request, "preview_sha256": sha});
    let receipt: Value = if admin {
        Client::from_env(origin)?.admin_post("/api/v1/admin/accounts", &approval)
    } else {
        Client::from_env(origin)?.commit_own_password(&approval)
    }.map_err(|e| e.to_string())?;
    super::print_json(&receipt)?;
    Ok(0)
}

#[cfg(windows)]
pub(crate) fn read_password(prompt: &str) -> Result<String, String> {
    use std::{io::{self, IsTerminal, Write}, path::PathBuf, process::{Command, Stdio}};
    // A scripted run (--password-stdin, --password-file, or SAM_PASSWORD_STDIN=1) never prompts.
    if let Some(scripted) = scripted_password(prompt) { return scripted; }
    if !io::stdin().is_terminal() { return Err(SCRIPTED.into()); }
    const PROMPT: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$text = [Text.StringBuilder]::new()
while ($true) {
    $key = [Console]::ReadKey($true)
    if ($key.Key -eq 'Escape') { exit 1 }
    if ($key.Key -eq 'Enter') { break }
    if ($key.Key -eq 'Backspace') {
        if ($text.Length -gt 0) { $text.Length -= 1 }
    } elseif (-not [char]::IsControl($key.KeyChar)) {
        if ($text.Length -ge 1024) { exit 1 }
        [void]$text.Append($key.KeyChar)
    }
}
[Console]::Write($text.ToString())
"#;
    let windows = std::env::var_os("SystemRoot").ok_or("Windows console input is unavailable.")?;
    let powershell = PathBuf::from(windows).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    eprint!("{prompt} (input hidden, Esc cancels): ");
    io::stderr().flush().map_err(|_| "Could not display the password prompt.")?;
    let captured = Command::new(powershell).args(["-NoProfile", "-NonInteractive", "-Command", PROMPT])
.stdin(Stdio::inherit()).stdout(Stdio::piped()).stderr(Stdio::null()).output();
    eprintln!();
    let output = captured.map_err(|_| "Could not read the password from the console.")?;
    if !output.status.success() { return Err("Password entry was cancelled or the console was unavailable.".into()); }
    String::from_utf8(output.stdout).map_err(|_| "The console returned invalid password input.".into())
}

#[cfg(not(windows))]
pub(crate) fn read_password(prompt: &str) -> Result<String, String> {
    use std::io::{IsTerminal, stdin};
    if let Some(scripted) = scripted_password(prompt) { return scripted; }
    if !stdin().is_terminal() { return Err(SCRIPTED.into()); }
    sam_service_host::read_hidden(&format!("{prompt} (input hidden, Ctrl+C cancels): ")).map_err(|error| format!("Could not read the password from the terminal: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_file_feeds_each_prompt_and_a_confirm_repeats_the_line_before() {
        let file = std::env::temp_dir().join(format!("sam-password-file-test-{}.txt", std::process::id()));
        std::fs::write(&file, "old password one\r\nnew password two\n").unwrap();
        let path = file.to_string_lossy().into_owned();
        let rest = take_password_options(&["https://sam.example", "--password-file", &path, "maria"]).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(rest, ["https://sam.example", "maria"], "the option and its file name are removed from the command");
        assert_eq!(scripted_password("Current password").unwrap().unwrap(), "old password one");
        assert_eq!(scripted_password("New password").unwrap().unwrap(), "new password two");
        assert_eq!(scripted_password("Confirm new password").unwrap().unwrap(), "new password two");
        assert!(scripted_password("Another password").unwrap().is_err(), "the file has no line left");
        assert!(SCRIPTED.contains("--password-stdin") && SCRIPTED.contains("--password-file"), "the message names both ways");
        assert!(take_password_options(&["--password-file"]).is_err());
        // A file saved with a UTF-8 byte-order mark (Windows PowerShell 5.1 -Encoding UTF8) gives the password as typed.
        std::fs::write(&file, b"\xef\xbb\xbfBomPassword-long-enough\r\n").unwrap();
        take_password_options(&["--password-file", &path]).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(scripted_password("Password").unwrap().unwrap(), "BomPassword-long-enough");
    }
    /// Round 2: the error names the prompt whose line is missing and says how many lines each way needs.
    #[test]
    fn a_missing_line_names_its_prompt_and_how_many_lines_each_way_needs() {
        let said = scripted_line("", "Confirm new password").unwrap_err();
        assert!(said.contains("\"Confirm new password\""), "{said}");
        assert!(said.contains("--password-stdin") && said.contains("--password-file") && said.contains("repeats"), "{said}");
        assert!(!said.contains("empty or too long"), "{said}");
        assert_eq!(scripted_line("a password", "Password").unwrap(), "a password");
        assert!(scripted_line(&"x".repeat(1025), "Password").unwrap_err().contains("1024"));
    }
}
