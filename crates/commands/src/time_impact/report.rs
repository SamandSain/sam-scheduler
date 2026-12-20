//! The Time Impact Analysis request and result: every word and number the two screens show (TIA-SETUP, TIA-RESULT),
//! one serde type tree, the same JSON for the desktop's export, `sam-scheduler time-impact` and the agent operation
//! `time_impact.run`. Dates are text `YYYY-MM-DD HH:MM`, as the schedule engine writes them. Amounts of time are in
//! working days of the calendar the settings name (`Amount`, `Span` as Window Analysis defines them).
use crate::window_analysis::report::{Amount, CalendarUsed, ImportContextUsed, OptionsUsed, Source, Span};
use serde::{Deserialize, Serialize};

pub const REPORT_KIND: &str = "sam_time_impact_v1";
pub const REPORT_VERSION: u32 = 1;

fn finish_to_start() -> String {
    "FS".into()
}

/// One new activity of the fragment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FragmentActivity {
    /// An ID the update does not already have (F-01).
    pub id: String,
    pub name: String,
    /// Duration in working days (of the activity's calendar); a whole or part day (2.5).
    pub duration_days: f64,
    /// The calendar's ID; left out, the update's default calendar.
    #[serde(default)]
    pub calendar: Option<String>,
}

/// One tie of the fragment: each end is an activity of the update or a new activity of the fragment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FragmentTie {
    pub predecessor: String,
    pub successor: String,
    /// FS, SS, FF or SF; left out, FS.
    #[serde(rename = "type", default = "finish_to_start")]
    pub tie_type: String,
    /// Lag in working days (negative is a lead); left out, 0.
    #[serde(default)]
    pub lag_days: f64,
}

/// The fragment: new activities and the ties that put them into the update's logic.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fragment {
    pub activities: Vec<FragmentActivity>,
    #[serde(default)]
    pub ties: Vec<FragmentTie>,
}

/// What the analyst asks: the update, the event, the fragment, the milestones and the calendar of the measure.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// The analysis's name (the saved file's name); left out, the event's name.
    #[serde(default)]
    pub name: Option<String>,
    /// The update the fragment is inserted into: a file (read only) or a workspace project's revision or baseline.
    pub update: Source,
    /// The event's name ("Revised pump specification (RFI 118)").
    pub event: String,
    /// The date notice of the event was given, `YYYY-MM-DD`.
    pub notice_date: String,
    pub fragment: Fragment,
    /// Milestone activity IDs measured; none chosen measures every milestone of the update.
    #[serde(default)]
    pub milestones: Vec<String>,
    /// The calendar working days are counted on; left out, the update's default calendar.
    #[serde(default)]
    pub calendar: Option<String>,
    /// The calculation choices an XER file cannot carry; left out, all off.
    #[serde(default)]
    pub import_context: Option<ImportContextUsed>,
}

/// The update the fragment went into (the line "inserted into NYPS-U04 (data date 03-May-27)").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UpdateUsed {
    /// The update's name for the page: a file's name without its extension, else project and revision.
    pub label: String,
    /// The project's name in the update.
    pub name: String,
    pub project_id: String,
    pub data_date: String,
    pub source: Source,
    /// SHA-256 of the file's bytes (a workspace revision's stored payload, a baseline's document): the update's
    /// fingerprint, so a changed source is named when the analysis is opened.
    pub source_sha256: String,
    pub source_bytes: u64,
    /// The workspace revision read, when the update is one.
    pub revision: Option<i64>,
    pub activity_count: usize,
    pub relationship_count: usize,
}

/// One new activity as the result lists it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActivityRow {
    pub id: String,
    pub name: String,
    pub duration: Span,
    pub calendar: String,
}

/// One tie as the result lists it, with both ends named.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TieRow {
    pub predecessor: String,
    pub predecessor_name: String,
    pub successor: String,
    pub successor_name: String,
    #[serde(rename = "type")]
    pub tie_type: String,
    pub lag: Span,
}

/// One milestone: its finish without and with the event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MilestoneRow {
    pub activity_id: String,
    pub name: String,
    pub without: Option<String>,
    pub with: Option<String>,
    /// Working days from without to with (positive is later); none when either finish is missing.
    pub moved: Option<Amount>,
}

/// One activity of the driving path through the event, in order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathStep {
    pub activity_id: String,
    pub name: String,
    /// True for an activity of the fragment (shown in bold).
    pub fragment: bool,
    pub start: Option<String>,
    pub finish: Option<String>,
}

/// How the driving path was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathKind {
    /// The longest path of the calculation with the event passes through the fragment.
    LongestPath,
    /// The longest path does not pass through the fragment: the driving chain from the fragment's last activity to
    /// the finish.
    DrivingChain,
    /// No path could be found (the fragment was refused, or the calculation gave no finish).
    None,
}

/// What the numbers rest on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingsUsed {
    /// Always "working_days".
    pub unit: String,
    pub calendar: CalendarUsed,
    /// The update's own schedule options, used for both calculations.
    pub options: OptionsUsed,
    /// The data date both calculations were made at (the update's).
    pub data_date: String,
    /// The milestone IDs asked for; empty is every milestone.
    pub milestones_chosen: Vec<String>,
}

/// An analyst's note kept with a saved analysis.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnalystNote {
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub kind: String,
    pub schema_version: u32,
    /// The event's name (the window title: "Time Impact Analysis: <event>").
    pub event: String,
    pub notice_date: String,
    pub name: String,
    pub update: UpdateUsed,
    /// "Calculated by SAM now on a copy": always true; the update was never changed.
    pub calculated_on_a_copy: bool,
    /// The new activities and ties, as the setup screen lists them.
    pub activities: Vec<ActivityRow>,
    pub ties: Vec<TieRow>,
    /// Forecast finish without the event (SAM's calculation of the update's copy).
    pub finish_without: Option<String>,
    /// Forecast finish with the event.
    pub finish_with: Option<String>,
    /// Working days from the finish without to the finish with; positive is later.
    pub delay: Option<Amount>,
    /// The longest chain through the fragment's own activities, in working days.
    pub added: Span,
    /// Added minus delay, never below 0 nor above added; the float the fragment used.
    pub float_used: Option<Span>,
    pub milestones: Vec<MilestoneRow>,
    pub path_kind: PathKind,
    pub path: Vec<PathStep>,
    /// Why the fragment was not calculated, in plain words; empty when it was.
    pub refusals: Vec<String>,
    /// Things worth reading about this result, in plain words.
    pub notes: Vec<String>,
    pub settings: SettingsUsed,
    /// The analyst's notes kept with a saved analysis.
    #[serde(default)]
    pub analyst_notes: Vec<AnalystNote>,
}

impl Report {
    /// The first invalid field leads the message, including event and notice errors.
    pub fn refusal_message(&self) -> String {
        self.refusals.join("\n")
    }
}
