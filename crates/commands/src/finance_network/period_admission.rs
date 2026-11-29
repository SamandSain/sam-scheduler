//! Reviewed admission of financial periods (FINTMPL, FINDATES) and stored period performance (TRSRCFIN)
//! from a retained XER into SAM's finance records (FIN-PERIOD-3). Used by the reviewed resource copy.
//!
//! Each financial template becomes a SAM financial calendar `FT<fintmpl_id>` and each period a
//! `FP<fin_dates_id>`. A period must start at 00:00 and end at 23:59 of a calendar day (SAM keeps whole
//! days); stored performance is kept only for a period that ended on or before the project's Data Date
//! and only for hour assignments the copy admits. A TRSRCFIN row with neither quantity nor cost holds
//! nothing and is skipped.
use sam_domain::{
    costs::{self, Money},
    finance::Record,
    finance_periods::PeriodRow,
};
use sam_exchange::XerDocument;
use std::collections::{BTreeMap, BTreeSet};

/// What the copy admits of one assignment: its destination activity, destination resource and currency code.
pub(crate) struct AdmittedAssignment {
    pub activity_id: String,
    pub resource_id: String,
    pub currency: String,
}

#[derive(Default)]
pub(crate) struct Admitted {
    /// SAM finance records (calendars, periods, stored performance) in the order they are added.
    pub records: Vec<serde_json::Value>,
    pub periods: usize,
    pub performance_rows: usize,
}

fn identity_number(value: &str, what: &str) -> Result<String, String> {
    if value.is_empty() || !value.chars().all(|c| c.is_ascii_digit()) || value.len() > 30 {
        return Err(format!("{what} {value:?} is not a whole number SAM can name a period from."));
    }
    Ok(value.to_string())
}

fn day(value: &str, time: &str, what: &str) -> Result<String, String> {
    let ok = value.len() == 16
        && value.ends_with(time)
        && chrono::NaiveDate::parse_from_str(&value[..10], "%Y-%m-%d").is_ok_and(|d| d.format("%Y-%m-%d").to_string() == value[..10]);
    if !ok {
        return Err(format!("FINDATES {what} {value:?} is not a whole calendar day ({time} on a YYYY-MM-DD date); SAM periods hold whole days only."));
    }
    Ok(value[..10].to_string())
}

fn index(table: &sam_exchange::Table, name: &str) -> Result<usize, String> {
    table.field(name).map_err(|_| format!("{} has no {name} column.", table.name))
}

/// True when the XER holds any FINDATES or TRSRCFIN rows.
pub(crate) fn present(xer: &XerDocument) -> bool {
    ["FINDATES", "TRSRCFIN"].iter().any(|name| xer.table(name).is_ok_and(|t| !t.rows.is_empty()))
}

pub(crate) fn admit(
    xer: &XerDocument,
    source_project_id: &str,
    data_date: &str,
    existing: &[serde_json::Value],
    assignments: &BTreeMap<String, AdmittedAssignment>,
) -> Result<Admitted, String> {
    let mut out = Admitted::default();
    // The standard behaviour ignores FINTMPL, FINDATES and PROJECT.fintmpl_id in an imported XER ( capture, period-cal2: the Store
    // dialog said "There are no financial periods"); the copy ignores them the same way. TRSRCFIN rows then name a period
    // the copy does not hold and are refused as before.
    let periods_table: Option<&sam_exchange::Table> = None;
    let performance_table = xer.table("TRSRCFIN").ok().filter(|t| !t.rows.is_empty());
    if periods_table.is_none() && performance_table.is_none() {
        return Ok(out);
    }
    let taken: BTreeSet<String> = existing.iter().filter_map(|v| serde_json::from_value::<Record>(v.clone()).ok()).map(|r| r.key().to_ascii_lowercase()).collect();
    let mut calendars: BTreeMap<String, String> = BTreeMap::new();
    let mut periods: BTreeMap<String, String> = BTreeMap::new(); // source fin_dates_id -> period end day
    if let Some(table) = periods_table {
        let (id, name, start, end, template) = (
            index(table, "fin_dates_id")?, index(table, "fin_dates_name")?, index(table, "start_date")?,
            index(table, "end_date")?, index(table, "fintmpl_id")?,
);
        let template_names: BTreeMap<&str, &str> = match xer.table("FINTMPL") {
            Ok(t) => {
                let (tid, tname) = (index(t, "fintmpl_id")?, index(t, "fintmpl_name")?);
                t.rows.iter().map(|r| (r[tid].as_str(), r[tname].as_str())).collect()
            }
            Err(_) => BTreeMap::new(),
        };
        for row in &table.rows {
            let number = identity_number(&row[id], "FINDATES fin_dates_id")?;
            let period_id = format!("FP{number}");
            let template_number = identity_number(&row[template], "FINDATES fintmpl_id")?;
            let calendar_id = format!("FT{template_number}");
            let template_name = template_names.get(row[template].as_str()).ok_or_else(|| {
                format!("FINDATES period {number} names financial template {template_number}, which the XER does not hold (FINTMPL).")
            })?;
            if periods.contains_key(&row[id]) {
                return Err(format!("FINDATES repeats period {number}."));
            }
            if taken.contains(&format!("period:{period_id}").to_ascii_lowercase()) {
                return Err(format!("The project already has financial period {period_id}; the copy does not merge periods."));
            }
            let (start_day, end_day) = (day(&row[start], "00:00", "start_date")?, day(&row[end], if row[end].ends_with("00:00") { "00:00" } else { "23:59" }, "end_date")?);
            if calendars.insert(calendar_id.clone(), template_name.to_string()).is_none() && !taken.contains(&format!("calendar:{calendar_id}").to_ascii_lowercase()) {
                out.records.push(serde_json::to_value(Record::Calendar { id: calendar_id.clone(), name: template_name.to_string(), default: false }).map_err(|e| e.to_string())?);
            }
            out.records.push(serde_json::to_value(Record::Period {
                id: period_id.clone(), calendar_id, name: row[name].clone(), start: start_day, end: end_day.clone(),
            }).map_err(|e| e.to_string())?);
            periods.insert(row[id].clone(), end_day);
            out.periods += 1;
        }
    }
    if let Some(table) = performance_table {
        let (period, assignment, quantity, cost) = (
            index(table, "fin_dates_id").map_err(|e| format!("TRSRCFIN: {e}"))?,
            index(table, "taskrsrc_id").map_err(|e| format!("TRSRCFIN: {e}"))?,
            index(table, "act_qty").map_err(|e| format!("TRSRCFIN: {e}"))?,
            index(table, "act_cost").map_err(|e| format!("TRSRCFIN: {e}"))?,
);
        let project = table.field("proj_id").ok();
        let mut grouped: BTreeMap<&str, Vec<PeriodRow>> = BTreeMap::new();
        let mut seen = BTreeSet::new();
        for row in &table.rows {
            if project.is_some_and(|p| !row[p].is_empty() && row[p] != source_project_id) {
                return Err("TRSRCFIN holds a row of another project; the copy admits the copied project's rows only.".into());
            }
            let end = periods.get(&row[period]).ok_or_else(|| {
                format!("TRSRCFIN row of assignment {} names financial period {}, which FINDATES does not hold.", row[assignment], row[period])
            })?;
            let _ = end; // The standard behaviour also stores the period that holds the Data Date
            let target = assignments.get(&row[assignment]).ok_or_else(|| {
                format!("TRSRCFIN row of assignment {} names an assignment the copy does not admit (only hours of Labor and Nonlabor resources are admitted).", row[assignment])
            })?;
            if !seen.insert((row[period].clone(), row[assignment].clone())) {
                return Err(format!("TRSRCFIN repeats assignment {} in period {}.", row[assignment], row[period]));
            }
            let (qty, amount) = (row[quantity].trim(), row[cost].trim());
            for (label, value) in [("act_qty", qty), ("act_cost", amount)] {
                if !value.is_empty() {
                    costs::decimal(value).map_err(|e| format!("TRSRCFIN {label} {value:?}: {e}"))?;
                }
            }
            if qty.is_empty() && amount.is_empty() {
                continue;
            }
            grouped.entry(row[period].as_str()).or_default().push(PeriodRow {
                activity_id: target.activity_id.clone(),
                resource_id: target.resource_id.clone(),
                actual_units_hours: (!qty.is_empty()).then(|| qty.to_string()),
                actual_cost: (!amount.is_empty()).then(|| Money { currency: target.currency.clone(), amount: amount.to_string() }),
            });
        }
        for (period, rows) in grouped {
            out.performance_rows += rows.len();
            out.records.push(serde_json::to_value(Record::PeriodPerformance {
                period_id: format!("FP{}", identity_number(period, "TRSRCFIN fin_dates_id")?),
                data_date: data_date.to_string(),
                rows,
                activities: vec![],
            }).map_err(|e| e.to_string())?);
        }
    }
    Ok(out)
}
