//! The progress sheet's report types: what the Export Progress Sheet window chooses and shows, and what the Import
//! Progress Sheet window shows. Every word and number of the XP-EXPORT and XP-IMPORT screens (design 0.4) is a field
//! here, so the desktop window, the command line and the agent show the same facts. Plain data; nothing here reads or
//! writes a project.
use sam_domain::schedule::Hours;
use serde::{Deserialize, Serialize};

/// The fingerprint's format tag, written on the hidden sheet and checked on import.
pub const FORMAT: &str = "sam-progress-sheet-v1";
/// The hidden worksheet that holds the fingerprint.
pub const FINGERPRINT_SHEET: &str = "SAM";
/// The Notebook topic the sheet's notes go into: its ID and its name.
pub const NOTE_TOPIC_ID: &str = "progress";
pub const NOTE_TOPIC: &str = "Progress";

/// Which activities the sheet carries (the three radio buttons of the export window).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ActivityChoice {
    /// Unfinished work starting by a date (YYYY-MM-DD; the window offers the data date plus three weeks).
    StartingBy { date: String },
    /// All unfinished work.
    AllUnfinished,
    /// The activities chosen in Activities, by Activity ID.
    Given { ids: Vec<String> },
}

/// Which cells to fill, besides the planned dates every sheet carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportColumns {
    /// Actual Start, Actual Finish and Remaining (days).
    pub actuals: bool,
    /// % Complete (kept as the activity's Physical % Complete).
    pub percent_complete: bool,
    /// A notes column; a note goes into the activity's Notebook, topic "Progress".
    pub notes: bool,
}

impl Default for ExportColumns {
    /// The window's own defaults: the actuals and the notes column, no % Complete.
    fn default() -> Self {
        Self { actuals: true, percent_complete: false, notes: true }
    }
}

/// What the Export Progress Sheet window chooses.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportOptions {
    pub activities: ActivityChoice,
    /// True: one sheet per WBS element, for each foreman. False: one sheet.
    pub one_sheet_per_wbs: bool,
    pub columns: ExportColumns,
    /// The new.xlsx file. An existing file is never overwritten.
    pub file: String,
}

/// One radio button's count, as the window shows it beside the choice: "64 activities", "212 activities", "none chosen".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceCount {
    /// "starting_by", "all_unfinished" or "given".
    pub choice: String,
    /// The choice in the window's words, for example "Unfinished work starting by 24-May-27 (the next three weeks)".
    pub label: String,
    pub count: usize,
    /// The count in the window's words: "64 activities", "1 activity" or "none chosen".
    pub text: String,
}

/// One worksheet the export writes (or would write).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetPlan {
    /// The worksheet's name: from the WBS name, at most 31 characters, unique, nothing Excel refuses.
    pub name: String,
    /// The WBS element it holds (empty for the one sheet).
    pub wbs_id: String,
    pub wbs_name: String,
    pub activities: usize,
}

/// What the export window shows before Save.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportSummary {
    pub project_id: String,
    pub project_name: String,
    /// The project's data date, "YYYY-MM-DD HH:MM".
    pub data_date: String,
    /// The window's default date: the data date plus three weeks, "YYYY-MM-DD".
    pub default_date: String,
    /// The same as the window writes it: "24-May-27".
    pub default_date_text: String,
    pub choices: Vec<ChoiceCount>,
    /// The file name the window offers: "<project name> progress to 24-May-27.xlsx".
    pub default_file_name: String,
    /// The activities and worksheets the options given would write (zero and none without options).
    pub activities: usize,
    pub sheets: Vec<SheetPlan>,
    /// The sentence under the file box.
    pub note: String,
}

/// What a finished export wrote.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportReport {
    pub file: String,
    pub project_id: String,
    pub activities: usize,
    pub sheets: Vec<SheetPlan>,
    /// The titles of the columns, in order.
    pub columns: Vec<String>,
    pub bytes: usize,
    pub sha256: String,
    /// One plain sentence: "64 activities on 3 sheets, saved to...".
    pub text: String,
}

/// How one value from the sheet fares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultKind {
    /// The value differs from SAM's and will be applied (with its knock-ons).
    Changes,
    /// The value equals SAM's.
    Unchanged,
    /// The value is wrong or cannot be applied as written: a person decides.
    NeedsYou,
    /// The row is not read (an activity that is not in this project).
    NotRead,
}

/// Whether the sheet belongs to this project: the "Belongs to" line of the import window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Belongs {
    /// The fingerprint names this project.
    pub this_project: bool,
    pub fingerprint_found: bool,
    pub data_date_matches: bool,
    pub revision_matches: bool,
    pub sheet_project_id: String,
    pub sheet_project_name: String,
    /// The data date the sheet was made at, "YYYY-MM-DD HH:MM".
    pub sheet_data_date: String,
    pub sheet_revision: Option<i64>,
    pub project_id: String,
    pub project_name: String,
    pub data_date: String,
    pub revision: i64,
    /// The line in plain words: "This project: fingerprint and data date 03-May-27 match." or the refusal's reason.
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteKind {
    /// For information (the project has moved on since the sheet was made).
    Info,
    /// Needs a person's look.
    NeedsYou,
}

/// A note at the top of the preview (not about one activity): a different data date, a changed project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewNote {
    pub kind: NoteKind,
    pub text: String,
}

/// The three chips of the import window, and the counts behind them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    /// Filled cells read: every row of the list.
    pub rows: usize,
    /// "14 values change": rows that change (a change flagged out of sequence counts here too).
    pub values_change: usize,
    /// "48 unchanged".
    pub unchanged: usize,
    /// "2 need you": rows that need you, rows not read, and changes flagged out of sequence.
    pub need_you: usize,
    /// Of the need-you rows, the ones not read (activities not in this project).
    pub not_read: usize,
    /// Of the changes, the ones flagged out of sequence.
    pub out_of_sequence: usize,
    /// Activities that will change (progress, percent or note).
    pub activities_changing: usize,
    /// Notes that will go into a Notebook.
    pub notes: usize,
}

/// One row of the import window's list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewRow {
    pub activity: String,
    pub name: String,
    /// "Actual Start", "Actual Finish", "Remaining" or "% Complete"; empty for an activity that is not in the project.
    pub field: String,
    /// SAM's value as the window writes it: "21-May-27", "8d", "40%", empty when SAM has none.
    pub in_sam: String,
    /// The sheet's value as the window writes it.
    pub from_sheet: String,
    pub kind: ResultKind,
    /// A change that starts or finishes before a predecessor allows: still a change, kept as reported, flagged.
    pub out_of_sequence: bool,
    /// The result in plain words, as the screen writes it ("Changes; Remaining becomes 0").
    pub result: String,
    pub sheet: String,
    /// The row in the worksheet, counting from 1.
    pub sheet_row: u32,
}

/// A note from the sheet for one activity's Notebook.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteRow {
    pub activity: String,
    pub name: String,
    /// The sheet's note.
    pub text: String,
    /// True when the activity already has a "Progress" note and this is added under it.
    pub appended: bool,
    pub sheet: String,
    pub sheet_row: u32,
}

/// The progress values one activity takes (its status, actual dates and remaining duration together, as the ordinary
/// progress edit takes them).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressEdit {
    /// "not_started", "in_progress" or "completed".
    pub status: String,
    /// "YYYY-MM-DD HH:MM".
    pub actual_start: Option<String>,
    pub actual_finish: Option<String>,
    pub remaining_duration_hours: Hours,
}

/// The activity's Physical % Complete, kept with its own Percent Complete Type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PercentEdit {
    pub percent_complete_type: String,
    pub physical_percent_complete: String,
}

/// The note to save: the whole text of the "Progress" note after the change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteEdit {
    pub text: String,
    /// True when the activity already has a "Progress" note that this replaces (its old text kept first).
    pub replace: bool,
}

/// Everything one activity takes from the sheet. `apply` turns these into the ordinary activity edits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityEdit {
    pub activity: String,
    pub progress: Option<ProgressEdit>,
    pub percent_complete: Option<PercentEdit>,
    pub note: Option<NoteEdit>,
}

/// R25-RESPROG: what an activity's resource assignments take from the activity's progress, as the import window says it
/// in one plain line under the list ("BA-P1-10: 1 resource assignment takes the activity's actual start, 07-May-12.").
/// Only activities with assignments that take or lose a date or their remaining units have one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssignmentDatesNote {
    pub activity: String,
    pub name: String,
    /// How many of the activity's resource assignments change.
    pub assignments: usize,
    /// Of them, the ones that take the activity's actual start.
    pub take_start: usize,
    /// Of them, the ones that take the activity's actual finish.
    pub take_finish: usize,
    /// Of them, the ones whose remaining units become 0 because the activity finishes.
    pub remaining_cleared: usize,
    /// Of them, the ones whose actual dates are removed.
    pub dates_cleared: usize,
    /// Of them, the ones whose remaining units or remaining Units/Time move because the sheet changes the activity's
    /// Remaining Duration (the duration type's rule), or go back to the planned ones because it returns to Not Started.
    #[serde(default)]
    pub units_changed: usize,
    /// The line in plain words.
    pub text: String,
}

/// What reading a progress sheet found. Nothing has been changed: not the workbook, not the project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportPreview {
    pub file: String,
    /// Set when the sheet is refused (no fingerprint, another project, not a workbook SAM wrote): the reason in plain
    /// words. A refused preview has no rows and no edits.
    pub refused: Option<String>,
    pub belongs: Belongs,
    /// The data date the sheet's actuals call for, "YYYY-MM-DD HH:MM": set when an actual date read from the sheet is
    /// after the project's data date (the sheet's own "progress to" date when it covers every actual, else the day
    /// after the latest actual). None when no actual is after the data date.
    pub suggested_data_date: Option<String>,
    /// The data date this preview was made at, when `preview_at` was given one: the actual dates were read against it
    /// and `apply` moves the project's data date there first. None: read against the project's own data date.
    pub new_data_date: Option<String>,
    /// Notes at the top: "needs you" first.
    pub notes: Vec<PreviewNote>,
    pub counts: Counts,
    pub rows: Vec<PreviewRow>,
    pub activity_notes: Vec<NoteRow>,
    /// R25-RESPROG: one line for each activity whose resource assignments follow its progress (older readers omit it).
    #[serde(default)]
    pub assignment_dates: Vec<AssignmentDatesNote>,
    pub edits: Vec<ActivityEdit>,
    /// The sentence under the list, as the window writes it.
    pub footer: String,
}

impl ImportPreview {
    /// The rows "Show What Needs You" lists: rows that need you, rows not read, and changes flagged out of sequence.
    pub fn needs_you(&self) -> impl Iterator<Item = &PreviewRow> {
        self.rows.iter().filter(|r| matches!(r.kind, ResultKind::NeedsYou | ResultKind::NotRead) || r.out_of_sequence)
    }
}
