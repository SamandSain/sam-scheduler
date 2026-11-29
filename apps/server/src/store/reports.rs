//! The shared report store (INTERFACE-020 part 2, SAM-only). The decisions are
//! `sam_commands::shared_reports::plan`; this module reads the project's saved reports, applies the one
//! planned write in a transaction under a per-project advisory lock, and never touches the project's saved
//! revisions. Saving or deleting a report needs the layout-sharing privilege; listing and running need only View.
use super::{Account, ProjectAccess, Store};
use crate::authz::Privilege;
use crate::error::Failure;
use sam_commands::shared_reports::{self as sr, Listing, Receipt, Record, Refusal, Request, Write};
use sam_domain::reports::ReportDefinition;
use tokio_postgres::{IsolationLevel, Transaction};

fn refuse(refusal: Refusal) -> Failure {
    match refusal {
        Refusal::NotAllowed(m) => Failure::LayoutDenied(m),
        Refusal::Stale { current, message } => Failure::LayoutStale { current, message },
        Refusal::Invalid(m) => Failure::Invalid(m),
    }
}

pub(crate) fn record_from(row: &tokio_postgres::Row) -> Result<Record, Failure> {
    let definition: ReportDefinition = serde_json::from_value(row.get::<_, serde_json::Value>(3))
.map_err(|_| Failure::Invariant("A stored report is not a report definition this server reads."))?;
    Ok(Record { name: row.get(0), revision: row.get(1), updated_by: row.get(2), definition })
}

pub(crate) async fn read_book(tx: &Transaction<'_>, project: &str) -> Result<Vec<Record>, Failure> {
    let rows = tx.query(
        "SELECT name, revision, updated_by, definition FROM sam_reports WHERE project_id = $1 ORDER BY name COLLATE \"C\"",
        &[&project],
).await?;
    rows.iter().map(record_from).collect()
}

async fn lock(tx: &Transaction<'_>, project: &str) -> Result<(), Failure> {
    let key = format!("sam-reports:{project}");
    tx.query_one("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))", &[&key]).await?;
    Ok(())
}

impl Store {
    pub(crate) async fn reports_preview(&self, id: &str, account: &Account, request: Request) -> Result<sr::Review, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let loaded = Self::load_in(&tx, id, account, ProjectAccess::FullRead).await?;
        loaded.held.require(Privilege::EditLayouts)?;
        if !loaded.held.visibility().is_full() { return Err(Failure::Forbidden); }
        let book = read_book(&tx, id).await?;
        let write = sr::plan(&book, &account.id, &loaded.project.state.document, &request).map_err(refuse)?;
        let mode = crate::user_preferences::load(&tx, &account.id, false).await?.settings.baseline_match;
        let review = sr::review(loaded.project, &account.id, &request, &write, mode).map_err(Failure::Invalid)?;
        tx.commit().await?;
        Ok(review)
    }

    pub(crate) async fn reports_list(&self, id: &str, account: &Account) -> Result<Listing, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let loaded = Self::load_in(&tx, id, account, ProjectAccess::VisibleRead).await?;
        let records = read_book(&tx, id).await?;
        tx.commit().await?;
        Ok(Listing { project_id: id.into(), role: loaded.held.client_role().into(), records })
    }

    /// Pin the report book, readable project revision and effective matching preference together.
    pub(crate) async fn report_snapshot(
        &self, id: &str, account: &Account,
) -> Result<(sam_commands::lan::ProjectRevision, Vec<Record>, sam_domain::baselines::MatchMode), Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let loaded = Self::load_in(&tx, id, account, ProjectAccess::FullRead).await?;
        if !loaded.held.visibility().is_full() { return Err(Failure::Forbidden); }
        let book = read_book(&tx, id).await?;
        let mode = crate::user_preferences::load(&tx, &account.id, false).await?.settings.baseline_match;
        tx.commit().await?;
        Ok((loaded.project, book, mode))
    }

    /// Create, replace or delete one saved report. Needs the privilege to share layouts with the project.
    pub(crate) async fn reports_commit(&self, id: &str, account: &Account, request: Request) -> Result<Receipt, Failure> {
        self.save_report_review(id, account, request, None).await
    }

    pub(crate) async fn save_report_review(
        &self, id: &str, account: &Account, request: Request, approval: Option<&str>,
) -> Result<Receipt, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        lock(&tx, id).await?;
        let loaded = Self::load_in(&tx, id, account, ProjectAccess::VisibleRead).await?;
        let held = crate::authz::authorize_project(&tx, account, id, Privilege::EditLayouts, true).await?;
        let book = read_book(&tx, id).await?;
        let write = sr::plan(&book, &account.id, &loaded.project.state.document, &request).map_err(refuse)?;
        let uses_baselines = matches!(&write, Write::Put { record } if record.definition.uses_baseline_variables())
            || book.iter().any(|r| r.name == request.name && r.definition.uses_baseline_variables());
        if let Some(hash) = approval {
            if !held.visibility().is_full() { return Err(Failure::Forbidden); }
            let head: i64 = tx.query_one("SELECT head_revision FROM sam_projects WHERE project_id=$1 FOR SHARE", &[&id]).await?.get(0);
            if head != loaded.project.revision { return Err(Failure::Conflict(head)); }
            super::require_read_scope(&tx, account, &loaded.project.state, true).await?;
            let mode = crate::user_preferences::load(&tx, &account.id, true).await?.settings.baseline_match;
            let review = sr::review(loaded.project, &account.id, &request, &write, mode).map_err(Failure::Invalid)?;
            if hash != review.preview_sha256 { return Err(Failure::PreviewMismatch); }
        } else if uses_baselines {
            return Err(Failure::Invalid("Reports with baseline variables require Preview and Commit.".into()));
        }
        match &write {
            Write::Put { record } => {
                let definition = serde_json::to_value(&record.definition)?;
                tx.execute(
                    "INSERT INTO sam_reports (project_id, name, revision, updated_by, definition) VALUES ($1, $2, $3, $4, $5)
                     ON CONFLICT (project_id, name) DO UPDATE
                       SET revision = excluded.revision, updated_by = excluded.updated_by, definition = excluded.definition",
                    &[&id, &record.name, &record.revision, &record.updated_by, &definition],
).await?;
            }
            Write::Delete { name, revision } => {
                let removed = tx.execute("DELETE FROM sam_reports WHERE project_id = $1 AND name = $2 AND revision = $3", &[&id, name, revision]).await?;
                if removed != 1 {
                    return Err(Failure::Invariant("A report changed while it was being removed."));
                }
            }
        }
        tx.commit().await?;
        Ok(sr::receipt(&write))
    }

    /// Run a saved report on the project's current saved state. The project must be fully readable by the account,
    /// because a report prints values; a hidden-item project is refused in plain words by `load`.
    pub(crate) async fn reports_run(&self, id: &str, account: &Account, name: &str) -> Result<sam_commands::ReportSheet, Failure> {
        let (current, book, mode) = self.report_snapshot(id, account).await?;
        let record = book.into_iter().find(|r| r.name == name)
.ok_or_else(|| Failure::Invalid(format!("There is no saved report named \"{name}\" on this project.")))?;
        let name = record.name.clone();
        tokio::task::spawn_blocking(move || sr::run_shared_with_mode(current, &name, &record.definition, mode))
.await.map_err(Failure::internal)?
.map_err(Failure::Invalid)
    }
}
