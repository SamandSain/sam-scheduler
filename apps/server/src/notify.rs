//! Issue Notify on SAM's shared server (CONTROLS-017, workflow CTL-32). A project member who can view the project
//! picks recipients (members with an SMTP address of their own, or typed addresses), edits the subject and body and
//! records the notification. Nothing is sent: each recipient gets one row in the local mail capture
//! (`sam_mail_capture`, as Record Test Message does) and the request is added to the issue's history
//! (`sam_issue_notifications`). Notify needs the sender's own saved E-Mail settings with the SMTP protocol; without
//! them it is refused and says where to set them up. Every call re-authorizes inside its own transaction.
use crate::{
    authz::{Privilege, authorize_project},
    error::Failure,
    mail,
    store::{Account, ProjectAccess, Store},
};
use sam_domain::{
    issue_notify::{Member, Notify, Record},
    mail_settings::Protocol,
    project_issues,
};
use serde_json::{Value, json};
use tokio_postgres::{IsolationLevel, Transaction};

/// The newest history entries one issue lists.
const HISTORY_LIST: i64 = 100;

/// The issue must exist in the project's current document (the account must at least be able to view it).
async fn require_issue(store: &Store, actor: &Account, project: &str, issue: &str) -> Result<(), Failure> {
    let loaded = store.load(project, actor, ProjectAccess::VisibleRead).await?;
    let issues = project_issues::edit_document(&loaded.project.state.document).map_err(Failure::Invalid)?;
    if issues.iter().any(|i| i.id == issue) {
        Ok(())
    } else {
        Err(Failure::Invalid(format!("The project has no issue {issue:?}.")))
    }
}

async fn lock_issue(tx: &Transaction<'_>, project: &str, issue: &str) -> Result<(), Failure> {
    tx.query_one("SELECT pg_advisory_xact_lock(hashtextextended($1, 51))", &[&format!("{project}\u{1f}{issue}")]).await?;
    Ok(())
}

impl Store {
    /// The project's members as recipients: an address is offered for a member whose own E-Mail settings use SMTP.
    pub(crate) async fn notify_members(&self, actor: &Account, project: &str) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_project(&tx, actor, project, Privilege::View, false).await?;
        let rows = tx.query(
            "SELECT m.account_id, s.payload->>'sender' FROM sam_project_memberships m
             JOIN sam_accounts a ON a.account_id = m.account_id AND NOT a.disabled
             AND NOT EXISTS (SELECT 1 FROM sam_guests g WHERE g.account_id = a.account_id AND g.kind = 'link')
             LEFT JOIN sam_mail_settings s ON s.account_id = m.account_id AND s.payload->>'protocol' = 'smtp'
             WHERE m.project_id = $1 ORDER BY m.account_id", &[&project]).await?;
        tx.commit().await?;
        let members: Vec<Member> = rows.iter().map(|row| {
            let address: Option<String> = row.get(1);
            Member { account_id: row.get(0), address: address.filter(|a| !a.is_empty()) }
        }).collect();
        Ok(json!({"members": members}))
    }

    /// Records one notification about an issue in the local mail capture and the issue's history. Refused when the
    /// request is invalid, the issue is unknown, or the caller's E-Mail settings are not set up for SMTP.
    pub(crate) async fn notify_issue(&self, actor: &Account, project: &str, request: &Notify) -> Result<Value, Failure> {
        let request = request.clean().map_err(Failure::Invalid)?;
        require_issue(self, actor, project, &request.issue_id).await?;
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        authorize_project(&tx, actor, project, Privilege::View, true).await?;
        let saved = mail::load(&tx, &actor.id, true).await?;
        let settings = &saved.settings;
        if settings.protocol != Protocol::Smtp {
            return Err(Failure::Invalid("Notify needs your E-Mail settings. Choose the SMTP protocol under Edit > E-Mail Settings and save them first.".into()));
        }
        let port = i32::try_from(settings.port).map_err(|_| Failure::Invariant("The saved E-Mail port is out of range."))?;
        let security = serde_json::to_value(settings.security)?.as_str().unwrap_or("none").to_string();
        let mut ids: Vec<i64> = Vec::with_capacity(request.to.len());
        for to in &request.to {
            let id: i64 = tx.query_one(
                "INSERT INTO sam_mail_capture (account_id, from_address, to_address, subject, body, host, port, security)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING capture_id",
                &[&actor.id, &settings.sender, to, &request.subject, &request.body, &settings.smtp_host, &port, &security],
).await?.get(0);
            ids.push(id);
        }
        lock_issue(&tx, project, &request.issue_id).await?;
        let seq: i64 = tx.query_one(
            "SELECT coalesce(max(seq), 0) + 1 FROM sam_issue_notifications WHERE project_id = $1 AND issue_id = $2",
            &[&project, &request.issue_id]).await?.get(0);
        tx.execute(
            "INSERT INTO sam_issue_notifications (project_id, issue_id, seq, sender, from_address, recipients, subject, body, capture_ids)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
            &[&project, &request.issue_id, &seq, &actor.id, &settings.sender, &json!(request.to), &request.subject, &request.body, &json!(ids)],
).await?;
        tx.commit().await?;
        Ok(json!({"recorded": true, "sent": false, "seq": seq, "captured": ids}))
    }

    /// One issue's notification history, newest first.
    pub(crate) async fn issue_notifications(&self, actor: &Account, project: &str, issue: &str) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_project(&tx, actor, project, Privilege::View, false).await?;
        let rows = tx.query(
            "SELECT seq, sender, from_address, recipients, subject, body,
                    to_char(recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
             FROM sam_issue_notifications WHERE project_id = $1 AND issue_id = $2 ORDER BY seq DESC LIMIT $3",
            &[&project, &issue, &HISTORY_LIST]).await?;
        tx.commit().await?;
        let mut history = Vec::with_capacity(rows.len());
        for row in rows {
            let recipients: Value = row.get(3);
            history.push(Record {
                seq: row.get(0), issue_id: issue.to_owned(), sender: row.get(1), from: row.get(2),
                to: serde_json::from_value(recipients)?, subject: row.get(4), body: row.get(5), recorded_at: row.get(6),
            });
        }
        Ok(json!({"history": history}))
    }
}
