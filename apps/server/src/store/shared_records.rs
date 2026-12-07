//! The shared records store (r25, migration 075): Schedule Health's deliberate marks, saved Time Impact Analyses,
//! submission records (with the copy of the submitted schedule as the attached file) and the pack settings of a shared
//! project. The decisions are `sam_commands::shared_records::{plan_write, plan_delete}`; this module reads the stored
//! row under a per-project advisory lock, applies the one planned write and logs it, and never touches the project's
//! saved revisions. Reading needs View and full visibility of the project (a record names activities and a submission
//! holds the whole schedule); writing and deleting need the activity-editing privilege, as Project Details does.
use super::{Account, ProjectAccess, Store};
use crate::authz::Privilege;
use crate::error::Failure;
use sam_commands::shared_records::{self as sr, Current, DeleteRequest, Kind, Listing, Receipt, Record, Refusal, Write, WriteRequest};
use tokio_postgres::{IsolationLevel, Transaction};

fn refuse(refusal: Refusal) -> Failure {
    match refusal {
        Refusal::Invalid(m) => Failure::Invalid(m),
        Refusal::Stale { current, message } => Failure::LayoutStale { current, message },
    }
}

const WHEN: &str = "to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI')";

fn record_from(row: &tokio_postgres::Row, with_file: bool) -> Result<Record, Failure> {
    let kind = Kind::parse(row.get::<_, &str>(0)).ok_or(Failure::Invariant("A stored record has a kind this server does not know."))?;
    let size: Option<i32> = row.get(6);
    let file: Option<Vec<u8>> = if with_file { row.get(7) } else { None };
    Ok(Record {
        kind,
        name: row.get(1),
        revision: row.get(2),
        updated_by: row.get(3),
        updated_at: row.get(4),
        body: row.get(5),
        attachment_bytes: size.map_or(0, |n| n as u64),
        attachment_base64: file.as_deref().map(sr::encode),
    })
}

async fn lock(tx: &Transaction<'_>, project: &str) -> Result<(), Failure> {
    let key = format!("sam-shared-records:{project}");
    tx.query_one("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))", &[&key]).await?;
    Ok(())
}

async fn current(tx: &Transaction<'_>, project: &str, kind: Kind, name: &str) -> Result<Option<Current>, Failure> {
    let sql = format!("SELECT revision, updated_by, {WHEN} FROM sam_shared_records WHERE project_id = $1 AND kind = $2 AND name = $3 FOR UPDATE");
    Ok(tx.query_opt(&sql, &[&project, &kind.as_str(), &name]).await?
.map(|row| Current { revision: row.get(0), updated_by: row.get(1), updated_at: row.get(2) }))
}

async fn log(tx: &Transaction<'_>, project: &str, account: &Account, write: &Write) -> Result<(), Failure> {
    let (kind, name, action, revision) = match write {
        Write::Put { kind, name, revision, .. } => (*kind, name, "write", *revision),
        Write::Delete { kind, name, .. } => (*kind, name, "delete", 0),
    };
    let detail = sr::audit_text(write);
    tx.execute(
        "INSERT INTO sam_shared_record_log (project_id, kind, name, action, revision, account_id, detail) VALUES ($1, $2, $3, $4, $5, $6, $7)",
        &[&project, &kind.as_str(), name, &action, &revision, &account.id, &detail],
).await?;
    Ok(())
}

impl Store {
    /// The records of a project, optionally of one kind, without their attached files.
    pub(crate) async fn shared_records_list(&self, id: &str, account: &Account, kind: Option<Kind>) -> Result<Listing, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let loaded = Self::load_in(&tx, id, account, ProjectAccess::FullRead).await?;
        let kind_text = kind.map(Kind::as_str);
        let sql = format!(
            "SELECT kind, name, revision, updated_by, {WHEN}, body, octet_length(attachment), NULL::bytea FROM sam_shared_records
             WHERE project_id = $1 AND ($2::text IS NULL OR kind = $2) ORDER BY kind COLLATE \"C\", name COLLATE \"C\""
);
        let rows = tx.query(&sql, &[&id, &kind_text]).await?;
        let records = rows.iter().map(|row| record_from(row, false)).collect::<Result<Vec<_>, _>>()?;
        tx.commit().await?;
        Ok(Listing { project_id: id.into(), role: loaded.held.client_role().into(), records })
    }

    /// One record with its attached file; none when there is not one.
    pub(crate) async fn shared_records_read(&self, id: &str, account: &Account, kind: Kind, name: &str) -> Result<Option<Record>, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        Self::load_in(&tx, id, account, ProjectAccess::FullRead).await?;
        let sql = format!(
            "SELECT kind, name, revision, updated_by, {WHEN}, body, octet_length(attachment), attachment FROM sam_shared_records
             WHERE project_id = $1 AND kind = $2 AND name = $3"
);
        let row = tx.query_opt(&sql, &[&id, &kind.as_str(), &name]).await?;
        let record = row.as_ref().map(|row| record_from(row, true)).transpose()?;
        tx.commit().await?;
        Ok(record)
    }

    /// Create or replace one record (the writer names the revision it read; a stale write is refused and the audit log
    /// records the write).
    pub(crate) async fn shared_records_write(&self, id: &str, account: &Account, request: WriteRequest) -> Result<Receipt, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        lock(&tx, id).await?;
        Self::load_in(&tx, id, account, ProjectAccess::Write).await?;
        crate::authz::authorize_project(&tx, account, id, Privilege::EditActivities, true).await?;
        let now = current(&tx, id, request.kind, &request.name).await?;
        let write = sr::plan_write(now.as_ref(), &request).map_err(refuse)?;
        let Write::Put { kind, name, revision, body, attachment } = &write else {
            return Err(Failure::Invariant("A record write planned something other than a write."));
        };
        let digest = attachment.as_deref().map(sam_domain::sha256);
        tx.execute(
            "INSERT INTO sam_shared_records (project_id, kind, name, revision, updated_by, body, attachment, attachment_sha256)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
             ON CONFLICT (project_id, kind, name) DO UPDATE
               SET revision = excluded.revision, updated_by = excluded.updated_by, updated_at = statement_timestamp(),
                   body = excluded.body, attachment = excluded.attachment, attachment_sha256 = excluded.attachment_sha256",
            &[&id, &kind.as_str(), name, revision, &account.id, body, attachment, &digest],
).await?;
        log(&tx, id, account, &write).await?;
        tx.commit().await?;
        Ok(Receipt { kind: *kind, name: name.clone(), revision: *revision, message: sr::audit_text(&write) })
    }

    /// Delete one record as the writer read it.
    pub(crate) async fn shared_records_delete(&self, id: &str, account: &Account, request: DeleteRequest) -> Result<Receipt, Failure> {
        let mut client = self.pool.get().await?;
        let tx = client.transaction().await?;
        lock(&tx, id).await?;
        Self::load_in(&tx, id, account, ProjectAccess::Write).await?;
        crate::authz::authorize_project(&tx, account, id, Privilege::EditActivities, true).await?;
        let now = current(&tx, id, request.kind, &request.name).await?;
        let write = sr::plan_delete(now.as_ref(), &request).map_err(refuse)?;
        let Write::Delete { kind, name, revision } = &write else {
            return Err(Failure::Invariant("A record delete planned something other than a delete."));
        };
        let removed = tx.execute(
            "DELETE FROM sam_shared_records WHERE project_id = $1 AND kind = $2 AND name = $3 AND revision = $4",
            &[&id, &kind.as_str(), name, revision],
).await?;
        if removed != 1 {
            return Err(Failure::Invariant("A record changed while it was being removed."));
        }
        log(&tx, id, account, &write).await?;
        tx.commit().await?;
        Ok(Receipt { kind: *kind, name: name.clone(), revision: 0, message: sr::audit_text(&write) })
    }
}
