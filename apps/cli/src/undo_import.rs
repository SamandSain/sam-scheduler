//! `last-import DB` and `undo-import DB [APPROVAL_CODE]` (r23-import, B7): Undo Last Import for a local workspace.
//! Without the approval code it only shows what the undo would do (and writes nothing); with the code it does exactly
//! that, as one new revision per restored project, after a fresh automatic backup.
use sam_storage::Workspace;
use std::path::Path;

pub(super) const HELP: &str = "  sam-scheduler last-import DB                    the most recent import Undo Last Import can take back\n  sam-scheduler undo-import DB [APPROVAL_CODE]   preview taking it back (writes nothing); repeat with the preview's approval code (as --approve CODE, or the code as the last word) to do it\n";

pub(super) fn run(command: &str, args: &[&str]) -> Result<u8, String> {
    use super::print_json;
    match (command, args) {
        ("last-import", [db]) => print_json(&sam_commands::import_safety::last_import(&Workspace::open_read_only(Path::new(db))?)?)?,
        ("undo-import", [db]) => {
            let preview = sam_commands::import_safety::preview_undo(&Workspace::open_read_only(Path::new(db))?)?;
            print_json(&preview)?;
            if preview.refusal.is_some() {
                return Ok(2);
            }
        }
        ("undo-import", [db, sha]) => {
            super::direct_review::check_shape(sha)?;
            print_json(&sam_commands::import_safety::commit_undo(&mut Workspace::open(Path::new(db))?, sha)?)?
        }
        _ => return Err(HELP.into()),
    }
    Ok(0)
}
