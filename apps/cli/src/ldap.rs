//! LDAP sign-in settings on SAM's shared server from the command line. The
//! rules are the server's (apps/server/src/ldap.rs); this file only reads files and prints.
use sam_lan_client::Client;
use serde_json::{Value, json};

pub const HELP: &str = "LDAP sign-in for a SAM server (OFF by default; administrators):
  ldap settings SERVER_ORIGIN
  ldap preview SERVER_ORIGIN REQUEST.json
  ldap commit SERVER_ORIGIN REQUEST.json PREVIEW_SHA256
REQUEST.json: {\"expected_revision\": N, \"settings\": {\"enabled\": true, \"servers\": [{\"url\": \"ldap://127.0.0.1:3389\",
\"base_dn\": \"ou=people,dc=example,dc=com\", \"bind_dn\": \"cn=search,dc=example,dc=com\", \"user_attribute\": \"uid\"}]},
\"bind_password\": {\"action\": \"keep\"|\"clear\"|\"set\"}, \"accounts\": {\"SAM_ACCOUNT\": \"directory name\"}}.
With \"set\" and no \"value\", the search account's password is asked for at the console and never kept in a file.
The server has no TLS client yet: it accepts ldap:// only to this machine (for example a TLS tunnel). The LDAP
settings shape is followed; compatibility is unverified.";

fn request(path: &str) -> Result<Value, String> {
    let bytes = sam_compare::read_bounded(std::path::Path::new(path))?;
    let mut value: Value = sam_domain::strict_json::parse(&bytes)?;
    let wants_prompt = value.pointer("/bind_password/action").and_then(Value::as_str) == Some("set")
        && value.pointer("/bind_password/value").is_none();
    if wants_prompt {
        let secret = super::lan_passwords::read_password("LDAP search account password")?;
        value["bind_password"]["value"] = Value::String(secret);
    }
    Ok(value)
}

pub(super) fn run(args: &[&str]) -> Result<u8, String> {
    let fail = |e: sam_lan_client::RequestError| e.to_string();
    match args {
        ["settings", origin] => super::print_json(&Client::from_env(origin)?.admin_get::<Value>("/api/v1/admin/ldap").map_err(fail)?)?,
        ["preview", origin, path] => {
            let answer: Value = Client::from_env(origin)?.admin_post("/api/v1/admin/ldap-preview", &request(path)?).map_err(fail)?;
            super::print_json(&answer)?;
        }
        ["commit", origin, path, sha] => {
            let body = json!({"request": request(path)?, "preview_sha256": sha});
            let answer: Value = Client::from_env(origin)?.admin_post("/api/v1/admin/ldap", &body).map_err(fail)?;
            super::print_json(&answer)?;
        }
        _ => return Err(HELP.into()),
    }
    Ok(0)
}
