//! Explicit first scheduling input profile. Unsupported values are rejected by the engine.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
pub use crate::work_time::{Hours, SignedHours};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectSnapshot {
    pub case_id: String,
    pub origin: String,
    pub project: Project,
    pub calendar: Calendar,
    /// Primary remains the default. Older files omit this collection entirely.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_calendars: Vec<Calendar>,
    pub wbs: Vec<Wbs>,
    pub activities: Vec<Activity>,
    pub relationships: Vec<Relationship>,
}
impl ProjectSnapshot {
    pub fn calendars(&self) -> impl Iterator<Item = &Calendar> {
        std::iter::once(&self.calendar).chain(&self.additional_calendars)
    }
    pub fn calendar_by_id(&self, id: &str) -> Option<&Calendar> {
        self.calendars().find(|c| c.id == id)
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub id: String,
    pub planned_start: String,
    pub data_date: String,
    /// Omitted in the original fixture means no project finish constraint.
    pub must_finish_by: Option<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Calendar {
    pub id: String,
    /// ISO weekdays, Monday=1 through Sunday=7.
    pub working_weekdays: Vec<u32>,
    pub work_intervals: Vec<[String; 2]>,
    /// Shifts for individual ISO weekdays that differ from `work_intervals`
    /// (the standard behaviour allows different shifts per weekday). Older files omit it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty", deserialize_with = "read_weekday_intervals")]
    pub weekday_intervals: BTreeMap<u32, Vec<[String; 2]>>,
    pub exceptions: Vec<Value>,
    /// Original Microsoft Project recurrence rules, alongside the scheduling overrides.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mspdi_exceptions: Vec<crate::mspdi::Exception>,
    /// Duration conversions, to the minute: The standard behaviour allows part hours such as 9.5
    /// (gen1). Whole values stay JSON integers.
    pub hours_per_day: Hours,
    pub hours_per_week: Hours,
    pub hours_per_month: Hours,
    pub hours_per_year: Hours,
    /// Global, Project or Resource (crate::calendars). Older files omit it:
    /// an unclassified calendar keeps its earlier, unrestricted use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar_type: Option<crate::calendars::CalendarType>,
    /// A Global calendar of this snapshot whose weekdays and dated exceptions
    /// this calendar inherits where it sets none of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_calendar_id: Option<String>,
    /// The standard personal resource calendar (CALENDAR.rsrc_private Y; SHIFTS-3, STRUCTURE-012): a Resource
    /// calendar kept for one resource, which no other resource may use (crate::calendars). Older files
    /// omit it: a shared calendar.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub personal: bool,
}
// Internally tagged commands buffer map keys as strings. Decode the JSON key
// explicitly so a Calendar has the same representation inside/outside a command.
fn read_weekday_intervals<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<u32, Vec<[String; 2]>>, D::Error> {
    let values = BTreeMap::<String, Vec<[String; 2]>>::deserialize(deserializer)?;
    values.into_iter().map(|(key, intervals)| {
        let day: u32 = key.parse().map_err(serde::de::Error::custom)?;
        if !(1..=7).contains(&day) || key != day.to_string() {
            return Err(serde::de::Error::custom("Weekday interval keys must be canonical ISO weekdays 1 through 7"));
        }
        Ok((day, intervals))
    }).collect()
}
/// Explicit Sam-owned format; never interpret opaque imported records by shape alone.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DatedCalendarOverride {
    pub kind: CalendarOverrideKind,
    pub date: String,
    /// Empty closes this date; otherwise replaces all weekly shifts on this date.
    pub work_intervals: Vec<[String; 2]>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum CalendarOverrideKind {
    #[serde(rename = "sam_dated_override_v1")]
    SamDatedOverrideV1,
}
impl DatedCalendarOverride {
    pub fn new(date: String, work_intervals: Vec<[String; 2]>) -> Self {
        Self {
            kind: CalendarOverrideKind::SamDatedOverrideV1,
            date,
            work_intervals,
        }
    }
    pub fn read(value: &Value) -> Result<Self, serde_json::Error> {
        serde_json::from_value(value.clone())
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Wbs {
    pub id: String,
    pub parent: Option<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Activity {
    pub id: String,
    pub wbs: String,
    #[serde(rename = "type")]
    pub activity_type: String,
    pub calendar: String,
    pub duration_hours: Hours,
    /// Original duration is separate. None preserves legacy unprogressed JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_duration_hours: Option<Hours>,
    pub status: String,
    pub duration_type: String,
    /// percent complete type: duration, physical or units (crate::percent_complete).
    pub percent_complete_type: String,
    /// Physical % Complete (TASK.phys_complete_pct), 0 to 100, entered by the planner and kept whatever the
    /// type (PCT-COMPLETE-TYPES, B34). Older files omit it: 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physical_percent_complete: Option<String>,
    /// Auto Compute Actuals (TASK.auto_compute_act_flag; AUTO-COMPUTE-ACTUALS, B09 follow-up): entering the
    /// activity's progress computes its assignments' actual and remaining units from its duration % complete,
    /// instead of the planner entering them. Older files omit it: off.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto_compute_actuals: bool,
    /// Activity Leveling Priority (TASK.priority_type; Top, High, Normal, Low, Lowest): the order Level Resources
    /// levels activities in, ahead of Activity ID. Older files omit it: Normal.
    #[serde(default, skip_serializing_if = "LevelingPriority::is_normal")]
    pub leveling_priority: LevelingPriority,
    pub actual_start: Option<String>,
    pub actual_finish: Option<String>,
    pub constraints: Vec<Value>,
    pub resources: Vec<Value>,
    pub expected_finish: Option<String>,
    /// Recorded suspend date. Scheduling uses the separate resume date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suspend_date: Option<String>,
    /// resume date of a suspended in-progress activity. Older files omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_date: Option<String>,
    /// external early start and external late finish: dates standing in for
    /// relationships to other projects, kept only when honours them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_early_start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_late_finish: Option<String>,
}
/// The standard Activity Leveling Priority: TASK.priority_type PT_Top, PT_High, PT_Normal, PT_Low, PT_Lowest. Level Resources
/// levels the activities with the lowest rank first (Top before Normal before Lowest), then by Activity ID.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum LevelingPriority {
    Top,
    High,
    #[default]
    Normal,
    Low,
    Lowest,
}
impl LevelingPriority {
    pub const ALL: [LevelingPriority; 5] = [Self::Top, Self::High, Self::Normal, Self::Low, Self::Lowest];
    pub fn is_normal(&self) -> bool {
        *self == Self::Normal
    }
    /// The XER value (TASK.priority_type).
    pub fn compat_code(self) -> &'static str {
        match self {
            Self::Top => "PT_Top",
            Self::High => "PT_High",
            Self::Normal => "PT_Normal",
            Self::Low => "PT_Low",
            Self::Lowest => "PT_Lowest",
        }
    }
    /// The value from an XER cell; blank is Normal (a file with no value), anything else unknown is None.
    pub fn from_compat_code(code: &str) -> Option<Self> {
        match code.trim() {
            "" => Some(Self::Normal),
            "PT_Top" => Some(Self::Top),
            "PT_High" => Some(Self::High),
            "PT_Normal" => Some(Self::Normal),
            "PT_Low" => Some(Self::Low),
            "PT_Lowest" => Some(Self::Lowest),
            _ => None,
        }
    }
    /// XML's LevelingPriority text and the label in the standard dropdown.
    pub fn label(self) -> &'static str {
        match self {
            Self::Top => "Top",
            Self::High => "High",
            Self::Normal => "Normal",
            Self::Low => "Low",
            Self::Lowest => "Lowest",
        }
    }
    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.label().eq_ignore_ascii_case(label.trim()))
    }
    /// The rank Level orders by: Top 0, High 1, Normal 2, Low 3, Lowest 4 (what a retained file's priority list carries).
    pub fn rank(self) -> i32 {
        match self {
            Self::Top => 0,
            Self::High => 1,
            Self::Normal => 2,
            Self::Low => 3,
            Self::Lowest => 4,
        }
    }
    /// The rank in a SAM native Level request, where every activity defaults to 0: Normal 0, Top -2... Lowest 2.
    pub fn native_rank(self) -> i32 {
        self.rank() - 2
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Relationship {
    pub predecessor: String,
    pub successor: String,
    #[serde(rename = "type")]
    pub relationship_type: String,
    pub lag_hours: SignedHours,
}
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduleSettings {
    pub origin: String,
    pub ignore_external_relationships: bool,
    pub make_open_ended_critical: bool,
    pub use_expected_finish: bool,
    pub automatic_scheduling: bool,
    pub level_during_scheduling: bool,
    pub recalculate_assignment_costs: bool,
    pub progress_mode: String,
    pub start_to_start_lag_from: String,
    pub critical_method: String,
    pub critical_threshold_hours: i32,
    pub float_end_date: String,
    pub total_float_method: String,
    pub lag_calendar: String,
    pub multiple_float_paths: bool,
    pub default_project: String,
    pub admin_use_assigned_calendar_conversions: bool,
    pub forecast_start_during_scheduling: bool,
    /// None: Sam's own bounded engine. "source_22_12": The 22.12 release scheduling rules
    /// (crates/engine/src/compat). Older files omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calculation_rules: Option<String>,
    /// The multiple float path settings (Schedule Options, Advanced tab): the float the paths are
    /// ranked by, the path limit and the ending activity. Kept even while `multiple_float_paths`
    /// is off as expected. None: never chosen; calculating multiple paths then refuses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub float_paths: Option<FloatPathSettings>,
    /// Both progress flags set in a file's SCHEDOPTIONS (sched_retained_logic and
    /// sched_progress_override Y) with `progress_mode` Retained Logic, as the standard schedule log
    /// names it. The 22.12 release then schedules Retained Logic except that its forward pass and free
    /// calcfix, gentrial1-02, -04 and -09). False for every other file; older files omit it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub progress_override_flag: bool,
    /// The float type code a source file wrote when it is one of the two that read as Finish Float but are not the plain
    /// `FT_FF`: "FT_Start" or "FT_Total" (25.12 corpus, floatval: they place an As Late As Possible Resource Dependent
    /// activity's float from its activity-calendar placement, `FT_FF` from its dates; the three codes otherwise give
    /// the same floats). Written back unchanged while the method stays Finish Float. None for every other file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub float_type_code: Option<String>,
    /// The release the project came from, as "22.12" or "25.12": the ERMHDR stamp of its XER, the schema namespace of
    /// SAM works with any version). The release-gated calculation and file rules read it through
    /// `compat_version::Profile::for_project`; `SAM_COMPAT_RELEASE` / `set_release_override` still win when set. None: a project
    /// made in SAM, which follows the newest the standard rules. Older files omit it.
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "rules_release")]
    pub compat_release: Option<String>,
}
impl ScheduleSettings {
    /// The release `compat_release` names.
    pub fn release(&self) -> Option<crate::compat_version::Release> {
        self.compat_release.as_deref().and_then(crate::compat_version::Release::parse)
    }
}
fn is_false(value: &bool) -> bool {
    !*value
}
/// Paths are ranked by Free Float.
pub const FLOAT_PATH_FREE_FLOAT: &str = "free_float";
/// Paths are ranked by Total Float.
pub const FLOAT_PATH_TOTAL_FLOAT: &str = "total_float";
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FloatPathSettings {
    /// `free_float` or `total_float`.
    pub method: String,
    /// The standard behaviour "Limit number of paths to calculate"; off calculates every path.
    pub limit_paths: bool,
    /// The standard behaviour "Number of paths to calculate", at least 1 (a SAM bound, not a measured maximum).
    pub max_paths: u32,
    /// The ending activity ID (the standard behaviour stores the key; SAM stores the Activity ID). None is automatic.
    pub endpoint: Option<String>,
}
impl FloatPathSettings {
    /// Why these settings cannot be calculated, or None.
    pub fn problem(&self) -> Option<&'static str> {
        if self.method != FLOAT_PATH_FREE_FLOAT && self.method != FLOAT_PATH_TOTAL_FLOAT {
            Some("The float path method must be Free Float or Total Float")
        } else if self.limit_paths && self.max_paths == 0 {
            Some("The number of float paths must be at least 1")
        } else if self.endpoint.as_deref().is_some_and(|id| id.trim().is_empty()) {
            Some("The float path ending activity ID is blank")
        } else {
            None
        }
    }
}

/// The relationship loops of a project: each strongly connected group of two or more activities, its activity IDs
/// sorted, the groups ordered by their first ID. Empty when the relationships form no loop. Iterative (Tarjan), so a
/// 50,000-activity network cannot overflow the stack.
pub fn relationship_loops(input: &ProjectSnapshot) -> Vec<Vec<String>> {
    let ids: Vec<&str> = input.activities.iter().map(|a| a.id.as_str()).collect();
    let position: BTreeMap<&str, usize> = ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let mut next: Vec<Vec<usize>> = vec![Vec::new(); ids.len()];
    for r in &input.relationships {
        if let (Some(&a), Some(&b)) = (position.get(r.predecessor.as_str()), position.get(r.successor.as_str())) {
            next[a].push(b);
        }
    }
    let n = ids.len();
    let (mut index, mut low, mut on) = (vec![usize::MAX; n], vec![0; n], vec![false; n]);
    let (mut stack, mut groups, mut counter) = (Vec::new(), Vec::new(), 0);
    for root in 0..n {
        if index[root] != usize::MAX {
            continue;
        }
        let mut work = vec![(root, 0usize)];
        index[root] = counter;
        low[root] = counter;
        counter += 1;
        stack.push(root);
        on[root] = true;
        while let Some(&(v, edge)) = work.last() {
            if let Some(&w) = next[v].get(edge) {
                if let Some(top) = work.last_mut() {
                    top.1 += 1;
                }
                if index[w] == usize::MAX {
                    index[w] = counter;
                    low[w] = counter;
                    counter += 1;
                    stack.push(w);
                    on[w] = true;
                    work.push((w, 0));
                } else if on[w] {
                    low[v] = low[v].min(index[w]);
                }
                continue;
            }
            work.pop();
            if let Some(&(parent, _)) = work.last() {
                low[parent] = low[parent].min(low[v]);
            }
            if low[v] == index[v] {
                let mut group = Vec::new();
                while let Some(w) = stack.pop() {
                    on[w] = false;
                    group.push(ids[w].to_owned());
                    if w == v {
                        break;
                    }
                }
                if group.len() > 1 {
                    group.sort();
                    groups.push(group);
                }
            }
        }
    }
    groups.sort();
    groups
}

#[cfg(test)]
mod leveling_priority_tests {
    use super::LevelingPriority;

    #[test]
    fn compat_codes_labels_and_ranks_agree() {
        for p in LevelingPriority::ALL {
            assert_eq!(LevelingPriority::from_compat_code(p.compat_code()), Some(p));
            assert_eq!(LevelingPriority::from_label(p.label()), Some(p));
            assert_eq!(p.native_rank(), p.rank() - 2);
        }
        assert_eq!(LevelingPriority::from_compat_code(""), Some(LevelingPriority::Normal));
        assert_eq!(LevelingPriority::from_compat_code("PT_Urgent"), None);
        assert_eq!(LevelingPriority::Normal.native_rank(), 0);
        let ranks: Vec<i32> = LevelingPriority::ALL.iter().map(|p| p.rank()).collect();
        assert_eq!(ranks, [0, 1, 2, 3, 4]);
    }
}
