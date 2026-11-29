//! The project settings Project Details keeps beyond the record's status, dates and defaults: the
//! Notebook topics, the Settings tab's project code separator and baseline choice, the Resources tab's switches and
//! the Calculations tab's switches and default price. Each maps to one PROJECT column of the standard XER (names below; the
//! same names the standard XML export uses, `exchange/src/compat_xml.rs`). The defaults are the standard new-project values, read
//! from the retained XER samples (88 PROJECT rows: name_sep_char ".", use_project_baseline_flag Y,
//! def_rollup_dates_flag Y, rsrc_multi_assign_flag Y, rsrc_self_add_flag Y, allow_complete_flag Y, allow_neg_act_flag N,
//! step_complete_flag N, rem_target_link_flag Y, act_pct_link_flag Y, act_this_per_link_flag Y, cost_qty_recalc_flag N,
//! reset_planned_flag N, def_cost_per_qty 0, def_qty_type QT_Hour), so a document without them behaves as a new
//! project does. The record keeps them in `ProjectRecord::options`, absent from a saved file while all hold their defaults.
use serde::{Deserialize, Serialize};

/// The time unit of the default price: PROJECT.def_qty_type QT_Hour... QT_Year.
pub const PRICE_TIME_UNITS: [&str; 5] = ["Hour", "Day", "Week", "Month", "Year"];
pub const MAX_SEPARATOR_CHARS: usize = 1;
pub const MAX_TOPIC_CHARS: usize = 32;

/// One topic of the project notebook (MEMOTYPE with proj_flag Y; the text is WBSMEMO.wbs_memo of the project's root
/// WBS element), kept as the same safe HTML an activity note is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotebookTopic {
    pub topic: String,
    pub html: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ProjectOptions {
    /// Notebook tab: the project's own notebook topics, in order.
    pub notebook: Vec<NotebookTopic>,
    /// The WBS window's Notebook tab of every other WBS element: its topics in order, keyed
    /// "wbs:<WBS code>" so a WBS code rename carries them. The standard behaviour keeps them as WBSMEMO rows of the element (the project's
    /// own topics are `notebook`, on the root element). Absent when empty, so an older document reads unchanged.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub wbs_notebook: std::collections::BTreeMap<String, Vec<NotebookTopic>>,
    /// Settings tab, Project Code separator (name_sep_char).
    pub code_separator: String,
    /// Settings tab, Baseline to use: true is the project baseline, false the user's primary baseline (use_project_baseline_flag).
    pub use_project_baseline: bool,
    /// Resources tab, Drive activity dates by default (def_rollup_dates_flag).
    pub drive_dates_by_default: bool,
    /// Resources tab, Resources can be assigned to the same activity more than once (rsrc_multi_assign_flag).
    pub multi_assign: bool,
    /// Resources tab, Resources can assign themselves to activities (rsrc_self_add_flag).
    pub resources_self_assign: bool,
    /// Resources tab, Primary resources can mark activities as completed (allow_complete_flag).
    pub primary_can_complete: bool,
    /// Resources tab, Allow negative actual units (allow_neg_act_flag).
    pub allow_negative_actuals: bool,
    /// Calculations tab, Activity percent complete based on activity steps (step_complete_flag).
    pub percent_from_steps: bool,
    /// Calculations tab, Link Budget and At Completion for not started activities (rem_target_link_flag).
    pub link_budget_at_completion: bool,
    /// Calculations tab, Recalculate Actual Units and Cost when duration % complete changes (act_pct_link_flag).
    pub recalc_actuals_on_percent: bool,
    /// Calculations tab, Update units when costs change on resource assignments (cost_qty_recalc_flag).
    pub update_units_on_cost: bool,
    /// Calculations tab, Reset Original Duration and Units to Remaining (reset_planned_flag).
    pub reset_original_to_remaining: bool,
    /// Calculations tab, Link actual to date and actual this period units and cost (act_this_per_link_flag).
    pub link_actual_this_period: bool,
    /// Calculations tab, Default price / unit for activities without a resource or role (def_cost_per_qty).
    pub default_price_per_unit: String,
    /// Calculations tab, the price's time units (def_qty_type): Hour, Day, Week, Month or Year.
    pub default_price_time_unit: String,
    /// Defaults tab, Increment Activity ID based on selected activity (task_code_prefix_flag).
    pub id_from_selected: bool,
    /// Settings tab, Summarize to WBS Level (PROJECT.wbs_max_sum_level; a new project shows 2 and exports it empty).
    pub summarize_to_level: u32,
}

impl Default for ProjectOptions {
    fn default() -> Self {
        Self {
            notebook: Vec::new(),
            wbs_notebook: std::collections::BTreeMap::new(),
            code_separator: ".".into(),
            use_project_baseline: true,
            drive_dates_by_default: true,
            multi_assign: true,
            resources_self_assign: true,
            primary_can_complete: true,
            allow_negative_actuals: false,
            percent_from_steps: false,
            link_budget_at_completion: true,
            recalc_actuals_on_percent: true,
            update_units_on_cost: false,
            reset_original_to_remaining: false,
            link_actual_this_period: true,
            default_price_per_unit: "0".into(),
            default_price_time_unit: "Hour".into(),
            id_from_selected: true,
            summarize_to_level: 2,
        }
    }
}

/// One notebook's topics: 1 to 32 characters each, no topic twice (any case), sanitized text.
fn validate_topics(topics: &[NotebookTopic]) -> Result<(), String> {
    let mut seen = std::collections::BTreeSet::new();
    for topic in topics {
        let name = topic.topic.trim();
        if name.is_empty() || name != topic.topic || name.chars().count() > MAX_TOPIC_CHARS || name.chars().any(char::is_control) {
            return Err(format!("Notebook topic {:?}: use 1 to {MAX_TOPIC_CHARS} characters with no control characters", topic.topic));
        }
        if !seen.insert(name.to_ascii_lowercase()) {
            return Err(format!("Notebook topic {name:?} is used twice"));
        }
        if !topic.html.is_empty() && !crate::rich_text::is_canonical(&topic.html) {
            return Err(format!("Notebook topic {name:?}: the text must be sanitized note text"));
        }
    }
    Ok(())
}

/// The key of a WBS element's notebook in `ProjectOptions::wbs_notebook`.
pub fn wbs_notebook_key(code: &str) -> String {
    format!("wbs:{code}")
}

impl ProjectOptions {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// PROJECT.def_qty_type for the default price's time unit.
    pub fn quantity_type(&self) -> String {
        format!("QT_{}", self.default_price_time_unit)
    }

    /// The time unit named by a PROJECT.def_qty_type value.
    pub fn time_unit_of(quantity_type: &str) -> Option<&'static str> {
        PRICE_TIME_UNITS.iter().copied().find(|unit| quantity_type == format!("QT_{unit}"))
    }

    pub fn validate(&self) -> Result<(), String> {
        let chars = self.code_separator.chars().count();
        if chars == 0 || chars > MAX_SEPARATOR_CHARS || self.code_separator.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err("Project Code Separator must be one character that is not a space".into());
        }
        if self.summarize_to_level == 0 {
            return Err("Summarize to WBS Level must be 1 or more".into());
        }
        if !PRICE_TIME_UNITS.contains(&self.default_price_time_unit.as_str()) {
            return Err(format!("Default Price Time Units {:?}: use Hour, Day, Week, Month or Year", self.default_price_time_unit));
        }
        let (digits, scale) = crate::costs::decimal(&self.default_price_per_unit)
.map_err(|_| format!("Default Price / Unit {:?} must be a number", self.default_price_per_unit))?;
        if self.default_price_per_unit.trim().starts_with('-') || scale > 4 || digits > 99_999_999_999_999 {
            return Err("Default Price / Unit must be zero or more, with at most four decimal places".into());
        }
        validate_topics(&self.notebook)?;
        for (key, topics) in &self.wbs_notebook {
            let code = key.strip_prefix("wbs:").filter(|c| !c.is_empty())
.ok_or_else(|| format!("WBS notebook {key:?}: the key names a WBS element as wbs:<code>"))?;
            validate_topics(topics).map_err(|e| format!("WBS {code}: {e}"))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_reference_new_project_values_and_valid() {
        let options = ProjectOptions::default();
        options.validate().unwrap();
        assert!(options.is_default());
        assert_eq!((options.code_separator.as_str(), options.quantity_type().as_str()), (".", "QT_Hour"));
        assert!(options.use_project_baseline && options.link_budget_at_completion && !options.percent_from_steps && !options.reset_original_to_remaining);
    }

    #[test]
    fn bad_values_are_refused() {
        let mut options = ProjectOptions::default();
        options.code_separator = "..".into();
        assert!(options.validate().is_err());
        options = ProjectOptions::default();
        options.default_price_per_unit = "-1".into();
        assert!(options.validate().is_err());
        options.default_price_per_unit = "1.23456".into();
        assert!(options.validate().is_err());
        options = ProjectOptions::default();
        options.default_price_time_unit = "Fortnight".into();
        assert!(options.validate().is_err());
        options = ProjectOptions::default();
        options.notebook = vec![NotebookTopic { topic: "A".into(), html: String::new() }, NotebookTopic { topic: "a".into(), html: String::new() }];
        assert!(options.validate().is_err());
    }

    #[test]
    fn an_options_record_round_trips_and_a_default_one_is_left_out() {
        let mut options = ProjectOptions::default();
        options.percent_from_steps = true;
        options.default_price_time_unit = "Day".into();
        let text = serde_json::to_string(&options).unwrap();
        assert_eq!(serde_json::from_str::<ProjectOptions>(&text).unwrap(), options);
        assert_eq!(serde_json::from_str::<ProjectOptions>("{}").unwrap(), ProjectOptions::default());
        assert!(serde_json::from_str::<ProjectOptions>("{\"extra\":1}").is_err());
    }
}
