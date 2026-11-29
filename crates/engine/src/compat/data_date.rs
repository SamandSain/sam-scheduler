//! The Data Date rules of 22.12 release in one place (DATADATE, SCHEDULE-001: SCH-23 and SCH-24).
//!
//! linked-data-date-warning and data-date-warning-trigger. The passes use `schedule_start`; the
//! group Schedule in the commands crate uses `group_dates` and `group_log_line`.
use super::{Dt, Result};
use chrono::NaiveDateTime;

const FORMAT: &str = "%Y-%m-%d %H:%M";

fn minute(value: &str) -> Result<Dt> {
    let d = NaiveDateTime::parse_from_str(value, FORMAT).map_err(|_| format!("Invalid Data Date {value:?}; use YYYY-MM-DD HH:MM"))?;
    if d.format(FORMAT).to_string() != value {
        return Err(format!("Invalid Data Date {value:?}; use YYYY-MM-DD HH:MM"));
    }
    Ok(d)
}

/// Where unstarted work may begin: no earlier than the Data Date and no earlier than the Project
/// Planned Start (seen: P05; the multi-project runs, whose Planned Starts stayed in place).
pub(super) fn schedule_start(data_date: Dt, planned_start: Dt) -> Dt {
    data_date.max(planned_start)
}

/// What a Schedule with "Use forecast start during scheduling" leaves behind (SCH-23, FCS1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForecastApplied {
    /// The project's Data Date after the run: the Forecast Start when one existed.
    pub data_date: String,
    /// The Forecast Start after the run: The standard behaviour clears it once used.
    pub forecast_start: Option<String>,
}

/// SCH-23: with a Forecast Start, the Data Date becomes that date, the Project Planned Start stays as
/// it was (it is not an input here) and the Forecast Start is cleared. Without one, nothing changes
/// (the standard behaviour keeps the checkbox disabled until a forecast exists).
pub fn apply_forecast_start(data_date: &str, forecast_start: Option<&str>) -> Result<ForecastApplied> {
    minute(data_date)?;
    match forecast_start {
        Some(f) => {
            minute(f)?;
            Ok(ForecastApplied { data_date: f.into(), forecast_start: None })
        }
        None => Ok(ForecastApplied { data_date: data_date.into(), forecast_start: None }),
    }
}

/// The Data Dates of the projects a group Schedule ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupDates {
    pub projects: usize,
    /// The earliest Data Date, which the standard Schedule log names (SCH-24: 2 projects, 13 January).
    pub earliest: String,
    /// Whether the projects ended on more than one Data Date (the own-date choice).
    pub differing: bool,
}

pub fn group_dates<'a>(dates: impl IntoIterator<Item = &'a str>) -> Result<GroupDates> {
    let mut parsed = vec![];
    for d in dates {
        parsed.push((minute(d)?, d));
    }
    let (earliest, text) = *parsed.iter().min_by_key(|(d, _)| *d).ok_or("A group has at least one project")?;
    Ok(GroupDates { projects: parsed.len(), earliest: text.into(), differing: parsed.iter().any(|(d, _)| *d != earliest) })
}

/// The log line a group Schedule adds: the projects scheduled and their earliest Data Date. A common
/// Data Date is named as applied to every project; own dates are named as kept (DDOA/DDOB, DDCA/DDCB).
pub fn group_log_line(dates: &GroupDates, common: bool) -> String {
    let how = if common {
        "one common Data Date applied to every project"
    } else if dates.differing {
        "each project kept its own Data Date"
    } else {
        "every project has the same Data Date"
    };
    format!("Scheduled {} projects. Earliest Data Date: {} ({how}).", dates.projects, dates.earliest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_is_the_later_of_data_date_and_planned_start() {
        let a = minute("2025-01-01 08:00").unwrap();
        let b = minute("2025-01-13 08:00").unwrap();
        assert_eq!(schedule_start(a, b), b);
        assert_eq!(schedule_start(b, a), b);
    }

    #[test]
    fn forecast_start_moves_the_data_date_and_clears_itself() {
        let r = apply_forecast_start("2025-01-01 08:00", Some("2025-02-04 08:00")).unwrap();
        assert_eq!(r, ForecastApplied { data_date: "2025-02-04 08:00".into(), forecast_start: None });
        let none = apply_forecast_start("2025-01-01 08:00", None).unwrap();
        assert_eq!(none.data_date, "2025-01-01 08:00");
        assert!(apply_forecast_start("2025-01-01", None).is_err());
    }

    #[test]
    fn group_dates_name_the_earliest_and_whether_they_differ() {
        let own = group_dates(["2025-01-08 08:00", "2025-01-01 08:00"]).unwrap();
        assert_eq!((own.projects, own.earliest.as_str(), own.differing), (2, "2025-01-01 08:00", true));
        let common = group_dates(["2025-01-13 08:00", "2025-01-13 08:00"]).unwrap();
        assert!(!common.differing);
        assert_eq!(group_log_line(&common, true), "Scheduled 2 projects. Earliest Data Date: 2025-01-13 08:00 (one common Data Date applied to every project).");
        assert!(group_dates(Vec::<&str>::new()).is_err());
    }
}
