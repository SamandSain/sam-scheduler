//! The Projects window's own bar chart layout. The standard behaviour opens View > Bars, its Options... and View > Time Scale
//! Bars is TfrmEditGantt over the standard three Projects bars, Bar Chart Options has the General and Sight Lines tabs only,
//! `chart`), not to a project, so they open and apply with no project open.
//!
//! boxes): All EPS Elements (#FFFF80, a thin bar at the top with white start and finish triangles, shape code 2), All
//! Projects (#80FF00, a full bar) and Summary (#FFFF00, a thin bar at the top with triangles), each with Timescale
//! "Current Bar" (the row's start to its finish) and Row 1. The chart draws them through the Activities chart's
//! drawing ([`ProjectsChart::gantt`]): an EPS row is the chart's group band, a project row its ordinary bar.
use crate::layouts::{
    BarChartOptions, BarEnd, BarKind, BarLabel, BarRow, BarSetting, GanttSettings, LabelSide, Timescale, MAX_BAR_NAME_CHARS, COMPAT_BAR_SHAPES,
    COMPAT_END_SHAPES, COMPAT_PATTERNS,
};
use serde::{Deserialize, Serialize};

/// The standard Filter column of the Projects window's Bars list: which rows get the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectBarFilter {
    /// The EPS nodes (the chart's group bands).
    AllEpsElements,
    /// The projects.
    AllProjects,
    /// Summarized rows (the standard Tools > Summarize data): a project row whose project has a stored summary (SAM's Tools >
    /// Summarize Project, `crate::summaries`) gets the bar from the summary's project start to its finish. A
    /// project never summarized gets none, as in the standard behaviour, and SAM summarizes no EPS node.
    Summary,
}
impl ProjectBarFilter {
    pub const ALL: [Self; 3] = [Self::AllEpsElements, Self::AllProjects, Self::Summary];
    pub fn label(self) -> &'static str {
        match self {
            Self::AllEpsElements => "All EPS Elements",
            Self::AllProjects => "All Projects",
            Self::Summary => "Summary",
        }
    }
    /// The bar of the Activities chart's drawing this filter is drawn as: an EPS row is a group band (WBS summary),
    /// a project row an ordinary bar (the Projects rows are never milestones, so a project with no span still gets
    /// its bar). Summary is drawn through the chart's span bar of the Project baseline slot: the Projects rows carry no
    /// baselines, and the window fills that slot's spans with the stored summaries' dates (app.rs refresh_projects).
    pub fn kinds(self) -> &'static [BarKind] {
        match self {
            Self::AllEpsElements => &[BarKind::WbsSummary],
            Self::AllProjects => &[BarKind::Planned],
            Self::Summary => &[BarKind::Baseline],
        }
    }
}

/// (the row's start to its finish); no other choice was read, so SAM offers this one.
pub const CURRENT_BAR: &str = "Current Bar";

/// The standard Row spinner for a bar: 1 to 3.
pub const MAX_PROJECT_BAR_ROW: u8 = 3;

fn one() -> u8 {
    1
}
fn is_one(n: &u8) -> bool {
    *n == 1
}
fn is_zero(n: &u8) -> bool {
    *n == 0
}
fn no_label() -> BarLabel {
    BarLabel::None
}
fn right() -> LabelSide {
    LabelSide::Right
}
fn is_no_label(l: &BarLabel) -> bool {
    *l == BarLabel::None
}
fn is_right(s: &LabelSide) -> bool {
    *s == LabelSide::Right
}

/// One bar of the Projects window's Bars list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectBar {
    /// The standard Name column (shown in the legend).
    pub name: String,
    /// The standard Display check box.
    pub show: bool,
    pub filter: ProjectBarFilter,
    /// The bar's colour, #RRGGBB.
    pub color: String,
    /// The standard Bar Style shape of the bar itself (one of COMPAT_BAR_SHAPES; 1 a full bar, 2 thin at the top).
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub middle_shape: u8,
    /// The bar's fill pattern (one of COMPAT_PATTERNS; 0 solid).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pattern: u8,
    /// The standard Bar Style start and finish endpoints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<BarEnd>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<BarEnd>,
    /// The standard Row spinner (1 to 3; 1 by default).
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub row: u8,
    /// The standard Bar Labels: the label (ID, name, start or finish of the row) and its position.
    #[serde(default = "no_label", skip_serializing_if = "is_no_label")]
    pub label: BarLabel,
    #[serde(default = "right", skip_serializing_if = "is_right")]
    pub label_side: LabelSide,
    /// The standard Bar Labels Add: further labels beside the first (position and field; the project's ID, name, start or finish).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_labels: Vec<crate::layouts::BarLabelEntry>,
}
impl ProjectBar {
    /// The labels a Projects bar offers: the row's ID, name, start and finish (the standard project fields of the same name).
    pub const LABELS: [(BarLabel, &'static str); 5] = [
        (BarLabel::None, "No label"),
        (BarLabel::Id, "Project ID"),
        (BarLabel::Name, "Project Name"),
        (BarLabel::Start, "Start"),
        (BarLabel::Finish, "Finish"),
    ];

    /// A new bar for `filter` as the standard Add gives it (the filter's default look).
    pub fn new(filter: ProjectBarFilter) -> Self {
        default_bars().into_iter().find(|b| b.filter == filter).unwrap_or_else(|| Self {
            name: filter.label().to_owned(),
            show: true,
            filter,
            color: "#80FF00".into(),
            middle_shape: 1,
            pattern: 0,
            start: None,
            end: None,
            row: 1,
            label: BarLabel::None,
            label_side: LabelSide::Right,
            extra_labels: Vec::new(),
        })
    }

    pub fn lane(&self) -> BarRow {
        match self.row {
            2 => BarRow::Bottom,
            3 => BarRow::Top,
            _ => BarRow::Middle,
        }
    }

    fn validate(&self) -> Result<(), String> {
        let n = self.name.chars().count();
        if n == 0 || n > MAX_BAR_NAME_CHARS || self.name.trim() != self.name || self.name.chars().any(char::is_control) {
            return Err(format!("A Projects bar's name must be 1 to {MAX_BAR_NAME_CHARS} characters without outer spaces or control characters."));
        }
        if !crate::layouts::is_hex_color(&self.color) {
            return Err(format!("The {} bar color must be written #RRGGBB ({:?} is not).", self.name, self.color));
        }
        if !COMPAT_BAR_SHAPES.contains(&self.middle_shape) || !COMPAT_PATTERNS.contains(&self.pattern) {
            return Err(format!("The {} bar's shape or pattern is not one of the available ones.", self.name));
        }
        for end in [&self.start, &self.end].into_iter().flatten() {
            if !COMPAT_END_SHAPES.contains(&end.shape) || !COMPAT_PATTERNS.contains(&end.pattern) || end.color.as_deref().is_some_and(|c| !crate::layouts::is_hex_color(c)) {
                return Err(format!("The {} bar's start or finish style is not one of the available ones.", self.name));
            }
        }
        if !(1..=MAX_PROJECT_BAR_ROW).contains(&self.row) {
            return Err(format!("The {} bar's Row is 1 to {MAX_PROJECT_BAR_ROW}.", self.name));
        }
        if !Self::LABELS.iter().any(|(l, _)| *l == self.label) {
            return Err(format!("The {} bar's label is the project's ID, name, start or finish.", self.name));
        }
        if self.extra_labels.len() > crate::layouts::MAX_EXTRA_LABELS
            || self.extra_labels.iter().any(|e| !Self::LABELS.iter().any(|(l, _)| *l == e.field) || e.field == BarLabel::None)
        {
            return Err(format!("The {} bar's further labels are the project's ID, name, start or finish (at most {}).", self.name, crate::layouts::MAX_EXTRA_LABELS));
        }
        Ok(())
    }

    /// The bar as one of the Activities chart's bar settings (its look; the kind says which rows get it).
    pub fn setting(&self) -> BarSetting {
        BarSetting {
            show: Some(self.show),
            color: Some(self.color.clone()),
            row: Some(self.lane()),
            label: Some(self.label),
            label_side: (self.label_side != LabelSide::Right).then_some(self.label_side),
            shape: None,
            filter: None,
            name: Some(self.name.clone()),
            middle_shape: Some(self.middle_shape),
            pattern: (self.pattern != 0).then_some(self.pattern),
            start: self.start.clone(),
            end: self.end.clone(),
            notebook: None,
            extra_labels: self.extra_labels.clone(),
            group_band: None,
            when_collapsed: None,
            timescale: None,
            neck_calendar: None,
            neck_activity: None,
        }
    }
}

/// The standard three Projects bars, in the standard list order. The EPS and project bars carry their finish
/// date on the right, as the 25.12 release's Projects window draws them;
/// `setting` passes each bar's own label, None included, so SAM's Activities default (the name) never applies here.
pub fn default_bars() -> Vec<ProjectBar> {
    let triangle = |color: Option<&str>| Some(BarEnd { shape: 2, color: color.map(str::to_owned), pattern: 0 });
    vec![
        ProjectBar {
            name: "All EPS Elements".into(),
            show: true,
            filter: ProjectBarFilter::AllEpsElements,
            color: "#FFFF80".into(),
            middle_shape: 2,
            pattern: 0,
            start: triangle(Some("#FFFFFF")),
            end: triangle(Some("#FFFFFF")),
            row: 1,
            label: BarLabel::Finish,
            label_side: LabelSide::Right,
            extra_labels: Vec::new(),
        },
        ProjectBar {
            name: "All Projects".into(),
            show: true,
            filter: ProjectBarFilter::AllProjects,
            color: "#80FF00".into(),
            middle_shape: 1,
            pattern: 0,
            start: None,
            end: None,
            row: 1,
            label: BarLabel::Finish,
            label_side: LabelSide::Right,
            extra_labels: Vec::new(),
        },
        ProjectBar {
            name: "Summary".into(),
            show: true,
            filter: ProjectBarFilter::Summary,
            color: "#FFFF00".into(),
            middle_shape: 2,
            pattern: 0,
            start: triangle(None),
            end: triangle(None),
            row: 1,
            label: BarLabel::None,
            label_side: LabelSide::Right,
            extra_labels: Vec::new(),
        },
    ]
}

fn is_default_options(o: &BarChartOptions) -> bool {
    o.is_default()
}

/// The Projects window's bar chart: its Bars list (omitted: The standard three; an empty list draws none), Bar Chart Options (General and Sight Lines are
/// the tabs the standard behaviour offers here) and Time Scale. Every part is omitted while it is the standard default, so a layout without a
/// chart and a layout with the standard chart read the same.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectsChart {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bars: Option<Vec<ProjectBar>>,
    #[serde(default, skip_serializing_if = "is_default_options")]
    pub options: BarChartOptions,
    #[serde(default, skip_serializing_if = "Timescale::is_default")]
    pub timescale: Timescale,
}
impl ProjectsChart {
    pub fn is_default(&self) -> bool {
        self.bars.is_none() && self.options.is_default() && self.timescale.is_default()
    }

    /// The Bars list as shown: the layout's own, or the standard three.
    pub fn bar_list(&self) -> Vec<ProjectBar> {
        self.bars.clone().unwrap_or_else(default_bars)
    }

    /// Keeps `list` as the Bars list, writing nothing when it is the standard three.
    pub fn set_bars(&mut self, list: Vec<ProjectBar>) {
        self.bars = (list != default_bars()).then_some(list);
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.bars.as_ref().is_some_and(|b| b.len() > ProjectBarFilter::ALL.len() * 2) {
            return Err("The Projects window keeps at most six bars.".into());
        }
        for bar in self.bars.iter().flatten() {
            bar.validate()?;
        }
        self.options.validate()?;
        self.timescale.validate()
    }

    /// The chart as the Activities chart's Gantt settings, which draw it: each shown bar of the list as the bar kinds
    /// its filter draws (the first bar of a filter wins), in the list's order; every other kind is left out of the list
    /// and not drawn. The options and time scale are the chart's own.
    pub fn gantt(&self) -> GanttSettings {
        let mut g = GanttSettings { options: self.options.clone(), timescale: self.timescale.clone(), ..Default::default() };
        // Nothing else of the Activities chart is drawn (relationships belong to activities).
        g.relationship_lines = Some(false);
        for bar in self.bar_list() {
            for &kind in bar.filter.kinds() {
                if g.order.contains(&kind) {
                    continue;
                }
                g.bars.insert(kind, bar.setting());
                g.order.push(kind);
            }
        }
        if g.order.is_empty() {
            // Every bar deleted: an empty list keeps nothing drawn (an empty order means SAM's own list).
            g.order.push(BarKind::Baseline);
            g.bars.insert(BarKind::Baseline, BarSetting { show: Some(false), ..Default::default() });
        }
        g
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_line_and_data_date_options_are_kept_with_the_projects_chart() {
        let mut chart = ProjectsChart::default();
        chart.options.progress_width = 5;
        chart.options.data_date_color = "#123456".into();
        let json = serde_json::to_value(&chart).unwrap();
        assert_eq!(json["options"]["progress_width"], 5);
        let back: ProjectsChart = serde_json::from_value(json).unwrap();
        assert_eq!((back.options.progress_width, back.options.data_date_color.as_str()), (5, "#123456"));
    }

    #[test]
    fn reference_three_projects_bars_are_the_default_and_are_not_written() {
        let chart = ProjectsChart::default();
        let list = chart.bar_list();
        assert_eq!(list.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["All EPS Elements", "All Projects", "Summary"]);
        assert_eq!(list.iter().map(|b| b.color.as_str()).collect::<Vec<_>>(), ["#FFFF80", "#80FF00", "#FFFF00"]);
        assert!(list.iter().all(|b| b.show && b.row == 1));
        assert_eq!(serde_json::to_string(&chart).unwrap(), "{}");
        let mut set = ProjectsChart::default();
        set.set_bars(default_bars());
        assert!(set.is_default(), "The standard list keeps nothing");
        assert!(chart.validate().is_ok());
    }

    #[test]
    fn the_chart_draws_eps_rows_as_bands_and_projects_as_bars_in_list_order() {
        let mut chart = ProjectsChart::default();
        let mut list = chart.bar_list();
        list.swap(0, 1);
        list[0].color = "#112233".into();
        chart.set_bars(list);
        let g = chart.gantt();
        assert_eq!(g.order, [BarKind::Planned, BarKind::WbsSummary, BarKind::Baseline], "Summary is the span bar (gapsK)");
        assert_eq!(g.resolved(BarKind::Planned).color, "#112233");
        assert!(g.drawn(BarKind::WbsSummary) && g.drawn(BarKind::Planned));
        assert!(!g.listed(BarKind::Critical) && !g.listed(BarKind::Actual), "only the Projects bars are drawn");
        assert_eq!(g.relationship_lines, Some(false));
        // A hidden bar (Display cleared) is listed but not drawn; a deleted list draws nothing.
        let mut hidden = ProjectsChart::default();
        let mut list = hidden.bar_list();
        list[1].show = false;
        hidden.set_bars(list);
        assert!(!hidden.gantt().drawn(BarKind::Planned));
        let none = ProjectsChart { bars: Some(vec![default_bars().remove(2)]), ..Default::default() };
        let mut emptied = ProjectsChart::default();
        emptied.set_bars(Vec::new());
        assert!(emptied.bar_list().is_empty() && !emptied.is_default(), "Delete of every bar keeps an empty list");
        assert!(emptied.gantt().order.iter().all(|k| !emptied.gantt().drawn(*k)));
        assert_eq!(none.gantt().order, [BarKind::Baseline], "Summary alone: the summarized span bar only (gapsK)");
        assert!(none.gantt().drawn(BarKind::Baseline) && !none.gantt().drawn(BarKind::Planned));
    }

    #[test]
    fn projects_chart_round_trips_and_validates() {
        let mut chart = ProjectsChart::default();
        let mut list = chart.bar_list();
        list[1].label = BarLabel::Name;
        list[1].row = 2;
        chart.set_bars(list);
        chart.timescale.ordinal = true;
        chart.timescale.ordinal_start = Some("DD".into());
        chart.options.show_legend = true;
        let text = serde_json::to_string(&chart).unwrap();
        let back: ProjectsChart = serde_json::from_str(&text).unwrap();
        assert_eq!(back, chart);
        assert!(chart.validate().is_ok());
        assert_eq!(chart.bar_list()[1].lane(), BarRow::Bottom);
        let mut bad = chart.clone();
        bad.bars.as_mut().unwrap()[0].color = "yellow".into();
        assert!(bad.validate().unwrap_err().contains("#RRGGBB"));
        let mut bad = chart.clone();
        bad.bars.as_mut().unwrap()[0].row = 4;
        assert!(bad.validate().is_err());
        let mut bad = chart;
        bad.bars.as_mut().unwrap()[0].label = BarLabel::Duration;
        assert!(bad.validate().is_err());
    }
}
