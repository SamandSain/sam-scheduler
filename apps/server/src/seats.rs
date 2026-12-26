//! Seats: each SAM account has one, `editor` (the default) or `viewer`.
//!
//! A viewer seat can hold only profiles that change nothing and is never an administrator. An optional limit,
//! `SAM_MAX_EDITORS`, caps how many enabled editor accounts the server has; the accounts named in `SAM_SEAT_EXEMPT` are
//! not counted. Nothing here changes a server that sets neither setting except that every account has a seat that can
//! be read and set. An account with no row in `sam_account_seats` is an editor.
use crate::{authz::Privilege, error::Failure, settings};
use serde_json::{Value, json};
use tokio_postgres::Transaction;

pub(crate) const EDITOR: &str = "editor";
pub(crate) const VIEWER: &str = "viewer";

pub(crate) fn valid_seat(seat: &str) -> bool { seat == EDITOR || seat == VIEWER }

/// SAM_MAX_EDITORS as a whole number of 0 or more.
pub(crate) fn parse_limit(text: &str) -> Result<i64, String> {
    text.trim().parse::<u32>().map(i64::from)
.map_err(|_| format!("SAM_MAX_EDITORS must be a whole number of 0 or more, not {text:?}."))
}

/// SAM_SEAT_EXEMPT: account names separated by commas, compared ignoring letter case.
pub(crate) fn parse_exempt(text: &str) -> Vec<String> {
    let mut names: Vec<String> = text.split(',').map(|name| name.trim().to_lowercase()).filter(|name| !name.is_empty()).collect();
    names.sort();
    names.dedup();
    names
}

// Tests set the limit and the exempt names for one test only (a task-local value), because the process environment is
// shared by tests that run side by side.
#[cfg(test)]
tokio::task_local! { pub(crate) static TEST_SEATS: (Option<i64>, Vec<String>); }
#[cfg(test)]
fn test_override() -> Option<(Option<i64>, Vec<String>)> { TEST_SEATS.try_with(|value| value.clone()).ok() }
#[cfg(not(test))]
fn test_override() -> Option<(Option<i64>, Vec<String>)> { None }

/// The limit now in force: `None` when SAM_MAX_EDITORS is not set.
pub(crate) fn limit() -> Result<Option<i64>, Failure> {
    if let Some((limit, _)) = test_override() { return Ok(limit); }
    settings::var("SAM_MAX_EDITORS").map(|text| parse_limit(&text).map_err(Failure::Invalid)).transpose()
}

/// The names SAM_SEAT_EXEMPT lists, in lower case.
pub(crate) fn exempt() -> Vec<String> {
    if let Some((_, names)) = test_override() { return names; }
    settings::var("SAM_SEAT_EXEMPT").map(|text| parse_exempt(&text)).unwrap_or_default()
}

/// A plain-words problem with the seat settings, for `sam-server check-settings`; `None` when they are fine.
pub(crate) fn settings_problem() -> Option<String> {
    settings::var("SAM_MAX_EDITORS").and_then(|text| parse_limit(&text).err())
}

/// The account's seat. An account with no row is an editor.
pub(crate) async fn seat_of(tx: &Transaction<'_>, id: &str) -> Result<String, Failure> {
    Ok(tx.query_opt("SELECT seat FROM sam_account_seats WHERE account_id = $1", &[&id]).await?
.map_or_else(|| EDITOR.to_string(), |row| row.get(0)))
}

/// Writes the seat (a row for every account that has been given one on purpose).
pub(crate) async fn save_seat(tx: &Transaction<'_>, id: &str, seat: &str) -> Result<(), Failure> {
    tx.execute(
        "INSERT INTO sam_account_seats (account_id, seat) VALUES ($1, $2)
         ON CONFLICT (account_id) DO UPDATE SET seat = excluded.seat", &[&id, &seat]).await?;
    Ok(())
}

/// Enabled, current editor-seat accounts that count toward the limit, not counting `except` (the account being decided).
pub(crate) async fn counted_editors(tx: &Transaction<'_>, except: &str) -> Result<i64, Failure> {
    let exempt = exempt();
    Ok(tx.query_one(
        "SELECT count(*) FROM sam_accounts a
         WHERE NOT a.disabled AND a.deleted_at IS NULL AND lower(a.account_id) <> lower($1)
           AND COALESCE((SELECT s.seat FROM sam_account_seats s WHERE s.account_id = a.account_id), 'editor') = 'editor'
           AND NOT (lower(a.account_id) = ANY($2))", &[&except, &exempt]).await?.get(0))
}

/// Refuses when making `id` an enabled editor would pass SAM_MAX_EDITORS. The caller holds the account lock, so the
/// count cannot change before it writes. An exempt account is never refused.
pub(crate) async fn require_room(tx: &Transaction<'_>, id: &str) -> Result<(), Failure> {
    let Some(limit) = limit()? else { return Ok(()) };
    if exempt().contains(&id.to_lowercase()) { return Ok(()); }
    let used = counted_editors(tx, id).await?;
    if used + 1 > limit {
        return Err(Failure::SeatLimit(format!(
            "This server allows {limit} editor account(s) and {used} are in use. Give the account a viewer seat, disable an editor, or raise SAM_MAX_EDITORS.")));
    }
    Ok(())
}

/// The editor count against the limit, for the administrator.
pub(crate) async fn summary(tx: &Transaction<'_>) -> Result<Value, Failure> {
    let limit = limit()?;
    let exempt = exempt();
    let used = counted_editors(tx, "").await?;
    let viewers: i64 = tx.query_one(
        "SELECT count(*) FROM sam_accounts a JOIN sam_account_seats s USING (account_id)
         WHERE NOT a.disabled AND a.deleted_at IS NULL AND s.seat = 'viewer'
           AND NOT EXISTS (SELECT 1 FROM sam_guests g WHERE g.account_id = a.account_id)", &[]).await?.get(0);
    Ok(json!({
        "editors_used": used,
        "editor_limit": limit,
        "editors_free": limit.map(|limit| (limit - used).max(0)),
        "viewers": viewers,
        "exempt": exempt,
    }))
}

/// True when a profile (by privilege ids) lets its holder change anything: any privilege other than view.
pub(crate) fn allows_writing(privilege_ids: &[String]) -> bool {
    privilege_ids.iter().any(|id| Privilege::parse(id).is_some_and(|privilege| privilege != Privilege::View))
}

/// True when the named profile allows writing; a profile that does not exist allows nothing (another check names it).
pub(crate) async fn profile_allows_writing(tx: &Transaction<'_>, profile: &str) -> Result<bool, Failure> {
    Ok(tx.query_opt("SELECT privileges FROM sam_security_profiles WHERE profile_name = $1", &[&profile]).await?
.is_some_and(|row| allows_writing(&row.get::<_, Vec<String>>(0))))
}

fn viewer_refusal(id: &str, what: &str) -> Failure {
    Failure::ViewerSeat(format!("Account {id} has a viewer seat. {what} Give it an editor seat first."))
}

/// A viewer-seat account may hold only profiles that change nothing.
pub(crate) async fn require_profile_fits(tx: &Transaction<'_>, id: &str, profile: &str) -> Result<(), Failure> {
    if seat_of(tx, id).await? == VIEWER && profile_allows_writing(tx, profile).await? {
        return Err(viewer_refusal(id, &format!("The profile {profile} allows changing data, and a viewer seat can only hold read-only profiles.")));
    }
    Ok(())
}

/// A viewer-seat account is never an administrator.
pub(crate) async fn require_admin_allowed(tx: &Transaction<'_>, id: &str) -> Result<(), Failure> {
    if seat_of(tx, id).await? == VIEWER {
        return Err(viewer_refusal(id, "A viewer seat cannot be a SAM administrator."));
    }
    Ok(())
}

/// Before an account moves to a viewer seat: it must not be an administrator and must hold only read-only profiles. What it has
/// from a place in the organization becomes read-only with it (organization.rs).
pub(crate) async fn require_can_become_viewer(tx: &Transaction<'_>, id: &str) -> Result<(), Failure> {
    if tx.query_opt("SELECT 1 FROM sam_admins WHERE account_id = $1", &[&id]).await?.is_some() {
        return Err(Failure::ViewerSeat(format!("Account {id} is a SAM administrator. Remove the administrator role before giving it a viewer seat.")));
    }
    let rows = tx.query(
        "SELECT m.project_id, m.profile, p.privileges FROM sam_project_memberships m
         JOIN sam_security_profiles p ON p.profile_name = m.profile
         WHERE m.account_id = $1 AND (m.granted_by_obs IS NULL OR m.granted_by_obs <> '' AND m.profile <> ALL($2)) ORDER BY m.project_id COLLATE \"C\"", &[&id, &crate::organization::profiles()]).await?;
    let writing: Vec<String> = rows.iter()
.filter(|row| allows_writing(&row.get::<_, Vec<String>>(2)))
.map(|row| format!("{} ({})", row.get::<_, String>(0), row.get::<_, String>(1))).collect();
    if !writing.is_empty() {
        return Err(Failure::ViewerSeat(format!(
            "Account {id} can change data on {}. Change those project roles to a read-only profile before giving it a viewer seat.", writing.join(", "))));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seat_editor_limit_is_a_whole_number_of_zero_or_more() {
        assert_eq!(parse_limit("0"), Ok(0));
        assert_eq!(parse_limit(" 25 "), Ok(25));
        for bad in ["", "-1", "2.5", "many", "1,2"] { assert!(parse_limit(bad).is_err(), "{bad:?}"); }
    }

    #[test]
    fn seat_exempt_names_are_split_trimmed_and_compared_ignoring_case() {
        assert_eq!(parse_exempt(" Ops ,, alice,OPS "), vec!["alice".to_string(), "ops".to_string()]);
        assert!(parse_exempt("").is_empty());
    }

    #[test]
    fn seat_only_view_is_read_only() {
        assert!(!allows_writing(&["view".to_string()]));
        assert!(!allows_writing(&["view".to_string(), "see_costs".to_string()]));
        assert!(allows_writing(&["view".to_string(), "edit_layouts".to_string()]));
        assert!(allows_writing(&["view".to_string(), "schedule".to_string()]));
    }
}
