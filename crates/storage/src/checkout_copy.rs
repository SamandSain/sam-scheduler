//! The checked-out copy file (ADMINISTRATION-005, SAM-only specification). A check-out writes the project, as it was
//! at the checked-out revision, to one JSON file the planner takes away; a check-in reads that file back. The file
//! names where it came from (the SAM server origin, or none for a standalone workspace) and the revision it was made
//! from, so a check-in is refused when it is handed to the wrong place or the project moved on. It is not the
//! offline-copy format of ADM-OFFLINE-1.
use crate::{Workspace, checkout_transfer::Generation};
use sam_domain::workspace::ProjectState;
use serde::Deserialize;
use serde_json::{json, value::RawValue};
use std::path::{Path, PathBuf};

pub const FORMAT: &str = "sam-checkout-copy-1";

#[derive(Clone, Debug)]
pub struct CheckoutCopy {
    pub format: String,
    pub project_id: String,
    /// The revision the copy was made from; the check-in's expected revision.
    pub base_revision: i64,
    /// The SAM server the copy came from, or none for a standalone workspace.
    pub origin: Option<String>,
    pub state: ProjectState,
}

#[derive(Deserialize)]
pub(super) struct Envelope {
    format: String,
    pub project_id: String,
    pub base_revision: i64,
    pub origin: Option<String>,
    pub local_origin: Option<String>,
    pub payload_sha256: Option<String>,
    pub checkout: Option<Generation>,
    pub state: Box<RawValue>,
}

impl Envelope {
    pub(super) fn decode(&self) -> Result<ProjectState, String> {
        let state: ProjectState = if self.payload_sha256.is_some() {
            sam_domain::strict_json::parse_bounded(self.state.get().as_bytes(), crate::MAX_PROJECT_JSON_BYTES)?
        } else {
            // Older writers pretty-printed the whole state. Its on-disk length
            // can exceed the compact SQLite payload limit.
            serde_json::from_str(self.state.get()).map_err(|e| e.to_string())?
        };
        if self.project_id != state.document.input.project.id {
            return Err("Project identity in the copy does not match the payload.".into());
        }
        Ok(state)
    }
}

impl CheckoutCopy {
    pub fn new(origin: Option<String>, base_revision: i64, state: ProjectState) -> Self {
        Self {
            format: FORMAT.into(),
            project_id: state.document.input.project.id.clone(),
            base_revision,
            origin,
            state,
        }
    }

    /// Write a new file; an existing file is never overwritten.
    pub fn write_new(&self, path: &Path) -> Result<(), String> {
        let text = serde_json::to_string(&self.state).map_err(|e| e.to_string())?;
        self.write_payload(
            path,
            &text,
            &sam_domain::sha256(text.as_bytes()),
            None,
            None,
)
    }

    pub(super) fn write_payload(
        &self,
        path: &Path,
        text: &str,
        digest: &str,
        local_origin: Option<&str>,
        generation: Option<&Generation>,
) -> Result<(), String> {
        let mut metadata = json!({
            "format": self.format, "project_id": self.project_id, "base_revision": self.base_revision,
            "origin": self.origin, "local_origin": local_origin, "payload_sha256": digest, "checkout": generation,
        }).to_string();
        metadata.pop();
        let mut bytes = Vec::with_capacity(metadata.len() + text.len() + 16);
        bytes.extend_from_slice(metadata.as_bytes());
        bytes.extend_from_slice(b",\"state\":");
        bytes.extend_from_slice(text.as_bytes());
        bytes.push(b'}');
        // One shared writer: the name is checked, the copy is written under a temporary name and given its own only when
        // complete, and an existing file is never replaced.
        sam_domain::safe_files::write_new(path, &bytes).map_err(|e| {
            // The shared writer's refusal already names the file (a checked-out copy and an offline copy are written
            // here alike), so it is shown once and as it is; only an answer that names no file gets the path added.
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            if !name.is_empty() && e.contains(&name) { e } else { format!("The copy file {} could not be created: {e}", path.display()) }
        })
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        Ok(Self::read_manifest(path)?.0)
    }

    pub fn read_manifest(
        path: &Path,
) -> Result<(Self, Option<String>, Option<Generation>), String> {
        let envelope = Self::read_envelope(path)?;
        let state = envelope.decode()?;
        Ok((
            Self {
                format: envelope.format,
                project_id: envelope.project_id,
                base_revision: envelope.base_revision,
                origin: envelope.origin,
                state,
            },
            envelope.local_origin,
            envelope.checkout,
))
    }

    pub(super) fn read_envelope(path: &Path) -> Result<Envelope, String> {
        let bad = |why: String| {
            format!(
                "{} is not a readable SAM checked-out copy: {why}",
                path.display()
)
        };
        let file = std::fs::File::open(path).map_err(|e| bad(e.to_string()))?;
        let envelope: Envelope = serde_json::from_reader(std::io::BufReader::new(file))
.map_err(|e| bad(e.to_string()))?;
        if envelope.format != FORMAT || envelope.base_revision < 1 {
            return Err(bad("unsupported format or invalid base revision".into()));
        }
        if envelope.checkout.is_some() && envelope.payload_sha256.is_none() {
            return Err(bad(
                "the reviewed copy is missing its project checksum".into()
));
        }
        let state_json = envelope.state.get().as_bytes();
        if let Some(digest) = &envelope.payload_sha256 {
            if state_json.len() > crate::MAX_PROJECT_JSON_BYTES {
                return Err(bad("transfer payload size limit exceeded".into()));
            }
            if *digest != sam_domain::sha256(state_json) {
                return Err(bad("project payload checksum mismatch".into()));
            }
        }
        Ok(envelope)
    }

    /// Where the editable workspace of a copy lives: the copy file's name with `.work.db` in place of its extension.
    /// Every ordinary tool (the desktop's Open Workspace, the workspace commands) edits the copy through it.
    pub fn work_path(copy: &Path) -> PathBuf {
        copy.with_extension("work.db")
    }

    /// Create the editable workspace: the checked-out project as revision 1 of a new SQLite file. Never overwrites.
    pub fn create_work(&self, copy: &Path) -> Result<PathBuf, String> {
        let work = Self::work_path(copy);
        if work.exists() {
            return Err(format!(
                "{} already exists; choose a new copy file name.",
                work.display()
));
        }
        Workspace::create(&work)?.save(0, &self.state)?;
        Ok(work)
    }

    /// The project to check in: the editable workspace's current head when the copy has one (its project must be this
    /// copy's project), otherwise the copy file's own state.
    pub fn state_to_check_in(
        &self,
        copy: &Path,
) -> Result<(ProjectState, Option<PathBuf>), String> {
        let work = Self::work_path(copy);
        if !work.exists() {
            return Ok((self.state.clone(), None));
        }
        let record = Workspace::open_read_only(&work)?
.load(&self.project_id)
.map_err(|e| {
                format!(
                    "{} does not hold project {}: {e}",
                    work.display(),
                    self.project_id
)
            })?;
        Ok((record.state, Some(work)))
    }

    /// Refuse a copy that belongs to another place: `origin` is the server being checked in to (none for standalone).
    pub fn require_origin(&self, origin: Option<&str>) -> Result<(), String> {
        let same = match (self.origin.as_deref(), origin) {
            (None, None) => true,
            (Some(a), Some(b)) => a.trim_end_matches('/') == b.trim_end_matches('/'),
            _ => false,
        };
        if same {
            Ok(())
        } else {
            Err(match &self.origin {
                Some(o) => format!("This copy was checked out from {o}, not from here."),
                None => "This copy was checked out from a standalone workspace, not from a server."
.into(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copy_must_come_from_the_place_it_is_checked_in_to() {
        let copy = CheckoutCopy::new(
            Some("https://sam.example:8443/".into()),
            3,
            crate::tests::sample(),
);
        assert!(
            copy.require_origin(Some("https://sam.example:8443"))
.is_ok()
);
        assert!(copy.require_origin(Some("https://other.example")).is_err());
        assert!(copy.require_origin(None).is_err());
    }

    #[test]
    fn a_copy_file_round_trips_and_is_never_overwritten() {
        let path =
            std::env::temp_dir().join(format!("sam-checkout-copy-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let copy = CheckoutCopy::new(None, 5, crate::tests::sample());
        copy.write_new(&path).unwrap();
        assert!(copy.write_new(&path).is_err());
        let back = CheckoutCopy::read(&path).unwrap();
        assert_eq!(
            (back.base_revision, back.project_id.as_str(), back.origin),
            (5, copy.project_id.as_str(), None)
);
        std::fs::remove_file(&path).unwrap();
    }
    #[test]
    fn a_legacy_pretty_archive_reopens_without_a_generation_or_checksum() {
        let path = crate::tests::path("legacy-checkout-archive").with_extension("json");
        let state = crate::tests::sample();
        let project = state.document.input.project.id.clone();
        let old = serde_json::to_vec_pretty(&json!({
            "format": FORMAT, "project_id": project, "base_revision": 1,
            "origin": null, "state": state,
        }))
.unwrap();
        std::fs::write(&path, old).unwrap();
        let (copy, local, generation) = CheckoutCopy::read_manifest(&path).unwrap();
        assert_eq!(copy.project_id, project);
        assert!(local.is_none() && generation.is_none());
        std::fs::remove_file(&path).unwrap();
    }
    #[test]
    fn a_check_out_edits_in_a_work_workspace_and_checks_in_from_it() {
        use crate::locks::{LockKind, local_actor};
        let me = local_actor();
        let mut main = Workspace::create(&crate::tests::path("checkout-main")).unwrap();
        let state = crate::tests::sample();
        let id = state.document.input.project.id.clone();
        main.save(0, &state).unwrap();
        let lock = main
.take_project_lock(&id, LockKind::CheckedOut, &me)
.unwrap();
        let record = main.load(&id).unwrap();
        let copy_path =
            std::env::temp_dir().join(format!("sam-checkout-flow-{}.json", std::process::id()));
        let work = CheckoutCopy::work_path(&copy_path);
        let _ = (
            std::fs::remove_file(&copy_path),
            std::fs::remove_file(&work),
);
        let copy = CheckoutCopy::new(None, lock.base_revision, record.state);
        copy.write_new(&copy_path).unwrap();
        assert_eq!(copy.create_work(&copy_path).unwrap(), work);
        assert!(
            copy.create_work(&copy_path).is_err(),
            "a work workspace is never overwritten"
);
        // The project stays closed to the normal save while it is out.
        assert!(main.save(1, &state).is_err());
        // The planner edits the work workspace like any other; the check-in sends its current project.
        let mut editing = Workspace::open(&work).unwrap();
        let mut edited = editing.load(&id).unwrap();
        edited.state.document.name = "Edited while checked out".into();
        assert_eq!(editing.save(edited.revision, &edited.state).unwrap(), 2);
        drop(editing);
        let read = CheckoutCopy::read(&copy_path).unwrap();
        let (to_send, from) = read.state_to_check_in(&copy_path).unwrap();
        assert_eq!(from.as_deref(), Some(work.as_path()));
        assert_eq!(
            main.check_in_project(read.base_revision, &to_send, &me)
.unwrap(),
            2
);
        assert!(main.project_lock(&id).unwrap().is_none());
        assert_eq!(main.load(&id).unwrap().state.document.name, edited.state.document.name);
        let _ = (
            std::fs::remove_file(&copy_path),
            std::fs::remove_file(&work),
);
    }
}
