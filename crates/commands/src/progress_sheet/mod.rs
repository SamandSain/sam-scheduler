//! The Excel progress sheet (plan 0.4, section 3): export the unfinished work as a workbook the field fills in, read it
//! back as a preview that changes nothing, and turn the preview's changes into the ordinary activity edits staged
//! through Review Changes. See CODEMAP.md "Excel progress sheet".
//!
//! - `export::summary` / `build` / `build_new` / `write_new`: the export window's counts and the workbook (`write_new` writes
//!   what `build_new` makes; the browser downloads it).
//! - `import::preview` / `preview_file`: the import window's list; never changes the workbook or the project
//!   (`preview_bytes_at` takes the sheet's bytes, for the browser).
//! - `apply::changes` / `request` / `stage`: the staged edits.
mod common;
mod types;
pub mod apply;
pub mod export;
pub mod import;
pub mod phone;
pub use types::*;

use crate::{Command, Session};

/// The export window's first look (`options` None: every choice's count, the default date and file name) or its look at
/// the options chosen (the sheets that would be written). The "chosen in Activities" count is the IDs of a `Given` choice.
pub fn summary(session: &Session, options: Option<&ExportOptions>) -> Result<ExportSummary, String> {
    let given: Vec<String> = match options.map(|o| &o.activities) {
        Some(ActivityChoice::Given { ids }) => ids.clone(),
        _ => Vec::new(),
    };
    export::summary(session.state(), &given, options)
}

/// Writes the new workbook for `options.file`; the project is only read.
pub fn export(session: &Session, options: &ExportOptions) -> Result<ExportReport, String> {
    export::write_new(session.state(), session.revision(), options, &export::exported_now())
}

/// `export` without writing a file: the workbook's bytes for the new file `options.file` names, and what it holds (the
/// browser downloads the bytes). The project is only read.
pub fn export_bytes(session: &Session, options: &ExportOptions) -> Result<(Vec<u8>, ExportReport), String> {
    export::build_new(session.state(), session.revision(), options, &export::exported_now())
}

/// Reads a progress sheet and says what it would do; changes neither the workbook nor the project. A refused sheet is
/// `Ok` with `refused` set; `Err` only for a file that cannot be read.
pub fn preview(session: &Session, path: &std::path::Path) -> Result<ImportPreview, String> {
    import::preview_file(session.state(), session.revision(), path)
}

/// The same read against a new data date (`None` is `preview`): actual dates up to it are valid, dates after it still
/// need you, and `apply` moves the project's data date there first. See `ImportPreview::suggested_data_date`.
pub fn preview_at(session: &Session, path: &std::path::Path, new_data_date: Option<&str>) -> Result<ImportPreview, String> {
    import::preview_file_at(session.state(), session.revision(), path, new_data_date)
}

/// `preview_at` for a sheet already read into memory (the browser has no path to read): `file` is the name shown for it.
pub fn preview_bytes_at(session: &Session, bytes: &[u8], file: &str, new_data_date: Option<&str>) -> Result<ImportPreview, String> {
    import::preview_at(session.state(), session.revision(), bytes, file, new_data_date)
}

/// The preview's changes as the ordinary edit commands, in order (a data date move first when the preview was made at one), for Review Changes or a Preview then Commit.
pub fn apply(session: &Session, preview: &ImportPreview) -> Result<Vec<Command>, String> {
    Ok(apply::changes(session.state(), preview)?.into_iter().map(Command::from).collect())
}
