//! Stored period performance: the actual units and actual cost of each resource assignment that
//! accrued during one financial period. SAM's own specification (the 22.12 release "Store Period
//! Performance" help, the database documentation, not an observed capture): the figures are explicit,
//! exact and immutable once stored; a period is stored from the assignments' current actuals minus
//! what earlier stored periods of the same financial calendar already hold. No FX, no rounding,
//! no automatic posting, no inference for assignments that carry no actual.
use crate::costs::Money;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// One assignment's actuals for the stored period; `None` means the assignment held no explicit
/// value at storing time (never an inferred zero).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeriodRow {
    pub activity_id: String,
    pub resource_id: String,
    pub actual_units_hours: Option<String>,
    pub actual_cost: Option<Money>,
}

/// One activity's period figures (the standard TASKFIN row): this period's actual units and cost by kind, the
/// actual expense cost, and the earned (`bcwp`, `perfm_work_qty`) and planned (`bcws`, `sched_work_qty`)
/// value this period. All are decimal text; a value is "this period" (current cumulative minus what the
/// earlier stored periods of the calendar hold). Only an activity with a non-zero value is stored.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivityRow {
    pub activity_id: String,
    pub act_work_qty: String,
    pub act_work_cost: String,
    pub act_equip_qty: String,
    pub act_equip_cost: String,
    pub act_mat_cost: String,
    pub act_expense_cost: String,
    pub bcwp: String,
    pub perfm_work_qty: String,
    pub bcws: String,
    pub sched_work_qty: String,
}

impl ActivityRow {
    pub const FIELDS: [&'static str; 10] = [
        "act_work_qty", "act_work_cost", "act_equip_qty", "act_equip_cost", "act_mat_cost",
        "act_expense_cost", "bcwp", "perfm_work_qty", "bcws", "sched_work_qty",
    ];
    pub fn values(&self) -> [&String; 10] {
        [&self.act_work_qty, &self.act_work_cost, &self.act_equip_qty, &self.act_equip_cost, &self.act_mat_cost,
         &self.act_expense_cost, &self.bcwp, &self.perfm_work_qty, &self.bcws, &self.sched_work_qty]
    }
    pub fn values_mut(&mut self) -> [&mut String; 10] {
        [&mut self.act_work_qty, &mut self.act_work_cost, &mut self.act_equip_qty, &mut self.act_equip_cost, &mut self.act_mat_cost,
         &mut self.act_expense_cost, &mut self.bcwp, &mut self.perfm_work_qty, &mut self.bcws, &mut self.sched_work_qty]
    }
}

/// The cumulative figures of the project as they stand now, read by the Session from the calculated
/// project (see `commands::period_figures`); the engine subtracts the earlier stored periods.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Figures {
    pub activities: Vec<ActivityRow>,
    pub rows: Vec<PeriodRow>,
}

/// The 25.12 release's words.
pub const DELETE_STORED_REFUSAL: &str = "The selected financial period(s) has one or more activities or resource assignments with stored period performance details. The financial period(s) will not be deleted.";
pub const DELETE_CONFIRM: &str = "Are you sure you want to delete the selected financial period(s)? This cannot be undone.";
pub const GAPS: &str = "Gaps between financial periods are not supported.";

/// Whether any calendar's periods leave a day between one period's end and the next one's start.
pub fn has_gaps(records: &[crate::finance::Record]) -> bool {
    use crate::finance::Record;
    let mut by_calendar: std::collections::BTreeMap<&str, Vec<(&str, &str)>> = std::collections::BTreeMap::new();
    for r in records {
        if let Record::Period { calendar_id, start, end, .. } = r {
            by_calendar.entry(calendar_id).or_default().push((start, end));
        }
    }
    by_calendar.values_mut().any(|list| {
        list.sort();
        list.windows(2).any(|w| {
            match (chrono::NaiveDate::parse_from_str(w[0].1, "%Y-%m-%d"), chrono::NaiveDate::parse_from_str(w[1].0, "%Y-%m-%d")) {
                (Ok(end), Ok(start)) => start > end + chrono::Duration::days(1),
                _ => false,
            }
        })
    })
}

pub const DATE_TIME: &str = "%Y-%m-%d %H:%M";

/// Civil date part (YYYY-MM-DD) of a validated Data Date.
pub fn data_date_day(data_date: &str) -> Result<String, String> {
    let at = chrono::NaiveDateTime::parse_from_str(data_date, DATE_TIME)
.map_err(|_| "Stored performance Data Date requires YYYY-MM-DD HH:MM")?;
    if at.format(DATE_TIME).to_string() != data_date {
        return Err("Stored performance Data Date requires YYYY-MM-DD HH:MM".into());
    }
    Ok(data_date[..10].to_string())
}

/// Structural and reference checks for one stored period record. `period` is the referenced
/// period's (calendar id, end date), found by the caller in the same document.
pub fn validate_record(
    period_id: &str,
    data_date: &str,
    rows: &[PeriodRow],
    period: Option<(&str, &str)>,
) -> Result<(), String> {
    let Some((_, end)) = period else {
        return Err(format!(
            "Stored period performance references unknown financial period {period_id}; remove the stored performance before deleting the period"
));
    };
    let _ = (end, data_date_day(data_date)?); // The standard behaviour also stores the period that holds the Data Date ( capture)
    let mut seen = BTreeSet::new();
    for r in rows {
        if r.activity_id.is_empty() || r.resource_id.is_empty() || r.activity_id.len() > 40 || r.resource_id.len() > 40 {
            return Err("Stored period performance rows need activity and resource IDs of 1-40 characters".into());
        }
        if !seen.insert((&r.activity_id, &r.resource_id)) {
            return Err("Stored period performance repeats an activity and resource".into());
        }
        if r.actual_units_hours.is_none() && r.actual_cost.is_none() {
            return Err("Stored period performance rows need an actual value; absence is not stored".into());
        }
        if let Some(u) = &r.actual_units_hours {
            crate::costs::decimal(u)?;
        }
        if let Some(m) = &r.actual_cost {
            m.validate()?;
        }
    }
    Ok(())
}

/// Validate every stored record of a document: the same calendar must not hold a later period
/// stored with an earlier Data Date than an earlier period (stores happen in period order).
pub fn validate_order(stored: &[(&str, &str, &str)]) -> Result<(), String> {
    // (calendar id, period end, data date), any order
    let mut v: Vec<_> = stored.to_vec();
    v.sort();
    for w in v.windows(2) {
        if w[0].0 == w[1].0 && w[0].2 > w[1].2 {
            return Err("A later financial period was stored with an earlier Data Date; store periods in order".into());
        }
    }
    Ok(())
}
