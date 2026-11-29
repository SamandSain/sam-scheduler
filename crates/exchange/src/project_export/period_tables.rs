//! Financial period tables: FINTMPL (SAM's financial calendars), FINDATES (their periods) and TRSRCFIN
//! (stored period performance per resource assignment). Edited by: FIN-PERIOD-3 and any later period bundle.
//!
//! Source of the columns, lengths and not-null rules: The 22.12 release database schema retained under the
//! columns: FINTMPL fintmpl_id, fintmpl_name (255), default_flag; FINDATES fin_dates_id, fin_dates_name (60),
//! start_date, end_date, fintmpl_id; TRSRCFIN fin_dates_id, taskrsrc_id, task_id, proj_id, act_qty, act_cost.
//! SAM's inclusive whole-date period ends are written as `YYYY-MM-DD 00:00` (start) and `YYYY-MM-DD 23:59`
//! (end). The IDs (template 7001 up, period 9001 up) are SAM's own numbering; no template is marked
//! default. NOT confirmed against an export: whether the standard behaviour accepts SAM's IDs and template rows, how it
//! spells the period end time, and whether it keeps act_qty in hours and act_cost in the export currency.
//!
//! Refusals (before any byte is written): a period name over 60 characters, stored performance for an
//! assignment that is not exported, and a cost in another currency than the export's.
use super::{Ctx, Record};
use sam_domain::finance::{self, Record as Finance};
use std::collections::BTreeMap;

const FIRST_TEMPLATE_ID: usize = 7001;
const FIRST_PERIOD_ID: usize = 9001;
const MAX_PERIOD_NAME: usize = 60;

struct Periods<'a> {
    /// (calendar id, calendar name) in the order the file writes them.
    calendars: Vec<(&'a str, &'a str)>,
    /// (period id, name, start, end, calendar id), by calendar then start date then ID.
    periods: Vec<(&'a str, &'a str, &'a str, &'a str, &'a str)>,
    defaults: Vec<&'a str>,
}

fn read(ctx: &Ctx) -> Result<Vec<Finance>, String> {
    if ctx.doc.finance.is_empty() {
        return Ok(Vec::new());
    }
    finance::read(ctx.doc).map_err(|e| format!("XER export cannot carry the financial periods: {e}. Use SAM project (.sam.json) to keep them"))
}

fn periods(records: &[Finance]) -> Periods<'_> {
    let mut calendars: Vec<(&str, &str)> = records
.iter()
.filter_map(|r| match r { Finance::Calendar { id, name, .. } => Some((id.as_str(), name.as_str())), _ => None })
.collect();
    // The standard behaviour exports only the calendar its project uses ( capture, period-cal2); once a period is stored that is the
    // calendar of the stored periods, before that every calendar is written.
    let stored_calendars: Vec<&str> = records
.iter()
.filter_map(|r| match r {
            Finance::PeriodPerformance { period_id, .. } => records.iter().find_map(|p| match p {
                Finance::Period { id, calendar_id, .. } if id == period_id => Some(calendar_id.as_str()),
                _ => None,
            }),
            _ => None,
        })
.collect();
    let defaults: Vec<&str> = records.iter().filter_map(|r| match r { Finance::Calendar { id, default: true, .. } => Some(id.as_str()), _ => None }).collect();
    if !stored_calendars.is_empty() {
        calendars.retain(|(id, _)| stored_calendars.contains(id));
    } else if !defaults.is_empty() {
        calendars.retain(|(id, _)| defaults.contains(id)); // a project without stored periods uses the default calendar
    }
    calendars.sort_by_key(|(id, _)| id.to_ascii_lowercase());
    let calendar_at = |id: &str| calendars.iter().position(|(c, _)| *c == id).unwrap_or(usize::MAX);
    let mut found: Vec<_> = records
.iter()
.filter_map(|r| match r {
            Finance::Period { id, calendar_id, name, start, end } => Some((id.as_str(), name.as_str(), start.as_str(), end.as_str(), calendar_id.as_str())),
            _ => None,
        })
.collect();
    found.sort_by(|a, b| (calendar_at(a.4), a.2, a.0.to_ascii_lowercase()).cmp(&(calendar_at(b.4), b.2, b.0.to_ascii_lowercase())));
    Periods { calendars, periods: found, defaults }
}

/// The number of financial periods the XER will carry, for the export report.
pub(super) fn count(ctx: &Ctx) -> usize {
    ctx.doc.finance.iter().filter(|v| v["kind"] == "sam_financial_period_v1").count()
}

/// The number of stored period performance rows the XER will carry.
pub(super) fn performance_rows(ctx: &Ctx) -> usize {
    ctx.doc
.finance
.iter()
.filter(|v| v["kind"] == "sam_period_performance_v1")
.filter_map(|v| v["rows"].as_array().map(Vec::len))
.sum()
}

pub(super) fn fintmpl(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let records = read(ctx)?;
    let all = periods(&records);
    Ok(all
.calendars
.iter()
.enumerate()
.map(|(i, (id, name))| row!["fintmpl_id" => FIRST_TEMPLATE_ID + i, "fintmpl_name" => name, "default_flag" => if all.defaults.contains(id) { "Y" } else { "N" }])
.collect())
}

/// The periods that hold stored performance.
fn stored_periods<'a>(records: &'a [Finance]) -> BTreeMap<&'a str, bool> {
    records
.iter()
.filter_map(|r| match r {
            Finance::PeriodPerformance { period_id, rows, activities, .. } => Some((period_id.as_str(), !rows.is_empty() || !activities.is_empty())),
            _ => None,
        })
.collect()
}

pub(super) fn findates(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let records = read(ctx)?;
    let all = periods(&records);
    let stored = stored_periods(&records);
    let mut rows = Vec::with_capacity(all.periods.len());
    for (i, (id, name, start, end, calendar)) in all.periods.iter().enumerate() {
        if !stored.get(id).copied().unwrap_or(false) {
            continue;
        }
        if name.chars().count() > MAX_PERIOD_NAME {
            return Err(format!("Financial period {id}: XER holds a period name of up to {MAX_PERIOD_NAME} characters; shorten it or use SAM project (.sam.json)"));
        }
        let template = all.calendars.iter().position(|(c, _)| c == calendar).ok_or_else(|| format!("Financial period {id}: its financial calendar {calendar} is missing"))?;
        rows.push(row![
            "fin_dates_id" => FIRST_PERIOD_ID + i, "fin_dates_name" => name,
            "start_date" => format!("{start} 00:00"), "end_date" => format!("{end} 00:00"),
            "fintmpl_id" => FIRST_TEMPLATE_ID + template
        ]);
    }
    Ok(rows)
}

fn get<'a>(row: &'a Record, key: &str) -> Option<&'a str> {
    row.iter().find(|(k, _)| *k == key).map(|(_, v)| v.as_str())
}

pub(super) fn trsrcfin(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let records = read(ctx)?;
    let all = periods(&records);
    let period_ids: BTreeMap<&str, usize> = all.periods.iter().enumerate().map(|(i, p)| (p.0, FIRST_PERIOD_ID + i)).collect();
    let currency = ctx.resources.currency.first().and_then(|r| get(r, "curr_short_name")).unwrap_or_default();
    let resource_numbers: BTreeMap<&str, &str> = ctx
.resources
.resources
.iter()
.filter_map(|r| Some((get(r, "rsrc_short_name")?, get(r, "rsrc_id")?)))
.collect();
    let mut stored: Vec<(&str, &str, &[sam_domain::finance_periods::PeriodRow])> = records
.iter()
.filter_map(|r| match r {
            Finance::PeriodPerformance { period_id, data_date, rows, .. } => Some((period_id.as_str(), data_date.as_str(), rows.as_slice())),
            _ => None,
        })
.collect();
    stored.sort_by_key(|(id, ..)| period_ids.get(id).copied().unwrap_or(usize::MAX));
    let mut out = Vec::new();
    for (period, _, rows) in stored {
        let fin_dates_id = period_ids.get(period).ok_or_else(|| format!("Stored performance of period {period}: the period is missing"))?;
        for row in rows {
            let task = ctx.task_ids.get(row.activity_id.as_str()).map(ToString::to_string);
            let assignment = task.as_deref().zip(resource_numbers.get(row.resource_id.as_str())).and_then(|(task, resource)| {
                ctx.resources.assignments.iter().find(|a| get(a, "task_id") == Some(task) && get(a, "rsrc_id") == Some(*resource))
            });
            let (Some(task), Some(assignment)) = (task, assignment) else {
                return Err(format!(
                    "Stored performance of period {period}: activity {} has no exported assignment of resource {}; use SAM project (.sam.json) to keep it",
                    row.activity_id, row.resource_id
));
            };
            if let Some(cost) = &row.actual_cost {
                if cost.currency != currency {
                    return Err(format!(
                        "Stored performance of period {period}: the cost of {} on {} is in {} but the export currency is {currency}; XER holds one currency per file",
                        row.resource_id, row.activity_id, cost.currency
));
                }
            }
            out.push(row![
                "fin_dates_id" => fin_dates_id, "taskrsrc_id" => get(assignment, "taskrsrc_id").unwrap_or_default(),
                "task_id" => task, "proj_id" => 1000,
                "act_qty" => row.actual_units_hours.clone().unwrap_or_default(),
                "act_cost" => row.actual_cost.as_ref().map(|m| m.amount.clone()).unwrap_or_default()
            ]);
        }
    }
    Ok(out)
}

/// TASKFIN (the 25.12 release): one row per activity and stored period, in the standard column order. The activity is looked up in the
/// exported tasks; a stored activity that is not exported refuses the export (as TRSRCFIN does).
pub(super) fn taskfin(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let records = read(ctx)?;
    let all = periods(&records);
    let period_ids: BTreeMap<&str, usize> = all.periods.iter().enumerate().map(|(i, p)| (p.0, FIRST_PERIOD_ID + i)).collect();
    let mut stored: Vec<(&str, &[sam_domain::finance_periods::ActivityRow])> = records
.iter()
.filter_map(|r| match r {
            Finance::PeriodPerformance { period_id, activities, .. } => Some((period_id.as_str(), activities.as_slice())),
            _ => None,
        })
.collect();
    stored.sort_by_key(|(id, ..)| period_ids.get(id).copied().unwrap_or(usize::MAX));
    let mut out = Vec::new();
    for (period, activities) in stored {
        let fin_dates_id = period_ids.get(period).ok_or_else(|| format!("Stored performance of period {period}: the period is missing"))?;
        for a in activities {
            let task = ctx.task_ids.get(a.activity_id.as_str()).ok_or_else(|| format!("Stored performance of period {period}: activity {} is not exported", a.activity_id))?;
            out.push(row![
                "fin_dates_id" => fin_dates_id, "task_id" => task, "proj_id" => 1000,
                "act_work_qty" => a.act_work_qty.clone(), "act_work_cost" => a.act_work_cost.clone(),
                "act_equip_qty" => a.act_equip_qty.clone(), "act_equip_cost" => a.act_equip_cost.clone(),
                "act_mat_cost" => a.act_mat_cost.clone(), "act_expense_cost" => a.act_expense_cost.clone(),
                "bcwp" => a.bcwp.clone(), "perfm_work_qty" => a.perfm_work_qty.clone(),
                "bcws" => a.bcws.clone(), "sched_work_qty" => a.sched_work_qty.clone()
            ]);
        }
    }
    Ok(out)
}

const FIRST_WBSRSRC_ID: usize = 5001;

/// The WBS resource quantity records in write order (key without letter case).
fn wbs_quantities(ctx: &Ctx) -> Result<Vec<Finance>, String> {
    let mut found: Vec<Finance> = read(ctx)?.into_iter().filter(|r| matches!(r, Finance::WbsResourceQty { .. })).collect();
    found.sort_by_key(|r| r.key().to_ascii_lowercase());
    Ok(found)
}

/// The number of WBS resource quantity buckets the XER will carry, for the export report.
pub(super) fn wbs_quantity_rows(ctx: &Ctx) -> usize {
    ctx.doc
.finance
.iter()
.filter(|v| v["kind"] == "sam_wbs_resource_qty_v1")
.filter_map(|v| v["rows"].as_array().map(Vec::len))
.sum()
}

/// WBSRSRC (X7): one row per WBS/resource-or-role quantity record, the join WBSRSRC_QTY.wbsrsrc_id names. Only the
/// columns the standard 26.4 database schema marks required are written, plus resource or role. Whether the standard behaviour reads a
/// WBSRSRC table from an XER at all is NOT confirmed (the database XER data map lists WBSRSRC_QTY without its join).
pub(super) fn wbsrsrc(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let mut rows = Vec::new();
    for (i, record) in wbs_quantities(ctx)?.iter().enumerate() {
        let Finance::WbsResourceQty { wbs_id, resource_id, role_id, .. } = record else { continue };
        let wbs = ctx.wbs_ids.get(wbs_id.as_str()).ok_or_else(|| format!("WBS quantity: WBS {wbs_id} is not in the project"))?;
        let number = |list: &[Record], name_key: &str, id_key: &str, name: &Option<String>, what: &str| -> Result<String, String> {
            match name {
                None => Ok(String::new()),
                Some(name) => list
.iter()
.find(|r| get(r, name_key) == Some(name.as_str()))
.and_then(|r| get(r, id_key))
.map(str::to_owned)
.ok_or_else(|| format!("WBS quantity of {wbs_id}: the {what} {name} is not exported")),
            }
        };
        let rsrc = number(&ctx.resources.resources, "rsrc_short_name", "rsrc_id", resource_id, "resource")?;
        let role = number(&ctx.resources.roles, "role_short_name", "role_id", role_id, "role")?;
        rows.push(row![
            "wbsrsrc_id" => FIRST_WBSRSRC_ID + i, "wbs_id" => wbs, "rsrc_id" => rsrc, "proj_id" => 1000,
            "committed_flag" => "N", "auto_compute_dates_flag" => "N", "role_id" => role
        ]);
    }
    Ok(rows)
}

/// WBSRSRC_QTY (X7): the seven columns the standard data map lists plus `wbsrsrc_id`, the parent key of the standard 26.4 schema.
/// Bucket dates are written `YYYY-MM-DD 00:00`. A bucket's own source cells (file IDs, unfamiliar columns) stay in
/// SAM's record and are not written. Unverified against an export: the date spelling, the meaning of the two
/// financial buckets, and zero versus blank.
pub(super) fn wbsrsrc_qty(ctx: &Ctx) -> Result<Vec<Record>, String> {
    let records = read(ctx)?;
    let all = periods(&records);
    let period_ids: BTreeMap<&str, usize> = all.periods.iter().enumerate().map(|(i, p)| (p.0, FIRST_PERIOD_ID + i)).collect();
    let mut rows = Vec::new();
    for (i, record) in wbs_quantities(ctx)?.iter().enumerate() {
        let Finance::WbsResourceQty { rows: buckets, .. } = record else { continue };
        // A bucket linked to a SAM period gets that period's exported ID. One that came from a file without a link
        // goes back with the file's own `fin_dates_id` (opaque: it may name no exported FINDATES row).
        let period = |p: &Option<String>, b: &sam_domain::finance::WbsQtyRow, column: &str| -> Result<String, String> {
            match p {
                None => Ok(b.source.get(column).cloned().unwrap_or_default()),
                Some(p) => period_ids.get(p.as_str()).map(ToString::to_string).ok_or_else(|| format!("WBS quantity: financial period {p} is missing")),
            }
        };
        for b in buckets {
            rows.push(row![
                "wbsrsrc_id" => FIRST_WBSRSRC_ID + i,
                "fin_dates_id1" => period(&b.period_id1, b, "fin_dates_id1")?, "fin_dates_id2" => period(&b.period_id2, b, "fin_dates_id2")?,
                "fin_qty1" => b.qty1.clone().unwrap_or_default(), "fin_qty2" => b.qty2.clone().unwrap_or_default(),
                "month_start" => format!("{} 00:00", b.month_start), "qty" => b.qty,
                "week_start" => format!("{} 00:00", b.week_start)
            ]);
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_ids_are_fixed_by_the_schema() {
        assert_eq!(MAX_PERIOD_NAME, 60);
        assert_eq!((FIRST_TEMPLATE_ID, FIRST_PERIOD_ID), (7001, 9001));
    }
}
