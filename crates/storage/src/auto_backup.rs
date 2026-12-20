//! Automatic safety backups (r23-import, B7). Before an import into a workspace, before Undo Last Import and before a
//! change to the workspace-wide dictionaries, SAM writes a verified copy of the whole workspace to
//! `<workspace folder>\backups\automatic\`, named with the workspace's own ID, the time and what it was before, and keeps the newest ten of that workspace
//! (counted by the ID read from each file, so another workspace's backups, in the same folder or with the same file name, are never
//! removed). Backups named the older way (no ID) stay listed and are never removed.
//! The copy is the existing consistent SQLite backup (`Workspace::backup`: SQLite's own backup, then an integrity check);
//! it is also reopened read only and must list as many projects as the workspace does before it counts.
use super::{Workspace, error};
use std::path::{Path, PathBuf};

/// How many automatic backups of one workspace stay.
pub const KEEP_AUTOMATIC_BACKUPS: usize = 10;
const SUFFIX: &str = ".sambackup";
const MIDDLE: &str = "-before-";

impl Workspace {
    /// `<workspace folder>\backups\automatic`, beside the workspace file.
    pub fn automatic_backup_folder(&self) -> PathBuf {
        automatic_folder_of(&self.path)
    }

    /// The workspace's automatic backups, newest first.
    pub fn automatic_backups(&self) -> Result<Vec<PathBuf>, String> {
        let folder = self.automatic_backup_folder();
        if !folder.is_dir() {
            return Ok(Vec::new());
        }
        // Reads only: a workspace with no ID yet has no new-style backups, only older ones.
        let id = self.workspace_id_if_any()?.unwrap_or_default();
        Ok(found(&folder, &self.stem(), &id)?.listed)
    }

    fn stem(&self) -> String {
        self.path.file_stem().and_then(|s| s.to_str()).unwrap_or("workspace").to_owned()
    }

    /// A verified backup of the whole workspace as it is now, named `<workspace>-<first 8 of the workspace ID>-<YYYYMMDD-HHMMSS>-before-<what>.sambackup`
    /// (`what` in plain words, for example "an import" or "undoing an import"), with the oldest of THIS workspace's
    /// (by the ID read from each file) beyond the newest ten removed. A backup of another workspace, one whose ID cannot
    /// be read and one named the older way without an ID are never removed. A failure removes the incomplete copy and returns the reason; the caller then changes nothing.
    pub fn automatic_backup(&self, what: &str) -> Result<PathBuf, String> {
        let folder = self.automatic_backup_folder();
        std::fs::create_dir_all(&folder).map_err(|e| format!("The automatic backup folder {} could not be made: {e}", folder.display()))?;
        let stem = self.stem();
        // The workspace's own ID names the backup (made now if the workspace has none yet, so the backup carries it).
        let id = self.workspace_id()?;
        let short = short_of(&id);
        let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(error)?.as_secs();
        let stamp = chrono::DateTime::from_timestamp(i64::try_from(seconds).map_err(error)?, 0)
.ok_or("The current time is out of range")?
.format("%Y%m%d-%H%M%S")
.to_string();
        let slug = slug(what);
        let mut target = folder.join(format!("{stem}-{short}-{stamp}{MIDDLE}{slug}{SUFFIX}"));
        let mut n = 2;
        while target.exists() {
            target = folder.join(format!("{stem}-{short}-{stamp}{MIDDLE}{slug}-{n}{SUFFIX}"));
            n += 1;
        }
        let made = self.backup(&target).and_then(|()| {
            let copy = Workspace::open_read_only(&target)?;
            if copy.list()?.len() != self.list()?.len() {
                return Err("The backup holds a different number of projects than the workspace.".into());
            }
            Ok(())
        });
        if let Err(reason) = made {
            let _ = std::fs::remove_file(&target);
            return Err(format!("The automatic backup before {what} could not be made ({reason}). Nothing was changed."));
        }
        for old in found(&folder, &stem, &id)?.mine.into_iter().skip(KEEP_AUTOMATIC_BACKUPS) {
            std::fs::remove_file(&old).map_err(|e| format!("Backup made at {}, but the older backup {} could not be removed: {e}", target.display(), old.display()))?;
            // Journal files an earlier read-only open may have left beside it go with it.
            for suffix in ["-wal", "-shm", "-journal"] {
                let mut side = old.clone().into_os_string();
                side.push(suffix);
                let _ = std::fs::remove_file(PathBuf::from(side));
            }
        }
        Ok(target)
    }
}

pub fn automatic_folder_of(workspace: &Path) -> PathBuf {
    workspace.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new(".")).join("backups").join("automatic")
}

fn slug(what: &str) -> String {
    let mut out = String::new();
    for c in what.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out: String = out.trim_end_matches('-').chars().take(40).collect();
    if out.is_empty() { "change".into() } else { out }
}

/// The automatic backups in a folder that belong to a workspace or may.
struct Found {
    /// New-style names (`<stem>-<first 8 of the ID>-<stamp>-before-<what>`) whose own ID, read from the file, is this
    /// workspace's: the only ones rotation may remove. Newest first.
    mine: Vec<PathBuf>,
    /// Every backup that is listed for this workspace, newest first: `mine` and the older name without an ID
    /// (`<stem>-<stamp>-before-<what>`), which cannot be told from another workspace's and is never removed.
    listed: Vec<PathBuf>,
}

/// The first 8 characters of a workspace ID, as the Admin backup names carry it.
fn short_of(id: &str) -> &str {
    &id[..id.len().min(8)]
}

/// This workspace's automatic backups in `folder`, newest first. A file counts as this workspace's when its name is
/// `<stem>-<first 8 of the ID>-YYYYMMDD-HHMMSS-before-<what>.sambackup` and the ID inside the file is the whole ID. A file
/// of the older name without an ID is listed (so Undo and restore still find it) but never marked as removable. A file
/// with another workspace's ID, or one whose ID cannot be read, is neither listed nor removed.
fn found(folder: &Path, stem: &str, id: &str) -> Result<Found, String> {
    let prefix = format!("{stem}-");
    let short = short_of(id);
    let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    let mut mine: Vec<(String, std::time::SystemTime, PathBuf)> = vec![];
    let mut old: Vec<(String, std::time::SystemTime, PathBuf)> = vec![];
    for entry in std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))? {
        let path = entry.map_err(error)?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        let Some(rest) = name.strip_prefix(&prefix).and_then(|r| r.strip_suffix(SUFFIX)) else { continue };
        if !path.is_file() {
            continue;
        }
        // Newest first: by the stamp in the name, then by when the file was written (two in one second).
        let written = path.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
        let parts: Vec<&str> = rest.splitn(4, '-').collect();
        if parts.len() == 4 && digits(parts[0], 8) && digits(parts[1], 6) && parts[2] == "before" {
            // The older name without an ID: YYYYMMDD-HHMMSS-before-<what>
            old.push((format!("{}{}", parts[0], parts[1]), written, path));
        } else if parts.len() == 4
            && parts[0].len() == 8
            && parts[0].bytes().all(|b| b.is_ascii_hexdigit())
            && digits(parts[1], 8)
            && digits(parts[2], 6)
            && parts[3].starts_with("before-")
            && parts[0] == short
        {
            // <id8>-YYYYMMDD-HHMMSS-before-<what>; the ID inside the file decides, not the name.
            if crate::records::workspace_id_of_file(&path).as_deref() == Some(id) {
                mine.push((format!("{}{}", parts[1], parts[2]), written, path));
            }
        }
    }
    mine.sort();
    mine.reverse();
    let mine_paths: Vec<PathBuf> = mine.iter().map(|(_, _, p)| p.clone()).collect();
    let mut all = mine;
    all.extend(old);
    all.sort();
    all.reverse();
    Ok(Found { mine: mine_paths, listed: all.into_iter().map(|(_, _, p)| p).collect() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sam-auto-backup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// An import writes one automatic backup in backups\automatic, named with the time and what it was before, and the
    /// 11th removes the oldest.
    #[test]
    fn the_eleventh_automatic_backup_removes_the_oldest() {
        let dir = folder("rotate");
        let workspace = Workspace::create(&dir.join("plans.sam")).unwrap();
        let first = workspace.automatic_backup("an import").unwrap();
        assert_eq!(first.parent().unwrap(), dir.join("backups").join("automatic"));
        let name = first.file_name().unwrap().to_str().unwrap().to_owned();
        assert!(name.starts_with("plans-") && name.ends_with("-before-an-import.sambackup"), "{name}");
        assert_eq!(workspace.automatic_backups().unwrap().len(), 1);
        for _ in 0..10 {
            workspace.automatic_backup("an import").unwrap();
        }
        let kept = workspace.automatic_backups().unwrap();
        assert_eq!(kept.len(), KEEP_AUTOMATIC_BACKUPS);
        assert!(!first.exists(), "the oldest was removed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A backup is one file: no -wal or -shm beside it, no temporary file left, and a backup named like an existing file or
    /// with a device name is refused.
    #[test]
    fn a_backup_is_one_whole_file_and_bad_names_are_refused() {
        let dir = folder("one-file");
        let workspace = Workspace::create(&dir.join("plans.sam")).unwrap();
        let made = workspace.automatic_backup("an import").unwrap();
        // Opening it read only (as the check inside the backup did) must not have left journal files.
        let _ = Workspace::open_read_only(&made).unwrap().list().unwrap();
        let names: Vec<String> = std::fs::read_dir(made.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names.len(), 1, "{names:?}");
        assert!(names[0].ends_with(".sambackup"), "{names:?}");
        assert!(workspace.backup(&made).unwrap_err().contains("already exists"));
        assert!(workspace.backup(&dir.join("NUL.sambackup")).is_err());
        assert!(workspace.backup(&dir.join("x.sambackup:evil")).is_err());
        let leftovers = std::fs::read_dir(&dir).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with(".partial")).count();
        assert_eq!(leftovers, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two workspaces with the same file stem in one folder (`site.db` and `site.sam`) each keep their own newest ten, and
    /// backups named the older way (no ID) are listed for each but never removed.
    #[test]
    fn two_workspaces_with_one_stem_keep_their_own_ten_and_old_names_stay() {
        let dir = folder("same-stem");
        let a = Workspace::create(&dir.join("site.db")).unwrap();
        let b = Workspace::create(&dir.join("site.sam")).unwrap();
        assert_ne!(a.workspace_id().unwrap(), b.workspace_id().unwrap());
        let auto = dir.join("backups").join("automatic");
        std::fs::create_dir_all(&auto).unwrap();
        let old_style = auto.join("site-20200101-000000-before-an-import.sambackup");
        a.backup(&old_style).unwrap();
        for _ in 0..12 {
            a.automatic_backup("an import").unwrap();
        }
        for _ in 0..3 {
            b.automatic_backup("an import").unwrap();
        }
        let of_b = b.automatic_backups().unwrap();
        // Three of its own plus the old-style one; none of A's twelve were counted or touched.
        assert_eq!(of_b.len(), 4, "{of_b:?}");
        assert!(old_style.exists());
        let mine_a = a.automatic_backups().unwrap().into_iter().filter(|p| p != &old_style).count();
        assert_eq!(mine_a, KEEP_AUTOMATIC_BACKUPS);
        let short_a = a.workspace_id().unwrap()[..8].to_owned();
        assert!(a.automatic_backups().unwrap().iter().filter(|p| p.file_name().unwrap().to_str().unwrap().contains(&short_a)).count() == KEEP_AUTOMATIC_BACKUPS);
        // A file that carries A's ID but cannot be read as a workspace is never removed.
        let unreadable = auto.join(format!("site-{short_a}-20190101-000000-before-an-import.sambackup"));
        std::fs::write(&unreadable, b"not a database").unwrap();
        a.automatic_backup("an import").unwrap();
        assert!(unreadable.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
