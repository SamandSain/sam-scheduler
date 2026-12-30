//! type a new unique ID").
//!
//! The workspace keys a project by its ID: its head and history rows, its check-schedule settings, its lock, its
//! check-out generation, its creation record, the baseline archive's owner, the EPS placement, the portfolios, the
//! global-calendar bindings and the timesheet lines. The rename moves every one of them in one immediate transaction
//! with foreign keys checked at its commit, saves the renamed head as the next revision under the new key and saves
//! the other projects the caller carried (sam_commands project_rename). A failure at any point rolls the whole
//! transaction back, so the old state stays exactly as it was.
//!
//! History stays byte for byte: each earlier revision keeps the payload and digest it was saved with, which names the
//! ID it had then. `project_id_changes` records it: a row (project, R, former) says the revisions of the project
//! numbered below R were saved as `former` (or as an older ID named by an earlier row). Reading a revision checks its
//! payload against exactly that ID (`identity_at`), so no assertion is relaxed. The table is created on the first
//! rename, so older workspaces open unchanged.
use super::{Workspace, calendars, eps, error, locks, portfolios, timesheet_approvals};
#[cfg(feature = "fault-injection")]
use super::fault;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use sam_domain::{sha256, workspace::ProjectState};
use std::collections::BTreeMap;

const LEDGER: &str = "CREATE TABLE IF NOT EXISTS project_id_changes (
    project_id TEXT NOT NULL REFERENCES projects(project_id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK (revision > 1),
    former_id TEXT NOT NULL CHECK (former_id <> ''),
    PRIMARY KEY (project_id, revision)
) STRICT;";

/// The project tables keyed by the Project ID, each with its key column. `projects` is re-keyed first.
const KEYED: &[(&str, &str)] = &[
    ("projects", "project_id"),
    ("revisions", "project_id"),
    ("revision_xer_sources", "project_id"),
    ("check_schedule_settings", "project_id"),
    ("project_locks", "project_id"),
    ("checkout_generations", "project_id"),
    ("local_project_creation", "project_id"),
    ("project_id_changes", "project_id"),
    ("baseline_conversions", "owner_id"),
];

fn table_exists(connection: &Connection, table: &str) -> Result<bool, String> {
    connection
.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)", [table], |row| row.get(0))
.map_err(error)
}

/// The Project ID revision `revision` of `project` was saved under: its current ID, or the ID it had before a
/// later rename.
pub(super) fn identity_at(connection: &Connection, project: &str, revision: i64) -> Result<String, String> {
    if !table_exists(connection, "project_id_changes")? {
        return Ok(project.to_owned());
    }
    let former: Option<String> = connection
.query_row(
            "SELECT former_id FROM project_id_changes WHERE project_id=?1 AND revision>?2 ORDER BY revision LIMIT 1",
            params![project, revision],
            |row| row.get(0),
)
.optional()
.map_err(error)?;
    Ok(former.unwrap_or_else(|| project.to_owned()))
}

/// Update live project references only. Keep names, source archives, captured snapshots
/// and the complete previous calculation in the historical revision.
fn carry_upgrade(state: &mut ProjectState, old: &str, new: &str, own: bool) -> Result<bool, String> {
    use sam_exchange::source_names;
    let doc = &mut state.document;
    let mut changed = own;
    if own {
        let mut fields = serde_json::to_value(&*doc).map_err(error)?;
        source_names::carry_project_subjects(&mut fields, old, new);
        *doc = serde_json::from_value(fields).map_err(error)?;
        source_names::carry_working_project(doc, new)?;
        doc.input.project.id = new.to_owned();
        if doc.settings.default_project == old {
            doc.settings.default_project = new.to_owned();
        }
    } else if doc.source_xer.is_some() || doc.original_source_xer.is_some() {
        changed |= source_names::carry_source_project_id(doc, old, new, None)?;
    }
    for link in &mut doc.interproject_relationships {
        if link.predecessor.project == old || link.successor.project == old {
            link.rekey_project(old, new);
            changed = true;
        }
    }
    changed |= source_names::carry_leveling_options(state, old, new);
    changed |= source_names::carry_baselines(state, old, new, own)? > 0;
    // Group results can name a peer even when no link remains in this document.
    let names_old = |calc: &sam_domain::workspace::CalculatedSchedule| {
        calc.open_project_finishes_v1.as_ref().is_some_and(|map| map.contains_key(old))
            || calc.linked_schedule_v1.as_ref().is_some_and(|group| group.peers.iter().any(|p| p.input.project.id == old))
            || calc.closed_links_v1.iter().flatten().any(|link| {
                link.relationship.predecessor.project == old || link.relationship.successor.project == old
            })
    };
    if changed || state.calculation.as_ref().is_some_and(names_old)
        || state.prior_options_schedule_v1.as_ref().is_some_and(|prior| names_old(&prior.calculation))
    {
        state.calculation = None;
        state.prior_options_schedule_v1 = None;
        state.accepted_leveling = None;
        return Ok(true);
    }
    Ok(false)
}

/// A reviewed new Project ID, with everything the caller carried.
pub struct ProjectRename<'a> {
    /// The ID the project is stored under now.
    pub old_id: &'a str,
    /// The project's head revision the rename was made from.
    pub expected_revision: i64,
    /// The renamed project; its document names the new ID.
    pub state: &'a ProjectState,
    /// Other projects saved again with their references carried, each with the head revision it was read at.
    pub peers: Vec<(i64, &'a ProjectState)>,
    /// Every other active project and its head revision when the carry was planned. The commit refuses if the set
    /// or any revision moved, so the carry covers every project as it is stored.
    pub others: BTreeMap<String, i64>,
}

/// What the Review shows of the workspace records that follow.
#[derive(Clone, Debug, Default)]
pub struct RenameFacts {
    pub eps_node: Option<String>,
    pub portfolios: Vec<String>,
    pub calendar_bindings: Vec<String>,
    pub timesheet_lines: usize,
    pub exclusive_holder: Option<String>,
    pub revisions: usize,
}

impl Workspace {
    /// Every stored project ID, including projects archived as baselines (their IDs stay taken).
    pub fn project_ids_with_retired(&self) -> Result<Vec<String>, String> {
        let mut q = self.connection.prepare("SELECT project_id FROM projects ORDER BY project_id").map_err(error)?;
        q.query_map([], |row| row.get(0)).map_err(error)?.collect::<Result<Vec<_>, _>>().map_err(error)
    }

    /// The workspace records naming `project`, for the Review of a new Project ID.
    pub fn project_rename_facts(&self, project: &str) -> Result<RenameFacts, String> {
        let tx = self.connection.unchecked_transaction().map_err(error)?;
        let directory = eps::read(&tx)?;
        let portfolios = self.portfolios()?;
        let book = timesheet_approvals::read(&tx)?;
        let lock = locks::read(&tx, project)?;
        let facts = RenameFacts {
            eps_node: directory.placements.get(project).map(|node| match directory.nodes.get(node) {
                Some(n) => format!("{} ({node})", n.name),
                None => node.clone(),
            }),
            portfolios: portfolios.portfolios.values().filter(|p| p.projects.contains(project)).map(|p| format!("{} ({})", p.name, p.id)).collect(),
            calendar_bindings: calendars::bound_calendars(&tx, project)?,
            timesheet_lines: book.timesheets.iter().map(|t| {
                t.lines.iter().filter(|line| line.project.as_deref() == Some(project)).count()
                    + usize::from(t.project_managers.contains_key(project))
            }).sum(),
            exclusive_holder: lock.filter(|l| l.kind == locks::LockKind::Exclusive).map(|l| l.holder),
            revisions: tx.query_row("SELECT count(*) FROM revisions WHERE project_id=?1", [project], |row| row.get::<_, i64>(0)).map_err(error)? as usize,
        };
        tx.commit().map_err(error)?;
        Ok(facts)
    }

    /// Re-key the project to its new ID and save it and the carried projects, in one transaction or not at all.
    pub fn commit_project_rename(&mut self, rename: &ProjectRename<'_>) -> Result<i64, String> {
        let old = rename.old_id;
        let new = rename.state.document.input.project.id.as_str();
        if old == new {
            return Err("The new Project ID is the project's current ID. Nothing was changed.".into());
        }
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let revision = Self::rename_in_transaction(&tx, rename)?;
        let committed = Self::finish_commit(tx);
        if let Err(cause) = committed {
            return Err(self.rename_outcome(rename, revision, cause.trim_end_matches('.')));
        }
        Ok(revision)
    }

    fn rename_in_transaction(tx: &Transaction<'_>, rename: &ProjectRename<'_>) -> Result<i64, String> {
        let (old, expected) = (rename.old_id, rename.expected_revision);
        let new = rename.state.document.input.project.id.as_str();
        sam_domain::workspace::check_new_project_id(new)?;
        Self::require_active_project(tx, old)?;
        // The project is still where the rename was made from.
        Self::require_revision(tx, expected, old)?;
        // A Project ID names one project, ignoring letter case (archived projects keep theirs).
        let wanted = new.to_lowercase();
        {
            let mut ids = tx.prepare("SELECT project_id FROM projects").map_err(error)?;
            for id in ids.query_map([], |row| row.get::<_, String>(0)).map_err(error)? {
                let id = id.map_err(error)?;
                if id != old && id.to_lowercase() == wanted {
                    return Err(format!("Project ID {new} is already used by project {id}: a Project ID names one project, ignoring letter case. Nothing was changed."));
                }
            }
        }
        // The standard behaviour "Exclusive": another user's exclusive access, or a check-out, blocks the change.
        locks::require_writable_in(tx, old)?;
        // Every other project is still as the carry read it.
        let mut stored = BTreeMap::new();
        {
            let mut heads = tx.prepare("SELECT project_id, revision FROM projects WHERE project_id<>?1").map_err(error)?;
            for row in heads.query_map([old], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))).map_err(error)? {
                let (id, revision) = row.map_err(error)?;
                if Self::project_is_baseline(tx, &id)? {
                    continue;
                }
                stored.insert(id, revision);
            }
        }
        if stored != rename.others {
            return Err("Another project changed since the Preview of the new Project ID. Review it again. Nothing was changed.".into());
        }
        for (revision, peer) in &rename.peers {
            let id = &peer.document.input.project.id;
            if stored.get(id) != Some(revision) {
                return Err(format!("Project {id} changed since the Preview of the new Project ID. Review it again. Nothing was changed."));
            }
            locks::require_writable_in(tx, id).map_err(|refusal| format!("Project {id} names {old} and cannot follow: {refusal}"))?;
        }
        let revision = Self::rekey(tx, old, new, expected)?;
        // The renamed head, as the next revision under the new key (the save's own checks and locks apply).
        let saved = Self::save_in_transaction(tx, expected, rename.state)?;
        if saved != revision {
            return Err("The renamed project was not saved as the next revision. Nothing was changed.".into());
        }
        for (expected, peer) in &rename.peers {
            Self::save_in_transaction(tx, *expected, peer).map_err(|e| format!("Project {}: {e}", peer.document.input.project.id))?;
        }
        fault_point!("sqlite:rename-before-check")?;
        // Nothing may still name the old key. Every foreign key is checked when the transaction commits; a row that
        // would point at a missing project fails that commit, which leaves the old state exactly as it was.
        for (table, column) in KEYED {
            if table_exists(tx, table)? {
                let left: i64 = tx.query_row(&format!("SELECT count(*) FROM {table} WHERE {column}=?1"), [old], |row| row.get(0)).map_err(error)?;
                if left != 0 {
                    return Err(format!("{left} {table} row(s) still name {old}. Nothing was changed."));
                }
            }
        }
        Ok(revision)
    }

    fn rekey(tx: &Transaction<'_>, old: &str, new: &str, expected: i64) -> Result<i64, String> {
        // Foreign keys are checked when the transaction commits, so the key and every row naming it move together.
        tx.execute_batch("PRAGMA defer_foreign_keys = ON;").map_err(error)?;
        tx.execute_batch(LEDGER).map_err(error)?;
        for (table, column) in KEYED {
            if table_exists(tx, table)? {
                tx.execute(&format!("UPDATE {table} SET {column}=?2 WHERE {column}=?1"), params![old, new]).map_err(error)?;
            }
        }
        let revision = expected.checked_add(1).ok_or("Revision limit reached")?;
        tx.execute("INSERT INTO project_id_changes(project_id, revision, former_id) VALUES (?1, ?2, ?3)", params![new, revision, old])
.map_err(error)?;
        fault_point!("sqlite:rename-after-rekey")?;
        Self::carry_workspace_records(tx, old, new)?;
        Ok(revision)
    }

    /// Only writable opens upgrade. Re-read the IDs under the writer lock so concurrent opens
    /// cannot both rename the same project. An archived baseline keeps its original source ID.
    pub(super) fn repair_project_ids(&mut self) -> Result<(), String> {
        use sam_domain::workspace::repaired_project_id;
        if !self.project_ids_with_retired()?.iter().any(|id| sam_domain::workspace::has_folder_step(id)) {
            return Ok(());
        }
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let mut ids = {
            let mut q = tx.prepare("SELECT project_id FROM projects ORDER BY project_id").map_err(error)?;
            q.query_map([], |row| row.get::<_, String>(0)).map_err(error)?.collect::<Result<Vec<_>, _>>().map_err(error)?
        };
        let mut taken = ids.iter().map(|id| id.to_lowercase()).collect();
        let mut messages = Vec::new();
        for index in 0..ids.len() {
            let old = &ids[index];
            let Some(new) = repaired_project_id(old, &taken) else { continue };
            if Self::project_is_baseline(&tx, old)? {
                continue;
            }
            let mut head = Self::load_head(&tx, old)?;
            carry_upgrade(&mut head.state, old, &new, true)?;
            Self::rekey(&tx, old, &new, head.revision)?;
            let next = Self::store_revision(&tx, head.revision, &head.state, None)?;
            for peer in &ids {
                if peer == old || Self::project_is_baseline(&tx, peer)? {
                    continue;
                }
                let mut record = Self::load_head(&tx, peer)?;
                if carry_upgrade(&mut record.state, old, &new, false)? {
                    Self::store_revision(&tx, record.revision, &record.state, None)?;
                }
            }
            messages.push(format!("SAM upgraded Project ID {} to {} at revision {next}. Earlier revisions are in history.",
                sam_domain::safe_files::quoted(old), sam_domain::safe_files::quoted(&new)));
            taken.insert(new.to_lowercase());
            ids[index] = new;
        }
        tx.commit().map_err(error)?;
        for message in messages {
            eprintln!("{message}");
        }
        Ok(())
    }

    /// The EPS placement, portfolios, global-calendar bindings and timesheets name the project by its ID.
    fn carry_workspace_records(tx: &Transaction<'_>, old: &str, new: &str) -> Result<(), String> {
        let mut directory = eps::read(tx)?;
        if let Some(node) = directory.placements.remove(old) {
            directory.placements.insert(new.to_owned(), node);
            directory.revision = directory.revision.checked_add(1).ok_or("EPS revisions exhausted")?;
            directory.validate()?;
            write_row(tx, "eps_directory", &directory)?;
        }
        let mut portfolios = portfolios::read(tx)?;
        let mut moved = false;
        for portfolio in portfolios.portfolios.values_mut() {
            if portfolio.projects.remove(old) {
                portfolio.projects.insert(new.to_owned());
                moved = true;
            }
        }
        if moved {
            portfolios.revision = portfolios.revision.checked_add(1).ok_or("Portfolio revisions exhausted")?;
            portfolios.validate()?;
            write_row(tx, "project_portfolios", &portfolios)?;
        }
        calendars::rename_project(tx, old, new)?;
        super::records::follow_project(tx, old, new)?;
        let mut book = timesheet_approvals::read(tx)?;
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
            book.revision = book.revision.checked_add(1).ok_or("Timesheet revisions exhausted")?;
            write_row(tx, "timesheet_approvals", &book)?;
        }
        Ok(())
    }

    /// One plain statement of what is stored when the commit step did not report success.
    fn rename_outcome(&self, rename: &ProjectRename<'_>, revision: i64, cause: &str) -> String {
        let (old, new) = (rename.old_id, rename.state.document.input.project.id.as_str());
        let head = |id: &str| -> Result<Option<(i64, String)>, rusqlite::Error> {
            self.connection.query_row("SELECT revision, sha256 FROM projects WHERE project_id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()
        };
        let wanted = serde_json::to_string(rename.state).map(|payload| sha256(payload.as_bytes())).unwrap_or_default();
        match (head(old), head(new)) {
            (Ok(None), Ok(Some((head, digest)))) if head == revision && digest == wanted => format!(
                "The new Project ID is stored: project {old} is now {new}, revision {revision}, but the save's confirmation failed ({cause}). Nothing more is needed; do not change the ID again."
),
            (Ok(Some((head, _))), Ok(None)) if head == rename.expected_revision => format!(
                "The new Project ID was not saved ({cause}). Nothing was changed: project {old} is still at revision {head}, exactly as before."
),
            _ => format!(
                "The new Project ID did not report success ({cause}). Open the workspace again and check projects {old} and {new} before trying again."
),
        }
    }
}

/// Replace a workspace record's one digest-checked row inside the caller's transaction.
fn write_row(tx: &Transaction<'_>, table: &str, value: &impl serde::Serialize) -> Result<(), String> {
    let payload = serde_json::to_string(value).map_err(error)?;
    if payload.len() > super::MAX_PAYLOAD {
        return Err(format!("The {table} record is too large."));
    }
    let digest = sha256(payload.as_bytes());
    tx.execute_batch(&format!(
        "CREATE TABLE IF NOT EXISTS {table} (only_row INTEGER PRIMARY KEY CHECK (only_row=1), payload TEXT NOT NULL, sha256 TEXT NOT NULL) STRICT;"
)).map_err(error)?;
    tx.execute(
        &format!("INSERT INTO {table}(only_row, payload, sha256) VALUES (1, ?1, ?2) ON CONFLICT(only_row) DO UPDATE SET payload=excluded.payload, sha256=excluded.sha256"),
        params![payload, digest],
).map_err(error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::locks::{LockKind, local_actor};
    use crate::tests::{path, sample};
    use sam_domain::{eps, portfolios};

    const OLD: &str = "SAMREF-001";

    fn renamed(state: &ProjectState, new: &str) -> ProjectState {
        let mut next = state.clone();
        next.document.input.project.id = new.to_owned();
        next.document.settings.default_project = new.to_owned();
        next
    }

    /// Every row of every table, as text: what "the old state exactly as it was" means.
    pub(crate) fn dump(file: &std::path::Path) -> Vec<String> {
        let c = Connection::open_with_flags(file, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let mut tables = c.prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name").unwrap();
        let tables: Vec<String> = tables.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        let mut out = Vec::new();
        for table in tables {
            let mut q = c.prepare(&format!("SELECT * FROM {table} ORDER BY 1, 2")).unwrap();
            let n = q.column_count();
            let rows = q.query_map([], |r| {
                (0..n).map(|i| r.get::<_, rusqlite::types::Value>(i).map(|v| format!("{v:?}"))).collect::<Result<Vec<_>, _>>()
            }).unwrap();
            for row in rows {
                out.push(format!("{table}: {}", row.unwrap().join(" | ")));
            }
        }
        out
    }

    /// A workspace holding OLD at revision 2, held exclusively by this process, with its Check Schedule settings, an
    /// EPS placement and a portfolio.
    fn workspace(label: &str) -> (std::path::PathBuf, Workspace, ProjectState) {
        let file = path(label);
        let mut ws = Workspace::create(&file).unwrap();
        let mut state = sample();
        assert_eq!(ws.save(0, &state).unwrap(), 1);
        state.document.name = "Reference, revised".into();
        assert_eq!(ws.save(1, &state).unwrap(), 2);
        let options = sam_domain::check_schedule::Settings::default();
        let approval = ws.preview_check_schedule_settings(OLD, 2, None, &options).unwrap();
        ws.commit_check_schedule_settings(OLD, 2, None, &options, &approval).unwrap();
        ws.apply_eps(eps::Change {
            expected_revision: 0,
            nodes: [("N1".to_owned(), eps::Node { name: "North".into(), parent_source_id: None })].into(),
            placements: [(OLD.to_owned(), "N1".to_owned())].into(),
            remove_nodes: Vec::new(), remove_placements: Vec::new(), order: None,
        }).unwrap();
        ws.apply_portfolios(&portfolios::Change {
            expected_revision: 0,
            upsert: vec![portfolios::Portfolio { id: "PF1".into(), name: "Mine".into(), owner: local_actor(), projects: [OLD.to_owned()].into(), ..Default::default() }],
            remove: Vec::new(),
        }).unwrap();
        ws.take_project_lock(OLD, LockKind::Exclusive, &local_actor()).unwrap();
        (file, ws, state)
    }

    fn rename<'a>(state: &'a ProjectState, expected: i64) -> ProjectRename<'a> {
        ProjectRename { old_id: OLD, expected_revision: expected, state, peers: Vec::new(), others: BTreeMap::new() }
    }

    #[test]
    fn opening_repairs_folder_steps_once_and_keeps_history_and_taken_ids() {
        let file = path("upgrade-folder-steps");
        let mut ws = Workspace::create(&file).unwrap();
        for id in ["..", "_..", "_..-2", r"A\.\B"] {
            ws.save(0, &renamed(&sample(), id)).unwrap();
        }
        drop(ws);
        assert!(Workspace::open_read_only(&file).unwrap().load("..").is_ok());
        for _ in 0..2 {
            let ws = Workspace::open(&file).unwrap();
            assert_eq!(ws.load("_..-3").unwrap().revision, 2);
            assert_eq!(ws.load_revision("_..-3", 1).unwrap().document.input.project.id, "..");
            assert_eq!(ws.load("_..").unwrap().revision, 1);
            assert_eq!(ws.load(r"A\_.\B").unwrap().revision, 2);
            assert!(ws.load("..").is_err());
        }
    }

    #[test]
    fn a_failed_upgrade_keeps_the_old_key_and_payload() {
        let file = path("upgrade-rollback");
        let mut ws = Workspace::create(&file).unwrap();
        ws.save(0, &renamed(&sample(), ".")).unwrap();
        ws.connection.execute_batch("CREATE TRIGGER fail_upgrade BEFORE INSERT ON revisions BEGIN SELECT RAISE(ABORT,'disk full'); END;").unwrap();
        drop(ws);
        assert!(Workspace::open(&file).is_err());
        let ws = Workspace::open_read_only(&file).unwrap();
        assert_eq!(ws.load(".").unwrap().revision, 1);
        assert!(ws.load("_.").is_err());
    }

    #[test]
    fn every_table_follows_and_the_history_keeps_its_bytes_and_its_identity_check() {
        let (_file, mut ws, state) = workspace("rename-every-table");
        let first = ws.revision_payload(OLD, 1).unwrap();
        let second = ws.revision_payload(OLD, 2).unwrap();
        let next = renamed(&state, "REF NEW/1");
        assert_eq!(ws.commit_project_rename(&rename(&next, 2)).unwrap(), 3);
        assert_eq!(ws.list().unwrap().into_iter().map(|p| p.id).collect::<Vec<_>>(), vec!["REF NEW/1".to_owned()]);
        assert_eq!(ws.history("REF NEW/1").unwrap(), vec![3, 2, 1]);
        assert!(ws.history(OLD).unwrap().is_empty());
        assert_eq!(ws.revision_payload("REF NEW/1", 1).unwrap(), first, "revision 1 byte for byte");
        assert_eq!(ws.revision_payload("REF NEW/1", 2).unwrap(), second, "revision 2 byte for byte");
        assert_eq!(ws.load_revision("REF NEW/1", 1).unwrap().document.input.project.id, OLD, "a revision reads as it was saved");
        assert_eq!(ws.load("REF NEW/1").unwrap().state.document.input.project.id, "REF NEW/1");
        assert_eq!(ws.project_lock("REF NEW/1").unwrap().unwrap().holder, local_actor(), "the holder's exclusive access follows");
        assert!(ws.project_lock(OLD).unwrap().is_none());
        assert!(ws.check_schedule_settings("REF NEW/1").unwrap().is_some());
        let directory = ws.eps_directory().unwrap();
        assert_eq!(directory.placements.get("REF NEW/1").map(String::as_str), Some("N1"));
        assert!(!directory.placements.contains_key(OLD));
        assert!(ws.portfolios().unwrap().portfolios["PF1"].projects.contains("REF NEW/1"));
        let status = ws.save_status("REF NEW/1", 2, None).unwrap();
        assert!(status.history_contiguous);
        // The identity check still holds: without the record of the ID it was saved under, revision 1 is refused.
        ws.connection.execute("DELETE FROM project_id_changes", []).unwrap();
        assert!(ws.load_revision("REF NEW/1", 1).unwrap_err().contains("identity"));
    }

    #[test]
    fn marks_and_submissions_follow_a_new_id_also_those_an_older_sam_left_behind() {
        use crate::records::{RecordDecision, RecordNew};
        let (_file, mut ws, state) = workspace("rename-records");
        let put = |ws: &Workspace, project: &str, kind: &str, name: &str, body: &str| {
            ws.record_change(project, kind, name, |_| Ok(RecordDecision::Put(RecordNew { revision: 1, updated_by: "planner".into(), updated_at: "2026-12-28".into(), body: body.into(), attachment: Some(b"XER".to_vec()) }))).unwrap();
        };
        put(&ws, OLD, "health-marks", "marks", &format!(r#"{{"version":1,"project":"{OLD}","marks":[]}}"#));
        put(&ws, OLD, "submission", "UP01", &format!(r#"{{"version":1,"project_id":"{OLD}"}}"#));
        put(&ws, "", "time-impact", "Crane", "{}");
        let next = renamed(&state, "NEW");
        ws.commit_project_rename(&rename(&next, 2)).unwrap();
        assert!(ws.record_read(OLD, "submission", "UP01").unwrap().is_none());
        let pack = ws.record_read("NEW", "submission", "UP01").unwrap().unwrap();
        assert!(pack.body.contains(r#""project_id":"NEW""#) && pack.attachment.as_deref() == Some(b"XER".as_slice()), "{}", pack.body);
        assert!(ws.record_read("NEW", "health-marks", "marks").unwrap().unwrap().body.contains(r#""project":"NEW""#));
        assert!(ws.record_read("", "time-impact", "Crane").unwrap().is_some(), "the workspace's own analyses stay where they are");
        assert_eq!(ws.former_project_ids("NEW").unwrap(), vec![OLD.to_owned()]);
        // As 0.5.3 left it: the project has its new ID and the record the old one. Fetched once.
        put(&ws, OLD, "submission", "UP02", &format!(r#"{{"version":1,"project_id":"{OLD}"}}"#));
        assert_eq!(ws.bring_records_of_renamed_projects().unwrap(), 1);
        assert!(ws.record_read("NEW", "submission", "UP02").unwrap().unwrap().body.contains("NEW"));
        assert_eq!(ws.bring_records_of_renamed_projects().unwrap(), 0);
    }

    #[test]
    fn renaming_back_names_each_revision_by_the_id_it_was_saved_under() {
        let (_file, mut ws, state) = workspace("rename-back");
        let away = renamed(&state, "AWAY");
        ws.commit_project_rename(&rename(&away, 2)).unwrap();
        let back = renamed(&away, OLD);
        let again = ProjectRename { old_id: "AWAY", expected_revision: 3, state: &back, peers: Vec::new(), others: BTreeMap::new() };
        assert_eq!(ws.commit_project_rename(&again).unwrap(), 4);
        let ids: Vec<String> = (1..=4).map(|r| ws.load_revision(OLD, r).unwrap().document.input.project.id).collect();
        assert_eq!(ids, vec![OLD, OLD, "AWAY", OLD]);
        assert_eq!(ws.history(OLD).unwrap(), vec![4, 3, 2, 1]);
    }

    #[test]
    fn a_failure_inside_the_transaction_leaves_every_row_as_it_was() {
        let (file, mut ws, state) = workspace("rename-atomic");
        ws.connection.execute_batch("CREATE TRIGGER fail_history BEFORE INSERT ON revisions BEGIN SELECT RAISE(ABORT,'injected disk-write failure'); END;").unwrap();
        let before = dump(&file);
        let next = renamed(&state, "NEVER");
        let refused = ws.commit_project_rename(&rename(&next, 2)).unwrap_err();
        assert!(refused.contains("injected disk-write failure"), "{refused}");
        assert_eq!(dump(&file), before, "the stored rows equal the rows before the rename");
        assert_eq!(ws.load(OLD).unwrap().revision, 2);
    }

    #[test]
    fn a_taken_id_another_holder_a_moved_project_or_a_stale_revision_changes_nothing() {
        let (file, mut ws, state) = workspace("rename-refusals");
        let mut other = sample();
        other.document.input.project.id = "ALPHA".into();
        other.document.settings.default_project = "ALPHA".into();
        ws.save(0, &other).unwrap();
        let before = dump(&file);
        let others: BTreeMap<String, i64> = [("ALPHA".to_owned(), 1)].into();
        let taken = renamed(&state, "alpha");
        let request = ProjectRename { old_id: OLD, expected_revision: 2, state: &taken, peers: Vec::new(), others: others.clone() };
        assert!(ws.commit_project_rename(&request).unwrap_err().contains("already used by project ALPHA"));
        let fresh = renamed(&state, "BETA");
        let moved = ProjectRename { old_id: OLD, expected_revision: 2, state: &fresh, peers: Vec::new(), others: BTreeMap::new() };
        assert!(ws.commit_project_rename(&moved).unwrap_err().contains("Another project changed"));
        let stale = ProjectRename { old_id: OLD, expected_revision: 1, state: &fresh, peers: Vec::new(), others: others.clone() };
        assert!(ws.commit_project_rename(&stale).unwrap_err().contains("conflict"));
        ws.release_project_lock(OLD, &local_actor(), false).unwrap();
        let holder = format!("{}-other-holder", local_actor());
        ws.take_project_lock(OLD, LockKind::Exclusive, &holder).unwrap();
        let held = ProjectRename { old_id: OLD, expected_revision: 2, state: &fresh, peers: Vec::new(), others };
        assert!(ws.commit_project_rename(&held).unwrap_err().contains("open exclusively"));
        ws.release_project_lock(OLD, &holder, false).unwrap();
        ws.take_project_lock(OLD, LockKind::Exclusive, &local_actor()).unwrap();
        assert_eq!(dump(&file), before, "nothing was written by any refused rename");
    }
}

/// Fault points of the rename (test-only build: `--features fault-injection`): a failure anywhere before the commit
/// leaves every row byte for byte as it was; a failure after it says the new ID is stored.
#[cfg(all(test, feature = "fault-injection"))]
mod fault_matrix {
    use super::*;
    use crate::fault::{Mode, arm, disarm};
    use crate::tests::{path, sample};

    #[test]
    fn a_rename_leaves_exactly_the_old_or_the_new_state() {
        for (point, lands) in [
            ("sqlite:rename-after-rekey", false),
            ("sqlite:before-write", false),
            ("sqlite:after-history-write", false),
            ("sqlite:rename-before-check", false),
            ("sqlite:before-commit", false),
            ("sqlite:after-commit", true),
        ] {
            let file = path(&format!("rename-fault-{}", point.replace(':', "-")));
            let mut ws = Workspace::create(&file).unwrap();
            let state = sample();
            ws.save(0, &state).unwrap();
            let before = super::tests::dump(&file);
            let mut next = state.clone();
            next.document.input.project.id = "FAULT NEW".into();
            next.document.settings.default_project = "FAULT NEW".into();
            arm(point, Mode::Error);
            let outcome = ws.commit_project_rename(&ProjectRename {
                old_id: "SAMREF-001", expected_revision: 1, state: &next, peers: Vec::new(), others: BTreeMap::new(),
            });
            disarm();
            let refused = outcome.unwrap_err();
            drop(ws);
            let fresh = Workspace::open(&file).unwrap();
            if lands {
                assert!(refused.starts_with("The new Project ID is stored"), "{point}: {refused}");
                assert_eq!(fresh.load("FAULT NEW").unwrap().revision, 2);
                assert!(fresh.load("SAMREF-001").is_err());
            } else {
                assert!(refused.contains("Injected fault") || refused.starts_with("The new Project ID was not saved"), "{point}: {refused}");
                assert_eq!(super::tests::dump(&file), before, "{point}: every row as it was");
                assert_eq!(fresh.load("SAMREF-001").unwrap().revision, 1);
            }
        }
    }
}
