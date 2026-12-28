//! Activity Discussion and activity owner on SAM's shared server (ACTIVITIES-020, part 1 of ACTIVITIES-021).
//! Reading needs `view`; posting needs the access item `post_comments`; assigning an owner needs `edit_activities`
//! (the route table decides view and edit_activities at the door; the item is required here, in the acting
//! transaction). Every call re-authorizes inside its own transaction. Posts are append-only. An activity must exist
//! in the project's current document. The owner must be an enabled account with a grant on the project.
use crate::{
    authz::{Privilege, authorize_project},
    error::Failure,
    store::{Account, ProjectAccess, Store},
};
use sam_domain::{
    discussions::{self, Filter, MarkRead, NewPost, OwnerRequest, Post, Sort},
    privileges::AccessItem,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use tokio_postgres::{IsolationLevel, Row, Transaction};

const POST_COLUMNS: &str = "seq, activity_id, author, body, to_char(posted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')";

fn post_of(row: &Row) -> Post {
    Post { seq: row.get(0), activity_id: row.get(1), author: row.get(2), body: row.get(3), posted_at: row.get(4) }
}

/// The activity IDs of the project's current document (the account must at least be able to view it).
async fn activities_of(store: &Store, actor: &Account, project: &str) -> Result<Vec<String>, Failure> {
    let loaded = store.load(project, actor, ProjectAccess::VisibleRead).await?;
    Ok(loaded.project.state.document.input.activities.iter().map(|a| a.id.clone()).collect())
}

fn require_activity(known: &[String], activity: &str) -> Result<(), Failure> {
    if known.iter().any(|id| id == activity) {
        Ok(())
    } else {
        Err(Failure::Invalid(format!("The project has no activity {activity:?}.")))
    }
}

/// Somebody outside the team reads what the team says to each other only when they may join in.
fn require_reader(actor: &Account, held: &crate::authz::Held) -> Result<(), Failure> {
    if actor.guest.is_some() { held.require_item(AccessItem::PostComments, "the comments are the team's")?; }
    Ok(())
}

/// Serialises posts, read positions and owner changes of one activity.
async fn lock_activity(tx: &Transaction<'_>, project: &str, activity: &str) -> Result<(), Failure> {
    tx.query_one("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))", &[&format!("{project}\u{1f}{activity}")]).await?;
    Ok(())
}

async fn posts_in(tx: &Transaction<'_>, project: &str, activity: &str) -> Result<Vec<Post>, Failure> {
    let rows = tx
.query(&format!("SELECT {POST_COLUMNS} FROM sam_activity_posts WHERE project_id = $1 AND activity_id = $2 ORDER BY seq"), &[&project, &activity])
.await?;
    Ok(rows.iter().map(post_of).collect())
}

async fn read_position(tx: &Transaction<'_>, project: &str, activity: &str, account: &str) -> Result<i64, Failure> {
    let row = tx
.query_opt("SELECT last_read_seq FROM sam_activity_read_state WHERE project_id = $1 AND activity_id = $2 AND account_id = $3", &[&project, &activity, &account])
.await?;
    Ok(row.map(|r| r.get(0)).unwrap_or(0))
}

async fn owner_of(tx: &Transaction<'_>, project: &str, activity: &str) -> Result<Option<String>, Failure> {
    let row = tx.query_opt("SELECT owner_id FROM sam_activity_owners WHERE project_id = $1 AND activity_id = $2", &[&project, &activity]).await?;
    Ok(row.map(|r| r.get(0)))
}

impl Store {
    /// One activity's discussion as the caller sees it: filtered and sorted posts, the caller's unread count and read
    pub(crate) async fn read_discussion(&self, actor: &Account, project: &str, activity: &str, filter: &str, sort: &str) -> Result<Value, Failure> {
        let (filter, sort) = (Filter::parse(filter).map_err(Failure::Invalid)?, Sort::parse(sort).map_err(Failure::Invalid)?);
        let activity = discussions::clean_id("activity ID", activity).map_err(Failure::Invalid)?;
        require_activity(&activities_of(self, actor, project).await?, &activity)?;
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let held = authorize_project(&tx, actor, project, Privilege::View, false).await?;
        require_reader(actor, &held)?;
        let all = posts_in(&tx, project, &activity).await?;
        let last_read = read_position(&tx, project, &activity, &actor.id).await?;
        let owner = owner_of(&tx, project, &activity).await?;
        tx.commit().await?;
        Ok(json!({
            "activity_id": activity,
            "posts": discussions::view(&all, &actor.id, filter, sort),
            "total": all.len(),
            "unread": discussions::unread(&all, &actor.id, last_read),
            "last_read_seq": last_read,
            "latest_seq": discussions::latest_seq(&all),
            "owner": owner,
            "can_post": held.require_item(AccessItem::PostComments, "post comments").is_ok(),
        }))
    }

    /// Appends one comment as the caller. Refused without the item post_comments.
    pub(crate) async fn post_comment(&self, actor: &Account, project: &str, request: &NewPost) -> Result<Post, Failure> {
        let request = request.clean().map_err(Failure::Invalid)?;
        require_activity(&activities_of(self, actor, project).await?, &request.activity_id)?;
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let held = authorize_project(&tx, actor, project, Privilege::View, true).await?;
        held.require_item(AccessItem::PostComments, "post comments in an activity's Discussion")?;
        lock_activity(&tx, project, &request.activity_id).await?;
        let count: i64 = tx.query_one("SELECT count(*) FROM sam_activity_posts WHERE project_id = $1 AND activity_id = $2", &[&project, &request.activity_id]).await?.get(0);
        if count as usize >= discussions::MAX_POSTS_PER_ACTIVITY {
            return Err(Failure::Invalid(format!("An activity can hold at most {} comments.", discussions::MAX_POSTS_PER_ACTIVITY)));
        }
        let row = tx
.query_one(
                &format!("INSERT INTO sam_activity_posts (project_id, activity_id, author, body) VALUES ($1, $2, $3, $4) RETURNING {POST_COLUMNS}"),
                &[&project, &request.activity_id, &actor.id, &request.body],
)
.await?;
        let name = tx.query_opt("SELECT display_name FROM sam_account_info WHERE account_id = $1", &[&actor.id]).await?
.and_then(|row| row.get::<_, Option<String>>(0)).filter(|name| !name.trim().is_empty()).unwrap_or_else(|| actor.id.clone());
        tx.commit().await?;
        self.live.talked(project, &request.activity_id, &actor.id, Some(name));
        Ok(post_of(&row))
    }

    /// Moves the caller's read position on one activity forward (never back, never past the latest post).
    pub(crate) async fn mark_discussion_read(&self, actor: &Account, project: &str, request: &MarkRead) -> Result<Value, Failure> {
        let activity = discussions::clean_id("activity ID", &request.activity_id).map_err(Failure::Invalid)?;
        require_activity(&activities_of(self, actor, project).await?, &activity)?;
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        authorize_project(&tx, actor, project, Privilege::View, true).await?;
        lock_activity(&tx, project, &activity).await?;
        let latest = discussions::latest_seq(&posts_in(&tx, project, &activity).await?);
        if request.through_seq < 0 || request.through_seq > latest {
            return Err(Failure::Invalid(format!("The read position must be between 0 and the latest comment, {latest}.")));
        }
        tx.execute(
            "INSERT INTO sam_activity_read_state (project_id, activity_id, account_id, last_read_seq) VALUES ($1, $2, $3, $4)
             ON CONFLICT (project_id, activity_id, account_id) DO UPDATE
                SET last_read_seq = GREATEST(sam_activity_read_state.last_read_seq, excluded.last_read_seq)",
            &[&project, &activity, &actor.id, &request.through_seq],
)
.await?;
        let position = read_position(&tx, project, &activity, &actor.id).await?;
        tx.commit().await?;
        Ok(json!({"activity_id": activity, "last_read_seq": position}))
    }

    /// What the Unread Comments and Owner columns show for the whole project, for the caller: the unread count of
    pub(crate) async fn discussion_summary(&self, actor: &Account, project: &str) -> Result<Value, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        require_reader(actor, &authorize_project(&tx, actor, project, Privilege::View, false).await?)?;
        let rows = tx
.query(
                "SELECT p.activity_id, count(*) FROM sam_activity_posts p
                 LEFT JOIN sam_activity_read_state r ON r.project_id = p.project_id AND r.activity_id = p.activity_id AND r.account_id = $2
                 WHERE p.project_id = $1 AND p.author <> $2 AND p.seq > coalesce(r.last_read_seq, 0)
                 GROUP BY p.activity_id",
                &[&project, &actor.id],
)
.await?;
        let unread: BTreeMap<String, i64> = rows.iter().map(|r| (r.get(0), r.get(1))).collect();
        let owners: BTreeMap<String, String> = tx
.query("SELECT activity_id, owner_id FROM sam_activity_owners WHERE project_id = $1", &[&project])
.await?
.iter()
.map(|r| (r.get(0), r.get(1)))
.collect();
        tx.commit().await?;
        Ok(json!({"unread": unread, "owners": owners}))
    }

    /// here). A stale `expected_owner` is refused; the new owner must be an enabled account with a grant on the project.
    pub(crate) async fn set_activity_owner(&self, actor: &Account, project: &str, request: &OwnerRequest) -> Result<Value, Failure> {
        let request = request.clean().map_err(Failure::Invalid)?;
        require_activity(&activities_of(self, actor, project).await?, &request.activity_id)?;
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        authorize_project(&tx, actor, project, Privilege::EditActivities, true).await?;
        lock_activity(&tx, project, &request.activity_id).await?;
        let current = owner_of(&tx, project, &request.activity_id).await?;
        if current != request.expected_owner {
            return Err(Failure::Invalid(format!("The owner of this activity is now {}. Review it again before changing it.", current.as_deref().unwrap_or("nobody"))));
        }
        match &request.owner {
            Some(owner) => {
                let eligible = tx
.query_opt(
                        "SELECT 1 FROM sam_project_memberships m JOIN sam_accounts a ON a.account_id = m.account_id
                         WHERE m.project_id = $1 AND m.account_id = $2 AND NOT a.disabled",
                        &[&project, owner],
)
.await?;
                if eligible.is_none() {
                    return Err(Failure::Invalid(format!("{owner:?} is not an enabled account with a grant on this project.")));
                }
                tx.execute(
                    "INSERT INTO sam_activity_owners (project_id, activity_id, owner_id, assigned_by) VALUES ($1, $2, $3, $4)
                     ON CONFLICT (project_id, activity_id) DO UPDATE
                        SET owner_id = excluded.owner_id, assigned_by = excluded.assigned_by, assigned_at = statement_timestamp()",
                    &[&project, &request.activity_id, owner, &actor.id],
)
.await?;
            }
            None => {
                tx.execute("DELETE FROM sam_activity_owners WHERE project_id = $1 AND activity_id = $2", &[&project, &request.activity_id]).await?;
            }
        }
        tx.commit().await?;
        self.live.talked(project, &request.activity_id, &actor.id, None);
        Ok(json!({"activity_id": request.activity_id, "owner": request.owner}))
    }
}
