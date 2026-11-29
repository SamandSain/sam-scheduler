//! The workspace's global layouts: one revisioned, digest-checked row, created on first save, so older
//! workspaces open with none. See sam_domain::global_layouts.
use super::{MAX_PAYLOAD, Workspace, error, integrity};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sam_domain::{global_layouts::GlobalLayouts, layouts::{ActivityLayouts, NamedFilter}, sha256, strict_json};
use std::collections::BTreeMap;

fn read(connection: &Connection) -> Result<GlobalLayouts, String> {
    let exists: bool = connection
.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='global_layouts')", [], |row| row.get(0))
.map_err(error)?;
    if !exists {
        return Ok(GlobalLayouts::default());
    }
    let stored: Option<(String, String)> = connection
.query_row("SELECT payload, sha256 FROM global_layouts WHERE only_row=1", [], |row| Ok((row.get(0)?, row.get(1)?)))
.optional()
.map_err(error)?;
    let (payload, digest) = stored.ok_or("The saved global layouts are missing.")?;
    integrity(&payload, &digest).map_err(|_| "The saved global layouts failed their integrity check.")?;
    let layouts: GlobalLayouts = strict_json::parse(payload.as_bytes())?;
    layouts.validate()?;
    Ok(layouts)
}

impl Workspace {
    /// The global layouts (revision 0 and none before the first save).
    pub fn global_layouts(&self) -> Result<GlobalLayouts, String> {
        read(&self.connection)
    }

    /// Save the whole set in one immediate transaction; refused if `expected_revision` is not the saved revision or
    /// the set is invalid. Returns the saved set at its new revision. The workspace's Global and User Defined filters
    /// stay as they are.
    pub fn save_global_layouts(&mut self, expected_revision: i64, layouts: &ActivityLayouts) -> Result<GlobalLayouts, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let current = read(&tx)?;
        if current.revision != expected_revision {
            return Err(format!("The global layouts changed since they were read (revision {} now, {expected_revision} read). Open the window again.", current.revision));
        }
        let next = GlobalLayouts { revision: current.revision + 1, layouts: layouts.clone(), ..current };
        write(&tx, &next)?;
        tx.commit().map_err(error)?;
        Ok(next)
    }

    /// Save the standard Global and User Defined filters in the same record, refused when
    /// `expected_revision` is not the saved revision. The layouts stay as they are.
    pub fn save_global_filters(
        &mut self,
        expected_revision: i64,
        filters: &BTreeMap<String, NamedFilter>,
        user_filters: &BTreeMap<String, NamedFilter>,
) -> Result<GlobalLayouts, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let current = read(&tx)?;
        if current.revision != expected_revision {
            return Err(format!("The global filters changed since they were read (revision {} now, {expected_revision} read). Open the window again.", current.revision));
        }
        let next = GlobalLayouts { revision: current.revision + 1, layouts: current.layouts, filters: filters.clone(), user_filters: user_filters.clone() };
        write(&tx, &next)?;
        tx.commit().map_err(error)?;
        Ok(next)
    }
}

/// Validate and write the one row, created on first save.
fn write(tx: &rusqlite::Transaction<'_>, next: &GlobalLayouts) -> Result<(), String> {
    next.validate()?;
    let payload = serde_json::to_string(next).map_err(error)?;
    if payload.len() > MAX_PAYLOAD {
        return Err("The global layouts are too large.".into());
    }
    let digest = sha256(payload.as_bytes());
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS global_layouts (
            only_row INTEGER PRIMARY KEY CHECK (only_row=1),
            payload TEXT NOT NULL,
            sha256 TEXT NOT NULL
) STRICT;",
)
.map_err(error)?;
    tx.execute(
        "INSERT INTO global_layouts(only_row, payload, sha256) VALUES (1, ?1, ?2)
         ON CONFLICT(only_row) DO UPDATE SET payload=excluded.payload, sha256=excluded.sha256",
        params![payload, digest],
)
.map_err(error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_domain::layouts::ActivityLayout;

    #[test]
    fn the_layouts_save_at_the_next_revision_and_a_stale_save_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("sam-global-layouts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut w = Workspace::create(&dir.join("w.db")).unwrap();
        assert_eq!(w.global_layouts().unwrap(), GlobalLayouts::default());
        let mut layout = ActivityLayout::default();
        layout.filter = "pour".into();
        let set = w.global_layouts().unwrap().with_layout(layout);
        let saved = w.save_global_layouts(0, &set).unwrap();
        assert_eq!(saved.revision, 1);
        assert_eq!(w.global_layouts().unwrap().layout().unwrap().filter, "pour");
        assert!(w.save_global_layouts(0, &set).is_err(), "a stale revision is refused");
        assert_eq!(w.global_layouts().unwrap().revision, 1);
        let mut filters = BTreeMap::new();
        filters.insert("Late work".to_string(), sam_domain::layouts::completed_filter());
        let mut mine = BTreeMap::new();
        mine.insert("Mine".to_string(), sam_domain::layouts::milestone_filter());
        let saved = w.save_global_filters(1, &filters, &mine).unwrap();
        assert_eq!((saved.revision, saved.filters.len(), saved.user_filters.len()), (2, 1, 1));
        assert!(w.save_global_filters(1, &filters, &mine).is_err(), "a stale revision is refused");
        let again = w.global_layouts().unwrap().with_layout(ActivityLayout::default());
        let kept = w.save_global_layouts(2, &again).unwrap();
        assert_eq!(kept.filters, filters, "a layouts save keeps the filters");
        assert_eq!(w.global_layouts().unwrap().user_filters, mine);
        drop(w);
        let _ = std::fs::remove_dir_all(dir);
    }
}
