//! The standard table layouts and number text for the calculated XER export.
//!
//! The standard behaviour writes every column of its table layout in every export, in one fixed order, also when a
//! value is empty. A calculated SAM export now does the same for the tables below: The standard columns
//! in the standard order, then any other column the file already had (the standard behaviour drops columns it does not know
//! when it loads a file; SAM keeps them so its own re-import still has them).
//!
//! Sources (development cases only; held-out values were never read):
//! - The 25.12 release layouts: The 25.12.0.54843 release's export after Schedule of the 348 development
//!   receipts) and the 22.12 release export retained as crates/commands/tests/fixtures/check-schedule/
//!   RLF1.xer (RSRC, RSRCRATE, TASKRSRC, ACTVTYPE, UDFTYPE, UDFVALUE). The 22.12 release and 25.12 write the
//!   same columns for every table both carry except PROJECT, where 25.12 adds base_proj_id,
//!   base_proj_id1 and base_proj_id2 after next_data_date.
//! - Number text: every hour, quantity and rate cell of those exports is the shortest text with at
//!   most 15 significant digits (7.33333333333333, 0.0740740740740741), every hour count is a
//!   whole number of minutes, and every cost cell has exactly four decimals (3600.0000).
//! - Values of a column the file did not have: what the 25.12 release wrote for it in every one of the 67
//!   development inputs written without it; a column the standard behaviour fills from its
//!   database (guid, add_date, add_by_name, last_schedule_date, fintmpl_id) is written blank and
//!   The standard behaviour fills it on import.
use crate::Table;
use crate::xer_calculated::{Cells, get, set};
use crate::xer_overlay::Overlay;
use std::collections::{BTreeMap, BTreeSet};

/// The 22.12 release's columns, from the 22.12 release exports (receipts and RLF1.xer).
#[allow(dead_code)]
const COMPAT_2212: &[(&str, &str)] = &[
    ("CURRTYPE", "curr_id decimal_digit_cnt curr_symbol decimal_symbol digit_group_symbol pos_curr_fmt_type neg_curr_fmt_type curr_type curr_short_name group_digit_cnt base_exch_rate"),
    ("FINTMPL", "fintmpl_id fintmpl_name default_flag"),
    // Columns the 25.12 release writes that SAM's writer lacks, blank in every row of the capture.
    ("PROJISSU", "issue_id obs_id proj_id rsrc_id task_id thresh_id thresh_parm_id track_view_id wbs_id add_by_name issue_name resolv_date add_date priority_type status_code base_proj_id hi_parm_value issue_value lo_parm_value issue_notes"),
    ("RSRCROLE", "rsrc_id role_id skill_level role_short_name role_name rsrc_short_name rsrc_name rsrc_type rsrc_role_id"),
    ("PCATTYPE", "proj_catg_type_id seq_num proj_catg_short_len proj_catg_type export_flag"),
    ("RCATTYPE", "rsrc_catg_type_id seq_num rsrc_catg_short_len rsrc_catg_type export_flag"),
    ("FINDATES", "fin_dates_id fintmpl_id fin_dates_name start_date end_date"),
    ("OBS", "obs_id parent_obs_id guid seq_num obs_name obs_descr"),
    ("UDFTYPE", "udf_type_id table_name udf_type_name udf_type_label logical_data_type super_flag indicator_expression summary_indicator_expression export_flag"),
    ("PROJECT", "proj_id fy_start_month_num rsrc_self_add_flag allow_complete_flag rsrc_multi_assign_flag checkout_flag project_flag step_complete_flag cost_qty_recalc_flag batch_sum_flag name_sep_char def_complete_pct_type proj_short_name acct_id orig_proj_id source_proj_id base_type_id clndr_id sum_base_proj_id task_code_base task_code_step priority_num wbs_max_sum_level strgy_priority_num last_checksum critical_drtn_hr_cnt def_cost_per_qty last_recalc_date plan_start_date plan_end_date scd_end_date add_date last_tasksum_date fcst_start_date def_duration_type task_code_prefix guid def_qty_type add_by_name web_local_root_path proj_url def_rate_type add_act_remain_flag act_this_per_link_flag def_task_type act_pct_link_flag critical_path_type task_code_prefix_flag def_rollup_dates_flag use_project_baseline_flag rem_target_link_flag reset_planned_flag allow_neg_act_flag sum_assign_level last_fin_dates_id fintmpl_id last_baseline_update_date cr_external_key apply_actuals_date location_id last_schedule_date loaded_scope_level export_flag new_fin_dates_id baselines_to_export baseline_names_to_export next_data_date close_period_flag sum_refresh_date trsrcsum_loaded sumtask_loaded"),
    ("CALENDAR", "clndr_id default_flag clndr_name proj_id base_clndr_id last_chng_date clndr_type day_hr_cnt week_hr_cnt month_hr_cnt year_hr_cnt rsrc_private clndr_data"),
    ("SCHEDOPTIONS", "schedoptions_id proj_id sched_outer_depend_type sched_open_critical_flag sched_lag_early_start_flag sched_retained_logic sched_setplantoforecast sched_float_type sched_calendar_on_relationship_lag sched_use_expect_end_flag sched_progress_override level_float_thrs_cnt level_outer_assign_flag level_outer_assign_priority level_over_alloc_pct level_within_float_flag level_keep_sched_date_flag level_all_rsrc_flag sched_use_project_end_date_for_float enable_multiple_longest_path_calc limit_multiple_longest_path_calc max_multiple_longest_path use_total_float_multiple_longest_paths key_activity_for_multiple_longest_paths LevelPriorityList"),
    ("PROJWBS", "wbs_id proj_id obs_id seq_num est_wt proj_node_flag sum_data_flag status_code wbs_short_name wbs_name phase_id parent_wbs_id ev_user_pct ev_etc_user_value orig_cost indep_remain_total_cost ann_dscnt_rate_pct dscnt_period_type indep_remain_work_qty anticip_start_date anticip_end_date ev_compute_type ev_etc_compute_type guid tmpl_guid plan_open_state"),
    ("RSRC", "rsrc_id parent_rsrc_id clndr_id role_id shift_id user_id pobs_id guid rsrc_seq_num email_addr employee_code office_phone other_phone rsrc_name rsrc_short_name rsrc_title_name def_qty_per_hr cost_qty_type ot_factor active_flag auto_compute_act_flag def_cost_qty_link_flag ot_flag curr_id unit_id rsrc_type location_id rsrc_notes load_tasks_flag level_flag last_checksum"),
    ("ACTVTYPE", "actv_code_type_id actv_short_len seq_num actv_code_type proj_id wbs_id actv_code_type_scope export_flag"),
    ("RSRCRATE", "rsrc_rate_id rsrc_id max_qty_per_hr cost_per_qty start_date shift_period_id cost_per_qty2 cost_per_qty3 cost_per_qty4 cost_per_qty5"),
    ("TASK", "task_id proj_id wbs_id clndr_id phys_complete_pct rev_fdbk_flag est_wt lock_plan_flag auto_compute_act_flag complete_pct_type task_type duration_type status_code task_code task_name rsrc_id total_float_hr_cnt free_float_hr_cnt remain_drtn_hr_cnt act_work_qty remain_work_qty target_work_qty target_drtn_hr_cnt target_equip_qty act_equip_qty remain_equip_qty cstr_date act_start_date act_end_date late_start_date late_end_date expect_end_date early_start_date early_end_date restart_date reend_date target_start_date target_end_date rem_late_start_date rem_late_end_date cstr_type priority_type suspend_date resume_date float_path float_path_order guid tmpl_guid cstr_date2 cstr_type2 driving_path_flag act_this_per_work_qty act_this_per_equip_qty external_early_start_date external_late_end_date create_date update_date create_user update_user location_id crt_path_num"),
    ("TASKFIN", "fin_dates_id task_id proj_id act_work_qty act_work_cost act_equip_qty act_equip_cost act_mat_cost act_expense_cost bcwp perfm_work_qty bcws sched_work_qty"),
    ("TASKPRED", "task_pred_id task_id pred_task_id proj_id pred_proj_id pred_type lag_hr_cnt comments float_path aref arls"),
    ("TASKRSRC", "taskrsrc_id task_id proj_id cost_qty_link_flag role_id acct_id rsrc_id pobs_id skill_level remain_qty target_qty remain_qty_per_hr target_lag_drtn_hr_cnt target_qty_per_hr act_ot_qty act_reg_qty relag_drtn_hr_cnt ot_factor cost_per_qty target_cost act_reg_cost act_ot_cost remain_cost act_start_date act_end_date restart_date reend_date target_start_date target_end_date rem_late_start_date rem_late_end_date rollup_dates_flag target_crv remain_crv actual_crv ts_pend_act_end_flag guid rate_type act_this_per_cost act_this_per_qty curv_id rsrc_type cost_per_qty_source_type create_user create_date has_rsrchours taskrsrc_sum_id"),
    ("TRSRCFIN", "fin_dates_id taskrsrc_id task_id proj_id act_qty act_cost"),
    ("UDFVALUE", "udf_type_id fk_id proj_id udf_date udf_number udf_text udf_code_id"),
];

/// The 25.12 release's columns, from its 348 development exports (ROLES from the three role cases).
const COMPAT_2512: &[(&str, &str)] = &[
    ("CURRTYPE", "curr_id decimal_digit_cnt curr_symbol decimal_symbol digit_group_symbol pos_curr_fmt_type neg_curr_fmt_type curr_type curr_short_name group_digit_cnt base_exch_rate"),
    ("FINTMPL", "fintmpl_id fintmpl_name default_flag"),
    // Columns the 25.12 release writes that SAM's writer lacks, blank in every row of the capture.
    ("PROJISSU", "issue_id obs_id proj_id rsrc_id task_id thresh_id thresh_parm_id track_view_id wbs_id add_by_name issue_name resolv_date add_date priority_type status_code base_proj_id hi_parm_value issue_value lo_parm_value issue_notes"),
    ("RSRCROLE", "rsrc_id role_id skill_level role_short_name role_name rsrc_short_name rsrc_name rsrc_type rsrc_role_id"),
    ("PCATTYPE", "proj_catg_type_id seq_num proj_catg_short_len proj_catg_type export_flag"),
    ("RCATTYPE", "rsrc_catg_type_id seq_num rsrc_catg_short_len rsrc_catg_type export_flag"),
    ("FINDATES", "fin_dates_id fintmpl_id fin_dates_name start_date end_date"),
    ("OBS", "obs_id parent_obs_id guid seq_num obs_name obs_descr"),
    ("ROLES", "role_id parent_role_id seq_num role_name role_short_name pobs_id def_cost_qty_link_flag cost_qty_type role_descr last_checksum"),
    ("PROJECT", "proj_id fy_start_month_num rsrc_self_add_flag allow_complete_flag rsrc_multi_assign_flag checkout_flag project_flag step_complete_flag cost_qty_recalc_flag batch_sum_flag name_sep_char def_complete_pct_type proj_short_name acct_id orig_proj_id source_proj_id base_type_id clndr_id sum_base_proj_id task_code_base task_code_step priority_num wbs_max_sum_level strgy_priority_num last_checksum critical_drtn_hr_cnt def_cost_per_qty last_recalc_date plan_start_date plan_end_date scd_end_date add_date last_tasksum_date fcst_start_date def_duration_type task_code_prefix guid def_qty_type add_by_name web_local_root_path proj_url def_rate_type add_act_remain_flag act_this_per_link_flag def_task_type act_pct_link_flag critical_path_type task_code_prefix_flag def_rollup_dates_flag use_project_baseline_flag rem_target_link_flag reset_planned_flag allow_neg_act_flag sum_assign_level last_fin_dates_id fintmpl_id last_baseline_update_date cr_external_key apply_actuals_date location_id last_schedule_date loaded_scope_level export_flag new_fin_dates_id baselines_to_export baseline_names_to_export next_data_date base_proj_id base_proj_id1 base_proj_id2 close_period_flag sum_refresh_date trsrcsum_loaded sumtask_loaded"),
    ("CALENDAR", "clndr_id default_flag clndr_name proj_id base_clndr_id last_chng_date clndr_type day_hr_cnt week_hr_cnt month_hr_cnt year_hr_cnt rsrc_private clndr_data"),
    ("SCHEDOPTIONS", "schedoptions_id proj_id sched_outer_depend_type sched_open_critical_flag sched_lag_early_start_flag sched_retained_logic sched_setplantoforecast sched_float_type sched_calendar_on_relationship_lag sched_use_expect_end_flag sched_progress_override level_float_thrs_cnt level_outer_assign_flag level_outer_assign_priority level_over_alloc_pct level_within_float_flag level_keep_sched_date_flag level_all_rsrc_flag sched_use_project_end_date_for_float enable_multiple_longest_path_calc limit_multiple_longest_path_calc max_multiple_longest_path use_total_float_multiple_longest_paths key_activity_for_multiple_longest_paths LevelPriorityList"),
    ("PROJWBS", "wbs_id proj_id obs_id seq_num est_wt proj_node_flag sum_data_flag status_code wbs_short_name wbs_name phase_id parent_wbs_id ev_user_pct ev_etc_user_value orig_cost indep_remain_total_cost ann_dscnt_rate_pct dscnt_period_type indep_remain_work_qty anticip_start_date anticip_end_date ev_compute_type ev_etc_compute_type guid tmpl_guid plan_open_state"),
    ("RSRC", "rsrc_id parent_rsrc_id clndr_id role_id shift_id user_id pobs_id guid rsrc_seq_num email_addr employee_code office_phone other_phone rsrc_name rsrc_short_name rsrc_title_name def_qty_per_hr cost_qty_type ot_factor active_flag auto_compute_act_flag def_cost_qty_link_flag ot_flag curr_id unit_id rsrc_type location_id rsrc_notes load_tasks_flag level_flag last_checksum"),
    ("RSRCRATE", "rsrc_rate_id rsrc_id max_qty_per_hr cost_per_qty start_date shift_period_id cost_per_qty2 cost_per_qty3 cost_per_qty4 cost_per_qty5"),
    ("TASK", "task_id proj_id wbs_id clndr_id phys_complete_pct rev_fdbk_flag est_wt lock_plan_flag auto_compute_act_flag complete_pct_type task_type duration_type status_code task_code task_name rsrc_id total_float_hr_cnt free_float_hr_cnt remain_drtn_hr_cnt act_work_qty remain_work_qty target_work_qty target_drtn_hr_cnt target_equip_qty act_equip_qty remain_equip_qty cstr_date act_start_date act_end_date late_start_date late_end_date expect_end_date early_start_date early_end_date restart_date reend_date target_start_date target_end_date rem_late_start_date rem_late_end_date cstr_type priority_type suspend_date resume_date float_path float_path_order guid tmpl_guid cstr_date2 cstr_type2 driving_path_flag act_this_per_work_qty act_this_per_equip_qty external_early_start_date external_late_end_date create_date update_date create_user update_user location_id crt_path_num"),
    ("TASKFIN", "fin_dates_id task_id proj_id act_work_qty act_work_cost act_equip_qty act_equip_cost act_mat_cost act_expense_cost bcwp perfm_work_qty bcws sched_work_qty"),
    ("TASKPRED", "task_pred_id task_id pred_task_id proj_id pred_proj_id pred_type lag_hr_cnt comments float_path aref arls"),
    ("TASKRSRC", "taskrsrc_id task_id proj_id cost_qty_link_flag role_id acct_id rsrc_id pobs_id skill_level remain_qty target_qty remain_qty_per_hr target_lag_drtn_hr_cnt target_qty_per_hr act_ot_qty act_reg_qty relag_drtn_hr_cnt ot_factor cost_per_qty target_cost act_reg_cost act_ot_cost remain_cost act_start_date act_end_date restart_date reend_date target_start_date target_end_date rem_late_start_date rem_late_end_date rollup_dates_flag target_crv remain_crv actual_crv ts_pend_act_end_flag guid rate_type act_this_per_cost act_this_per_qty curv_id rsrc_type cost_per_qty_source_type create_user create_date has_rsrchours taskrsrc_sum_id"),
    ("TRSRCFIN", "fin_dates_id taskrsrc_id task_id proj_id act_qty act_cost"),
];

/// The release whose layout a file stamped `stamp` gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Release {
    P2212,
    P2512,
}

impl Release {
    fn name(self) -> &'static str {
        match self {
            Release::P2212 => "22.12",
            Release::P2512 => "25.12",
        }
    }
}

/// base_proj_id, base_proj_id1 and base_proj_id2 where 22.12 does not, and 25.12's export version list has no separate
/// 22.12 entry: "25.12 or later" is the one current layout). The stamp only decides whether a note is needed: a stamp
/// other than 22.12 or 25.12 names a version whose own column set no export shows.
pub(crate) fn release(profile: &sam_domain::compat_version::Profile) -> (Release, Option<String>) {
    let release = match profile.layout {
        sam_domain::compat_version::XerLayout::P22_12 => Release::P2212,
        sam_domain::compat_version::XerLayout::P25_12 => Release::P2512,
    };
    let note = (profile.proof != sam_domain::compat_version::Proof::Run).then(|| {
        format!(
            "{} SAM wrote the table columns of release {}; the column set of this release is unverified.",
            profile.describe(),
            release.name()
)
    });
    (release, note)
}

/// The standard columns for `table` in `release`, in the standard order.
/// The column as an exchange file spells it. A database does not tell capitals from small letters, the readers of such a file do.
pub(crate) fn spelled(table: &str, column: &str) -> Option<&'static str> {
    columns(Release::P2512, table)?.into_iter().find(|known| known.eq_ignore_ascii_case(column))
}

pub(crate) fn columns(release: Release, table: &str) -> Option<Vec<&'static str>> {
    let list = match release {
        Release::P2212 => COMPAT_2212,
        Release::P2512 => COMPAT_2512,
    };
    list.iter()
.find(|(name, _)| *name == table)
.map(|(_, columns)| columns.split_whitespace().collect())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// A whole number of minutes as hours, at 15 significant digits.
    Hours,
    /// Any other number, at 15 significant digits.
    Number,
    /// Money, with exactly four decimals.
    Cost,
}

/// The number columns of the standard exports and the text the standard behaviour writes in them (every value of the 348
/// development exports and RLF1.xer; a column not listed is written as it stands).
fn number_kind(table: &str, column: &str) -> Option<Kind> {
    let (hours, numbers, costs): (&str, &str, &str) = match table {
        "CALENDAR" => ("day_hr_cnt week_hr_cnt month_hr_cnt year_hr_cnt", "", ""),
        "CURRTYPE" => ("", "base_exch_rate", ""),
        "PROJECT" => ("critical_drtn_hr_cnt", "", "def_cost_per_qty"),
        // where the input wrote 150.00), quantities as numbers.
        "PROJCOST" => ("", "target_qty", "act_cost cost_per_qty remain_cost target_cost"),
        "PROJWBS" => ("", "est_wt", "orig_cost indep_remain_total_cost"),
        "RSRC" => ("", "def_qty_per_hr ot_factor", ""),
        "RSRCRATE" => ("", "max_qty_per_hr", "cost_per_qty cost_per_qty2 cost_per_qty3 cost_per_qty4 cost_per_qty5"),
        "TASK" => (
            "total_float_hr_cnt free_float_hr_cnt remain_drtn_hr_cnt target_drtn_hr_cnt",
            "phys_complete_pct est_wt act_work_qty remain_work_qty target_work_qty target_equip_qty act_equip_qty remain_equip_qty act_this_per_work_qty act_this_per_equip_qty",
            "",
),
        "TASKPRED" => ("lag_hr_cnt", "", ""),
        "TASKFIN" => ("", "act_work_qty act_equip_qty perfm_work_qty sched_work_qty", "act_work_cost act_equip_cost act_mat_cost act_expense_cost bcwp bcws"),
        "TRSRCFIN" => ("", "act_qty", "act_cost"),
        "TASKRSRC" => (
            "target_lag_drtn_hr_cnt relag_drtn_hr_cnt",
            "remain_qty target_qty remain_qty_per_hr target_qty_per_hr act_ot_qty act_reg_qty act_this_per_qty ot_factor",
            "cost_per_qty target_cost act_reg_cost act_ot_cost remain_cost act_this_per_cost",
),
        _ => return None,
    };
    let has = |list: &str| list.split_whitespace().any(|c| c == column);
    if has(hours) {
        Some(Kind::Hours)
    } else if has(numbers) {
        Some(Kind::Number)
    } else if has(costs) {
        Some(Kind::Cost)
    } else {
        None
    }
}

/// A money column of the standard exports (written with exactly four decimals): the one list `xer_currency_import` converts by.
pub(crate) fn is_money(table: &str, column: &str) -> bool {
    number_kind(table, column) == Some(Kind::Cost)
}

fn nonblank_or_zero(value: &str) -> String {
    if value.is_empty() { "0".to_owned() } else { value.to_owned() }
}

/// What the 25.12 release wrote in a column the file did not have (67 of 67 development inputs written
/// without it); the column's total for the standard "this period" actuals (18,493 of 18,493 TASK rows);
/// otherwise blank.
fn absent(seed: &sam_domain::compat_version::NewDatabaseSeed, table: &str, column: &str, row: &Cells) -> String {
    let constant = match (table, column) {
        ("PROJECT", "checkout_flag" | "step_complete_flag" | "reset_planned_flag") => "N",
        ("PROJECT", "batch_sum_flag" | "act_pct_link_flag" | "def_rollup_dates_flag" | "use_project_baseline_flag" | "rem_target_link_flag") => "Y",
        // The new database's own default, by release.
        ("PROJECT", "name_sep_char") => seed.name_sep_char,
        ("PROJECT", "priority_num") => "10",
        ("PROJECT", "def_cost_per_qty") => "0.0000",
        ("PROJECT", "sum_assign_level") => "SL_Taskrsrc",
        ("SCHEDOPTIONS", "level_float_thrs_cnt") => "0",
        ("SCHEDOPTIONS", "level_outer_assign_flag") => "N",
        ("SCHEDOPTIONS", "limit_multiple_longest_path_calc" | "use_total_float_multiple_longest_paths") => "Y",
        ("PROJWBS", "orig_cost" | "indep_remain_total_cost") => "0.0000",
        // pub-xernative-wk2, 197 tasks and 1 milestone; the WBS of a file without it).
        ("TASK" | "PROJWBS", "est_wt") => "1",
        // 7 of 7 rows); blank here made SAM's own re-import of its export differ.
        ("PROJWBS", "sum_data_flag") => "N",
        ("PROJWBS", "ev_compute_type") => "EC_Cmp_pct",
        ("PROJWBS", "ev_etc_compute_type") => "EE_Rem_hr",
        // The work and nonlabor quantities of an activity in a file without those columns: The 25.12 release wrote 0 on a Not Started
        // activity (xerformat3: 15 of 15 hand-made capture inputs, all Not Started, 135 values) and kept an Active or
        // Complete activity's blank (`quantity_is_zero_in_compat`).
        ("TASK", "act_work_qty" | "remain_work_qty" | "target_work_qty" | "act_equip_qty" | "remain_equip_qty" | "target_equip_qty") => {
            return if crate::xer_calculated::quantity_is_zero_in_compat(row, column) { "0".to_owned() } else { String::new() };
        }
        ("TASK", "act_this_per_work_qty") => return nonblank_or_zero(get(row, "act_work_qty")),
        ("TASK", "act_this_per_equip_qty") => return nonblank_or_zero(get(row, "act_equip_qty")),
        ("TASKRSRC", "ts_pend_act_end_flag") => "N",
        // The assignment columns a file without them leaves to the standard database defaults: the values SAM writes for a new
        // assignment. Blank here made SAM's own re-import of its export
        // differ on 11 columns of every assignment.
        ("TASKRSRC", "target_lag_drtn_hr_cnt" | "relag_drtn_hr_cnt" | "act_ot_qty" | "act_reg_qty" | "act_this_per_qty") => "0",
        ("TASKRSRC", "act_reg_cost" | "act_ot_cost" | "act_this_per_cost") => "0.0000",
        ("TASKRSRC", "rollup_dates_flag") => "Y",
        ("TASKRSRC", "rate_type") => "COST_PER_QTY",
        ("TASKRSRC", "cost_per_qty_source_type") => "ST_Rsrc",
        _ => "",
    };
    constant.to_owned()
}

/// The shortest text of `value` with at most 15 significant digits, as the standard behaviour writes its numbers
/// "%.15g" on every value of the development exports). None for a value the standard plain form is not
/// observed to show (an exponent outside -5..15, where.NET writes 1E-06 or 1E+15).
fn significant_15(value: f64) -> Option<String> {
    let magnitude = value.abs();
    (value.is_finite() && (value == 0.0 || (1e-5..1e15).contains(&magnitude)))
.then(|| crate::xer_calculated::compat_number(value))
}

/// A plain decimal ("-12.5", "8"): sign, whole digits and fraction digits.
fn plain(text: &str) -> Option<(bool, &str, &str)> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    (!whole.is_empty() && whole.bytes().chain(fraction.bytes()).all(|b| b.is_ascii_digit()))
.then_some((negative, whole, fraction))
}

/// The standard text for one cell of a number column; None keeps the cell as it stands.
fn number_text(kind: Kind, text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    let (negative, whole, fraction) = plain(text)?;
    match kind {
        Kind::Cost => {
            if fraction.len() > 4 {
                return None;
            }
            let whole = whole.trim_start_matches('0');
            let whole = if whole.is_empty() { "0" } else { whole };
            let zero = whole == "0" && fraction.bytes().all(|b| b == b'0');
            let sign = if negative && !zero { "-" } else { "" };
            Some(format!("{sign}{whole}.{fraction:0<4}"))
        }
        Kind::Number => significant_15(text.parse().ok()?),
        Kind::Hours => {
            let value: f64 = text.parse().ok()?;
            let minutes = value * 60.0;
            let whole = minutes.round();
            // SAM keeps hour counts as whole minutes and writes them at six decimals elsewhere
            // (7.333333); the standard behaviour writes the same minutes at full precision (7.33333333333333).
            let value = if (minutes - whole).abs() <= 1e-3 { whole / 60.0 } else { value };
            significant_15(value)
        }
    }
}

fn missing_none(layout: &[&str], present: &BTreeSet<String>) -> bool {
    layout.iter().all(|column| present.contains(*column))
}

/// One table of `conform`: the table the standard behaviour writes (None when it is the overlay's own) and the cost cells it could not put
/// in the standard text, or None for a table without a layout here.
fn conform_table(
    overlay: &Overlay<'_>, profile: &sam_domain::compat_version::Profile, release: Release, name: &str,
) -> Option<(Option<Table>, BTreeMap<String, usize>)> {
    let mut long_costs = BTreeMap::<String, usize>::new();
    let layout = match columns(release, name) {
        Some(layout) => layout,
        // Expenses have no layout here: their columns stay as the file has them and their numbers take
        // The standard text.
        None if name == "PROJCOST" => Vec::new(),
        None => return None,
    };
    let table = overlay.table(name)?;
    let present: BTreeSet<String> = table.fields.iter().cloned().collect();
    let mut fields: Vec<String> = layout.iter().map(|c| (*c).to_owned()).collect();
    // A column of a core table that release does not know is not written: The standard export holds only its own columns, and the import
    // drops the same columns from a file written by another tool (a re-import of the export blocked Schedule on them).
    fields.extend(table.fields.iter().filter(|f| !layout.contains(&f.as_str()) && !crate::project_import::foreign_column(name, f)).cloned());
    // Columns the 25.12 release does not write although a file may carry them (the 25.12 release's PCATTYPE has export_flag and none of the
    if release == Release::P2512 && name == "PCATTYPE" {
        fields.retain(|f| !matches!(f.as_str(), "proj_catg_type_wt" | "max_proj_catg_wt" | "super_flag"));
    }
    // The 25.12 release's RSRC has no timesheet_flag (a 22.12 file's is N on every resource in the four xer-tables-compat cases); a flag that
    // is set stays, since no 25.12 capture shows what the standard behaviour does with one.
    if release == Release::P2512 && name == "RSRC" {
        if let Some(i) = table.fields.iter().position(|f| f == "timesheet_flag") {
            if table.rows.iter().all(|r| matches!(r.get(i).map(String::as_str), None | Some("") | Some("N"))) {
                fields.retain(|f| f != "timesheet_flag");
            }
        }
    }
    // The 25.12 release's expense table ends with contract_manager_import, empty.
    let add_cmi = release == Release::P2512 && name == "PROJCOST" && !fields.iter().any(|f| f == "contract_manager_import");
    if add_cmi {
        fields.push("contract_manager_import".to_owned());
    }
    // A table already in the standard form, none of whose numbers needs the standard text, is what `replacement` would find equal to the
    // base: it is not converted to row maps at all. Costs that are not plain decimals are still counted.
    if overlay.is_base(name) && fields == table.fields && missing_none(&layout, &present) {
        let numeric: Vec<(usize, Kind)> = fields.iter().enumerate().filter_map(|(i, column)| number_kind(name, column).map(|kind| (i, kind))).collect();
        let mut untouched = true;
        'rows: for row in &table.rows {
            for &(i, kind) in &numeric {
                let text = row.get(i).map_or("", String::as_str);
                match number_text(kind, text) {
                    Some(compat) if compat != text => {
                        untouched = false;
                        break 'rows;
                    }
                    Some(_) => {}
                    None if kind == Kind::Cost && !text.is_empty() => {
                        *long_costs.entry(format!("{name}.{}", fields[i])).or_default() += 1;
                    }
                    None => {}
                }
            }
        }
        if untouched {
            return Some((None, long_costs));
        }
        long_costs.clear();
    }
    let mut rows = overlay.rows(name);
    if add_cmi {
        for row in rows.iter_mut() {
            set(row, "contract_manager_import", "");
        }
    }
    // per column, not again for every row).
    let numeric: Vec<(&String, Kind)> = fields.iter().filter_map(|column| number_kind(name, column).map(|kind| (column, kind))).collect();
    let missing: Vec<&&str> = layout.iter().filter(|column| !present.contains(**column)).collect();
    // PROJWBS.proj_node_flag of a file without it: Y on the one node without a parent in the file, as
    // the importer reads it (project_import/loading.rs) and as the standard behaviour writes its project node, N on the others. Before, the
    // column was written blank, and SAM's own re-import of the export refused it ("Import requires exactly one
    // project-root WBS"; 24 corpus files).
    let root_flags: Option<Vec<&'static str>> = (name == "PROJWBS" && missing.iter().any(|c| **c == "proj_node_flag")).then(|| {
        let ids: BTreeSet<&str> = rows.iter().map(|row| get(row, "wbs_id")).collect();
        let top: Vec<bool> = rows.iter().map(|row| {
            let parent = get(row, "parent_wbs_id");
            parent.is_empty() || !ids.contains(parent)
        }).collect();
        let one = top.iter().filter(|t| **t).count() == 1;
        top.into_iter().map(|t| if t && one { "Y" } else { "N" }).collect()
    });
    for (index, row) in rows.iter_mut().enumerate() {
        for column in &missing {
            let value = match &root_flags {
                Some(flags) if **column == "proj_node_flag" => flags[index].to_owned(),
                _ => absent(&profile.seed, name, column, row),
            };
            set(row, column, &value);
        }
        for &(column, kind) in &numeric {
            let text = get(row, column).to_owned();
            match number_text(kind, &text) {
                Some(compat) if compat != text => set(row, column, &compat),
                Some(_) => {}
                None if kind == Kind::Cost && !text.is_empty() => {
                    *long_costs.entry(format!("{name}.{column}")).or_default() += 1;
                }
                None => {}
            }
        }
    }
    Some((overlay.replacement(name, fields, rows), long_costs))
}

/// Rewrites every table of a calculated export that has a layout for the file's release:
/// The standard columns in the standard order (a column the file lacked gets the standard value for it), the file's other
/// columns after them, and number cells in the standard text. A table already in the standard form is unchanged,
/// so a standard-written file keeps its bytes.
pub(crate) fn conform(overlay: &mut Overlay<'_>, profile: &sam_domain::compat_version::Profile, warnings: &mut BTreeSet<String>) {
    let (release, note) = release(profile);
    let mut changed = false;
    let mut long_costs = BTreeMap::<String, usize>::new();
    // Each table is conformed on its own (it reads only the overlay and builds the table the standard behaviour writes), so the tables are
    // built side by side, the largest first, and recorded in the order of the overlay.
    let names = overlay.table_names();
    let mut by_size: Vec<usize> = (0..names.len()).collect();
    by_size.sort_by_key(|&i| std::cmp::Reverse(overlay.table(&names[i]).map_or(0, |t| t.rows.len())));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let built = std::sync::Mutex::new(Vec::<(usize, Option<Table>, BTreeMap<String, usize>)>::new());
    let shared: &Overlay<'_> = overlay;
    let work = || {
        loop {
            let slot = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let Some(&index) = by_size.get(slot) else { break };
            if let Some((table, costs)) = conform_table(shared, profile, release, &names[index]) {
                if let Ok(mut held) = built.lock() {
                    held.push((index, table, costs));
                }
            }
        }
    };
    // The browser starts no helper threads: the one `work` below does every table, to the same result.
    let helpers = if cfg!(target_arch = "wasm32") { 0 } else { std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 8).min(names.len()).saturating_sub(1) };
    std::thread::scope(|scope| {
        for _ in 0..helpers {
            // A helper that cannot start leaves its share to the others.
            let _ = std::thread::Builder::new().stack_size(8 << 20).spawn_scoped(scope, &work);
        }
        work();
    });
    let mut built = built.into_inner().unwrap_or_default();
    built.sort_by_key(|(index, _, _)| *index);
    for (index, table, costs) in built {
        changed |= overlay.commit_replacement(&names[index], table);
        for (column, count) in costs {
            *long_costs.entry(column).or_default() += count;
        }
    }
    for (column, count) in long_costs {
        warnings.insert(format!(
            "{column}: {count} value(s) are not plain decimals with at most four places; XER writes costs with four decimals, and SAM kept them as written (the rounding is unverified)."
));
    }
    if changed && let Some(note) = note {
        warnings.insert(note);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_take_compat_text() {
        // (kind, SAM or input text, the 25.12 release's text in the development exports)
        for (kind, text, compat) in [
            (Kind::Hours, "7.333333", "7.33333333333333"),
            (Kind::Hours, "7.33333333333333", "7.33333333333333"),
            (Kind::Hours, "0.166667", "0.166666666666667"),
            (Kind::Hours, "84.016667", "84.0166666666667"),
            (Kind::Hours, "-568.016667", "-568.016666666667"),
            (Kind::Hours, "40.083333", "40.0833333333333"),
            (Kind::Hours, "8", "8"),
            (Kind::Hours, "41.5", "41.5"),
            (Kind::Hours, "-0", "0"),
            (Kind::Number, "1.052631578947368421", "1.05263157894737"),
            (Kind::Number, "0.0740740740740741", "0.0740740740740741"),
            (Kind::Number, "24", "24"),
            (Kind::Number, "42.86", "42.86"),
            (Kind::Cost, "3600", "3600.0000"),
            (Kind::Cost, "0", "0.0000"),
            (Kind::Cost, "1520.5", "1520.5000"),
            (Kind::Cost, "2880.0000", "2880.0000"),
            (Kind::Cost, "-12.25", "-12.2500"),
        ] {
            assert_eq!(number_text(kind, text).as_deref(), Some(compat), "{kind:?} {text}");
        }
        assert_eq!(number_text(Kind::Cost, "1.23456"), None);
        assert_eq!(number_text(Kind::Number, "1E5"), None);
        assert_eq!(number_text(Kind::Hours, ""), None);
    }

    #[test]
    fn stamps_choose_a_release() {
        use sam_domain::compat_version::Profile;
        let of = |stamp: &str| release(&Profile::for_stamp(stamp));
        assert_eq!(of("22.12"), (Release::P2212, None));
        assert_eq!(of("22.12.0"), (Release::P2212, None));
        assert_eq!(of("25.12"), (Release::P2512, None));
        assert_eq!(of("6.2").0, Release::P2512);
        assert!(of("6.2").1.is_some());
        assert_eq!(of("26.11").0, Release::P2512);
        assert!(of("26.11").1.is_some());
        assert_eq!(of("24.4").0, Release::P2212);
        assert!(of("24.4").1.is_some());
    }

    #[test]
    fn releases_differ_only_in_project_base_columns() {
        for (table, _) in COMPAT_2512 {
            let (Some(old), Some(new)) = (columns(Release::P2212, table), columns(Release::P2512, table)) else { continue };
            let added: Vec<_> = new.iter().filter(|c| !old.contains(*c)).collect();
            let expected: &[&str] = if *table == "PROJECT" { &["base_proj_id", "base_proj_id1", "base_proj_id2"] } else { &[] };
            assert_eq!(added, expected.iter().collect::<Vec<_>>(), "{table}");
            assert!(old.iter().all(|c| new.contains(c)), "{table}");
        }
    }

    #[test]
    fn a_missing_name_separator_is_the_releases_new_database_default() {
        use sam_domain::compat_version::Profile;
        let row = Cells::new();
        assert_eq!(absent(&Profile::for_stamp("22.12").seed, "PROJECT", "name_sep_char", &row), ",");
        assert_eq!(absent(&Profile::for_stamp("25.12").seed, "PROJECT", "name_sep_char", &row), ".");
    }
}
