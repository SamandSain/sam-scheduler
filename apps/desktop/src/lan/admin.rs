//! LAN calls of the SAM accounts window (SAM-only server administration, not Admin > Users).
//! Each call runs on its own thread with the desktop's usual client, so the window never blocks.
use eframe::egui;
use sam_lan_client::Client;
use serde_json::{Value, json};
use std::sync::mpsc::Receiver;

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
    crate::jobs::spawn("sam-accounts", ctx, crate::jobs::job!(move {
        match Client::from_env(&origin) {
            Err(error) => match operation {
                Operation::List => Reply::List(Err(error)),
                Operation::Preview(_) | Operation::PreviewPassword(..) => Reply::Preview(Err(error)),
                Operation::Commit(..) => Reply::Commit(Err(error)),
                Operation::ListProfiles => Reply::Profiles(Err(error)),
                Operation::PreviewProfile(_) => Reply::ProfilePreview(Err(error)),
                Operation::CommitProfile(..) => Reply::ProfileCommit(Err(error)),
            },
            Ok(client) => match operation {
                Operation::List => Reply::List(crate::sign_in_ui::server_reply(&origin, crate::jobs::wait!(client.admin_get("/api/v1/admin/accounts")))),
                Operation::Preview(request) => Reply::Preview(crate::jobs::wait!(client.admin_post("/api/v1/admin/accounts-preview", &request)).map_err(|e| e.plain().to_owned())),
                Operation::PreviewPassword(request, password) => Reply::Preview(crate::jobs::wait!(client.preview_account_password(&request, &password)).map_err(|e| e.plain().to_owned())),
                Operation::Commit(request, sha) => Reply::Commit(
                    crate::jobs::wait!(client.admin_post("/api/v1/admin/accounts", &json!({"request": request, "preview_sha256": sha}))).map_err(|e| e.plain().to_owned())),
                Operation::ListProfiles => Reply::Profiles(crate::jobs::wait!(client.admin_get("/api/v1/admin/profiles")).map_err(|e| e.plain().to_owned())),
                Operation::PreviewProfile(request) => Reply::ProfilePreview(crate::jobs::wait!(client.admin_post("/api/v1/admin/profiles-preview", &request)).map_err(|e| e.plain().to_owned())),
                Operation::CommitProfile(request, sha) => Reply::ProfileCommit(
                    crate::jobs::wait!(client.admin_post("/api/v1/admin/profiles", &json!({"request": request, "preview_sha256": sha}))).map_err(|e| e.plain().to_owned())),
            },
        }
    })).map_err(|error| format!("Could not start the accounts request: {error}"))
}
