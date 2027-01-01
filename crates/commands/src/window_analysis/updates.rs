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
use super::Workspace;
use std::{io::Read, path::Path};
use std::sync::{Mutex, OnceLock};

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

/// How the page reads a file. A desktop reads the disk; the browser try-out has the files the person brought into the
/// page, which the page names once (a plain function, set at the start).
pub type FileReader = fn(&Path) -> std::io::Result<Vec<u8>>;
static FILE_READER: OnceLock<FileReader> = OnceLock::new();

/// The browser try-out names how its files are read (the first call keeps).
pub fn set_file_reader(reader: FileReader) {
    let _ = FILE_READER.set(reader);
}

/// The whole of a file as the page reads it, at most the analysis ceiling plus one byte.
pub(crate) fn read_file_bytes(path: &Path) -> std::io::Result<Vec<u8>> {
    if let Some(reader) = FILE_READER.get() {
        return reader(path);
    }
    let file = std::fs::File::open(path)?;
    let mut raw = vec![];
    // Read only: the file is opened for reading and never written.
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut raw)?;
    Ok(raw)
}

/// The browser try-out holds its project in memory with no workspace: an analysis that names the open project ("as it
/// is now", or one of its baselines) reads it from here. The page sets it before it asks (None clears it).
static HELD: Mutex<Option<sam_domain::workspace::ProjectState>> = Mutex::new(None);

pub fn hold_open_project(state: Option<sam_domain::workspace::ProjectState>) {
    *HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = state;
}

#[cfg(not(feature = "local-store"))]
fn held_for(project_id: &str) -> Option<sam_domain::workspace::ProjectState> {
    HELD.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone().filter(|state| state.document.input.project.id == project_id)
}

pub(crate) fn load(source: &Source, store: Option<&Workspace>, context: &ImportContext) -> Result<Loaded> {
    match source {
        Source::File { path } => load_file(source, Path::new(path), context),
        Source::Revision { project_id, revision } => load_revision(source, store, project_id, *revision),
        Source::Baseline { project_id, baseline_id } => load_baseline(source, store, project_id, baseline_id),
    }
}

#[cfg(feature = "local-store")]
fn need_store<'a>(store: Option<&'a Workspace>, source: &Source) -> Result<&'a Workspace> {
    store.ok_or_else(|| format!("{} is a workspace project's saved state; name the workspace (--workspace) it is in.", default_label(source)))
}

fn load_file(source: &Source, path: &Path, context: &ImportContext) -> Result<Loaded> {
    let shown = path.display();
    let raw = read_file_bytes(path).map_err(|e| format!("{shown} cannot be read ({e}). Check the path and that the file is not open for writing elsewhere."))?;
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
    let named = || path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_owned();
    // A file of Microsoft Project,.mpp, MPX or its XML (31 Dec 2026: an.mpp goes wherever an XER goes).
    if let Some(format) = crate::msp_exchange::program_format(&unpacked) {
        let (preview, session) = crate::msp_exchange::import_check(format, unpacked, context.clone()).map_err(|e| format!("{shown} is not a schedule SAM can read: {e}"))?;
        let document = session.document().clone();
        crate::validate(&document).map_err(|e| format!("{shown}: {e}"))?;
        return Ok(Loaded { source: source.clone(), file_name: named(), sha256: digest, bytes, document, own_dates: crate::msp_exchange::dates_of(&preview) });
    }
    let head = unpacked.iter().copied().skip_while(|b| b.is_ascii_whitespace() || *b == 0xEF || *b == 0xBB || *b == 0xBF).next();
    let document = if head == Some(b'<') {
        sam_exchange::xml_import::preview(unpacked, context.clone()).map_err(|e| format!("{shown} is not a schedule SAM can read: {e}"))?.document
    } else {
        // The encoding is worked out here (UTF-8, else Windows-1252), so only the size and end line are checked first.
        sam_exchange::check_incoming_xer(&unpacked, None).map_err(|e| format!("{shown}: {e}"))?;
        let unpacked = sam_exchange::code_page::unicode(unpacked);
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
    Ok(Loaded { source: source.clone(), file_name: named(), sha256: digest, bytes, document, own_dates })
}

/// Without the local store (the browser) the only saved state an analysis can name is the open project, held by the page.
#[cfg(not(feature = "local-store"))]
fn load_revision(source: &Source, _store: Option<&Workspace>, project_id: &str, revision: Option<i64>) -> Result<Loaded> {
    let state = held_for(project_id)
.filter(|_| revision.is_none() || revision == Some(0))
.ok_or_else(|| format!("{} is not open in this page. Open the project, or choose a file.", default_label(source)))?;
    let payload = serde_json::to_vec(&state).map_err(|e| e.to_string())?;
    Ok(Loaded {
        source: source.clone(),
        file_name: format!("{project_id} as it is now"),
        sha256: sha256(&payload),
        bytes: payload.len() as u64,
        document: state.document,
        own_dates: state.calculation,
    })
}

#[cfg(not(feature = "local-store"))]
fn load_baseline(source: &Source, _store: Option<&Workspace>, project_id: &str, baseline_id: &str) -> Result<Loaded> {
    let state = held_for(project_id).ok_or_else(|| format!("{} is not open in this page. Open the project, or choose a file.", default_label(source)))?;
    let session = Session::from_persisted_state(state, 0)?;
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

#[cfg(feature = "local-store")]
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

#[cfg(feature = "local-store")]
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The same update as an XER and as an.mpp: the same activities and, from either, the dates the file itself holds.
    #[test]
    fn an_update_may_be_an_mpp() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/course-mgcc");
        let xer = std::fs::read_dir(folder).unwrap().filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|e| e == "xer")).min().unwrap();
        let context = ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true };
        let source = |path: &Path| Source::File { path: path.display().to_string() };
        let first = load(&source(&xer), None, &context).unwrap();
        let mut session = Session::new(first.document.clone()).unwrap();
        session.schedule().unwrap();
        let mpp = std::env::temp_dir().join(format!("sam-update-{}.mpp", std::process::id()));
        std::fs::write(&mpp, session.export_mpp_bytes().unwrap().0).unwrap();
        let second = load(&source(&mpp), None, &context);
        let _ = std::fs::remove_file(&mpp);
        let second = second.unwrap();
        assert_eq!(second.document.input.activities.len(), first.document.input.activities.len());
        assert!(second.file_name.ends_with(".mpp"));
        let dates = second.own_dates.expect("the dates of the .mpp");
        assert_eq!(dates.activities.iter().filter(|a| a.values.contains_key("early_end_date")).count(), second.document.input.activities.len());
    }
}
