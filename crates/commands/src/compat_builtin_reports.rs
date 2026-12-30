//! The standard built-in reports on the open project.
//!
//! The reports are data (`sam_exchange::compat_reports`, one definition per report, one writer for all). Their input is
//! the project as the standard report writer reads it: the tables of SAM's XER export of the project (the retained file
//! with the current schedule when the project came from the standard behaviour, SAM's own tables otherwise). A stale or missing schedule
//! leaves the stored dates, as reports a project it has not rescheduled. What no table holds comes from
//! `builtin_report_tables`.
use crate::{Result, Session, current, write_new};
use chrono::NaiveDate;
use std::path::Path;

pub use sam_exchange::compat_reports::{BuiltinReport, Output as BuiltinReportOutput};
pub use crate::builtin_report_tables::lists_people;

/// The standard Admin Preferences Hours per Time Period (day) as installed, which its reports convert hours by.
pub const HOURS_PER_DAY: f64 = 8.0;

/// The two files the standard Run Report writes besides the screen and the printer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinReportFile {
    /// HTML File.
    Html,
    /// Delimited Text File (comma-delimited).
    Text,
}

impl BuiltinReportFile {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Html => "htm",
            Self::Text => "csv",
        }
    }
}

/// The standard built-in reports, in the Reports window's order (names, groups, scope; which SAM can run).
pub fn builtin_reports() -> Result<Vec<BuiltinReport>> {
    sam_exchange::compat_reports::catalog()
}

/// The groups of the standard Reports window in the standard order, including those that list no report yet.
pub fn builtin_report_groups() -> Result<Vec<Vec<String>>> {
    sam_exchange::compat_reports::catalog_groups()
}

/// A run date from `YYYY-MM-DD`, or today on this computer when none is given (runs a report on today's date).
pub fn run_date(text: Option<&str>) -> Result<NaiveDate> {
    match text {
        Some(d) => NaiveDate::parse_from_str(d, "%Y-%m-%d").map_err(|e| format!("Run date {d:?} is not YYYY-MM-DD: {e}")),
        None => Ok(chrono::Local::now().date_naive()),
    }
}

/// The output kind from its command-line word.
pub fn file_kind(word: &str) -> Result<BuiltinReportFile> {
    match word {
        "html" => Ok(BuiltinReportFile::Html),
        "text" => Ok(BuiltinReportFile::Text),
        other => Err(format!("Output {other:?} is not html (HTML File) or text (Delimited Text File)")),
    }
}

impl Session {
    /// The project's tables, as the XER export writes them on `today`.
    fn builtin_report_tables(&self, today: &str) -> Result<Vec<u8>> {
        if let Some(own) = self.as_own()? {
            return own.builtin_report_tables(today);
        }
        let doc = self.document();
        let calc = match &self.state.calculation {
            Some(calc) if current(doc, calc)? => Some(calc),
            _ => None,
        };
        let retained = doc.source_xer.as_ref().is_some_and(|s| sam_exchange::xml_import::xer_export_guard(s).is_ok());
        let export = if retained {
            sam_exchange::source_schedule::export(doc, calc)?
        } else {
            sam_exchange::project_export::export(doc, today, &self.project_currency())?
        };
        Ok(export.bytes)
    }

    /// Run built-in report `id` as of `run_date` (This Week and Next Week count from it).
    pub fn run_builtin_report(&self, id: &str, run_date: NaiveDate) -> Result<BuiltinReportOutput> {
        self.run_builtin_report_for(id, run_date, None)
    }

    /// The same, with the profiles and people of the company's server for the reports that list them (`lists_people`).
    pub fn run_builtin_report_for(&self, id: &str, run_date: NaiveDate, company: Option<&sam_domain::global_security::Settings>) -> Result<BuiltinReportOutput> {
        let xer = self.builtin_report_tables(&run_date.format("%Y-%m-%d").to_string())?;
        let tables = crate::builtin_report_tables::of(self, &sam_exchange::compat_reports::needs(id)?, company)?;
        let context = sam_exchange::compat_reports::RunContext { run_date, hours_per_day: HOURS_PER_DAY, notes: String::new(), tables };
        sam_exchange::compat_reports::run(id, &xer, &context)
    }

    /// Run built-in report `id` and write it to a new file, as the standard Run Report writes an HTML or Delimited Text File.
    pub fn export_builtin_report(&self, id: &str, run_date: NaiveDate, file: BuiltinReportFile, path: &Path) -> Result<BuiltinReportOutput> {
        let out = self.run_builtin_report(id, run_date)?;
        write_new(path, match file {
            BuiltinReportFile::Html => &out.html,
            BuiltinReportFile::Text => &out.text,
        })?;
        Ok(out)
    }
}
