//! Submission Pack (plan 0.4, section 5; screens SP-SETUP and SP-DONE): one step builds the month's package from the open
//! update into a folder: the schedule file (XER), the Schedule Health report, the changes since the last submission (PDF
//! and Excel), the layouts printed to PDF (by the desktop), the chosen reports, a narrative draft with the facts filled in,
//! a saved Window Analysis, `contents.txt` (every file's size and SHA-256) and, when chosen, one.zip. The pack records
//! itself as the submission the next pack compares against. A failing health check warns and never blocks.
//!
//! The same engine serves the desktop window, `sam-scheduler submission-pack` and the MCP operation
//! `submission_pack.build`, so all three write the same file list. Nothing is written into the project; the build writes
//! files outside it (the pack folder, the record and the pack settings beside the workspace) and refuses to write over a
//! file that exists, naming it.
// The build, the comparison and the narrative do not need the local store: a build without it (the browser) makes the same
// files in memory (`build_in_memory`), with the settings of the project and the standard defaults where the local
// workspace would have supplied its own.
mod build;
mod choices;
mod changes;
mod narrative;
pub mod record;
pub mod settings;

pub use build::{InMemory, build, build_in_memory, build_with, layout_file_name, layouts_chosen, plan, plan_with, setup, setup_in_memory, setup_with, size_text};
pub use choices::Choices;
#[cfg(feature = "local-store")]
pub use choices::resolve;
pub use settings::PackSettings;

use serde::{Deserialize, Serialize};

/// What one build is asked to do: the pack's name, what it is compared with, what goes in and where it is saved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BuildRequest {
    /// "UP04, May 2027"; the part before the comma ("UP04") is the pack's short name in file names.
    pub name: String,
    /// The recorded submission to compare with (its name); none: this is the first submission.
    #[serde(default)]
    pub compared_with: Option<String>,
    pub settings: PackSettings,
    /// The folder the pack is built into (created when missing).
    pub folder: String,
    /// The desktop's printed layout PDFs, file name and bytes. Empty from the command line, which lists the layouts as
    /// "printed by the desktop" in contents.txt.
    #[serde(default)]
    pub layout_files: Vec<(String, Vec<u8>)>,
}

/// A recorded submission as the window's list shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SubmissionLine {
    pub name: String,
    /// "UP03 submission, data date 05-Apr-27 (packed 08-Apr-27)".
    pub line: String,
}

/// The one-line notes under each choice of "What goes in".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Notes {
    /// "9 of 14 pass; 5 fail, with how each is fixed and the items marked deliberate".
    pub health: String,
    /// "every activity, relationship, duration, constraint and calendar change".
    pub changes: String,
    /// "Milestones, Baseline Variance, Critical Activities".
    pub reports: String,
    /// "the facts filled in: finish movement, critical path, health, milestones; you write the rest".
    pub narrative: String,
    /// "when one is saved for this project", or the saved analysis's name.
    pub window_analysis: String,
}

/// The amber note at the foot of the window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Warning {
    /// "Schedule Health: 5 checks fail."
    pub headline: String,
    /// "The pack can still be built; its health report says which fail, why, and what was marked deliberate."
    pub text: String,
}

/// Everything the Submission Pack window shows before a build.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Setup {
    pub project_id: String,
    /// "NYPS-U04 North Yard Pump Station".
    pub title: String,
    /// "NYPS-U04, data date 03-May-27 (saved 04-May-27 09:12)".
    pub update_line: String,
    /// The pack as it would be built with the project's saved choices: the name "UP04, May 2027" (the next number after
    /// the recorded submissions and the data date's month), compared with the last recorded submission, into
    /// `<workspace folder>\Submission Packs\<project id>\UP04`.
    pub default_request: BuildRequest,
    /// The recorded submissions, newest first.
    pub submissions: Vec<SubmissionLine>,
    /// The XER file versions that can be chosen (the standard list, newest first).
    pub xer_versions: Vec<String>,
    pub notes: Notes,
    /// Present when Schedule Health has failing checks.
    pub health_warning: Option<Warning>,
    /// The names of the saved Window Analyses of this project.
    pub window_analyses: Vec<String>,
}

/// One file of a built pack.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub bytes: u64,
    /// "1.9 MB", "420 KB".
    pub size_text: String,
    pub sha256: String,
}

/// What a build wrote: the SP-DONE screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Built {
    pub folder: String,
    pub files: Vec<FileEntry>,
    /// "D:\Schedules\NYPS\Submissions\UP04 · 9 files · 14.2 MB · every file's SHA-256 is in UP04 contents.txt".
    pub summary: String,
    /// "Recorded as submission UP04. The next pack compares against it, and Window Analysis can use it as an update."
    pub recorded: String,
    /// Plain notes a reader should see: layouts printed by the desktop, health checks that fail, the first submission.
    pub notes: Vec<String>,
}

/// A recorded submission's schedule as submitted: the document its file holds, and the dates in that file.
pub fn submitted(
    record: &record::Record,
    session: &crate::Session,
    records: &crate::shared_records::RecordStore,
) -> crate::Result<(sam_domain::workspace::ProjectDocument, Option<sam_domain::workspace::CalculatedSchedule>)> {
    let read = changes::load_compared(record, session, records)?;
    Ok((read.document, read.dates))
}
