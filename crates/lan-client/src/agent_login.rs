//! Browser sign-in for command-line processes. Only public registration data and
//! a challenge go into the browser URL. The callback listener is loopback-only.
use super::{
    cloud_sign_in::{browser_answer, random_text},
    http_client, server_origin,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    net::{Ipv4Addr, TcpListener},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

static ENABLED: AtomicBool = AtomicBool::new(false);
const STORE_ERROR: &str = "Could not access the saved command-line sign-in.";
const AGAIN: &str = "Sign in again with sam-scheduler login ORIGIN.";

/// Desktop password sessions and CLI grants are independent.
pub fn enable() {
    ENABLED.store(true, Ordering::Relaxed);
}

#[derive(Deserialize, Serialize)]
struct Tokens {
    client_id: String,
    access: String,
    refresh: String,
    until: u64,
}

#[derive(Deserialize)]
struct Reply {
    access_token: String,
    refresh_token: String,
    expires_in: u64,
}

fn now() -> u64 {
    std::time::SystemTime::now()
.duration_since(std::time::UNIX_EPOCH)
.unwrap_or_default()
.as_secs()
}

fn key(origin: &Url) -> String {
    sam_domain::sha256(origin.as_str().as_bytes())
}

fn saved(origin: &Url) -> Result<Option<Tokens>, String> {
    vault(&key(origin), "read", "")?
.map(|s| serde_json::from_str(&s).map_err(|_| AGAIN.to_owned()))
.transpose()
}

fn trade(origin: &Url, id: &str, fields: &[(&str, &str)]) -> Result<String, String> {
    let mut body = fields.to_vec();
    let resource = origin.join("/mcp").map_err(|_| AGAIN)?;
    body.push(("client_id", id));
    body.push(("resource", resource.as_str()));
    let at = now();
    let reply: Reply = http_client()?
.post(origin.join("/oauth/token").map_err(|_| AGAIN)?)
.form(&body)
.send()
.and_then(|r| r.error_for_status())
.and_then(|r| r.json())
.map_err(|_| AGAIN)?;
    let values = Tokens {
        client_id: id.into(),
        access: reply.access_token,
        refresh: reply.refresh_token,
        until: at.saturating_add(reply.expires_in),
    };
    vault(
        &key(origin),
        "write",
        &serde_json::to_string(&values).map_err(|_| STORE_ERROR)?,
)?;
    Ok(values.access)
}

// Serialize rotations across simultaneous commands. The lock contains no sign-in data.
fn lock(origin: &Url) -> Result<std::fs::File, String> {
    let mut file = std::env::var_os(if cfg!(windows) { "LOCALAPPDATA" } else { "HOME" })
.map(std::path::PathBuf::from)
.ok_or(STORE_ERROR)?;
    file.push(format!(".sam-login-{}.lock", key(origin)));
    let file = std::fs::OpenOptions::new()
.create(true)
.truncate(false)
.read(true)
.write(true)
.open(file)
.map_err(|_| STORE_ERROR)?;
    file.lock().map_err(|_| STORE_ERROR)?;
    Ok(file)
}

pub(crate) fn access(origin: &Url) -> Result<Option<String>, String> {
    if !ENABLED.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let Some(current) = saved(origin)? else { return Ok(None) };
    if current.until > now() + 45 {
        return Ok(Some(current.access));
    }
    let _lock = lock(origin)?;
    let current = saved(origin)?.ok_or(AGAIN)?;
    if current.until > now() + 45 {
        return Ok(Some(current.access));
    }
    trade(
        origin,
        &current.client_id,
        &[("grant_type", "refresh_token"), ("refresh_token", &current.refresh)],
)
.map(Some)
}

pub fn login(address: &str) -> Result<(), String> {
    let origin = server_origin(address)?;
    let listener =
        TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| "Could not open the browser return port.")?;
    listener.set_nonblocking(true).map_err(|_| AGAIN)?;
    let redirect = format!(
        "http://127.0.0.1:{}/signed-in",
        listener.local_addr().map_err(|_| AGAIN)?.port()
);
    #[derive(Deserialize)]
    struct Registered {
        client_id: String,
    }
    let reg: Registered = http_client()?.post(origin.join("/oauth/register").map_err(|_| AGAIN)?)
.json(&serde_json::json!({"client_name":"SAM command line","redirect_uris":[redirect],"token_endpoint_auth_method":"none"}))
.send().and_then(|r| r.error_for_status()).and_then(|r| r.json())
.map_err(|_| "SAM could not register the command line. Check the server address and certificate.")?;
    let state = random_text()?;
    let verifier = random_text()?;
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut url = origin.join("/oauth/authorize").map_err(|_| AGAIN)?;
    url.query_pairs_mut()
.append_pair("response_type", "code")
.append_pair("client_id", &reg.client_id)
.append_pair("redirect_uri", &redirect)
.append_pair("state", &state)
.append_pair("scope", "read preview")
.append_pair("resource", origin.join("/mcp").map_err(|_| AGAIN)?.as_str())
.append_pair("code_challenge", &challenge)
.append_pair("code_challenge_method", "S256");
    #[cfg(windows)]
    let browser = std::process::Command::new(
        std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or(AGAIN)?).join(r"System32\rundll32.exe"),
)
.arg("url.dll,FileProtocolHandler")
.arg(url.as_str())
.spawn();
    #[cfg(target_os = "macos")]
    let browser = std::process::Command::new("/usr/bin/open").arg(url.as_str()).spawn();
    #[cfg(not(any(windows, target_os = "macos")))]
    let browser = std::process::Command::new("xdg-open").arg(url.as_str()).spawn();
    browser.map_err(|_| "Could not open the browser to sign in.")?;
    eprintln!("Finish signing in and choose access in your browser.");
    let until = Instant::now() + Duration::from_secs(600);
    let code = loop {
        if Instant::now() >= until {
            return Err("The browser sign-in timed out.".into());
        }
        match listener.accept() {
            Ok((stream, _)) => {
                if let Some(code) = browser_answer(stream, &state) {
                    break code?;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => return Err(AGAIN.into()),
        }
    };
    let _lock = lock(&origin)?;
    let old = saved(&origin)?;
    trade(
        &origin,
        &reg.client_id,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &redirect),
            ("code_verifier", &verifier),
        ],
)?;
    if let Some(old) = old {
        let _ = revoke(&origin, &old);
    }
    vault("recent", "write", origin.as_str())?;
    Ok(())
}

fn revoke(origin: &Url, tokens: &Tokens) -> Result<(), String> {
    http_client()?
.post(origin.join("/oauth/revoke").map_err(|_| AGAIN)?)
.form(&[("client_id", &tokens.client_id), ("token", &tokens.refresh)])
.send()
.and_then(|r| r.error_for_status())
.map_err(|_| "The server did not confirm revocation.")?;
    Ok(())
}

pub fn logout(address: Option<&str>) -> Result<(), String> {
    let recent = vault("recent", "read", "")?;
    let origin = server_origin(
        address
.or(recent.as_deref())
.ok_or("Give the server address after logout.")?,
)?;
    let _lock = lock(&origin)?;
    let old = saved(&origin);
    vault(&key(&origin), "delete", "")?;
    if recent.as_deref() == Some(origin.as_str()) {
        vault("recent", "delete", "")?;
    }
    if let Some(tokens) = old? {
        revoke(&origin,&tokens).map_err(|_| "Sign-in forgotten here. Revoke the command line in Tools > Connect an AI Agent when the server is available.")?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub(crate) fn vault(key: &str, op: &str, value: &str) -> Result<Option<String>, String> {
    use security_framework::passwords::{delete_generic_password, get_generic_password, set_generic_password};
    const SERVICE: &str = "SAM Scheduler CLI";
    match op {
        "write" => set_generic_password(SERVICE, key, value.as_bytes()).map(|_| None),
        "delete" => delete_generic_password(SERVICE, key).map(|_| None),
        _ => get_generic_password(SERVICE, key).map(|v| Some(v)),
    }
.or_else(|e| {
        if e.code() == -25300 && op != "write" {
            Ok(None)
        } else {
            Err(STORE_ERROR)
        }
    })?
.map(|v| String::from_utf8(v).map_err(|_| STORE_ERROR.to_owned()))
.transpose()
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn vault(key: &str, op: &str, value: &str) -> Result<Option<String>, String> {
    use std::{
        fs,
        io::Write,
        os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    };
    let dir = std::path::PathBuf::from(std::env::var_os("HOME").ok_or(STORE_ERROR)?).join(".sam-login");
    let path = dir.join(key);
    let result = (|| -> std::io::Result<Option<String>> {
        match op {
            "write" => {
                fs::DirBuilder::new().mode(0o700).recursive(true).create(&dir)?;
                let temp = dir.join(random_text().map_err(std::io::Error::other)?);
                let mut f = fs::OpenOptions::new()
.write(true)
.create_new(true)
.mode(0o600)
.open(&temp)?;
                f.write_all(value.as_bytes())?;
                f.sync_all()?;
                fs::rename(temp, path)?;
                Ok(None)
            }
            "delete" => fs::remove_file(path).map(|_| None),
            _ => {
                let meta = fs::symlink_metadata(&path)?;
                if !meta.is_file() || meta.permissions().mode() & 0o077 != 0 {
                    return Err(std::io::ErrorKind::PermissionDenied.into());
                }
                fs::read_to_string(path).map(Some)
            }
        }
    })();
    match result {
        Err(e) if op != "write" && e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(STORE_ERROR.into()),
        Ok(v) => Ok(v),
    }
}

#[cfg(windows)]
pub(crate) fn vault(key: &str, op: &str, value: &str) -> Result<Option<String>, String> {
    use std::{
        io::Write,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    // The script is fixed. Private values travel only over the child's redirected pipes.
    const SCRIPT: &str = r#"
$ErrorActionPreference='Stop'
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SamStore {
    [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
    public struct Entry {
        public uint flags, type;
        public string target, comment;
        public System.Runtime.InteropServices.ComTypes.FILETIME modified;
        public uint length;
        public IntPtr data;
        public uint persist,count;
        public IntPtr attributes;
        public string alias,user;
    }
    [DllImport("advapi32.dll",CharSet=CharSet.Unicode,ExactSpelling=true,SetLastError=true)]
    static extern bool CredWriteW(ref Entry entry,uint flags);
    [DllImport("advapi32.dll",CharSet=CharSet.Unicode,ExactSpelling=true,SetLastError=true)]
    static extern bool CredReadW(string key,uint type,uint flags,out IntPtr data);
    [DllImport("advapi32.dll",CharSet=CharSet.Unicode,ExactSpelling=true,SetLastError=true)]
    static extern bool CredDeleteW(string key,uint type,uint flags);
    [DllImport("advapi32.dll")]
    static extern void CredFree(IntPtr p);
    public static void Run(string key,string op) {
        IntPtr p;
        if(op=="write") {
            byte[] data=Convert.FromBase64String(Console.ReadLine());
            Entry entry=new Entry { type=1,target=key,user="SAM",persist=2,length=(uint)data.Length,data=Marshal.AllocHGlobal(data.Length) };
            try {
                Marshal.Copy(data,0,entry.data,data.Length);
                if(!CredWriteW(ref entry,0)) throw new Exception();
            } finally { Marshal.FreeHGlobal(entry.data); }
        } else if(op=="delete") {
            if(!CredDeleteW(key,1,0) && Marshal.GetLastWin32Error()!=1168) throw new Exception();
        } else if(CredReadW(key,1,0,out p)) {
            try {
                Entry entry=(Entry)Marshal.PtrToStructure(p,typeof(Entry));
                byte[] data=new byte[entry.length];
                Marshal.Copy(entry.data,data,0,data.Length);
                Console.Write(Convert.ToBase64String(data));
            } finally { CredFree(p); }
        } else if(Marshal.GetLastWin32Error()!=1168) throw new Exception();
    }
}
'@
[SamStore]::Run($env:SAM_ENTRY,$env:SAM_OPERATION)
"#;
    let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or(STORE_ERROR)?)
.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let b64 = base64::engine::general_purpose::STANDARD;
    let script = b64.encode(SCRIPT.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>());
    let mut child = Command::new(exe)
.args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &script])
.env("SAM_ENTRY", format!("SAM Scheduler CLI/{key}"))
.env("SAM_OPERATION", op)
.stdin(Stdio::piped())
.stdout(Stdio::piped())
.stderr(Stdio::null())
.creation_flags(0x08000000)
.spawn()
.map_err(|_| STORE_ERROR)?;
    if op == "write" {
        writeln!(child.stdin.take().ok_or(STORE_ERROR)?, "{}", b64.encode(value)).map_err(|_| STORE_ERROR)?;
    }
    let output = child.wait_with_output().map_err(|_| STORE_ERROR)?;
    if !output.status.success() {
        return Err(STORE_ERROR.into());
    }
    if output.stdout.is_empty() {
        return Ok(None);
    }
    String::from_utf8(b64.decode(output.stdout).map_err(|_| STORE_ERROR)?)
.map(Some)
.map_err(|_| STORE_ERROR.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sign_in_is_keyed_by_origin_including_the_port() {
        let team = server_origin("https://team.example").unwrap();
        assert_eq!(key(&team), key(&server_origin("https://TEAM.example/").unwrap()));
        assert_ne!(key(&team), key(&server_origin("https://team.example:8443").unwrap()));
        assert_ne!(key(&team), key(&server_origin("https://other.example").unwrap()));
        assert!(server_origin("https://team.example/mcp").is_err());
    }
}
