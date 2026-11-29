//! The workspace's external application links: one revisioned,
//! digest-checked row, created on first save, so older workspaces open with none.
use super::{MAX_PAYLOAD, Workspace, error, integrity};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sam_domain::{
    external_applications::{ExternalLink, Links},
    sha256, strict_json,
};
use std::collections::BTreeSet;

fn read(connection: &Connection) -> Result<Links, String> {
    let exists: bool = connection
.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='external_applications')", [], |row| row.get(0))
.map_err(error)?;
    if !exists {
        return Ok(Links::default());
    }
    let stored: Option<(String, String)> = connection
.query_row("SELECT payload, sha256 FROM external_applications WHERE only_row=1", [], |row| Ok((row.get(0)?, row.get(1)?)))
.optional()
.map_err(error)?;
    let (payload, digest) = stored.ok_or("The saved external application links are missing.")?;
    integrity(&payload, &digest).map_err(|_| "The saved external application links failed their integrity check.")?;
    let links: Links = strict_json::parse(payload.as_bytes())?;
    links.validate(None)?;
    Ok(links)
}

impl Workspace {
    /// The external application links (revision 0 and none before the first save).
    pub fn external_applications(&self) -> Result<Links, String> {
        read(&self.connection)
    }

    /// Save the whole list in one immediate transaction; refused if `expected_revision` is not the saved revision, a
    /// link names a project the workspace does not have, or the list is invalid.
    pub fn save_external_applications(&mut self, expected_revision: i64, links: &[ExternalLink]) -> Result<Links, String> {
        let known: BTreeSet<String> = self.list()?.into_iter().map(|p| p.id).collect();
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let current = read(&tx)?;
        if current.revision != expected_revision {
            return Err(format!("External Applications changed since they were read (revision {} now, {expected_revision} read). Open the window again.", current.revision));
        }
        let next = Links { revision: current.revision + 1, links: links.to_vec() };
        next.validate(Some(&known))?;
        let payload = serde_json::to_string(&next).map_err(error)?;
        if payload.len() > MAX_PAYLOAD {
            return Err("The external application links are too large.".into());
        }
        let digest = sha256(payload.as_bytes());
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS external_applications (
                only_row INTEGER PRIMARY KEY CHECK (only_row=1),
                payload TEXT NOT NULL,
                sha256 TEXT NOT NULL
) STRICT;",
)
.map_err(error)?;
        tx.execute(
            "INSERT INTO external_applications(only_row, payload, sha256) VALUES (1, ?1, ?2)
             ON CONFLICT(only_row) DO UPDATE SET payload=excluded.payload, sha256=excluded.sha256",
            params![payload, digest],
)
.map_err(error)?;
        tx.commit().map_err(error)?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_save_for_projects_of_the_workspace_and_a_stale_save_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("sam-external-apps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut w = Workspace::create(&dir.join("w.db")).unwrap();
        assert_eq!(w.external_applications().unwrap(), Links::default());
        // No project yet: a link to one is refused.
        assert!(w.save_external_applications(0, &[ExternalLink::new("NONE")]).unwrap_err().contains("not in this workspace"));
        assert_eq!(w.external_applications().unwrap(), Links::default(), "a refused save changes nothing");
        let saved = w.save_external_applications(0, &[]).unwrap();
        assert_eq!(saved.revision, 1);
        assert!(w.save_external_applications(0, &[]).unwrap_err().contains("changed since they were read"));
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
