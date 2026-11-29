//! Explicit global definitions and reviewed project projections in a local workspace.
use super::*;
use sam_domain::schedule::Calendar;
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct GlobalCalendar {
    pub revision: i64,
    pub calendar: Option<Calendar>,
    pub bindings: BTreeMap<String, String>,
}

fn exists(c: &Connection) -> Result<bool, String> {
    c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='global_calendar_heads')", [], |r| r.get(0)).map_err(error)
}
fn decode_global(revision: i64, payload: String, digest: String) -> Result<GlobalCalendar, String> {
    integrity(&payload, &digest)?;
    let mut value: serde_json::Value = sam_domain::strict_json::parse(payload.as_bytes())?;
    let calendar = serde_json::from_value(value.get_mut("calendar").ok_or("Invalid global calendar")?.take()).map_err(error)?;
    let bindings = serde_json::from_value(value.get_mut("bindings").ok_or("Invalid global calendar bindings")?.take()).map_err(error)?;
    Ok(GlobalCalendar { revision, calendar, bindings })
}
fn load(c: &Connection, id: &str) -> Result<Option<GlobalCalendar>, String> {
    if !exists(c)? { return Ok(None); }
    let row = c.query_row("SELECT revision,payload,sha256 FROM global_calendar_heads WHERE id=?1", [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().map_err(error)?;
    row.map(|(revision,payload,digest)| decode_global(revision,payload,digest)).transpose()
}
fn all(c: &Connection) -> Result<Vec<(String, GlobalCalendar)>, String> {
    if !exists(c)? { return Ok(vec![]); }
    let mut stmt = c.prepare("SELECT id,revision,payload,sha256 FROM global_calendar_heads ORDER BY id").map_err(error)?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_,String>(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).map_err(error)?;
    rows.map(|row| { let (id,revision,payload,digest)=row.map_err(error)?; Ok((id,decode_global(revision,payload,digest)?)) }).collect()
}

pub(super) fn validate_bindings(c: &Connection, state: &ProjectState) -> Result<(), String> {
    let project = &state.document.input.project.id;
    for (id, global) in all(c)? {
        if let Some(local_id) = global.bindings.get(project) {
            let mut expected = global.calendar.ok_or("Deleted global calendar retains bindings")?;
            expected.id = local_id.clone();
            let actual = state.document.input.calendar_by_id(local_id).ok_or("Bound global calendar cannot be deleted")?;
            if serde_json::to_value(actual).map_err(error)? != serde_json::to_value(expected).map_err(error)? {
                return Err(format!("Calendar {local_id} is bound to global calendar {id}; use a reviewed global change or explicitly release its binding"));
            }
        }
    }
    Ok(())
}

/// Global calendars whose bindings name this project.
pub(super) fn bound_calendars(c: &Connection, project: &str) -> Result<Vec<String>, String> {
    Ok(all(c)?.into_iter().filter(|(_, g)| g.bindings.contains_key(project)).map(|(id, _)| id).collect())
}

/// Release every binding of a project that is being deleted, as a new revision of each affected global calendar.
pub(super) fn release_project(tx: &Transaction<'_>, project: &str) -> Result<usize, String> {
    let mut released = 0;
    for (id, global) in all(tx)? {
        if !global.bindings.contains_key(project) { continue; }
        let mut bindings = global.bindings;
        bindings.remove(project);
        let revision = global.revision.checked_add(1).ok_or("Global calendar revisions exhausted")?;
        let payload = serde_json::to_string(&serde_json::json!({"calendar":global.calendar,"bindings":bindings})).map_err(error)?;
        let digest = sha256(payload.as_bytes());
        tx.execute("INSERT INTO global_calendar_revisions VALUES(?1,?2,?3,?4)", params![id,revision,payload,digest]).map_err(error)?;
        tx.execute("UPDATE global_calendar_heads SET revision=?2,payload=?3,sha256=?4 WHERE id=?1", params![id,revision,payload,digest]).map_err(error)?;
        released += 1;
    }
    Ok(released)
}

/// A new Project ID: every binding of the project follows it, as a new revision of each affected global
/// calendar, inside the rename's transaction.
pub(super) fn rename_project(tx: &Transaction<'_>, old: &str, new: &str) -> Result<usize, String> {
    let mut moved = 0;
    for (id, global) in all(tx)? {
        let Some(local) = global.bindings.get(old).cloned() else { continue };
        let mut bindings = global.bindings;
        bindings.remove(old);
        if bindings.insert(new.to_owned(), local).is_some() {
            return Err(format!("Global calendar {id} already binds a project {new}. Nothing was changed."));
        }
        let revision = global.revision.checked_add(1).ok_or("Global calendar revisions exhausted")?;
        let payload = serde_json::to_string(&serde_json::json!({"calendar":global.calendar,"bindings":bindings})).map_err(error)?;
        let digest = sha256(payload.as_bytes());
        tx.execute("INSERT INTO global_calendar_revisions VALUES(?1,?2,?3,?4)", params![id,revision,payload,digest]).map_err(error)?;
        tx.execute("UPDATE global_calendar_heads SET revision=?2,payload=?3,sha256=?4 WHERE id=?1", params![id,revision,payload,digest]).map_err(error)?;
        moved += 1;
    }
    Ok(moved)
}

impl Workspace {
    pub fn global_calendar(&self, id: &str) -> Result<Option<GlobalCalendar>, String> { load(&self.connection,id) }
    pub fn global_calendars(&self) -> Result<Vec<(String,GlobalCalendar)>, String> { all(&self.connection) }

    /// Catalog and all changed projections publish atomically. Even unchanged and
    /// released members must have their heads checked under the same writer lock.
    pub fn save_global_calendar<'a>(&mut self, id: &str, expected: i64,
        calendar: Option<&Calendar>, bindings: &BTreeMap<String,String>,
        members: impl IntoIterator<Item=(i64,&'a ProjectState,bool)>,
) -> Result<(i64, Vec<i64>), String> {
        self.save_global_calendar_pinned(id, expected, calendar, bindings, members, None)
    }

    pub fn save_global_calendar_pinned<'a>(&mut self, id: &str, expected: i64,
        calendar: Option<&Calendar>, bindings: &BTreeMap<String,String>,
        members: impl IntoIterator<Item=(i64,&'a ProjectState,bool)>,
        source: Option<(&str, i64)>,
) -> Result<(i64, Vec<i64>), String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        if let Some((project, revision)) = source {
            Self::require_revision(&tx, revision, project)?;
        }
        let current = load(&tx,id)?;
        if expected < 0 || current.as_ref().map_or(0, |c| c.revision) != expected { return Err("Global calendar revision conflict".into()); }
        if id.trim().is_empty() || calendar.is_some_and(|c| c.id != id) || (calendar.is_none() && !bindings.is_empty()) {
            return Err("Invalid global calendar identity or deletion bindings".into());
        }
        if calendar.is_none() && current.is_none() { return Err("Unknown global calendar".into()); }
        for (other, record) in all(&tx)? {
            if other != id && bindings.iter().any(|(p,c)| record.bindings.get(p)==Some(c)) {
                return Err("A local calendar cannot bind to two global definitions".into());
            }
        }
        let members: Vec<_> = members.into_iter().collect();
        let mut required: std::collections::BTreeSet<_> = bindings.keys().map(String::as_str).collect();
        if let Some(old)=&current { required.extend(old.bindings.keys().map(String::as_str)); }
        let actual: std::collections::BTreeSet<_> = members.iter().map(|(_,s,_)|s.document.input.project.id.as_str()).collect();
        if actual!=required || actual.len()!=members.len() { return Err("Global calendar review must include every existing and proposed binding exactly once".into()); }
        for (revision,state,_) in &members { Self::require_revision(&tx,*revision,&state.document.input.project.id)?; }
        let payload = serde_json::to_string(&serde_json::json!({"calendar":calendar,"bindings":bindings})).map_err(error)?;
        if payload.len() > MAX_PAYLOAD { return Err("Global calendar exceeds the workspace payload limit".into()); }
        let unchanged = current.as_ref().is_some_and(|c| serde_json::json!({"calendar":c.calendar,"bindings":c.bindings})==serde_json::json!({"calendar":calendar,"bindings":bindings}));
        let revision = if unchanged { expected } else { expected.checked_add(1).ok_or("Global calendar revisions exhausted")? };
        if !unchanged {
            // Older clients cannot enforce bindings and must refuse this workspace.
            Self::ensure_schema_in(&tx, GLOBAL_CALENDAR_SCHEMA)?;
            let digest=sha256(payload.as_bytes());
            tx.execute("INSERT INTO global_calendar_revisions VALUES(?1,?2,?3,?4)",params![id,revision,payload,digest]).map_err(error)?;
            tx.execute("INSERT INTO global_calendar_heads VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET revision=excluded.revision,payload=excluded.payload,sha256=excluded.sha256",params![id,revision,payload,digest]).map_err(error)?;
        }
        let mut revisions=Vec::new();
        for (expected,state,changed) in members {
            validate_bindings(&tx,state)?;
            revisions.push(if changed { Self::save_in_transaction(&tx,expected,state)? } else { expected });
        }
        tx.commit().map_err(error)?;
        Ok((revision,revisions))
    }
}
