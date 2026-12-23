//! Project record tables (PROJECT, SCHEDOPTIONS) and the project-level refusals:
//! the supported input profile, the project dates, the project ID and name
//! fields, and the activity numbering text.
//! Edited by: PROJECT-RECORD and any later project-record or schedule-option bundle.
use super::{field, Ctx, Record, PROFILE};
use chrono::NaiveDateTime;
use sam_domain::workspace::{ActivityNumbering, ProjectDocument};

// Keep the writer's accepted profile independent of engine expansion. These
// inputs are represented by fixed XER enum values below, never approximated.
pub(super) fn require_profile(doc: &ProjectDocument) -> Result<(), String> {
    crate::source_names::require_no_local_data(doc, true)?;
    super::float_path_columns::check(doc)?;
    let s = &doc.settings;
    let p = &doc.input;
    if s.default_project != p.project.id
        || !matches!(s.progress_mode.as_str(), "retained_logic" | "progress_override" | "actual_dates")
        || !matches!(s.start_to_start_lag_from.as_str(), "actual_start" | "early_start")
        || !matches!(s.critical_method.as_str(), "total_float" | "longest_path")
        || s.critical_threshold_hours < 0
        || !matches!(s.float_end_date.as_str(), "each_project" | "all_projects")
        || !matches!(s.total_float_method.as_str(), "smallest_of_start_and_finish" | "finish_float" | "start_float")
        || !matches!(s.lag_calendar.as_str(), "predecessor" | "successor" | "project_default" | "twenty_four_hour")
        // Calendar exceptions: any number, nonworking or with hours, written as the 22.12 release writes them (seen in the
        // unrecognized, repeated or out-of-range one.
        || p.activities.iter().any(|a| {
            !matches!(a.activity_type.as_str(), "task_dependent" | "start_milestone" | "finish_milestone" | "level_of_effort" | "wbs_summary" | "resource_dependent")
                || !matches!(a.duration_type.as_str(), "fixed_duration_and_units" | "fixed_duration" | "fixed_units" | "fixed_units_per_time")
                || !sam_domain::percent_complete::TYPES.contains(&a.percent_complete_type.as_str())
        })
        || p.relationships
.iter()
.any(|r| !matches!(r.relationship_type.as_str(), "FS" | "SS" | "FF" | "SF"))
    {
        return Err(format!(
            "Inputs are outside the supported XER export profile: {PROFILE}"
));
    }
    Ok(())
}

/// Refusals: Planned Start, Data Date and Must Finish By are exact dates.
pub(super) fn check_dates(doc: &ProjectDocument) -> Result<(), String> {
    for (label, value) in [
        ("Planned Start", Some(doc.input.project.planned_start.as_str())),
        ("Data Date", Some(doc.input.project.data_date.as_str())),
        ("Must Finish By", doc.input.project.must_finish_by.as_deref()),
        ("Forecast Start", doc.project_record.as_ref().and_then(|r| r.forecast_start.as_deref())),
    ] {
        // A project with neither a Planned Start nor a Data Date (the 25.12 release xf-no-project-dates) writes both blank.
        let undated = value.is_some_and(str::is_empty)
            && doc.input.project.planned_start.is_empty() && doc.input.project.data_date.is_empty()
            && matches!(label, "Planned Start" | "Data Date");
        if let Some(value) = value.filter(|_| !undated) {
            let parsed = NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M")
.map_err(|_| format!("{label}: use a valid YYYY-MM-DD HH:MM date"))?;
            if parsed.format("%Y-%m-%d %H:%M").to_string() != value {
                return Err(format!("{label}: use a valid YYYY-MM-DD HH:MM date"));
            }
        }
    }
    Ok(())
}

/// Refusals: the project ID and the project name fit the standard fields.
pub(super) fn check_ids(doc: &ProjectDocument) -> Result<(), String> {
    // The PROJECT table's project ID holds 40 characters (proj_short_name, 22.12 schema), the same limit SAM keeps for
    // every project ID; it was 20 here, so a project with a longer ID, or the ID-1 copy of a 20-character ID, could not be written.
    field(&doc.input.project.id, sam_domain::workspace::MAX_COMPAT_ID_CHARS, "XER Project ID")?;
    field(&doc.name, crate::MAX_WBS_NAME, "XER Project Name")
}

/// The activity numbering to write (the standard defaults when the document has none),
/// refusing control characters.
pub(super) fn numbering(doc: &ProjectDocument) -> Result<ActivityNumbering, String> {
    let numbering = doc.activity_numbering.clone().unwrap_or(ActivityNumbering {
        prefix: "A".into(),
        base: "1000".into(),
        step: "10".into(),
    });
    for (label, value) in [
        ("task_code_prefix", &numbering.prefix),
        ("task_code_base", &numbering.base),
        ("task_code_step", &numbering.step),
    ] {
        if value.chars().any(char::is_control) {
            return Err(format!("{label}: control characters cannot be exported"));
        }
    }
    Ok(numbering)
}

/// PROJECT.def_task_type for a project default Activity Type (Defaults tab).
fn task_type(activity_type: &str) -> Result<&'static str, String> {
    match activity_type {
        "task_dependent" => Ok("TT_Task"),
        "resource_dependent" => Ok("TT_Rsrc"),
        "level_of_effort" => Ok("TT_LOE"),
        other => Err(format!("Project default Activity Type {other:?} cannot be exported")),
    }
}

/// PROJECT.def_duration_type for a project default Duration Type.
fn duration_type(duration_type: &str) -> Result<&'static str, String> {
    match duration_type {
        "fixed_duration_and_units" => Ok("DT_FixedDUR2"),
        "fixed_duration" => Ok("DT_FixedDrtn"),
        // DURATION-TYPES-2: spellings from the 22.12 release install's data files.
        "fixed_units" => Ok("DT_FixedQty"),
        "fixed_units_per_time" => Ok("DT_FixedRate"),
        other => Err(format!("Project default Duration Type {other:?} cannot be exported")),
    }
}

/// PROJWBS.status_code of the project's root node: the project Status (General tab); every other WBS node carries its
/// Active project; Planned, Inactive and What-If are the codes the XML writer maps (WS_Planned, WS_Close,
/// confirmed against an export of each status.
pub(super) fn status_code(doc: &ProjectDocument) -> &'static str {
    use sam_domain::{project_record::{effective, ProjectStatus}, wbs_details::WbsStatus};
    match effective(doc).status {
        ProjectStatus::Planned => WbsStatus::Planned,
        ProjectStatus::Active => WbsStatus::Active,
        ProjectStatus::Inactive => WbsStatus::Inactive,
        ProjectStatus::WhatIf => WbsStatus::WhatIf,
    }
.xer_code()
}

pub(super) fn project(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let p = &ctx.doc.input;
    let numbering = &ctx.numbering;
    let record = sam_domain::project_record::effective(ctx.doc);
    // PROJECT.clndr_id is the project's default calendar: the one a new activity takes.
    let calendar = match record.defaults.calendar_id.as_deref() {
        Some(id) => *ctx.calendar_ids.get(id).ok_or_else(|| format!("Project default calendar {id:?} is not exported"))?,
        None => 1001,
    };
    // PROJECT.acct_id is the default cost account: the one a new expense takes.
    let account = match record.defaults.cost_account_id.as_deref() {
        Some(id) => super::accounts::exported_id(ctx, id)?.to_string(),
        None => String::new(),
    };
    let mut project = row![
        "proj_id"=>1000,"proj_short_name"=>p.project.id,"project_flag"=>"Y","acct_id"=>account,
        "clndr_id"=>calendar,"plan_start_date"=>p.project.planned_start,"last_recalc_date"=>p.project.data_date,
        "plan_end_date"=>p.project.must_finish_by.as_deref().unwrap_or(""),"fy_start_month_num"=>record.fiscal_start_month,
        "priority_num"=>record.leveling_priority,"critical_drtn_hr_cnt"=>ctx.doc.settings.critical_threshold_hours,"critical_path_type"=>if ctx.doc.settings.critical_method == "longest_path" { "CT_DrivPath" } else { "CT_TotFloat" },
        "def_duration_type"=>duration_type(&record.defaults.duration_type)?,"def_task_type"=>task_type(&record.defaults.activity_type)?,"def_complete_pct_type"=>match record.defaults.percent_complete_type.as_str() {
            "physical" => "CP_Phys",
            "units" => "CP_Units",
            _ => "CP_Drtn"
        },
        "task_code_base"=>numbering.base,"task_code_step"=>numbering.step,"task_code_prefix"=>numbering.prefix,"export_flag"=>"Y","loaded_scope_level"=>7
    ];
    // The project's Forecast Start (B01, SCH-23), only when it has one, so files without it are unchanged.
    if let Some(forecast) = record.forecast_start.as_deref() {
        project.push(("fcst_start_date", forecast.to_string()));
    }
    // "Add Actual to Remaining" (B09 follow-up), only when chosen, so other files are unchanged.
    if record.add_actual_to_remaining {
        project.push(("add_act_remain_flag", "Y".to_string()));
    }
    // Settings, Resources and Calculations tabs: the columns that differ from the standard new-project values.
    project.extend(crate::project_options_xer::non_default(&record.options));
    if let Some(rate) = record.default_rate_type {
        project.push(("def_rate_type", if rate == 1 { "COST_PER_QTY".into() } else { format!("COST_PER_QTY{rate}") }));
    }
    Ok(vec![project])
}

pub(super) fn schedoptions(ctx: &Ctx) -> Result<Vec<Record>, String> {
    // FLOAT-1 and EF-1: open-ended critical, start-to-start lag origin, progress mode, Expected Finish and the float
    // type are written as the project holds them. FT_FF is the standard Finish Float (fixtures/reference/380-exchange.xer).
    let s = &ctx.doc.settings;
    let yn = |b: bool| if b { "Y" } else { "N" };
    let mut options = row![
        "schedoptions_id"=>1,"proj_id"=>1000,"sched_outer_depend_type"=>if s.ignore_external_relationships { "SD_None" } else { "SD_Both" },
        "sched_open_critical_flag"=>yn(s.make_open_ended_critical),"sched_lag_early_start_flag"=>yn(s.start_to_start_lag_from == "early_start"),"sched_retained_logic"=>yn(s.progress_mode == "retained_logic"),
        "sched_setplantoforecast"=>yn(s.forecast_start_during_scheduling),"sched_float_type"=>match s.total_float_method.as_str() {
            "start_float" => "FT_SS",
            "finish_float" => match s.float_type_code.as_deref() {
                Some(code @ ("FT_Start" | "FT_Total")) => code,
                _ => "FT_FF",
            },
            _ => "FT_Min"
        },
        "sched_calendar_on_relationship_lag"=>match s.lag_calendar.as_str() {
            "successor" => "rcal_Successor",
            "project_default" => "rcal_ProjDefault",
            "twenty_four_hour" => "rcal_24Hour",
            _ => "rcal_Predecessor",
        },"sched_use_expect_end_flag"=>yn(s.use_expected_finish),
        "sched_progress_override"=>yn(s.progress_mode == "progress_override" || (s.progress_mode == "retained_logic" && s.progress_override_flag)),"sched_use_project_end_date_for_float"=>yn(s.float_end_date == "each_project"),
        "enable_multiple_longest_path_calc"=>if ctx.doc.settings.multiple_float_paths { "Y" } else { "N" }
    ];
    // The saved multiple float path settings (FP-3).
    options.extend(super::float_path_columns::schedoptions_columns(ctx));
    Ok(vec![options])
}
