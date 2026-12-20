//! Client calls for deliberate offline shared editing (ADMINISTRATION-019, part 1). SAM's own server only; nothing
//! here decides a rule. The cache file and the reconciliation rules are `sam_storage::offline`
//! (`sam_commands::offline`); the desktop and command line (the second half of this row) call these.
use super::{Client, RequestError};
use sam_commands::{lan::ProjectRevision, offline::Side};
use sam_domain::workspace::ProjectState;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One operation and whether the offline cache can do it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct OperationStatus {
    pub id: String,
    pub label: String,
    pub available_offline: bool,
}

/// A conflict as the server lists it; `path` is a JSON Pointer into the project state. The two values are in `sentence`;
/// `deleted_offline` / `deleted_online` say which side removed it.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct WireConflict {
    pub path: String,
    pub deleted_offline: bool,
    pub deleted_online: bool,
    pub sentence: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct HistoryEntry {
    pub id: i64,
    pub account: String,
    pub base_revision: i64,
    pub head_before: i64,
    pub saved_revision: i64,
    pub offline_changes: i64,
    pub conflicts_settled: Vec<WireConflict>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct OfflineStatus {
    pub project_id: String,
    pub revision: i64,
    pub project_enabled: bool,
    pub account_eligible: bool,
    pub can_work_offline: bool,
    pub session_base_revision: Option<i64>,
    pub operations: Vec<OperationStatus>,
    pub history: Vec<HistoryEntry>,
}

/// The offline copy: the project at `base_revision`, and the projects the cache holds.
#[derive(Deserialize)]
pub struct OfflineStarted {
    pub base_revision: i64,
    pub scope: Vec<String>,
    pub project: ProjectRevision,
    pub operations: Vec<OperationStatus>,
}

#[derive(Debug, Deserialize)]
pub struct OfflineCancelled {
    pub cancelled: bool,
}

/// The answer to a reconnect. `reconciled` false means nothing was saved: `unresolved` names the conflicts that
/// need a choice, and the cache must be kept.
#[derive(Clone, Debug, Deserialize)]
pub struct Reconciliation {
    pub reconciled: bool,
    #[serde(default)]
    pub revision: Option<i64>,
    #[serde(default)]
    pub base_revision: Option<i64>,
    #[serde(default)]
    pub head: Option<i64>,
    #[serde(default)]
    pub head_before: Option<i64>,
    #[serde(default)]
    pub offline_changes: Option<usize>,
    pub conflicts: Vec<WireConflict>,
    #[serde(default)]
    pub unresolved: Vec<String>,
    pub sentence: String,
}

impl Reconciliation {
    /// True when the reconnect made no new revision: the saved revision is the one the project already had.
    pub fn changed_nothing(&self) -> bool {
        self.reconciled && self.revision.is_some() && self.revision == self.head_before
    }

    /// The closing line after a reconnect that settled everything, for the command line and the desktop.
    pub fn closing_line(&self, project_id: &str) -> String {
        let revision = self.revision.map_or_else(|| "?".to_owned(), |r| r.to_string());
        if self.changed_nothing() {
            format!("Nothing was changed: {project_id} stays at revision {revision}. The offline cache was removed and the offline session is closed.")
        } else {
            format!("Saved {project_id} as revision {revision}. The offline cache was removed and the offline session is closed.")
        }
    }
}

#[derive(Serialize)]
struct Empty {}

#[derive(Serialize)]
struct ReconnectBody<'a> {
    base_revision: i64,
    state: &'a ProjectState,
    resolutions: BTreeMap<&'a str, &'static str>,
}

#[derive(Serialize)]
struct SetBody<'a> {
    kind: &'a str,
    id: &'a str,
    enabled: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct OfflineAdminListing {
    pub projects: Vec<String>,
    pub accounts: Vec<String>,
    pub sessions: Vec<OfflineSession>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct OfflineSession {
    pub project_id: String,
    pub account_id: String,
    pub base_revision: i64,
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    /// Whether this account may work offline on the project, its open offline session, what needs the server, and the
    /// reconciliation history.
    pub async fn offline_status(&self, id: &str) -> Result<OfflineStatus, RequestError> {
        self.project_response(self.send(self.http.get(self.project_url(id, Some("offline"))?)).await?).await
    }

    /// Take the offline copy. The server refuses unless the administrator enabled the project and this account.
    pub async fn offline_start(&self, id: &str) -> Result<OfflineStarted, RequestError> {
        self.edit_request(id, "offline-start", &Empty {}).await
    }

    /// Give the offline session up; the shared project is untouched.
    pub async fn offline_cancel(&self, id: &str) -> Result<OfflineCancelled, RequestError> {
        self.edit_request(id, "offline-cancel", &Empty {}).await
    }

    /// Reconcile the edited copy. With no `resolutions` a project that moved since `base_revision` may answer with
    /// conflicts and save nothing; send the answer again with a choice for each listed path.
    pub async fn offline_reconnect(
        &self, id: &str, base_revision: i64, state: &ProjectState, resolutions: &BTreeMap<String, Side>,
) -> Result<Reconciliation, RequestError> {
        let resolutions = resolutions.iter().map(|(path, side)| (path.as_str(), side.id())).collect();
        self.edit_request(id, "offline-reconnect", &ReconnectBody { base_revision, state, resolutions }).await
    }

    /// The warning for a reconnect of an offline copy of an automatically scheduled project to a server that is older than
    /// this program (its `/health` does not list `reads`): that server saves the merge without calculating it, so the
    /// project shows no calculated dates until the server is updated and the project is scheduled. None when the copy is
    /// not automatically scheduled or the server is current. Asked before the reconnect so the words can follow its result.
    pub async fn reconnect_server_warning(&self, working: &ProjectState, revision: i64) -> Option<String> {
        let automatic = sam_commands::Session::from_persisted_state(working.clone(), revision)
.map(|session| session.document().settings.automatic_scheduling)
.unwrap_or(false);
        if !automatic || self.reads_file_base64().await {
            return None;
        }
        Some("This server is older than this program, so it saved the merged project without calculating it: its dates are not calculated. Update the server (it must be the same version as SAM), then open the project and run Schedule.".to_owned())
    }

    /// Administrator: the enabled projects and accounts and the open offline sessions.
    pub async fn admin_offline(&self) -> Result<OfflineAdminListing, RequestError> {
        self.admin_get("/api/v1/admin/offline").await
    }

    /// Administrator: enable or disable offline editing for a project.
    pub async fn admin_offline_project(&self, project_id: &str, enabled: bool) -> Result<OfflineAdminListing, RequestError> {
        self.admin_post("/api/v1/admin/offline", &SetBody { kind: "project", id: project_id, enabled }).await
    }

    /// Administrator: enable or disable offline editing for an account.
    pub async fn admin_offline_account(&self, account_id: &str, enabled: bool) -> Result<OfflineAdminListing, RequestError> {
        self.admin_post("/api/v1/admin/offline", &SetBody { kind: "account", id: account_id, enabled }).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_conflict_answer_reads_without_a_revision() {
        let answer: Reconciliation = serde_json::from_str(r#"{"reconciled": false, "base_revision": 5, "head": 7,
            "conflicts": [{"path": "/x", "mine": 1, "theirs": 2, "deleted_offline": false, "deleted_online": false, "sentence": "s"}],
            "unresolved": ["/x"], "sentence": "needs a choice"}"#).unwrap();
        assert!(!answer.reconciled && answer.revision.is_none() && answer.unresolved == ["/x"]);
        assert_eq!(answer.conflicts[0].path, "/x");
    }

    #[test]
    fn a_saved_answer_reads_the_new_revision() {
        let answer: Reconciliation = serde_json::from_str(r#"{"reconciled": true, "revision": 8, "head_before": 7,
            "offline_changes": 3, "conflicts": [], "sentence": "saved"}"#).unwrap();
        assert!(answer.reconciled && answer.revision == Some(8) && answer.offline_changes == Some(3));
        assert!(!answer.changed_nothing() && answer.closing_line("MGCC").starts_with("Saved MGCC as revision 8."));
    }

    #[test]
    fn a_reconnect_that_made_no_revision_says_nothing_was_changed() {
        let answer: Reconciliation = serde_json::from_str(r#"{"reconciled": true, "revision": 8, "head_before": 8,
            "offline_changes": 0, "conflicts": [], "sentence": "nothing"}"#).unwrap();
        assert!(answer.changed_nothing());
        let line = answer.closing_line("MGCC");
        assert!(line.starts_with("Nothing was changed: MGCC stays at revision 8."), "{line}");
        assert!(!line.contains("Saved"), "{line}");
    }
}
