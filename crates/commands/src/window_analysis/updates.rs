//! Loading the updates, read only. A file goes through the existing import into a document in memory (no workspace is
//! written, the file is only read); a workspace project's saved revision or baseline is read from the workspace.
//! Nothing here opens a file for writing.
use super::report::Source;
use crate::{Result, Session};
use sam_domain::{
    sha256,
    workspace::{CalculatedSchedule, ProjectDocument},
};
use sam_exchange::{TextEncoding, project_import::ImportContext};
use sam_storage::Workspace;
use std::{io::Read, path::Path};

/// The most a source file may hold (the import's own ceiling for an XER archive).
const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;

/// One update as read: its document, the dates its source holds, and what identifies the source.
pub(crate) struct Loaded {
    pub source: Source,
    pub file_name: String,
    pub sha256: String,
    pub bytes: u64,
    pub document: ProjectDocument,
    /// The dates the source itself holds (an XER's TASK dates, a workspace revision's stored schedule).
    pub own_dates: Option<CalculatedSchedule>,
}

/// The default label of an update: a file's name without its extension, else the revision or baseline named.
pub(crate) fn default_label(source: &Source) -> String {
    match source {
        Source::File { path } => Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or(path).to_owned(),
        Source::Revision { project_id, revision: Some(r) } => format!("{project_id} r{r}"),
        Source::Revision { project_id, revision: None } => format!("{project_id} current"),
        Source::Baseline { project_id, baseline_id } => format!("{project_id} baseline {baseline_id}"),
    }
}

pub(crate) fn load(source: &Source, store: Option<&Workspace>, context: &ImportContext) -> Result<Loaded> {
    match source {
        Source::File { path } => load_file(source, Path::new(path), context),
        Source::Revision { project_id, revision } => load_revision(source, store, project_id, *revision),
        Source::Baseline { project_id, baseline_id } => load_baseline(source, store, project_id, baseline_id),
    }
}

fn need_store<'a>(store: Option<&'a Workspace>, source: &Source) -> Result<&'a Workspace> {
    store.ok_or_else(|| format!("{} is a workspace project's saved state; name the workspace (--workspace) it is in.", default_label(source)))
}

fn load_file(source: &Source, path: &Path, context: &ImportContext) -> Result<Loaded> {
    let shown = path.display();
    let file = std::fs::File::open(path).map_err(|e| format!("{shown} cannot be read ({e}). Check the path and that the file is not open for writing elsewhere."))?;
    let mut raw = vec![];
    // Read only: the file is opened for reading and never written.
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut raw).map_err(|e| format!("{shown} cannot be read ({e})."))?;
    if raw.len() as u64 > MAX_FILE_BYTES {
        return Err(format!("{shown} is larger than {} MiB, more than a window analysis reads.", MAX_FILE_BYTES / 1024 / 1024));
    }
    if raw.is_empty() {
        return Err(format!("{shown} is empty."));
    }
    let digest = sha256(&raw);
    let bytes = raw.len() as u64;
    let unpacked = if raw.starts_with(b"PK") {
        // A ZIP of an XML, else a ZIP of an XER.
        sam_exchange::xml_zip::unpack_if_zip(raw.clone()).or_else(|_| sam_exchange::xer_zip::unpack_if_zip(raw)).map_err(|e| format!("{shown}: {e}"))?
    } else {
        raw
    };
    let head = unpacked.iter().copied().skip_while(|b| b.is_ascii_whitespace() || *b == 0xEF || *b == 0xBB || *b == 0xBF).next();
    let document = if head == Some(b'<') {
        sam_exchange::xml_import::preview(unpacked, context.clone()).map_err(|e| format!("{shown} is not a schedule SAM can read: {e}"))?.document
    } else {
        let first = sam_exchange::project_import::preview_source(unpacked.clone(), TextEncoding::Utf8, context.clone());
        let preview = match first {
            Ok(preview) => preview,
            // An XER written in Windows-1252 is not valid UTF-8; read it that way before refusing it.
            Err(_) => sam_exchange::project_import::preview_source(unpacked, TextEncoding::Windows1252, context.clone())
.map_err(|e| format!("{shown} is not a schedule SAM can read: {e}"))?,
        };
        sam_exchange::require_whole_file(&preview.report.notes).map_err(|e| format!("{shown}: {e}"))?;
        preview.document
    };
    crate::validate(&document).map_err(|e| format!("{shown}: {e}"))?;
    // Session::new reads the dates the file itself holds (the XER's TASK dates) before any calculation of ours.
    let session = Session::new(document.clone()).map_err(|e| format!("{shown}: {e}"))?;
    let own_dates = session.state().file_dates_v1.as_ref().map(|dates| (**dates).clone());
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_owned();
    Ok(Loaded { source: source.clone(), file_name, sha256: digest, bytes, document, own_dates })
}

fn load_revision(source: &Source, store: Option<&Workspace>, project_id: &str, revision: Option<i64>) -> Result<Loaded> {
    let store = need_store(store, source)?;
    let (number, state) = match revision {
        Some(n) => (n, store.load_revision(project_id, n)?),
        None => {
            let record = store.load(project_id)?;
            (record.revision, record.state)
        }
    };
    let payload = store.revision_payload(project_id, number)?;
    let document = state.document;
    Ok(Loaded {
        source: Source::Revision { project_id: project_id.to_owned(), revision: Some(number) },
        file_name: format!("{project_id} revision {number}"),
        sha256: sha256(payload.as_bytes()),
        bytes: payload.len() as u64,
        document,
        own_dates: state.calculation,
    })
}

fn load_baseline(source: &Source, store: Option<&Workspace>, project_id: &str, baseline_id: &str) -> Result<Loaded> {
    let store = need_store(store, source)?;
    let session = Session::open(store, project_id)?;
    let baseline = session.baseline(baseline_id)?;
    let bytes = serde_json::to_vec(&baseline.document).map_err(|e| e.to_string())?;
    Ok(Loaded {
        source: source.clone(),
        file_name: format!("{project_id} baseline {}", baseline.name),
        sha256: sha256(&bytes),
        bytes: bytes.len() as u64,
        document: baseline.document,
        own_dates: baseline.calculation,
    })
}
