//! Team access (`SAM_TEAM_ACCESS`): every account opens every project, by its seat. An editor seat holds the built-in
//! switch; a company's own server has it off unless its settings file says otherwise.
//!
//! With team access off, `SAM_ADMINISTRATORS_OPEN_ALL` still gives every administrator that role on every project, while
//! the others open only the projects they made or were given: a teacher and a class, or a company that keeps projects apart.
//!
//! The rule is written as ordinary rows of sam_project_memberships, marked with `granted_by_obs = ''` (an OBS element
//! always has an ID), so every existing access query sees them. A role somebody gave on purpose, and one that comes from
//! an OBS assignment, always wins over the team's. The rows are kept right where a project or an account is made or
//! changed, and all of them when the server starts, which is when the setting is read. Accounts in `SAM_SEAT_EXEMPT`
//! (a service account that only manages accounts) and guests (sharing.rs) are not on the team and get nothing.
use crate::{error::Failure, seats, settings, store::Store};
use tokio_postgres::Transaction;

fn parse(name: &str, text: &str) -> Result<bool, String> {
    match text.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "yes" | "true" => Ok(true),
        "0" | "off" | "no" | "false" => Ok(false),
        _ => Err(format!("{name} must be on or off, not {text:?}.")),
    }
}

// Tests turn the rule on for one test only, as the seat limit does (seats.rs).
#[cfg(test)]
tokio::task_local! { pub(crate) static TEST_ON: bool; pub(crate) static TEST_ADD: bool; pub(crate) static TEST_ADMINISTRATORS: bool; }

pub(crate) fn on() -> bool {
    #[cfg(test)]
    if let Ok(on) = TEST_ON.try_with(|on| *on) { return on; }
    setting("SAM_TEAM_ACCESS") && !crate::class::on()
}

/// `SAM_ADMINISTRATORS_OPEN_ALL`: whether every administrator opens every project when the whole team does not.
fn administrators() -> bool {
    #[cfg(test)]
    if let Ok(on) = TEST_ADMINISTRATORS.try_with(|on| *on) { return on; }
    // The teacher and the assistants of a class work in every student's schedule.
    setting("SAM_ADMINISTRATORS_OPEN_ALL") || crate::class::on()
}

/// Whether this rule gives an account its role on every project.
pub(crate) fn covers(administrator: bool) -> bool { on() || (administrator && administrators()) }

fn setting(name: &str) -> bool { settings::var(name).and_then(|text| parse(name, &text).ok()).unwrap_or(false) }

/// `SAM_EDITORS_ADD_PROJECTS`: whether every editor seat may make a project or bring one in from a file, not only an
/// administrator. Replacing or deleting a project, and the company's own lists, stay with the administrators; only a project that nobody has
/// worked on since they brought it do they bring again from a newer file (store/bring_in.rs).
pub(crate) fn editors_add_projects() -> bool {
    #[cfg(test)]
    if let Ok(on) = TEST_ADD.try_with(|on| *on) { return on; }
    setting("SAM_EDITORS_ADD_PROJECTS")
}

/// An editor of a server where editors add projects. The caller has checked the account's credential (and, before a
/// write, locked its row, which a seat change also takes).
pub(crate) async fn is_adding_editor(tx: &Transaction<'_>, id: &str) -> Result<bool, Failure> {
    let allowed = if crate::class::on() { crate::class::own_projects(tx).await? } else { editors_add_projects() };
    Ok(allowed && !seats::exempt().contains(&id.to_lowercase()) && seats::seat_of(tx, id).await? == seats::EDITOR)
}

/// A plain-words problem with one of the settings; `None` when they are fine.
pub(crate) fn settings_problem() -> Option<String> {
    ["SAM_TEAM_ACCESS", "SAM_ADMINISTRATORS_OPEN_ALL", "SAM_EDITORS_ADD_PROJECTS"].into_iter().find_map(|name| settings::var(name).and_then(|text| parse(name, &text).err()))
}

/// Whether account `a` is one the rule covers; the first parameter is whether that is everyone, and not only administrators.
const COVERED: &str = "($1 OR EXISTS (SELECT 1 FROM sam_admins d WHERE d.account_id = a.account_id))";

/// The projects that are kept apart (bring.rs) are only for the administrators the rule covers ($5: whether it covers them by themselves).
const APART: &str = "(NOT EXISTS (SELECT 1 FROM sam_projects_apart x WHERE x.project_id = p.project_id) OR ($5 AND EXISTS (SELECT 1 FROM sam_admins d WHERE d.account_id = a.account_id)))";

const PROFILE: &str = "CASE WHEN EXISTS (SELECT 1 FROM sam_account_seats s WHERE s.account_id = a.account_id AND s.seat = 'viewer') THEN 'Viewer' ELSE 'Editor' END";

/// Gives the team's role where an account has none: on `project` or every project, for `account` or every account. Rows
/// that are right already are not touched, so a save never waits for another person's row.
async fn fill(tx: &Transaction<'_>, account: Option<&str>, project: Option<&str>) -> Result<(), Failure> {
    tx.execute(&format!(
        "INSERT INTO sam_project_memberships (project_id, account_id, profile, granted_by_obs)
         SELECT p.project_id, a.account_id, {PROFILE}, '' FROM sam_projects p CROSS JOIN sam_accounts a
         WHERE a.deleted_at IS NULL AND {COVERED} AND {APART} AND NOT (lower(a.account_id) = ANY($4))
           AND ($2::text IS NULL OR a.account_id = $2) AND ($3::text IS NULL OR p.project_id = $3)
           AND NOT EXISTS (SELECT 1 FROM sam_guests g WHERE g.account_id = a.account_id)
           AND NOT EXISTS (SELECT 1 FROM sam_project_memberships m WHERE m.project_id = p.project_id AND m.account_id = a.account_id)
         ON CONFLICT (project_id, account_id) DO NOTHING"), &[&on(), &account, &project, &seats::exempt(), &administrators()]).await?;
    Ok(())
}

/// Lets some people into a project, each by their seat; whoever is in already stays as they are, and guests are not on the team.
pub(crate) async fn open_for(tx: &Transaction<'_>, project: &str, people: &[String]) -> Result<(), Failure> {
    tx.execute(&format!(
        "INSERT INTO sam_project_memberships (project_id, account_id, profile) SELECT $1, a.account_id, {PROFILE} FROM sam_accounts a
         WHERE a.account_id = ANY($2) AND a.deleted_at IS NULL AND NOT a.disabled AND NOT EXISTS (SELECT 1 FROM sam_guests g WHERE g.account_id = a.account_id)
         ON CONFLICT (project_id, account_id) DO NOTHING"), &[&project, &people]).await?;
    Ok(())
}

/// Lets everybody on the team into a project that is no longer kept apart, by the rule or, where a team keeps its projects apart, one by one.
pub(crate) async fn open_for_all(tx: &Transaction<'_>, id: &str) -> Result<(), Failure> {
    tx.execute("DELETE FROM sam_projects_apart WHERE project_id = $1", &[&id]).await?;
    if on() { return project(tx, Some(id)).await; }
    let people: Vec<String> = tx.query("SELECT account_id FROM sam_accounts WHERE NOT (lower(account_id) = ANY($1))", &[&seats::exempt()]).await?.iter().map(|row| row.get(0)).collect();
    open_for(tx, id, &people).await
}

/// After a project was made or saved, or (with `None`) after OBS assignments were written again.
pub(crate) async fn project(tx: &Transaction<'_>, project: Option<&str>) -> Result<(), Failure> {
    if on() || administrators() { fill(tx, None, project).await?; }
    Ok(())
}

/// After an account was made, or its seat or roles changed, or it became or stopped being an administrator.
pub(crate) async fn account(tx: &Transaction<'_>, id: &str) -> Result<(), Failure> {
    if on() || administrators() { refresh(tx, Some(id)).await?; }
    Ok(())
}

async fn refresh(tx: &Transaction<'_>, account: Option<&str>) -> Result<(), Failure> {
    tx.execute(&format!(
        "DELETE FROM sam_project_memberships m USING sam_accounts a
         WHERE a.account_id = m.account_id AND m.granted_by_obs = '' AND ($2::text IS NULL OR m.account_id = $2) AND NOT {COVERED}"),
        &[&on(), &account]).await?;
    tx.execute(&format!(
        "UPDATE sam_project_memberships m SET profile = {PROFILE} FROM sam_accounts a
         WHERE a.account_id = m.account_id AND m.granted_by_obs = '' AND ($1::text IS NULL OR m.account_id = $1) AND m.profile <> {PROFILE}"),
        &[&account]).await?;
    fill(tx, account, None).await
}

/// When the server starts: brings every row in step with the settings. Returns whether the rule covers anybody.
pub(crate) async fn apply(store: &Store) -> Result<bool, Failure> {
    let on = on() || administrators();
    let mut client = store.pool().get().await?;
    let tx = client.transaction().await?;
    tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&crate::accounts::ACCOUNT_LOCK]).await?;
    tx.execute(
        "DELETE FROM sam_project_memberships WHERE granted_by_obs = '' AND (NOT $1 OR lower(account_id) = ANY($2))",
        &[&on, &seats::exempt()]).await?;
    if on { refresh(&tx, None).await?; }
    tx.commit().await?;
    Ok(on)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_setting_is_on_or_off() {
        for (text, on) in [("1", true), (" On ", true), ("yes", true), ("0", false), ("off", false), ("FALSE", false)] { assert_eq!(super::parse("SAM_TEAM_ACCESS", text), Ok(on), "{text}"); }
        for bad in ["", "2", "team"] { assert!(super::parse("SAM_TEAM_ACCESS", bad).is_err(), "{bad}"); }
    }
}
