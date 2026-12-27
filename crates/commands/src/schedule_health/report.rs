//! The Schedule Health report: every word and number the Schedule Health screens show. One serde type tree, the same
//! JSON for the desktop's export, `sam-scheduler health` and the agent operation `schedule_health.run`.
//!
//! Dates are `YYYY-MM-DD` (finishes of the critical path test also carry the date as the screens print it, `12-Jul-27`).
//! Amounts of working time are in days of the project's default calendar (a day is that calendar's hours per day).
//! Text fields hold the exact words the screens print, so a window, the HTML page, the Excel workbook and the PDF all
//! say the same thing; the numbers beside them are for sorting and for programs.
use serde::{Deserialize, Serialize};

pub const REPORT_KIND: &str = "sam_schedule_health_v1";
pub const REPORT_VERSION: u32 = 1;
/// The number of working days the critical path test adds.
pub const TEST_DAYS: u32 = 600;
/// The critical path length index must reach this.
pub const INDEX_TARGET: f64 = 0.95;
/// The fix-first order: by what a failure does to the dates (check numbers).
pub const FIX_FIRST_ORDER: [u32; 14] = [12, 7, 1, 5, 2, 3, 4, 6, 8, 9, 11, 14, 13, 10];

/// The three results a check can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Pass,
    Fail,
    /// Neither a pass nor a fail: `Check::not_counted_reason` says why (for example "needs a baseline").
    NotCounted,
}

/// The project line at the top of the window and of every export.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectLine {
    pub id: String,
    pub name: String,
    /// `YYYY-MM-DD`.
    pub data_date: String,
    /// `03-May-27`.
    pub data_date_text: String,
    pub activities: usize,
    pub relationships: usize,
    /// The project's default calendar and its hours per day (what a "working day" is in this report).
    pub calendar: String,
    pub hours_per_day: f64,
}

/// When and by what the report was calculated.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CalculatedBy {
    /// "SAM Scheduler".
    pub by: String,
    pub sam_version: String,
    /// UTC, `YYYY-MM-DD HH:MM`.
    pub at: String,
    /// What the project's results were when the report ran: "SAM's calculation at the data date, as saved" or the like.
    pub basis: String,
}

/// One target as the Check Schedule settings hold it, in the screens' words.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TargetUsed {
    pub number: u32,
    pub name: String,
    /// The saved target text ("5", "0.95"); empty when none is set.
    pub saved: String,
    /// "under 5%", "0.95 or more", "all 600", "none set".
    pub text: String,
}

/// The Check Schedule settings the report used (thresholds and targets), so the report can be read without the project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingsUsed {
    /// The saved duration texts ("352 h") and what they come to in working days.
    pub large_float: String,
    pub large_float_days: f64,
    pub large_duration: String,
    pub large_duration_days: f64,
    /// "Check Schedule Parameters" when the project had its own saved ones, "the published 14-point standard" when not.
    pub source: String,
    pub targets: Vec<TargetUsed>,
    /// 600.
    pub test_days: u32,
    pub index_target: f64,
}

/// The pass / fail counts and the line above the table.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub pass: usize,
    pub fail: usize,
    /// Checks neither passed nor failed.
    pub not_counted: usize,
    /// Pass plus fail: the checks the line "N of M" counts.
    pub counted: usize,
    /// "9 pass", "5 fail".
    pub pass_text: String,
    pub fail_text: String,
    /// "2 need a baseline" when every uncounted check needs one, otherwise "2 not counted"; empty when none.
    pub not_counted_text: String,
    /// "9 of 14 checks pass", "9 of 12 counted checks pass".
    pub line: String,
}

/// The fix-first line: the failing counted checks in the fixed order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FixFirst {
    /// Check numbers, in order.
    pub numbers: Vec<u32>,
    /// "Fix first, by what each failure does to the dates: 12 Critical path test · 3 Lags"; empty when nothing fails.
    pub text: String,
}

/// An activity named in the report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActivityRef {
    pub id: String,
    pub name: String,
}

/// Why an item is marked deliberate (shown wherever the item appears).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeliberateNote {
    pub reason: String,
    pub by: String,
    pub at: String,
}

/// An activity behind a check: its ID, name and the value that fails.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActivityItem {
    pub id: String,
    pub name: String,
    /// The failing value as the screens print it ("Start On 03-Jan-27", "58d", "No successor").
    pub value: String,
    /// The same as a number for sorting, largest first (working days); absent when the value is a word.
    pub value_days: Option<f64>,
    /// Present when the planner marked this item deliberate (it is still counted).
    pub deliberate: Option<DeliberateNote>,
}

/// A relationship behind a check.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RelationshipItem {
    pub predecessor: String,
    pub predecessor_name: String,
    pub successor: String,
    pub successor_name: String,
    /// "FS", "SS", "FF" or "SF".
    pub relationship_type: String,
    /// "60d", "-5d", "0d".
    pub lag: String,
    /// The lag in working days of the project's default calendar (negative for a lead).
    pub lag_days: f64,
    pub deliberate: Option<DeliberateNote>,
}

/// One of the 14 checks: one row of the table and the detail below it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Check {
    /// 1 to 14.
    pub number: u32,
    /// The Check Schedule row's id for checks 1-11 and 14 ("logic", "lags"...); "critical_path_test" and
    /// "critical_path_length_index" for 12 and 13.
    pub id: String,
    /// "Logic", "Leads", "Lags"... "Baseline execution index".
    pub name: String,
    /// What is counted, with its threshold ("Total float over 44 working days").
    pub what_counted: String,
    /// How many were found and out of how many; absent when the check is not counted.
    pub counted: Option<u64>,
    pub total: Option<u64>,
    /// "6 of 388", "0 of 600 days", "212 + 6 days"; empty when not counted.
    pub counted_text: String,
    /// "1.5%", "Broken", "1.03", "0.93"; empty when not counted.
    pub result_text: String,
    /// "under 5%", "0.95 or more", "all 600".
    pub target_text: String,
    pub state: State,
    /// "Pass", "Fail", "No baseline" or "Not counted": the chip's words.
    pub state_text: String,
    /// Why it is not counted ("needs a baseline", "no finish target", "the project has not been scheduled").
    pub not_counted_reason: Option<String>,
    /// "activities" or "relationships": what `activities` or `relationships` hold. Checks 12 and 13 hold neither.
    pub item_unit: String,
    /// "41 relationships, longest lags first. Go To opens the chosen one's successor in Activities."
    pub items_note: String,
    /// The activities behind the check, largest first (every one, not a sample).
    pub activities: Vec<ActivityItem>,
    pub relationships: Vec<RelationshipItem>,
    /// What the check means, and how to fix it, in plain words.
    pub means: String,
    pub how_to_fix: String,
    /// The detail's headline: "3 · Lags: 41 of 512 relationships (8.0%), target under 5%".
    pub headline: String,
    /// How many of its items are marked deliberate.
    pub deliberate_count: usize,
    /// Position in the fix-first order (1 is first); absent when the check does not fail.
    pub fix_first_rank: Option<usize>,
}

/// One review item under the table: not counted in the 14, but a reviewer will ask.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReviewItem {
    /// "dangling_ends", "start_to_finish", "level_of_effort_open" or "out_of_sequence".
    pub kind: String,
    /// "Dangling ends: started only by a finish-to-finish, or finished only by a start-to-start".
    pub title: String,
    pub count: usize,
    /// "activities" or "relationships".
    pub unit: String,
    /// "3 activities", "1 relationship".
    pub count_text: String,
    pub activities: Vec<ActivityItem>,
    pub relationships: Vec<RelationshipItem>,
    /// Why the item could not be looked at (for example the project has not been scheduled); the count is then 0.
    pub reason: Option<String>,
}

/// One row of the critical path test's walk from the tested activity to the break.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathRow {
    pub id: String,
    pub name: String,
    /// "Mandatory Finish" and the like: what holds the activity, when something does.
    pub note: Option<String>,
    /// The activity's finish before the test (`YYYY-MM-DD`) and as printed ("12-Jul-27").
    pub finish_before: Option<String>,
    pub finish_before_text: String,
    /// How far the finish moved in working days; absent when it could not be measured.
    pub moved_days: Option<f64>,
    /// "+600d", "0d", "+312d".
    pub moved_text: String,
    /// Moved by all 600 days.
    pub moved_fully: bool,
    /// The first activity that moved less: the break.
    pub is_break: bool,
}

/// What stopped the path moving, in the order SAM looks for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BreakCause {
    /// The activity's own constraint holds it.
    Constraint,
    /// It has no successor (an open end).
    OpenEnd,
    /// The relationship into the next path activity carries a lag or is not finish-to-start.
    Link,
    /// The next activity is driven by another path.
    OtherPath,
}

/// The critical path test (check 12) in full.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CriticalPathTest {
    /// The first unfinished activity on the longest path; absent when the test could not run.
    pub tested: Option<ActivityRef>,
    /// 600.
    pub added_days: u32,
    /// The project's finish before and after the test (`YYYY-MM-DD HH:MM`), when measured.
    pub finish_before: Option<String>,
    pub finish_after: Option<String>,
    /// How far the project finish moved in working days, and out of how many ("0 of 600").
    pub finish_moved_days: Option<f64>,
    pub of_days: u32,
    pub passed: bool,
    /// "the finish moved 0 of 600 days".
    pub headline: String,
    /// The paragraph under the headline: what SAM did and what it found.
    pub explanation: String,
    pub how_to_fix: String,
    /// The path from the tested activity to the break (or to the end when unbroken).
    pub rows: Vec<PathRow>,
    /// "The longest path from the tested activity; the first that moved less is where it breaks."
    pub rows_note: String,
    /// The activity where the path breaks and why.
    pub break_activity: Option<ActivityRef>,
    pub cause: Option<BreakCause>,
    pub cause_text: Option<String>,
}

/// The critical path length index (check 13) in full.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IndexDetail {
    /// Working days from the data date to the project finish; absent when not counted.
    pub path_length_days: Option<f64>,
    /// `YYYY-MM-DD` and printed.
    pub from_date: String,
    pub to_date: Option<String>,
    pub from_to_text: String,
    /// Working days from the project finish to the finish target, positive when the finish is earlier.
    pub float_days: Option<f64>,
    pub target_date: Option<String>,
    pub target_date_text: Option<String>,
    /// "Must Finish By", or "the project baseline's finish".
    pub target_source: Option<String>,
    /// "Must Finish By 01-Mar-28".
    pub float_note: String,
    pub index: Option<f64>,
    /// "1.03".
    pub index_text: String,
    /// "(212 + 6) / 212".
    pub sum_text: String,
    /// 0.95.
    pub target: f64,
    pub passed: Option<bool>,
    pub headline: String,
    pub explanation: String,
    pub how_to_fix: String,
    pub footnote: String,
    pub not_counted_reason: Option<String>,
}

/// The identity of a deliberate mark: a check and what it is about.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MarkSubject {
    Activity { activity: String },
    Relationship { predecessor: String, successor: String, relationship_type: String },
}

/// A deliberate mark as it is kept (`schedule-health\<project id>.json`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub check: u32,
    pub subject: MarkSubject,
    /// Required, plain text: why it is right on purpose.
    pub reason: String,
    pub by: String,
    /// UTC, `YYYY-MM-DD HH:MM`.
    pub at: String,
}

/// Whether a marked item still fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkStatus {
    /// Still failing: it stays counted and shows as deliberate.
    Counted,
    /// It no longer fails (the schedule changed): listed so the mark can be removed.
    NoLongerFailing,
}

/// A mark merged into the report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeliberateItem {
    pub mark: Mark,
    pub status: MarkStatus,
    /// "Counted" or "No longer failing".
    pub status_text: String,
    /// "5 Hard constraints".
    pub check_text: String,
    /// "A0005 Contract award, Start On 03-Jan-27" (the item and its failing value, as the screens print them).
    pub item_text: String,
}

/// The Schedule Health report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub kind: String,
    pub version: u32,
    pub project: ProjectLine,
    pub calculated: CalculatedBy,
    pub settings: SettingsUsed,
    pub summary: Summary,
    pub fix_first: FixFirst,
    /// The 14 checks, in order.
    pub checks: Vec<Check>,
    pub review_items: Vec<ReviewItem>,
    pub critical_path_test: CriticalPathTest,
    pub critical_path_length_index: IndexDetail,
    /// Every mark of the project, with whether its item still fails.
    pub deliberate: Vec<DeliberateItem>,
    /// "1 item marked deliberate by you: A0005 Contract award, Start On 03-Jan-27 (the contract's commencement date)."
    pub deliberate_line: String,
    /// "Calculated by SAM Scheduler from the project as saved; nothing was changed."
    pub footer: String,
}

/// The formats an export can be written in (the Export window's Format group).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    Html,
    Xlsx,
    /// Made by the report page writer (the desktop and the Submission Pack); `export::write` refuses it in plain words.
    Pdf,
    Json,
}

/// The Export window's Contents switches. The 14 results, the project, its data date, the thresholds and targets and
/// the SAM version are always included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contents {
    /// The activities (or relationships) behind each failed check.
    pub items: bool,
    /// How to fix each failed check.
    pub how_to_fix: bool,
    /// Review items and items marked deliberate, with the planner's reasons.
    pub review_and_deliberate: bool,
}

impl Default for Contents {
    fn default() -> Self {
        Self { items: true, how_to_fix: true, review_and_deliberate: true }
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// `2027-05-03` or `2027-05-03 08:00` as `03-May-27`; anything else comes back as it is.
pub fn date_text(iso: &str) -> String {
    let day = iso.get(..10).unwrap_or(iso);
    let parts: Vec<&str> = day.split('-').collect();
    if let [y, m, d] = parts.as_slice()
        && let (Ok(m), true) = (m.parse::<usize>(), y.len() == 4)
        && (1..=12).contains(&m)
    {
        return format!("{d}-{}-{}", MONTHS[m - 1], &y[2..]);
    }
    iso.to_owned()
}
