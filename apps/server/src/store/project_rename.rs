//! a new unique ID in this field or directly in the ID cell").
//!
//! The server keys a project by its ID in every project table (head, history, grants, layouts, reports, locks,
//! offline records, issue notifications, check-out generations, discussions, the migration mapping that places it in
//! the EPS, and the company projections and baseline history hanging off that mapping) and names it in job scopes,
//! portfolios, timesheets and other projects' saved states. Preview stages the rename and every carried project;
//! Commit recomputes that Preview under the batch lock and the project's row lock, refuses if it differs, and then
//! re-keys every table and saves the renamed head and the carried projects in one PostgreSQL transaction. Any failure
//! rolls the whole transaction back. Rows whose foreign keys point at the revisions or at the migration mapping are
//! moved out and back around their parents, so every constraint is checked as usual.
//!
//! Refused while another account holds the project exclusively, while anyone has it checked out, and while an
//! offline copy is out (the standard behaviour "Exclusive": other users read only). The history keeps each revision's bytes; a revision
//! saved before the change names the earlier ID.
use super::{Account, ProjectAccess, Store, migration::BATCH_LOCK, xer_sources};
use crate::error::Failure;
use sam_commands::{
    lan::PreviewCommit,
    project_rename::{self, Preview, Receipt, Request},
};
use sam_domain::{portfolios::Directory, timesheets::Book, workspace::ProjectState};
use tokio_postgres::{IsolationLevel, Transaction};

/// Tables whose `project_id` names the project and whose rows nothing else points at, updated in place once the new
/// head row exists.
const KEYED: &[&str] = &[
    "sam_project_revisions", "sam_migration_projects", "sam_project_memberships", "sam_layouts", "sam_reports",
    "sam_shared_records", "sam_project_locks", "sam_offline_projects", "sam_offline_sessions", "sam_offline_history",
    "sam_issue_notifications", "sam_checkout_generations", "sam_activity_posts", "sam_activity_read_state",
    "sam_activity_owners", "sam_project_sharing", "sam_project_shares", "sam_exercise_copies", "sam_group_copies",
    "sam_progress_links", "sam_updates", "sam_owner_links",
];
/// Rows that point at the revisions or at the migration mapping: moved out before their parents change key, then back.
const CHILDREN: &[(&str, &str)] = &[
    ("sam_rename_xer_sources", "sam_revision_xer_sources"),
    ("sam_rename_projections", "sam_company_projections"),
    ("sam_rename_baseline_history", "sam_migrated_baseline_history"),
];

struct Staged {
    preview: Preview,
    renamed: ProjectState,
    peers: Vec<(String, i64, ProjectState)>,
}

/// Read the project and everything that names it, inside the caller's transaction, and stage the rename.
async fn stage(tx: &Transaction<'_>, account: &Account, old: &str, request: &Request) -> Result<Staged, Failure> {
    let new = request.new_id.as_str();
    project_rename::check_project_id(new).map_err(Failure::Invalid)?;
    let loaded = Store::load_in(tx, old, account, ProjectAccess::Write).await?;
    if loaded.project.revision != request.expected_revision {
        return Err(Failure::Conflict(loaded.project.revision));
    }
    if let Some(row) = tx.query_opt(
        "SELECT project_id FROM sam_projects WHERE lower(project_id) = lower($1) AND project_id <> $2", &[&new, &old],
).await? {
        let taken: String = row.get(0);
        return Err(Failure::Invalid(format!(
            "Project ID {new} is already used by project {taken}: a Project ID names one project, ignoring letter case. Nothing was changed."
)));
    }
    refuse_held(tx, account, old).await?;
    // Admin Preferences, ID Lengths of the server.
    crate::admin_preferences::load(tx, false).await?.settings.id_lengths
.check(sam_domain::admin_preferences::IdKind::Project, new).map_err(Failure::Invalid)?;
    let state = loaded.project.state;
    let target = new.to_owned();
    let (renamed, notes) = tokio::task::spawn_blocking(move || project_rename::rename_state(&state, &target))
.await.map_err(Failure::internal)?.map_err(Failure::Invalid)?;
    let peers = carry_peers(tx, Some(account), old, new).await?;
    let preview = project_rename::shared_preview(old, request.expected_revision, renamed.clone(), notes, &peers).map_err(Failure::Invalid)?;
    Ok(Staged { preview, renamed, peers: peers.into_iter().map(|(id, revision, state, _)| (id, revision, state)).collect() })
}

async fn carry_peers(
    tx: &Transaction<'_>, account: Option<&Account>, old: &str, new: &str,
) -> Result<Vec<(String, i64, ProjectState, Vec<String>)>, Failure> {
    // Every other head whose saved text names the old ID, or whose retained file holds the ID as text (its file
    let quoted = serde_json::to_string(old)?;
    let (utf8, ansi) = (sam_commands::lan::TextEncoding::Utf8.encode(old), sam_commands::lan::TextEncoding::Windows1252.encode(old));
    let rows = tx.query(
        "SELECT p.project_id, p.head_revision, r.state_payload
         FROM sam_projects p JOIN sam_project_revisions r ON (r.project_id, r.revision) = (p.project_id, p.head_revision)
         WHERE p.project_id <> $1 AND p.converted_into IS NULL
           AND (position($2 in convert_from(r.state_payload, 'UTF8')) > 0
             OR EXISTS (SELECT 1 FROM sam_revision_xer_sources s JOIN sam_xer_sources x ON x.sha256 = s.sha256
                        WHERE (s.project_id, s.revision) = (p.project_id, p.head_revision)
                          AND (position($3 in x.bytes) > 0 OR position($4 in x.bytes) > 0)))
         ORDER BY p.project_id",
        &[&old, &quoted, &utf8, &ansi],
).await?;
    let mut peers = Vec::new();
    for row in rows {
        let (id, revision): (String, i64) = (row.get(0), row.get(1));
        let payload = xer_sources::materialize(tx, row.get(2)).await?;
        let state: ProjectState = serde_json::from_slice(&payload)?;
        let (from, to) = (old.to_owned(), new.to_owned());
        let carried = tokio::task::spawn_blocking(move || project_rename::carry_peer(&state, &from, &to))
.await.map_err(Failure::internal)?.map_err(Failure::Invalid)?;
        if let Some((state, lines)) = carried {
            if let Some(account) = account {
                refuse_held(tx, account, &id).await
.map_err(|_| Failure::Invalid(format!("Project {id} names {old} and is held by another account or offline; it cannot follow now. Nothing was changed.")))?;
            }
            peers.push((id, revision, state, lines));
        }
    }
    Ok(peers)
}

/// The standard behaviour "Exclusive": refused while another account holds the project exclusively, anyone has it checked out, or an
/// offline copy is out.
async fn refuse_held(tx: &Transaction<'_>, account: &Account, project: &str) -> Result<(), Failure> {
    if let Some(row) = tx.query_opt("SELECT kind, holder_account_id FROM sam_project_locks WHERE project_id = $1", &[&project]).await? {
        let (kind, holder): (String, String) = (row.get(0), row.get(1));
        if kind == "checked_out" || holder != account.id {
            let words = if kind == "checked_out" { "checked out" } else { "open exclusively" };
            return Err(Failure::ProjectLocked(format!(
                "Project {project} is {words} by {holder}; its Project ID cannot change until the lock is released. Nothing was changed."
)));
        }
    }
    let offline: Vec<String> = tx.query("SELECT account_id FROM sam_offline_sessions WHERE project_id = $1 ORDER BY account_id", &[&project])
.await?.iter().map(|row| row.get(0)).collect();
    if !offline.is_empty() {
        return Err(Failure::Invalid(format!(
            "Offline copies of project {project} are out ({}); reconnect or cancel them before changing its Project ID. Nothing was changed.",
            offline.join(", ")
)));
    }
    Ok(())
}

/// Move every row from `old` to `new`. Run after the Preview was recomputed under the locks.
async fn rekey(tx: &Transaction<'_>, actor: Option<&str>, old: &str, new: &str) -> Result<(), Failure> {
    tx.batch_execute(
        "CREATE TEMP TABLE sam_rename_head (LIKE sam_projects) ON COMMIT DROP;
         CREATE TEMP TABLE sam_rename_xer_sources (LIKE sam_revision_xer_sources) ON COMMIT DROP;
         CREATE TEMP TABLE sam_rename_projections (LIKE sam_company_projections) ON COMMIT DROP;
         CREATE TEMP TABLE sam_rename_baseline_history (LIKE sam_migrated_baseline_history) ON COMMIT DROP;",
).await?;
    // The new head row, a copy of the old one (its head foreign key is checked at commit).
    tx.execute("INSERT INTO sam_rename_head SELECT * FROM sam_projects WHERE project_id = $1", &[&old]).await?;
    tx.execute("UPDATE sam_rename_head SET project_id = $1", &[&new]).await?;
    tx.execute("INSERT INTO sam_projects SELECT * FROM sam_rename_head", &[]).await?;
    for (temp, table) in CHILDREN {
        tx.execute(&format!("INSERT INTO {temp} SELECT * FROM {table} WHERE project_id = $1"), &[&old]).await?;
        tx.execute(&format!("DELETE FROM {table} WHERE project_id = $1"), &[&old]).await?;
    }
    for table in KEYED {
        tx.execute(&format!("UPDATE {table} SET project_id = $2 WHERE project_id = $1"), &[&old, &new]).await?;
    }
    // The shared records' bodies name the project too (the marks' `project`, a submission's `project_id`); they follow it,
    // so the records read back under the new ID. The audit log keeps the ID each entry was written under.
    tx.execute("UPDATE sam_shared_records SET body = jsonb_set(body, '{project}', to_jsonb($1::text)) WHERE project_id = $1 AND kind = 'health-marks' AND body ? 'project'", &[&new]).await?;
    tx.execute("UPDATE sam_shared_records SET body = jsonb_set(body, '{project_id}', to_jsonb($1::text)) WHERE project_id = $1 AND kind = 'submission' AND body ? 'project_id'", &[&new]).await?;
    for column in ["start_project", "answer_project"] {
        tx.execute(&format!("UPDATE sam_exercises SET {column} = $2 WHERE {column} = $1"), &[&old, &new]).await?;
    }
    for (temp, table) in CHILDREN {
        tx.execute(&format!("UPDATE {temp} SET project_id = $1"), &[&new]).await?;
        tx.execute(&format!("INSERT INTO {table} SELECT * FROM {temp}"), &[]).await?;
    }
    tx.execute("DELETE FROM sam_projects WHERE project_id = $1", &[&old]).await?;
    // Records that name the project without a key: projects converted into its baselines, job scopes, portfolios
    // and timesheets.
    tx.execute("UPDATE sam_projects SET converted_into = $2 WHERE converted_into = $1", &[&old, &new]).await?;
    tx.execute("UPDATE sam_job_definitions SET projects = array_replace(projects, $1, $2) WHERE $1 = ANY (projects)", &[&old, &new]).await?;
    if let Some(row) = tx.query_opt("SELECT revision, payload FROM sam_portfolios WHERE only_row FOR UPDATE", &[]).await? {
        let mut directory: Directory = serde_json::from_value(row.get(1))?;
        let mut moved = false;
        for portfolio in directory.portfolios.values_mut() {
            if portfolio.projects.remove(old) {
                portfolio.projects.insert(new.to_owned());
                moved = true;
            }
        }
        if moved {
            directory.revision = row.get::<_, i64>(0).checked_add(1).ok_or(Failure::Invariant("Portfolio revisions exhausted."))?;
            directory.validate().map_err(Failure::Invalid)?;
            let digest = sam_domain::sha256(&serde_json::to_vec(&directory)?);
            tx.execute(
                "UPDATE sam_portfolios SET revision = $1, payload = $2, sha256 = $3, updated_by = coalesce($4, updated_by), updated_at = statement_timestamp() WHERE only_row",
                &[&directory.revision, &serde_json::to_value(&directory)?, &digest, &actor],
).await?;
        }
    }
    if let Some(row) = tx.query_opt("SELECT revision, payload FROM sam_timesheet_approvals WHERE only_row FOR UPDATE", &[]).await? {
        let mut book: Book = serde_json::from_value(row.get(1))?;
        let mut booked = false;
        for timesheet in &mut book.timesheets {
            for line in &mut timesheet.lines {
                if line.project.as_deref() == Some(old) {
                    line.project = Some(new.to_owned());
                    booked = true;
                }
            }
            if let Some(manager) = timesheet.project_managers.remove(old) {
                timesheet.project_managers.insert(new.to_owned(), manager);
                booked = true;
            }
        }
        if booked {
            book.revision = row.get::<_, i64>(0).checked_add(1).ok_or(Failure::Invariant("Timesheet revisions exhausted."))?;
            tx.execute(
                "UPDATE sam_timesheet_approvals SET revision = $1, payload = $2, updated_by = coalesce($3, updated_by) WHERE only_row",
                &[&book.revision, &serde_json::to_value(&book)?, &actor],
).await?;
        }
    }
    // A startup transaction can repair more than one project.
    tx.batch_execute("DROP TABLE pg_temp.sam_rename_head, pg_temp.sam_rename_xer_sources,
        pg_temp.sam_rename_projections, pg_temp.sam_rename_baseline_history").await?;
    Ok(())
}

/// After the rename nothing keyed may still name the old ID.
async fn require_moved(tx: &Transaction<'_>, old: &str) -> Result<(), Failure> {
    for table in KEYED.iter().chain(CHILDREN.iter().map(|(_, table)| table)).chain(["sam_projects"].iter()) {
        let left: i64 = tx.query_one(&format!("SELECT count(*) FROM {table} WHERE project_id = $1"), &[&old]).await?.get(0);
        if left != 0 {
            return Err(Failure::Invariant("A project row still names the old Project ID; nothing was changed."));
        }
    }
    Ok(())
}

/// System revisions have no human editor. Keep the original payloads and source
/// attachments in history, just as for an approved change of Project ID.
async fn append_upgrade(tx: &Transaction<'_>, id: &str, revision: i64, state: &ProjectState) -> Result<i64, Failure> {
    if state.document.input.project.id != id {
        return Err(Failure::Invariant("Project identity changed during upgrade."));
    }
    let next = revision.checked_add(1).ok_or(Failure::Invariant("Project revisions exhausted."))?;
    if tx.execute("UPDATE sam_projects SET head_revision=$3 WHERE project_id=$1 AND head_revision=$2",
        &[&id, &revision, &next]).await? != 1 {
        return Err(Failure::Invariant("Project changed during upgrade."));
    }
    xer_sources::insert_revision(tx, id, next, &serde_json::to_vec(state)?, state, None).await?;
    Ok(next)
}

pub(super) async fn repair_ids(tx: &Transaction<'_>) -> Result<Vec<String>, Failure> {
    use sam_domain::workspace::repaired_project_id;
    let mut messages = Vec::new();
    let ids: Vec<String> = tx.query("SELECT project_id FROM sam_projects ORDER BY project_id", &[])
.await?.into_iter().map(|row| row.get(0)).collect();
    if !ids.iter().any(|id| sam_domain::workspace::has_folder_step(id)) {
        return Ok(messages);
    }
    let mut taken = ids.iter().map(|id| id.to_lowercase()).collect::<std::collections::BTreeSet<_>>();
    tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&BATCH_LOCK]).await?;
    for old in ids {
        let Some(new) = repaired_project_id(&old, &taken) else { continue };
        // A converted baseline is an archive, not an addressable project. Its ID remains reserved.
        if tx.query_opt("SELECT 1 FROM sam_projects WHERE project_id=$1 AND converted_into IS NOT NULL", &[&old]).await?.is_some() {
            continue;
        }
        let row = tx.query_one(
            "SELECT p.head_revision, r.state_payload FROM sam_projects p JOIN sam_project_revisions r
             ON (p.project_id, p.head_revision) = (r.project_id, r.revision) WHERE p.project_id=$1 FOR UPDATE OF p",
            &[&old],
).await?;
        let revision: i64 = row.get(0);
        let payload = xer_sources::materialize(tx, row.get(1)).await?;
        let state: ProjectState = serde_json::from_slice(&payload)?;
        if state.document.input.project.id != old {
            return Err(Failure::Invariant("The saved project does not match its Project ID."));
        }
        let target = new.clone();
        let (renamed, notes) = tokio::task::spawn_blocking(move || project_rename::rename_state(&state, &target))
.await.map_err(Failure::internal)?.map_err(Failure::Invalid)?;
        let peers = carry_peers(tx, None, &old, &new).await?;
        rekey(tx, None, &old, &new).await?;
        let next = append_upgrade(tx, &new, revision, &renamed).await?;
        for (id, head, state, _) in peers {
            append_upgrade(tx, &id, head, &state).await?;
        }
        require_moved(tx, &old).await?;
        let message = format!("SAM upgraded Project ID {} to {} at revision {next}. {}",
            sam_domain::safe_files::quoted(&old), sam_domain::safe_files::quoted(&new), notes.join(" "));
        crate::identity::record_audit(tx, "SAM upgrade", "SAM upgrade", "project_id_repair", revision, next, message.trim_end()).await?;
        messages.push(message);
        taken.insert(new.to_lowercase());
    }
    Ok(messages)
}

impl Store {
    /// Also runs on a current-schema database populated by restoring an older backup.
    pub(crate) async fn repair_project_ids(&self) -> Result<(), Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&super::MIGRATION_LOCK]).await?;
        let messages = repair_ids(&tx).await?;
        tx.commit().await?;
        for message in messages {
            crate::logging::line(message.trim_end());
        }
        Ok(())
    }

    /// What a new Project ID would change, and every reason it is refused; stores nothing.
    pub(crate) async fn preview_project_rename(&self, account: &Account, old: &str, request: &Request) -> Result<Preview, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let staged = stage(&tx, account, old, request).await?;
        tx.commit().await?;
        Ok(staged.preview)
    }

    /// Store the reviewed new Project ID: recompute the Preview under the locks, refuse if it differs, re-key and save,
    /// all in one transaction.
    pub(crate) async fn commit_project_rename(&self, account: &Account, old: &str, commit: PreviewCommit<Request>) -> Result<Receipt, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        // Copies, deletes, migrations and EPS changes serialise on the batch lock; a save of the project waits on its row.
        tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&BATCH_LOCK]).await?;
        tx.query_opt("SELECT 1 FROM sam_projects WHERE project_id = $1 FOR UPDATE", &[&old]).await?.ok_or(Failure::NotFound)?;
        let staged = stage(&tx, account, old, &commit.request).await?;
        if staged.preview.preview_sha256 != commit.preview_sha256 {
            return Err(Failure::PreviewMismatch);
        }
        let new = staged.preview.new_id.clone();
        rekey(&tx, Some(&account.id), old, &new).await?;
        fault_point!("pg:rename-after-rekey")?;
        let saved = Store::save_in(&tx, &new, account, commit.request.expected_revision, staged.renamed, true).await?;
        let mut peers = Vec::with_capacity(staged.peers.len());
        for (id, revision, state) in staged.peers {
            let peer = Store::save_in(&tx, &id, account, revision, state, true).await.map_err(|error| error.for_group_member(&id))?;
            peers.push((id, peer.revision));
        }
        require_moved(&tx, old).await?;
        fault_point!("pg:before-commit")?;
        tx.commit().await?;
        fault_point!("pg:after-commit")?;
        Ok(Receipt { previous_id: old.to_owned(), project: new, revision: saved.revision, peers })
    }
}
