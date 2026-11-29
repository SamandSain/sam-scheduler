//! PROJECT columns of the Settings, Resources and Calculations tabs. One list serves the native
//! XER writer (the columns that differ from the standard new-project value, so other files are unchanged) and a retained
//! source's overlay (the columns the edit changed). The names are the standard (`compat_xml.rs` maps the same columns).
use sam_domain::project_options::ProjectOptions;

fn yn(value: bool) -> String {
    if value { "Y" } else { "N" }.to_owned()
}

/// Every settings column with the value the options give it.
pub fn columns(o: &ProjectOptions) -> Vec<(&'static str, String)> {
    vec![
        ("name_sep_char", o.code_separator.clone()),
        ("use_project_baseline_flag", yn(o.use_project_baseline)),
        ("def_rollup_dates_flag", yn(o.drive_dates_by_default)),
        ("rsrc_multi_assign_flag", yn(o.multi_assign)),
        ("rsrc_self_add_flag", yn(o.resources_self_assign)),
        ("allow_complete_flag", yn(o.primary_can_complete)),
        ("allow_neg_act_flag", yn(o.allow_negative_actuals)),
        ("step_complete_flag", yn(o.percent_from_steps)),
        ("rem_target_link_flag", yn(o.link_budget_at_completion)),
        ("act_pct_link_flag", yn(o.recalc_actuals_on_percent)),
        ("cost_qty_recalc_flag", yn(o.update_units_on_cost)),
        ("reset_planned_flag", yn(o.reset_original_to_remaining)),
        ("act_this_per_link_flag", yn(o.link_actual_this_period)),
        ("def_cost_per_qty", o.default_price_per_unit.clone()),
        ("def_qty_type", o.quantity_type()),
        ("task_code_prefix_flag", yn(o.id_from_selected)),
        ("wbs_max_sum_level", o.summarize_to_level.to_string()),
    ]
}

/// The columns whose value differs between two option sets.
pub fn changed(old: &ProjectOptions, new: &ProjectOptions) -> Vec<(&'static str, String)> {
    let before = columns(old);
    columns(new).into_iter().zip(before).filter(|(now, was)| now.1 != was.1).map(|(now, _)| now).collect()
}

/// The columns a new file writes: those that differ from the standard new-project value.
pub fn non_default(o: &ProjectOptions) -> Vec<(&'static str, String)> {
    changed(&ProjectOptions::default(), o)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_changed_settings_are_listed() {
        let mut o = ProjectOptions::default();
        assert!(non_default(&o).is_empty());
        o.percent_from_steps = true;
        o.default_price_time_unit = "Week".into();
        assert_eq!(non_default(&o), vec![("step_complete_flag", "Y".to_owned()), ("def_qty_type", "QT_Week".to_owned())]);
        o.id_from_selected = false;
        assert!(non_default(&o).contains(&("task_code_prefix_flag", "N".to_owned())));
        o.summarize_to_level = 3;
        assert!(non_default(&o).contains(&("wbs_max_sum_level", "3".to_owned())));
    }
}
