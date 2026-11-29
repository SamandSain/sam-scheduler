//! Interactive password input and reviewed password actions on the shared server.
use sam_lan_client::Client;
use serde_json::{Value, json};
use std::path::Path;

pub(super) fn run(args: &[&str]) -> Option<Result<u8, String>> {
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
    sam_domain::strict_json::parse(&sam_compare::read_bounded(Path::new(file))?)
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
    let client = Client::from_saved_session(origin)?;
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
        Client::from_saved_session(origin)?.commit_own_password(&approval)
    }.map_err(|e| e.to_string())?;
    super::print_json(&receipt)?;
    Ok(0)
}

#[cfg(windows)]
pub(crate) fn read_password(prompt: &str) -> Result<String, String> {
    use std::{io::{self, IsTerminal, Write}, path::PathBuf, process::{Command, Stdio}};
    // A scripted run opts in with SAM_PASSWORD_STDIN=1 and sends the password as
    // the one line on standard input: it is never on a command line or in the environment.
    if std::env::var_os("SAM_PASSWORD_STDIN").is_some_and(|v| v == "1") {
        let mut line = String::new();
        io::stdin().read_line(&mut line).map_err(|_| "Could not read the password from standard input.")?;
        let line = line.trim_end_matches(['\r', '\n']).to_owned();
        if line.is_empty() || line.len() > 1024 { return Err("The password on standard input is empty or too long.".into()); }
        return Ok(line);
    }
    if !io::stdin().is_terminal() { return Err("Enter the password at an interactive Windows console.".into()); }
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
pub(crate) fn read_password(_prompt: &str) -> Result<String, String> {
    Err("Interactive SAM password entry requires Windows. Set SAM_LAN_TOKEN on this platform.".into())
}
