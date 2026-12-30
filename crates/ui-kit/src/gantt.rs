//! One virtualized row stream for the table and Gantt, so scrolling never separates them.
use crate::lang::{told, tr};
use crate::theme::HintResponse;
use crate::theme::*;
use chrono::{Datelike, NaiveDateTime};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke, Vec2};
use sam_domain::workspace::ProjectState;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
const ROW: f32 = 28.;
/// Where the Projects window's saved look is handed to the table drawing (`show_layout`) for one frame.
pub fn projects_look_id() -> egui::Id {
    egui::Id::new("projects-table-look")
}

/// the critical path number).
pub type ExtraCellText = fn(&egui::Context, sam_domain::layouts::ActivityColumn, &str) -> String;

fn extra_cell_text_id() -> egui::Id {
    egui::Id::new("sam-extra-cell-text")
}

/// The columns whose values are SAM's own words ("Not Started", "Task Dependent", "Yes"), said in the person's language.
fn sams_words(column: sam_domain::layouts::ActivityColumn) -> bool {
    use sam_domain::layouts::ActivityColumn as C;
    matches!(column, C::Status | C::ActivityType | C::DurationType | C::HasExternalRelationships | C::BlProjectMatch | C::Bl1Match | C::Bl2Match | C::Bl3Match
        | C::NewFeedback | C::TaskMode | C::LevelingPriority | C::AutoComputeActuals | C::LongestPath | C::Critical | C::PrimaryConstraint | C::SecondaryConstraint | C::ProjectStatus)
}

/// The app hands the table its function for those columns once a frame; with none handed over the cells stay blank (the
/// browser viewer has none).
pub fn publish_extra_cell_text(ctx: &egui::Context, text: ExtraCellText) {
    ctx.data_mut(|d| d.insert_temp(extra_cell_text_id(), text));
}

fn extra_cell_text(ctx: &egui::Context, column: sam_domain::layouts::ActivityColumn, activity: &str) -> String {
    match ctx.data(|d| d.get_temp::<ExtraCellText>(extra_cell_text_id())) {
        Some(text) => text(ctx, column, activity),
        None => String::new(),
    }
}

fn read_only_id() -> egui::Id {
    egui::Id::new("sam-table-and-chart-read-only")
}

/// A viewer that never edits (the browser build) turns this on: no bar drags, no link handles, no editing menus.
pub fn set_read_only(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(read_only_id(), on));
}

fn read_only(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(read_only_id())).unwrap_or(false)
}

/// On a phone a finger that slides over the chart scrolls it: a bar can be pressed, and not dragged to another day by accident.
pub fn set_finger(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(read_only_id().with("finger"), on));
}

fn finger(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(read_only_id().with("finger"))).unwrap_or(false)
}

/// had the coarser tier in semibold and the finer one in grey).
pub fn timescale_font(_major: bool) -> FontId {
    crate::theme::font(crate::theme::SMALL)
}
/// The EPS bands of the Projects window (and any grouped table), level 1 (the root EPS) first: band colour, words, SAM's
/// a dark blue band "all messed up"): the root band is the deep Sam blue with white words, each level below is lighter,
/// and the deepest levels are grey with ink, so that no band looks like a selected row. A band colour the planner set in Table Font and Row (stored with
/// the layout) is the planner's own and still wins over these defaults.
pub const COMPAT_EPS_LEVELS: [(Color32, Color32, f32, u8); 6] = [
    (crate::theme::BLUE_DEEP, crate::theme::CANVAS, 15., 12),
    (crate::theme::BLUE, crate::theme::CANVAS, 14.5, 11),
    (Color32::from_rgb(212, 219, 226), crate::theme::INK, 13.5, 9),
    (crate::theme::HEAD, crate::theme::INK, 13., 8),
    (crate::theme::PANEL, crate::theme::INK, 13., 8),
    (crate::theme::PANEL, crate::theme::INK, 13., 8),
];

/// The band look of an EPS row at `depth` (0: the root EPS).
pub fn eps_level(depth: usize) -> (Color32, Color32, f32, u8) {
    COMPAT_EPS_LEVELS[depth.min(COMPAT_EPS_LEVELS.len() - 1)]
}
/// The narrowest the chart column is drawn: the table gives way to it in a narrow window.
const CHART_MIN: f32 = 330.;
const PROJECT_COLS: [f32; 6] = [0., 135., 370., 450., 590., 730.];
const ACTIVITY_COLS: [f32; 7] = [0., 110., 310., 390., 515., 640., 760.];
const FLOAT_COLUMN: usize = 5;

/// Presentation only: never invent zero or round stored calculation text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FloatValue {
    Hours(String),
    NotCalculated,
    NotApplicable,
    NotAggregated,
    Hidden,
}
impl FloatValue {
    fn report_cell(cell: &sam_commands::ReportCell) -> Self {
        match cell.basis {
            sam_commands::ReportCellBasis::NotApplicable => Self::NotApplicable,
            _ => cell
.value
.clone()
.map(Self::Hours)
.unwrap_or(Self::NotCalculated),
        }
    }
    pub fn activity(value: &str, completed: bool) -> Self {
        if completed {
            Self::NotApplicable
        } else if value.is_empty() {
            Self::NotCalculated
        } else {
            Self::Hours(value.into())
        }
    }
    pub fn text(&self) -> String {
        self.text_with(None)
    }
    /// The float in the user's Duration Format, sized by the activity's calendar `span` when Admin Preferences
    /// say to use the assigned calendar.
    pub fn text_with(&self, span: Option<[i64; 4]>) -> String {
        match self {
            Self::Hours(value) => crate::rate_display::hours_text(value, span),
            // DECISIONS: no developer words in the windows); the hint still says why.
            Self::NotCalculated | Self::NotApplicable => String::new(),
            // r28 walk A3: no developer words in the windows (DECISIONS); the hint still says why it is blank.
            Self::NotAggregated => String::new(),
            Self::Hidden => String::new(),
        }
    }
    pub fn negative(&self) -> bool {
        matches!(self, Self::Hours(value) if value.parse::<f64>().is_ok_and(|n| n.is_finite() && n < 0.))
    }
    pub fn rich_text(&self) -> egui::RichText {
        self.rich_text_with(None)
    }
    pub fn rich_text_with(&self, span: Option<[i64; 4]>) -> egui::RichText {
        let text = egui::RichText::new(self.text_with(span));
        if self.negative() {
            text.color(NEGATIVE_FLOAT)
        } else if !matches!(self, Self::Hours(_)) {
            text.color(FLOAT_STATE)
        } else {
            text
        }
    }
    pub fn explanation(&self) -> String {
        match self {
            Self::Hours(_) => format!(
                "{} (working hours from the stored calculation)",
                self.text()
),
            Self::NotCalculated => {
                "No current calculated value. Schedule the project to calculate float.".into()
            }
            Self::NotApplicable => "Float is not applicable to completed activities.".into(),
            Self::NotAggregated => "WBS float is not aggregated from activity values.".into(),
            Self::Hidden => String::new(),
        }
    }
}
#[derive(Clone)]
pub struct Row {
    pub estimates: BTreeMap<sam_domain::layouts::ActivityColumn, String>,
    pub id: String,
    pub name: String,
    pub duration: String,
    pub start: String,
    pub finish: String,
    pub group: bool,
    pub depth: usize,
    pub critical: bool,
    pub milestone: bool,
    pub actual_start: bool,
    pub actual_finish: bool,
    pub remaining_start: String,
    pub total_float: FloatValue,
}
impl Row {
    pub fn estimate_text(&self, column: sam_domain::layouts::ActivityColumn) -> Option<String> {
        // Labor units in the user's Units Format (fmtsweep), as the standard behaviour shows ETC on bar labels and in the Network view.
        self.estimates.get(&column).map(|value| crate::rate_display::units(value))
    }
}
#[derive(Default)]
pub struct Rows {
    /// What the table and chart work out once about these rows (dates, row positions, relationship ends) and keep until
    /// the rows are rebuilt (r23-speed). A copy of the rows starts with none.
    pub view: ViewCache,
    pub items: Vec<Row>,
    pub links: Vec<(String, String)>,
    /// Which ends each link joins, by its place in `links`; a link without an entry runs from finish to start.
    pub link_ends: Vec<crate::task_sheet::Ends>,
    /// For a layout with `task_list`: the number of each summary row, as the outline counts it (task_sheet::outline).
    pub outline: BTreeMap<String, String>,
    /// For bars with their resources beside them, and for `task_bars`: the names, the share done (0 to 1) and the deadlines by activity ID.
    pub resources: BTreeMap<String, String>,
    pub done: BTreeMap<String, f64>,
    pub deadlines: BTreeMap<String, String>,
    /// Links that drive their successor (predecessor ID, successor ID), and whether the schedule
    /// says which links drive at all; when it does not, every line is drawn alike.
    pub driving: std::collections::BTreeSet<(String, String)>,
    pub driving_known: bool,
    pub data_date: String,
    /// Project baseline planned dates by activity ID (start, finish), for the baseline bar.
    pub baselines: BTreeMap<String, (String, String)>,
    /// Why no baseline bar is drawn, in words, when the layout asks for one.
    pub baseline_notice: Option<String>,
    /// Said when the project's critical method is Longest Path and its last Schedule did not
    /// calculate membership (the engine's reason). No bar is critical then; nothing is saved by it.
    pub critical_notice: Option<String>,
    /// Summary bar span (start, finish) of a group heading by row ID, for layouts. The heading's
    /// own start and finish stay empty so the table shows no aggregate dates.
    pub summaries: BTreeMap<String, (String, String)>,
    /// Dates by activity ID for the early, late, secondary and tertiary baseline bars
    /// (BarKind::Early, Late, SecondaryBaseline, TertiaryBaseline), as (start, finish).
    pub spans: BTreeMap<sam_domain::layouts::BarKind, BTreeMap<String, (String, String)>>,
    /// IDs of Level of Effort activities.
    pub loe: std::collections::BTreeSet<String>,
    /// Each activity's calendar as day, week, month and year minutes (rate_display::calendar_span), so the table shows
    /// its durations in days of that calendar when Admin Preferences say so.
    pub calendar_spans: BTreeMap<String, [i64; 4]>,
    /// The project's ID, which the WBS window shows as its top element's code (r28 walk A1: it showed the internal "ROOT").
    pub project_id: String,
    /// The ID the project's own file gives it, where a copy or a new Project ID changed it (`source_project_code`).
    pub file_project: String,
    /// Bar necking (Bar Settings > Bar Necking Settings; r8 look): each activity's calendar by ID, the resolved
    /// calendars once each, and the suspend and resume dates of a suspended activity.
    pub activity_calendar: BTreeMap<String, String>,
    pub nonwork_calendars: BTreeMap<String, sam_domain::schedule::Calendar>,
    /// The project's default calendar, resolved: the chart shades the days it does not work.
    pub project_calendar: Option<std::sync::Arc<sam_domain::schedule::Calendar>>,
    pub suspended: BTreeMap<String, (String, String)>,
    /// Each activity's Remaining Duration as the table shows it (the user's Duration Format), for the Remaining Duration
    /// cell of the standard Activity Network box template.
    pub remaining: BTreeMap<String, String>,
    /// The rows a collapsed grouping band hides, by the band's row ID: The standard Bars > Bar Settings > Show bar when
    /// collapsed draws their bars on the band.
    pub collapsed: BTreeMap<String, Vec<Row>>,
    /// IDs of the project's Cost activity fields, whose custom columns show money in the user's Currency format
    /// (fmtsweep).
    pub cost_fields: BTreeSet<String>,
    /// % Complete by activity ID (0 to 1), filled only while the layout's progress line connects % Complete points
    ///.
    pub percent: BTreeMap<String, f64>,
    /// Baseline or Primary Baseline), by activity ID; filled only while the progress line is shown.
    pub progress_baselines: BTreeMap<String, (String, String)>,
    pub notes: BTreeMap<(String, String), String>,
    /// Shift sight lines.
    pub tick_sources: crate::gantt_bars::TickSources,
}
impl std::fmt::Debug for Rows {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "Rows({})", self.items.len()) }
}

/// The rows a table shows: all of the shown rows, or the few that a quick-find text keeps.
enum Items<'a> {
    All(&'a [Row]),
    Some(Vec<&'a Row>),
}
impl<'a> Items<'a> {
    fn len(&self) -> usize {
        match self { Items::All(all) => all.len(), Items::Some(some) => some.len() }
    }
    fn at(&self, i: usize) -> &Row {
        match self { Items::All(all) => &all[i], Items::Some(some) => some[i] }
    }
    fn iter(&self) -> Box<dyn Iterator<Item = &Row> + '_> {
        match self { Items::All(all) => Box::new(all.iter()), Items::Some(some) => Box::new(some.iter().copied()) }
    }
}

/// The ends of the relationship lines among the rows, as row positions, with what finds the lines that touch a range of
/// rows without looking at every line (r23-speed).
struct LinkIndex {
    /// (predecessor row, successor row, position in `Rows::links`), in the order of `Rows::links`.
    ends: Vec<(u32, u32, u32)>,
    /// Compressed lists: `touching[start[r]..start[r + 1]]` are the `ends` positions with an end in row r.
    start: Vec<u32>,
    touching: Vec<u32>,
    /// The `ends` positions ordered by their upper row, then 256 at a time with the largest lower row of each block, to find
    /// the lines that run across a range from above it to below it.
    by_upper: Vec<u32>,
    block_lowest: Vec<u32>,
    upper_of: Vec<u32>,
}
const LINK_BLOCK: usize = 256;
impl LinkIndex {
    fn build(links: &[(String, String)], row_of: &HashMap<String, u32>, rows: usize) -> Self {
        let mut ends = Vec::with_capacity(links.len());
        for (k, (pred, succ)) in links.iter().enumerate() {
            if let (Some(&p), Some(&s)) = (row_of.get(pred), row_of.get(succ)) {
                ends.push((p, s, k as u32));
            }
        }
        let mut count = vec![0u32; rows + 1];
        for &(p, s, _) in &ends {
            count[p as usize] += 1;
            if s != p { count[s as usize] += 1; }
        }
        let mut start = vec![0u32; rows + 1];
        for r in 0..rows { start[r + 1] = start[r] + count[r]; }
        let mut fill = start.clone();
        let mut touching = vec![0u32; start[rows] as usize];
        for (i, &(p, s, _)) in ends.iter().enumerate() {
            touching[fill[p as usize] as usize] = i as u32;
            fill[p as usize] += 1;
            if s != p {
                touching[fill[s as usize] as usize] = i as u32;
                fill[s as usize] += 1;
            }
        }
        // Lines ordered by their upper row (the smaller row number).
        let upper = |i: u32| ends[i as usize].0.min(ends[i as usize].1);
        let lower = |i: u32| ends[i as usize].0.max(ends[i as usize].1);
        let mut by_upper: Vec<u32> = (0..ends.len() as u32).collect();
        by_upper.sort_by_key(|&i| upper(i));
        let block_lowest = by_upper.chunks(LINK_BLOCK).map(|c| c.iter().map(|&i| lower(i)).max().unwrap_or(0)).collect();
        let upper_of = by_upper.iter().map(|&i| upper(i)).collect();
        Self { ends, start, touching, by_upper, block_lowest, upper_of }
    }
    /// The positions in `ends`, in line order, of the lines the original loop drew for the rows `range`: every line with an end
    /// in the range, and every line with one end above the range and the other below it.
    fn drawn_for(&self, range: &std::ops::Range<usize>) -> Vec<u32> {
        let mut out: Vec<u32> = Vec::new();
        let rows = self.start.len().saturating_sub(1);
        for r in range.start..range.end.min(rows) {
            out.extend_from_slice(&self.touching[self.start[r] as usize..self.start[r + 1] as usize]);
        }
        // Lines from above to below: upper row before the range, lower row after it.
        let above = self.upper_of.partition_point(|&u| (u as usize) < range.start);
        let lowest_needed = range.end as u32;
        for (b, chunk) in self.by_upper[..above].chunks(LINK_BLOCK).enumerate() {
            if self.block_lowest[b] < lowest_needed { continue; }
            for &i in chunk {
                let (p, s, _) = self.ends[i as usize];
                if p.max(s) >= lowest_needed { out.push(i); }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// Worked out once for a set of rows and kept with them: the parsed dates, where each row is, the longest name, and the lines
/// between rows. The table and chart read these every frame instead of rebuilding them (r23-speed).
pub struct ViewIndex {
    id: u64,
    first: Option<NaiveDateTime>,
    last: Option<NaiveDateTime>,
    longest_name: usize,
    row_of: HashMap<String, u32>,
    /// Each row's start and finish, read from their text once.
    dates: Vec<(Option<NaiveDateTime>, Option<NaiveDateTime>)>,
    report_of: HashMap<String, u32>,
    links: std::cell::OnceCell<LinkIndex>,
}
fn next_view_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
impl ViewIndex {
    fn build(items: &Items, report: Option<&sam_commands::ActivityReport>) -> Self {
        let n = items.len();
        let mut dates = Vec::with_capacity(n);
        let mut row_of = HashMap::with_capacity(n);
        let (mut first, mut last): (Option<NaiveDateTime>, Option<NaiveDateTime>) = (None, None);
        let mut longest_name = 1;
        for (i, r) in items.iter().enumerate() {
            let (a, b) = (date(&r.start), date(&r.finish));
            if let Some(a) = a { first = Some(first.map_or(a, |f| f.min(a))); }
            if let Some(b) = b { last = Some(last.map_or(b, |l| l.max(b))); }
            dates.push((a, b));
            if !r.group {
                longest_name = longest_name.max(r.name.chars().count());
                row_of.insert(r.id.clone(), i as u32);
            }
        }
        let report_of = report
.into_iter()
.flat_map(|r| r.rows.iter())
.enumerate()
.map(|(i, r)| (r.activity_id.clone(), i as u32))
.collect();
        Self { id: next_view_id(), first, last, longest_name, row_of, dates, report_of, links: std::cell::OnceCell::new() }
    }
}
/// The kept [`ViewIndex`] of a set of rows. It is only reused for the same rows and report (the rows are rebuilt, with an
/// empty cache, whenever a project or layout change reaches them); a copy of the rows starts empty.
#[derive(Default)]
pub struct ViewCache(std::cell::RefCell<Option<((usize, usize, usize, usize), Arc<ViewIndex>)>>);

/// A layout report's rows by activity ID, looked up in the index kept with the rows.
struct ReportRows<'a> {
    report: Option<&'a sam_commands::ActivityReport>,
    by_id: &'a HashMap<String, u32>,
}
impl<'a> ReportRows<'a> {
    fn get(&self, id: &str) -> Option<&'a sam_commands::ActivityReportRow> {
        self.by_id.get(id).and_then(|&i| self.report?.rows.get(i as usize))
    }
}
impl std::ops::Index<&str> for ReportRows<'_> {
    type Output = sam_commands::ActivityReportRow;
    fn index(&self, id: &str) -> &Self::Output {
        self.get(id).unwrap_or_else(|| panic!("no report row for {id}"))
    }
}
fn date(s: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").ok()
}
/// Plain words for a stored type token, including the ones the shared labels do not cover
/// (level_of_effort, wbs_summary, fixed_units).
pub fn catalog_value_label(value: &str) -> String {
    let known = crate::theme::display_value(value);
    if known != value || !value.contains('_') {
        return known;
    }
    value
.split('_')
.map(|word| {
            if word == "wbs" {
                "WBS".to_owned()
            } else if word == "of" {
                word.to_owned()
            } else {
                let mut chars = word.chars();
                chars.next().map_or_else(String::new, |f| f.to_uppercase().collect::<String>() + chars.as_str())
            }
        })
.collect::<Vec<_>>()
.join(" ")
}
/// A stored project date ("2026-11-02 08:00") as every table, bar label, Details tab and print shows it: in the user's
/// Duration Format bug), with the standard " A" after an actual date. The standard default hides the time; SAM's "dd-Mon-yy HH:MM"
/// stays until the preferences are loaded. Blank when there is no date as expected.
pub fn display_date(s: &str, actual: bool) -> String {
    display_date_with(s, actual, false)
}

/// As [`display_date`], always with the time of day: SAM's messages about times (a constraint rounded to a working
/// time, an allocation window), which say nothing without it.
pub fn display_date_time(s: &str, actual: bool) -> String {
    display_date_with(s, actual, true)
}

fn display_date_with(s: &str, actual: bool, always_time: bool) -> String {
    let Some(d) = date(s) else { return String::new() };
    let mut text = match crate::rate_display::date_format() {
        Some(mut dates) => {
            dates.show_time |= always_time;
            let parts = sam_domain::user_preferences::DateParts {
                year: d.year(), month: d.month(), day: d.day(),
                hour: chrono::Timelike::hour(&d), minute: chrono::Timelike::minute(&d),
            };
            sam_domain::user_preferences::format_date(parts, &dates, true).unwrap_or_else(|_| d.format("%d-%b-%y %H:%M").to_string())
        }
        None => d.format("%d-%b-%y %H:%M").to_string(),
    };
    text = crate::lang::day(text);
    if actual {
        text.push_str(" A");
    }
    text
}
#[allow(dead_code)]
pub fn bar_spans(row: &Row, data_date: &str) -> Vec<(String, String, Color32)> {
    if row.group {
        return vec![(row.start.clone(), row.finish.clone(), INK)];
    }
    let mut spans = Vec::new();
    if row.actual_start {
        let end = if row.actual_finish {
            row.finish.as_str()
        } else {
            data_date
        };
        if date(&row.start).zip(date(end)).is_some_and(|(a, b)| b >= a) {
            spans.push((row.start.clone(), end.into(), ACTUAL));
        }
    }
    if !row.actual_finish {
        spans.push((
            if row.actual_start {
                row.remaining_start.clone()
            } else {
                row.start.clone()
            },
            row.finish.clone(),
            if row.critical { CRITICAL } else { REMAINING },
));
    }
    spans
}
/// The days off in the `days` from `start`, as runs counted in days from it: the project calendar's own days off and holidays (a week of
/// Sunday to Thursday shades Friday and Saturday), or Saturday and Sunday without a calendar.
pub(crate) fn nonwork_days(calendar: Option<&sam_domain::schedule::Calendar>, start: chrono::NaiveDateTime, days: i64) -> Vec<(f32, f32)> {
    let text = |t: chrono::NaiveDateTime| t.format("%Y-%m-%d %H:%M").to_string();
    if let Some(end) = start.checked_add_signed(chrono::Duration::days(days))
        && let Some(spans) = calendar.and_then(|c| sam_engine::compat::nonwork_spans(c, &text(start), &text(end)).ok())
    {
        let at = |s: &str| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").ok().map(|t| ((t - start).num_minutes() as f32 / 1440.).clamp(0., days as f32));
        return spans.iter().filter_map(|[a, b]| Some((at(a)?, at(b)?))).filter(|(a, b)| b > a).collect();
    }
    let mut runs: Vec<(f32, f32)> = Vec::new();
    for day in 0..days {
        if start.checked_add_signed(chrono::Duration::days(day)).is_some_and(|d| d.weekday().number_from_monday() > 5) {
            match runs.last_mut() {
                Some(run) if run.1 == day as f32 => run.1 += 1.,
                _ => runs.push((day as f32, day as f32 + 1.)),
            }
        }
    }
    runs
}

type ShadedDays = (Option<std::sync::Arc<sam_domain::schedule::Calendar>>, chrono::NaiveDateTime, i64, std::sync::Arc<Vec<(f32, f32)>>);

/// `nonwork_days`, kept until the calendar or the dates shown change.
fn shaded_days(ctx: &egui::Context, calendar: Option<&std::sync::Arc<sam_domain::schedule::Calendar>>, start: chrono::NaiveDateTime, days: i64) -> std::sync::Arc<Vec<(f32, f32)>> {
    let id = egui::Id::new("gantt-nonwork-days");
    if let Some((held, at, count, runs)) = ctx.data(|d| d.get_temp::<ShadedDays>(id)) {
        let same = match (&held, calendar) {
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same && at == start && count == days {
            return runs;
        }
    }
    let runs = std::sync::Arc::new(nonwork_days(calendar.map(AsRef::as_ref), start, days));
    ctx.data_mut(|d| d.insert_temp::<ShadedDays>(id, (calendar.cloned(), start, days, runs.clone())));
    runs
}

pub fn from_state(state: &ProjectState) -> Rows {
    let d = &state.document;
    let mut out = Rows {
        data_date: d.input.project.data_date.clone(),
        project_calendar: d.input.resolved(&d.input.calendar).ok().map(std::sync::Arc::new),
        file_project: d.source_project_code().to_owned(),
..Rows::default()
    };
    if let Ok((definitions, _)) = sam_domain::activity_udf::edit_document(d) {
        out.cost_fields = definitions.into_iter()
.filter(|f| f.data_type == sam_domain::activity_udf::DataType::Cost)
.map(|f| f.id)
.collect();
    }
    if d.settings.critical_method == "longest_path" {
        out.critical_notice = state.display_calculation().and_then(|c| {
            c.activities
.iter()
.find(|a| a.values.get("sam_longest_path_v1").map(String::as_str) == Some("not_calculated"))
.map(|a| {
                    a.values
.get("sam_longest_path_reason_v1")
.cloned()
.unwrap_or_else(|| "Longest Path membership is not calculated for this schedule.".into())
                })
        });
    }
    let results: BTreeMap<_, _> = state
.display_calculation()
.into_iter()
.flat_map(|c| c.activities.iter())
.map(|a| (a.key.activity.as_str(), &a.values))
.collect();
    fn visit(
        id: &str,
        depth: usize,
        state: &ProjectState,
        results: &BTreeMap<&str, &BTreeMap<String, String>>,
        by_wbs: &HashMap<&str, Vec<&sam_domain::schedule::Activity>>,
        out: &mut Rows,
) {
        let d = &state.document;
        let group = out.items.len();
        out.items.push(Row {
            estimates: Default::default(),
            id: id.into(),
            name: d.wbs_names[id].clone(),
            duration: String::new(),
            start: String::new(),
            finish: String::new(),
            group: true,
            depth,
            critical: false,
            milestone: false,
            actual_start: false,
            actual_finish: false,
            remaining_start: String::new(),
            total_float: FloatValue::NotAggregated,
        });
        for a in by_wbs.get(id).into_iter().flatten().copied() {
            if let Some(calendar) = d.input.calendar_by_id(&a.calendar) {
                out.calendar_spans.insert(a.id.clone(), crate::rate_display::calendar_span(calendar));
                out.activity_calendar.insert(a.id.clone(), calendar.id.clone());
                if !out.nonwork_calendars.contains_key(&calendar.id) {
                    if let Ok(resolved) = d.input.resolved(calendar) {
                        out.nonwork_calendars.insert(calendar.id.clone(), resolved);
                    }
                }
            }
            if let (Some(from), Some(to)) = (&a.suspend_date, &a.resume_date) {
                out.suspended.insert(a.id.clone(), (from.clone(), to.clone()));
            }
            // A completed activity has none left; one not started yet keeps its Original Duration.
            let remaining = match (&a.remaining_duration_hours, a.status.as_str()) {
                (_, "completed") => sam_domain::schedule::Hours::from_whole(0),
                (Some(h), _) => *h,
                (None, _) => a.duration_hours,
            };
            out.remaining.insert(a.id.clone(), crate::rate_display::activity_duration(d, a, remaining));
            let value = |key: &str| {
                results
.get(a.id.as_str())
.and_then(|r| r.get(key))
.cloned()
.unwrap_or_default()
            };
            out.items.push(Row {
                estimates: Default::default(),
                id: a.id.clone(),
                name: d.activity_names[&a.id].clone(),
                duration: crate::rate_display::activity_duration(d, a, a.duration_hours),
                start: a
.actual_start
.clone()
.unwrap_or_else(|| value("early_start_date")),
                finish: a
.actual_finish
.clone()
.unwrap_or_else(|| value("early_end_date")),
                actual_start: a.actual_start.is_some(),
                actual_finish: a.actual_finish.is_some(),
                remaining_start: value("early_start_date"),
                total_float: FloatValue::activity(
                    &value("total_float_hr_cnt"),
                    a.status == "completed",
),
                group: false,
                depth: depth + 1,
                critical: if d.settings.critical_method == "longest_path" {
                    value("sam_longest_path_v1") == "Y"
                } else { d.settings.critical_method == "total_float"
                    && sam_domain::work_time::parse_minutes(&value("total_float_hr_cnt"))
.is_ok_and(|minutes| minutes <= i64::from(d.settings.critical_threshold_hours) * 60) },
                milestone: matches!(
                    a.activity_type.as_str(),
                    "start_milestone" | "finish_milestone"
),
            });
        }
        for w in d
.input
.wbs
.iter()
.filter(|w| w.parent.as_deref() == Some(id))
        {
            visit(&w.id, depth + 1, state, results, by_wbs, out);
        }
        out.items[group].start = out.items[group + 1..]
.iter()
.filter(|r| !r.start.is_empty())
.map(|r| r.start.clone())
.min()
.unwrap_or_default();
        out.items[group].finish = out.items[group + 1..]
.iter()
.filter(|r| !r.finish.is_empty())
.map(|r| r.finish.clone())
.max()
.unwrap_or_default();
    }
    // The activities of each WBS element in their order, listed once (each element used to scan every activity).
    let mut by_wbs: HashMap<&str, Vec<&sam_domain::schedule::Activity>> = HashMap::new();
    for a in &d.input.activities {
        by_wbs.entry(a.wbs.as_str()).or_default().push(a);
    }
    for w in d.input.wbs.iter().filter(|w| w.parent.is_none()) {
        visit(&w.id, 0, state, &results, &by_wbs, &mut out);
    }
    {
        use sam_domain::layouts::BarKind;
        let (mut early, mut late, mut float) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        for a in &d.input.activities {
            let value = |key: &str| results.get(a.id.as_str()).and_then(|r| r.get(key)).cloned().unwrap_or_default();
            if a.activity_type == "level_of_effort" {
                out.loe.insert(a.id.clone());
            }
            let (es, ef, ls, lf) = (value("early_start_date"), value("early_end_date"), value("late_start_date"), value("late_end_date"));
            if !es.is_empty() && !ef.is_empty() {
                early.insert(a.id.clone(), (es, ef.clone()));
            }
            if !ef.is_empty() && !lf.is_empty() && lf > ef && a.status != "completed" {
                // Total float drawn from early finish to late finish (GANTT-3); none when late is not later.
                float.insert(a.id.clone(), (ef.clone(), lf.clone()));
            }
            if !ls.is_empty() && !lf.is_empty() {
                late.insert(a.id.clone(), (ls, lf));
            }
        }
        out.spans.insert(BarKind::Early, early);
        out.spans.insert(BarKind::Late, late);
        out.spans.insert(BarKind::TotalFloat, float);
    }
    out.links = d
.input
.relationships
.iter()
.map(|r| (r.predecessor.clone(), r.successor.clone()))
.collect();
    out.link_ends = d.input.relationships.iter().map(|r| crate::task_sheet::Ends::of(&r.relationship_type)).collect();
    if let Some(calc) = state.display_calculation() {
        for a in &calc.activities {
            if let Some(v) = a.values.get(sam_engine::compat::driving_flag::DRIVING_PREDS_KEY) {
                out.driving_known = true;
                for pred in sam_engine::compat::driving_flag::driving_predecessors(v) {
                    out.driving.insert((pred.to_owned(), a.key.activity.clone()));
                }
            }
        }
    }
    out
}
pub struct Selection {
    pub id: String,
    pub group: bool,
    pub blank: bool,
    pub edit: bool,
    pub context: Option<crate::menus::Cmd>,
    pub modifiers: egui::Modifiers,
    pub secondary: bool,
    pub toggle_group: bool,
}
pub fn context_entries(ui: &mut egui::Ui, entries: &[crate::menus::Entry], selected: &mut Option<crate::menus::Cmd>, groups_available: bool) {
    context_entries_with_paste(ui, entries, selected, None, groups_available, false, true);
}
pub fn resource_context_entries(ui: &mut egui::Ui, entries: &[crate::menus::Entry], selected: &mut Option<crate::menus::Cmd>, details_visible: bool, can_edit: bool) {
    context_entries_with_paste(ui, entries, selected, None, false, details_visible, can_edit);
}
pub fn context_entries_with_paste(ui: &mut egui::Ui, entries: &[crate::menus::Entry], selected: &mut Option<crate::menus::Cmd>, can_paste: Option<bool>, groups_available: bool, details_visible: bool, can_edit: bool) {
    if read_only(ui.ctx()) {
        ui.add_enabled(false, egui::Label::new(tr("This view is read-only.")));
        return;
    }
    // A right-click menu taller than the window scrolls, like the main menus (theme::menu_scroll).
    crate::theme::menu_scroll(ui, |ui| context_rows(ui, entries, selected, can_paste, groups_available, details_visible, can_edit));
}
fn context_rows(ui: &mut egui::Ui, entries: &[crate::menus::Entry], selected: &mut Option<crate::menus::Cmd>, can_paste: Option<bool>, groups_available: bool, details_visible: bool, can_edit: bool) {
    for entry in entries {
        // Rows the browser never offers (menus::browser_off) are left out here as in the main menus.
        if crate::menus::entry_hidden(entry) { continue; }
        match *entry {
            crate::menus::Entry::Item { caption, shortcut, cmd, .. } => {
                let caption = crate::menus::caption_for(cmd, caption);
                let shortcut = crate::menus::shortcut_for(cmd, shortcut);
                let enabled = (cmd != crate::menus::Cmd::PasteActivities || can_paste.unwrap_or(true))
                    && (cmd != crate::menus::Cmd::Add || can_edit)
                    && (!matches!(cmd, crate::menus::Cmd::ExpandAll | crate::menus::Cmd::CollapseAll | crate::menus::Cmd::CollapseTo) || groups_available);
                let clicked = if cmd == crate::menus::Cmd::ToggleHints {
                    let mut checked = crate::theme::hints_enabled(ui.ctx());
                    ui.add_enabled(enabled, egui::Checkbox::new(&mut checked, told(caption))).clicked()
                } else if cmd == crate::menus::Cmd::ToggleDetails {
                    let mut checked = details_visible;
                    ui.add_enabled(enabled, egui::Checkbox::new(&mut checked, told(caption))).clicked()
                } else if cmd == crate::menus::Cmd::LineNumbers {
                    // ticks Line Numbers when they are shown.
                    let mut checked = ui.ctx().data(|d| d.get_temp::<bool>(egui::Id::unique("sam-context-line-numbers"))).unwrap_or(false);
                    ui.add_enabled(enabled, egui::Checkbox::new(&mut checked, told(caption))).clicked()
                } else {
                    // right-click menus drew captions only).
                    let icon = match crate::icons::for_command(cmd, caption, entries) {
                        Some(icon) => crate::icons::atom(icon, 16.),
                        None => crate::icons::blank(16.),
                    };
                    let mut button = egui::Button::new((icon, caption));
                    if let Some(key) = shortcut { button = button.shortcut_text(crate::menus::key_label(key)); }
                    ui.add_enabled(enabled, button).clicked()
                };
                if clicked { *selected = Some(cmd); ui.close(); }
            }
            crate::menus::Entry::Menu(caption, sub) => { ui.menu_button((crate::icons::blank(16.), caption), |ui| context_entries_with_paste(ui, sub, selected, can_paste, groups_available, details_visible, can_edit)); }
            crate::menus::Entry::Separator => { crate::kit::rule(ui); }
        }
    }
}
/// Prefix of a multi-level group row's id; such a row names no WBS and no activity.
pub const GROUP_ROW_PREFIX: &str = "grp:";
/// Stable identity of a group heading: its level and the raw values down to it.
pub fn group_row_id(group: &sam_commands::ReportGroupRow) -> String {
    format!("{GROUP_ROW_PREFIX}{}:{}", group.level, group.key.join("/"))
}
/// A group band's heading as the reference shows it (Group and Sort > Group By Options > Show; r17): the level's title, the
/// value's ID or code and its name, those the level shows; the name alone by default.
fn group_row_name(group: &sam_commands::ReportGroupRow, level: Option<&sam_domain::layouts::GroupLevel>) -> String {
    let id = group.key.last().map(String::as_str).unwrap_or_default();
    match level {
        Some(level) => level.band_caption(id, &group.label),
        None => group.label.clone(),
    }
}

/// The row ID of the Grand Totals band (Group and Sort > Show Grand Totals; r17).
pub const GRAND_TOTAL_ID: &str = "sam-grand-total";
/// One cell of a group heading in plain words: the total with the rule that made it.
fn group_total_text(column: sam_domain::layouts::ActivityColumn, total: &str, rule: Option<&str>) -> String {
    use sam_domain::layouts::ColumnKind;
    let value = match column.kind() {
        _ if rule == Some("count") => return format!("{total} with a value"),
        ColumnKind::Date => display_date(total, false),
        // A duration or float total in the user's Duration Format.
        ColumnKind::Hours => crate::rate_display::hours_text(total, None),
        // Labor units totals in the user's Units Format (fmtsweep).
        ColumnKind::ExactHours => crate::rate_display::units(total),
        _ => format!("{total}h"),
    };
    match rule {
        Some("sum") => format!("{value} total"),
        Some("lowest") => format!("{value} lowest"),
        Some("earliest") => format!("earliest {value}"),
        Some("latest") => format!("latest {value}"),
        Some("highest") => format!("{value} highest"),
        _ => value,
    }
}
/// The layout's band font of a group heading (by its level) or a WBS band (by its depth), when the layout keeps the standard
/// Levels (printlane). The printout reads the same.
pub fn band_font_of<'a>(report: &'a sam_commands::ActivityReport, row: &Row) -> Option<&'a sam_domain::layouts::TextFont> {
    if !row.group || report.layout.band_fonts.is_empty() {
        return None;
    }
    let level = report.group_rows.iter().find(|g| group_row_id(g) == row.id).map_or(row.depth, |g| g.level);
    report.layout.band_fonts.get(level)
}
/// SAM's band colour of a grouping level (or WBS depth) when the layout chooses none: light, one per level, in SAM's own
/// tones (slate, green, copper, lavender, sand, then again). None is blue, which means selected.
pub fn default_band(level: usize) -> egui::Color32 {
    const BANDS: [egui::Color32; 5] = [
        egui::Color32::from_rgb(211, 219, 227),
        egui::Color32::from_rgb(214, 238, 222),
        egui::Color32::from_rgb(250, 228, 207),
        egui::Color32::from_rgb(232, 225, 245),
        egui::Color32::from_rgb(241, 236, 212),
    ];
    BANDS[level % BANDS.len()]
}

/// The colour a row is tinted by a version 5 layout: the highlight of a highlighting filter, or the
/// band of a group level. None for every other row.
fn row_tint(
    report: Option<&sam_commands::ActivityReport>,
    row: &Row,
    report_rows: &ReportRows,
) -> Option<egui::Color32> {
    let report = report?;
    let parse = |hex: &str| {
        let n = u32::from_str_radix(hex.strip_prefix('#')?, 16).ok()?;
        Some(egui::Color32::from_rgba_unmultiplied((n >> 16) as u8, (n >> 8) as u8, n as u8, 90))
    };
    if row.group {
        // The layout's Levels colour paints the band in full, as the standard behaviour shows it (printlane); else the level's band
        // colour as a tint.
        if let Some(back) = band_font_of(report, row).and_then(|f| f.back.as_deref()).and_then(crate::compat_pickers::parse_hex) {
            return Some(crate::compat_pickers::rgb(back));
        }
        let group = report.group_rows.iter().find(|g| group_row_id(g) == row.id);
        if let Some(colour) = group.and_then(|g| g.band.as_deref()).and_then(parse) {
            return Some(colour);
        }
        if report.layout.table.task_list { return None; }
        // No colour chosen: SAM's own colour of the level (or of the WBS depth), one per level as the reference colours its
        // levels.
        return Some(default_band(group.map_or(row.depth, |g| g.level)));
    }
    if !report_rows.get(row.id.as_str())?.highlighted {
        return None;
    }
    let filter = report.layout.applied_filter()?;
    parse(filter.highlight_color.as_deref().unwrap_or("#FFE066"))
}
/// Reuse the shared report's exact order/filter/group identity. WBS summaries have no invented totals.
/// The WBS window's rows: the WBS elements of the Activities rows (depth-first, each element followed by what is under
/// it), each showing the lowest total float of the unfinished activities under it, as the Activities window's WBS bands
/// do, or nothing before a schedule (r28 walk A3: every element read "Not totalled").
pub fn wbs_window_rows(items: &[Row]) -> Vec<Row> {
    let mut out = Vec::new();
    for (i, row) in items.iter().enumerate().filter(|(_, r)| r.group) {
        let mut lowest: Option<(f64, String)> = None;
        for below in items[i + 1..].iter().take_while(|r| r.depth > row.depth) {
            if let (false, FloatValue::Hours(value)) = (below.group, &below.total_float)
                && let Ok(v) = value.parse::<f64>()
                && lowest.as_ref().is_none_or(|(least, _)| v < *least)
            {
                lowest = Some((v, value.clone()));
            }
        }
        let mut element = row.clone();
        element.total_float = lowest.map_or(FloatValue::NotCalculated, |(_, value)| FloatValue::Hours(value));
        out.push(element);
    }
    out
}

pub fn layout_rows(source: &Rows, report: &sam_commands::ActivityReport) -> Rows {
    let by_id: BTreeMap<_, _> = source
.items
.iter()
.filter(|r| !r.group)
.map(|r| (r.id.as_str(), r))
.collect();
    let mut items = Vec::new();
    let mut summaries = BTreeMap::new();
    if !report.group_rows.is_empty() {
        // Multi-level groups: a heading before the first row of each group, headings of
        // deeper levels after their parent, and every activity below the deepest level.
        let depth = report.layout.group_by.len();
        let mut next = 0;
        for (index, r) in report.rows.iter().enumerate() {
            while next < report.group_rows.len() && report.group_rows[next].first_row == index {
                let group = &report.group_rows[next];
                items.push(Row {
                    estimates: Default::default(),
                    id: group_row_id(group),
                    name: group_row_name(group, report.layout.group_by.get(group.level)),
                    duration: String::new(),
                    start: String::new(),
                    finish: String::new(),
                    group: true,
                    depth: group.level,
                    critical: false,
                    milestone: false,
                    actual_start: false,
                    actual_finish: false,
                    remaining_start: String::new(),
                    total_float: FloatValue::NotAggregated,
                });
                summaries.insert(group_row_id(group), span_of(&report.rows[group.first_row..(group.first_row + group.count).min(report.rows.len())], &by_id));
                next += 1;
            }
            if let Some(row) = by_id.get(r.activity_id.as_str()) {
                let mut row = (*row).clone();
                row.depth = depth;
                items.push(row);
            }
        }
    } else if report.layout.grouping == sam_domain::layouts::ActivityGrouping::Wbs {
        // The source is a depth-first WBS tree with its siblings in the WBS's own order, as the shared report's rows are. Ancestors
        // and empty paste targets stay. (Up to 0.5.4 siblings went by the text of their code here: 10 before 9.)
        let mut path = Vec::<String>::new();
        let mut groups = Vec::<(Vec<String>, &Row)>::new();
        let mut path_of = BTreeMap::<&str, Vec<String>>::new();
        for group in source.items.iter().filter(|r| r.group) {
            path.truncate(group.depth);
            path.push(group.id.clone());
            groups.push((path.clone(), group));
            path_of.insert(group.id.as_str(), path.clone());
        }
        let mut activities = BTreeMap::<&str, Vec<&Row>>::new();
        for r in &report.rows {
            if let Some(row) = by_id.get(r.activity_id.as_str()) {
                activities.entry(&r.wbs_id).or_default().push(row);
            }
        }
        // Each group's summary span is read from per-WBS spans folded into the groups above them, once (every group used to
        // scan every report row: groups times activities).
        let mut direct: BTreeMap<&str, (Option<&str>, Option<&str>)> = BTreeMap::new();
        for r in &report.rows {
            if !path_of.contains_key(r.wbs_id.as_str()) { continue; }
            if let Some(row) = by_id.get(r.activity_id.as_str()) {
                let e = direct.entry(r.wbs_id.as_str()).or_default();
                if !row.start.is_empty() { e.0 = Some(e.0.map_or(row.start.as_str(), |m| m.min(row.start.as_str()))); }
                if !row.finish.is_empty() { e.1 = Some(e.1.map_or(row.finish.as_str(), |m| m.max(row.finish.as_str()))); }
            }
        }
        let mut folded: BTreeMap<&[String], (Option<&str>, Option<&str>)> = BTreeMap::new();
        for (wbs, (lo, hi)) in &direct {
            let p = &path_of[wbs];
            for k in 1..=p.len() {
                let e = folded.entry(&p[..k]).or_default();
                if let Some(lo) = lo { e.0 = Some(e.0.map_or(*lo, |m| m.min(*lo))); }
                if let Some(hi) = hi { e.1 = Some(e.1.map_or(*hi, |m| m.max(*hi))); }
            }
        }
        for (path, template) in groups {
            let mut group = template.clone();
            if !report.layout.table.task_list && activities.contains_key(template.id.as_str()) {
                // r28 walk A1: the band names the element by its WBS path as a scheduler reads it, the project's ID first and
                // the codes joined by dots ("MGCC.2 · Procurement"); the project's own node showed its internal ID ("ROOT / 2").
                // Each element by its own part of its code: whole codes said every step twice ("S27-01.ROOT.1.ROOT.1.1").
                use sam_domain::wbs::own_part;
                let shown: Vec<&str> = path.iter().enumerate().map(|(i, id)| match i {
                    0 => report.project_id.as_str(),
                    _ => own_part(id, &path[i - 1]).or_else(|| own_part(id, &source.file_project).filter(|_| i == 1)).unwrap_or(id),
                }).collect();
                group.name = format!("{} · {}", shown.join("."), group.name);
            }
            // The summary bar spans every activity under the group, nested groups included.
            let (lo, hi) = folded.get(path.as_slice()).copied().unwrap_or_default();
            summaries.insert(group.id.clone(), (lo.unwrap_or_default().to_owned(), hi.unwrap_or_default().to_owned()));
            group.start.clear(); group.finish.clear();
            let depth = group.depth;
            items.push(group);
            if let Some(rows) = activities.get(template.id.as_str()) {
                for row in rows {
                    let mut row = (*row).clone(); row.depth = depth + 1; items.push(row);
                }
            }
        }
    } else {
        for r in &report.rows {
            if let Some(row) = by_id.get(r.activity_id.as_str()) {
                let mut row = (*row).clone(); row.depth = 0; items.push(row);
            }
        }
    }
    let estimates: BTreeMap<_, _> = report.rows.iter().map(|r| (r.activity_id.as_str(), &r.estimates)).collect();
    for row in items.iter_mut().filter(|row| !row.group) {
        if let Some(values) = estimates.get(row.id.as_str()) {
            row.estimates = (*values).clone();
        }
    }
    // Group and Sort > Show Grand Totals (r17): one band over every row, first, with the whole list's totals.
    if report.grand_totals.is_some() && !items.is_empty() {
        summaries.insert(GRAND_TOTAL_ID.to_owned(), span_of(&report.rows, &by_id));
        items.insert(0, Row {
            estimates: Default::default(),
            id: GRAND_TOTAL_ID.to_owned(),
            name: "Grand Total".to_owned(),
            duration: String::new(),
            start: String::new(),
            finish: String::new(),
            group: true,
            depth: 0,
            critical: false,
            milestone: false,
            actual_start: false,
            actual_finish: false,
            remaining_start: String::new(),
            total_float: FloatValue::NotAggregated,
        });
    }
    let (items, outline) = if report.layout.table.task_list && report.group_rows.is_empty() { crate::task_sheet::outline(items) } else { (items, BTreeMap::new()) };
    Rows {
        items,
        outline,
        links: source.links.clone(),
        link_ends: source.link_ends.clone(),
        driving: source.driving.clone(),
        driving_known: source.driving_known,
        data_date: source.data_date.clone(),
        summaries,
        critical_notice: source.critical_notice.clone(),
        spans: source.spans.clone(),
        loe: source.loe.clone(),
        calendar_spans: source.calendar_spans.clone(),
        activity_calendar: source.activity_calendar.clone(),
        nonwork_calendars: source.nonwork_calendars.clone(),
        project_calendar: source.project_calendar.clone(),
        suspended: source.suspended.clone(),
        remaining: source.remaining.clone(),
        cost_fields: source.cost_fields.clone(),
..Rows::default()
    }
}

/// A custom column's cell (an activity code, field or code value) as the table shows it (fmtsweep): a date field in
/// the user's Dates format, a Cost field in the Currency format (the base currency: SAM keeps Cost fields without
/// one), every other value as held.
pub fn custom_text(value: Option<&str>, field: Option<&sam_domain::layout_fields::CustomField>, cost_fields: &BTreeSet<String>) -> String {
    use sam_domain::layout_fields::{FieldCompare, FieldSource};
    let Some(value) = value.filter(|v| !v.is_empty()) else { return String::new() };
    match field {
        Some(f) if f.compare == FieldCompare::Date => crate::rate_display::date(value),
        Some(f) if f.source == FieldSource::ActivityUdf && cost_fields.contains(&f.id) => {
            crate::rate_display::money(&crate::rate_display::base_currency(), value)
        }
        _ => value.to_owned(),
    }
}
/// Earliest start and latest finish of the activities a group heading covers (empty when none).
fn span_of(rows: &[sam_commands::ActivityReportRow], by_id: &BTreeMap<&str, &Row>) -> (String, String) {
    let found: Vec<_> = rows.iter().filter_map(|r| by_id.get(r.activity_id.as_str())).collect();
    (
        found.iter().filter(|r| !r.start.is_empty()).map(|r| r.start.clone()).min().unwrap_or_default(),
        found.iter().filter(|r| !r.finish.is_empty()).map(|r| r.finish.clone()).max().unwrap_or_default(),
)
}
/// How far each level of the outline stands in, in points.
const SHEET_INDENT: f32 = 14.;

/// A cell of an activity in the table of Microsoft Project, or None where it reads as everywhere else. Every task has both its dates
/// there, a milestone too, whose other date a report leaves out.
pub fn sheet_cell(column: sam_domain::layouts::ActivityColumn, cell: &sam_commands::ReportCell, row: &Row, span: Option<[i64; 4]>) -> Option<String> {
    use sam_domain::layouts::ActivityColumn as C;
    let own = cell.value.as_deref().unwrap_or_default();
    let value = match column {
        C::Start if own.is_empty() => row.start.as_str(),
        C::Finish if own.is_empty() => row.finish.as_str(),
        _ => own,
    };
    crate::task_sheet::cell_text(column, value, span)
}

/// A cell of a summary there: its number, its name, and what its rows come to.
pub fn sheet_band_cell(column: sam_domain::layouts::ActivityColumn, row: &Row, numbers: &BTreeMap<String, String>, total: Option<&str>) -> String {
    use sam_domain::layouts::{ActivityColumn as C, ColumnKind};
    match column {
        C::Id => numbers.get(&row.id).cloned().unwrap_or_default(),
        C::Name => row.name.clone(),
        C::TaskMode => "Auto Scheduled".to_owned(),
        _ => match (total, column.kind()) {
            (Some(total), ColumnKind::Date | ColumnKind::Hours) => crate::task_sheet::cell_text(column, total, None).unwrap_or_default(),
            (Some(total), _) => group_total_text(column, total, None),
            (None, _) => String::new(),
        },
    }
}

/// The signs of a cell side by side in its middle, their words as its hint.
fn paint_signs(ui: &mut egui::Ui, cell: Rect, column: sam_domain::layouts::ActivityColumn, words: &str, id: egui::Id) {
    let signs = crate::task_sheet::signs(column, words);
    if signs.is_empty() { return; }
    let (size, gap) = (14f32.min(cell.height() - 4.), 2.);
    let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(cell));
    let whole = signs.len() as f32 * (size + gap) - gap;
    let mut x = (cell.center().x - whole / 2.).max(cell.left() + 2.);
    for sign in &signs {
        let corner = Pos2::new(x, cell.center().y - size / 2.);
        for (points, [r, g, b]) in sign {
            painter.add(egui::Shape::convex_polygon(points.iter().map(|p| corner + Vec2::new(p[0], p[1]) * size).collect(), Color32::from_rgb(*r, *g, *b), Stroke::NONE));
        }
        x += size + gap;
    }
    let said = words.split(", ").map(|word| crate::lang::word(word).into_owned()).collect::<Vec<_>>().join(", ");
    ui.interact(cell, id, egui::Sense::hover()).with_hint(said);
}

/// The blue "i" that heads the column of the signs.
fn paint_information(painter: &egui::Painter, center: Pos2) {
    let ([r, g, b], parts) = crate::task_sheet::information();
    painter.circle_filled(center, 8., Color32::from_rgb(r, g, b));
    for (points, [r, g, b]) in parts {
        painter.add(egui::Shape::convex_polygon(points.iter().map(|p| center + Vec2::new(p[0] - 0.5, p[1] - 0.5) * 16.).collect(), Color32::from_rgb(r, g, b), Stroke::NONE));
    }
}

/// Paints one planned bar shape of a row (`gantt_bars::plan_row`) in the row's rectangle: the bar, marker or Bar
/// Style parts and its labels. Returns the x just after the drawn shape (where a notebook box goes). Shared by the
/// Gantt chart and the planner table's chart column.
pub fn paint_shape(bars: &egui::Painter, rect: Rect, shape: &crate::gantt_bars::Shape, options: &sam_domain::layouts::BarChartOptions) -> f32 {
    let cy = rect.center().y;
    let (x0, x1) = (rect.left() + shape.x0, rect.left() + shape.x1);
    let mid = cy + (shape.y0 + shape.y1) / 2.;
    let right = if shape.diamond {
        let center = Pos2::new(x0, mid);
        use sam_domain::layouts::BarShape as S;
        match shape.shape {
            S::Circle => {
                bars.circle_filled(center, 5., shape.color);
            }
            other => {
                let points = match other {
                    S::TriangleUp => vec![center + Vec2::new(-5., 5.), center + Vec2::new(0., -6.), center + Vec2::new(5., 5.)],
                    S::TriangleDown => vec![center + Vec2::new(-5., -5.), center + Vec2::new(5., -5.), center + Vec2::new(0., 6.)],
                    _ => vec![center + Vec2::new(-5., 0.), center + Vec2::new(0., -6.), center + Vec2::new(5., 0.), center + Vec2::new(0., 6.)],
                };
                bars.add(egui::Shape::convex_polygon(points, shape.color, Stroke::NONE));
            }
        }
        x0 + 7.
    } else if shape.styled {
        // The standard Bar Style: the bar's shape and pattern between its start and
        // finish endpoints, each endpoint in its own shape, colour and pattern.
        if let Some((a, b)) = crate::bar_style::middle_extent(shape.middle_shape, shape.y0, shape.y1) {
            for (from, to, thin) in crate::gantt_bars::neck_segments(x0, x1, &shape.neck.iter().map(|(p, q)| (rect.left() + p, rect.left() + q)).collect::<Vec<_>>()) {
                let (top, bottom) = if thin { let t = crate::gantt_bars::neck_thickness(b - a); (cy + (a + b - t) / 2., cy + (a + b + t) / 2.) } else { (cy + a, cy + b) };
                crate::bar_style::fill(
                    &bars,
                    Rect::from_min_max(Pos2::new(from, top), Pos2::new(to, bottom)),
                    if shape.rounded && !thin { 2. } else { 0. },
                    shape.pattern,
                    if thin { let [r, g, b] = crate::gantt_bars::neck_color([shape.color.r(), shape.color.g(), shape.color.b()]); Color32::from_rgb(r, g, b) } else { shape.color },
);
            }
        }
        let (hw, hh) = (5., (shape.y1 - shape.y0).max(6.) * 0.6);
        for (end, x) in [(shape.start, x0), (shape.end, x1)] {
            if let Some((code, color, pattern)) = end {
                crate::bar_style::end_shape(&bars, Pos2::new(x, mid), hw, hh, code, color, pattern);
            }
        }
        x1 + if shape.end.is_some() { hw + 2. } else { 0. }
    } else {
        // A necked bar (bar necking) is drawn thin across its nonwork stretches.
        for (from, to, thin) in crate::gantt_bars::neck_segments(x0, x1, &shape.neck.iter().map(|(p, q)| (rect.left() + p, rect.left() + q)).collect::<Vec<_>>()) {
            let (height, centre) = (shape.y1 - shape.y0, (shape.y0 + shape.y1) / 2.);
            let (top, bottom) = if thin { let t = crate::gantt_bars::neck_thickness(height); (cy + centre - t / 2., cy + centre + t / 2.) } else { (cy + shape.y0, cy + shape.y1) };
            bars.rect_filled(Rect::from_min_max(Pos2::new(from, top), Pos2::new(to, bottom)), if shape.rounded && !thin { 2. } else { 0. }, if thin { let [r, g, b] = crate::gantt_bars::neck_color([shape.color.r(), shape.color.g(), shape.color.b()]); Color32::from_rgb(r, g, b) } else { shape.color });
        }
        x1
    };
    for (text, side) in shape.label.iter().chain(shape.extra_labels.iter()) {
        use sam_domain::layouts::LabelSide as S;
        let lead = if shape.diamond { 7. } else if shape.styled && shape.start.is_some() { 7. } else { 0. };
        let (at, align) = match side {
            S::Right => (Pos2::new(right + 4., mid), Align2::LEFT_CENTER),
            S::Left => (Pos2::new(x0 - 4. - lead, mid), Align2::RIGHT_CENTER),
            S::Above => (Pos2::new(x0, cy + shape.y0 - 1.), Align2::LEFT_BOTTOM),
            S::Below => (Pos2::new(x0, cy + shape.y1 + 1.), Align2::LEFT_TOP),
            S::InsideStart => (Pos2::new(x0 + 2., mid), Align2::LEFT_CENTER),
            S::InsideEnd => (Pos2::new(x1 - 2., mid), Align2::RIGHT_CENTER),
        };
        // Bar Chart Options > General: Limit text label characters to.
        let galley = bars.layout_no_wrap(crate::bar_chart_options::limit_label(text, options).to_string(), crate::theme::font(crate::theme::CHART), INK);
        let area = align.anchor_size(at, galley.size());
        // A label beside or above a bar sits on a light backing so a line behind it (the data date, a sight line)
        // never cuts through the letters; a label inside the bar keeps the bar's colour behind it.
        if !matches!(side, S::InsideStart | S::InsideEnd) {
            bars.rect_filled(area.expand2(egui::vec2(2., 0.)), 2., crate::theme::CANVAS.gamma_multiply(0.9));
        }
        bars.galley(area.min, galley, INK);
    }
    right
}

#[cfg(any(test, feature = "test-state"))]
pub fn show(
    ui: &mut egui::Ui,
    rows: &Rows,
    selected: &str,
    projects: bool,
    filter: &str,
) -> Option<Selection> {
    show_layout(ui, rows, selected, None, None, projects, filter, None, false, false, 1., true, true, false, None, false, false, &BTreeSet::new(), None, None)
}
pub fn show_layout(
    ui: &mut egui::Ui,
    rows: &Rows,
    selected: &str,
    selected_activities: Option<&BTreeSet<String>>,
    selected_group: Option<&str>,
    projects: bool,
    filter: &str,
    report: Option<&sam_commands::ActivityReport>,
    activities: bool,
    wbs: bool,
    zoom: f32,
    relationship_lines: bool,
    show_chart: bool,
    line_numbers: bool,
    scroll_to: Option<&str>,
    clipboard_available: bool,
    details_visible: bool,
    collapsed_groups: &BTreeSet<String>,
    mut cells: Option<&mut crate::cell_edit::Grid>,
    // The Projects window's own chart, used when no Activities report
    // is given.
    chart: Option<&sam_domain::layouts::GanttSettings>,
) -> Option<Selection> {
    use sam_commands::ReportCellBasis as B;
    use sam_domain::layouts::ActivityColumn as C;
    use crate::cell_edit::{Column as K, Table as T};
    // The table and chart as Microsoft Project shows them (task_sheet.rs): the names of summaries stand in the Name column, in their
    // outline, and every cell reads as there.
    let sheet = report.is_some_and(|r| r.layout.table.task_list);
    let name_col = report.filter(|_| sheet).and_then(|r| r.layout.columns.iter().position(|c| *c == C::Name)).unwrap_or(0);
    let mut custom_cols = vec![0.];
    if let Some(report) = report {
        for col in &report.layout.columns {
            custom_cols.push(custom_cols.last().unwrap() + f32::from(report.layout.width_of(*col)));
        }
        // Code and field columns (INTERFACE-007) follow the catalog columns at one width.
        for _ in &report.layout.custom_columns {
            custom_cols.push(custom_cols.last().unwrap() + 140.);
        }
        // r28 walk B1: the Activity ID column, first, is indented under each WBS band and leads with the row's icons, so a
        // five-character ID under three bands was cut ("A30..."). It is never narrower than its deepest ID needs.
        if report.layout.columns.first() == Some(&C::Id) && custom_cols.len() > 1 {
            let (depth, chars) = rows.items.iter().filter(|r| !r.group).fold((0usize, 0usize), |(d, c), r| (d.max(r.depth.min(5)), c.max(r.id.chars().count())));
            let needed = if sheet { 12. + chars as f32 * 8. } else { 6. + 12. * depth as f32 + 30. + chars as f32 * 7.5 + 10. };
            if needed > custom_cols[1] {
                let extra = needed - custom_cols[1];
                for x in custom_cols.iter_mut().skip(1) {
                    *x += extra;
                }
            }
        }
    }
    let base_cols: &[f32] = if report.is_some() {
        &custom_cols
    } else if projects {
        &PROJECT_COLS
    } else {
        &ACTIVITY_COLS
    };
    let numbered_cols: Vec<f32> = if line_numbers {
        std::iter::once(0.).chain(base_cols.iter().map(|x| x + 30.)).collect()
    } else { Vec::new() };
    let natural_cols = if line_numbers { numbered_cols.as_slice() } else { base_cols };
    // In a narrow window (960 points wide) the table at its natural widths would fill the whole
    // view and push the chart column out of sight. Narrow every table column by the same share,
    // now 4/3 of their pixel widths, and at 70% a layout's table hid the chart in a 1040-pixel window; itself
    // keeps a table pane that scrolls on its own).
    let natural_table = natural_cols.last().copied().unwrap_or(0.);
    // A layout's table keeps its columns' widths in a pane of its own that scrolls sideways while the chart stays beside
    // it, as the standard; the windows without a layout still narrow their columns to fit.
    let fit = if report.is_some() {
        1.
    } else if show_chart && natural_table > 0. && ui.available_width() < natural_table + CHART_MIN {
        ((ui.available_width() - CHART_MIN) / natural_table).clamp(0.5, 1.)
    } else {
        1.
    };
    let fitted_cols: Vec<f32> = natural_cols.iter().map(|x| x * fit).collect();
    let cols = fitted_cols.as_slice();
    let table = *cols.last().unwrap();
    let mut selection = None;
    let filter = filter.to_lowercase();
    let probe = crate::probe::span("sl: items list");
    // The rows are shown whole unless a quick-find text keeps some (a layout's report has already chosen its rows). Whole rows
    // keep their index between frames.
    let cacheable = report.is_some() || filter.is_empty();
    let items = if cacheable {
        Items::All(&rows.items)
    } else {
        Items::Some(rows.items.iter().filter(|r| r.group || r.id.to_lowercase().contains(&filter) || r.name.to_lowercase().contains(&filter)).collect())
    };
    drop(probe);
    let probe = crate::probe::span("sl: view index");
    let index: Arc<ViewIndex> = if cacheable {
        let key = (rows.items.len(), rows.links.len(), report.map_or(0, |r| r as *const _ as usize), report.map_or(0, |r| r.rows.len()));
        let mut kept = rows.view.0.borrow_mut();
        match kept.as_ref() {
            Some((k, i)) if *k == key => i.clone(),
            _ => {
                let fresh = Arc::new(ViewIndex::build(&items, report));
                *kept = Some((key, fresh.clone()));
                fresh
            }
        }
    } else {
        Arc::new(ViewIndex::build(&items, report))
    };
    let report_rows = ReportRows { report, by_id: &index.report_of };
    drop(probe);
    let probe = crate::probe::span("sl: cell grid keys");
    let guests = crate::guests::here(ui.ctx());
    // In-cell editing (cell_edit.rs): activity rows in Activities, WBS rows in WBS, project rows in Projects.
    let cell_table = if activities { Some(T::Activities) } else if projects { Some(T::Projects) } else if wbs { Some(T::Wbs) } else { None };
    let editable_row = |r: &Row| if wbs { r.group } else { !r.group };
    if let (Some(grid), Some(table)) = (cells.as_deref_mut(), cell_table) {
        // The number of each row as View > Line Numbers shows it, bands counted: somebody who types a link may name the line.
        let mut numbers = None;
        let keys = || {
            let (lines, ids): (Vec<usize>, Vec<String>) = items.iter().enumerate().filter(|(_, r)| editable_row(r)).map(|(i, r)| (i + 1, r.id.clone())).unzip();
            numbers = Some(lines);
            ids
        };
        let columns = match report {
            Some(report) => report.layout.columns.iter().map(|c| K::Activity(*c))
.chain(report.layout.custom_columns.iter().map(|f| K::Custom(f.clone()))).collect(),
            None if projects => vec![K::ProjectId, K::ProjectName, K::ProjectLock, K::ProjectPlannedStart, K::ProjectFinish],
            None if wbs => vec![K::WbsCode, K::WbsName, K::Calculated, K::Calculated, K::Calculated, K::Calculated],
            None => [C::Id, C::Name, C::OriginalDurationHours, C::Start, C::Finish, C::TotalFloatHours].into_iter().map(K::Activity).collect(),
        };
        // The keys are listed again only when the rows are new (a long list of IDs was copied every frame).
        grid.on_table_keyed(table, cacheable.then_some((index.id, wbs)), keys, columns, ui.ctx().cumulative_pass_nr());
        if let Some(numbers) = numbers { grid.numbers = numbers; }
    }
    drop(probe);
    let probe = crate::probe::span("sl: first and last dates");
    let first = index.first.or_else(|| date(&rows.data_date));
    let last = index.last.or(first);
    drop(probe);
    let gantt = report.map(|r| r.layout.gantt.clone()).or_else(|| chart.cloned()).unwrap_or_default();
    // The Relationship Lines button is the layout's own setting (DependStyles show_depend); a layout with no saved
    // choice follows the View toggle.
    let relationship_lines = gantt.relationship_lines.unwrap_or(relationship_lines);
    // Bar Chart Options' vertical sight lines start from a date or the standard PS, PF, DD, CD, CW, CM.
    let sight_anchors = sam_domain::layouts::TimescaleAnchors {
        project_start: first.map(|f| f.date()),
        project_finish: last.map(|l| l.date()),
        data_date: date(&rows.data_date).map(|d| d.date()),
        today: crate::date_picker::local_today(),
        week_start: crate::date_picker::chrono_weekday(crate::rate_display::first_day_of_week()),
    };
    let (first, days) = crate::gantt_bars::chart_range(first, last, &gantt.timescale, zoom * gantt.zoom_factor(), &rows.data_date);
    // The standard weekly density, not stretched to the window.
    // The standard table pane: a layout's table wider than the window leaves CHART_MIN points for the
    // chart shows `pane` points of its columns and scrolls them sideways under the one horizontal scroll bar, while the
    // chart stays put right of the pane: it is drawn `chart_at` from the content's left (the scroll offset of the frame
    // before, as the frozen columns are, plus the pane), `chart_w` wide. A table that fits keeps pane = table and the
    // chart where it always was.
    let avail = ui.available_width();
    let pane = if show_chart && report.is_some() { table.min((avail - CHART_MIN).max(160.)) } else { table };
    // Microsoft Project parts its table from its chart after Finish; the columns behind it scroll. Where there is room for all of them
    // and a wide chart too, all are shown.
    let to_finish = report.filter(|_| sheet && show_chart && avail - table < avail * 0.45).and_then(|r| r.layout.columns.iter().position(|c| *c == C::Finish)).map(|at| cols[at + 1 + usize::from(line_numbers)]);
    let pane = to_finish.map_or(pane, |x| x.min(pane));
    let pane_id = ui.make_persistent_id("schedule-table-pane-offset");
    // The offset the scroll area itself kept last frame (already within its range). Capping it at table - pane fought
    // the area's own range, which the rows' solid vertical scroll bar widens by its width: the area settled at 296
    // while the cap said 286, so every frame asked for another.
    let pane_scroll = if pane < table { ui.ctx().data(|d| d.get_temp::<f32>(pane_id)).unwrap_or(0.).max(0.) } else { 0. };
    let chart_at = pane_scroll + pane;
    // The chart's width as drawn below (the Projects window, with no layout report, is at least 1180 points wide).
    let chart_px = if !show_chart {
        0.
    } else if pane < table {
        avail - pane - 24.
    } else {
        avail.max(if report.is_some() { table + CHART_MIN } else { 1180. }) - table - 24.
    };
    // The right end of the chart from the content's left, as gantt_bars::x_of takes it (its `width`).
    let chart_end = chart_at + chart_px + 24.;
    let (first, days) = crate::gantt_bars::compat_range(first, days, &gantt.timescale, chart_px, zoom * gantt.zoom_factor());
    // The standard sight lines from Bar Chart Options, its defaults included (a dotted line every month and every 5 rows), and no
    // every row while the options kept the standard defaults).
    let sight_lines = first
.filter(|_| show_chart)
.map(|f| crate::bar_chart_options::vertical_lines_with(&gantt.options, f, days, &sight_anchors, &rows.tick_sources.shift_starts))
.unwrap_or_default();
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("sam-context-line-numbers"), line_numbers));
    let width = if !show_chart { ui.available_width().max(table) } else if pane < table {
        // The content scrolls exactly the table's hidden part: table - pane.
        table + avail - pane
    } else { ui.available_width().max(if report.is_some() {
        table + CHART_MIN
    } else {
        1180.
    }) };
    // The chart's drawn geometry, so a headless run can compare pixels with dates (x_of's table and width).
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::NULL.with("gantt-chart-geometry"), (chart_at, chart_end, days)));
    let custom_headers: Vec<_> = report
.into_iter()
.flat_map(|r| {
            // A layout's own column title (Edit Column) wins over the short screen labels.
            r.layout.columns.iter().map(|c| match (r.layout.table.titles.get(c), c) {
                (Some(title), _) => title.as_str(),
                // Its heading is the sign itself, drawn over it.
                (None, C::Indicators) if sheet => "",
                (None, C::TaskMode) if sheet => "Task\nMode",
                (None, C::TotalFloatHours) => "Total Float",
                (None, C::OriginalDurationHours) => "Original\nDuration",
                (None, C::RemainingDurationHours) => "Remaining\nDuration",
                (None, C::FreeFloatHours) => "Free Float",
                (None, _) => c.label(),
            })
.chain(r.custom_column_labels.iter().map(String::as_str))
        })
.collect();
    // Table Font and Row: the layout's row height and text size (UI-04); the old fixed row otherwise. The Projects
    // window's own look stands in when no report gives one.
    let projects_look: Option<sam_domain::layouts::TableLook> =
        if projects && report.is_none() { ui.data(|d| d.get_temp(projects_look_id())) } else { None };
    let look_of = report.map(|r| &r.layout.table).or(projects_look.as_ref());
    let show_icons = look_of.is_some_and(|t| t.show_icons);
    let row_h = report.map_or_else(|| projects_look.as_ref().and_then(|t| t.row_height).map_or(ROW, f32::from), |r| {
        let t = &r.layout.table;
        let base = t.row_height_points();
        // Optimize height by row content: every row is as tall as the longest activity name needs at the
        // Activity Name column's width, up to Do not exceed lines (rows are one height in the scrolling table).
        if !t.optimize_rows {
            return base;
        }
        let at = r.layout.columns.iter().position(|c| *c == sam_domain::layouts::ActivityColumn::Name);
        let avail = at.map_or(0., |i| {
            let left = cols.get(i + usize::from(line_numbers)).copied().unwrap_or(0.);
            cols.get(i + 1 + usize::from(line_numbers)).copied().unwrap_or(left + 200.) - left - 10.
        });
        let size = f32::from(t.font_size.unwrap_or(13)) * 0.55;
        let per_line = (avail / size).floor().max(8.) as usize;
        let longest = index.longest_name;
        let lines = longest.div_ceil(per_line).clamp(1, usize::from(t.max_lines.unwrap_or(sam_domain::layouts::MAX_ROW_LINES)));
        base.max(lines as f32 * (f32::from(t.font_size.unwrap_or(13)) + 4.) + 4.)
    });
    let font_size = look_of.and_then(|t| t.font_size).map(f32::from);
    // Table Font and Row's face, style and colours: drawn when the layout sets them.
    let table_look = look_of.cloned().filter(sam_domain::layouts::TableLook::has_font_look);
    let table_ink = table_look.as_ref().and_then(|t| t.font_color.as_deref()).and_then(crate::compat_pickers::parse_hex).map(crate::compat_pickers::rgb);
    let table_back = table_look.as_ref().and_then(|t| t.back_color.as_deref()).and_then(crate::compat_pickers::parse_hex).map(crate::compat_pickers::rgb);
    let xdate = |s: &str| {
        first
.filter(|_| show_chart)
.zip(date(s))
.map(|(a, b)| crate::gantt_bars::x_of(a, days, chart_at, chart_end, b))
    };
    // The time scale measures its labels in the fonts it draws them in, so no two ever collide; the work stays
    // bounded by the viewport even when recoverable projects contain dates centuries apart (gantt_bars::ticks).
    let painter = ui.painter().clone();
    // The time scale's Font & Color: the layout's face, size, style and colours for
    // both tiers, else SAM's own (semibold over regular, ink over grey). Labels are measured as they are drawn.
    let scale_font = gantt.timescale.font.clone();
    let scale_ctx = ui.ctx().clone();
    let scale_job = move |s: &str, major: bool| -> egui::text::LayoutJob {
        let (font, color, italics, underline, strike) = match &scale_font {
            Some(f) => (
                crate::font_faces::font_id(&scale_ctx, Some(&f.face), f32::from(f.size), f.bold),
                crate::compat_pickers::parse_hex(&f.color).map_or(INK, crate::compat_pickers::rgb),
                f.italic,
                f.underline,
                f.strikeout,
),
            None => (timescale_font(major), INK, false, false, false),
        };
        let mut format = egui::TextFormat { font_id: font, color, italics, ..Default::default() };
        if underline {
            format.underline = Stroke::new(1., color);
        }
        if strike {
            format.strikethrough = Stroke::new(1., color);
        }
        egui::text::LayoutJob::single_section(s.to_owned(), format)
    };
    let measure = |s: &str, major: bool| painter.layout_job(scale_job(s, major)).size().x;
    let mut tick_list = first
.filter(|_| show_chart)
.map(|a| crate::gantt_bars::ticks_with(a, days, chart_px, &gantt.timescale, &measure, &rows.tick_sources))
.unwrap_or_default();
    // The pair the automatic scale drew (no Date Interval saved), for View > Time Scale.
    if let Some(a) = first.filter(|_| show_chart) {
        crate::gantt_bars::keep_drawn_pair(ui.ctx(), a, days, chart_px, &gantt.timescale, &measure);
    }
    // Show Ordinal Dates: numbers from the Ordinal Start by the Ordinal Date Interval.
    if gantt.timescale.ordinal
        && let Some(a) = first.filter(|_| show_chart)
    {
        crate::gantt_bars::apply_ordinal(&mut tick_list, a, days, chart_px, &rows.tick_sources, &measure);
    }
    // The time scale shows days when its finer ticks are a day or less apart (nonwork shading follows it).
    let day_ticks = tick_list.windows(2).any(|w| w[1].at_minutes - w[0].at_minutes <= 1440);
    // Three Lines: a third line of weekday initials under the other two.
    let three_lines = gantt.timescale.three_lines;
    // The years on a row of their own, over the other rows.
    let year_h = if show_chart && gantt.timescale.shows_years() { 16. } else { 0. };
    let third_line = first
.filter(|_| show_chart && three_lines)
.map(|a| crate::gantt_bars::weekday_line(a, days, chart_px, &measure))
.unwrap_or_default();
    // Frozen layout columns (after the optional line-number column) stay in view while the
    // table scrolls sideways. The scroll offset is the previous frame's.
    let mut frozen = report.map_or(0, |r| usize::from(r.layout.frozen_columns));
    // A frozen block wider than 60% of the window would hide every other column: freeze fewer.
    while frozen > 0 && cols[frozen + usize::from(line_numbers)] > ui.available_width() * 0.6 {
        frozen -= 1;
    }
    let frozen_cols = if frozen > 0 { frozen + usize::from(line_numbers) } else { 0 };
    let offset_id = ui.make_persistent_id("schedule-frozen-offset");
    let shift = if frozen > 0 { ui.ctx().data(|d| d.get_temp::<f32>(offset_id)).unwrap_or(0.) } else { 0. };
    // Solid scroll bars beside the rows, as in the calendar, leveling and review tables: a floating bar was drawn over
    // the last visible row, which then could not be clicked (at 960x640, with the approved two-row toolbar strip, the
    // table shows about four rows, so its last row is often the one a planner wants).
    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
    let scroll = egui::ScrollArea::horizontal()
.id_salt("schedule-x")
.auto_shrink([false, false])
.show(ui, |ui| {
            ui.set_min_width(width);
            let base_headers: &[&str] = if report.is_some() {
                &custom_headers
            } else if projects {
                &[
                    "Project ID",
                    "Project Name",
                    "Status",
                    "Planned Start",
                    "Finish",
                ]
            } else if wbs {
                // r28 walk A2: the WBS window's own headings (it showed the Activities window's over WBS rows).
                &[
                    "WBS Code",
                    "WBS Name",
                    "Original\nDuration",
                    "Start",
                    "Finish",
                    "Total Float",
                ]
            } else {
                &[
                    "Activity ID",
                    "Activity Name",
                    "Original\nDuration",
                    "Start",
                    "Finish",
                    "Total Float",
                ]
            };
            let said: Vec<std::borrow::Cow<'_, str>> = base_headers.iter().map(|h| crate::lang::heading(h)).collect();
            let said: Vec<&str> = said.iter().map(|h| h.as_ref()).collect();
            let base_headers: &[&str] = &said;
            let numbered_headers: Vec<&str> = if line_numbers { std::iter::once("#").chain(base_headers.iter().copied()).collect() } else { Vec::new() };
            let headers = if line_numbers { numbered_headers.as_slice() } else { base_headers };
            let header = crate::table::header(ui, width, if three_lines { 62. } else { 46. } + year_h, cols, headers);
            if show_chart && pane < table {
                // The pane's hidden columns' captions stay under the chart's heading.
                let heading = Rect::from_min_max(Pos2::new(header.left() + chart_at, header.top()), header.right_bottom());
                ui.painter().rect_filled(heading, 0., crate::theme::HEAD);
                ui.painter().line_segment([heading.left_bottom(), heading.right_bottom()], Stroke::new(1., crate::theme::BORDER));
            }
            if first.is_some() && show_chart {
                // Each label is clipped to its own period and to the chart, and painted before the frozen columns,
                // which stay on top when the table scrolls sideways (DESIGN-MEMORY.md "Text never collides").
                let chart_left = header.left() + chart_at;
                // The time scale font's background colour fills the chart's heading.
                if let Some(back) = gantt.timescale.font.as_ref().and_then(|f| f.back.as_deref()).and_then(crate::compat_pickers::parse_hex) {
                    let band = Rect::from_min_max(Pos2::new(chart_left, header.top()), header.right_bottom());
                    ui.painter().with_clip_rect(band.intersect(ui.clip_rect())).rect_filled(band, 0., crate::compat_pickers::rgb(back));
                }
                let x = |t: &crate::gantt_bars::Tick| chart_left + 12. + t.at_minutes as f32 / (1440. * days) * chart_px;
                let (major_y, minor_y) = if three_lines { (year_h + 11., year_h + 29.) } else { (year_h + 12., year_h + 33.) };
                // The standard time scale is two rows of cells: a line between the rows, a line between
                // each tick with no cell lines).
                let split = header.top() + (major_y + minor_y) / 2.;
                let paint = ui.painter().with_clip_rect(Rect::from_min_max(Pos2::new(chart_left, header.top()), header.right_bottom()).intersect(ui.clip_rect()));
                let line = Stroke::new(1., BORDER);
                paint.line_segment([Pos2::new(chart_left, split), Pos2::new(header.right(), split)], line);
                for (i, t) in tick_list.iter().enumerate() {
                    let top = if t.major.is_empty() && i > 0 { split } else { header.top() + year_h };
                    paint.line_segment([Pos2::new(x(t), top), Pos2::new(x(t), header.bottom())], line);
                }
                if let Some(a) = first.filter(|_| year_h > 0.) {
                    let years = crate::gantt_bars::year_line(a, days);
                    let at = |minutes: i64| chart_left + 12. + minutes as f32 / (1440. * days) * chart_px;
                    paint.line_segment([Pos2::new(chart_left, header.top() + year_h), Pos2::new(header.right(), header.top() + year_h)], line);
                    for (i, (minutes, year)) in years.iter().enumerate() {
                        let (left, right) = (at(*minutes), years.get(i + 1).map_or(header.right(), |n| at(n.0)));
                        paint.line_segment([Pos2::new(left, header.top()), Pos2::new(left, header.top() + year_h)], line);
                        // The year stays in sight while its cell is wider than the window.
                        let seen = paint.clip_rect();
                        let (from, to) = (left.max(seen.left()), right.min(seen.right()));
                        let galley = ui.painter().layout_job(scale_job(year, true));
                        if to - from > galley.size().x + 4. {
                            paint.galley(Pos2::new((from + to - galley.size().x) / 2., header.top() + (year_h - galley.size().y) / 2.), galley, INK);
                        }
                    }
                }
                for (major, y) in [(true, major_y), (false, minor_y)] {
                    let labels: Vec<(f32, &str, f32)> = tick_list
.iter()
.enumerate()
.map(|(i, t)| {
                            // A minor cell ends at the next tick; a major cell at the next period's first tick.
                            let end = tick_list[i + 1..].iter().find(|n| !major || !n.major.is_empty()).map_or(header.right(), x);
                            (x(t), if major { t.major.as_str() } else { t.minor.as_str() }, end)
                        })
.filter(|l| !l.1.is_empty())
.collect();
                    for (i, (at, text, end)) in labels.iter().enumerate() {
                        let right = labels.get(i + 1).map_or(header.right(), |n| n.0);
                        let clip = Rect::from_min_max(Pos2::new(at.max(chart_left), header.top()), Pos2::new(right, header.bottom()));
                        let galley = ui.painter().layout_job(scale_job(text, major));
                        let top = header.top() + y - galley.size().y / 2.;
                        let room = end.min(right) - at;
                        let left = if room > galley.size().x + 6. { at + (room - galley.size().x) / 2. } else { at + 3. };
                        ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())).galley(Pos2::new(left, top), galley, INK);
                    }
                }
            }
            if first.is_some() && show_chart && three_lines {
                let chart_left = header.left() + chart_at;
                let per_day = chart_px / days.max(f32::EPSILON);
                for (at, letter) in &third_line {
                    let x = chart_left + 12. + *at as f32 / (1440. * days) * chart_px;
                    let clip = Rect::from_min_max(Pos2::new(x.max(chart_left), header.top()), Pos2::new((x + per_day).min(header.right()), header.bottom()));
                    let galley = ui.painter().layout_job(scale_job(letter, false));
                    let top = header.top() + year_h + 48. - galley.size().y / 2.;
                    ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())).galley(Pos2::new(x + 3., top), galley, INK);
                }
            }
            if let Some(at) = report.filter(|_| sheet).and_then(|r| r.layout.columns.iter().position(|c| *c == C::Indicators)) {
                let (l, r) = (header.left() + cols[at + usize::from(line_numbers)], header.left() + cols[at + 1 + usize::from(line_numbers)]);
                let mut clip = ui.clip_rect();
                if pane < table { clip = clip.intersect(Rect::everything_left_of(header.left() + chart_at)); }
                paint_information(&ui.painter().with_clip_rect(clip), Pos2::new((l + r) / 2., header.center().y));
            }
            crate::table::header_frozen(ui, header, cols, headers, frozen_cols, shift);
            if activities || projects || wbs {
                let header_response = ui.interact(header, ui.scope_id().with("schedule-header-menu"), egui::Sense::click()).accessible_name(tr("Column headers"));
                let mut context = None;
                let entries = if activities {
                    crate::menus::ACTIVITY_TABLE_CONTEXT
                } else if projects {
                    crate::menus::PROJECT_CONTEXT
                } else {
                    crate::menus::WBS_CONTEXT
                };
                header_response.context_menu(|ui| {
                    context_entries_with_paste(ui, entries, &mut context, activities.then_some(clipboard_available), true, details_visible, true)
                });
                if let Some(cmd) = context {
                    selection = Some(Selection { id: String::new(), group: false, blank: true, edit: false, context: Some(cmd), modifiers: egui::Modifiers::NONE, secondary: true, toggle_group: false });
                }
            }
            ui.spacing_mut().item_spacing.y = 0.;
            // The rows stop above the table's horizontal scroll bar, so a row scrolled into view is never under it. egui
            // makes a scroll area at least 64 points tall by default; with less room than that (960x640 with the details
            // pane open and the approved look) the rows ran 14 points under the bar, egui counted the last row as in
            // view and never scrolled to it, and a click on it reached the bar. The rows may be as
            // short as one row instead, and never taller than the visible part of the table.
            let visible = (ui.clip_rect().bottom() - ui.visuals().clip_rect_margin - ui.cursor().top()).max(row_h);
            let mut vertical = egui::ScrollArea::vertical()
.id_salt("schedule-y")
.max_height((ui.available_height() - ui.spacing().scroll.allocated_width()).min(visible))
.min_scrolled_height(row_h)
.auto_shrink([false, false]);
            if let Some(index) = scroll_to.and_then(|id| items.iter().position(|r| r.id == id)) {
                vertical = vertical.vertical_scroll_offset(index as f32 * row_h);
            }
            let vertical_output = vertical.show_rows(ui, row_h, items.len(), |ui, range| {
                    let top = ui.cursor().top() - range.start as f32 * row_h;
                    let left = ui.cursor().left();
                    // A key moved the current cell: bring its row into view.
                    if let Some(grid) = cells.as_deref_mut()
                        && let Some(target) = grid.scroll_to.take()
                        && let Some(at) = items.iter().position(|r| r.id == target)
                    {
                        ui.scroll_to_rect(Rect::from_min_size(Pos2::new(left, top + at as f32 * row_h), Vec2::new(table, row_h)), None);
                    }
                    let mut note_boxes: Vec<(Pos2, String)> = Vec::new();
                    // Nonwork days, once for the frame as runs of days: the same on every row, so each row paints a few runs instead of a
                    // rectangle per day (r23-speed).
                    let mut nonwork_runs: Vec<(f32, f32)> = Vec::new();
                    if let Some(start) = first.filter(|_| show_chart && days <= 366. && day_ticks) {
                        for &(from, to) in shaded_days(ui.ctx(), rows.project_calendar.as_ref(), start, days as i64).iter() {
                            nonwork_runs.push((chart_at + 12. + from / days * chart_px, (to - from) / days * chart_px));
                        }
                    }
                    let probe = crate::probe::span("sl: visible rows drawn");
                    for i in range.clone() {
                        let row = items.at(i);
                        let (rect, response) =
                            crate::table::row(ui, width, row_h, i, if activities && !row.group {selected_activities.is_some_and(|set|set.contains(&row.id)) || row.id == selected} else if activities && row.group {selected.is_empty() && selected_group == Some(row.id.as_str())} else {row.id == selected}, row.group);
                        let tint = row_tint(report, row, &report_rows);
                        // Table Font and Row's Color: the table's rows on that background; a selected row
                        // keeps the selection's colour.
                        let picked = if activities && !row.group {
                            selected_activities.is_some_and(|set| set.contains(&row.id)) || row.id == selected
                        } else if activities && row.group {
                            selected.is_empty() && selected_group == Some(row.id.as_str())
                        } else {
                            row.id == selected
                        };
                        if sheet && !picked {
                            // White rows without stripes or bands, the row numbers on the headings' grey.
                            ui.painter().rect_filled(rect, 0., crate::theme::CANVAS);
                            let number = usize::from(line_numbers);
                            let id = Rect::from_min_max(Pos2::new(rect.left() + cols[number], rect.top()), Pos2::new(rect.left() + cols[number + 1], rect.bottom()));
                            ui.painter().rect_filled(id, 0., crate::theme::HEAD);
                        }
                        if let Some(back) = table_back.filter(|_| !picked) {
                            ui.painter().rect_filled(Rect::from_min_max(rect.left_top(), Pos2::new(rect.left() + chart_at, rect.bottom())), 0., back);
                        }
                        if let Some(color) = tint.filter(|_| !(sheet && picked)) {
                            ui.painter().rect_filled(rect, 0., color);
                            // The row's rule stays visible over a band's colour.
                            let y = rect.bottom() - 0.5;
                            ui.painter().line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], Stroke::new(1., crate::theme::GRID_LINE));
                        }
                        // The standard Projects window draws each EPS row as a band over the table in its level's colours (level
                        // EPS bar.
                        if projects && row.group && !picked && tint.is_none() {
                            ui.painter().rect_filled(Rect::from_min_max(rect.left_top(), Pos2::new(rect.left() + chart_at, rect.bottom())), 0., eps_level(row.depth).0);
                        }
                        if let Some(start) = first.filter(|_| show_chart) {
                            // Nonwork days are shaded only where the time scale shows days (the standard behaviour: none at weeks and above,
                            for &(x, width) in &nonwork_runs {
                                ui.painter().rect_filled(
                                    Rect::from_min_size(Pos2::new(rect.left() + x, rect.top()), Vec2::new(width, row_h)),
                                    0.,
                                    crate::theme::NONWORK_SHADE,
);
                            }
                            // Bar Chart Options' vertical sight lines.
                            for (at, major, style) in &sight_lines {
                                let x = rect.left()
                                    + chart_at
                                    + 12.
                                    + *at as f32 / (1440. * days) * chart_px;
                                crate::bar_chart_options::stroke_line(
                                    ui.painter(),
                                    &[Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
                                    *style,
                                    Stroke::new(if *major { 1.5 } else { 1. }, BORDER),
);
                            }
                        }
                        let dates = [
                            display_date(&row.start, row.actual_start),
                            display_date(&row.finish, row.actual_finish),
                        ];
                        // Durations and floats are drawn in the user's Duration Format each frame, in days of
                        // the activity's calendar when Admin Preferences say so.
                        let span = rows.calendar_spans.get(row.id.as_str()).copied();
                        let displayed_float = report
.and_then(|r| {
                                r.layout
.columns
.iter()
.position(|c| *c == C::TotalFloatHours)
                            })
.and_then(|i| {
                                report_rows
.get(row.id.as_str())
.filter(|_| !row.group)
.and_then(|r| r.cells.get(i))
                            })
.map(FloatValue::report_cell)
.unwrap_or_else(|| row.total_float.clone());
                        let legacy_texts = vec![
                            if wbs && row.group && row.depth == 0 && !rows.project_id.is_empty() { rows.project_id.clone() } else { row.id.clone() },
                            row.name.clone(),
                            row.duration.clone(),
                            dates[0].clone(),
                            dates[1].clone(),
                            row.total_float.text_with(span),
                        ];
                        let texts: Vec<String> = if let Some(report) = report {
                            if row.group {
                                let heading = report.group_rows.iter().find(|g| group_row_id(g) == row.id);
                                report
.layout
.columns
.iter()
.enumerate()
.map(|(i, column)| {
                                        if sheet {
                                            let totals = heading.map(|g| &g.totals).or_else(|| report.wbs_bands.get(&row.id).map(|b| &b.totals))
.or_else(|| report.grand_totals.as_ref().filter(|_| row.id == GRAND_TOTAL_ID).map(|b| &b.totals));
                                            sheet_band_cell(*column, row, &rows.outline, totals.and_then(|t| t.get(i).cloned().flatten()).as_deref())
                                        } else if i == 0 {
                                            row.name.clone()
                                        } else if let Some(g) = heading {
                                            g.totals.get(i).cloned().flatten().map_or_else(String::new, |t| {
                                                group_total_text(*column, &t, report.group_total_rules.get(i).copied().flatten())
                                            })
                                        } else if row.id == GRAND_TOTAL_ID
                                            && let Some(band) = &report.grand_totals
                                        {
                                            band.totals.get(i).cloned().flatten().map_or_else(String::new, |t| group_total_text(*column, &t, report.group_total_rules.get(i).copied().flatten()))
                                        } else if let Some(band) = report.wbs_bands.get(&row.id) {
                                            // A WBS band shows the standard band summary from the report (the printout reads
                                            // the same; printlane), never "Not totalled".
                                            band.totals.get(i).cloned().flatten().map_or_else(String::new, |t| group_total_text(*column, &t, None))
                                        } else {
                                            String::new()
                                        }
                                    })
.chain(report.layout.custom_columns.iter().enumerate().map(|(i, field)| {
                                        // Number, integer and cost custom columns show their group sum (LAYOUTS-3), a
                                        // cost in the Currency format (fmtsweep); a WBS band shows its band sum (printlane).
                                        let total = heading
.and_then(|g| g.custom_totals.get(i).cloned().flatten())
.or_else(|| report.wbs_bands.get(&row.id).and_then(|b| b.custom_totals.get(i).cloned().flatten()));
                                        custom_text(total.as_deref(), Some(field), &rows.cost_fields)
                                    }))
.collect()
                            } else {
                                report_rows[row.id.as_str()]
.cells
.iter()
.zip(&report.layout.columns)
.map(|(cell, col)| match col {
                                        _ if sheet && let Some(text) = sheet_cell(*col, cell, row, span) => text,
                                        C::Start | C::Finish => cell
.value
.as_ref()
.map(|v| display_date(v, cell.basis == B::Actual))
.unwrap_or_else(|| {
                                                // The standard behaviour leaves a date it has no value for blank.
                                                String::new()
                                            }),
                                        C::EarlyStart | C::EarlyFinish | C::LateStart | C::LateFinish => cell
.value
.as_ref()
.map(|v| display_date(v, false))
.unwrap_or_default(),
                                        C::ActualStart | C::ActualFinish => cell
.value
.as_ref()
.map(|v| display_date(v, true))
.unwrap_or_default(),
                                        C::ExpectedFinish | C::PrimaryConstraintDate | C::SecondaryConstraintDate => cell
.value
.as_ref()
.map(|v| display_date(v, false))
.unwrap_or_default(),
                                        C::RemainingDurationHours | C::FreeFloatHours => match &cell.value {
                                            Some(v) => crate::rate_display::hours_text(v, span),
                                            None => String::new(),
                                        },
                                        C::ActivityType | C::DurationType | C::LevelingPriority => cell
.value
.as_ref()
.map(|v| catalog_value_label(v))
.unwrap_or_default(),
                                        C::TotalFloatHours => displayed_float.text_with(span),
                                        // Labor units in the user's Units Format (fmtsweep).
                                        C::EstimateTimeToComplete | C::EtcLaborUnits => {
                                            cell.value.as_deref().map(crate::rate_display::units).unwrap_or_default()
                                        }
                                        // The standard Currency format: $1,000.00.
                                        C::BudgetedTotalCost => cell.value.as_deref().map(crate::rate_display::money_cell).unwrap_or_default(),
                                        C::OriginalDurationHours => cell
.value
.as_ref()
.map(|v| crate::rate_display::hours_text(v, span))
.unwrap_or_default(),
                                        // The cell keeps the stored key (filters read it); the standard wording shows (F14-1).
                                        C::Status | C::PrimaryConstraint | C::SecondaryConstraint => cell
.value
.as_ref()
.map(|v| crate::theme::display_value(v))
.unwrap_or_default(),
                                        C::Owner | C::UnreadComments | C::CriticalPathNumber => extra_cell_text(ui.ctx(), *col, &row.id),
                                        _ => cell.value.clone().unwrap_or_default(),
                                    })
.chain(report_rows[row.id.as_str()].custom_cells.iter().enumerate().map(|(i, c)| {
                                        custom_text(c.value.as_deref(), report.layout.custom_columns.get(i), &rows.cost_fields)
                                    }))
.collect()
                            }
                        } else {
                            legacy_texts
                        };
                        if line_numbers && frozen_cols == 0 {
                            crate::table::cell(ui, rect, 6., 26., egui::RichText::new((i + 1).to_string()));
                        }
                        let group_toggle = |ui: &mut egui::Ui, shift: f32| -> bool {
                            let collapsed = collapsed_groups.contains(&row.id);
                            let (step, most) = if sheet { (SHEET_INDENT, 12) } else { (12., 5) };
                            let button = egui::Rect::from_min_size(egui::pos2(rect.left() + shift + cols[name_col + usize::from(line_numbers)] + 3. + row.depth.min(most) as f32 * step, rect.top() + 3.), egui::vec2(18., row_h - 6.));
                            ui.put(egui::Rect::from_center_size(button.center(), egui::vec2(16., 16.)), crate::theme::TreeToggle::new(collapsed))
.with_hint(if collapsed { "Expand group" } else { "Collapse group" }).clicked()
                        };
                        let mut toggle_group = false;
                        if activities && row.group && frozen <= name_col {
                            // Of a sheet the arrow stands in the Name column, which ends where the chart begins.
                            let clip = ui.clip_rect();
                            if sheet && pane < table { ui.set_clip_rect(clip.intersect(Rect::everything_left_of(rect.left() + chart_at))); }
                            toggle_group = group_toggle(ui, 0.);
                            ui.set_clip_rect(clip);
                        }
                        let row_id = response.id;
                        let draw_cell = |ui: &mut egui::Ui, col: usize, shift: f32| {
                            // A date or float cell with no value (nothing scheduled for the row yet) shows a dash, not a blank.
                            let dash = "\u{2013}".to_string();
                            let text = if texts[col].is_empty() && !row.group && report.is_some_and(|r| matches!(r.layout.columns.get(col),
                                Some(C::Start | C::Finish | C::TotalFloatHours | C::FreeFloatHours | C::EarlyStart | C::EarlyFinish | C::LateStart | C::LateFinish))) { &dash } else { &texts[col] };
                            let is_float = report.map_or(col == FLOAT_COLUMN, |r| {
                                r.layout.columns.get(col) == Some(&C::TotalFloatHours)
                            }) && !row.group;
                            let mut indent = if sheet {
                                // A task stands under the words of its summary, beside the summary's arrow.
                                if col == name_col { row.depth.min(12) as f32 * SHEET_INDENT + 18. } else { 0. }
                            } else if col == 0 {
                                (row.depth.min(5) * 12) as f32 + if activities && row.group { 20. } else { 0. }
                            } else {
                                0.
                            };
                            if let Some(column) = report.filter(|_| sheet).and_then(|r| r.layout.columns.get(col)).filter(|c| matches!(c, C::Indicators | C::TaskMode)) {
                                let number = usize::from(line_numbers);
                                let cell = Rect::from_min_max(Pos2::new(rect.left() + shift + cols[col + number], rect.top()), Pos2::new(rect.left() + shift + cols[col + 1 + number], rect.bottom()));
                                paint_signs(ui, cell, *column, text, row_id.with(("sheet-sign", col)));
                                return;
                            }
                            // The row's type icon leads its first column (DESIGN-MEMORY.md "Look"): EPS and project
                            // in the Projects window; project, WBS, task, critical task and milestone in Activities.
                            // The Projects window's Show Icons (its saved look; on until one says otherwise as expected).
                            if col == 0 && !sheet && (activities || (projects && projects_look.as_ref().is_none_or(|t| t.show_icons))) {
                                use crate::icons::IconId as I;
                                let icon = if projects {
                                    Some(if row.group { I::RowEps } else { I::RowProject })
                                } else if row.group {
                                    (!row.id.starts_with(GROUP_ROW_PREFIX)).then_some(if row.depth == 0 { I::RowProject } else { I::RowWbs })
                                } else if row.milestone {
                                    Some(I::RowMilestone)
                                } else if row.critical {
                                    Some(I::RowCritical)
                                } else {
                                    Some(I::RowActivity)
                                };
                                if let Some(icon) = icon {
                                    let left = rect.left() + shift + cols[usize::from(line_numbers)] + 6. + indent;
                                    let at = Rect::from_center_size(Pos2::new(left + 7., rect.center().y), Vec2::splat(14.));
                                    crate::icons::paint(&ui.painter().with_clip_rect(ui.clip_rect().intersect(rect)), at, icon, true);
                                    indent += 18.;
                                }
                                // Table Font and Row > Show Icons: the status dot follows the type icon of an
                                // activity: grey not started, green in progress, blue completed.
                                if activities && !row.group && show_icons {
                                    let left = rect.left() + shift + cols[usize::from(line_numbers)] + 6. + indent;
                                    let colour = if row.actual_finish { crate::theme::ACTUAL } else if row.actual_start { crate::theme::REMAINING } else { crate::theme::NOT_STARTED };
                                    ui.painter().with_clip_rect(ui.clip_rect().intersect(rect)).circle_filled(Pos2::new(left + 4., rect.center().y), 4., colour);
                                    indent += 12.;
                                }
                            }
                            // Names, IDs, codes and calendars are a person's own and stay as they are; only a column of SAM's own
                            // values, the band of such a column and the Grand Total speak the language.
                            let sams = report.is_some_and(|r| {
                                r.layout.columns.get(col).is_some_and(|c| sams_words(*c)) && !row.group
                                    || row.group && col == 0 && (row.id == GRAND_TOTAL_ID || row.id.starts_with(GROUP_ROW_PREFIX))
                            });
                            let said = if sams { crate::lang::word(text.as_str()) } else { std::borrow::Cow::Borrowed(text.as_str()) };
                            let text_style = if is_float {
                                displayed_float.rich_text_with(span)
                            } else if row.group && projects {
                                // The EPS band's words in its level's colour and size, bold, as the standard Projects window shows
                                // them (level 1: yellow and larger).
                                let (_, words, size, _) = eps_level(row.depth);
                                egui::RichText::new(&*said).family(crate::theme::semibold_family()).size(crate::theme::snap(size)).color(if row.id == selected { INK } else { words })
                            } else if row.group {
                                egui::RichText::new(&*said).family(crate::theme::semibold_family())
                            } else {
                                egui::RichText::new(&*said)
                            };
                            let text_style = match font_size {
                                Some(size) => text_style.size(crate::theme::snap(size)),
                                None => text_style,
                            };
                            let text_style = match &table_look {
                                Some(look) => {
                                    let size = font_size.unwrap_or_else(|| ui.style().text_styles.get(&egui::TextStyle::Body).map_or(13., |f| f.size));
                                    let mut t = text_style.font(crate::font_faces::font_id(ui.ctx(), look.font_face.as_deref(), size, look.font_bold || row.group));
                                    if look.font_italic {
                                        t = t.italics();
                                    }
                                    // Float keeps its own colours (negative float, not calculated).
                                    match table_ink.filter(|_| !is_float) {
                                        Some(ink) => t.color(ink),
                                        None => t,
                                    }
                                }
                                None => text_style,
                            };
                            // A band in the layout's Levels font: face, size, bold, italic and colour (printlane).
                            let text_style = match report.and_then(|r| band_font_of(r, row)).filter(|_| !is_float) {
                                Some(f) => {
                                    let mut t = text_style.font(crate::font_faces::font_id(ui.ctx(), Some(f.face.as_str()), f32::from(f.size), f.bold));
                                    if f.italic {
                                        t = t.italics();
                                    }
                                    match crate::compat_pickers::parse_hex(&f.color) {
                                        Some(ink) => t.color(crate::compat_pickers::rgb(ink)),
                                        None => t,
                                    }
                                }
                                None => text_style,
                            };
                            // Edit Column alignment (UI-04); group headings keep reading from the left.
                            let align = report
.filter(|_| !row.group || sheet)
.and_then(|r| r.layout.columns.get(col).map(|c| r.layout.table.align_of(*c)))
.unwrap_or_default();
                            // A group heading or WBS band runs on over the empty cells to its right, as the standard band
                            // titles do.
                            let mut last = col + 1;
                            if col == 0 && row.group && !sheet {
                                while last < texts.len() && texts[last].is_empty() {
                                    last += 1;
                                }
                            }
                            let r = crate::table::cell_aligned(
                                ui,
                                rect,
                                shift + cols[col + usize::from(line_numbers)] + 6. + indent,
                                shift + cols[last + usize::from(line_numbers)] - 4.,
                                text_style,
                                align,
);
                            r.with_hint(if is_float {
                                displayed_float.explanation()
                            } else {
                                text.clone()
                            });
                        };
                        // The pane's columns end where the chart begins.
                        let row_clip = ui.clip_rect();
                        if pane < table {
                            ui.set_clip_rect(row_clip.intersect(Rect::everything_left_of(rect.left() + chart_at)));
                        }
                        for col in frozen..texts.len().min(base_headers.len()) {
                            draw_cell(ui, col, 0.);
                        }
                        ui.set_clip_rect(row_clip);
                        if sheet {
                            // Thin lines part the columns.
                            let lines = ui.painter().with_clip_rect(row_clip.intersect(Rect::everything_left_of(rect.left() + chart_at)));
                            for (k, x) in cols.iter().enumerate().skip(1) {
                                let color = if k == 1 + usize::from(line_numbers) { BORDER } else { crate::gantt_bars::parse_color(sam_domain::task_sheet::GRID) };
                                lines.line_segment([Pos2::new(rect.left() + x, rect.top()), Pos2::new(rect.left() + x, rect.bottom())], Stroke::new(1., color));
                            }
                            // And the rows, in the table alone.
                            lines.line_segment([Pos2::new(rect.left(), rect.bottom() - 0.5), Pos2::new(rect.left() + cols[cols.len() - 1], rect.bottom() - 0.5)], Stroke::new(1., crate::gantt_bars::parse_color(sam_domain::task_sheet::GRID)));
                        }
                        if gantt.task_bars && let Some((a, start)) = first.filter(|_| show_chart).zip(index.first) {
                            // A line where the project starts; Project draws none at the status date.
                            let x = rect.left() + crate::gantt_bars::x_of(a, days, chart_at, chart_end, start);
                            ui.painter().line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(1., crate::gantt_bars::parse_color(sam_domain::task_sheet::START_LINE)));
                        }
                        // The data date line is drawn under the bars and their labels, so no label is split by it. It is in Bar Chart Options' style, width and colour.
                        if let Some(x) = xdate(&rows.data_date).filter(|_| !gantt.task_bars) {
                            let o = &gantt.options;
                            let color = crate::compat_pickers::parse_hex(&o.data_date_color).map_or(COPPER, crate::compat_pickers::rgb);
                            crate::bar_chart_options::stroke_line(
                                ui.painter(),
                                &[Pos2::new(rect.left() + x, rect.top()), Pos2::new(rect.left() + x, rect.bottom())],
                                o.data_date_style,
                                Stroke::new(f32::from(o.data_date_width).max(1.) * 1.5, color),
);
                        }
                        let mut on_bar: Option<egui::Response> = None;
                        {
                            let chart = Rect::from_min_max(Pos2::new(rect.left() + chart_at, rect.top()), rect.right_bottom());
                            let bars = ui.painter().with_clip_rect(ui.clip_rect().intersect(chart));
                            let mut shapes = crate::gantt_bars::plan_row(row, rows, &gantt, &xdate);
                            // A bar whose dates changed goes to its new place (glide.rs), in minutes of the time scale, so that zooming moves
                            // it at once.
                            if let Some(from) = first.filter(|_| activities && chart_px > 0.) {
                                let (from, left, minute) = (from.and_utc().timestamp() as f64 / 60., f64::from(chart_at + 12.), f64::from(chart_px) / (f64::from(days) * 1440.));
                                for (n, shape) in shapes.iter_mut().enumerate() {
                                    let mut go = |x: &mut f32, end: u8| {
                                        let at = crate::glide::glide(ui.ctx(), egui::Id::unique(("bar-way", &row.id, n, end)), from + (f64::from(*x) - left) / minute);
                                        *x = (left + (at - from) * minute) as f32;
                                    };
                                    go(&mut shape.x0, 0);
                                    go(&mut shape.x1, 1);
                                }
                            }
                            if let Some((l, r)) = gantt.spotlight.as_ref().and_then(|b| crate::gantt_bars::band_span(b, &rows.data_date, &xdate)) {
                                bars.rect_filled(
                                    Rect::from_min_max(Pos2::new(rect.left() + l, rect.top()), Pos2::new(rect.left() + r, rect.bottom())),
                                    0.,
                                    crate::theme::SPOTLIGHT,
);
                            }
                            // Curtain attachments (UI-04): see-through coloured bands behind the bars.
                            for curtain in gantt.curtains.iter().filter(|c| c.visible) {
                                if let Some((l, r)) = crate::gantt_bars::band_span(&curtain.dates, &rows.data_date, &xdate) {
                                    let band = Rect::from_min_max(Pos2::new(rect.left() + l, rect.top()), Pos2::new(rect.left() + r, rect.bottom()));
                                    let c = crate::gantt_bars::parse_color(&curtain.color);
                                    bars.rect_filled(band, 0., Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 80));
                                    if curtain.fill == sam_domain::layouts::CurtainFill::Stripes {
                                        let mut x = band.left() + 3.;
                                        while x < band.right() {
                                            bars.line_segment([Pos2::new(x, band.top()), Pos2::new(x, band.bottom())], Stroke::new(0.6, c));
                                            x += 6.;
                                        }
                                    }
                                }
                            }
                            for shape in &shapes {
                                let right = paint_shape(&bars, rect, shape, &gantt.options);
                                // A notebook topic as the bar's label: the note's box, drawn over the rows.
                                if let Some(note) = &shape.note {
                                    note_boxes.push((Pos2::new(right + 6., rect.top() + 2.), note.clone()));
                                }
                            }
                            for (n, shape) in shapes.iter().enumerate() {
                                // Hover only, placed before the drag handle so dragging still reaches the bar.
                                let (x0, x1) = (rect.left() + shape.x0 - if shape.diamond { 6. } else { 0. }, rect.left() + shape.x1 + if shape.diamond { 6. } else { 0. });
                                let hit = Rect::from_min_max(Pos2::new(x0, rect.center().y + shape.y0), Pos2::new(x1, rect.center().y + shape.y1)).intersect(chart);
                                if hit.width() > 0. && hit.height() > 0. {
                                    ui.interact(hit, response.id.with(("gantt-bar-tip", n)), egui::Sense::hover()).on_hover_text(shape.tip.clone());
                                }
                            }
                            if let Some((l, r)) = gantt.curtain.as_ref().and_then(|b| crate::gantt_bars::band_span(b, &rows.data_date, &xdate)) {
                                let dim = crate::theme::CURTAIN_DIM;
                                let (cl, cr) = (rect.left() + l, rect.left() + r);
                                bars.rect_filled(Rect::from_min_max(chart.left_top(), Pos2::new(cl.max(chart.left()), rect.bottom())), 0., dim);
                                bars.rect_filled(Rect::from_min_max(Pos2::new(cr.min(chart.right()), rect.top()), chart.right_bottom()), 0., dim);
                            }
                            // Text attachments (UI-04): on their activity's row, or the first row.
                            for note in gantt.texts.iter().filter(|t| t.visible && t.activity.as_deref().map_or(i == 0, |a| !row.group && a == row.id)) {
                                if let Some(x) = xdate(&format!("{} 00:00", note.date)) {
                                    let ink = note.color.as_deref().map_or(INK, crate::gantt_bars::parse_color);
                                    bars.text(Pos2::new(rect.left() + x + 2., rect.center().y), Align2::LEFT_CENTER, &note.text, crate::theme::font(crate::theme::CHART), ink);
                                }
                            }
                            if activities && !row.group && first.is_some() && finger(ui.ctx()) {
                                on_bar = crate::gantt_drag::target(rect, &shapes).map(|(bar, _)| ui.interact(bar, ui.id().with(("gantt-bar", row.id.as_str())), egui::Sense::click()));
                            } else if activities && !row.group && first.is_some() && !read_only(ui.ctx()) {
                                on_bar = crate::gantt_drag::interact(ui, rect, &row.id, &shapes, chart_px / days);
                                // Link handles at the bar's ends, and this bar as a link's drop target (gantt_link.rs).
                                if let Some((bar, _)) = crate::gantt_drag::target(rect, &shapes)
                                    && let Some(handle) = crate::gantt_link::interact(ui, rect, &row.id, bar)
                                {
                                    on_bar = Some(match on_bar.take() { Some(b) => b | handle, None => handle });
                                }
                            }
                        }
                        // r29: a click, double-click or right-click on the bar or its link handles is the row's (selection, Activity
                        // Details, the chart's menu), as a click on the row beside it is.
                        let response = match on_bar {
                            Some(bar) if bar.clicked() || bar.secondary_clicked() || bar.double_clicked() => response | bar,
                            _ => response,
                        };
                        // Row lines: the table's under every row; the chart's at Bar Chart Options' horizontal sight lines,
                        // a major line under each group band and a minor line every n rows.
                        if show_chart {
                            ui.painter().line_segment(
                                [rect.left_bottom(), Pos2::new(rect.left() + chart_at, rect.bottom())],
                                Stroke::new(0.5, BORDER),
);
                            let o = &gantt.options;
                            let line = if row.group { o.major_rows.map(|s| (s, 1.)) } else { None }
.or_else(|| o.minor_rows.filter(|(n, _)| (i + 1) % usize::from((*n).max(1)) == 0).map(|(_, s)| (s, 0.5)));
                            if let Some((style, w)) = line {
                                crate::bar_chart_options::stroke_line(
                                    ui.painter(),
                                    &[Pos2::new(rect.left() + chart_at, rect.bottom()), rect.right_bottom()],
                                    style,
                                    Stroke::new(w, BORDER),
);
                            }
                        } else {
                            ui.painter().line_segment(
                                [rect.left_bottom(), rect.right_bottom()],
                                Stroke::new(0.5, BORDER),
);
                        }
                        ui.painter().line_segment(
                            [
                                Pos2::new(rect.left() + chart_at, rect.top()),
                                Pos2::new(rect.left() + chart_at, rect.bottom()),
                            ],
                            Stroke::new(1., BORDER),
);
                        let mut context = None;
                        if activities || (projects && !row.group) || (wbs && row.group) {
                            let id = response.id.with("compat-context-place");
                            if response.secondary_clicked() {
                                let gantt = response.interact_pointer_pos().is_some_and(|p| p.x >= rect.left() + chart_at);
                                ui.ctx().data_mut(|d| d.insert_temp(id, gantt));
                            }
                            let gantt = ui.ctx().data(|d| d.get_temp::<bool>(id).unwrap_or(false));
                            response.context_menu(|ui| {
                                let entries = if projects && gantt { crate::menus::PROJECT_CHART_CONTEXT } else if projects { crate::menus::PROJECT_CONTEXT } else if wbs && gantt { crate::menus::WBS_CHART_CONTEXT } else if wbs { crate::menus::WBS_CONTEXT } else if row.group { crate::menus::ACTIVITY_GROUP_CONTEXT } else if gantt { crate::menus::ACTIVITY_GANTT_CONTEXT } else { crate::menus::ACTIVITY_TABLE_CONTEXT };
                                context_entries_with_paste(ui, entries, &mut context, activities.then_some(row.group && clipboard_available), true, details_visible, true);
                            });
                        }
                        if frozen_cols > 0 {
                            // Repaint the frozen block over whatever scrolled beneath it.
                            let block = Rect::from_min_max(
                                Pos2::new(rect.left() + shift, rect.top()),
                                Pos2::new(rect.left() + shift + cols[frozen_cols], rect.bottom()),
);
                            let selected_row = activities
                                && !row.group
                                && (selected_activities.is_some_and(|set| set.contains(&row.id)) || row.id == selected);
                            ui.painter().rect_filled(block, 0., crate::table::row_fill(i, selected_row, row.group));
                            if let Some(back) = table_back.filter(|_| !selected_row) {
                                ui.painter().rect_filled(block, 0., back);
                            }
                            if let Some(color) = tint.filter(|_| !selected_row) {
                                ui.painter().rect_filled(block, 0., color);
                            }
                            if selected_row { crate::theme::paint_marker(ui.painter(), block); }
                            ui.painter().line_segment([block.right_top(), block.right_bottom()], Stroke::new(1., BORDER));
                            if line_numbers {
                                crate::table::cell(ui, rect, shift + 6., shift + 26., egui::RichText::new((i + 1).to_string()));
                            }
                            for col in 0..frozen.min(texts.len()) {
                                draw_cell(ui, col, shift);
                            }
                            if activities && row.group && frozen > name_col {
                                toggle_group = group_toggle(ui, shift);
                            }
                        }
                        // In-cell editing: a click picks the cell (a second click or a double-click edits it), the
                        // current cell is outlined, and the open editor sits over its cell.
                        if let (Some(grid), Some(table)) = (cells.as_deref_mut(), cell_table)
                            && editable_row(row)
                        {
                            let shown = texts.len().min(base_headers.len());
                            let ln = usize::from(line_numbers);
                            let cell_rect = |col: usize| {
                                let at = if col < frozen { shift } else { 0. };
                                Rect::from_min_max(
                                    Pos2::new(rect.left() + at + cols[col + ln], rect.top()),
                                    Pos2::new(rect.left() + at + cols[col + 1 + ln], rect.bottom()),
)
                            };
                            if (response.clicked() || response.double_clicked()) && !response.secondary_clicked()
                                && let Some(p) = response.interact_pointer_pos()
                            {
                                // Frozen columns are painted on top, so they take the click first.
                                let hit = (0..frozen.min(shown)).chain(frozen..shown).find(|&c| cell_rect(c).contains(p));
                                if let Some(col) = hit {
                                    crate::cell_edit::click(grid, table, &row.id, col, response.double_clicked());
                                }
                            }
                            let editing = grid.editing.as_ref().filter(|e| e.row == row.id).map(|e| e.col);
                            if let Some(col) = editing.filter(|c| *c < shown) {
                                let name = headers.get(col + ln).map_or_else(String::new, |h| h.replace('\n', " "));
                                crate::cell_edit::editor(ui, grid, cell_rect(col), &name);
                            } else if grid.is_current(table, &row.id, grid.col) && grid.col < shown {
                                crate::cell_edit::outline(ui, cell_rect(grid.col));
                            }
                            // The other people in a live project (guests.rs).
                            if let Some(guests) = guests.as_deref().filter(|_| activities) {
                                crate::guests::in_row(ui.painter(), guests, &row.id, &grid.columns, shown, cell_rect);
                            }
                        }
                        if toggle_group || response.clicked() || response.double_clicked() || response.secondary_clicked() || context.is_some() {
                            selection = Some(Selection {
                                id: row.id.clone(),
                                group: row.group,
                                blank: false,
                                edit: response.double_clicked(),
                                context,
                                modifiers: ui.input(|input| input.modifiers),
                                secondary: response.secondary_clicked() || context.is_some(),
                                toggle_group,
                            });
                        }
                    }
                    drop(probe);
                    let painter =
                        ui.painter()
.with_clip_rect(ui.clip_rect().intersect(Rect::from_min_max(
                                Pos2::new(left + chart_at, top),
                                Pos2::new(left + chart_end, top + items.len() as f32 * row_h),
)));
                    // Notebook items: Bar Chart Options' Default Size for Notebook Items, the note wrapped
                    // inside and cut at the box.
                    let o = &gantt.options;
                    for (at, note) in &note_boxes {
                        let frame = Rect::from_min_size(*at, Vec2::new(f32::from(o.notebook_width), f32::from(o.notebook_height)));
                        let boxed = painter.with_clip_rect(painter.clip_rect().intersect(frame));
                        boxed.rect_filled(frame, 2., crate::theme::NOTE_FILL);
                        boxed.rect_stroke(frame, 2., Stroke::new(1., BORDER), egui::StrokeKind::Inside);
                        let galley = boxed.layout(note.clone(), crate::theme::font(crate::theme::CHART), INK, (frame.width() - 6.).max(4.));
                        boxed.galley(frame.min + Vec2::new(3., 2.), galley, INK);
                    }
                    // Bar Chart Options > Collapsed Bars > Show Relationships for Collapsed Bars: with the bands collapsed to
                    // one bar each, a relationship whose activity is hidden under a collapsed band runs to the band's bar.
                    let hidden_band: BTreeMap<&str, &str> = if gantt.options.collapse_to == sam_domain::layouts::CollapseTo::GroupingBands
                        && gantt.options.collapsed_relationships
                    {
                        rows.collapsed.iter().flat_map(|(band, hidden)| hidden.iter().filter(|r| !r.group).map(move |r| (r.id.as_str(), band.as_str()))).collect()
                    } else {
                        BTreeMap::new()
                    };
                    let probe = crate::probe::span("sl: relationship lines");
                    // Each line is drawn from the row's own dates, read once. Without collapsed bands the lines with an end in the rows
                    // shown (or running across them) come from the index kept with the rows; with them, every line is looked at.
                    // On a double-click the lines drawn this frame are kept, to find the one clicked (gantt_link.rs).
                    let double = activities && show_chart && ui.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary));
                    let drawn = std::cell::RefCell::new(Vec::new());
                    let draw_link = |k: usize, pi: usize, si: usize, pred: &str, succ: &str| {
                        let ends = rows.link_ends.get(k).copied().unwrap_or_default();
                        let (from, to) = (index.dates[pi], index.dates[si]);
                        let (from, to) = if gantt.task_bars { (if ends.from_finish { from.1 } else { from.0 }, if ends.to_start { to.0 } else { to.1 }) } else { (from.1, to.0) };
                        if let (Some(x1), Some(x2)) = (
                            first.filter(|_| show_chart).zip(from).map(|(a, b)| crate::gantt_bars::x_of(a, days, chart_at, chart_end, b)),
                            first.filter(|_| show_chart).zip(to).map(|(a, b)| crate::gantt_bars::x_of(a, days, chart_at, chart_end, b)),
) {
                            let p = Pos2::new(left + x1, top + pi as f32 * row_h + row_h / 2.);
                            let s = Pos2::new(left + x2, top + si as f32 * row_h + row_h / 2.);
                            if gantt.task_bars {
                                // Onto a milestone at its middle, onto a bar just inside its start.
                                let onto = if items.at(si).milestone { s.x - 3. } else { s.x };
                                let link = crate::task_sheet::drop_link([p.x, p.y], [onto, s.y], ends, row_h, 6., 5.);
                                let points: Vec<Pos2> = link.line.iter().map(|q| Pos2::new(q[0], q[1])).collect();
                                let blue = crate::gantt_bars::parse_color(sam_domain::task_sheet::LINK);
                                if double { drawn.borrow_mut().push((points.clone(), pred.to_owned(), succ.to_owned())); }
                                painter.add(egui::Shape::line(points, Stroke::new(1., blue)));
                                painter.add(egui::Shape::convex_polygon(link.head.iter().map(|q| Pos2::new(q[0], q[1])).collect(), blue, Stroke::NONE));
                                return;
                            }
                            let elbow = (p.x + 6.).min(s.x - 4.);
                            let points =
                                vec![p, Pos2::new(elbow, p.y), Pos2::new(elbow, s.y), s];
                            if double {
                                drawn.borrow_mut().push((points.clone(), pred.to_owned(), succ.to_owned()));
                            }
                            let style = crate::gantt_bars::line_style(rows, &gantt, pred, succ);
                            let stroke = Stroke::new(style.width, SECONDARY);
                            if style.dashed {
                                painter.extend(egui::Shape::dashed_line(&points, stroke, 4., 3.));
                            } else {
                                painter.add(egui::Shape::line(points, stroke));
                            }
                            painter.line_segment([s - Vec2::new(4., 3.), s], stroke);
                            painter.line_segment([s - Vec2::new(4., -3.), s], stroke);
                        }
                    };
                    if relationship_lines {
                        if hidden_band.is_empty() && cacheable {
                            let lines = index.links.get_or_init(|| LinkIndex::build(&rows.links, &index.row_of, items.len()));
                            for i in lines.drawn_for(&range) {
                                let (pi, si, k) = lines.ends[i as usize];
                                let (pred, succ) = &rows.links[k as usize];
                                draw_link(k as usize, pi as usize, si as usize, pred, succ);
                            }
                        } else {
                            let row_of = |id: &str| index.row_of.get(id).or_else(|| hidden_band.get(id).and_then(|band| index.row_of.get(*band))).map(|&i| i as usize);
                            for (k, (pred, succ)) in rows.links.iter().enumerate() {
                                if hidden_band.get(pred.as_str()).is_some_and(|b| hidden_band.get(succ.as_str()) == Some(b)) {
                                    continue;
                                }
                                if let (Some(pi), Some(si)) = (row_of(pred.as_str()), row_of(succ.as_str())) {
                                    if (pi < range.start && si < range.start) || (pi >= range.end && si >= range.end) {
                                        continue;
                                    }
                                    draw_link(k, pi, si, pred, succ);
                                }
                            }
                        }
                    }
                    // A double-click on a relationship line opens Edit Relationship instead of editing the row under it.
                    if double
                        && !read_only(ui.ctx())
                        && let Some(p) = ui.input(|i| i.pointer.interact_pos()).filter(|p| painter.clip_rect().contains(*p))
                        && let Some(line) = crate::gantt_link::line_at(p, &drawn.borrow())
                    {
                        crate::gantt_link::open_line(ui.ctx(), &line.1, &line.2);
                        if let Some(s) = selection.as_mut() {
                            s.edit = false;
                        }
                    }
                    // Ctrl and the mouse wheel over the chart zoom the timescale.
                    if show_chart {
                        let over = crate::kit::pointer_here(ui).is_some_and(|p| painter.clip_rect().contains(p));
                        crate::gantt_link::wheel_zoom(ui.ctx(), over);
                    }
                    drop(probe);
                    // A live project: where this person points in the chart, and the pointers of the others (guests.rs).
                    if activities && let Some(chart_first) = first.filter(|_| show_chart) {
                        let (from, wide) = (left + chart_at + 12., chart_end - chart_at - 24.);
                        let pointed = crate::kit::pointer_here(ui).filter(|p| painter.clip_rect().contains(*p)).and_then(|p| {
                            let i = ((p.y - top) / row_h).floor();
                            let row = (i >= 0. && range.contains(&(i as usize))).then(|| items.at(i as usize)).filter(|row| !row.group)?;
                            Some((row.id.clone(), crate::guests::day_at(chart_first, days, wide, p.x - from)?))
                        });
                        crate::guests::set_pointed(ui.ctx(), pointed);
                        for guest in guests.iter().flat_map(|guests| guests.iter()) {
                            let (Some(day), Some(i)) = (guest.day, range.clone().find(|i| items.at(*i).id == guest.activity)) else { continue };
                            let Some(noon) = day.and_hms_opt(12, 0, 0) else { continue };
                            let x = left + crate::gantt_bars::x_of(chart_first, days, chart_at, chart_end, noon);
                            // It goes there as the hand does, not from day to day.
                            let way = |axis: u8, to: f32| crate::glide::glide(ui.ctx(), egui::Id::unique(("guest-way", &guest.name, axis)), f64::from(to)) as f32;
                            let (x, down) = (from + way(0, x - from), way(1, (i as f32 + 0.5) * row_h));
                            if x >= from { crate::guests::pointer(&painter, guest, Pos2::new(x, top + down)); }
                        }
                    }
                    // The progress line: down the
                    // data date, bending out to each activity's progress point and back.
                    if activities && gantt.options.progress_line
                        && let (Some(chart_first), Some(dd)) = (first.filter(|_| show_chart), date(&rows.data_date))
                    {
                        let o = &gantt.options;
                        let x_at = |t: NaiveDateTime| left + crate::gantt_bars::x_of(chart_first, days, chart_at, chart_end, t);
                        let dd_x = x_at(dd);
                        let mut points = Vec::new();
                        for i in range.clone() {
                            let row = items.at(i);
                            let (row_top, row_mid) = (top + i as f32 * row_h, top + i as f32 * row_h + row_h / 2.);
                            points.push(Pos2::new(dd_x, row_top));
                            if row.group {
                                continue;
                            }
                            let input = crate::bar_chart_options::ProgressInput {
                                start: date(&row.start),
                                finish: date(&row.finish),
                                remaining_start: date(&row.remaining_start),
                                // The baseline Bar Chart Options names: the Project Baseline or the Primary Baseline.
                                baseline: rows.progress_baselines.get(&row.id).and_then(|(s, f)| Some((date(s)?, date(f)?))),
                                percent: rows.percent.get(&row.id).copied(),
                                finished: row.actual_finish,
                            };
                            if let Some(p) = crate::bar_chart_options::progress_point(o.progress_points, &input, dd) {
                                points.push(Pos2::new(x_at(p), row_mid));
                                points.push(Pos2::new(dd_x, row_top + row_h));
                            }
                        }
                        points.push(Pos2::new(dd_x, top + range.end as f32 * row_h));
                        let color = crate::compat_pickers::parse_hex(&o.progress_color).map_or(crate::theme::CRITICAL, crate::compat_pickers::rgb);
                        painter.add(egui::Shape::line(points, Stroke::new(f32::from(o.progress_width).max(1.), color)));
                    }
                });
            // Bar Chart Options > General > Show Legend: the drawn bars' pictures and names at the bottom of
            // the chart's visible part.
            if show_chart && gantt.options.show_legend {
                let visible = vertical_output.inner_rect.intersect(ui.clip_rect());
                let chart_area = Rect::from_min_max(Pos2::new((vertical_output.inner_rect.left() + chart_at).max(visible.left()), visible.top()), visible.max);
                if chart_area.is_positive() {
                    let entries = crate::bar_chart_options::legend_entries(&gantt);
                    let legend = crate::bar_chart_options::paint_legend(&ui.painter().with_clip_rect(chart_area), chart_area, &entries);
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::NULL.with("gantt-legend-rect"), legend));
                }
            }
            if activities || projects || wbs {
                let blank_top = (vertical_output.inner_rect.top() + vertical_output.content_size.y
                    - vertical_output.state.clamped_offset().y).max(vertical_output.inner_rect.top());
                if blank_top < vertical_output.inner_rect.bottom() {
                    let blank = Rect::from_min_max(Pos2::new(vertical_output.inner_rect.left(), blank_top), vertical_output.inner_rect.max);
                    let response = ui.interact(blank, ui.scope_id().with("schedule-grid-blank"), egui::Sense::click());
                    let place_id = response.id.with("compat-context-place");
                    if response.secondary_clicked() {
                        let chart = show_chart && response.interact_pointer_pos().is_some_and(|p| p.x >= vertical_output.inner_rect.left() + chart_at);
                        ui.ctx().data_mut(|d| d.insert_temp(place_id, chart));
                    }
                    let chart = ui.ctx().data(|d| d.get_temp::<bool>(place_id).unwrap_or(false));
                    let mut context = None;
                    let entries = if activities { crate::menus::ACTIVITY_BLANK_CONTEXT }
                        else if projects && chart { crate::menus::PROJECT_CHART_CONTEXT }
                        else if projects && rows.items.iter().any(|r| !r.group && r.id == selected) { crate::menus::PROJECT_CONTEXT }
                        else if projects { crate::menus::PROJECT_BLANK_NO_SELECTION_CONTEXT }
                        else if chart { crate::menus::WBS_CHART_CONTEXT }
                        else { crate::menus::WBS_CONTEXT };
                    response.context_menu(|ui| context_entries_with_paste(ui, entries, &mut context, None, false, details_visible, true));
                    if let Some(cmd) = context {
                        selection = Some(Selection { id: String::new(), group: false, blank: true, edit: false, context: Some(cmd), modifiers: egui::Modifiers::NONE, secondary: true, toggle_group: false });
                    }
                }
            }
        });
    if frozen > 0 {
        let now = scroll.state.clamped_offset().x.max(0.);
        if (now - shift).abs() > 0.5 {
            ui.ctx().request_repaint();
        }
        ui.ctx().data_mut(|d| d.insert_temp(offset_id, now));
    }
    if pane < table {
        // The chart is drawn at this frame's offset next frame (as the frozen columns are).
        let now = scroll.state.clamped_offset().x.max(0.);
        if (now - pane_scroll).abs() > 0.5 {
            ui.ctx().request_repaint();
        }
        ui.ctx().data_mut(|d| d.insert_temp(pane_id, now));
    }
    selection
}

#[cfg(test)]
mod review_regressions {
    use super::*;

    #[test]
    fn critical_rows_use_fractional_float_and_configured_threshold() {
        let mut doc = sam_commands::new_document("COMPAT-TEST", "Float", "2026-11-09 08:00").unwrap();
        doc.settings.critical_threshold_hours = 2;
        let mut session = sam_commands::Session::new(doc).unwrap();
        for id in ["BELOW", "EQUAL", "ABOVE", "MISSING"] {
            session.execute(sam_commands::Command::UpsertActivity {
                previous_id: None,
                id: id.into(),
                name: id.into(),
                wbs: "ROOT".into(),
                duration_hours: 8,
            }).unwrap();
        }
        let mut state = session.state().clone();
        state.calculation = Some(sam_domain::workspace::CalculatedSchedule {
            input_sha256: String::new(),
            settings_sha256: String::new(),
            engine_source_sha256: String::new(),
            profile: String::new(),
            transition_v1: None,
            open_project_finishes_v1: None,
            linked_schedule_v1: None,
            closed_links_v1: None,
            compat_conversion_v1: None,
            project_finish_v1: None,
            leveled_v1: false,
            activities: [("BELOW", "-0.25"), ("EQUAL", "2.0"), ("ABOVE", "2.25"), ("MISSING", "")]
.into_iter()
.map(|(activity, float)| sam_domain::ActivityResult {
                    key: sam_domain::ActivityKey { project: "COMPAT-TEST".into(), activity: activity.into() },
                    values: BTreeMap::from([("total_float_hr_cnt".into(), float.into())]),
                })
.collect(),
        });
        let rows = from_state(&state);
        let critical: Vec<_> = rows.items.iter().filter(|row| row.critical).map(|row| row.id.as_str()).collect();
        assert_eq!(critical, ["BELOW", "EQUAL"]);
        state.document.settings.critical_method = "longest_path".into();
        assert!(from_state(&state).items.iter().all(|row| !row.critical));
        state.calculation.as_mut().unwrap().activities[2].values.insert("sam_longest_path_v1".into(), "Y".into());
        let longest = from_state(&state);
        assert_eq!(longest.items.iter().filter(|row|row.critical).map(|row|row.id.as_str()).collect::<Vec<_>>(), ["ABOVE"]);
    }

    #[test]
    fn pointer_click_on_name_text_selects_row() {
        // Headless egui event routing; this does not control a Windows window.
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let rows = Rows {
            items: vec![Row {
                estimates: Default::default(),
                id: "A1000".into(),
                name: "Establish site".into(),
                duration: "16h".into(),
                start: String::new(),
                finish: String::new(),
                group: false,
                depth: 0,
                critical: false,
                milestone: false,
                actual_start: false,
                actual_finish: false,
                remaining_start: String::new(),
                total_float: FloatValue::NotCalculated,
            }],
..Rows::default()
        };
        let mut selected = None;
        let mut frame = |time, events| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440., 400.))),
                time: Some(time),
                events,
..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                if let Some(s) = show(ui, &rows, "", false, "") {
                    selected = Some(s);
                }
            });
            output.textures_delta.clear(); // Headless event test has no GPU renderer.
        };
        frame(0., vec![]);
        let p = Pos2::new(175., 65.);
        frame(
            0.1,
            vec![
                egui::Event::PointerMoved(p),
                egui::Event::PointerButton {
                    pos: p,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
);
        frame(
            0.2,
            vec![egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
);
        assert_eq!(
            selected.expect("Text must not intercept the row click").id,
            "A1000"
);
    }
}
