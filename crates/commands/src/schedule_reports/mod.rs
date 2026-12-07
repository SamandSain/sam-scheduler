//! Schedule Reports (plan 0.4, section 2): the six reports a scheduler prints for a progress update and a submission, from
//! the project's current calculation, as plain data (the JSON the command line and MCP return) and as a
//! [`crate::report_page::Page`] for the PDF, HTML and Excel outputs. Nothing is written into the project.
//!
//! Variance is counted in working days of the project's default calendar and is negative when the activity is later than
//! its baseline, as the screens show it.
pub mod critical;
pub mod look_ahead;
pub mod milestones;
pub mod open_ends;
pub mod progress;
mod read;
pub mod variance;

use crate::Result;
use crate::report_page::Paper;
use serde::{Deserialize, Serialize};

/// The six reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportKind {
    LookAhead,
    ProgressThisPeriod,
    CriticalActivities,
    Milestones,
    BaselineVariance,
    OpenEndsAndConstraints,
}

/// The period of a report. `Next3Weeks` and `Next6Weeks` run from the data date; `SinceLastSubmission` (Progress This
/// Period) runs from the last recorded submission's data date to the data date; `FromTo` names the days, and a missing end
/// takes the report's own default.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Period {
    Next3Weeks,
    Next6Weeks,
    SinceLastSubmission,
    FromTo {
        #[serde(default)]
        from: Option<String>,
        #[serde(default)]
        to: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Output {
    Pdf,
    Html,
    Excel,
    Json,
}

fn yes() -> bool {
    true
}
fn ten() -> u32 {
    10
}
fn output_default() -> Output {
    Output::Pdf
}

/// What the Schedule Reports window asks for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options {
    pub kind: ReportKind,
    /// Left out: the next 3 weeks for the look-ahead, since the last submission for Progress This Period.
    #[serde(default)]
    pub period: Option<Period>,
    /// Group by WBS, in bands with the WBS code and name.
    #[serde(default = "yes")]
    pub group_by_wbs: bool,
    /// Daily bars across the period (the look-ahead).
    #[serde(default = "yes")]
    pub bars: bool,
    #[serde(default = "yes")]
    pub only_unfinished: bool,
    /// Thin grey baseline bars under the bars (needs a project baseline).
    #[serde(default)]
    pub baseline_bars: bool,
    /// Critical Activities: activities with this much total float or less, in working days.
    #[serde(default = "ten")]
    pub critical_float_days: u32,
    #[serde(default = "output_default")]
    pub output: Output,
    #[serde(default)]
    pub paper: Paper,
}

impl Options {
    pub fn new(kind: ReportKind) -> Self {
        Self { kind, period: None, group_by_wbs: true, bars: true, only_unfinished: true, baseline_bars: false, critical_float_days: 10, output: Output::Pdf, paper: Paper::default() }
    }
}

/// The days a report covers, as dates (YYYY-MM-DD).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeriodUsed {
    pub from: String,
    pub to: String,
}

/// The project baseline a report measured against.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaselineUsed {
    pub name: String,
    /// The baseline's data date (YYYY-MM-DD).
    pub date: String,
}

/// What every report says about the project it read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Header {
    pub title: String,
    pub project_id: String,
    pub project_name: String,
    /// YYYY-MM-DD.
    pub data_date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<PeriodUsed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<BaselineUsed>,
    /// The project's default calendar, which counted every working day.
    pub calendar: String,
    pub hours_per_day: f64,
}

/// A WBS band and the rows under it. Without grouping there is one group with an empty code and name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Group<T> {
    pub wbs_code: String,
    pub wbs_name: String,
    pub rows: Vec<T>,
}

/// A report as data: the same JSON on the command line, in MCP and in the desktop's export.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Report {
    LookAhead(look_ahead::LookAheadReport),
    ProgressThisPeriod(progress::ProgressReport),
    CriticalActivities(critical::CriticalReport),
    Milestones(milestones::MilestonesReport),
    BaselineVariance(variance::VarianceReport),
    OpenEndsAndConstraints(open_ends::OpenEndsReport),
}

impl ReportKind {
    pub const ALL: [ReportKind; 6] = [Self::LookAhead, Self::ProgressThisPeriod, Self::CriticalActivities, Self::Milestones, Self::BaselineVariance, Self::OpenEndsAndConstraints];

    /// The name the Schedule Reports window lists.
    pub fn title(self) -> &'static str {
        match self {
            Self::LookAhead => "Look-Ahead",
            Self::ProgressThisPeriod => "Progress This Period",
            Self::CriticalActivities => "Critical Activities",
            Self::Milestones => "Milestones",
            Self::BaselineVariance => "Baseline Variance",
            Self::OpenEndsAndConstraints => "Open Ends and Constraints",
        }
    }

    /// The word the command line uses.
    pub fn word(self) -> &'static str {
        match self {
            Self::LookAhead => "look-ahead",
            Self::ProgressThisPeriod => "progress",
            Self::CriticalActivities => "critical",
            Self::Milestones => "milestones",
            Self::BaselineVariance => "variance",
            Self::OpenEndsAndConstraints => "open-ends",
        }
    }

    /// Reads "look-ahead", "progress", "critical", "milestones", "variance", "open-ends" and the snake_case names.
    pub fn parse(text: &str) -> Result<Self> {
        let t = text.trim().to_ascii_lowercase().replace('_', "-");
        Ok(match t.as_str() {
            "look-ahead" | "lookahead" => Self::LookAhead,
            "progress" | "progress-this-period" => Self::ProgressThisPeriod,
            "critical" | "critical-activities" => Self::CriticalActivities,
            "milestones" => Self::Milestones,
            "variance" | "baseline-variance" => Self::BaselineVariance,
            "open-ends" | "open-ends-and-constraints" | "constraints" => Self::OpenEndsAndConstraints,
            _ => return Err(format!("\"{text}\" is not a Schedule Report. Choose look-ahead, progress, critical, milestones, variance or open-ends.")),
        })
    }
}

impl Output {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Html => "html",
            Self::Excel => "xlsx",
            Self::Json => "json",
        }
    }
    pub fn from_extension(path: &str) -> Option<Self> {
        match path.rsplit('.').next()?.to_ascii_lowercase().as_str() {
            "pdf" => Some(Self::Pdf),
            "html" | "htm" => Some(Self::Html),
            "xlsx" => Some(Self::Excel),
            "json" => Some(Self::Json),
            _ => None,
        }
    }
}

/// Today as the printed pages write it: "04-May-27".
pub fn printed_today() -> String {
    chrono::Local::now().format("%d-%b-%y").to_string()
}

/// Reads the project and builds the report as data. `workspace_folder` is the folder the workspace file is in (Schedule
/// Health's marks and the recorded submissions are read from beside it); without it those are not read.
pub fn build(state: &sam_domain::workspace::ProjectState, workspace_folder: Option<&std::path::Path>, options: &Options) -> Result<Report> {
    build_with(state, workspace_folder, None, options)
}

/// `build` with a records store: a shared project's marks and recorded submissions are read from the server's records
/// (`RecordStore::Shared`) instead of the folder beside the workspace.
pub fn build_with(
    state: &sam_domain::workspace::ProjectState, workspace_folder: Option<&std::path::Path>, records: Option<&crate::shared_records::RecordStore>, options: &Options,
) -> Result<Report> {
    let wants_baseline = matches!(options.kind, ReportKind::Milestones | ReportKind::BaselineVariance) || options.baseline_bars;
    let ctx = read::Ctx::new(state, workspace_folder, records, wants_baseline)?;
    if options.baseline_bars && options.kind == ReportKind::LookAhead && ctx.base.is_none() {
        return Err("Baseline bars need a project baseline, and this project has none. Assign one (Project > Assign Baselines...) or leave baseline bars off.".into());
    }
    Ok(match options.kind {
        ReportKind::LookAhead => Report::LookAhead(look_ahead::build(&ctx, options)?),
        ReportKind::ProgressThisPeriod => Report::ProgressThisPeriod(progress::build(&ctx, options)?),
        ReportKind::CriticalActivities => Report::CriticalActivities(critical::build(&ctx, options)?),
        ReportKind::Milestones => Report::Milestones(milestones::build(&ctx)?),
        ReportKind::BaselineVariance => Report::BaselineVariance(variance::build(&ctx, options)?),
        ReportKind::OpenEndsAndConstraints => Report::OpenEndsAndConstraints(open_ends::build(&ctx)?),
    })
}

/// The report as a printed page (`printed` is the date the page reads, "04-May-27").
pub fn page(report: &Report, options: &Options, printed: &str) -> crate::report_page::Page {
    match report {
        Report::LookAhead(r) => look_ahead::page(r, options, printed),
        Report::ProgressThisPeriod(r) => progress::page(r, options, printed),
        Report::CriticalActivities(r) => critical::page(r, printed),
        Report::Milestones(r) => milestones::page(r, printed),
        Report::BaselineVariance(r) => variance::page(r, printed),
        Report::OpenEndsAndConstraints(r) => open_ends::page(r, printed),
    }
}

/// The report as the pages the writer prints (one page; Open Ends and the others print through the same writer).
pub fn pages(report: &Report, options: &Options) -> Vec<crate::report_page::Page> {
    vec![page(report, options, &printed_today())]
}

/// Reads the project of an open session and builds the report as data. `workspace` is the workspace file's path: Schedule
/// Health's marks and the recorded submissions are read from the folder beside it.
pub fn run(session: &crate::Session, options: &Options, workspace: Option<&std::path::Path>) -> Result<Report> {
    let folder = workspace.and_then(std::path::Path::parent);
    build(session.state(), folder, options)
}

/// `run` for a project whose records may be on the shared server: `records` decides where Health's marks and the recorded
/// submissions are read from, and `workspace` is still the local workspace file the other beside-the-workspace files use.
pub fn run_with(session: &crate::Session, options: &Options, workspace: Option<&std::path::Path>, records: Option<&crate::shared_records::RecordStore>) -> Result<Report> {
    let folder = workspace.and_then(std::path::Path::parent);
    build_with(session.state(), folder, records, options)
}

/// The bytes of the chosen output: the PDF, the HTML page, the Excel workbook or the JSON.
pub fn render(report: &Report, options: &Options) -> Result<Vec<u8>> {
    let pages = pages(report, options);
    let title = pages.first().map(|p| p.title.clone()).unwrap_or_default();
    Ok(match options.output {
        Output::Pdf => crate::report_page::pdf(&crate::report_page::lay_out(&pages, options.paper), &title),
        Output::Html => crate::report_page::html_document(&pages).into_bytes(),
        Output::Excel => crate::report_page::xlsx(&pages)?,
        Output::Json => serde_json::to_vec_pretty(report).map_err(|e| e.to_string())?,
    })
}
