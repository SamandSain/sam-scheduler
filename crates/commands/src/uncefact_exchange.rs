//! UN/CEFACT project schedule and cost report export (EXCHANGE-010): the project's schedule as a
//! `CostScheduleReportDocument` XML file. Reads the saved, current calculation and
//! the project baseline; writes only the new file. Export only: there is no import.
use crate::{Result, Session, current, write_new};
use sam_exchange::uncefact::{Report, Template};
use std::path::Path;

/// `yyyy-mm-dd hh:mm` (UTC) for a count of seconds since the Unix epoch: the CreationDateTime format.
pub fn stamp(seconds: i64) -> Result<String> {
    chrono::DateTime::from_timestamp(seconds, 0)
.map(|t| t.format("%Y-%m-%d %H:%M").to_string())
.ok_or_else(|| "The clock is outside the supported date range".to_string())
}

/// The CreationDateTime for an export made now (UTC).
pub fn now_stamp() -> Result<String> {
    let since = sam_domain::clock::system_time_now()
.duration_since(std::time::UNIX_EPOCH)
.map_err(|e| format!("The clock is before 1970: {e}"))?;
    stamp(i64::try_from(since.as_secs()).map_err(|_| "The clock is outside the supported date range".to_string())?)
}

impl Session {
    /// Write the report to a new file. `created_at` is the CreationDateTime, `yyyy-mm-dd hh:mm`,
    /// supplied by the caller from the clock at export time (`now_stamp`). Refuses an unscheduled or
    /// stale project; writes nothing then.
    pub fn export_uncefact(&self, path: &Path, template: &Template, created_at: &str) -> Result<Report> {
        let (bytes, report) = self.export_uncefact_bytes(template, created_at)?;
        write_new(path, &bytes)?;
        Ok(report)
    }

    /// The report's XML as bytes, with its report; refuses an unscheduled or stale project. Nothing is written.
    pub fn export_uncefact_bytes(&self, template: &Template, created_at: &str) -> Result<(Vec<u8>, Report)> {
        let doc = self.document();
        match &self.state.calculation {
            Some(calc) if current(doc, calc)? => {}
            Some(_) => return Err("Calculation is stale; schedule again before the UN/CEFACT export".into()),
            None => return Err("Schedule the project before the UN/CEFACT export".into()),
        }
        // The 25.12 release's layout, written from the project's calculated XER; the template and
        // the project baseline of SAM's earlier layout are not part of the standard file. A native project's currency label
        // is USD here (the layout holds no currency).
        let _ = template;
        let xer = self.xer_export_bytes(created_at.get(..10).unwrap_or(created_at), "USD")?;
        let export = sam_exchange::uncefact_compat::export(&xer, created_at)?;
        Ok((export.bytes, export.report))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stamp_is_year_month_day_hour_minute_in_utc() {
        assert_eq!(stamp(0).unwrap(), "1970-01-01 00:00");
        assert_eq!(stamp(1_767_691_800).unwrap(), "2026-01-06 09:30");
    }

    #[test]
    fn the_clock_stamp_has_the_shape_the_export_parses() {
        assert!(chrono::NaiveDateTime::parse_from_str(&now_stamp().unwrap(), "%Y-%m-%d %H:%M").is_ok());
    }
}
