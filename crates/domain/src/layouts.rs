//! Local Activities presentation. No schedule inputs or imported layout semantics.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Newest saved layout schema this build reads. Version 1 had no version field and the first
/// eight columns only; version 2 added the catalog, widths and frozen columns; version 3 adds
/// named filters and group levels; version 4 adds the Gantt chart settings (bars, relationship
/// lines, timescale); version 5 adds nested filter groups, highlight mode, between and within
/// operators, per-level group order, titles and bands, and summary rules per column. A layout is
/// written as version 3, 4 or 5 only when it uses those settings.
pub const LAYOUT_VERSION: u32 = 5;
/// The version a layout with Gantt settings (and nothing of version 5) is written as.
pub const GANTT_VERSION: u32 = 4;
/// The version a layout with named filters or group levels (and no Gantt settings) is written as.
pub const FILTER_VERSION: u32 = 3;
/// The version a layout without filters or group levels is written as.
pub const BASE_VERSION: u32 = 2;
/// Limits on filters and grouping.
pub const MAX_FILTERS: usize = 16;
pub const MAX_RULES: usize = 16;
pub const MAX_GROUP_LEVELS: usize = 4;
pub const MAX_RULE_VALUE_BYTES: usize = 128;
/// Nested filter groups (version 5): how deep, and how many rules and groups one filter holds.
pub const MAX_FILTER_DEPTH: usize = 4;
pub const MAX_FILTER_NODES: usize = 64;
pub const MAX_TITLE_BYTES: usize = 64;
pub const EXTERNAL_RELATIONSHIPS_FILTER_NAME: &str = "Has External Relationships";
/// User-defined filter names exclude control characters, including on old layouts.
pub const EXTERNAL_RELATIONSHIPS_FILTER_KEY: &str = "\u{001f}has_external_relationships";
/// Column width limits, in screen points.
pub const MIN_COLUMN_WIDTH: u16 = 40;
pub const MAX_COLUMN_WIDTH: u16 = 600;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum ActivityColumn {
    Id,
    Name,
    Wbs,
    OriginalDurationHours,
    Start,
    Finish,
    TotalFloatHours,
    Status,
    // Version 2 catalog: only values SAM already holds on an activity or in its ordinary CPM.
    ActivityType,
    Calendar,
    DurationType,
    RemainingDurationHours,
    ActualStart,
    ActualFinish,
    EarlyStart,
    EarlyFinish,
    LateStart,
    LateFinish,
    FreeFloatHours,
    ExpectedFinish,
    WbsName,
    /// SAM-only, shared server: the account that owns the activity (ACTIVITIES-021). Blank in a standalone workspace.
    Owner,
    /// SAM-only, shared server: comments by others the viewer has not read (ACTIVITIES-020). Blank in a standalone workspace.
    UnreadComments,
    /// RESOURCES-017: the ID of the activity's primary resource; blank when it has none.
    PrimaryResource,
    /// Local resource feedback not yet marked read (ACTIVITIES-019); blank when none.
    NewFeedback,
    HasExternalRelationships,
    BlProjectMatch,
    Bl1Match,
    Bl2Match,
    Bl3Match,
    EstimateTimeToComplete,
    EtcLaborUnits,
    /// The standard Activity Leveling Priority (TASK.priority_type): Top, High, Normal, Low or Lowest.
    LevelingPriority,
    /// The standard Critical Path Number: the number of the path the Activity Critical Path view puts the activity on.
    /// Blank when no critical path is shown; the desktop fills it from the view, so no stored calculation holds it.
    CriticalPathNumber,
    /// The standard Est Weight (Activities Columns dialog, General; TASK.est_wt): the activity's top-down estimation weight, 1
    /// unless one was set. Top Down Estimation spreads a WBS element's units over its activities by it.
    EstWeight,
    /// The standard Auto Compute Actuals (TASK.auto_compute_act_flag): the activity's assignments take their actuals from its
    /// progress. edits it as a column, not in the Resources tab.
    AutoComputeActuals,
    /// The standard Longest Path (TASK.driving_path_flag, General group of View > Columns): Yes for an activity on the longest
    /// path the last Schedule calculated (sam_longest_path_v1 = Y), No off it, blank when that Schedule did not
    /// calculate it.
    LongestPath,
    /// The standard Critical (General group): Yes when the last Schedule marks the activity critical by the project's
    /// Define critical activities as (Longest Path membership, or Total Float at or below the threshold), as the
    /// Gantt chart draws it; No otherwise; blank with no Schedule.
    Critical,
    /// The standard Primary Constraint (TASK.cstr_type): the activity's primary constraint kind (start_on, finish_on_or_before,
    ///...), blank when it has none.
    PrimaryConstraint,
    /// The standard Secondary Constraint (TASK.cstr_type2), blank when it has none.
    SecondaryConstraint,
    /// The standard Primary Constraint Date (TASK.cstr_date), blank when the constraint has none. Microsoft Project's Deadline is a Finish On
    /// or Before with its date.
    PrimaryConstraintDate,
    /// The standard Secondary Constraint Date (TASK.cstr_date2).
    SecondaryConstraintDate,
    /// Non What-If filter).
    ProjectStatus,
    /// The standard Duration % Complete: the share of the original duration done,
    /// (Original - Remaining) / Original, 100% once finished; a column of the standard Classic Schedule Layout.
    DurationPercentComplete,
    /// The standard Resources: the names of the activity's resources in assignment order,
    /// "Res 2, Excavator". Primary Resource stays its own column (rsrc_id).
    Resources,
    /// The standard Budgeted Total Cost: the activity's
    /// Activities print: $1,000.00, $0.00, $1,120.00.
    BudgetedTotalCost,
    /// The standard Schedule % Complete: where the
    /// data date falls between the activity's planned start and finish in the project baseline (the current project
    /// print: A1110 83.33%, A1020 71.43%, the LOE A1100 and the Start milestone A1000 100%, A1060 0%.
    SchedulePercentComplete,
    /// Predecessors (pred_list): the activity's predecessors in ID order, with the kind of link and the lag where it is not simply
    /// finish to start: "A1010, A1020SS+2d" (sam_commands::typed_links; typed into the cell the same way). Ontario's highway
    /// contracts want them on every printed schedule (GC 7.01.07.03; 28 Dec 2026).
    Predecessors,
    /// Successors (succ_list), as Predecessors.
    Successors,
    /// The signs in front of a task as Microsoft Project shows them (29 Dec 2026): finished, tied to a date, has a note. The cell says
    /// them in words ("Finished, Finish On or Before, Note"); the table draws a small picture for each.
    Indicators,
    /// Microsoft Project's Task Mode: "Auto Scheduled", or "Manually Scheduled" where a Mandatory Start or Finish holds the dates
    /// whatever the links say.
    TaskMode,
}
impl ActivityColumn {
    /// Every column of the version 2 catalog, in the order the chooser offers them.
    pub const ALL: [ActivityColumn; 51] = [
        Self::Id,
        Self::Name,
        Self::Wbs,
        Self::WbsName,
        Self::ActivityType,
        Self::Status,
        Self::Calendar,
        Self::DurationType,
        Self::OriginalDurationHours,
        Self::RemainingDurationHours,
        Self::Start,
        Self::Finish,
        Self::ActualStart,
        Self::ActualFinish,
        Self::EarlyStart,
        Self::EarlyFinish,
        Self::LateStart,
        Self::LateFinish,
        Self::ExpectedFinish,
        Self::TotalFloatHours,
        Self::FreeFloatHours,
        Self::Owner,
        Self::UnreadComments,
        Self::PrimaryResource,
        Self::NewFeedback,
        Self::HasExternalRelationships,
        Self::BlProjectMatch,
        Self::Bl1Match,
        Self::Bl2Match,
        Self::Bl3Match,
        Self::EstimateTimeToComplete,
        Self::EtcLaborUnits,
        Self::LevelingPriority,
        Self::CriticalPathNumber,
        Self::EstWeight,
        Self::AutoComputeActuals,
        Self::LongestPath,
        Self::Critical,
        Self::PrimaryConstraint,
        Self::SecondaryConstraint,
        Self::PrimaryConstraintDate,
        Self::SecondaryConstraintDate,
        Self::ProjectStatus,
        Self::DurationPercentComplete,
        Self::Resources,
        Self::BudgetedTotalCost,
        Self::SchedulePercentComplete,
        Self::Predecessors,
        Self::Successors,
        Self::Indicators,
        Self::TaskMode,
    ];
    /// The eight columns a version 1 layout may name.
    pub fn in_version_1(self) -> bool {
        matches!(
            self,
            Self::Id
                | Self::Name
                | Self::Wbs
                | Self::OriginalDurationHours
                | Self::Start
                | Self::Finish
                | Self::TotalFloatHours
                | Self::Status
)
    }
    pub const fn label(self) -> &'static str {
        match self {
            Self::Id => "Activity ID",
            Self::Name => "Activity Name",
            Self::Wbs => "WBS",
            Self::OriginalDurationHours => "Original Duration (h)",
            Self::Start => "Start",
            Self::Finish => "Finish",
            Self::TotalFloatHours => "Total Float (h)",
            Self::Status => "Status",
            Self::ActivityType => "Activity Type",
            Self::Calendar => "Calendar",
            Self::DurationType => "Duration Type",
            Self::LevelingPriority => "Leveling Priority",
            Self::CriticalPathNumber => "Critical Path Number",
            Self::EstWeight => "Est Weight",
            Self::AutoComputeActuals => "Auto Compute Actuals",
            Self::LongestPath => "Longest Path",
            Self::Critical => "Critical",
            Self::PrimaryConstraint => "Primary Constraint",
            Self::SecondaryConstraint => "Secondary Constraint",
            Self::PrimaryConstraintDate => "Primary Constraint Date",
            Self::SecondaryConstraintDate => "Secondary Constraint Date",
            Self::ProjectStatus => "Project Status",
            Self::DurationPercentComplete => "Duration % Complete",
            Self::Resources => "Resources",
            Self::BudgetedTotalCost => "Budgeted Total Cost",
            Self::SchedulePercentComplete => "Schedule % Complete",
            Self::Predecessors => "Predecessors",
            Self::Successors => "Successors",
            Self::Indicators => "Indicators",
            Self::TaskMode => "Task Mode",
            Self::RemainingDurationHours => "Remaining Duration (h)",
            Self::ActualStart => "Actual Start",
            Self::ActualFinish => "Actual Finish",
            Self::EarlyStart => "Early Start",
            Self::EarlyFinish => "Early Finish",
            Self::LateStart => "Late Start",
            Self::LateFinish => "Late Finish",
            Self::FreeFloatHours => "Free Float (h)",
            Self::ExpectedFinish => "Expected Finish",
            Self::WbsName => "WBS Name",
            Self::Owner => "Owner",
            Self::UnreadComments => "Unread Comments",
            Self::PrimaryResource => "Primary Resource",
            Self::NewFeedback => "New Feedback",
            Self::HasExternalRelationships => "Has External Relationships",
            Self::BlProjectMatch => "BL Project Match",
            Self::Bl1Match => "BL1 Match",
            Self::Bl2Match => "BL2 Match",
            Self::Bl3Match => "BL3 Match",
            Self::EstimateTimeToComplete => "Estimate Time to Complete (h)",
            Self::EtcLaborUnits => "ETC Labor Units (h)",
        }
    }
    /// Width used when a layout stores none for this column.
    pub fn default_width(self) -> u16 {
        match self {
            Self::Id => 110,
            Self::Name | Self::WbsName => 200,
            Self::Wbs | Self::Calendar => 140,
            Self::OriginalDurationHours => 80,
            Self::RemainingDurationHours => 100,
            Self::Start
            | Self::Finish
            | Self::ActualStart
            | Self::ActualFinish
            | Self::EarlyStart
            | Self::EarlyFinish
            | Self::LateStart
            | Self::LateFinish
            | Self::ExpectedFinish => 125,
            Self::TotalFloatHours => 120,
            Self::FreeFloatHours => 110,
            Self::Status | Self::ActivityType => 130,
            Self::DurationType => 160,
            Self::LevelingPriority => 130,
            Self::CriticalPathNumber => 130,
            Self::EstWeight => 90,
            Self::AutoComputeActuals => 150,
            Self::LongestPath => 110,
            Self::Critical => 90,
            Self::PrimaryConstraint | Self::SecondaryConstraint | Self::PrimaryConstraintDate | Self::SecondaryConstraintDate => 170,
            Self::ProjectStatus => 120,
            Self::DurationPercentComplete => 105,
            Self::Resources => 200,
            Self::BudgetedTotalCost => 130,
            Self::SchedulePercentComplete => 110,
            Self::Predecessors | Self::Successors => 160,
            Self::Indicators => 90,
            Self::TaskMode => 130,
            Self::Owner => 140,
            Self::UnreadComments => 130,
            Self::PrimaryResource => 140,
            Self::NewFeedback => 110,
            Self::HasExternalRelationships => 175,
            Self::BlProjectMatch | Self::Bl1Match | Self::Bl2Match | Self::Bl3Match => 135,
            Self::EstimateTimeToComplete => 190,
            Self::EtcLaborUnits => 145,
        }
    }
    pub const fn baseline_match_slot(self) -> Option<crate::baselines::BaselineSlot> {
        use crate::baselines::BaselineSlot;
        Some(match self {
            Self::BlProjectMatch => BaselineSlot::Project,
            Self::Bl1Match => BaselineSlot::Primary,
            Self::Bl2Match => BaselineSlot::Secondary,
            Self::Bl3Match => BaselineSlot::Tertiary,
            _ => return None,
        })
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ActivityGrouping {
    Wbs,
    None,
}
/// A local sort key. Old saved layouts omit sorting and retain ID order.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ActivitySort {
    pub field: ActivityColumn,
    pub descending: bool,
    /// Sort by a custom column's value instead (LAYOUTS-3; carried as version 5); `field` is then
    /// a placeholder, written as "id". The field must be one of the layout's custom columns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<crate::layout_fields::CustomField>,
}
fn legacy_version() -> u32 {
    1
}
fn is_legacy_version(v: &u32) -> bool {
    *v == 1
}
fn no_frozen(n: &u8) -> bool {
    *n == 0
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(try_from = "serde_json::Value")]
pub struct ActivityLayout {
    /// Absent in a saved version 1 layout, which stays version 1 until it is saved again.
    #[serde(skip_serializing_if = "is_legacy_version")]
    pub version: u32,
    pub columns: Vec<ActivityColumn>,
    pub grouping: ActivityGrouping,
    /// Literal case-insensitive substring of activity ID or name, no query language.
    pub filter: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<ActivitySort>,
    /// Additional keys after `sort`; omitted for older layouts.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sort_then: Vec<ActivitySort>,
    /// Width of a named column, in screen points. A column without an entry uses its default.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub widths: BTreeMap<ActivityColumn, u16>,
    /// How many leading columns stay in view while the table scrolls sideways.
    #[serde(skip_serializing_if = "no_frozen")]
    pub frozen_columns: u8,
    /// Named filters (version 3). Each is a list of rules joined by AND or by OR.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub filters: BTreeMap<String, NamedFilter>,
    /// The named filter applied to the rows, ANDed with the literal `filter` text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_filter: Option<String>,
    /// The standard Filters window: the filters selected together, All / Any of them, Replace or
    /// Highlight. When it names filters it is what the layout applies, in place of `active_filter`.
    #[serde(skip_serializing_if = "FilterSelection::is_default")]
    pub selection: FilterSelection,
    /// Multi-level grouping (version 3). Replaces `grouping`, which must then be none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub group_by: Vec<GroupLevel>,
    /// Gantt chart bars, relationship lines and timescale (version 4).
    #[serde(skip_serializing_if = "GanttSettings::is_default")]
    pub gantt: GanttSettings,
    /// A summary rule per column for group headings (version 5), replacing the column's default.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub summary_rules: BTreeMap<ActivityColumn, GroupTotal>,
    /// The Activity Network view's box fields and spacing (carried as version 5).
    #[serde(skip_serializing_if = "NetworkSettings::is_default")]
    pub network: NetworkSettings,
    /// The Visualizer's swimlanes, order, filters and bar labels (carried as version 5).
    #[serde(skip_serializing_if = "VisualizerSettings::is_default")]
    pub visualizer: VisualizerSettings,
    /// Tracking layout settings (CONTROLS-007, carried as version 5).
    #[serde(skip_serializing_if = "crate::tracking_layout::TrackingSettings::is_default")]
    pub tracking: crate::tracking_layout::TrackingSettings,
    /// Activity code, activity field, project code and resource code columns shown after
    /// `columns` (INTERFACE-007, carried as version 5).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub custom_columns: Vec<crate::layout_fields::CustomField>,
    /// Column titles and alignment, row height and font size of the table (UI-04 Edit Column and
    /// Table Font and Row, carried as version 5).
    #[serde(skip_serializing_if = "TableLook::is_default")]
    pub table: TableLook,
    /// Print and page settings kept with the layout: the Print
    /// dialog starts from them. Absent means SAM's default page setup, as before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<crate::page_setup::PageSetup>,
    /// The standard group band look per level (its layout's Levels: band colour, font face, size, style and colour), level 1
    /// first: a Group and Sort level's bands by the level's place, the WBS grouping's bands by WBS depth (printlane;
    /// carried as version 5). Empty: SAM's own band look (a group level's band colour, else light grey).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub band_fonts: Vec<TextFont>,
    /// The reference's Group and Sort > Display Options (r17; carried as version 5). Default: group totals shown, no grand
    /// totals, every row shown.
    #[serde(skip_serializing_if = "GroupDisplay::is_default")]
    pub group_display: GroupDisplay,
}
/// Group and Sort > Display Options.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GroupDisplay {
    /// "Show Group Totals" cleared: the bands show no column totals.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_group_totals: bool,
    /// "Show Grand Totals": one band over every row with the totals of the whole list.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub grand_totals: bool,
    /// "Show Summaries Only": the bands alone, no activity rows.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub summaries_only: bool,
    /// "Shrink vertical grouping bands".
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shrink_bands: bool,
    /// Group By Options > "Hide if empty": bands with no activity under them (a WBS element with none, or none the filter
    /// lets through) are left out. Cleared (the reference's default) they are shown.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_empty: bool,
}
impl GroupDisplay {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}
/// The order of Activity IDs. IDs that are plain numbers go by their number (9 before 10, as in Microsoft Project) and before
/// the others, which go by their text.
pub fn compare_ids(a: &str, b: &str) -> std::cmp::Ordering {
    fn key(id: &str) -> (bool, usize, &str) {
        let number = !id.is_empty() && id.bytes().all(|c| c.is_ascii_digit());
        let digits = if number { id.trim_start_matches('0') } else { "" };
        (!number, digits.len(), digits)
    }
    key(a).cmp(&key(b)).then_with(|| a.cmp(b))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LayoutFields {
    #[serde(default = "legacy_version")]
    version: u32,
    columns: Vec<ActivityColumn>,
    grouping: ActivityGrouping,
    filter: String,
    #[serde(default)]
    sort: Option<ActivitySort>,
    #[serde(default)]
    sort_then: Vec<ActivitySort>,
    #[serde(default)]
    widths: BTreeMap<ActivityColumn, u16>,
    #[serde(default)]
    frozen_columns: u8,
    #[serde(default)]
    filters: BTreeMap<String, NamedFilter>,
    #[serde(default)]
    active_filter: Option<String>,
    #[serde(default)]
    selection: FilterSelection,
    #[serde(default)]
    group_by: Vec<GroupLevel>,
    #[serde(default)]
    gantt: GanttSettings,
    #[serde(default)]
    summary_rules: BTreeMap<ActivityColumn, GroupTotal>,
    #[serde(default)]
    network: NetworkSettings,
    #[serde(default)]
    visualizer: VisualizerSettings,
    #[serde(default)]
    tracking: crate::tracking_layout::TrackingSettings,
    #[serde(default)]
    custom_columns: Vec<crate::layout_fields::CustomField>,
    #[serde(default)]
    table: TableLook,
    #[serde(default)]
    page: Option<crate::page_setup::PageSetup>,
    #[serde(default)]
    band_fonts: Vec<TextFont>,
    #[serde(default)]
    group_display: GroupDisplay,
}
fn plain_layout_error(message: &str) -> String {
    let quoted = |m: &str| m.split('`').nth(1).map(str::to_owned).unwrap_or_default();
    if message.starts_with("unknown variant") {
        let gantt = [
            ("`wbs_summary`", "a Gantt bar SAM does not offer", "planned, actual, critical, milestone, wbs_summary, baseline"),
            ("`quarter`", "a timescale interval SAM does not offer", "auto, day, week, month, quarter, year"),
            ("`day_month_year`", "a timescale date format SAM does not offer", "day_month_year, iso, month_year"),
            ("`middle`", "a bar row SAM does not offer", "top, middle, bottom"),
            ("`duration`", "a bar label SAM does not offer", "none, id, name, start, finish, duration"),
            ("`left`", "a label side SAM does not offer", "left, right"),
        ];
        if let Some((_, what, offered)) = gantt.iter().find(|(key, _, _)| message.contains(key)) {
            return format!("This layout names {what} ({}). The layout was not changed. Offered: {offered}.", quoted(message));
        }
    }
    if message.starts_with("unknown variant") && message.contains("`equals`") {
        return format!(
            "This layout names a filter operator SAM does not offer ({}). The layout was not changed. Offered operators: {}.",
            quoted(message),
            FilterOperator::ALL.iter().map(|o| o.label()).collect::<Vec<_>>().join(", ")
);
    }
    if message.starts_with("unknown variant") && message.contains("`and`") {
        return format!(
            "This layout joins filter rules in a way SAM does not offer ({}). Use and, or. The layout was not changed.",
            quoted(message)
);
    }
    if message.starts_with("unknown variant") && message.contains("`activity_type`") && !message.contains("`id`") {
        return format!(
            "This layout groups by something SAM does not offer ({}). The layout was not changed. Offered: {}.",
            quoted(message),
            GroupBy::ALL.iter().map(|g| g.label()).collect::<Vec<_>>().join(", ")
);
    }
    if message.starts_with("invalid value: integer") || message.starts_with("invalid type") {
        return format!(
            "This layout has a number SAM cannot use ({}). Column widths run from {MIN_COLUMN_WIDTH} to {MAX_COLUMN_WIDTH}; the frozen column count is a whole number from 0 to 255 that leaves at least one column scrolling. The layout was not changed.",
            quoted(message)
);
    }
    if message.starts_with("missing field") {
        return format!(
            "This layout leaves out a required setting ({}). The layout was not changed.",
            quoted(message)
);
    }
    if message.starts_with("unknown variant") {
        let offered: Vec<_> = ActivityColumn::ALL.iter().map(|c| c.label()).collect();
        return format!(
            "This layout names a column SAM does not offer ({}). The layout was not changed. Offered columns: {}.",
            quoted(message),
            offered.join(", ")
);
    }
    if message.starts_with("unknown field") {
        return format!(
            "This layout names a setting SAM does not offer ({}). The layout was not changed.",
            quoted(message)
);
    }
    format!("This layout cannot be read: {message}")
}
impl TryFrom<serde_json::Value> for ActivityLayout {
    type Error = String;
    fn try_from(value: serde_json::Value) -> Result<Self, String> {
        if let Some(version) = value.get("version") {
            match version.as_u64() {
                Some(1..=5) => {}
                Some(n) if n > u64::from(LAYOUT_VERSION) => {
                    return Err(format!(
                        "This layout was saved by a newer SAM Scheduler (layout version {n}; this build reads versions 1 to {LAYOUT_VERSION}). It was not changed. Open it with the newer build."
));
                }
                _ => {
                    return Err(
                        "This layout has an unreadable version number; it was not changed.".into(),
);
                }
            }
        }
        let f: LayoutFields =
            serde_json::from_value(value).map_err(|e| plain_layout_error(&e.to_string()))?;
        let layout = Self {
            version: f.version,
            columns: f.columns,
            grouping: f.grouping,
            filter: f.filter,
            sort: f.sort,
            sort_then: f.sort_then,
            widths: f.widths,
            frozen_columns: f.frozen_columns,
            filters: f.filters,
            active_filter: f.active_filter,
            selection: f.selection,
            group_by: f.group_by,
            gantt: f.gantt,
            summary_rules: f.summary_rules,
            network: f.network,
            visualizer: f.visualizer,
            tracking: f.tracking,
            custom_columns: f.custom_columns,
            table: f.table,
            page: f.page,
            band_fonts: f.band_fonts,
            group_display: f.group_display,
        };
        if layout.version < LAYOUT_VERSION && layout.uses_version_5() {
            return Err("A layout of version 1 to 4 cannot carry nested filter groups, highlight, between or within rules, group order, titles or bands, summary rules, Activity Network settings, Visualizer settings, Tracking settings, column titles, alignment, row height or font size, Gantt text and curtain attachments, Bar Chart Options, or page setup. Add \"version\": 5 to the layout to use them.".into());
        }
        if layout.version < GANTT_VERSION && layout.uses_version_4() {
            return Err("A layout of version 1 to 3 cannot carry Gantt settings. Add \"version\": 4 to the layout to use them.".into());
        }
        if layout.version < FILTER_VERSION && layout.uses_version_3() {
            return Err("A layout of version 1 or 2 cannot carry named filters or group levels. Add \"version\": 3 to the layout to use them.".into());
        }
        Ok(layout)
    }
}
impl Default for ActivityLayout {
    fn default() -> Self {
        use ActivityColumn::*;
        Self {
            version: BASE_VERSION,
            columns: vec![
                Id,
                Name,
                OriginalDurationHours,
                Start,
                Finish,
                TotalFloatHours,
            ],
            grouping: ActivityGrouping::Wbs,
            filter: String::new(),
            sort: None,
            sort_then: Vec::new(),
            widths: BTreeMap::new(),
            frozen_columns: 0,
            filters: BTreeMap::new(),
            active_filter: None,
            selection: FilterSelection::default(),
            group_by: Vec::new(),
            gantt: GanttSettings::default(),
            summary_rules: BTreeMap::new(),
            network: NetworkSettings::default(),
            visualizer: VisualizerSettings::default(),
            tracking: Default::default(),
            custom_columns: Vec::new(),
            table: TableLook::default(),
            page: None,
            band_fonts: Vec::new(),
            group_display: GroupDisplay::default(),
        }
    }
}
impl ActivityLayout {
    pub fn uses_visualizer_curtains(&self) -> bool {
        self.visualizer.gantt_view || !self.visualizer.curtains.is_empty()
    }

    pub fn uses_external_relationships(&self) -> bool {
        let column = ActivityColumn::HasExternalRelationships;
        self.columns.contains(&column)
            || self.sort.iter().chain(&self.sort_then).any(|sort| sort.custom.is_none() && sort.field == column)
            || self.group_by.iter().any(|level| level.by == GroupBy::HasExternalRelationships)
            || self.active_filter.as_deref() == Some(EXTERNAL_RELATIONSHIPS_FILTER_KEY)
            || self.filters.values().any(|filter| filter.all_rules().iter().any(|rule| rule.field.is_none() && rule.column == column))
    }

    pub fn applied_filter_name(&self) -> Option<&str> {
        if let Some(first) = self.selection.keys.first() {
            return Some(filter_name(first));
        }
        self.active_filter.as_deref().map(|name| default_filter(name).map_or(name, |(shown, _)| shown))
    }

    /// The filter a key names: a Default filter, a Global or User Defined one the layout keeps a copy of, or one of the
    /// layout's own.
    pub fn filter_by_key(&self, key: &str) -> Option<std::borrow::Cow<'_, NamedFilter>> {
        if let Some((_, filter)) = default_filter(key) {
            return Some(std::borrow::Cow::Owned(filter));
        }
        if key.starts_with(GLOBAL_FILTER_PREFIX) || key.starts_with(USER_FILTER_PREFIX) {
            return self.selection.snapshots.get(key).map(std::borrow::Cow::Borrowed);
        }
        self.filters.get(key).map(std::borrow::Cow::Borrowed)
    }

    /// What the layout applies to its rows: The standard Filters window selection (each selected filter a group, joined by All
    /// or Any, highlighted or not), else the single named filter.
    pub fn applied_filter(&self) -> Option<std::borrow::Cow<'_, NamedFilter>> {
        if !self.selection.keys.is_empty() {
            let groups: Vec<NamedFilter> = self.selection.keys.iter().filter_map(|k| self.filter_by_key(k)).map(|f| {
                let mut f = f.into_owned();
                f.highlight = false;
                f.highlight_color = None;
                f
            }).collect();
            return Some(std::borrow::Cow::Owned(NamedFilter {
                combine: self.selection.combine,
                rules: Vec::new(),
                groups,
                highlight: self.selection.highlight,
                highlight_color: None,
            }));
        }
        let name = self.active_filter.as_deref()?;
        match default_filter(name) {
            Some((_, filter)) => Some(std::borrow::Cow::Owned(filter)),
            None => self.filters.get(name).map(std::borrow::Cow::Borrowed),
        }
    }

    /// Whether the layout applies the standard Default Longest Path filter or shows the Longest Path column, so the window can
    /// say when the last Schedule did not calculate the longest path.
    pub fn uses_longest_path(&self) -> bool {
        self.active_filter.as_deref() == Some(LONGEST_PATH_FILTER_KEY) || self.columns.contains(&ActivityColumn::LongestPath)
    }
    pub fn uses_estimates(&self) -> bool {
        let estimate = |column: ActivityColumn| column.kind() == ColumnKind::ExactHours;
        self.columns.iter().copied().any(estimate)
            || self.sort.iter().chain(&self.sort_then).any(|sort| estimate(sort.field))
            || self.filters.values().any(|filter| filter.all_rules().iter().any(|rule| estimate(rule.column)))
            || self.group_by.iter().any(|level| level.by.estimate_column().is_some())
            || BarKind::ALL.into_iter().any(|kind| self.gantt.resolved(kind).label.uses_estimate())
            || self.visualizer.label().uses_estimate()
            || self.network.fields.iter().any(|field| matches!(field, NetworkField::EstimateTimeToComplete | NetworkField::EtcLaborUnits))
    }

    /// True when the layout carries version 3 settings.
    pub fn uses_version_3(&self) -> bool {
        !self.filters.is_empty() || self.active_filter.is_some() || !self.group_by.is_empty()
    }
    /// True when the table shows group rows.
    pub fn uses_version_4(&self) -> bool {
        !self.gantt.is_default()
    }
    /// True when the layout carries version 5 settings: nested filter groups, highlight,
    /// between or within rules, group level order, title, band or totals switch, or summary rules.
    pub fn uses_version_5(&self) -> bool {
        !self.summary_rules.is_empty()
            || !self.network.is_default()
            || !self.visualizer.is_default()
            || !self.tracking.is_default()
            || !self.custom_columns.is_empty()
            || !self.table.is_default()
            || self.gantt.uses_attachments()
            || self.gantt.task_bars
            || self.page.is_some()
            || !self.band_fonts.is_empty()
            || !self.group_display.is_default()
            || self.sort.iter().chain(self.sort_then.iter()).any(|s| s.custom.is_some())
            || self.filters.values().any(NamedFilter::uses_version_5)
            || self.group_by.iter().any(GroupLevel::uses_version_5)
            || !self.selection.is_default()
    }
    /// The rule a group heading uses to total a column: the layout's own, else the column's default.
    pub fn summary_rule(&self, column: ActivityColumn) -> Option<GroupTotal> {
        self.summary_rules.get(&column).copied().or_else(|| column.group_total())
    }
    pub fn is_grouped(&self) -> bool {
        self.grouping == ActivityGrouping::Wbs || !self.group_by.is_empty()
    }
    /// A version 1 layout opened as version 2, or a layout kept at the version its content
    /// needs: same columns, order, sort, filter and every other setting.
    pub fn migrated(&self) -> Self {
        Self {
            version: if self.uses_version_5() {
                LAYOUT_VERSION
            } else if self.uses_version_4() {
                GANTT_VERSION
            } else if self.uses_version_3() {
                FILTER_VERSION
            } else {
                BASE_VERSION
            },
..self.clone()
        }
    }
    /// The heading a column shows: the layout's own title (Edit Column), else the catalog label.
    pub fn column_title(&self, column: ActivityColumn) -> &str {
        self.table.titles.get(&column).map_or(column.label(), String::as_str)
    }
    /// Forget a removed column's width, title, alignment and summary rule.
    pub fn forget_column(&mut self, column: ActivityColumn) {
        self.widths.remove(&column);
        self.summary_rules.remove(&column);
        self.table.titles.remove(&column);
        self.table.align.remove(&column);
    }
    pub fn width_of(&self, column: ActivityColumn) -> u16 {
        self.widths
.get(&column)
.copied()
.unwrap_or_else(|| column.default_width())
    }
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=LAYOUT_VERSION).contains(&self.version) {
            return Err(format!(
                "Layout version {} is not one this SAM Scheduler reads (versions 1 to {LAYOUT_VERSION}).",
                self.version
));
        }
        let distinct: BTreeSet<_> = self.columns.iter().collect();
        if self.columns.is_empty() || distinct.len() != self.columns.len() {
            return Err("Layout columns must be nonempty and unique".into());
        }
        if !self.columns.contains(&ActivityColumn::Id) {
            return Err("A layout must include Activity ID for unambiguous row identity".into());
        }
        if self.version == 1 {
            if let Some(c) = self.columns.iter().find(|c| !c.in_version_1()) {
                return Err(format!("A version 1 layout cannot show {}. Add \"version\": 2 to the layout to use the newer columns.", c.label()));
            }
            if let Some(s) = self
.sort
.iter()
.chain(self.sort_then.iter())
.find(|s| !s.field.in_version_1())
            {
                return Err(format!(
                    "A version 1 layout cannot sort by {}.",
                    s.field.label()
));
            }
            if !self.widths.is_empty() || self.frozen_columns != 0 {
                return Err(
                    "A version 1 layout cannot carry column widths or frozen columns. Add \"version\": 2 to the layout to use them.".into(),
);
            }
        }
        self.validate_filters_and_groups()?;
        crate::layout_fields::validate_columns(&self.custom_columns)?;
        for key in self.sort.iter().chain(self.sort_then.iter()) {
            if let Some(field) = &key.custom
                && !self.custom_columns.contains(field)
            {
                return Err(format!("Sorting by {} needs it shown as a column of the layout.", field.describe()));
            }
        }
        self.gantt.validate()?;
        self.network.validate()?;
        self.visualizer.validate()?;
        self.tracking.validate()?;
        self.table.validate(&self.columns)?;
        if let Some(page) = &self.page {
            page.validate().map_err(|e| format!("Page setup: {e}"))?;
        }
        if self.band_fonts.len() > MAX_BAND_LEVELS {
            return Err(format!("A layout keeps at most {MAX_BAND_LEVELS} band levels."));
        }
        for (i, font) in self.band_fonts.iter().enumerate() {
            font.validate(&format!("level {} band", i + 1))?;
        }
        for (column, width) in &self.widths {
            if !self.columns.contains(column) {
                return Err(format!(
                    "{} has a width but is not a column of this layout.",
                    column.label()
));
            }
            if !(MIN_COLUMN_WIDTH..=MAX_COLUMN_WIDTH).contains(width) {
                return Err(format!(
                    "{} width must be between {MIN_COLUMN_WIDTH} and {MAX_COLUMN_WIDTH}.",
                    column.label()
));
            }
        }
        if self.frozen_columns != 0 && usize::from(self.frozen_columns) >= self.columns.len() {
            return Err("Freeze fewer columns than the layout shows, so some can scroll.".into());
        }
        if self.filter.len() > 256 || self.filter.chars().any(char::is_control) {
            return Err(
                "Layout filter must be at most 256 bytes without control characters".into(),
);
        }
        Ok(())
    }
}

// ---- Version 3: named filters ------------------------------------------------------------

/// What a column holds, which decides the operators and the unit its filter values use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnKind {
    /// Compared as typed, case-insensitively.
    Text,
    /// Hours, compared as whole minutes.
    Hours,
    /// Nonnegative hours, compared as exact decimal or rational values.
    ExactHours,
    /// Dates, compared at the minute.
    Date,
    Boolean,
}
impl ActivityColumn {
    /// Where the standard behaviour sets this column's values when the layout does not say: numbers from the right, the rest from the left.
    pub fn compat_align(self) -> ColumnAlign {
        match self.kind() {
            ColumnKind::Hours | ColumnKind::ExactHours => ColumnAlign::Right,
            _ if matches!(self, Self::EstWeight | Self::CriticalPathNumber | Self::DurationPercentComplete | Self::BudgetedTotalCost | Self::SchedulePercentComplete) => ColumnAlign::Right,
            _ => ColumnAlign::Left,
        }
    }
    pub fn kind(self) -> ColumnKind {
        match self {
            Self::OriginalDurationHours
            | Self::RemainingDurationHours
            | Self::TotalFloatHours
            | Self::FreeFloatHours => ColumnKind::Hours,
            Self::EstimateTimeToComplete | Self::EtcLaborUnits => ColumnKind::ExactHours,
            Self::Start
            | Self::Finish
            | Self::ActualStart
            | Self::ActualFinish
            | Self::EarlyStart
            | Self::EarlyFinish
            | Self::LateStart
            | Self::LateFinish
            | Self::PrimaryConstraintDate
            | Self::SecondaryConstraintDate
            | Self::ExpectedFinish => ColumnKind::Date,
            Self::HasExternalRelationships | Self::LongestPath | Self::Critical => ColumnKind::Boolean,
            _ => ColumnKind::Text,
        }
    }
    /// How a group row totals this column (blank values are left out).
    pub fn group_total(self) -> Option<GroupTotal> {
        match self {
            Self::OriginalDurationHours | Self::RemainingDurationHours => Some(GroupTotal::Sum),
            Self::TotalFloatHours | Self::FreeFloatHours => Some(GroupTotal::Lowest),
            Self::Start | Self::ActualStart | Self::EarlyStart | Self::LateStart => {
                Some(GroupTotal::Earliest)
            }
            Self::Finish
            | Self::ActualFinish
            | Self::EarlyFinish
            | Self::LateFinish
            | Self::ExpectedFinish => Some(GroupTotal::Latest),
            _ => None,
        }
    }
}

/// Compare exact derived hours without cross products that could overflow.
pub fn compare_exact_hours(left: &str, right: &str) -> Option<std::cmp::Ordering> {
    fn fraction(value: &str) -> Option<(u128, u128)> {
        if let Some((n, d)) = value.split_once('/') {
            let d = d.parse().ok()?;
            return (d != 0).then_some((n.parse().ok()?, d));
        }
        if !value.contains('.') {
            return Some((value.parse().ok()?, 1));
        }
        let (n, scale) = crate::costs::decimal(value).ok()?;
        Some((n, 10u128.pow(scale)))
    }
    let ((mut a, mut b), (mut c, mut d)) = (fraction(left)?, fraction(right)?);
    let mut reversed = false;
    let order = loop {
        let order = (a / b).cmp(&(c / d));
        if order.is_ne() { break order; }
        let (r, s) = (a % b, c % d);
        if r == 0 || s == 0 { break (r != 0).cmp(&(s != 0)); }
        (a, b, c, d) = (b, r, d, s);
        reversed = !reversed;
    };
    Some(if reversed { order.reverse() } else { order })
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GroupTotal {
    Sum,
    Lowest,
    Earliest,
    Latest,
    /// The largest value of an hours column (version 5).
    Highest,
    /// How many activities of the group have a value in the column (version 5).
    Count,
}
impl GroupTotal {
    pub const ALL: [GroupTotal; 6] = [Self::Sum, Self::Lowest, Self::Highest, Self::Earliest, Self::Latest, Self::Count];
    pub fn label(self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::Lowest => "lowest",
            Self::Earliest => "earliest",
            Self::Latest => "latest",
            Self::Highest => "highest",
            Self::Count => "count",
        }
    }
    /// The rules a column of this kind can be summarised by.
    pub fn offered_for(kind: ColumnKind) -> Vec<GroupTotal> {
        Self::ALL
.iter()
.copied()
.filter(|t| match t {
                Self::Sum | Self::Lowest | Self::Highest => kind == ColumnKind::Hours,
                Self::Earliest | Self::Latest => kind == ColumnKind::Date,
                Self::Count => true,
            })
.collect()
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FilterOperator {
    Equals,
    NotEquals,
    Contains,
    StartsWith,
    LessThan,
    LessOrEqual,
    GreaterThan,
    GreaterOrEqual,
    IsBlank,
    IsNotBlank,
    /// Hours and date columns: at least the value and at most the high value (version 5).
    IsBetween,
    /// WBS column: the named WBS or any WBS below it (version 5).
    IsWithin,
    /// Text columns: the value does not hold the text (version 5, A1 INTERFACE-014).
    DoesNotContain,
    /// Hours and date columns: below the value or above the high value (version 5).
    IsNotBetween,
    /// WBS and coded fields: neither the named value nor any value below it (version 5).
    IsNotWithin,
}
impl FilterOperator {
    pub const ALL: [FilterOperator; 15] = [
        Self::Equals,
        Self::NotEquals,
        Self::Contains,
        Self::DoesNotContain,
        Self::StartsWith,
        Self::LessThan,
        Self::LessOrEqual,
        Self::GreaterThan,
        Self::GreaterOrEqual,
        Self::IsBlank,
        Self::IsNotBlank,
        Self::IsBetween,
        Self::IsNotBetween,
        Self::IsWithin,
        Self::IsNotWithin,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Equals => "equals",
            Self::NotEquals => "does not equal",
            Self::Contains => "contains",
            Self::StartsWith => "starts with",
            Self::LessThan => "is less than",
            Self::LessOrEqual => "is at most",
            Self::GreaterThan => "is greater than",
            Self::GreaterOrEqual => "is at least",
            Self::IsBlank => "is blank",
            Self::IsNotBlank => "is not blank",
            Self::IsBetween => "is between",
            Self::IsWithin => "is within",
            Self::DoesNotContain => "does not contain",
            Self::IsNotBetween => "is not between",
            Self::IsNotWithin => "is not within",
        }
    }
    /// True for the operators added in version 5.
    pub fn is_version_5(self) -> bool {
        matches!(self, Self::IsBetween | Self::IsWithin | Self::DoesNotContain | Self::IsNotBetween | Self::IsNotWithin)
    }
    pub fn takes_value(self) -> bool {
        !matches!(self, Self::IsBlank | Self::IsNotBlank)
    }
    /// True for the range operators, which also take a high value.
    pub fn takes_high_value(self) -> bool {
        matches!(self, Self::IsBetween | Self::IsNotBetween)
    }
    /// For a negative operator, the operator it negates. A blank value still passes only
    /// "is blank" (SAM's documented rule; the standard blank handling for these is unverified).
    pub fn negation_of(self) -> Option<FilterOperator> {
        match self {
            Self::DoesNotContain => Some(Self::Contains),
            Self::IsNotBetween => Some(Self::IsBetween),
            Self::IsNotWithin => Some(Self::IsWithin),
            _ => None,
        }
    }
    /// Operators a column offers: text columns compare words, hours and dates compare order.
    pub fn offered_for(kind: ColumnKind) -> Vec<FilterOperator> {
        if kind == ColumnKind::Boolean {
            return vec![Self::Equals, Self::NotEquals];
        }
        Self::ALL
.iter()
.copied()
.filter(|o| match o {
                Self::Contains | Self::DoesNotContain | Self::StartsWith => kind == ColumnKind::Text,
                Self::LessThan
                | Self::LessOrEqual
                | Self::GreaterThan
                | Self::GreaterOrEqual
                | Self::IsBetween
                | Self::IsNotBetween => kind != ColumnKind::Text,
                Self::IsWithin | Self::IsNotWithin => false,
                _ => true,
            })
.collect()
    }
    /// Operators a particular column offers: those of its kind, and "is within" and "is not
    /// within" on WBS.
    pub fn offered_for_column(column: ActivityColumn) -> Vec<FilterOperator> {
        let mut offered = Self::offered_for(column.kind());
        if column == ActivityColumn::Wbs {
            offered.extend([Self::IsWithin, Self::IsNotWithin]);
        }
        offered
    }
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FilterCombine {
    #[default]
    And,
    Or,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FilterRule {
    /// The catalog column the rule reads. Ignored (written as "id") when `field` is present.
    #[serde(default = "rule_default_column")]
    pub column: ActivityColumn,
    pub operator: FilterOperator,
    /// Text as typed; hours as a decimal number of hours; a date as YYYY-MM-DD or
    /// YYYY-MM-DD HH:MM. Empty for is blank and is not blank.
    #[serde(default)]
    pub value: String,
    /// The upper end for "is between" (version 5); empty for every other operator.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub high_value: String,
    /// A custom field the rule reads instead of `column` (an activity code, activity field,
    /// project code or resource code; carried as version 5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<crate::layout_fields::CustomField>,
}
fn rule_default_column() -> ActivityColumn {
    ActivityColumn::Id
}
impl FilterRule {
    pub fn new(column: ActivityColumn, operator: FilterOperator, value: impl Into<String>) -> Self {
        Self { column, operator, value: value.into(), high_value: String::new(), field: None }
    }
    /// A rule on a custom field; `column` is a placeholder.
    pub fn on_field(field: crate::layout_fields::CustomField, operator: FilterOperator, value: impl Into<String>) -> Self {
        Self { field: Some(field), ..Self::new(ActivityColumn::Id, operator, value) }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct NamedFilter {
    #[serde(default)]
    pub combine: FilterCombine,
    #[serde(default)]
    pub rules: Vec<FilterRule>,
    /// Nested groups (version 5), each with its own AND or OR, joined to the rules by `combine`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<NamedFilter>,
    /// Version 5, top level only: the rows that pass are highlighted and the rest stay shown.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub highlight: bool,
    /// Version 5, top level only: the highlight colour as #RRGGBB; the desktop default if absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight_color: Option<String>,
}

pub fn external_relationships_filter() -> NamedFilter {
    NamedFilter {
        rules: vec![FilterRule::new(ActivityColumn::HasExternalRelationships, FilterOperator::Equals, "Yes")],
..NamedFilter::default()
    }
}
/// A Global filter's key in a layout's selection: this prefix and the filter's name (the standard Global node; the workspace
/// keeps the filter, the layout a copy of what it applies).
pub const GLOBAL_FILTER_PREFIX: &str = "\u{001e}";
/// A User Defined filter's key: this prefix and the filter's name (the standard User Defined node).
pub const USER_FILTER_PREFIX: &str = "\u{001d}";

/// The name a selection key shows: a Default filter's name, or the Global / User / layout filter's own.
pub fn filter_name(key: &str) -> &str {
    if let Some(found) = DEFAULT_FILTERS.iter().find(|(k, _, _)| *k == key) {
        return found.1;
    }
    key.strip_prefix(GLOBAL_FILTER_PREFIX).or_else(|| key.strip_prefix(USER_FILTER_PREFIX)).unwrap_or(key)
}

/// The standard Filters window selection: the filters ticked in its Select column (Default keys, Global and User
/// Defined keys, layout filter names), Show activities that match All selected filters / Any selected filter, and
/// When applying the selected filter(s) Replace activities shown / Highlight activities which match. The layout keeps
/// a copy of each Global and User Defined filter it applies, so the report reads nothing outside the layout.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FilterSelection {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<String>,
    #[serde(default, skip_serializing_if = "FilterCombine::is_and")]
    pub combine: FilterCombine,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub highlight: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub snapshots: BTreeMap<String, NamedFilter>,
}

impl FilterSelection {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.keys.len() > MAX_FILTERS * 2 {
            return Err("A layout applies at most 32 filters at once.".into());
        }
        let unique: std::collections::BTreeSet<&String> = self.keys.iter().collect();
        if unique.len() != self.keys.len() {
            return Err("A filter is selected twice.".into());
        }
        for (key, filter) in &self.snapshots {
            if !(key.starts_with(GLOBAL_FILTER_PREFIX) || key.starts_with(USER_FILTER_PREFIX)) {
                return Err(format!("The layout keeps a copy of \"{}\", which is not a Global or User Defined filter.", filter_name(key)));
            }
            filter.validate().map_err(|e| format!("Filter \"{}\": {e}", filter_name(key)))?;
        }
        Ok(())
    }
}

impl FilterCombine {
    pub fn is_and(&self) -> bool {
        *self == Self::And
    }
}

/// The standard Default Longest Path filter: the activities on the longest path the last Schedule calculated.
pub const LONGEST_PATH_FILTER_NAME: &str = "Longest Path";
pub const LONGEST_PATH_FILTER_KEY: &str = "\u{001f}longest_path";
pub fn longest_path_filter() -> NamedFilter {
    // The 25.12 release: All of the following: Longest Path equals Yes, Activity
    // Status is not equal to Completed.
    compat_filter(FilterCombine::And, &[(ActivityColumn::LongestPath, FilterOperator::Equals, "Yes"), (ActivityColumn::Status, FilterOperator::NotEquals, "completed")])
}
fn compat_filter(combine: FilterCombine, rules: &[(ActivityColumn, FilterOperator, &str)]) -> NamedFilter {
    NamedFilter {
        combine,
        rules: rules.iter().map(|(column, operator, value)| FilterRule::new(*column, *operator, *value)).collect(),
..NamedFilter::default()
    }
}
fn any_of(rules: &[(ActivityColumn, FilterOperator, &str)]) -> NamedFilter {
    compat_filter(FilterCombine::Or, rules)
}
/// Completed: Activity Status equals Completed.
pub fn completed_filter() -> NamedFilter { any_of(&[(ActivityColumn::Status, FilterOperator::Equals, "completed")]) }
/// Critical: Critical equals Yes.
pub fn critical_filter() -> NamedFilter { any_of(&[(ActivityColumn::Critical, FilterOperator::Equals, "Yes")]) }
const FINISH_KINDS: [&str; 4] = ["finish_on", "finish_on_or_before", "finish_on_or_after", "mandatory_finish"];
const START_KINDS: [&str; 4] = ["start_on", "start_on_or_after", "start_on_or_before", "mandatory_start"];
fn constraint_filter(kinds: [&str; 4]) -> NamedFilter {
    let rules: Vec<(ActivityColumn, FilterOperator, &str)> = [ActivityColumn::PrimaryConstraint, ActivityColumn::SecondaryConstraint]
.into_iter()
.flat_map(|column| kinds.iter().map(move |kind| (column, FilterOperator::Equals, *kind)))
.collect();
    any_of(&rules)
}
/// Has Finish Constraint: Primary or Secondary Constraint equals Finish On, Finish On or Before, Finish On or After or
/// Mandatory Finish.
pub fn has_finish_constraint_filter() -> NamedFilter { constraint_filter(FINISH_KINDS) }
/// Has Start Constraint: Primary or Secondary Constraint equals Start On, Start On or After, Start On or Before or
/// Mandatory Start.
pub fn has_start_constraint_filter() -> NamedFilter { constraint_filter(START_KINDS) }
/// In Progress: Activity Status equals In Progress.
pub fn in_progress_filter() -> NamedFilter { any_of(&[(ActivityColumn::Status, FilterOperator::Equals, "in_progress")]) }
/// Level of Effort: Activity Type equals Level of Effort.
pub fn level_of_effort_filter() -> NamedFilter { any_of(&[(ActivityColumn::ActivityType, FilterOperator::Equals, "level_of_effort")]) }
/// Milestone: Activity Type equals Start Milestone or Finish Milestone.
pub fn milestone_filter() -> NamedFilter {
    any_of(&[(ActivityColumn::ActivityType, FilterOperator::Equals, "start_milestone"), (ActivityColumn::ActivityType, FilterOperator::Equals, "finish_milestone")])
}
/// Negative Float: Total Float is less than 0h.
pub fn negative_float_filter() -> NamedFilter { any_of(&[(ActivityColumn::TotalFloatHours, FilterOperator::LessThan, "0")]) }
/// Non What-If: Project Status is not equal to What-If.
pub fn non_what_if_filter() -> NamedFilter { any_of(&[(ActivityColumn::ProjectStatus, FilterOperator::NotEquals, "What-If")]) }
/// Non-critical: Critical is not equal to Yes.
pub fn non_critical_filter() -> NamedFilter { any_of(&[(ActivityColumn::Critical, FilterOperator::NotEquals, "Yes")]) }
/// Normal: Activity Type equals Task Dependent, Resource Dependent or WBS Summary.
pub fn normal_filter() -> NamedFilter {
    any_of(&[
        (ActivityColumn::ActivityType, FilterOperator::Equals, "task_dependent"),
        (ActivityColumn::ActivityType, FilterOperator::Equals, "resource_dependent"),
        (ActivityColumn::ActivityType, FilterOperator::Equals, "wbs_summary"),
    ])
}
/// Not Started: Activity Status equals Not Started.
pub fn not_started_filter() -> NamedFilter { any_of(&[(ActivityColumn::Status, FilterOperator::Equals, "not_started")]) }

/// criteria). SAM's own Has External Relationships follows them (the standard Default list has no such filter). A layout
/// applies one by its key; the key starts with a control character, which no saved filter's name may hold, so a
/// Default filter never collides with the layout's own filters. SAM keeps the values as it stores them (status and
/// type keys); text compares ignore case.
pub const DEFAULT_FILTERS: [(&str, &str, fn() -> NamedFilter); 14] = [
    ("\u{001f}completed", "Completed", completed_filter),
    ("\u{001f}critical", "Critical", critical_filter),
    ("\u{001f}has_finish_constraint", "Has Finish Constraint", has_finish_constraint_filter),
    ("\u{001f}has_start_constraint", "Has Start Constraint", has_start_constraint_filter),
    ("\u{001f}in_progress", "In Progress", in_progress_filter),
    ("\u{001f}level_of_effort", "Level of Effort", level_of_effort_filter),
    (LONGEST_PATH_FILTER_KEY, LONGEST_PATH_FILTER_NAME, longest_path_filter),
    ("\u{001f}milestone", "Milestone", milestone_filter),
    ("\u{001f}negative_float", "Negative Float", negative_float_filter),
    ("\u{001f}non_what_if", "Non What-If", non_what_if_filter),
    ("\u{001f}non_critical", "Non-critical", non_critical_filter),
    ("\u{001f}normal", "Normal", normal_filter),
    ("\u{001f}not_started", "Not Started", not_started_filter),
    (EXTERNAL_RELATIONSHIPS_FILTER_KEY, EXTERNAL_RELATIONSHIPS_FILTER_NAME, external_relationships_filter),
];
/// The Default filter applied by `key`, with the standard name.
pub fn default_filter(key: &str) -> Option<(&'static str, NamedFilter)> {
    DEFAULT_FILTERS.iter().find(|(k, _, _)| *k == key).map(|(_, name, make)| (*name, make()))
}
/// A colour is #RRGGBB.
pub fn valid_color(text: &str) -> bool {
    text.len() == 7 && text.starts_with('#') && text[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

const DECIMAL_SCALE: u32 = 6;
/// An exact decimal as an integer count of millionths. More than six decimals is refused.
pub(crate) fn scaled(text: &str) -> Option<i128> {
    let (negative, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let (whole, fraction) = body.split_once('.').unwrap_or((body, ""));
    if whole.is_empty()
        || whole.len() > 18
        || fraction.len() > DECIMAL_SCALE as usize
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let mut value: i128 = whole.parse().ok()?;
    value *= 10i128.pow(DECIMAL_SCALE);
    if !fraction.is_empty() {
        let digits: i128 = fraction.parse().ok()?;
        value += digits * 10i128.pow(DECIMAL_SCALE - fraction.len() as u32);
    }
    Some(if negative { -value } else { value })
}
/// Hours text as whole minutes, rounding half up. None when the text is not a decimal.
pub fn hours_to_minutes(text: &str) -> Option<i128> {
    let millionths = scaled(text.trim())?;
    let unit = 10i128.pow(DECIMAL_SCALE);
    Some((millionths * 60 * 2 + unit).div_euclid(2 * unit))
}
/// Hours text that is already a whole number of minutes (a rule value).
fn exact_minutes(text: &str) -> Option<i128> {
    let millionths = scaled(text)?;
    let unit = 10i128.pow(DECIMAL_SCALE);
    (millionths * 60 % unit == 0).then(|| millionths * 60 / unit)
}
/// A date at the minute as YYYY-MM-DD HH:MM; a bare date is that day at 00:00. Seconds are
/// not accepted in a rule value; a stored value's seconds are dropped.
pub(crate) fn date_minute(text: &str, stored: bool) -> Option<String> {
    if !text.is_ascii() {
        return None;
    }
    let b = text.as_bytes();
    let ok_date = |b: &[u8]| {
        b.len() == 10
            && b[4] == b'-'
            && b[7] == b'-'
            && b.iter().enumerate().all(|(i, c)| matches!(i, 4 | 7) || c.is_ascii_digit())
    };
    let ok_time = |b: &[u8]| {
        b.len() == 5 && b[2] == b':' && b.iter().enumerate().all(|(i, c)| i == 2 || c.is_ascii_digit())
    };
    let (date, time) = match b.len() {
        10 => (&text[..10], "00:00"),
        16 | 19 if b[10] == b' ' || b[10] == b'T' => {
            if b.len() == 19 && !stored {
                return None;
            }
            (&text[..10], &text[11..16])
        }
        _ => return None,
    };
    if !ok_date(date.as_bytes()) || !ok_time(time.as_bytes()) {
        return None;
    }
    let num = |s: &str| s.parse::<u32>().ok();
    let (m, d) = (num(&date[5..7])?, num(&date[8..10])?);
    let (h, mi) = (num(&time[..2])?, num(&time[3..5])?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || h > 23 || mi > 59 {
        return None;
    }
    Some(format!("{date} {time}"))
}
impl FilterRule {
    pub fn validate(&self) -> Result<(), String> {
        if let Some(field) = &self.field {
            return self.validate_custom(field);
        }
        let kind = self.column.kind();
        let label = self.column.label();
        if !FilterOperator::offered_for_column(self.column).contains(&self.operator) {
            return Err(format!(
                "{label} cannot be filtered with \"{}\". Offered: {}.",
                self.operator.label(),
                FilterOperator::offered_for_column(self.column)
.iter()
.map(|o| o.label())
.collect::<Vec<_>>()
.join(", ")
));
        }
        if !self.operator.takes_high_value() && !self.high_value.is_empty() {
            return Err(format!(
                "Only \"is between\" and \"is not between\" take a high value; remove it from {label} {}.",
                self.operator.label()
));
        }
        if !self.operator.takes_value() {
            return if self.value.is_empty() {
                Ok(())
            } else {
                Err(format!("\"{}\" on {label} takes no value.", self.operator.label()))
            };
        }
        if self.value.is_empty() {
            return Err(format!("Give a value for {label} {}.", self.operator.label()));
        }
        if self.value.len() > MAX_RULE_VALUE_BYTES || self.value.chars().any(char::is_control) {
            return Err(format!(
                "A filter value must be at most {MAX_RULE_VALUE_BYTES} bytes without control characters."
));
        }
        if self.operator.takes_high_value() {
            if self.high_value.len() > MAX_RULE_VALUE_BYTES || self.high_value.chars().any(char::is_control) {
                return Err(format!("A filter value must be at most {MAX_RULE_VALUE_BYTES} bytes without control characters."));
            }
            let op = self.operator.label();
            let bad = |what: &str| format!("{label} {op} needs a {what} for both ends; \"{}\" to \"{}\" is not one.", self.value, self.high_value);
            return match kind {
                ColumnKind::Hours => match (exact_minutes(&self.value), exact_minutes(&self.high_value)) {
                    (Some(a), Some(b)) if a <= b => Ok(()),
                    (Some(_), Some(_)) => Err(format!("{label} {op}: the first value must not be above the second.")),
                    _ => Err(bad("whole-minute hours number")),
                },
                ColumnKind::ExactHours => compare_exact_hours(&self.value, &self.high_value)
.filter(|order| !order.is_gt()).map(|_| ()).ok_or_else(|| bad("sorted nonnegative hours range")),
                _ => match (date_minute(&self.value, false), date_minute(&self.high_value, false)) {
                    (Some(a), Some(b)) if a <= b => Ok(()),
                    (Some(_), Some(_)) => Err(format!("{label} {op}: the first date must not be after the second.")),
                    _ => Err(bad("date (YYYY-MM-DD or YYYY-MM-DD HH:MM)")),
                },
            };
        }
        match kind {
            ColumnKind::Text => Ok(()),
            ColumnKind::Boolean => {
                if self.value.eq_ignore_ascii_case("yes") || self.value.eq_ignore_ascii_case("no") {
                    Ok(())
                } else {
                    Err(format!("Choose Yes or No for {label}."))
                }
            }
            ColumnKind::ExactHours => compare_exact_hours(&self.value, "0").map(|_| ())
.ok_or_else(|| format!("{label} needs nonnegative hours, such as 7.5 or 22/3.")),
            ColumnKind::Hours => exact_minutes(&self.value).map(|_| ()).ok_or_else(|| {
                format!(
                    "{label} compares whole minutes: give hours as a number such as 8 or 7.5 (a whole number of minutes, at most six decimals); \"{}\" is not one.",
                    self.value
)
            }),
            ColumnKind::Date => date_minute(&self.value, false).map(|_| ()).ok_or_else(|| {
                format!(
                    "{label} compares dates at the minute: give YYYY-MM-DD or YYYY-MM-DD HH:MM; \"{}\" is not a valid date.",
                    self.value
)
            }),
        }
    }
    /// Whether a column value passes this rule. A blank value (no value, Not calculated or
    /// N/A) passes only "is blank": it is not less than, equal to or different from anything.
    pub fn matches(&self, value: Option<&str>) -> bool {
        self.matches_in(value, &|v, w| v.to_lowercase() == w.to_lowercase())
    }
    /// As `matches`, with `within(value, named)` saying whether a WBS value lies at or below the
    /// named WBS (the caller knows the hierarchy; plain `matches` compares the two as equal).
    /// A negative operator ("does not contain", "is not between", "is not within") passes a
    /// value that is present and fails its positive operator.
    pub fn matches_in(&self, value: Option<&str>, within: &dyn Fn(&str, &str) -> bool) -> bool {
        let value = value.filter(|v| !v.is_empty());
        match self.operator {
            FilterOperator::IsBlank => return value.is_none(),
            FilterOperator::IsNotBlank => return value.is_some(),
            _ => {}
        }
        let Some(value) = value else { return false };
        let (operator, negated) = match self.operator.negation_of() {
            Some(positive) => (positive, true),
            None => (self.operator, false),
        };
        let passes = match &self.field {
            Some(field) => self.passes_custom(field, operator, value),
            None => self.passes_column(operator, value, within),
        };
        // A value that cannot be compared (not a number or date) passes no comparison, negated
        // or not.
        passes.is_some_and(|p| p != negated)
    }
    /// Whether a present column value passes a positive operator; None when it cannot be compared.
    fn passes_column(&self, operator: FilterOperator, value: &str, within: &dyn Fn(&str, &str) -> bool) -> Option<bool> {
        if operator == FilterOperator::IsWithin {
            return Some(within(value, &self.value));
        }
        if operator == FilterOperator::IsBetween {
            return match self.column.kind() {
                ColumnKind::Hours => match (hours_to_minutes(value), exact_minutes(&self.value), exact_minutes(&self.high_value)) {
                    (Some(v), Some(a), Some(b)) => Some(a <= v && v <= b),
                    _ => None,
                },
                ColumnKind::ExactHours => match (compare_exact_hours(value, &self.value), compare_exact_hours(value, &self.high_value)) {
                    (Some(low), Some(high)) => Some(!low.is_lt() && !high.is_gt()),
                    _ => None,
                },
                _ => match (date_minute(value, true), date_minute(&self.value, false), date_minute(&self.high_value, false)) {
                    (Some(v), Some(a), Some(b)) => Some(a <= v && v <= b),
                    _ => None,
                },
            };
        }
        let ordering = match self.column.kind() {
            ColumnKind::Boolean => {
                let equal = value.eq_ignore_ascii_case(&self.value);
                return match operator {
                    FilterOperator::Equals => Some(equal),
                    FilterOperator::NotEquals => Some(!equal),
                    _ => None,
                };
            }
            ColumnKind::ExactHours => match compare_exact_hours(value, &self.value) {
                Some(order) => order,
                None => return None,
            },
            ColumnKind::Text => {
                let (v, w) = (value.to_lowercase(), self.value.to_lowercase());
                return match operator {
                    FilterOperator::Equals => Some(v == w),
                    FilterOperator::NotEquals => Some(v != w),
                    FilterOperator::Contains => Some(v.contains(&w)),
                    FilterOperator::StartsWith => Some(v.starts_with(&w)),
                    _ => None,
                };
            }
            ColumnKind::Hours => a_cmp(hours_to_minutes(value), exact_minutes(&self.value))?,
            ColumnKind::Date => a_cmp(date_minute(value, true), date_minute(&self.value, false))?,
        };
        ordered(operator, ordering)
    }
}
fn a_cmp<T: Ord>(a: Option<T>, b: Option<T>) -> Option<std::cmp::Ordering> {
    Some(a?.cmp(&b?))
}
/// Whether an ordering passes an ordered operator; None for an operator that does not order.
pub(crate) fn ordered(operator: FilterOperator, ordering: std::cmp::Ordering) -> Option<bool> {
    use std::cmp::Ordering::*;
    Some(match operator {
        FilterOperator::Equals => ordering == Equal,
        FilterOperator::NotEquals => ordering != Equal,
        FilterOperator::LessThan => ordering == Less,
        FilterOperator::LessOrEqual => ordering != Greater,
        FilterOperator::GreaterThan => ordering == Greater,
        FilterOperator::GreaterOrEqual => ordering != Less,
        _ => return None,
    })
}
impl NamedFilter {
    /// Check the filter as a top-level filter.
    pub fn validate(&self) -> Result<(), String> {
        if let Some(color) = &self.highlight_color {
            if !valid_color(color) {
                return Err(format!("The highlight colour \"{color}\" is not #RRGGBB."));
            }
            if !self.highlight {
                return Err("A highlight colour needs highlight to be on.".into());
            }
        }
        let mut nodes = 0;
        self.validate_node(1, &mut nodes)
    }
    fn validate_node(&self, depth: usize, nodes: &mut usize) -> Result<(), String> {
        if depth > MAX_FILTER_DEPTH {
            return Err(format!("A filter nests groups at most {MAX_FILTER_DEPTH} deep."));
        }
        if depth > 1 && (self.highlight || self.highlight_color.is_some()) {
            return Err("Highlight belongs to the whole filter, not to a nested group.".into());
        }
        if self.rules.is_empty() && self.groups.is_empty() {
            return Err("A named filter needs at least one rule.".into());
        }
        if self.rules.len() > MAX_RULES {
            return Err(format!("A named filter holds at most {MAX_RULES} rules."));
        }
        *nodes += self.rules.len() + 1;
        if *nodes > MAX_FILTER_NODES {
            return Err(format!("A filter holds at most {MAX_FILTER_NODES} rules and groups in all."));
        }
        self.rules.iter().try_for_each(FilterRule::validate)?;
        self.groups.iter().try_for_each(|g| g.validate_node(depth + 1, nodes))
    }
    /// True when the filter uses a version 5 feature.
    pub fn uses_version_5(&self) -> bool {
        !self.groups.is_empty()
            || self.highlight
            || self.highlight_color.is_some()
            || self.rules.iter().any(|r| r.operator.is_version_5() || !r.high_value.is_empty() || r.field.is_some())
    }
    /// Every rule of the filter and its nested groups.
    pub fn all_rules(&self) -> Vec<&FilterRule> {
        let mut out: Vec<&FilterRule> = self.rules.iter().collect();
        for g in &self.groups {
            out.extend(g.all_rules());
        }
        out
    }
    pub fn matches(&self, value_of: impl Fn(ActivityColumn) -> Option<String>) -> bool {
        self.matches_in(&value_of, &|v, w| v.to_lowercase() == w.to_lowercase())
    }
    /// As `matches`, with the hierarchy test for "is within" (see `FilterRule::matches_in`).
    pub fn matches_in(
        &self,
        value_of: &dyn Fn(ActivityColumn) -> Option<String>,
        within: &dyn Fn(&str, &str) -> bool,
) -> bool {
        self.matches_with(&|r| value_of(r.column), within)
    }
    /// As `matches_in`, with the value read per rule, so a rule on a custom field can read it.
    pub fn matches_with(
        &self,
        value_of: &dyn Fn(&FilterRule) -> Option<String>,
        within: &dyn Fn(&str, &str) -> bool,
) -> bool {
        let mut results = self
.rules
.iter()
.map(|r| r.matches_in(value_of(r).as_deref(), within))
.chain(self.groups.iter().map(|g| g.matches_with(value_of, within)));
        match self.combine {
            FilterCombine::And => results.all(|m| m),
            FilterCombine::Or => results.any(|m| m),
        }
    }
}

// ---- Version 3: group levels and totals --------------------------------------------------

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum GroupBy {
    #[default]
    Wbs,
    Status,
    Calendar,
    ActivityType,
    Code,
    /// An activity field (user-defined field); the level's `code` holds the field ID.
    Udf,
    /// A project code type; the level's `code` holds the code type ID.
    ProjectCode,
    /// A resource code type of the activity's primary resource; `code` holds the code type ID.
    ResourceCode,
    /// The activity's primary resource.
    PrimaryResource,
    HasExternalRelationships,
    BlProjectMatch,
    Bl1Match,
    Bl2Match,
    Bl3Match,
    EstimateTimeToComplete,
    EtcLaborUnits,
}
impl GroupBy {
    /// Every grouping, including the custom-field ones (`ALL` keeps the original five).
    pub const WITH_FIELDS: [GroupBy; 16] = [
        Self::Wbs,
        Self::Status,
        Self::Calendar,
        Self::ActivityType,
        Self::Code,
        Self::Udf,
        Self::ProjectCode,
        Self::ResourceCode,
        Self::PrimaryResource,
        Self::HasExternalRelationships,
        Self::BlProjectMatch,
        Self::Bl1Match,
        Self::Bl2Match,
        Self::Bl3Match,
        Self::EstimateTimeToComplete,
        Self::EtcLaborUnits,
    ];
    /// True when the level names a code type or field ID in `code`.
    pub fn takes_id(self) -> bool {
        matches!(self, Self::Code | Self::Udf | Self::ProjectCode | Self::ResourceCode)
    }
    /// True for the groupings added with custom fields.
    pub fn is_field_level(self) -> bool {
        matches!(self, Self::Udf | Self::ProjectCode | Self::ResourceCode | Self::PrimaryResource | Self::HasExternalRelationships)
            || self.baseline_match_column().is_some()
    }
    pub const ALL: [GroupBy; 5] = [
        Self::Wbs,
        Self::Status,
        Self::Calendar,
        Self::ActivityType,
        Self::Code,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Wbs => "WBS",
            Self::Status => "Status",
            Self::Calendar => "Calendar",
            Self::ActivityType => "Activity Type",
            Self::Code => "Activity Code",
            Self::Udf => "Activity Field",
            Self::ProjectCode => "Project Code",
            Self::ResourceCode => "Resource Code",
            Self::PrimaryResource => "Primary Resource",
            Self::HasExternalRelationships => "Has External Relationships",
            Self::BlProjectMatch => ActivityColumn::BlProjectMatch.label(),
            Self::Bl1Match => ActivityColumn::Bl1Match.label(),
            Self::Bl2Match => ActivityColumn::Bl2Match.label(),
            Self::Bl3Match => ActivityColumn::Bl3Match.label(),
            Self::EstimateTimeToComplete => "Estimate Time to Complete",
            Self::EtcLaborUnits => "ETC Labor Units",
        }
    }

    pub fn estimate_column(self) -> Option<ActivityColumn> {
        match self {
            Self::EstimateTimeToComplete => Some(ActivityColumn::EstimateTimeToComplete),
            Self::EtcLaborUnits => Some(ActivityColumn::EtcLaborUnits),
            _ => None,
        }
    }
    pub fn baseline_match_column(self) -> Option<ActivityColumn> {
        Some(match self {
            Self::BlProjectMatch => ActivityColumn::BlProjectMatch,
            Self::Bl1Match => ActivityColumn::Bl1Match,
            Self::Bl2Match => ActivityColumn::Bl2Match,
            Self::Bl3Match => ActivityColumn::Bl3Match,
            _ => return None,
        })
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GroupLevel {
    pub by: GroupBy,
    /// The activity code ID, for `by` = code only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Version 5: this level's groups run from the highest value down. Activities with no value
    /// stay last either way.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub descending: bool,
    /// Version 5: the word the heading shows in place of what the level groups by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Version 5: the heading band colour as #RRGGBB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub band_color: Option<String>,
    /// Version 5: this level's headings show a count only, with no column totals.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_totals: bool,
    /// Version 5, Group and Sort > Group By Options > Show (r17): the heading shows the level's title, the value's ID or code
    /// and its name or description; the reference's default is the name alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub show_title: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub show_id: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_name: bool,
    /// Version 5, "Sort bands alphabetically": this level's bands in the alphabetical order of their headings.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sort_alphabetically: bool,
    /// Version 5, "Page Break": a printed page starts at each of this level's bands.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub page_break: bool,
}
impl GroupLevel {
    pub fn new(by: GroupBy, code: Option<String>) -> Self {
        Self { by, code, ..Self::default() }
    }
    /// What the heading calls the level.
    pub fn heading(&self) -> &str {
        self.title.as_deref().unwrap_or_else(|| self.by.label())
    }
    pub fn uses_version_5(&self) -> bool {
        self.descending
            || self.title.is_some()
            || self.band_color.is_some()
            || self.no_totals
            || self.by.is_field_level()
            || self.show_title
            || self.show_id
            || self.hide_name
            || self.sort_alphabetically
            || self.page_break
    }
    /// The heading of one of this level's bands as the reference shows it (Group By Options > Show): the title, the value's ID or
    /// code, the name or description, in that order, those shown; the name alone when none is.
    pub fn band_caption(&self, id: &str, name: &str) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.show_title {
            parts.push(format!("{}:", self.heading()));
        }
        if self.show_id && !id.is_empty() {
            parts.push(id.to_owned());
        }
        if !self.hide_name || parts.is_empty() {
            parts.push(name.to_owned());
        }
        parts.join(" ")
    }
    /// Same grouping value (what repeats), ignoring how the level looks.
    pub fn same_grouping(&self, other: &Self) -> bool {
        self.by == other.by && self.code == other.code
    }
}
/// Fold column values into one group total. Blank values are left out; a group with only blank
/// values has no total. Durations add exactly (to six decimals), float takes the lowest,
/// dates take the earliest or the latest at the minute.
pub fn group_total<'a>(
    column: ActivityColumn,
    values: impl Iterator<Item = Option<&'a str>>,
) -> Option<String> {
    group_total_by(column.group_total()?, values)
}
/// As `group_total`, with the rule given (a layout may choose its own per column).
pub fn group_total_by<'a>(
    rule: GroupTotal,
    values: impl Iterator<Item = Option<&'a str>>,
) -> Option<String> {
    let values = values.flatten().filter(|v| !v.is_empty());
    match rule {
        GroupTotal::Count => {
            let n = values.count();
            (n > 0).then(|| n.to_string())
        }
        GroupTotal::Sum | GroupTotal::Lowest | GroupTotal::Highest => {
            let numbers = values.filter_map(scaled);
            let total = match rule {
                GroupTotal::Sum => numbers.fold(None, |a: Option<i128>, n| Some(a.unwrap_or(0) + n)),
                GroupTotal::Lowest => numbers.min(),
                _ => numbers.max(),
            }?;
            Some(unscaled(total))
        }
        GroupTotal::Earliest | GroupTotal::Latest => {
            let dates = values.filter_map(|v| date_minute(v, true));
            if rule == GroupTotal::Earliest { dates.min() } else { dates.max() }
        }
    }
}
fn unscaled(value: i128) -> String {
    let unit = 10i128.pow(DECIMAL_SCALE);
    let (sign, n) = if value < 0 { ("-", -value) } else { ("", value) };
    let (whole, fraction) = (n / unit, n % unit);
    if fraction == 0 {
        format!("{sign}{whole}")
    } else {
        let f = format!("{fraction:06}");
        format!("{sign}{whole}.{}", f.trim_end_matches('0'))
    }
}
impl ActivityLayout {
    fn validate_filters_and_groups(&self) -> Result<(), String> {
        if self.filters.len() > MAX_FILTERS {
            return Err(format!("A layout holds at most {MAX_FILTERS} named filters."));
        }
        for (name, filter) in &self.filters {
            if name.is_empty()
                || name.trim() != name
                || name.len() > 64
                || name.chars().any(char::is_control)
            {
                return Err("Filter names require 1-64 bytes without outer whitespace or control characters.".into());
            }
            filter.validate().map_err(|e| format!("Filter \"{name}\": {e}"))?;
        }
        if let Some(active) = &self.active_filter {
            if default_filter(active).is_none() && !self.filters.contains_key(active) {
                return Err(format!("The layout applies the filter \"{active}\", which it does not hold."));
            }
        }
        self.selection.validate()?;
        for key in &self.selection.keys {
            if self.filter_by_key(key).is_none() {
                return Err(format!("The layout applies the filter \"{}\", which it does not hold.", filter_name(key)));
            }
        }
        if self.group_by.len() > MAX_GROUP_LEVELS {
            return Err(format!("A layout groups by at most {MAX_GROUP_LEVELS} levels."));
        }
        if !self.group_by.is_empty() && self.grouping != ActivityGrouping::None {
            return Err("Group levels replace the single WBS grouping: set grouping to none to use them.".into());
        }
        for (i, level) in self.group_by.iter().enumerate() {
            match (&level.by, &level.code) {
                (by, None) if by.takes_id() => {
                    return Err(if *by == GroupBy::Code { "Grouping by activity code needs the code ID.".into() } else { format!("Grouping by {} needs its ID.", by.label().to_lowercase()) });
                }
                (by, Some(c)) if by.takes_id() && (c.is_empty() || c.len() > if *by == GroupBy::Code { 40 } else { crate::layout_fields::MAX_FIELD_ID_BYTES } || c.chars().any(char::is_control)) => {
                    return Err(if *by == GroupBy::Code { "The activity code ID for grouping is not valid.".into() } else { format!("The {} ID for grouping is not valid.", by.label().to_lowercase()) });
                }
                (by, Some(_)) if by.takes_id() => {}
                (other, Some(_)) => {
                    return Err(format!("Grouping by {} takes no code ID.", other.label()));
                }
                _ => {}
            }
            if self.group_by[..i].iter().any(|earlier| earlier.same_grouping(level)) {
                return Err(format!("Group level {} repeats an earlier level.", i + 1));
            }
            if let Some(title) = &level.title {
                if title.is_empty() || title.len() > MAX_TITLE_BYTES || title.trim() != title || title.chars().any(char::is_control) {
                    return Err(format!("The title of group level {} must be 1 to {MAX_TITLE_BYTES} bytes without outer whitespace or control characters.", i + 1));
                }
            }
            if let Some(color) = &level.band_color {
                if !valid_color(color) {
                    return Err(format!("The band colour of group level {} (\"{color}\") is not #RRGGBB.", i + 1));
                }
            }
        }
        for (column, rule) in &self.summary_rules {
            if !GroupTotal::offered_for(column.kind()).contains(rule) {
                return Err(format!(
                    "{} cannot be summarised by {}. Offered: {}.",
                    column.label(),
                    rule.label(),
                    GroupTotal::offered_for(column.kind()).iter().map(|t| t.label()).collect::<Vec<_>>().join(", ")
));
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod v3_tests {
    use super::*;
    fn rule(column: ActivityColumn, operator: FilterOperator, value: &str) -> FilterRule {
        FilterRule::new(column, operator, value)
    }
    #[test]
    fn hours_compare_as_whole_minutes() {
        let r = rule(ActivityColumn::TotalFloatHours, FilterOperator::Equals, "7.5");
        assert!(r.matches(Some("7.5")) && r.matches(Some("7.50")) && r.matches(Some("7.5002")));
        assert!(!r.matches(Some("7.51")));
        assert!(rule(ActivityColumn::TotalFloatHours, FilterOperator::LessThan, "0").matches(Some("-0.5")));
        assert!(rule(ActivityColumn::TotalFloatHours, FilterOperator::Equals, "0.01").validate().is_err());
    }
    #[test]
    fn blank_passes_only_is_blank() {
        for op in FilterOperator::ALL.into_iter().filter(|o| o.takes_value()) {
            let r = rule(ActivityColumn::Name, op, "x");
            assert_eq!(r.matches(None), false, "{op:?}");
        }
        assert!(rule(ActivityColumn::Start, FilterOperator::IsBlank, "").matches(None));
        assert!(rule(ActivityColumn::Start, FilterOperator::IsBlank, "").matches(Some("")));
        assert!(!rule(ActivityColumn::Start, FilterOperator::IsNotBlank, "").matches(None));
    }
    #[test]
    fn negative_operators_pass_present_values_that_fail_the_positive() {
        let text = rule(ActivityColumn::Name, FilterOperator::DoesNotContain, "pour");
        assert!(text.matches(Some("Formwork")) && !text.matches(Some("Slab POUR")) && !text.matches(None));
        let mut hours = rule(ActivityColumn::TotalFloatHours, FilterOperator::IsNotBetween, "0");
        hours.high_value = "8".into();
        assert!(hours.validate().is_ok());
        assert!(hours.matches(Some("-0.5")) && hours.matches(Some("8.5")));
        assert!(!hours.matches(Some("0")) && !hours.matches(Some("8")) && !hours.matches(None));
        assert!(!hours.matches(Some("not a number")), "an unparsable value passes no comparison");
        let mut dates = rule(ActivityColumn::Start, FilterOperator::IsNotBetween, "2026-03-02");
        dates.high_value = "2026-03-06".into();
        assert!(dates.matches(Some("2026-03-07 08:00")) && !dates.matches(Some("2026-03-04 08:00")));
        dates.high_value = "2026-03-01".into();
        assert!(dates.validate().is_err(), "reversed range");
        let within = |v: &str, named: &str| v == "A.1" && named == "A";
        let not_within = rule(ActivityColumn::Wbs, FilterOperator::IsNotWithin, "A");
        assert!(!not_within.matches_in(Some("A.1"), &within) && not_within.matches_in(Some("B"), &within));
        assert!(rule(ActivityColumn::Name, FilterOperator::IsNotWithin, "A").validate().is_err());
        assert!(rule(ActivityColumn::Name, FilterOperator::IsNotBetween, "A").validate().is_err());
        assert!(rule(ActivityColumn::TotalFloatHours, FilterOperator::DoesNotContain, "1").validate().is_err());
        let mut stray = rule(ActivityColumn::Name, FilterOperator::DoesNotContain, "x");
        stray.high_value = "y".into();
        assert!(stray.validate().is_err(), "only range operators take a high value");
        let filter = NamedFilter { rules: vec![text], ..NamedFilter::default() };
        assert!(filter.uses_version_5());
    }
    #[test]
    fn negative_operators_on_custom_fields() {
        use crate::layout_fields::{CustomField, FieldCompare, FieldSource};
        let code = CustomField::new(FieldSource::ActivityCode, "AREA", FieldCompare::Text);
        let r = FilterRule::on_field(code.clone(), FilterOperator::IsNotWithin, "north");
        assert!(r.validate().is_ok());
        assert!(!r.matches_in(Some("N1\u{1}NORTH"), &|_, _| false) && r.matches_in(Some("S1\u{1}SOUTH"), &|_, _| false));
        assert!(!r.matches_in(None, &|_, _| false));
        let c = FilterRule::on_field(code, FilterOperator::DoesNotContain, "or");
        assert!(c.matches_in(Some("South"), &|_, _| false) && !c.matches_in(Some("North"), &|_, _| false));
    }
    #[test]
    fn dates_compare_at_the_minute() {
        let r = rule(ActivityColumn::Start, FilterOperator::GreaterOrEqual, "2026-03-02");
        assert!(r.matches(Some("2026-03-02 00:00")) && r.matches(Some("2026-03-02 08:00")));
        assert!(!r.matches(Some("2026-03-01 23:59")));
        assert!(rule(ActivityColumn::Start, FilterOperator::Equals, "2026-03-02 08:00:00").validate().is_err());
        assert!(rule(ActivityColumn::Start, FilterOperator::Equals, "2026-13-02").validate().is_err());
    }
    #[test]
    fn totals_use_stated_rules() {
        let v = |xs: &[Option<&'static str>]| xs.to_vec();
        let sum = group_total(ActivityColumn::OriginalDurationHours, v(&[Some("8"), Some("7.5"), None]).into_iter());
        assert_eq!(sum.as_deref(), Some("15.5"));
        let low = group_total(ActivityColumn::TotalFloatHours, v(&[Some("16"), Some("-8"), None]).into_iter());
        assert_eq!(low.as_deref(), Some("-8"));
        assert_eq!(group_total(ActivityColumn::TotalFloatHours, v(&[None, Some("")]).into_iter()), None);
        let late = group_total(ActivityColumn::Finish, v(&[Some("2026-03-02 17:00"), Some("2026-03-09 17:00")]).into_iter());
        assert_eq!(late.as_deref(), Some("2026-03-09 17:00"));
        assert_eq!(group_total(ActivityColumn::Name, v(&[Some("a")]).into_iter()), None);
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ActivityLayouts {
    pub saved: BTreeMap<String, ActivityLayout>,
    /// None selects the built-in classic layout; it is not an editable saved name.
    pub active: Option<String>,
    /// Saved report definitions (INTERFACE-020); each carries its own layout.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reports: BTreeMap<String, crate::reports::ReportDefinition>,
    /// Batch Reports with their recipients: stored lists only, nothing is sent.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub batches: BTreeMap<String, crate::report_batches::ReportBatch>,
}
impl ActivityLayouts {
    pub fn is_empty(&self) -> bool {
        self.saved.is_empty() && self.active.is_none() && self.reports.is_empty() && self.batches.is_empty()
    }
    pub fn current(&self) -> ActivityLayout {
        self.active
.as_ref()
.and_then(|n| self.saved.get(n))
.map(ActivityLayout::migrated)
.unwrap_or_default()
    }
    /// The saved layouts as version 2 reads them. Storage keeps a version 1 layout as written
    /// until it is saved again.
    pub fn migrated(&self) -> Self {
        Self {
            saved: self
.saved
.iter()
.map(|(n, l)| (n.clone(), l.migrated()))
.collect(),
            active: self.active.clone(),
            reports: self.reports.clone(),
            batches: self.batches.clone(),
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        crate::report_batches::validate_all(&self.batches, |r| self.reports.contains_key(r))?;
        if self.reports.len() > crate::reports::MAX_REPORTS {
            return Err(format!("A project holds at most {} saved reports.", crate::reports::MAX_REPORTS));
        }
        for (name, report) in &self.reports {
            crate::reports::validate_name(name)?;
            report.validate().map_err(|e| format!("Report {name:?}: {e}"))?;
        }
        for (name, layout) in &self.saved {
            if name.is_empty()
                || name.trim() != name
                || name.len() > 256
                || name.chars().any(crate::safe_files::is_disguising)
            {
                return Err("Layout names require 1-256 bytes without outer whitespace, control characters or hidden text-direction characters".into());
            }
            layout.validate()?;
        }
        if let Some(missing) = self.active.as_ref().filter(|n| !self.saved.contains_key(*n)) {
            let have = self.saved.keys().map(|n| format!("{n:?}")).collect::<Vec<_>>().join(", ");
            return Err(format!(
                "Active layout references an unknown saved name {missing:?}. {}",
                if have.is_empty() { "There are no saved layouts.".to_owned() } else { format!("The saved layouts are: {have}.") }
));
        }
        Ok(())
    }
}

// ---- Version 4: Gantt chart settings -------------------------------------------------------

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum BarKind {
    /// The remaining (or whole, when not started) planned span of an activity.
    Planned,
    /// Actual start to actual finish, or to the Data Date while in progress.
    Actual,
    /// The remaining span of a critical activity.
    Critical,
    Milestone,
    /// A group heading's bar over the activities beneath it.
    WbsSummary,
    /// The dates of the baseline assigned to the Project slot.
    Baseline,
    /// The activity's early start to early finish.
    Early,
    /// The activity's late start to late finish.
    Late,
    /// The dates of the baseline assigned to the Secondary slot.
    SecondaryBaseline,
    /// The dates of the baseline assigned to the Tertiary slot.
    TertiaryBaseline,
    /// A Level of Effort activity's span.
    LevelOfEffort,
    /// Early finish to late finish: the activity's total float (GANTT-3).
    TotalFloat,
    /// The standard Bars > Add lets a layout have any number of bars; SAM keeps the first four it adds as further bars of its
    /// own, each spanning the dates of the timescale it names (`BarSetting::timescale`; Remaining Work when none).
    Extra1,
    Extra2,
    Extra3,
    Extra4,
}
impl BarKind {
    /// The bars Bars > Add creates beyond SAM's twelve.
    pub const EXTRA: [BarKind; 4] = [Self::Extra1, Self::Extra2, Self::Extra3, Self::Extra4];
    pub fn is_extra(self) -> bool {
        Self::EXTRA.contains(&self)
    }
    pub const ALL: [BarKind; 12] = [
        Self::Planned,
        Self::Actual,
        Self::Critical,
        Self::Milestone,
        Self::WbsSummary,
        Self::Baseline,
        Self::Early,
        Self::Late,
        Self::SecondaryBaseline,
        Self::TertiaryBaseline,
        Self::LevelOfEffort,
        Self::TotalFloat,
    ];
    /// The standard name for its built-in bar of this kind (the 22.12 release's built-in layouts), where the standard behaviour has one.
    pub fn compat_name(self) -> Option<&'static str> {
        Some(match self {
            Self::Planned => "Remaining Work",
            Self::Actual => "Actual Work",
            Self::Critical => "Critical Remaining Work",
            Self::LevelOfEffort => "Remaining Level of Effort",
            Self::Milestone => "Milestone",
            Self::WbsSummary => "Summary",
            Self::Baseline => "Primary Baseline",
            Self::TotalFloat => "Float Bar",
            _ => return None,
        })
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Planned => "Remaining work",
            Self::Actual => "Actual work",
            Self::Critical => "Critical remaining work",
            Self::Milestone => "Milestone",
            Self::WbsSummary => "WBS summary",
            Self::Baseline => "Project baseline",
            Self::Early => "Early dates",
            Self::Late => "Late dates",
            Self::SecondaryBaseline => "Secondary baseline",
            Self::TertiaryBaseline => "Tertiary baseline",
            Self::LevelOfEffort => "Level of Effort",
            Self::TotalFloat => "Total float",
            Self::Extra1 => "Added bar 1",
            Self::Extra2 => "Added bar 2",
            Self::Extra3 => "Added bar 3",
            Self::Extra4 => "Added bar 4",
        }
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BarRow {
    Top,
    Middle,
    Bottom,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BarLabel {
    None,
    Id,
    Name,
    Start,
    Finish,
    Duration,
    EstimateTimeToComplete,
    EtcLaborUnits,
    /// The names of the activity's resources, with how much of each where it is not the whole: "Crew[50%],Architect".
    Resources,
    /// The start as day and month alone, in the computer's own order: "09-25", "9/25".
    StartDay,
}
impl BarLabel {
    fn uses_estimate(self) -> bool {
        matches!(self, Self::EstimateTimeToComplete | Self::EtcLaborUnits)
    }

    pub const ALL: [(Self, &'static str); 10] = [
        (Self::None, "No label"), (Self::Id, "Activity ID"), (Self::Name, "Activity Name"),
        (Self::Start, "Start"), (Self::Finish, "Finish"), (Self::Duration, "Duration"),
        (Self::EstimateTimeToComplete, "Estimate Time to Complete"), (Self::EtcLaborUnits, "ETC Labor Units"),
        (Self::Resources, "Resources"), (Self::StartDay, "Start, Day and Month"),
    ];
    pub fn label(self) -> &'static str {
        Self::ALL.iter().find(|(value, _)| *value == self).map_or("", |(_, label)| label)
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LabelSide {
    Left,
    Right,
    /// The standard Bar Labels positions beyond Left and Right: over the bar, under it, and inside its
    /// start or finish.
    Above,
    Below,
    InsideStart,
    InsideEnd,
}
impl LabelSide {
    /// The standard Position list for a bar label, in the order the Bar Labels grid offers it.
    pub const ALL: [(Self, &'static str); 6] = [
        (Self::Left, "Left"), (Self::Right, "Right"), (Self::Above, "Above"), (Self::Below, "Below"),
        (Self::InsideStart, "Inside Start"), (Self::InsideEnd, "Inside End"),
    ];
    pub fn label(self) -> &'static str {
        Self::ALL.iter().find(|(v, _)| *v == self).map_or("", |(_, l)| l)
    }
}
/// A bar label after the first (the standard Bar Labels grid holds several): a field at a position.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BarLabelEntry {
    pub position: LabelSide,
    pub field: BarLabel,
}
/// Most labels one bar carries besides its first.
pub const MAX_EXTRA_LABELS: usize = 8;
/// The shape a bar is drawn in. Anything but `bar` is a marker at the start of the bar's span.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BarShape {
    #[default]
    Bar,
    Diamond,
    TriangleUp,
    TriangleDown,
    Circle,
}
impl BarShape {
    /// The endpoint shape code this marker draws as (COMPAT_END_SHAPES): 4 is the standard milestone diamond and 2 its summary
    /// bar's downward ends (read from the standard built-in layouts); 1 and 10 are SAM's reading of the standard list (the triangle up
    /// beside 2, the first of the round shapes).
    pub fn compat_end_code(self) -> u8 {
        match self {
            Self::Bar => 0,
            Self::TriangleUp => 1,
            Self::TriangleDown => 2,
            Self::Diamond => 4,
            Self::Circle => 10,
        }
    }
    pub const ALL: [BarShape; 5] = [Self::Bar, Self::Diamond, Self::TriangleUp, Self::TriangleDown, Self::Circle];
    pub fn label(self) -> &'static str {
        match self {
            Self::Bar => "Bar",
            Self::Diamond => "Diamond",
            Self::TriangleUp => "Triangle up",
            Self::TriangleDown => "Triangle down",
            Self::Circle => "Circle",
        }
    }
}
/// Which activities a bar is drawn for.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BarFilter {
    #[default]
    All,
    Critical,
    NonCritical,
    NotStarted,
    InProgress,
    Completed,
}
impl BarFilter {
    pub const ALL: [BarFilter; 6] = [Self::All, Self::Critical, Self::NonCritical, Self::NotStarted, Self::InProgress, Self::Completed];
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All activities",
            Self::Critical => "Critical only",
            Self::NonCritical => "Non-critical only",
            Self::NotStarted => "Not started only",
            Self::InProgress => "In progress only",
            Self::Completed => "Completed only",
        }
    }
    /// Whether an activity with these facts passes.
    pub fn passes(self, critical: bool, actual_start: bool, actual_finish: bool) -> bool {
        match self {
            Self::All => true,
            Self::Critical => critical,
            Self::NonCritical => !critical,
            Self::NotStarted => !actual_start,
            Self::InProgress => actual_start && !actual_finish,
            Self::Completed => actual_finish,
        }
    }
}
/// A band of days (YYYY-MM-DD, both days whole) drawn across the chart.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DateBand {
    pub from: String,
    /// Omitted: the project's Data Date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}
impl DateBand {
    pub fn validate(&self, what: &str) -> Result<(), String> {
        let from = parse_day(&self.from).ok_or_else(|| format!("The {what} start must be written YYYY-MM-DD and be a real date ({:?} is not).", self.from))?;
        if let Some(to) = &self.to {
            let to = parse_day(to).ok_or_else(|| format!("The {what} end must be written YYYY-MM-DD and be a real date ({to:?} is not)."))?;
            if to < from {
                return Err(format!("The {what} end must not be before its start."));
            }
            if (to - from).num_days() >= MAX_TIMESCALE_DAYS {
                return Err(format!("The {what} may span at most {MAX_TIMESCALE_DAYS} days."));
            }
        }
        Ok(())
    }
}
/// Saved zoom bounds, in percent (100 is the chart's natural scale).
pub const MIN_GANTT_ZOOM_PERCENT: u16 = 25;
pub const MAX_GANTT_ZOOM_PERCENT: u16 = 1600;
/// Overrides of one bar's defaults; a field left out keeps the bar's default.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BarSetting {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show: Option<bool>,
    /// #RRGGBB
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<BarRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<BarLabel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_side: Option<LabelSide>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<BarShape>,
    /// Which activities the bar is drawn for. Omitted: all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<BarFilter>,
    /// The standard bar Name (Bars dialog; shown in the legend). Omitted: the kind's own words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The standard Bar Style for the bar itself: its shape (one of COMPAT_BAR_SHAPES) and fill pattern (one of COMPAT_PATTERNS);
    /// the colour is `color`. Omitted: a full bar (shape 1), solid (pattern 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub middle_shape: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<u8>,
    /// The standard Bar Style for the start and finish endpoints. Omitted: none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<BarEnd>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<BarEnd>,
    /// A notebook topic whose note is the bar's label, drawn in a box of Bar Chart Options' Default Size for Notebook
    /// Items.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notebook: Option<String>,
    /// The standard further Bar Labels.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_labels: Vec<BarLabelEntry>,
    /// The standard Bar Settings tab, Grouping Band: draw the bar on the grouping bands too, across the activities under each
    /// band (layout attribute summary|Y; its built-in Summary bar). Omitted: the kind's default, only the WBS
    /// summary bar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_band: Option<bool>,
    /// The standard Bar Settings tab, Grouping Band: draw the bar on a grouping band while the band is collapsed (layout
    /// attribute show_collapsed|Y; its built-in Critical Remaining Work). Omitted: the kind's default, only the
    /// critical bar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when_collapsed: Option<bool>,
    /// A bar added with Bars > Add: the timescale (one of SAM's twelve kinds) whose dates it spans. Omitted: Remaining
    /// Work. Read only for the added bars (`BarKind::Extra1..4`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timescale: Option<BarKind>,
    /// The standard Bar Settings tab, Bar Necking Settings: draw the bar thin across the activity calendar's nonwork time
    /// (whole non-working days), and across the activity's own nonwork intervals (its suspend to resume gap). Omitted: off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub neck_calendar: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub neck_activity: Option<bool>,
}
impl BarSetting {
    /// True when the bar carries version 5 settings.
    pub fn uses_version_5(&self) -> bool {
        !self.extra_labels.is_empty()
            || !matches!(self.label_side, None | Some(LabelSide::Left | LabelSide::Right))
            || self.name.is_some() || self.middle_shape.is_some() || self.pattern.is_some() || self.start.is_some() || self.end.is_some() || self.notebook.is_some()
            || self.group_band.is_some() || self.when_collapsed.is_some() || self.timescale.is_some()
            || self.neck_calendar.is_some() || self.neck_activity.is_some()
    }
}
/// One endpoint of a bar in the standard Bar Style: a shape (one of COMPAT_END_SHAPES; 0 is none), its colour (omitted: the bar's)
/// and its fill pattern (one of COMPAT_PATTERNS).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BarEnd {
    pub shape: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "is_solid")]
    pub pattern: u8,
}
fn is_solid(p: &u8) -> bool {
    *p == 0
}
/// items are the codes the standard behaviour stores, in the standard order). The codes are what the standard layout text writes (StartPoint, MidRect and
/// EndPoint shape; brush_style or fill_pattern for the pattern).
/// Endpoint shapes (Start and Finish): 26 codes; 8 and 9 are not offered.
pub const COMPAT_END_SHAPES: [u8; 26] = [0, 1, 2, 3, 4, 10, 11, 5, 6, 7, 15, 14, 13, 12, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27];
/// Bar shapes: 0 none, 1 full height, 2 thin at the top, 3 top half, 4 thin at the bottom, 5 thin through the middle,
/// 6 bottom half. Read from how the standard built-in layouts use them: 1 for Remaining and Actual Work, 2 for Summary with
/// endpoint 2, 3 and 6 for current over baseline bars, 4 for Float and baselines, 5 for Level of Effort and % Complete,
/// 0 for the label-only bar.
pub const COMPAT_BAR_SHAPES: [u8; 7] = [0, 1, 2, 3, 4, 5, 6];
/// Fill patterns: 11 codes in the standard order. 0 solid (the standard default) and 4 and 5 (the standard secondary and tertiary baselines)
/// are read from the standard built-in layouts; the drawing of the others is SAM's.
pub const COMPAT_PATTERNS: [u8; 11] = [0, 1, 9, 8, 10, 2, 3, 4, 5, 6, 7];
pub const MAX_BAR_NAME_CHARS: usize = 40;
/// A bar's settings with the defaults filled in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedBar {
    pub show: bool,
    pub color: String,
    pub row: BarRow,
    pub label: BarLabel,
    pub label_side: LabelSide,
    pub shape: BarShape,
    pub filter: BarFilter,
    /// The name shown in the Bars list and the legend.
    pub name: String,
    pub middle_shape: u8,
    pub pattern: u8,
    pub start: Option<BarEnd>,
    pub end: Option<BarEnd>,
    pub notebook: Option<String>,
    pub extra_labels: Vec<BarLabelEntry>,
    /// The standard Bar Settings: drawn on the grouping bands (BarSetting::group_band).
    pub group_band: bool,
    /// The standard Bar Settings: drawn on a collapsed grouping band (BarSetting::when_collapsed).
    pub when_collapsed: bool,
    /// The standard Bar Settings: Bar Necking Settings (BarSetting::neck_calendar and neck_activity).
    pub neck_calendar: bool,
    pub neck_activity: bool,
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TimescaleInterval {
    /// The weekly labels of the earlier builds.
    #[default]
    Auto,
    Day,
    Week,
    Month,
    Quarter,
    Year,
}
impl TimescaleInterval {
    pub const ALL: [TimescaleInterval; 6] = [Self::Auto, Self::Day, Self::Week, Self::Month, Self::Quarter, Self::Year];
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic (weekly)",
            Self::Day => "Day",
            Self::Week => "Week",
            Self::Month => "Month",
            Self::Quarter => "Quarter",
            Self::Year => "Year",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TimescaleFormat {
    /// 19-Nov-26
    #[default]
    DayMonthYear,
    /// 2026-11-19
    Iso,
    MonthYear,
}
impl TimescaleFormat {
    pub const ALL: [TimescaleFormat; 3] = [Self::DayMonthYear, Self::Iso, Self::MonthYear];
    pub fn label(self) -> &'static str {
        match self {
            Self::DayMonthYear => "19-Nov-26",
            Self::Iso => "2026-11-19",
            Self::MonthYear => "Nov 2026",
        }
    }
    /// chrono format of a tick label.
    pub fn pattern(self) -> &'static str {
        match self {
            Self::DayMonthYear => "%d-%b-%y",
            Self::Iso => "%Y-%m-%d",
            Self::MonthYear => "%b %Y",
        }
    }
}
fn is_auto(i: &TimescaleInterval) -> bool {
    *i == TimescaleInterval::Auto
}
fn is_default_format(f: &TimescaleFormat) -> bool {
    *f == TimescaleFormat::DayMonthYear
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Timescale {
    #[serde(default, skip_serializing_if = "is_auto")]
    pub interval: TimescaleInterval,
    #[serde(default, skip_serializing_if = "is_default_format")]
    pub date_format: TimescaleFormat,
    /// YYYY-MM-DD, the first day shown, or one of the standard relative dates (TIMESCALE_TOKENS). Omitted: the earliest start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    /// YYYY-MM-DD, the last day shown (the whole day), or a relative date. Omitted: the latest finish.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<String>,
    /// The standard Date Interval: the upper and lower tier of the time scale. When set it
    /// decides both tiers and their labels; omitted, `interval` and `date_format` do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tiers: Option<TimescaleTiers>,
    /// The standard Shift Calendar (Time Scale, for Day/Shift; also the shifts of Shift sight lines): a shift of the project's
    /// Resource Shifts catalog by ID. Omitted: the catalog's first shift.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shift_calendar: Option<String>,
    /// The standard Financial Period Calendar (Time Scale, for the Financial Period pairs): a financial period calendar of the
    /// project by ID. Omitted: the project's first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub financial_calendar: Option<String>,
    /// The standard Font & Color of the time scale (the AaBbYyZz button; Default Font clears it). Omitted: SAM's own time scale
    /// text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<TextFont>,
    /// The standard Show Ordinal Dates (Time Scale): the labels count working days of the chosen Calendar instead of showing
    /// dates. Omitted: Show Primary Dates.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ordinal: bool,
    /// The Calendar of Show Ordinal Dates, by ID. Omitted: the project's own calendar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ordinal_calendar: Option<String>,
    /// Timescale Start): YYYY-MM-DD or one of TIMESCALE_TOKENS. Omitted: PS, the standard default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ordinal_start: Option<String>,
    /// version 5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ordinal_interval: Option<OrdinalInterval>,
    /// The standard Three Lines (Time Scale): a third tier above the pair. Omitted: Two Lines.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub three_lines: bool,
    /// The years on a row of their own above the pair, so the scale reads years, months, and weeks or days (28 Dec 2026; version 5).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub year_line: bool,
}
/// The 25.12 release's Ordinal Date Interval (View > Time Scale > Show Ordinal Dates). The standard help: Show Ordinal Dates shows
/// "the date intervals as sequential numbers, beginning from the ordinal start date specified. Ordinal dates that
/// precede the ordinal start date display a negative number"; the interval is "the interval to display for ordinal
/// dates in the timescale". Month is the standard default. The list is the standard calendar periods; its exact items
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OrdinalInterval {
    Day,
    Week,
    #[default]
    Month,
    Quarter,
    Year,
}
impl OrdinalInterval {
    pub const ALL: [OrdinalInterval; 5] = [Self::Day, Self::Week, Self::Month, Self::Quarter, Self::Year];
    pub fn label(self) -> &'static str {
        match self {
            Self::Day => "Day",
            Self::Week => "Week",
            Self::Month => "Month",
            Self::Quarter => "Quarter",
            Self::Year => "Year",
        }
    }
    /// The calendar period the interval counts.
    pub fn interval(self) -> TimescaleInterval {
        match self {
            Self::Day => TimescaleInterval::Day,
            Self::Week => TimescaleInterval::Week,
            Self::Month => TimescaleInterval::Month,
            Self::Quarter => TimescaleInterval::Quarter,
            Self::Year => TimescaleInterval::Year,
        }
    }
}
/// Financial Period pairs): Year/Quarter, Year/Month, Quarter/Month, Month/Week, Week/Day 1, Week/Day 2, Day/Shift,
/// Day/Hour, Year/Financial Period, Quarter/Financial Period, Month/Financial Period, Week/Financial Period. Day/Shift
/// labels each shift period of the Shift Calendar, Day/Hour each hour, and a Financial Period pair each period of the
/// Financial Period Calendar by its name.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TimescaleTiers {
    YearQuarter,
    YearMonth,
    QuarterMonth,
    MonthWeek,
    /// Weeks over days labelled by their weekday's letter (S M T W T F S).
    WeekDay1,
    /// Weeks over days labelled by their day of the month.
    WeekDay2,
    /// Days over the periods of the Shift Calendar.
    DayShift,
    /// Days over hours.
    DayHour,
    YearFinancial,
    QuarterFinancial,
    MonthFinancial,
    WeekFinancial,
}
/// The lower tier of a Date Interval pair: a calendar unit, or the shifts, hours or financial periods that only the
/// newer pairs use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LowerTier {
    Unit(TimescaleInterval),
    Shift,
    Hour,
    FinancialPeriod,
}
impl TimescaleTiers {
    /// The day-based pairs of the earlier build.
    pub const ALL: [TimescaleTiers; 6] = [Self::YearQuarter, Self::YearMonth, Self::QuarterMonth, Self::MonthWeek, Self::WeekDay1, Self::WeekDay2];
    /// The 25.12 release's whole list, in its order.
    pub const COMPAT_LIST: [TimescaleTiers; 12] = [
        Self::YearQuarter,
        Self::YearMonth,
        Self::QuarterMonth,
        Self::MonthWeek,
        Self::WeekDay1,
        Self::WeekDay2,
        Self::DayShift,
        Self::DayHour,
        Self::YearFinancial,
        Self::QuarterFinancial,
        Self::MonthFinancial,
        Self::WeekFinancial,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::YearQuarter => "Year/Quarter",
            Self::YearMonth => "Year/Month",
            Self::QuarterMonth => "Quarter/Month",
            Self::MonthWeek => "Month/Week",
            Self::WeekDay1 => "Week/Day 1",
            Self::WeekDay2 => "Week/Day 2",
            Self::DayShift => "Day/Shift",
            Self::DayHour => "Day/Hour",
            Self::YearFinancial => "Year/Financial Period",
            Self::QuarterFinancial => "Quarter/Financial Period",
            Self::MonthFinancial => "Month/Financial Period",
            Self::WeekFinancial => "Week/Financial Period",
        }
    }
    /// The upper tier.
    pub fn major(self) -> TimescaleInterval {
        match self {
            Self::YearQuarter | Self::YearMonth | Self::YearFinancial => TimescaleInterval::Year,
            Self::QuarterMonth | Self::QuarterFinancial => TimescaleInterval::Quarter,
            Self::MonthWeek | Self::MonthFinancial => TimescaleInterval::Month,
            Self::WeekDay1 | Self::WeekDay2 | Self::WeekFinancial => TimescaleInterval::Week,
            Self::DayShift | Self::DayHour => TimescaleInterval::Day,
        }
    }
    /// The lower tier as a calendar unit: for Day/Shift and Day/Hour the day they divide, for the Financial Period
    /// pairs the month (see `lower` for what the time scale draws).
    pub fn minor(self) -> TimescaleInterval {
        match self {
            Self::YearQuarter => TimescaleInterval::Quarter,
            Self::YearMonth | Self::QuarterMonth => TimescaleInterval::Month,
            Self::MonthWeek => TimescaleInterval::Week,
            Self::WeekDay1 | Self::WeekDay2 | Self::DayShift | Self::DayHour => TimescaleInterval::Day,
            Self::YearFinancial | Self::QuarterFinancial | Self::MonthFinancial | Self::WeekFinancial => TimescaleInterval::Month,
        }
    }
    /// What the lower tier draws.
    pub fn lower(self) -> LowerTier {
        match self {
            Self::DayShift => LowerTier::Shift,
            Self::DayHour => LowerTier::Hour,
            Self::YearFinancial | Self::QuarterFinancial | Self::MonthFinancial | Self::WeekFinancial => LowerTier::FinancialPeriod,
            other => LowerTier::Unit(other.minor()),
        }
    }
    /// The pair whose tiers are these date units (DateRange major_date_unit and minor_date_unit; F is SAM's reading
    /// of the financial period's letter). Week over days reads as Week/Day 2.
    pub fn from_compat_units(major: &str, minor: &str) -> Option<Self> {
        let up = |s: &str| s.trim().to_ascii_uppercase();
        Some(match (up(major).as_str(), up(minor).as_str()) {
            ("Y", "Q") => Self::YearQuarter,
            ("Y", "M") => Self::YearMonth,
            ("Q", "M") => Self::QuarterMonth,
            ("M", "W") => Self::MonthWeek,
            ("W", "D") => Self::WeekDay2,
            ("D", "S") => Self::DayShift,
            ("D", "H") => Self::DayHour,
            ("Y", "F") => Self::YearFinancial,
            ("Q", "F") => Self::QuarterFinancial,
            ("M", "F") => Self::MonthFinancial,
            ("W", "F") => Self::WeekFinancial,
            _ => return None,
        })
    }
    /// The standard (major, minor) date unit letters.
    pub fn compat_units(self) -> (&'static str, &'static str) {
        let letter = |i: TimescaleInterval| match i {
            TimescaleInterval::Year => "Y",
            TimescaleInterval::Quarter => "Q",
            TimescaleInterval::Month => "M",
            TimescaleInterval::Auto | TimescaleInterval::Week => "W",
            TimescaleInterval::Day => "D",
        };
        let minor = match self.lower() {
            LowerTier::Unit(u) => letter(u),
            LowerTier::Shift => "S",
            LowerTier::Hour => "H",
            LowerTier::FinancialPeriod => "F",
        };
        (letter(self.major()), minor)
    }
    /// The standard DateRange date_scale number: 3 (Quarter/Month) and 4 (Month/Week) are read from the standard built-in layouts beside
    /// their unit letters; the rest follow the same 1-based order of the standard list (SAM's reading). The Financial Period
    /// pairs have none SAM knows, so their unit letters alone carry them.
    pub fn compat_date_scale(self) -> Option<u8> {
        Self::COMPAT_LIST.iter().take(8).position(|t| *t == self).map(|i| i as u8 + 1)
    }
    pub fn from_compat_date_scale(n: u8) -> Option<Self> {
        Self::COMPAT_LIST.iter().take(8).nth(usize::from(n).checked_sub(1)?).copied()
    }
}
/// A font and colour as the standard Font dialog sets them (the time scale's Font & Color). `face` is a font family name; SAM
/// draws it when Windows has it and its own face otherwise. Sizes are SAM's text sizes in points.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TextFont {
    pub face: String,
    pub size: u8,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub underline: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub strikeout: bool,
    /// #RRGGBB of the text.
    pub color: String,
    /// #RRGGBB of the background; omitted: SAM's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<String>,
}
/// The most band levels a layout keeps (the standard Levels list runs to 20 and beyond for deep WBS trees).
pub const MAX_BAND_LEVELS: usize = 50;
/// Longest font face name a layout keeps.
pub const MAX_FONT_FACE_CHARS: usize = 64;
fn check_face(face: &str, what: &str) -> Result<(), String> {
    let n = face.chars().count();
    if n == 0 || n > MAX_FONT_FACE_CHARS || face.trim() != face || face.chars().any(char::is_control) {
        return Err(format!("The {what} font name must be 1 to {MAX_FONT_FACE_CHARS} characters without outer spaces or control characters."));
    }
    Ok(())
}
impl TextFont {
    pub fn validate(&self, what: &str) -> Result<(), String> {
        check_face(&self.face, what)?;
        if !(MIN_TABLE_FONT..=MAX_TABLE_FONT).contains(&self.size) {
            return Err(format!("The {what} font size must be {MIN_TABLE_FONT} to {MAX_TABLE_FONT} points ({} is not).", self.size));
        }
        if !is_hex_color(&self.color) {
            return Err(format!("The {what} font colour must be written #RRGGBB ({:?} is not).", self.color));
        }
        if let Some(b) = &self.back
            && !is_hex_color(b)
        {
            return Err(format!("The {what} background colour must be written #RRGGBB ({b:?} is not)."));
        }
        Ok(())
    }
}
/// Longest chart span a timescale range may ask for, in days.
pub const MAX_TIMESCALE_DAYS: i64 = 36_600;
/// The standard relative dates for a timescale start or finish (the Time Scale's date-range box, TCCalendarDateRangeDBEdit):
/// Earliest Project Start, Latest Project Finish, Earliest Data Date, Current Date, Current Week and Current Month.
pub const TIMESCALE_TOKENS: [(&str, &str); 6] = [
    ("PS", "Earliest Project Start"),
    ("PF", "Latest Project Finish"),
    ("DD", "Earliest Data Date"),
    ("CD", "Current Date"),
    ("CW", "Current Week"),
    ("CM", "Current Month"),
];
/// What the relative timescale dates stand for when the chart is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimescaleAnchors {
    pub project_start: Option<chrono::NaiveDate>,
    pub project_finish: Option<chrono::NaiveDate>,
    pub data_date: Option<chrono::NaiveDate>,
    pub today: chrono::NaiveDate,
    /// The week's first day (Admin Preferences > General), for Current Week.
    pub week_start: chrono::Weekday,
}
/// A timescale start (finish: false) or finish as a day: a written date, or a relative date resolved with `anchors`
/// (Current Week and Current Month give their first day for a start and their last day for a finish).
pub fn timescale_day(text: &str, finish: bool, anchors: &TimescaleAnchors) -> Option<chrono::NaiveDate> {
    use chrono::Datelike;
    let today = anchors.today;
    match text {
        "PS" => anchors.project_start,
        "PF" => anchors.project_finish,
        "DD" => anchors.data_date,
        "CD" => Some(today),
        "CW" => {
            let back = (today.weekday().num_days_from_sunday() + 7 - anchors.week_start.num_days_from_sunday()) % 7;
            let first = today - chrono::Duration::days(i64::from(back));
            Some(if finish { first + chrono::Duration::days(6) } else { first })
        }
        "CM" => {
            let first = today.with_day(1)?;
            if !finish {
                return Some(first);
            }
            let next = if first.month() == 12 { first.with_year(first.year() + 1)?.with_month(1)? } else { first.with_month(first.month() + 1)? };
            next.pred_opt()
        }
        _ => parse_day(text),
    }
}
fn is_timescale_token(text: &str) -> bool {
    TIMESCALE_TOKENS.iter().any(|(token, _)| *token == text)
}
impl Timescale {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    /// The written start date; a relative start gives none here (see `start_with`).
    pub fn start_date(&self) -> Option<chrono::NaiveDate> {
        self.start.as_deref().and_then(parse_day)
    }
    /// The written finish date; a relative finish gives none here (see `finish_with`).
    pub fn finish_date(&self) -> Option<chrono::NaiveDate> {
        self.finish.as_deref().and_then(parse_day)
    }
    /// The start as a day, relative dates resolved.
    pub fn start_with(&self, anchors: &TimescaleAnchors) -> Option<chrono::NaiveDate> {
        self.start.as_deref().and_then(|t| timescale_day(t, false, anchors))
    }
    /// The finish as a day, relative dates resolved.
    pub fn finish_with(&self, anchors: &TimescaleAnchors) -> Option<chrono::NaiveDate> {
        self.finish.as_deref().and_then(|t| timescale_day(t, true, anchors))
    }
    pub fn validate(&self) -> Result<(), String> {
        for (name, value) in [("start", &self.start), ("finish", &self.finish)] {
            if let Some(v) = value {
                if parse_day(v).is_none() && !is_timescale_token(v) {
                    return Err(format!("The timescale {name} date must be written YYYY-MM-DD and be a real date, or be PS, PF, DD, CD, CW or CM ({v:?} is not)."));
                }
            }
        }
        if let (Some(a), Some(b)) = (self.start_date(), self.finish_date()) {
            if b < a {
                return Err("The timescale finish date must not be before its start date.".into());
            }
            if (b - a).num_days() >= MAX_TIMESCALE_DAYS {
                return Err(format!("The timescale may span at most {MAX_TIMESCALE_DAYS} days."));
            }
        }
        if self.ordinal_calendar.is_some() && !self.ordinal {
            return Err("The time scale's ordinal Calendar needs Show Ordinal Dates.".into());
        }
        if let Some(v) = &self.ordinal_start
            && parse_day(v).is_none()
            && !is_timescale_token(v)
        {
            return Err(format!("The Ordinal Start must be written YYYY-MM-DD and be a real date, or be PS, PF, DD, CD, CW or CM ({v:?} is not)."));
        }
        for (what, id) in [("Shift Calendar", &self.shift_calendar), ("Financial Period Calendar", &self.financial_calendar), ("Calendar", &self.ordinal_calendar)] {
            if let Some(id) = id
                && (id.is_empty() || id.len() > 64 || id.chars().any(char::is_control))
            {
                return Err(format!("The time scale's {what} must name a calendar by its ID (1 to 64 characters)."));
            }
        }
        if let Some(f) = &self.font {
            f.validate("time scale")?;
        }
        Ok(())
    }
    /// Whether the row of years is drawn: over a chosen pair that does not begin with years itself, and not over ordinal dates.
    pub fn shows_years(&self) -> bool {
        self.year_line && !self.ordinal && self.tiers.is_some_and(|t| t.major() != TimescaleInterval::Year)
    }
    /// True when the time scale carries version 5 settings.
    pub fn uses_version_5(&self) -> bool {
        self.tiers.is_some() || self.shift_calendar.is_some() || self.financial_calendar.is_some() || self.font.is_some() || self.ordinal || self.ordinal_calendar.is_some() || self.three_lines || self.year_line
            || self.ordinal_start.is_some() || self.ordinal_interval.is_some()
    }
    /// The Ordinal Start as a day (PS when omitted, the standard default), relative dates resolved with `anchors`.
    pub fn ordinal_start_with(&self, anchors: &TimescaleAnchors) -> Option<chrono::NaiveDate> {
        timescale_day(self.ordinal_start.as_deref().unwrap_or("PS"), false, anchors)
    }
    /// The Ordinal Date Interval (Month when omitted, the standard default).
    pub fn ordinal_interval(&self) -> OrdinalInterval {
        self.ordinal_interval.unwrap_or_default()
    }
}
fn parse_day(text: &str) -> Option<chrono::NaiveDate> {
    if text.len() != 10 || !text.is_ascii() {
        return None;
    }
    chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()
}
pub(crate) fn is_hex_color(text: &str) -> bool {
    text.len() == 7 && text.starts_with('#') && text[1..].bytes().all(|b| b.is_ascii_hexdigit())
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GanttSettings {
    /// Only the bars the layout changes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bars: BTreeMap<BarKind, BarSetting>,
    /// Saved show or hide of the relationship lines; omitted follows the View toggle alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relationship_lines: Option<bool>,
    /// Saved show or hide of the driving versus non-driving distinction: true (or omitted) draws
    /// a non-driving line thin and dashed where the schedule says which links drive; false draws
    /// every line alike.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driving_lines: Option<bool>,
    #[serde(default, skip_serializing_if = "Timescale::is_default")]
    pub timescale: Timescale,
    /// Progress spotlight: a highlighted band of days (to the Data Date when `to` is omitted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spotlight: Option<DateBand>,
    /// Curtain: everything outside this band of days is dimmed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curtain: Option<DateBand>,
    /// Saved zoom in percent; it scales the chart before the View menu's zoom does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoom_percent: Option<u16>,
    /// Text attachments: notes placed on the chart at a date (UI-04, carried as version 5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub texts: Vec<TextAttachment>,
    /// Curtain attachments: coloured bands of days drawn over the chart, each shown or hidden
    /// (UI-04, carried as version 5). The single `curtain` above keeps dimming outside its band.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curtains: Vec<VisualizerCurtain>,
    /// View > Bars > Options.... Omitted: The standard defaults.
    #[serde(default, skip_serializing_if = "BarChartOptions::is_default")]
    pub options: BarChartOptions,
    /// The standard Bars list in its order: the bars the layout
    /// has, painted first to last (a later bar is drawn over an earlier one). A kind left out was deleted and is not
    /// drawn. Omitted: every bar in DEFAULT_BAR_ORDER.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<BarKind>,
    /// The chart as Microsoft Project draws it (29 Dec 2026; version 5): one bar from start to finish with the work done as a line
    /// inside it, each link an arrow down onto the next bar, a line where the project starts and none at the data date.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub task_bars: bool,
}
/// SAM's bars in the order the chart has always painted them: baselines, early, late and float under the activity's
/// own bars.
pub const DEFAULT_BAR_ORDER: [BarKind; 12] = [
    BarKind::Baseline,
    BarKind::SecondaryBaseline,
    BarKind::TertiaryBaseline,
    BarKind::Early,
    BarKind::Late,
    BarKind::TotalFloat,
    BarKind::Actual,
    BarKind::Planned,
    BarKind::Critical,
    BarKind::LevelOfEffort,
    BarKind::Milestone,
    BarKind::WbsSummary,
];

// ---- Bar Chart Options -----------------------------------------------------------
// The standard Bar Chart Options dialog: General (Show
// Relationships, which is the layout's relationship_lines above; Limit text label characters to), Sight Lines
// (horizontal major lines between group bands and minor lines every n rows; vertical major and minor lines every n
// periods from a start date), Progress Line (width, colour, and how its points are placed) and Data Date (line style,
// width, colour). Presentation only; nothing here changes project data.

/// The standard line styles for sight lines and the data date line (Windows pen styles).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LineStyle {
    #[default]
    Solid,
    Dash,
    Dot,
    DashDot,
    DashDotDot,
}
impl LineStyle {
    pub const ALL: [LineStyle; 5] = [Self::Solid, Self::Dash, Self::Dot, Self::DashDot, Self::DashDotDot];
    pub fn label(self) -> &'static str {
        match self {
            Self::Solid => "Solid",
            Self::Dash => "Dash",
            Self::Dot => "Dot",
            Self::DashDot => "Dash Dot",
            Self::DashDotDot => "Dash Dot Dot",
        }
    }
}
/// The period of a vertical sight line. The standard lists: the major
/// line offers Year, Quarter, Month, Week, Day, Shift and Hour, the minor line the same without Year. A
/// shift is one period of the time scale's Shift Calendar (Timescale::shift_calendar; the project's first shift when
/// none is chosen, and the whole day when the project has no shifts).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SightInterval {
    Year,
    Quarter,
    #[default]
    Month,
    Week,
    Day,
    Shift,
    Hour,
}
impl SightInterval {
    /// The standard major-line list.
    pub const ALL: [SightInterval; 7] = [Self::Year, Self::Quarter, Self::Month, Self::Week, Self::Day, Self::Shift, Self::Hour];
    /// The standard minor-line list (no Year).
    pub const MINOR: [SightInterval; 6] = [Self::Quarter, Self::Month, Self::Week, Self::Day, Self::Shift, Self::Hour];
    pub fn label(self) -> &'static str {
        match self {
            Self::Year => "Year",
            Self::Quarter => "Quarter",
            Self::Month => "Month",
            Self::Week => "Week",
            Self::Day => "Day",
            Self::Shift => "Shift",
            Self::Hour => "Hour",
        }
    }
    /// The letter the standard layout text stores for the period (SightLines > Vertical Interval, DateRange major_date_unit and
    /// minor_date_unit: Q, M and W read from the standard built-in layouts; Y, D, S and H are SAM's reading of the same scheme).
    pub fn compat_letter(self) -> &'static str {
        match self {
            Self::Year => "Y",
            Self::Quarter => "Q",
            Self::Month => "M",
            Self::Week => "W",
            Self::Day => "D",
            Self::Shift => "S",
            Self::Hour => "H",
        }
    }
    pub fn from_compat_letter(letter: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|i| i.compat_letter().eq_ignore_ascii_case(letter.trim()))
    }
}
/// The baseline the progress line measures against (the standard Progress Line list: Project Baseline, Primary Baseline). The
/// Project Baseline is the project's own (Project > Assign Baselines, Project slot); the Primary Baseline is the user's
/// primary baseline (the Primary slot).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProgressBaseline {
    #[default]
    Project,
    Primary,
}
impl ProgressBaseline {
    pub const ALL: [ProgressBaseline; 2] = [Self::Project, Self::Primary];
    pub fn label(self) -> &'static str {
        match self {
            Self::Project => "Project Baseline",
            Self::Primary => "Primary Baseline",
        }
    }
    pub fn slot(self) -> crate::baselines::BaselineSlot {
        match self {
            Self::Project => crate::baselines::BaselineSlot::Project,
            Self::Primary => crate::baselines::BaselineSlot::Primary,
        }
    }
}
fn is_project_baseline(b: &ProgressBaseline) -> bool {
    *b == ProgressBaseline::Project
}
/// Width 100 and Height 50; the standard help, "General tab - Bar Chart Options dialog box"). A bar whose label is a
/// notebook topic draws the activity's note in a box of this size, in points.
pub const DEFAULT_NOTEBOOK_WIDTH: u16 = 100;
pub const DEFAULT_NOTEBOOK_HEIGHT: u16 = 50;
pub const MIN_NOTEBOOK_SIZE: u16 = 10;
pub const MAX_NOTEBOOK_SIZE: u16 = 999;
fn is_notebook_width(w: &u16) -> bool {
    *w == DEFAULT_NOTEBOOK_WIDTH
}
fn default_notebook_width() -> u16 {
    DEFAULT_NOTEBOOK_WIDTH
}
fn default_notebook_height() -> u16 {
    DEFAULT_NOTEBOOK_HEIGHT
}
fn is_notebook_height(h: &u16) -> bool {
    *h == DEFAULT_NOTEBOOK_HEIGHT
}
/// One vertical sight line: every `every` periods of `interval` from `from` (a date or one of TIMESCALE_TOKENS; the standard
/// date-range box, default PS), drawn in `style`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct VerticalLines {
    pub every: u16,
    pub interval: SightInterval,
    pub style: LineStyle,
    pub from: String,
}
/// How the progress line places its points (the standard two choices on the Progress Line tab).
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProgressPoints {
    /// Based on difference between current and baseline activity's Start Date.
    BaselineStart,
    /// Based on difference between current and baseline activity's Finish Date (the standard default).
    #[default]
    BaselineFinish,
    /// By connecting progress points based on activity's Percent Complete.
    PercentComplete,
    /// By connecting progress points based on activity's Remaining Duration.
    RemainingDuration,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, default)]
pub struct BarChartOptions {
    /// General: Limit text label characters to (the standard behaviour: off, 10 when ticked).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_limit: Option<u16>,
    /// General: Show Legend (the standard behaviour: off). The chart draws a legend of its shown bars.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub show_legend: bool,
    /// General: Default Size for Notebook Items, Width and Height.
    #[serde(default = "default_notebook_width", skip_serializing_if = "is_notebook_width")]
    pub notebook_width: u16,
    #[serde(default = "default_notebook_height", skip_serializing_if = "is_notebook_height")]
    pub notebook_height: u16,
    /// Progress Line: Baseline to use for calculating progress line.
    #[serde(default, skip_serializing_if = "is_project_baseline")]
    pub progress_baseline: ProgressBaseline,
    /// Sight Lines, horizontal: a line under each group band (Show Major Lines) in this style.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub major_rows: Option<LineStyle>,
    /// Sight Lines, horizontal: Show Minor Lines every n rows (the standard behaviour: on, every 5 rows, Solid). Always written, since off
    /// differs from the default.
    pub minor_rows: Option<(u16, LineStyle)>,
    /// Sight Lines, vertical: Show Major Lines every (the standard behaviour: off, 1 Quarter from PS).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub major_columns: Option<VerticalLines>,
    /// Sight Lines, vertical: Show Minor Lines every (the standard behaviour: on, 1 Month from PS). Always written.
    pub minor_columns: Option<VerticalLines>,
    /// Progress Line: shown (the standard Tools toolbar Progress Line switch), how its points are placed, width and colour.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub progress_line: bool,
    pub progress_points: ProgressPoints,
    pub progress_width: u8,
    pub progress_color: String,
    /// Data Date: line style, width and colour.
    pub data_date_style: LineStyle,
    pub data_date_width: u8,
    pub data_date_color: String,
    /// Collapsed Bars (the standard tab; probe picture pic-options-collapsed-bars-tab.png): The standard behaviour opens on Collapse to grouping
    /// bands. Omitted: grouping bands.
    #[serde(default, skip_serializing_if = "is_grouping_bands")]
    pub collapse_to: CollapseTo,
    /// Collapsed Bars: Show Relationships for Collapsed Bars (kept with the layout; needs Show Relationships).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub collapsed_relationships: bool,
    /// Collapsed Bars: Allow Overlapping of Bar Labels (individual bars only).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub collapsed_overlap_labels: bool,
}
/// The standard Collapsed Bars tab, Collapsed Bar Formatting: one bar for all the band's activities, or the individual bars
/// moved up under the band.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CollapseTo {
    #[default]
    GroupingBands,
    IndividualBars,
}
fn is_grouping_bands(c: &CollapseTo) -> bool {
    *c == CollapseTo::GroupingBands
}
/// Widths the standard spin boxes take for the progress and data date lines, in points.
pub const MIN_LINE_WIDTH: u8 = 1;
pub const MAX_LINE_WIDTH: u8 = 10;
/// Most rows or periods between two sight lines, and the longest label limit.
pub const MAX_SIGHT_EVERY: u16 = 999;
pub const MAX_LABEL_LIMIT: u16 = 999;
impl Default for BarChartOptions {
    /// 5 rows, vertical major lines off (1 Quarter), minor every 1 Month from PS, progress line from the baseline finish
    /// 3 wide, data date line solid and 1 wide. The sight lines are dotted and the data date line black, as the 25.12 release
    fn default() -> Self {
        Self {
            label_limit: None,
            show_legend: false,
            notebook_width: DEFAULT_NOTEBOOK_WIDTH,
            notebook_height: DEFAULT_NOTEBOOK_HEIGHT,
            progress_baseline: ProgressBaseline::Project,
            major_rows: None,
            minor_rows: Some((5, LineStyle::Dot)),
            major_columns: None,
            minor_columns: Some(VerticalLines { every: 1, interval: SightInterval::Month, style: LineStyle::Dot, from: "PS".into() }),
            progress_line: false,
            progress_points: ProgressPoints::BaselineFinish,
            progress_width: 3,
            progress_color: "#B84237".into(),
            data_date_style: LineStyle::Solid,
            data_date_width: 1,
            data_date_color: "#000000".into(),
            collapse_to: CollapseTo::GroupingBands,
            collapsed_relationships: false,
            collapsed_overlap_labels: false,
        }
    }
}
impl BarChartOptions {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn validate(&self) -> Result<(), String> {
        if let Some(n) = self.label_limit {
            if !(1..=MAX_LABEL_LIMIT).contains(&n) {
                return Err(format!("Limit text label characters to 1 to {MAX_LABEL_LIMIT} ({n} is not)."));
            }
        }
        for (name, n) in [("width", self.notebook_width), ("height", self.notebook_height)] {
            if !(MIN_NOTEBOOK_SIZE..=MAX_NOTEBOOK_SIZE).contains(&n) {
                return Err(format!("The notebook item {name} is {MIN_NOTEBOOK_SIZE} to {MAX_NOTEBOOK_SIZE} ({n} is not)."));
            }
        }
        if self.minor_columns.as_ref().is_some_and(|v| v.interval == SightInterval::Year) {
            return Err("Show Minor Lines every offers Quarter, Month, Week, Day, Shift and Hour, (not Year).".into());
        }
        if let Some((n, _)) = self.minor_rows {
            if !(1..=MAX_SIGHT_EVERY).contains(&n) {
                return Err(format!("Show Minor Lines every 1 to {MAX_SIGHT_EVERY} rows ({n} is not)."));
            }
        }
        for (name, lines) in [("Major", &self.major_columns), ("Minor", &self.minor_columns)] {
            if let Some(v) = lines {
                if !(1..=MAX_SIGHT_EVERY).contains(&v.every) {
                    return Err(format!("Show {name} Lines every 1 to {MAX_SIGHT_EVERY} periods ({} is not).", v.every));
                }
                let from = v.from.trim();
                if !TIMESCALE_TOKENS.iter().any(|(t, _)| *t == from) && parse_day(from).is_none() {
                    return Err(format!("The {name} Lines start is a date (YYYY-MM-DD) or PS, PF, DD, CD, CW or CM ({from:?} is not)."));
                }
            }
        }
        for (name, width) in [("progress line", self.progress_width), ("data date line", self.data_date_width)] {
            if !(MIN_LINE_WIDTH..=MAX_LINE_WIDTH).contains(&width) {
                return Err(format!("The {name} width is {MIN_LINE_WIDTH} to {MAX_LINE_WIDTH} ({width} is not)."));
            }
        }
        for (name, color) in [("progress line", &self.progress_color), ("data date line", &self.data_date_color)] {
            if !is_hex_color(color) {
                return Err(format!("The {name} colour must be written #RRGGBB ({color:?} is not)."));
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod bar_chart_options_tests {
    use super::*;

    #[test]
    fn options_are_omitted_at_compat_defaults_and_a_turned_off_default_line_survives_a_round_trip() {
        let gantt = GanttSettings::default();
        assert!(gantt.is_default() && !gantt.uses_attachments());
        assert!(!serde_json::to_string(&gantt).unwrap().contains("options"));
        let mut changed = GanttSettings::default();
        changed.options.minor_rows = None;
        changed.options.minor_columns = None;
        changed.options.label_limit = Some(10);
        changed.options.progress_line = true;
        changed.options.progress_points = ProgressPoints::PercentComplete;
        assert!(changed.uses_attachments(), "Bar Chart Options are version 5 content");
        let text = serde_json::to_string(&changed).unwrap();
        let back: GanttSettings = serde_json::from_str(&text).unwrap();
        assert_eq!(back, changed, "{text}");
        assert_eq!(back.options.minor_rows, None, "off stays off: {text}");
        // A file that names only one option takes the standard defaults for the rest.
        let partial: GanttSettings = serde_json::from_str(r#"{"options":{"label_limit":12}}"#).unwrap();
        assert_eq!(partial.options.label_limit, Some(12));
        assert_eq!(partial.options.minor_rows, Some((5, LineStyle::Dot)));
        assert!(serde_json::from_str::<GanttSettings>(r#"{"options":{"legend":true}}"#).is_err(), "unknown fields refused");
    }

    #[test]
    fn reference_date_interval_pairs_name_their_tiers_and_are_version_5_content() {
        assert_eq!(TimescaleTiers::ALL.map(TimescaleTiers::label), ["Year/Quarter", "Year/Month", "Quarter/Month", "Month/Week", "Week/Day 1", "Week/Day 2"]);
        assert_eq!((TimescaleTiers::MonthWeek.major(), TimescaleTiers::MonthWeek.minor()), (TimescaleInterval::Month, TimescaleInterval::Week));
        let mut gantt = GanttSettings::default();
        gantt.timescale.tiers = Some(TimescaleTiers::WeekDay1);
        assert!(gantt.uses_attachments());
        let text = serde_json::to_string(&gantt).unwrap();
        assert!(text.contains("\"tiers\":\"week_day1\""), "{text}");
        assert_eq!(serde_json::from_str::<GanttSettings>(&text).unwrap(), gantt);
    }

    #[test]
    fn options_out_of_range_are_refused_in_words() {
        let mut o = BarChartOptions::default();
        assert!(o.validate().is_ok());
        o.label_limit = Some(0);
        assert!(o.validate().unwrap_err().contains("Limit text label characters"));
        o = BarChartOptions { progress_width: 11, ..BarChartOptions::default() };
        assert!(o.validate().unwrap_err().contains("progress line width"));
        o = BarChartOptions { data_date_color: "red".into(), ..BarChartOptions::default() };
        assert!(o.validate().unwrap_err().contains("data date line colour"));
        o = BarChartOptions::default();
        o.minor_columns.as_mut().unwrap().from = "soon".into();
        assert!(o.validate().unwrap_err().contains("Minor Lines start"));
        o.minor_columns.as_mut().unwrap().from = "2026-11-02".into();
        o.major_columns = Some(VerticalLines { every: 0, interval: SightInterval::Quarter, style: LineStyle::Dash, from: "PS".into() });
        assert!(o.validate().unwrap_err().contains("Major Lines every"));
    }
}
#[cfg(test)]
mod uifit4a_tests {
    use super::*;

    #[test]
    fn legend_notebook_size_baseline_and_new_periods_are_reference_and_omitted_at_defaults() {
        let o = BarChartOptions::default();
        assert!(!o.show_legend);
        assert_eq!((o.notebook_width, o.notebook_height), (100, 50), "The standard Default Size for Notebook Items");
        assert_eq!(o.progress_baseline, ProgressBaseline::Project);
        assert_eq!(ProgressBaseline::ALL.map(ProgressBaseline::label), ["Project Baseline", "Primary Baseline"]);
        assert_eq!(SightInterval::ALL.map(SightInterval::label), ["Year", "Quarter", "Month", "Week", "Day", "Shift", "Hour"]);
        assert_eq!(SightInterval::MINOR.map(SightInterval::label), ["Quarter", "Month", "Week", "Day", "Shift", "Hour"]);
        let mut g = GanttSettings::default();
        assert!(!serde_json::to_string(&g).unwrap().contains("options"));
        g.options.show_legend = true;
        g.options.notebook_width = 140;
        g.options.progress_baseline = ProgressBaseline::Primary;
        g.options.minor_columns = Some(VerticalLines { every: 4, interval: SightInterval::Hour, style: LineStyle::Dot, from: "DD".into() });
        g.options.major_columns = Some(VerticalLines { every: 1, interval: SightInterval::Shift, style: LineStyle::Solid, from: "PS".into() });
        assert!(g.uses_attachments());
        g.validate().unwrap();
        let text = serde_json::to_string(&g).unwrap();
        assert!(text.contains("\"show_legend\":true") && text.contains("\"notebook_width\":140") && !text.contains("notebook_height"), "{text}");
        assert_eq!(serde_json::from_str::<GanttSettings>(&text).unwrap(), g);
        // The minor line offers no Year, as in the standard behaviour; sizes keep to their bounds.
        g.options.minor_columns.as_mut().unwrap().interval = SightInterval::Year;
        assert!(g.validate().unwrap_err().contains("not Year"));
        let o = BarChartOptions { notebook_height: 5, ..BarChartOptions::default() };
        assert!(o.validate().unwrap_err().contains("notebook item height"));
        assert_eq!(SightInterval::from_compat_letter("q"), Some(SightInterval::Quarter));
    }

    #[test]
    fn reference_whole_date_interval_list_and_its_layout_text_units() {
        assert_eq!(
            TimescaleTiers::COMPAT_LIST.map(TimescaleTiers::label),
            [
                "Year/Quarter", "Year/Month", "Quarter/Month", "Month/Week", "Week/Day 1", "Week/Day 2", "Day/Shift", "Day/Hour",
                "Year/Financial Period", "Quarter/Financial Period", "Month/Financial Period", "Week/Financial Period"
            ]
);
        assert_eq!(TimescaleTiers::DayShift.lower(), LowerTier::Shift);
        assert_eq!(TimescaleTiers::DayHour.major(), TimescaleInterval::Day);
        assert_eq!(TimescaleTiers::WeekFinancial.lower(), LowerTier::FinancialPeriod);
        assert_eq!(TimescaleTiers::MonthWeek.lower(), LowerTier::Unit(TimescaleInterval::Week));
        // The standard built-in layouts: date_scale 3 with Q over M, 4 with M over W.
        assert_eq!(TimescaleTiers::from_compat_date_scale(3), Some(TimescaleTiers::QuarterMonth));
        assert_eq!(TimescaleTiers::from_compat_date_scale(4), Some(TimescaleTiers::MonthWeek));
        assert_eq!(TimescaleTiers::MonthWeek.compat_units(), ("M", "W"));
        assert_eq!(TimescaleTiers::from_compat_units("Q", "M"), Some(TimescaleTiers::QuarterMonth));
        for t in TimescaleTiers::COMPAT_LIST {
            let (a, b) = t.compat_units();
            let back = TimescaleTiers::from_compat_units(a, b).unwrap();
            assert!(back == t || (t == TimescaleTiers::WeekDay1 && back == TimescaleTiers::WeekDay2), "{t:?}");
        }
        assert_eq!(TimescaleTiers::WeekFinancial.compat_date_scale(), None);
        let mut scale = Timescale { tiers: Some(TimescaleTiers::DayShift), shift_calendar: Some("S1".into()), ..Timescale::default() };
        scale.font = Some(TextFont { face: "Arial".into(), size: 12, bold: true, italic: false, underline: false, strikeout: false, color: "#223746".into(), back: Some("#FFFFFF".into()) });
        scale.validate().unwrap();
        let mut g = GanttSettings { timescale: scale.clone(), ..GanttSettings::default() };
        assert!(g.uses_attachments());
        assert_eq!(serde_json::from_str::<GanttSettings>(&serde_json::to_string(&g).unwrap()).unwrap(), g);
        g.timescale.font.as_mut().unwrap().color = "blue".into();
        assert!(g.validate().unwrap_err().contains("time scale font colour"));
        g.timescale.font = None;
        g.timescale.tiers = None;
        g.timescale.shift_calendar = None;
        assert!(!g.uses_attachments() && g.is_default(), "Default Font and no pair: the earlier time scale");
    }

    #[test]
    fn bar_style_parts_order_and_names_are_version_5_and_checked_against_reference_lists() {
        assert_eq!(COMPAT_END_SHAPES.len(), 26);
        assert_eq!(COMPAT_PATTERNS, [0, 1, 9, 8, 10, 2, 3, 4, 5, 6, 7]);
        let mut layout = ActivityLayout::default();
        // Showing a bar alone stays version 4 content, as before.
        layout.gantt.bars.entry(BarKind::Baseline).or_default().show = Some(true);
        assert!(layout.uses_version_4() && !layout.uses_version_5());
        assert_eq!(layout.migrated().version, GANTT_VERSION);
        // The milestone's diamond reads as the standard start endpoint 4 with no bar between.
        let m = layout.gantt.resolved(BarKind::Milestone);
        assert_eq!((m.middle_shape, m.start.as_ref().map(|e| e.shape)), (0, Some(4)));
        assert!(!layout.gantt.styled(BarKind::Milestone));
        let r = layout.gantt.resolved(BarKind::Planned);
        assert_eq!((r.middle_shape, r.pattern, r.start, r.end, r.name.as_str()), (1, 0, None, None, "Remaining Work"));
        let set = layout.gantt.bars.entry(BarKind::WbsSummary).or_default();
        set.middle_shape = Some(2);
        set.start = Some(BarEnd { shape: 2, ..Default::default() });
        set.end = Some(BarEnd { shape: 2, color: Some("#000000".into()), pattern: 4 });
        set.name = Some("Summary".into());
        assert!(layout.uses_version_5());
        assert!(layout.gantt.styled(BarKind::WbsSummary));
        layout.gantt.validate().unwrap();
        let back: ActivityLayout = serde_json::from_str(&serde_json::to_string(&layout.migrated()).unwrap()).unwrap();
        assert_eq!(back.gantt, layout.gantt);
        // Codes outside the standard lists are refused.
        layout.gantt.bars.get_mut(&BarKind::WbsSummary).unwrap().end.as_mut().unwrap().shape = 8;
        assert!(layout.gantt.validate().unwrap_err().contains("endpoint shapes"));
        layout.gantt.bars.get_mut(&BarKind::WbsSummary).unwrap().end = None;
        layout.gantt.bars.get_mut(&BarKind::WbsSummary).unwrap().pattern = Some(11);
        assert!(layout.gantt.validate().unwrap_err().contains("patterns"));
        // The Bars list: every bar in SAM's painting order until the layout keeps its own; a deleted bar is not drawn.
        let mut g = GanttSettings::default();
        assert_eq!(g.bar_list(), DEFAULT_BAR_ORDER.to_vec());
        assert!(g.paint_rank(BarKind::Baseline) < g.paint_rank(BarKind::Planned));
        g.order = DEFAULT_BAR_ORDER.iter().copied().filter(|k| *k != BarKind::Critical).collect();
        assert!(!g.listed(BarKind::Critical) && !g.drawn(BarKind::Critical) && g.drawn(BarKind::Planned));
        assert!(g.uses_attachments());
        g.order.push(BarKind::Planned);
        assert!(g.validate().unwrap_err().contains("listed twice"));
    }

    #[test]
    fn table_font_face_style_and_colours_round_trip_as_version_5() {
        let mut layout = ActivityLayout::default();
        layout.table.font_face = Some("Arial".into());
        layout.table.font_bold = true;
        layout.table.font_color = Some("#B84237".into());
        layout.table.back_color = Some("#FFFFE0".into());
        assert!(layout.uses_version_5() && layout.table.has_font_look());
        let layout = layout.migrated();
        layout.validate().unwrap();
        let back: ActivityLayout = serde_json::from_str(&serde_json::to_string(&layout).unwrap()).unwrap();
        assert_eq!(back, layout);
        let mut bad = layout.clone();
        bad.table.back_color = Some("yellow".into());
        assert!(bad.validate().unwrap_err().contains("row colour"));
        bad.table.back_color = None;
        bad.table.font_face = Some(" Arial".into());
        assert!(bad.validate().unwrap_err().contains("font name"));
    }
}
/// Most text and curtain attachments one Gantt chart holds, and the longest attachment text.
pub const MAX_GANTT_ATTACHMENTS: usize = 32;
pub const MAX_ATTACHMENT_TEXT_CHARS: usize = 120;
/// A note drawn on the Gantt chart. It sits at the start of `date`, on the row of `activity`
/// (omitted: the chart's first row). Presentation only.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TextAttachment {
    pub text: String,
    /// YYYY-MM-DD
    pub date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<String>,
    /// #RRGGBB; omitted: the chart's ink colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default = "attachment_shown", skip_serializing_if = "is_shown")]
    pub visible: bool,
}
fn attachment_shown() -> bool {
    true
}
fn is_shown(v: &bool) -> bool {
    *v
}
impl Default for TextAttachment {
    fn default() -> Self {
        Self { text: String::new(), date: String::new(), activity: None, color: None, visible: true }
    }
}
impl TextAttachment {
    pub fn validate(&self, n: usize) -> Result<(), String> {
        let chars = self.text.chars().count();
        if chars == 0 || chars > MAX_ATTACHMENT_TEXT_CHARS || self.text.chars().any(char::is_control) || self.text.trim() != self.text {
            return Err(format!("Text attachment {n} needs 1 to {MAX_ATTACHMENT_TEXT_CHARS} characters without outer spaces or control characters."));
        }
        if parse_day(&self.date).is_none() {
            return Err(format!("Text attachment {n}: the date must be written YYYY-MM-DD and be a real date ({:?} is not).", self.date));
        }
        if let Some(id) = &self.activity
            && (id.is_empty() || id.len() > 40 || id.chars().any(char::is_control))
        {
            return Err(format!("Text attachment {n}: the activity ID is not valid."));
        }
        if let Some(c) = &self.color
            && !is_hex_color(c)
        {
            return Err(format!("Text attachment {n}: the color must be written #RRGGBB ({c:?} is not)."));
        }
        Ok(())
    }
}
impl GanttSettings {
    /// True when the chart carries text or curtain attachments (version 5 content).
    pub fn uses_attachments(&self) -> bool {
        !self.texts.is_empty()
            || !self.curtains.is_empty()
            || !self.options.is_default()
            || self.timescale.uses_version_5()
            || !self.order.is_empty()
            || self.bars.values().any(BarSetting::uses_version_5)
    }
    /// The layout's bars in the standard Bars list order, deleted ones left out.
    pub fn bar_list(&self) -> Vec<BarKind> {
        if self.order.is_empty() { DEFAULT_BAR_ORDER.to_vec() } else { self.order.clone() }
    }
    /// Whether the layout still has this bar (the standard Delete removes a bar from the list).
    pub fn listed(&self, kind: BarKind) -> bool {
        self.order.is_empty() || self.order.contains(&kind)
    }
    /// Shown and listed: the bar is drawn.
    pub fn drawn(&self, kind: BarKind) -> bool {
        self.listed(kind) && self.resolved(kind).show
    }
    /// Where the bar paints in the list (earlier paints first).
    pub fn paint_rank(&self, kind: BarKind) -> usize {
        self.bar_list().iter().position(|k| *k == kind).unwrap_or(usize::MAX)
    }
    /// The factor on the chart's span in days (above 1 shows more days) from the saved zoom.
    pub fn zoom_factor(&self) -> f32 {
        self.zoom_percent.map_or(1., |p| 100. / f32::from(p.clamp(MIN_GANTT_ZOOM_PERCENT, MAX_GANTT_ZOOM_PERCENT)))
    }
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    /// The bar's settings with the defaults (the drawing of the earlier builds) filled in.
    pub fn resolved(&self, kind: BarKind) -> ResolvedBar {
        let (show, color, row) = match kind {
            BarKind::Planned => (true, "#468968", BarRow::Middle),
            BarKind::Actual => (true, "#3073B8", BarRow::Middle),
            BarKind::Critical => (true, "#B84237", BarRow::Middle),
            BarKind::Milestone => (true, "#223746", BarRow::Middle),
            BarKind::WbsSummary => (true, "#223746", BarRow::Middle),
            BarKind::Baseline => (false, "#8A8F98", BarRow::Bottom),
            BarKind::Early => (false, "#7FB89A", BarRow::Top),
            BarKind::Late => (false, "#D2A24C", BarRow::Top),
            BarKind::SecondaryBaseline => (false, "#9A86B0", BarRow::Bottom),
            BarKind::TertiaryBaseline => (false, "#B0907A", BarRow::Bottom),
            BarKind::LevelOfEffort => (true, "#468968", BarRow::Middle),
            BarKind::TotalFloat => (false, "#C9A227", BarRow::Bottom),
            BarKind::Extra1 => (true, "#7A5C9E", BarRow::Middle),
            BarKind::Extra2 => (true, "#2E8B9A", BarRow::Middle),
            BarKind::Extra3 => (true, "#B5651D", BarRow::Middle),
            BarKind::Extra4 => (true, "#6B8E23", BarRow::Middle),
        };
        let set = self.bars.get(&kind).cloned().unwrap_or_default();
        let shape = set.shape.unwrap_or(if kind == BarKind::Milestone { BarShape::Diamond } else { BarShape::Bar });
        // The earlier single shape reads in the standard terms: a marker is a start endpoint with no bar between.
        let marker = shape != BarShape::Bar;
        ResolvedBar {
            show: set.show.unwrap_or(show),
            color: set.color.unwrap_or_else(|| color.to_owned()),
            row: set.row.unwrap_or(row),
            label: set.label.unwrap_or(match kind {
                BarKind::Planned | BarKind::Actual | BarKind::Critical | BarKind::Milestone | BarKind::LevelOfEffort => BarLabel::Name,
                _ => BarLabel::None,
            }),
            label_side: set.label_side.unwrap_or(LabelSide::Right),
            shape,
            filter: set.filter.unwrap_or_default(),
            // "Critical Remaining Work"); kinds the standard behaviour has no built-in bar for keep SAM's label.
            name: set.name.unwrap_or_else(|| kind.compat_name().unwrap_or(kind.label()).to_owned()),
            middle_shape: set.middle_shape.unwrap_or(if marker { 0 } else { 1 }),
            pattern: set.pattern.unwrap_or(0),
            start: set.start.or_else(|| marker.then(|| BarEnd { shape: shape.compat_end_code(), ..Default::default() })),
            end: set.end,
            notebook: set.notebook,
            extra_labels: set.extra_labels,
            // The standard Classic layouts: only the Summary bar shows on the grouping bands (summary|Y), and Critical
            // Remaining Work stays on a collapsed band (show_collapsed|Y); 22.12 seed = 25.12 export.
            group_band: set.group_band.unwrap_or(kind == BarKind::WbsSummary),
            when_collapsed: set.when_collapsed.unwrap_or(kind == BarKind::Critical),
            neck_calendar: set.neck_calendar.unwrap_or(false),
            neck_activity: set.neck_activity.unwrap_or(false),
        }
    }
    /// True when the layout sets any of the standard Bar Style parts for the bar (the chart then draws them; otherwise the
    /// bar is drawn as the earlier builds drew it).
    pub fn styled(&self, kind: BarKind) -> bool {
        self.bars.get(&kind).is_some_and(|s| s.middle_shape.is_some() || s.pattern.is_some() || s.start.is_some() || s.end.is_some())
    }
    pub fn validate(&self) -> Result<(), String> {
        for (kind, set) in &self.bars {
            if let Some(c) = &set.color {
                if !is_hex_color(c) {
                    return Err(format!("The {} bar color must be written #RRGGBB, for example #3073B8 ({c:?} is not).", kind.label()));
                }
            }
            if let Some(name) = &set.name {
                let n = name.chars().count();
                if n == 0 || n > MAX_BAR_NAME_CHARS || name.trim() != name || name.chars().any(char::is_control) {
                    return Err(format!("The {} bar's name must be 1 to {MAX_BAR_NAME_CHARS} characters without outer spaces or control characters.", kind.label()));
                }
            }
            if let Some(s) = set.middle_shape
                && !COMPAT_BAR_SHAPES.contains(&s)
            {
                return Err(format!("The {} bar's shape {s} is not one of the bar shapes (0 to 6).", kind.label()));
            }
            if let Some(p) = set.pattern
                && !COMPAT_PATTERNS.contains(&p)
            {
                return Err(format!("The {} bar's pattern {p} is not one of the patterns (0 to 10).", kind.label()));
            }
            for (side, end) in [("start", &set.start), ("finish", &set.end)] {
                let Some(end) = end else { continue };
                if !COMPAT_END_SHAPES.contains(&end.shape) {
                    return Err(format!("The {} bar's {side} shape {} is not one of the endpoint shapes.", kind.label(), end.shape));
                }
                if !COMPAT_PATTERNS.contains(&end.pattern) {
                    return Err(format!("The {} bar's {side} pattern {} is not one of the patterns (0 to 10).", kind.label(), end.pattern));
                }
                if let Some(c) = &end.color
                    && !is_hex_color(c)
                {
                    return Err(format!("The {} bar's {side} colour must be written #RRGGBB ({c:?} is not).", kind.label()));
                }
            }
            if set.extra_labels.len() > MAX_EXTRA_LABELS || set.extra_labels.iter().any(|e| e.field == BarLabel::None) {
                return Err(format!("The {} bar may carry at most {MAX_EXTRA_LABELS} more labels, each naming a field.", kind.label()));
            }
            if let Some(topic) = &set.notebook {
                check_face(topic, &format!("{} bar's notebook topic", kind.label())).map_err(|_| format!("The {} bar's notebook topic must be named (1 to {MAX_FONT_FACE_CHARS} characters).", kind.label()))?;
            }
        }
        let distinct: BTreeSet<_> = self.order.iter().collect();
        if distinct.len() != self.order.len() {
            return Err("A bar is listed twice in the layout's Bars list.".into());
        }
        if let Some(p) = self.zoom_percent {
            if !(MIN_GANTT_ZOOM_PERCENT..=MAX_GANTT_ZOOM_PERCENT).contains(&p) {
                return Err(format!("The saved Gantt zoom must be {MIN_GANTT_ZOOM_PERCENT} to {MAX_GANTT_ZOOM_PERCENT} percent ({p} is not)."));
            }
        }
        if let Some(b) = &self.spotlight {
            b.validate("progress spotlight")?;
        }
        if let Some(b) = &self.curtain {
            b.validate("curtain")?;
        }
        if self.texts.len() > MAX_GANTT_ATTACHMENTS || self.curtains.len() > MAX_GANTT_ATTACHMENTS {
            return Err(format!("A Gantt chart holds at most {MAX_GANTT_ATTACHMENTS} text and {MAX_GANTT_ATTACHMENTS} curtain attachments."));
        }
        for (i, text) in self.texts.iter().enumerate() {
            text.validate(i + 1)?;
        }
        for (i, curtain) in self.curtains.iter().enumerate() {
            curtain.dates.validate(&format!("curtain attachment {}", i + 1))?;
            if !is_hex_color(&curtain.color) {
                return Err(format!("Curtain attachment {}: the color must be written #RRGGBB.", i + 1));
            }
        }
        self.options.validate()?;
        self.timescale.validate()
    }
}

// ---- Table look (saved with the layout, version 5) ------------------------------------------
// UI-04: SAM's Edit Column (title and alignment) and Table Font and Row (row height and font
// size) choices, from help, to be confirmed by the interface
// inventory. Presentation only; nothing here changes project data.

pub const MAX_COLUMN_TITLE_CHARS: usize = 64;
/// Table row height in screen points: the earlier fixed height and the bounds a layout may ask for.
pub const DEFAULT_ROW_HEIGHT: u8 = 28;
pub const MIN_ROW_HEIGHT: u8 = 20;
pub const MAX_ROW_HEIGHT: u8 = 80;
/// Table text size in points.
pub const MIN_TABLE_FONT: u8 = 8;
pub const MAX_TABLE_FONT: u8 = 24;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ColumnAlign {
    #[default]
    Left,
    Center,
    Right,
}
impl ColumnAlign {
    pub const ALL: [ColumnAlign; 3] = [Self::Left, Self::Center, Self::Right];
    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Center => "Centre",
            Self::Right => "Right",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TableLook {
    /// A heading per column that replaces the catalog label.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub titles: BTreeMap<ActivityColumn, String>,
    /// How a column's cells line up; omitted: left.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub align: BTreeMap<ActivityColumn, ColumnAlign>,
    /// Row height in screen points; omitted: DEFAULT_ROW_HEIGHT.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_height: Option<u8>,
    /// Table text size in points; omitted: the application's body text size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<u8>,
    /// The standard Table Font and Row > Font: the face (omitted: SAM's own), Font style bold and italic, and the text colour
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_face: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub font_bold: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub font_italic: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_color: Option<String>,
    /// The standard Table Font and Row > Color: the rows' background (#RRGGBB; omitted: SAM's own row colours).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back_color: Option<String>,
    /// The standard Table Font and Row > Show Icons.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub show_icons: bool,
    /// The standard Optimize height by row content (a row grows to its content); with `max_lines` it is the standard Do not exceed.
    /// Off together with `row_height` None is Keep Current Row Heights.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub optimize_rows: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_lines: Option<u8>,
    /// The table as Microsoft Project shows it (29 Dec 2026; version 5): summaries are bold white rows of the outline with their own
    /// numbers and their names in the Name column, durations say their unit ("20 days"), dates their weekday, and thin lines part the
    /// columns.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub task_list: bool,
}
/// The most lines Table Font and Row's Do not exceed allows.
pub const MAX_ROW_LINES: u8 = 20;
impl TableLook {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    /// True when a font face, style or colour is set.
    pub fn has_font_look(&self) -> bool {
        self.font_face.is_some() || self.font_bold || self.font_italic || self.font_color.is_some() || self.back_color.is_some()
    }
    pub fn row_height_points(&self) -> f32 {
        f32::from(self.row_height.unwrap_or(DEFAULT_ROW_HEIGHT))
    }
    /// The column's alignment: the layout's own (Edit Column), else the standard: numbers (durations, floats, ETC, weights,
    /// Original and Remaining Duration, Schedule % Complete and the costs print right-aligned).
    pub fn align_of(&self, column: ActivityColumn) -> ColumnAlign {
        self.align.get(&column).copied().unwrap_or_else(|| column.compat_align())
    }
    /// Checked against the columns the layout shows: a title or alignment needs its column.
    pub fn validate(&self, columns: &[ActivityColumn]) -> Result<(), String> {
        for (column, title) in &self.titles {
            if !columns.contains(column) {
                return Err(format!("{} has a title but is not a column of this layout.", column.label()));
            }
            let chars = title.chars().count();
            if chars == 0 || chars > MAX_COLUMN_TITLE_CHARS || title.trim() != title || title.chars().any(char::is_control) {
                return Err(format!(
                    "The title of {} must be 1 to {MAX_COLUMN_TITLE_CHARS} characters without outer spaces or control characters.",
                    column.label()
));
            }
        }
        if let Some(column) = self.align.keys().find(|c| !columns.contains(c)) {
            return Err(format!("{} has an alignment but is not a column of this layout.", column.label()));
        }
        if let Some(h) = self.row_height
            && !(MIN_ROW_HEIGHT..=MAX_ROW_HEIGHT).contains(&h)
        {
            return Err(format!("The row height must be {MIN_ROW_HEIGHT} to {MAX_ROW_HEIGHT} points ({h} is not)."));
        }
        if self.optimize_rows && self.row_height.is_some() {
            return Err("Optimize height by row content and a chosen row height cannot both be set.".into());
        }
        if let Some(n) = self.max_lines
            && (!self.optimize_rows || !(1..=MAX_ROW_LINES).contains(&n))
        {
            return Err(format!("Do not exceed needs Optimize height by row content and 1 to {MAX_ROW_LINES} lines ({n} is not)."));
        }
        if let Some(f) = self.font_size
            && !(MIN_TABLE_FONT..=MAX_TABLE_FONT).contains(&f)
        {
            return Err(format!("The table font size must be {MIN_TABLE_FONT} to {MAX_TABLE_FONT} points ({f} is not)."));
        }
        if let Some(face) = &self.font_face {
            check_face(face, "table")?;
        }
        for (what, c) in [("table font colour", &self.font_color), ("table row colour", &self.back_color)] {
            if let Some(c) = c
                && !is_hex_color(c)
            {
                return Err(format!("The {what} must be written #RRGGBB ({c:?} is not)."));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod timescale_token_tests {
    use super::*;
    use chrono::NaiveDate;
    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }
    #[test]
    fn relative_timescale_dates_resolve_as_compat_names_them() {
        let anchors = TimescaleAnchors {
            project_start: Some(day(2026, 11, 2)),
            project_finish: Some(day(2027, 3, 31)),
            data_date: Some(day(2026, 11, 16)),
            today: day(2026, 11, 21),
            week_start: chrono::Weekday::Sun,
        };
        assert_eq!(timescale_day("PS", false, &anchors), Some(day(2026, 11, 2)));
        assert_eq!(timescale_day("PF", true, &anchors), Some(day(2027, 3, 31)));
        assert_eq!(timescale_day("DD", false, &anchors), Some(day(2026, 11, 16)));
        assert_eq!(timescale_day("CD", true, &anchors), Some(day(2026, 11, 21)));
        assert_eq!(timescale_day("CW", false, &anchors), Some(day(2026, 11, 15)), "Sunday before Saturday the 21st");
        assert_eq!(timescale_day("CW", true, &anchors), Some(day(2026, 11, 21)));
        let monday = TimescaleAnchors { week_start: chrono::Weekday::Mon, ..anchors };
        assert_eq!(timescale_day("CW", false, &monday), Some(day(2026, 11, 16)));
        assert_eq!(timescale_day("CM", false, &anchors), Some(day(2026, 11, 1)));
        assert_eq!(timescale_day("CM", true, &anchors), Some(day(2026, 11, 30)));
        assert_eq!(timescale_day("CM", true, &TimescaleAnchors { today: day(2026, 12, 9), ..anchors }), Some(day(2026, 12, 31)));
        assert_eq!(timescale_day("2026-12-01", false, &anchors), Some(day(2026, 12, 1)));
        assert_eq!(timescale_day("ps", false, &anchors), None, "The standard behaviour writes the tokens in capitals");
        let scale = Timescale { start: Some("DD".into()), finish: Some("CM".into()), ..Default::default() };
        assert!(scale.validate().is_ok());
        assert_eq!(scale.start_date(), None, "a relative start has no written date");
        assert_eq!((scale.start_with(&anchors), scale.finish_with(&anchors)), (Some(day(2026, 11, 16)), Some(day(2026, 11, 30))));
        assert!(Timescale { start: Some("XX".into()), ..Default::default() }.validate().unwrap_err().contains("PS, PF, DD, CD, CW or CM"));
    }

    /// The 25.12 release's Ordinal Start and Ordinal Date Interval: PS and Month when omitted, kept as version 5,
    /// validated like Timescale Start, round-tripped through JSON.
    #[test]
    fn ordinal_start_and_interval_default_to_ps_and_month() {
        let day = |y, m, d| chrono::NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let anchors = TimescaleAnchors {
            project_start: Some(day(2027, 1, 18)),
            project_finish: Some(day(2027, 6, 30)),
            data_date: Some(day(2027, 2, 1)),
            today: day(2026, 11, 23),
            week_start: chrono::Weekday::Sun,
        };
        let scale = Timescale { ordinal: true, ..Default::default() };
        assert_eq!(scale.ordinal_interval(), OrdinalInterval::Month);
        assert_eq!(scale.ordinal_start_with(&anchors), Some(day(2027, 1, 18)), "PS");
        let set = Timescale { ordinal: true, ordinal_start: Some("DD".into()), ordinal_interval: Some(OrdinalInterval::Week), ..Default::default() };
        assert!(set.validate().is_ok() && set.uses_version_5());
        assert_eq!(set.ordinal_start_with(&anchors), Some(day(2027, 2, 1)));
        let text = serde_json::to_string(&set).unwrap();
        assert!(text.contains("\"ordinal_start\":\"DD\"") && text.contains("\"ordinal_interval\":\"week\""), "{text}");
        assert_eq!(serde_json::from_str::<Timescale>(&text).unwrap(), set);
        let bad = Timescale { ordinal_start: Some("soon".into()), ..Default::default() };
        assert!(bad.validate().unwrap_err().contains("Ordinal Start"));
        assert_eq!(OrdinalInterval::ALL.map(OrdinalInterval::label), ["Day", "Week", "Month", "Quarter", "Year"]);
    }
}

#[cfg(test)]
mod table_look_tests {
    use super::*;
    #[test]
    fn titles_alignment_row_height_and_font_round_trip_as_version_5() {
        let mut layout = ActivityLayout::default();
        assert!(!layout.uses_version_5());
        layout.table.titles.insert(ActivityColumn::Name, "Task".into());
        layout.table.align.insert(ActivityColumn::OriginalDurationHours, ColumnAlign::Right);
        layout.table.row_height = Some(40);
        layout.table.font_size = Some(14);
        assert!(layout.uses_version_5());
        let layout = layout.migrated();
        assert_eq!(layout.version, LAYOUT_VERSION);
        layout.validate().unwrap();
        assert_eq!(layout.column_title(ActivityColumn::Name), "Task");
        assert_eq!(layout.column_title(ActivityColumn::Start), "Start");
        let back: ActivityLayout = serde_json::from_str(&serde_json::to_string(&layout).unwrap()).unwrap();
        assert_eq!(back, layout);
        // A layout that says version 4 cannot carry them.
        let mut json = serde_json::to_value(&layout).unwrap();
        json["version"] = 4.into();
        assert!(serde_json::from_value::<ActivityLayout>(json).unwrap_err().to_string().contains("column titles"));
    }
    #[test]
    fn table_look_refusals() {
        let mut layout = ActivityLayout::default();
        layout.table.titles.insert(ActivityColumn::Status, "State".into());
        assert!(layout.migrated().validate().unwrap_err().contains("not a column"));
        layout.table.titles.clear();
        layout.table.titles.insert(ActivityColumn::Name, " padded".into());
        assert!(layout.migrated().validate().is_err());
        layout.table.titles.clear();
        layout.table.row_height = Some(10);
        assert!(layout.migrated().validate().unwrap_err().contains("row height"));
        layout.table.row_height = None;
        layout.table.font_size = Some(40);
        assert!(layout.migrated().validate().unwrap_err().contains("font size"));
        layout.table.font_size = None;
        layout.table.align.insert(ActivityColumn::Status, ColumnAlign::Center);
        assert!(layout.migrated().validate().unwrap_err().contains("alignment"));
        layout.columns.push(ActivityColumn::Status);
        layout.migrated().validate().unwrap();
        layout.forget_column(ActivityColumn::Status);
        assert!(layout.table.is_default());
    }
    #[test]
    fn gantt_text_and_curtain_attachments_validate_and_need_version_5() {
        let mut layout = ActivityLayout::default();
        layout.gantt.texts.push(TextAttachment { text: "Shutdown".into(), date: "2026-12-24".into(), activity: Some("A100".into()), ..Default::default() });
        layout.gantt.curtains.push(VisualizerCurtain {
            dates: DateBand { from: "2026-12-24".into(), to: Some("2027-01-02".into()) },
..Default::default()
        });
        assert!(layout.uses_version_5());
        let layout = layout.migrated();
        assert_eq!(layout.version, LAYOUT_VERSION);
        layout.validate().unwrap();
        let back: ActivityLayout = serde_json::from_str(&serde_json::to_string(&layout).unwrap()).unwrap();
        assert_eq!(back, layout);
        let mut bad = layout.clone();
        bad.gantt.texts[0].date = "24-Dec".into();
        assert!(bad.validate().unwrap_err().contains("Text attachment 1"));
        let mut bad = layout.clone();
        bad.gantt.texts[0].text = String::new();
        assert!(bad.validate().is_err());
        let mut bad = layout.clone();
        bad.gantt.curtains[0].color = "red".into();
        assert!(bad.validate().unwrap_err().contains("Curtain attachment 1"));
        let mut bad = layout;
        bad.gantt.curtains[0].dates.to = Some("2026-01-01".into());
        assert!(bad.validate().is_err());
    }
}

// ---- Activity Network view (saved with the layout, version 5) -------------------------------

/// A value an Activity Network box can show.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum NetworkField {
    Id,
    Name,
    Duration,
    Start,
    Finish,
    TotalFloat,
    EstimateTimeToComplete,
    EtcLaborUnits,
}
impl NetworkField {
    pub const ALL: [NetworkField; 8] = [Self::Id, Self::Name, Self::Duration, Self::Start, Self::Finish, Self::TotalFloat, Self::EstimateTimeToComplete, Self::EtcLaborUnits];
    pub fn label(self) -> &'static str {
        match self {
            Self::Id => "Activity ID",
            Self::Name => "Activity Name",
            Self::Duration => "Duration",
            Self::Start => "Start",
            Self::Finish => "Finish",
            Self::TotalFloat => "Total Float",
            Self::EstimateTimeToComplete => "Estimate Time to Complete",
            Self::EtcLaborUnits => "ETC Labor Units",
        }
    }
}
/// The gap between boxes.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NetworkSpacing {
    Compact,
    #[default]
    Normal,
    Wide,
}
impl NetworkSpacing {
    pub const ALL: [NetworkSpacing; 3] = [Self::Compact, Self::Normal, Self::Wide];
    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Normal => "Normal",
            Self::Wide => "Wide",
        }
    }
    /// Horizontal and vertical gap, in screen points.
    pub fn gaps(self) -> (f32, f32) {
        match self {
            Self::Compact => (28., 10.),
            Self::Normal => (48., 18.),
            Self::Wide => (80., 30.),
        }
    }
}
/// Most fields one box shows: every field in `NetworkField::ALL` (raised from 6 when N12 added the two ETC
pub const MAX_NETWORK_FIELDS: usize = NetworkField::ALL.len();
/// What the Activity Network boxes show when the layout names none.
pub const DEFAULT_NETWORK_FIELDS: [NetworkField; 4] = [NetworkField::Id, NetworkField::Name, NetworkField::Start, NetworkField::Finish];
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct NetworkSettings {
    /// The box fields, top to bottom; empty shows the default four.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<NetworkField>,
    #[serde(default, skip_serializing_if = "is_normal_spacing")]
    pub spacing: NetworkSpacing,
    /// Show each link's type and lag on its line.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub link_labels: bool,
}
fn is_normal_spacing(s: &NetworkSpacing) -> bool {
    *s == NetworkSpacing::Normal
}
impl NetworkSettings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    /// The fields to draw, with the default four when none are chosen.
    pub fn shown_fields(&self) -> Vec<NetworkField> {
        if self.fields.is_empty() { DEFAULT_NETWORK_FIELDS.to_vec() } else { self.fields.clone() }
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.fields.len() > MAX_NETWORK_FIELDS {
            return Err(format!("An Activity Network box shows at most {MAX_NETWORK_FIELDS} fields."));
        }
        let distinct: BTreeSet<_> = self.fields.iter().collect();
        if distinct.len() != self.fields.len() {
            return Err("Activity Network box fields must be listed once each.".into());
        }
        Ok(())
    }
}

// ---- Visualizer (saved with the layout, version 5) -------------------------------------------

/// The order of bars inside one Visualizer swimlane.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VisualizerSort {
    /// The order the layout lists the activities.
    #[default]
    Layout,
    Start,
    Finish,
    Id,
    Name,
}
impl VisualizerSort {
    pub const ALL: [VisualizerSort; 5] = [Self::Layout, Self::Start, Self::Finish, Self::Id, Self::Name];
    pub fn label(self) -> &'static str {
        match self {
            Self::Layout => "Layout order",
            Self::Start => "Start",
            Self::Finish => "Finish",
            Self::Id => "Activity ID",
            Self::Name => "Activity Name",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VisualizerLaneBy {
    /// The layout's group headings, at `lane_level`.
    #[default]
    Groups,
    Criticality,
    Kind,
}
impl VisualizerLaneBy {
    pub const ALL: [VisualizerLaneBy; 3] = [Self::Groups, Self::Criticality, Self::Kind];
    pub fn label(self) -> &'static str {
        match self {
            Self::Groups => "Group headings",
            Self::Criticality => "Critical or not",
            Self::Kind => "Tasks or milestones",
        }
    }
}
/// How tall a bar track is.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VisualizerRowSize {
    Compact,
    #[default]
    Normal,
    Tall,
}
impl VisualizerRowSize {
    pub const ALL: [VisualizerRowSize; 3] = [Self::Compact, Self::Normal, Self::Tall];
    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Normal => "Normal",
            Self::Tall => "Tall",
        }
    }
    /// Height of one bar track, in screen points.
    pub fn track_height(self) -> f32 {
        match self {
            Self::Compact => 16.,
            Self::Normal => 24.,
            Self::Tall => 34.,
        }
    }
}
/// Deepest swimlane level a layout may ask for.
pub const MAX_VISUALIZER_LANE_LEVEL: u8 = 8;
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CurtainFill {
    #[default]
    Solid,
    Stripes,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct VisualizerCurtain {
    pub dates: DateBand,
    pub color: String,
    pub fill: CurtainFill,
    pub visible: bool,
}

impl Default for VisualizerCurtain {
    fn default() -> Self {
        Self { dates: DateBand::default(), color: "#DCBB8F".into(), fill: CurtainFill::Solid, visible: true }
    }
}

pub const MAX_VISUALIZER_CURTAINS: usize = 32;

/// The Visualizer view: the layout's group headings become swimlanes, and the layout's Gantt bar
/// colours and timescale draw the chart. Presentation only; nothing here changes a schedule.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct VisualizerSettings {
    /// Which group heading level is a swimlane, counted from the outermost heading (1 is the
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane_level: Option<u8>,
    #[serde(default, skip_serializing_if = "is_group_lanes")]
    pub lane_by: VisualizerLaneBy,
    #[serde(default, skip_serializing_if = "is_layout_sort")]
    pub sort: VisualizerSort,
    /// Show only critical activities.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub critical_only: bool,
    /// Leave milestones out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_milestones: bool,
    /// What a bar's label says. Omitted: the activity name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labels: Option<BarLabel>,
    #[serde(default, skip_serializing_if = "is_normal_row_size")]
    pub row_size: VisualizerRowSize,
    /// Do not draw relationship lines between bars.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_links: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_lane_summary: bool,
    /// Gantt gives each activity its own row. Older layouts open as timescaled logic diagrams.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gantt_view: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub curtains: Vec<VisualizerCurtain>,
}
fn is_group_lanes(s: &VisualizerLaneBy) -> bool {
    *s == VisualizerLaneBy::Groups
}
fn is_layout_sort(s: &VisualizerSort) -> bool {
    *s == VisualizerSort::Layout
}
fn is_normal_row_size(s: &VisualizerRowSize) -> bool {
    *s == VisualizerRowSize::Normal
}
impl VisualizerSettings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    /// The bar label to draw: the name unless the layout chose another.
    pub fn label(&self) -> BarLabel {
        self.labels.unwrap_or(BarLabel::Name)
    }
    pub fn show_lane_summary(&self) -> bool {
        !self.gantt_view && !self.hide_lane_summary
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.curtains.len() > MAX_VISUALIZER_CURTAINS {
            return Err(format!("A Visualizer layout supports up to {MAX_VISUALIZER_CURTAINS} curtains."));
        }
        for curtain in &self.curtains {
            curtain.dates.validate("curtain")?;
            if !is_hex_color(&curtain.color) {
                return Err("Enter the curtain color as #RRGGBB.".into());
            }
        }
        match self.lane_level {
            Some(n) if n > MAX_VISUALIZER_LANE_LEVEL => Err(format!(
                "A Visualizer swimlane level is 0 (one lane) to {MAX_VISUALIZER_LANE_LEVEL}; {n} is more than the layout can group by."
)),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod gantt_bars_2_tests {
    use super::*;
    #[test]
    fn added_bars_and_collapsed_bar_options_round_trip() {
        // r8 look: Bars > Add beyond the twelve, each on a timescale of its own; Collapsed Bars tab choices.
        let mut layout = ActivityLayout::default();
        let mut order = DEFAULT_BAR_ORDER.to_vec();
        order.push(BarKind::Extra1);
        layout.gantt.order = order;
        layout.gantt.bars.insert(BarKind::Extra1, BarSetting { timescale: Some(BarKind::Early), ..Default::default() });
        layout.gantt.options.collapse_to = CollapseTo::IndividualBars;
        layout.version = 5;
        let text = serde_json::to_string(&layout).unwrap();
        let back: ActivityLayout = serde_json::from_str(&text).unwrap();
        assert!(back.gantt.drawn(BarKind::Extra1) && BarKind::Extra1.is_extra());
        assert_eq!(back.gantt.bars[&BarKind::Extra1].timescale, Some(BarKind::Early));
        assert_eq!(back.gantt.options.collapse_to, CollapseTo::IndividualBars);
        assert!(layout.uses_version_5(), "a timescale on an added bar is version 5 content");
        assert_eq!(BarChartOptions::default().collapse_to, CollapseTo::GroupingBands, "The standard behaviour opens on Collapse to grouping bands");
    }

    #[test]
    fn new_bar_settings_round_trip_default_cleanly_and_validate() {
        let json = r##"{"bars":{"early":{"show":true,"shape":"triangle_up","filter":"critical"},"secondary_baseline":{"show":true}},
            "spotlight":{"from":"2026-11-01"},"curtain":{"from":"2026-11-01","to":"2026-11-30"},"zoom_percent":200}"##;
        let g: GanttSettings = serde_json::from_str(json).unwrap();
        g.validate().unwrap();
        assert_eq!(g.resolved(BarKind::Early).shape, BarShape::TriangleUp);
        assert_eq!(g.resolved(BarKind::Early).filter, BarFilter::Critical);
        assert!(g.resolved(BarKind::SecondaryBaseline).show && !g.resolved(BarKind::TertiaryBaseline).show);
        assert_eq!(g.resolved(BarKind::Milestone).shape, BarShape::Diamond);
        assert!((g.zoom_factor() - 0.5).abs() < 1e-6);
        assert_eq!(serde_json::from_str::<GanttSettings>(&serde_json::to_string(&g).unwrap()).unwrap(), g);
        assert!(GanttSettings::default().is_default() && serde_json::to_string(&GanttSettings::default()).unwrap() == "{}");
        assert!(GanttSettings { zoom_percent: Some(10), ..GanttSettings::default() }.validate().is_err());
        let bad = GanttSettings { curtain: Some(DateBand { from: "2026-12-01".into(), to: Some("2026-11-01".into()) }), ..GanttSettings::default() };
        assert!(bad.validate().is_err());
        let bad = GanttSettings { spotlight: Some(DateBand { from: "soon".into(), to: None }), ..GanttSettings::default() };
        assert!(bad.validate().is_err());
    }
    #[test]
    fn bar_filter_passes_by_progress_and_criticality() {
        assert!(BarFilter::All.passes(false, false, false));
        assert!(BarFilter::Critical.passes(true, false, false) && !BarFilter::Critical.passes(false, true, false));
        assert!(BarFilter::NotStarted.passes(false, false, false) && !BarFilter::NotStarted.passes(false, true, false));
        assert!(BarFilter::InProgress.passes(false, true, false) && !BarFilter::InProgress.passes(false, true, true));
        assert!(BarFilter::Completed.passes(false, true, true) && BarFilter::NonCritical.passes(false, false, false));
    }
}

// ---- Visualizer templates (INTERFACE-022 part 2) ---------------------------------------------

/// The format tag of a Visualizer template file.
pub const VISUALIZER_TEMPLATE_FORMAT: &str = "sam-visualizer-template-1";
/// The longest template name.
pub const MAX_VISUALIZER_TEMPLATE_NAME: usize = 80;
/// A Visualizer template: named Visualizer settings kept in a file of their own, apart from any
/// Activities layout, so they can be loaded into another layout (standalone or shared).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct VisualizerTemplate {
    pub format: String,
    pub name: String,
    #[serde(default)]
    pub settings: VisualizerSettings,
}
impl VisualizerTemplate {
    pub fn new(name: &str, settings: VisualizerSettings) -> Result<Self, String> {
        let t = Self { format: VISUALIZER_TEMPLATE_FORMAT.into(), name: name.trim().into(), settings };
        t.validate()?;
        Ok(t)
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.format != VISUALIZER_TEMPLATE_FORMAT {
            return Err(format!("This is not a SAM Visualizer template (format \"{}\", expected \"{VISUALIZER_TEMPLATE_FORMAT}\").", self.format));
        }
        if self.name.trim().is_empty() {
            return Err("A Visualizer template needs a name.".into());
        }
        if self.name.chars().count() > MAX_VISUALIZER_TEMPLATE_NAME {
            return Err(format!("A Visualizer template name is at most {MAX_VISUALIZER_TEMPLATE_NAME} characters."));
        }
        self.settings.validate()
    }
    pub fn to_json(&self) -> Result<String, String> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }
    pub fn from_json(text: &str) -> Result<Self, String> {
        let t: Self = serde_json::from_str(text).map_err(|e| format!("Not a Visualizer template: {e}"))?;
        t.validate()?;
        Ok(t)
    }
}

#[cfg(test)]
mod visualizer_part2_tests {
    use super::*;
    #[test]
    fn a_template_round_trips_and_is_checked() {
        let s = VisualizerSettings { lane_by: VisualizerLaneBy::Criticality, sort: VisualizerSort::Start, lane_level: Some(2), ..Default::default() };
        let t = VisualizerTemplate::new("  Critical lanes ", s.clone()).unwrap();
        assert_eq!(t.name, "Critical lanes");
        assert_eq!(VisualizerTemplate::from_json(&t.to_json().unwrap()).unwrap(), t);
        assert!(VisualizerTemplate::new("", s.clone()).is_err());
        assert!(VisualizerTemplate::new(&"x".repeat(81), s.clone()).is_err());
        assert!(VisualizerTemplate::new("T", VisualizerSettings { lane_level: Some(9), ..s }).is_err());
        assert!(VisualizerTemplate::from_json(r#"{"format":"other","name":"T"}"#).unwrap_err().contains("not a SAM Visualizer template"));
        assert!(VisualizerTemplate::from_json("{").is_err());
        assert!(VisualizerTemplate::from_json(r#"{"format":"sam-visualizer-template-1","name":"T","settings":{"nope":1}}"#).is_err());
    }
    #[test]
    fn lane_by_is_not_written_by_default_and_round_trips() {
        assert_eq!(serde_json::to_string(&VisualizerSettings::default()).unwrap(), "{}");
        let v: VisualizerSettings = serde_json::from_str(r#"{"lane_by":"kind"}"#).unwrap();
        assert_eq!(v.lane_by, VisualizerLaneBy::Kind);
        assert!(!v.is_default());
    }
}

#[cfg(test)]
mod id_order_tests {
    #[test]
    fn plain_numbers_go_by_their_number_and_other_ids_by_their_text() {
        let mut ids = vec!["A1000", "10", "9", "A990", "100", "2", "010", "", "1A"];
        ids.sort_by(|a, b| super::compare_ids(a, b));
        assert_eq!(ids, ["2", "9", "010", "10", "100", "", "1A", "A1000", "A990"]);
    }
}
