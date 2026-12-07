//! Automatic safety backups (r23-import, B7). Before an import into a workspace, before Undo Last Import and before a
//! change to the workspace-wide dictionaries, SAM writes a verified copy of the whole workspace to
//! `<workspace folder>\backups\automatic\`, named with the time and what it was before, and keeps the newest ten.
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
        found(&folder, &self.stem())
    }

    fn stem(&self) -> String {
        self.path.file_stem().and_then(|s| s.to_str()).unwrap_or("workspace").to_owned()
    }

    /// A verified backup of the whole workspace as it is now, named `<workspace>-<YYYYMMDD-HHMMSS>-before-<what>.sambackup`
    /// (`what` in plain words, for example "an import" or "undoing an import"), with the oldest beyond the newest ten
    /// removed. A failure removes the incomplete copy and returns the reason; the caller then changes nothing.
    pub fn automatic_backup(&self, what: &str) -> Result<PathBuf, String> {
        let folder = self.automatic_backup_folder();
        std::fs::create_dir_all(&folder).map_err(|e| format!("The automatic backup folder {} could not be made: {e}", folder.display()))?;
        let stem = self.stem();
        let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(error)?.as_secs();
        let stamp = chrono::DateTime::from_timestamp(i64::try_from(seconds).map_err(error)?, 0)
.ok_or("The current time is out of range")?
.format("%Y%m%d-%H%M%S")
.to_string();
        let slug = slug(what);
        let mut target = folder.join(format!("{stem}-{stamp}{MIDDLE}{slug}{SUFFIX}"));
        let mut n = 2;
        while target.exists() {
            target = folder.join(format!("{stem}-{stamp}{MIDDLE}{slug}-{n}{SUFFIX}"));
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
        for old in found(&folder, &stem)?.into_iter().skip(KEEP_AUTOMATIC_BACKUPS) {
            std::fs::remove_file(&old).map_err(|e| format!("Backup made at {}, but the older backup {} could not be removed: {e}", target.display(), old.display()))?;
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

/// This workspace's automatic backups in `folder` (only names of exactly this pattern), newest first.
fn found(folder: &Path, stem: &str) -> Result<Vec<PathBuf>, String> {
    let prefix = format!("{stem}-");
    let mut found: Vec<(String, std::time::SystemTime, PathBuf)> = vec![];
    for entry in std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))? {
        let path = entry.map_err(error)?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        let Some(rest) = name.strip_prefix(&prefix).and_then(|r| r.strip_suffix(SUFFIX)) else { continue };
        // YYYYMMDD-HHMMSS-before-<what>
        let mut parts = rest.splitn(3, '-');
        let (date, time, tail) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let digits = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
        if digits(date, 8) && digits(time, 6) && tail.starts_with("before-") && path.is_file() {
            // Newest first: by the stamp in the name, then by when the file was written (two in one second).
            let written = path.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
            found.push((format!("{date}{time}"), written, path));
        }
    }
    found.sort();
    found.reverse();
    Ok(found.into_iter().map(|(_, _, path)| path).collect())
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
}
