//! Updates that get approved. A planner sends the version they have as the project's next update; whoever leads its group looks at
//! what changed since the last approved one, and approves it or sends it back with a note. What was approved is one saved version,
//! which nothing changes any more, with who and when. Work goes on meanwhile: the versions saved after it belong to the next update.
//!
//! Who approves: whoever leads the group the project is in or one that is around it, and administrators. Nobody approves their own,
//! unless there is nobody else.
use crate::{authz::{self, authorize_active_for_write, authorize_admin}, company_home, error::Failure, global_security, obs, organization, seats, store::{Account, Store}};
use sam_domain::{global_security::{Settings, ancestors}, obs::Directory};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use tokio_postgres::Transaction;

/// The updates of one project that are told, the latest ones.
const MOST: i64 = 60;
const LONGEST_NOTE: usize = 2000;
/// How long the machine that runs the server hears of an update, for its emails.
const NEWS_HOURS: i32 = 48;

#[derive(Debug, Serialize)]
pub(crate) struct Updates { you: String, projects: Vec<Project> }

#[derive(Debug, Serialize)]
struct Project {
    id: String,
    name: String,
    revision: i64,
    /// This person may send the version there is now.
    send: bool,
    /// This person approves or sends back, when it is not their own.
    decide: bool,
    /// Who approves, by name.
    who: Vec<String>,
    updates: Vec<Update>,
}

#[derive(Debug, Serialize)]
struct Update {
    number: i32,
    revision: i64,
    /// The version approved before it; what changed is `/revisions/{revision}?since={since}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    since: Option<i64>,
    note: String,
    by: String,
    /// Sent by whoever asks.
    yours: bool,
    at: String,
    state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    decided: Option<(String, String)>,
    decision: String,
    /// The finish of this version and of the one approved before it.
    #[serde(skip_serializing_if = "Option::is_none")]
    finish: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    was: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Change {
    /// `revision` is the version whoever sends it has seen: another one saved meanwhile is not sent unseen.
    Send { project: String, revision: i64, #[serde(default)] note: String },
    Withdraw { project: String, number: i32 },
    Approve { project: String, number: i32, #[serde(default)] note: String },
    Return { project: String, number: i32, note: String },
}

/// What happened to an update, for an email.
#[derive(Debug, Serialize)]
pub(crate) struct News { project: String, name: String, number: i32, state: String, by: String, note: String, at: String, to: Vec<String> }

fn invalid(text: impl Into<String>) -> Failure { Failure::Invalid(text.into()) }

fn note(text: &str) -> Result<String, Failure> {
    let text = text.trim();
    if text.chars().count() > LONGEST_NOTE { return Err(invalid(format!("A note has up to {LONGEST_NOTE} letters."))); }
    if text.chars().any(|c| c.is_control() && c != '\n') { return Err(invalid("The note has letters that cannot be shown.")); }
    Ok(text.to_owned())
}

/// Who decides over which project.
struct Deciders { settings: Settings, groups: Directory, managers: BTreeMap<String, String>, admins: BTreeSet<String> }

impl Deciders {
    async fn read(tx: &Transaction<'_>) -> Result<Self, Failure> {
        let admins = tx.query("SELECT d.account_id FROM sam_admins d JOIN sam_accounts a USING (account_id) WHERE NOT a.disabled AND a.deleted_at IS NULL AND NOT (lower(a.account_id) = ANY($1))", &[&seats::exempt()]).await?.iter().map(|row| row.get(0)).collect();
        Ok(Self { settings: global_security::load(tx, false).await?, groups: obs::load_directory(tx).await?, managers: global_security::managers(tx).await?, admins })
    }

    fn leads(&self, group: &str) -> impl Iterator<Item = &String> { self.settings.user_obs.iter().filter(move |u| u.profile == organization::LEAD && u.obs == group).map(|u| &u.account) }

    /// Everybody who may, and those who are asked: the nearest leads, or the administrators where nobody leads.
    fn of(&self, project: &str) -> (BTreeSet<String>, BTreeSet<String>) {
        let chain = self.managers.get(project).map(|group| ancestors(&self.groups, group)).unwrap_or_default();
        let nearest: BTreeSet<String> = chain.iter().map(|group| self.leads(group).cloned().collect::<BTreeSet<_>>()).find(|leads| !leads.is_empty()).unwrap_or_else(|| self.admins.clone());
        let all = chain.iter().flat_map(|group| self.leads(group).cloned()).chain(self.admins.iter().cloned()).collect();
        (all, nearest)
    }
}

/// Whether `who` may decide over an update `by` sent: never over their own while somebody else could.
fn may_decide(all: &BTreeSet<String>, who: &str, by: &str) -> bool { all.contains(who) && (who != by || all.len() == 1) }

const NAME: &str = "coalesce(nullif(btrim(i.display_name), ''), a.account_id)";

async fn names(tx: &Transaction<'_>) -> Result<BTreeMap<String, String>, Failure> {
    Ok(tx.query(&format!("SELECT a.account_id, {NAME} FROM sam_accounts a LEFT JOIN sam_account_info i USING (account_id)"), &[]).await?.iter().map(|row| (row.get(0), row.get(1))).collect())
}

impl Store {
    pub(crate) async fn updates(&self, account: &Account) -> Result<Updates, Failure> {
        let _begun = company_home::BEGUN.acquire().await.map_err(Failure::internal)?;
        let catalog = self.project_catalog(account).await?;
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().read_only(true).start().await?;
        authz::authorize_active(&tx, account).await?;
        let (deciders, names) = (Deciders::read(&tx).await?, names(&tx).await?);
        let ids: Vec<&str> = catalog.projects.iter().map(|p| p.id.as_str()).collect();
        let rows = tx.query(
            "SELECT * FROM (SELECT u.project_id, u.number, u.revision, u.since, u.note, u.sent_by, to_char(u.sent_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI'), u.state, u.decided_by, to_char(u.decided_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI'), u.decision,
                    row_number() OVER (PARTITION BY u.project_id ORDER BY u.number DESC) AS place FROM sam_updates u WHERE u.project_id = ANY($1)) latest WHERE place <= $2 ORDER BY 1, 2 DESC", &[&ids, &MOST]).await?;
        tx.commit().await?;
        let named = |id: &String| names.get(id).unwrap_or(id).clone();
        let mut held: BTreeMap<String, Vec<Update>> = BTreeMap::new();
        for row in &rows {
            let (project, revision, since, by): (String, i64, Option<i64>, String) = (row.get(0), row.get(2), row.get(3), row.get(5));
            // Kept since the first time anybody asked, so a long list costs nothing.
            let finish = company_home::finish_of(&client, &project, revision).await?;
            let was = match since { Some(since) => company_home::finish_of(&client, &project, since).await?, None => None };
            held.entry(project).or_default().push(Update {
                number: row.get(1), revision, since, note: row.get(4), yours: by == account.id, by: named(&by), at: row.get(6), state: row.get(7),
                decided: row.get::<_, Option<String>>(8).map(|who| named(&who)).zip(row.get(9)), decision: row.get(10), finish, was,
            });
        }
        let projects = catalog.projects.into_iter().map(|p| {
            let (all, asked) = deciders.of(&p.id);
            Project { updates: held.remove(&p.id).unwrap_or_default(), send: p.editor_grant && account.guest.is_none(), decide: all.contains(&account.id), who: asked.iter().map(named).collect(), id: p.id, name: p.name, revision: p.revision }
        }).collect();
        Ok(Updates { you: account.id.clone(), projects })
    }

    pub(crate) async fn change_updates(&self, account: &Account, change: &Change) -> Result<Updates, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        authorize_active_for_write(&tx, account).await?;
        let project = match change { Change::Send { project, .. } | Change::Withdraw { project, .. } | Change::Approve { project, .. } | Change::Return { project, .. } => project };
        // Whoever may not open it hears nothing of it.
        let held = authz::authorize_project(&tx, account, project, authz::Privilege::View, true).await?;
        let head: i64 = tx.query_one("SELECT head_revision FROM sam_projects WHERE project_id = $1 FOR UPDATE", &[project]).await?.get(0);
        let (all, _) = Deciders::read(&tx).await?.of(project);
        let waiting = tx.query_opt("SELECT number, sent_by FROM sam_updates WHERE project_id = $1 AND state = 'sent'", &[project]).await?.map(|row| (row.get::<_, i32>(0), row.get::<_, String>(1)));
        let close = async |number: i32, state: &str, text: &str| tx.execute("UPDATE sam_updates SET state = $3, decided_by = $4, decided_at = statement_timestamp(), decision = $5 WHERE project_id = $1 AND number = $2 AND state = 'sent'", &[project, &number, &state, &account.id, &text]).await;
        const GONE: &str = "That update is not waiting any more. Look at the page again.";
        match change {
            Change::Send { revision, note: text, .. } => {
                held.require(authz::Privilege::EditActivities)?;
                if account.guest.is_some() { return Err(invalid("Only the team sends updates.")); }
                let text = note(text)?;
                if *revision != head { return Err(invalid("Somebody saved the project since you looked. Look at what changed and send it then.")); }
                let row = tx.query_one("SELECT position(convert_to('\"calculation\":null', 'UTF8') IN r.state_payload) = 0, (SELECT max(u.revision) FROM sam_updates u WHERE u.project_id = $1 AND u.state = 'approved'), (SELECT coalesce(max(u.number), 0) + 1 FROM sam_updates u WHERE u.project_id = $1)
                     FROM sam_project_revisions r WHERE r.project_id = $1 AND r.revision = $2", &[project, revision]).await?;
                if !row.get::<_, bool>(0) { return Err(invalid("This version is not scheduled. Press Schedule in SAM first, so that the update has its dates.")); }
                let since: Option<i64> = row.get(1);
                if since == Some(head) { return Err(invalid("Nothing was saved since the last approved update.")); }
                if let Some((number, _)) = waiting { close(number, "replaced", "").await?; }
                tx.execute("INSERT INTO sam_updates (project_id, number, revision, since, note, sent_by) VALUES ($1, $2, $3, $4, $5, $6)", &[project, &row.get::<_, i32>(2), revision, &since, &text, &account.id]).await?;
            }
            Change::Withdraw { number, .. } => match waiting {
                Some((n, by)) if n == *number && by == account.id => { close(n, "withdrawn", "").await?; }
                Some((n, _)) if n == *number => return Err(invalid("Whoever sent an update takes it back.")),
                _ => return Err(invalid(GONE)),
            },
            Change::Approve { number, note: text, .. } | Change::Return { number, note: text, .. } => {
                let back = matches!(change, Change::Return { .. });
                let text = note(text)?;
                let Some((_, by)) = waiting.filter(|(n, _)| n == number) else { return Err(invalid(GONE)) };
                if !may_decide(&all, &account.id, &by) {
                    return Err(invalid(if by == account.id { "Somebody else approves your own update." } else { "Updates of this project are approved by whoever leads its group, or by an administrator." }));
                }
                if back && text.is_empty() { return Err(invalid("Say in a few words what should change.")); }
                close(*number, if back { "returned" } else { "approved" }, &text).await?;
            }
        }
        tx.commit().await?;
        drop(client);
        self.updates(account).await
    }

    /// What happened to updates lately and who should hear of it: whoever approves when one is sent, whoever sent it when it is
    /// decided. Only the service account that runs the server asks.
    pub(crate) async fn update_news(&self, actor: &Account) -> Result<Vec<News>, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().read_only(true).start().await?;
        authorize_admin(&tx, actor, false).await?;
        let rows = tx.query(
            "SELECT u.project_id, coalesce(l.line->>'name', u.project_id), u.number, u.state, u.sent_by, u.decided_by, CASE WHEN u.state = 'sent' THEN u.note ELSE u.decision END, to_char(coalesce(u.decided_at, u.sent_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
             FROM sam_updates u LEFT JOIN sam_project_listing l ON l.project_id = u.project_id WHERE u.state IN ('sent', 'approved', 'returned') AND coalesce(u.decided_at, u.sent_at) >= statement_timestamp() - make_interval(hours => $1)
             ORDER BY coalesce(u.decided_at, u.sent_at), u.project_id, u.number", &[&NEWS_HOURS]).await?;
        if rows.is_empty() { return Ok(Vec::new()); }
        let (deciders, names) = (Deciders::read(&tx).await?, names(&tx).await?);
        tx.commit().await?;
        Ok(rows.iter().map(|row| {
            let (project, state, sent_by, decided_by): (String, String, String, Option<String>) = (row.get(0), row.get(3), row.get(4), row.get(5));
            let by = decided_by.unwrap_or_else(|| sent_by.clone());
            let to: Vec<String> = if state == "sent" { let (all, asked) = deciders.of(&project); asked.into_iter().filter(|who| may_decide(&all, who, &sent_by)).collect() } else { vec![sent_by] };
            News { name: row.get(1), number: row.get(2), to: to.into_iter().filter(|who| *who != by).collect(), by: names.get(&by).unwrap_or(&by).clone(), note: row.get(6), at: row.get(7), state, project }
        }).filter(|news| !news.to.is_empty()).collect())
    }
}
