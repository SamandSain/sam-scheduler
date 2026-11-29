//! The workspace's stored images: one revisioned,
//! digest-checked row, created on first save, so older workspaces open with none.
use super::{MAX_PAYLOAD, Workspace, error, integrity};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sam_domain::{sha256, stored_images::Images, strict_json};

fn read(connection: &Connection) -> Result<Images, String> {
    let exists: bool = connection
.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='stored_images')", [], |row| row.get(0))
.map_err(error)?;
    if !exists {
        return Ok(Images::default());
    }
    let stored: Option<(String, String)> = connection
.query_row("SELECT payload, sha256 FROM stored_images WHERE only_row=1", [], |row| Ok((row.get(0)?, row.get(1)?)))
.optional()
.map_err(error)?;
    let (payload, digest) = stored.ok_or("The saved stored images are missing.")?;
    integrity(&payload, &digest).map_err(|_| "The saved stored images failed their integrity check.")?;
    let images: Images = strict_json::parse(payload.as_bytes())?;
    images.validate()?;
    Ok(images)
}

impl Workspace {
    /// The stored images (revision 0 and none before the first save).
    pub fn stored_images(&self) -> Result<Images, String> {
        read(&self.connection)
    }

    /// Save the whole list in one immediate transaction; refused if `expected_revision` is not the saved revision or
    /// the list is invalid. Returns the saved list at its new revision.
    pub fn save_stored_images(&mut self, expected_revision: i64, images: &[sam_domain::stored_images::StoredImage]) -> Result<Images, String> {
        let tx = self.connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(error)?;
        let current = read(&tx)?;
        if current.revision != expected_revision {
            return Err(format!("Stored images changed since they were read (revision {} now, {expected_revision} read). Open the window again.", current.revision));
        }
        let next = Images { revision: current.revision + 1, images: images.to_vec() };
        next.validate()?;
        let payload = serde_json::to_string(&next).map_err(error)?;
        if payload.len() > MAX_PAYLOAD {
            return Err("The stored images are too large.".into());
        }
        let digest = sha256(payload.as_bytes());
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS stored_images (
                only_row INTEGER PRIMARY KEY CHECK (only_row=1),
                payload TEXT NOT NULL,
                sha256 TEXT NOT NULL
) STRICT;",
)
.map_err(error)?;
        tx.execute(
            "INSERT INTO stored_images(only_row, payload, sha256) VALUES (1, ?1, ?2)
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
    fn images_save_at_the_next_revision_and_a_stale_or_bad_save_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("sam-stored-images-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut w = Workspace::create(&dir.join("w.db")).unwrap();
        assert_eq!(w.stored_images().unwrap(), Images::default());
        let mut list = Images::default();
        list.add("logo.png", b"\x89PNG-bytes").unwrap();
        let saved = w.save_stored_images(0, &list.images).unwrap();
        assert_eq!(saved.revision, 1);
        assert_eq!(w.stored_images().unwrap(), saved);
        assert!(w.save_stored_images(0, &list.images).unwrap_err().contains("changed since they were read"));
        let mut bad = list.images.clone();
        bad.push(bad[0].clone());
        assert!(w.save_stored_images(1, &bad).unwrap_err().contains("used twice"));
        assert_eq!(w.stored_images().unwrap(), saved, "a refused save changes nothing");
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
