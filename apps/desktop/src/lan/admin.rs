//! LAN calls of the SAM accounts window (SAM-only server administration, not Admin > Users).
//! Each call runs on its own thread with the desktop's usual client, so the window never blocks.
use eframe::egui;
use sam_lan_client::Client;
use serde_json::{Value, json};
use std::sync::mpsc::{self, Receiver};

pub(crate) enum Operation {
    List,
    Preview(Value),
    PreviewPassword(Value, String),
    /// The request that was previewed and the Preview's SHA-256.
    Commit(Value, String),
    /// Security profiles (SAM-only): the list with the privilege catalog, a Preview and a Commit.
    ListProfiles,
    PreviewProfile(Value),
    CommitProfile(Value, String),
}

pub(crate) enum Reply {
    List(Result<Value, String>),
    Preview(Result<Value, String>),
    Commit(Result<Value, String>),
    Profiles(Result<Value, String>),
    ProfilePreview(Result<Value, String>),
    ProfileCommit(Result<Value, String>),
}

pub(crate) fn start(ctx: &egui::Context, origin: String, operation: Operation) -> Result<Receiver<Reply>, String> {
    let (tx, rx) = mpsc::channel();
    let context = ctx.clone();
    std::thread::Builder::new().name("sam-accounts".into()).spawn(move || {
        let reply = match Client::from_env(&origin) {
            Err(error) => match operation {
                Operation::List => Reply::List(Err(error)),
                Operation::Preview(_) | Operation::PreviewPassword(..) => Reply::Preview(Err(error)),
                Operation::Commit(..) => Reply::Commit(Err(error)),
                Operation::ListProfiles => Reply::Profiles(Err(error)),
                Operation::PreviewProfile(_) => Reply::ProfilePreview(Err(error)),
                Operation::CommitProfile(..) => Reply::ProfileCommit(Err(error)),
            },
            Ok(client) => match operation {
                Operation::List => Reply::List(client.admin_get("/api/v1/admin/accounts").map_err(|e| e.to_string())),
                Operation::Preview(request) => Reply::Preview(client.admin_post("/api/v1/admin/accounts-preview", &request).map_err(|e| e.to_string())),
                Operation::PreviewPassword(request, password) => Reply::Preview(client.preview_account_password(&request, &password).map_err(|e| e.to_string())),
                Operation::Commit(request, sha) => Reply::Commit(
                    client.admin_post("/api/v1/admin/accounts", &json!({"request": request, "preview_sha256": sha})).map_err(|e| e.to_string())),
                Operation::ListProfiles => Reply::Profiles(client.admin_get("/api/v1/admin/profiles").map_err(|e| e.to_string())),
                Operation::PreviewProfile(request) => Reply::ProfilePreview(client.admin_post("/api/v1/admin/profiles-preview", &request).map_err(|e| e.to_string())),
                Operation::CommitProfile(request, sha) => Reply::ProfileCommit(
                    client.admin_post("/api/v1/admin/profiles", &json!({"request": request, "preview_sha256": sha})).map_err(|e| e.to_string())),
            },
        };
        let _ = tx.send(reply);
        context.request_repaint();
    }).map_err(|error| format!("Could not start the accounts request: {error}"))?;
    Ok(rx)
}
