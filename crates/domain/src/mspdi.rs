use crate::{costs::Money, dated_costs::DatedPrice, schedule::DatedCalendarOverride};
use chrono::{Datelike, Days, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rate {
    pub table: u8,
    pub from: Option<String>,
    pub to: Option<String>,
    pub standard: Option<String>,
    pub standard_format: Option<u8>,
    pub overtime: Option<String>,
    pub overtime_format: Option<u8>,
    pub per_use: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RateSheet {
    pub currency: String,
    pub standard: Option<String>,
    pub standard_format: Option<u8>,
    pub overtime: Option<String>,
    pub overtime_format: Option<u8>,
    pub per_use: Option<String>,
    pub rows: Vec<Rate>,
}

fn timestamp(raw: &str) -> Result<NaiveDateTime, String> {
    raw.parse().map_err(|_| format!("Invalid Microsoft Project rate timestamp {raw:?}"))
}

impl RateSheet {
    pub fn validate(&self) -> Result<(), String> {
        let mut tables = BTreeMap::<u8, Vec<(Option<NaiveDateTime>, Option<NaiveDateTime>)>>::new();
        for row in &self.rows {
            if row.table > 4 {
                return Err(format!("Microsoft Project rate table {} is outside A–E", row.table));
            }
            let from = row.from.as_deref().map(timestamp).transpose()?;
            let to = row.to.as_deref().map(timestamp).transpose()?;
            if from.zip(to).is_some_and(|(from, to)| to <= from) {
                return Err("Microsoft Project rate interval must end after it starts".into());
            }
            tables.entry(row.table).or_default().push((from, to));
            for amount in [&row.standard, &row.overtime, &row.per_use] {
                valid_rate_amount(amount.as_deref())?;
            }
        }
        for rows in tables.values_mut() {
            rows.sort_by_key(|(from, _)| *from);
            for adjacent in rows.windows(2) {
                let [(previous_from, previous_to), (next_from, _)] = adjacent else { unreachable!() };
                if previous_from == next_from || next_from.is_none() || previous_to > next_from {
                    return Err("Overlapping Microsoft Project rates in one table".into());
                }
            }
        }
        for amount in [&self.standard, &self.overtime, &self.per_use] {
            valid_rate_amount(amount.as_deref())?;
        }
        Money { currency: self.currency.clone(), amount: "0".into() }.validate()
    }

    /// Merge the independent sheets on their effective boundaries for SAM's dated price types.
    /// Missing alternates stay unknown. The exact MSPDI row and rate units are kept separately.
    pub fn hourly_prices(&self) -> Result<Vec<DatedPrice>, String> {
        self.validate()?;
        if self.rows.is_empty() {
            return Ok(Vec::new());
        }
        let floor = timestamp("1984-01-01T00:00:00")?;
        let mut series: [Vec<(NaiveDateTime, Option<NaiveDateTime>, &Rate)>; 5] = Default::default();
        let mut boundaries = BTreeSet::new();
        for row in &self.rows {
            let from = row.from.as_deref().map(timestamp).transpose()?.unwrap_or(floor);
            let to = row.to.as_deref().map(timestamp).transpose()?;
            if from.and_utc().timestamp() % 60 != 0 {
                // Subminute boundaries cannot be represented by the dated price engine.
                return Ok(Vec::new());
            }
            series[usize::from(row.table)].push((from, to, row));
            boundaries.insert(from);
            if let Some(to) = to.filter(|to| *to < timestamp("2049-12-31T00:00:00").expect("fixed date")) {
                if to.and_utc().timestamp() % 60 != 0 {
                    return Ok(Vec::new());
                }
                boundaries.insert(to);
            }
        }
        for table in &mut series {
            table.sort_by_key(|(from, _, _)| *from);
        }
        let mut prices = Vec::new();
        for effective in boundaries {
            let price = |table: usize| {
                let table_rows = &series[table];
                let exact = table_rows.partition_point(|(from, _, _)| *from <= effective)
.checked_sub(1)
.and_then(|i| {
                        let (_, to, row) = table_rows[i];
                        to.is_none_or(|to| to > effective).then_some(row)
                    });
                if let Some(row) = exact {
                    self.hourly(row.standard.as_deref(), row.standard_format)
                } else if table == 0 && table_rows.is_empty() {
                    self.hourly(self.standard.as_deref(), self.standard_format)
                } else {
                    None
                }
            };
            let Some(standard) = price(0) else {
                // A SAM dated row requires a known primary rate.
                return Ok(Vec::new());
            };
            let mut row = DatedPrice::single(effective.format("%Y-%m-%d %H:%M").to_string(), standard);
            row.other_prices = (1..5).map(price).collect();
            prices.push(row);
        }
        Ok(prices)
    }

    pub fn sam_prices(&self, kind: crate::workspace::ResourceType) -> Result<(Option<Money>, Vec<DatedPrice>), String> {
        self.validate()?;
        if kind != crate::workspace::ResourceType::Labor {
            return Ok((None, Vec::new()));
        }
        let flat = |amount: Option<&str>, format| self.hourly(amount, format).filter(|m| m.amount != "0");
        // One price for all time (1984 to 2049 or later) is no price with a date.
        let always = |row: &Rate| row.from.as_deref().is_none_or(|d| d < "1984-01-02") && row.to.as_deref().is_none_or(|d| d > "2049-01-01");
        match self.rows.as_slice() {
            [] => Ok((flat(self.standard.as_deref(), self.standard_format), Vec::new())),
            [row] if row.table == 0 && always(row) => Ok((flat(row.standard.as_deref(), row.standard_format), Vec::new())),
            _ => Ok((None, self.hourly_prices()?)),
        }
    }

    /// Price one working interval in the selected sheet. A boundary inside the
    /// interval is left unpriced because SAM allocates by the whole hour here.
    pub fn hourly_for_interval(
        &self, price_type: u8, at: NaiveDateTime, end: NaiveDateTime,
) -> Result<(Option<String>, Option<Money>), String> {
        let floor = timestamp("1984-01-01T00:00:00")?;
        let mut found_table = false;
        let mut selected = None;
        for rate in self.rows.iter().filter(|rate| rate.table + 1 == price_type) {
            found_table = true;
            let from = rate.from.as_deref().map(timestamp).transpose()?.unwrap_or(floor);
            let to = rate.to.as_deref().map(timestamp).transpose()?;
            if at < from && from < end || to.is_some_and(|to| at < to && to < end) {
                return Ok((None, None));
            }
            if from <= at && to.is_none_or(|to| at < to)
                && selected.as_ref().is_none_or(|(effective, _)| from > *effective)
            {
                selected = Some((from, rate));
            }
        }
        if let Some((from, rate)) = selected {
            return Ok((Some(from.format("%Y-%m-%d %H:%M").to_string()),
                self.hourly(rate.standard.as_deref(), rate.standard_format)));
        }
        let fallback = (price_type == 1 && !found_table)
.then(|| self.hourly(self.standard.as_deref(), self.standard_format)).flatten();
        Ok((None, fallback))
    }

    fn hourly(&self, amount: Option<&str>, format: Option<u8>) -> Option<Money> {
        // The file keeps every price of work for an hour; the format (1 minute to 7 year) only says how the person sees it, so 400 a day is
        // there as 50. 8 is a material's price for its own unit.
        if format.is_some_and(|unit| !(1..=7).contains(&unit)) {
            return None;
        }
        let amount = amount?;
        let amount = if amount.contains('.') { amount.trim_end_matches('0').trim_end_matches('.') } else { amount };
        let amount = amount.trim_start_matches('+');
        let amount = if amount.starts_with('.') { format!("0{amount}") } else { amount.to_owned() };
        let money = Money { currency: self.currency.clone(), amount };
        money.validate().ok().map(|_| money)
    }
}

fn valid_rate_amount(amount: Option<&str>) -> Result<(), String> {
    if let Some(amount) = amount {
        let n: f64 = amount.parse().map_err(|_| "Invalid Microsoft Project rate or cost")?;
        if !n.is_finite() || n < 0.0 {
            return Err("Microsoft Project rate or cost must be finite and nonnegative".into());
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exception {
    pub name: Option<String>,
    pub from: String,
    pub to: String,
    pub entered_by_occurrences: bool,
    pub occurrences: Option<u32>,
    pub kind: Option<u8>,
    pub interval: Option<u32>,
    pub weekdays: Option<u8>,
    pub month: Option<u8>,
    pub position: Option<u8>,
    pub item: Option<u8>,
    pub month_day: Option<u8>,
    pub shifts: Vec<[String; 2]>,
}

impl Exception {
    pub fn days(&self) -> Result<Vec<NaiveDate>, String> {
        let from = timestamp(&self.from)?.date();
        let to = timestamp(&self.to)?.date();
        let interval = i64::from(self.interval.unwrap_or(1));
        let kind = self.kind.unwrap_or(1);
        let mask = self.weekdays.unwrap_or(0);
        let month = u32::from(self.month.unwrap_or(0));
        let month_day = u32::from(self.month_day.unwrap_or(1));
        let position = self.position.unwrap_or(0);
        let item = self.item.unwrap_or(0);
        if to < from || (to - from).num_days() > 36_600 || interval == 0
            || !(1..=7).contains(&kind)
            || (kind == 6 && !(1..=127).contains(&mask))
            || (matches!(kind, 2 | 3) && month > 11)
            || (matches!(kind, 2 | 4) && !(1..=31).contains(&month_day))
            || (matches!(kind, 3 | 5) && (position > 4 || item > 9))
            || self.entered_by_occurrences && self.occurrences.unwrap_or(0) == 0
        {
            return Err("Invalid Microsoft Project exception recurrence or bounds".into());
        }
        let mut out = Vec::new();
        let limit = if self.entered_by_occurrences {
            self.occurrences.unwrap_or(0) as usize
        } else {
            usize::MAX
        };
        for offset in 0..=(to - from).num_days() {
            let at = from.checked_add_days(Days::new(offset as u64)).ok_or("Exception date out of range")?;
            let months = i64::from(at.year() - from.year()) * 12 + i64::from(at.month0()) - i64::from(from.month0());
            let yearly = i64::from(at.year() - from.year()) % interval == 0 && at.month0() == month;
            let monthly = months % interval == 0;
            let matching = match (self.kind, kind) {
                (None, _) => true,
                // 7: every so many days, 1: every day.
                (_, 1 | 7) => offset % interval == 0,
                (_, 2) => yearly && at.day() == month_day,
                (_, 3) => yearly && positional_day(at, item, position),
                (_, 4) => monthly && at.day() == month_day,
                (_, 5) => monthly && positional_day(at, item, position),
                (_, 6) => {
                    let week = (offset + i64::from(from.weekday().num_days_from_sunday())) / 7;
                    week % interval == 0 && mask & (1 << at.weekday().num_days_from_sunday()) != 0
                }
                _ => unreachable!(),
            };
            if matching {
                out.push(at);
                if out.len() == limit {
                    break;
                }
            }
        }
        if self.entered_by_occurrences && out.len() != limit {
            return Err("Microsoft Project exception occurrence count exceeds its date range".into());
        }
        Ok(out)
    }
}

fn positional_day(at: NaiveDate, item: u8, position: u8) -> bool {
    let matches_item = |d: NaiveDate| {
        let weekday = d.weekday().num_days_from_monday();
        match item {
            0 => true,
            1 => weekday < 5,
            2 => weekday >= 5,
            _ => d.weekday().num_days_from_sunday() == u32::from(item - 3),
        }
    };
    if !matches_item(at) {
        return false;
    }
    let count = |days: std::ops::RangeInclusive<u32>| {
        days.filter_map(|d| at.with_day(d)).filter(|d| matches_item(*d)).count()
    };
    if position == 4 {
        count(at.day()..=31) == 1
    } else {
        count(1..=at.day()) == usize::from(position) + 1
    }
}

/// Later exception definitions take precedence on matching dates.
pub fn effective_days(exceptions: &[Exception]) -> Result<BTreeMap<String, Vec<[String; 2]>>, String> {
    let mut effective = BTreeMap::new();
    for exception in exceptions {
        for date in exception.days()? {
            effective.insert(date.to_string(), exception.shifts.clone());
        }
    }
    Ok(effective)
}

pub fn recurring_days(calendar: &crate::schedule::Calendar) -> Result<BTreeSet<String>, String> {
    let expected = effective_days(&calendar.mspdi_exceptions)?;
    let mut seen = BTreeSet::new();
    for value in &calendar.exceptions {
        if let Ok(day) = DatedCalendarOverride::read(value) {
            let date = day.date.get(..10).unwrap_or_default();
            if let Some(shifts) = expected.get(date) {
                if shifts != &day.work_intervals || !seen.insert(date.to_owned()) {
                    return Err("Update the Microsoft Project recurrence and its dated overrides together, or explicitly clear the recurrence".into());
                }
            }
        }
    }
    if seen.len() != expected.len() {
        return Err("Update the Microsoft Project recurrence and its dated overrides together, or explicitly clear the recurrence".into());
    }
    Ok(seen)
}
