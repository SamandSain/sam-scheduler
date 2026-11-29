//! Threshold tables: THRSPARM (the parameters in use) and PROJTHRS (SAM's thresholds), plus the
//! threshold link on PROJISSU rows that SAM generated (see `issue_link`).
//! Edited by: THRESHOLDS and any later threshold bundle.
//!
//! Source of the columns, lengths and not-null rules: The 22.12 release database schema retained under
//! the installed COMPAT_R2212_Database (ppmSchema.xml: PROJTHRS, THRSPARM, PROJISSU), not a
//! capture. The parameter names, kinds and the parameter list follow the standard 22.12 help ("Threshold
//! parameter definitions": Accounting Variance ($), Cost % of Planned (%), Cost Performance Index
//! (ratio), Cost Variance ($), Cost Variance Index (ratio), Duration % of Original (%), Finish Date
//! Variance (days), Free Float (days), Schedule Performance Index (ratio), Schedule Variance ($),
//! Schedule Variance Index (ratio), Start Date Variance (days), Total Float (days), Variance at
//! Completion ($)). The retained database holds no THRSPARM rows, so the parameter IDs here are
//! SAM's own numbering of that list, and the status, type and parameter-type spellings (`TS_*`,
//! `TM_*`) are NOT confirmed against an export: behaviour must confirm them,
//! whether maps a THRSPARM row by ID or by name, the stored unit of float and variance bounds
//! (SAM writes the bound in its own unit, hours or days), and the window text the standard behaviour accepts (SAM writes
//! its absolute `YYYY-MM-DD HH:MM`; the standard are expressions such as `DD - 10d`).
//!
//! Written columns: THRSPARM thresh_parm_id, seq_num, wbs_flag, task_flag, rsrc_flag,
//! thresh_parm_type, thresh_parm_name, thresh_field_name (blank), thresh_short_name; PROJTHRS
//! thresh_id, proj_id, obs_id (blank, as WBS and issue rows do), thresh_parm_id, status_code,
//! priority_type, thresh_type, wbs_id, track_view_id (blank), lo_parm_value, hi_parm_value,
//! window_start, window_end. Not carried (reported as a warning): the responsible user and owner
//! resource, the Tracking layout, the check and removal history, and the exact provenance records.
//!
//! A WBS-level threshold (detail WBS) writes thresh_type TM_WBS; an activity-level one TM_Task. The
//! TM_WBS spelling and status TS_Enable are the 25.12 release's own (capplan C04 c04-filled-export.xer); TM_Task and TS_Disable are SAM's parallel guesses.
//! schemacov5: TH_Ratio / TH_Drtn parameter types are also the standard (xer-checker CCA_R03 and the Harbour Pointe XER); the money / percent types are guessed.
//!
//! Refusals (before any byte is written): thresholds SAM cannot read and a threshold on a WBS that is
//! not exported.
use super::{Ctx, Record};
use sam_domain::thresholds::{self as th, Detail, Frac, Parameter, Status, Threshold};
use sam_domain::project_issues::IssuePriority;
use std::collections::BTreeSet;

const FIRST_THRESHOLD_ID: usize = 7001;

/// (SAM parameters, parameter ID, name, short name, kind). One parameter serves SAM's hour and
/// day forms of float and variance.
const COMPAT_PARAMETERS: [(&[Parameter], usize, &str, &str, &str); 14] = [
    (&[Parameter::AccountingVariance], 1, "Accounting Variance", "Acct Var", "money"),
    (&[Parameter::CostPercentOfPlanned], 2, "Cost % of Planned", "Cost % Plan", "percent"),
    (&[Parameter::CostPerformanceIndex], 3, "Cost Performance Index (CPI)", "CPI", "ratio"),
    (&[Parameter::CostVariance], 4, "Cost Variance (CV)", "CV", "money"),
    (&[Parameter::CostVarianceIndex], 5, "Cost Variance Index (CVI)", "CVI", "ratio"),
    (&[Parameter::DurationPercentOfOriginal], 6, "Duration % of Original", "Dur % Orig", "percent"),
    (&[Parameter::FinishVarianceHours, Parameter::FinishVarianceDays], 7, "Finish Date Variance", "Fin Var", "duration"),
    (&[Parameter::FreeFloatHours, Parameter::FreeFloatDays], 8, "Free Float", "FF", "duration"),
    (&[Parameter::SchedulePerformanceIndex], 9, "Schedule Performance Index (SPI)", "SPI", "ratio"),
    (&[Parameter::ScheduleVariance], 10, "Schedule Variance (SV)", "SV", "money"),
    (&[Parameter::ScheduleVarianceIndex], 11, "Schedule Variance Index (SVI)", "SVI", "ratio"),
    (&[Parameter::StartVarianceHours, Parameter::StartVarianceDays], 12, "Start Date Variance", "Start Var", "duration"),
    (&[Parameter::TotalFloatHours, Parameter::TotalFloatDays], 13, "Total Float", "TF", "duration"),
    (&[Parameter::VarianceAtCompletion], 14, "Variance at Completion (VAC)", "VAC", "money"),
];

fn compat_parameter(p: Parameter) -> &'static (&'static [Parameter], usize, &'static str, &'static str, &'static str) {
    COMPAT_PARAMETERS.iter().find(|(list, ..)| list.contains(&p)).expect("every SAM threshold parameter has an XER parameter")
}

/// The thresholds in the order the file writes them: Threshold ID without letter case.
fn ordered(ctx: &Ctx) -> Result<Vec<Threshold>, String> {
    if ctx.doc.thresholds.is_empty() {
        return Ok(Vec::new());
    }
    let mut found: Vec<Threshold> = th::edit_document(ctx.doc)
.map_err(|e| format!("XER export cannot carry the thresholds: {e}. Use SAM project (.sam.json) to keep them"))?
.into_iter()
.filter_map(|r| match r { th::Record::Threshold(t) => Some(t), _ => None })
.collect();
    found.sort_by_key(|t| t.id.to_ascii_lowercase());
    Ok(found)
}

/// The number of thresholds the XER will carry, for the export report.
pub(super) fn count(ctx: &Ctx) -> usize {
    ctx.doc.thresholds.iter().filter(|v| matches!(th::read_record(v), Ok(th::Record::Threshold(_)))).count()
}

/// True when SAM-only threshold data (history, provenance records, layout, owner, user) is dropped.
pub(super) fn drops_data(ctx: &Ctx) -> bool {
    ctx.doc.thresholds.iter().any(|v| match th::read_record(v) {
        Ok(th::Record::Threshold(t)) => t.tracking_layout.is_some() || t.responsible_user.is_some() || t.owner_resource_id.is_some(),
        Ok(_) => true,
        Err(_) => true,
    })
}

pub(super) fn thrsparm(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let used: BTreeSet<usize> = ordered(ctx)?.iter().map(|t| Parameter::parse(&t.parameter).map(|p| compat_parameter(p).1)).collect::<Result<_, _>>()?;
    Ok(COMPAT_PARAMETERS
.iter()
.filter(|(_, id, ..)| used.contains(id))
.map(|(_, id, name, short, kind)| {
            row![
                "thresh_parm_id"=>id,"seq_num"=>id,"wbs_flag"=>"N","task_flag"=>"Y","rsrc_flag"=>"N",
                "thresh_parm_type"=>match *kind { "ratio" => "TH_Ratio", "duration" => "TH_Drtn", other => other },"thresh_parm_name"=>name,"thresh_field_name"=>"","thresh_short_name"=>short
            ]
        })
.collect())
}

fn priority_type(priority: IssuePriority) -> &'static str {
    super::issue_tables::priority_type(priority)
}

pub(super) fn projthrs(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let thresholds = ordered(ctx)?;
    let mut rows = Vec::with_capacity(thresholds.len());
    let numbers = super::issue_tables::numbers(thresholds.iter().map(|t| t.id.as_str()), FIRST_THRESHOLD_ID);
    for (t, number) in thresholds.iter().zip(numbers) {
        let parameter = Parameter::parse(&t.parameter)?;
        let wbs = ctx
.wbs_ids
.get(t.wbs_id.as_str())
.ok_or_else(|| format!("Threshold {}: its WBS {} is not in the project", t.id, t.wbs_id))?;
        let (lower, upper) = t.bounds(parameter)?;
        let bound = |b: Option<Frac>| b.map(|f| f.decimal(4)).unwrap_or_default();
        let window = |text: Option<&String>| text.cloned().unwrap_or_default();
        rows.push(row![
            "thresh_id"=>number,"proj_id"=>1000,"obs_id"=>super::obs_table::of_or_project(ctx, &format!("threshold:{}", t.id)),"thresh_parm_id"=>compat_parameter(parameter).1,
            "status_code"=>if t.status == Status::Enabled { "TS_Enable" } else { "TS_Disable" },
            "priority_type"=>priority_type(t.priority),"thresh_type"=>if t.detail == Detail::Wbs { "TM_WBS" } else { "TM_Task" },"wbs_id"=>wbs,"track_view_id"=>"",
            "lo_parm_value"=>bound(lower),"hi_parm_value"=>bound(upper),
            "window_start"=>window(t.window.as_ref().and_then(|w| w.from.as_ref())),
            "window_end"=>window(t.window.as_ref().and_then(|w| w.to.as_ref()))
        ]);
    }
    Ok(rows)
}

/// What a PROJISSU row carries for an issue a threshold check generated.
pub(super) struct IssueLink {
    pub thresh_id: usize,
    pub parm_id: usize,
    pub value: String,
    pub lower: String,
    pub upper: String,
    /// The WBS element a WBS-level threshold generated the issue for.
    pub wbs: Option<String>,
}

/// The PROJISSU threshold columns for a generated issue, from its provenance record.
pub(super) fn issue_link(ctx: &Ctx, issue_id: &str) -> Result<Option<IssueLink>, String> {
    if ctx.doc.thresholds.is_empty() {
        return Ok(None);
    }
    let thresholds = ordered(ctx)?;
    for value in &ctx.doc.thresholds {
        let Ok(th::Record::Generated(g)) = th::read_record(value) else { continue };
        if !g.issue_id.eq_ignore_ascii_case(issue_id) {
            continue;
        }
        let at = thresholds.iter().position(|t| t.id == g.threshold_id).ok_or_else(|| format!("Issue {issue_id}: its threshold {} is missing", g.threshold_id))?;
        let parameter = Parameter::parse(&g.parameter)?;
        let number = |text: &str| Frac::parse_exact(text).map(|f| f.decimal(4)).unwrap_or_else(|| text.to_owned());
        let bound = |text: &Option<String>| text.clone().unwrap_or_default();
        return Ok(Some(IssueLink {
            thresh_id: super::issue_tables::numbers(thresholds.iter().map(|t| t.id.as_str()), FIRST_THRESHOLD_ID)[at],
            parm_id: compat_parameter(parameter).1,
            value: number(&g.value_hours),
            lower: bound(&g.lower),
            upper: bound(&g.upper),
            wbs: g.wbs_id.clone(),
        }));
    }
    Ok(None)
}
