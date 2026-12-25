//! File > Import / Export of XML (EXCHANGE-004 part 3): the preview summary the import dialog shows. The
//! checks, the import and the export are in `sam_commands::xml_exchange`, shared with the command line.
use crate::lang::told;
use sam_exchange::xml_import::XmlImportReport;

pub(crate) const IMPORT_HELP: &str = "Preview an XML file of one or several projects (a plain .xml, or a .zip holding one). Each project keeps its own part of the file with the shared definitions and the baselines it owns, and is written back with only your edits. Anything SAM cannot read is rejected, with the place in the file.";
pub(crate) const EXPORT_HELP: &str = "Writes the project's XML: the imported file when nothing changed, otherwise the imported file with only the edited names, durations and lags rewritten. A name ending in .zip writes the XML inside a ZIP. Calculated dates are not written; they come back when the project is scheduled again.";

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The lines of the preview: counts, calculation blockers and the import notes.
pub(crate) fn summary_lines(report: &XmlImportReport) -> Vec<String> {
    let mut lines = vec![format!(
        "{}: {}, {}, {}, {} WBS",
        report.project_id,
        plural(report.activities, "activity", "activities"),
        plural(report.relationships, "relationship", "relationships"),
        plural(report.calendars, "calendar", "calendars"),
        report.wbs_nodes
)];
    if report.resources + report.resource_rates + report.assignments > 0 {
        lines.push(format!(
            "{}, {}, {}",
            plural(report.resources, "resource", "resources"),
            plural(report.resource_rates, "rate", "rates"),
            plural(report.assignments, "assignment", "assignments")
));
    }
    lines.push(format!("{} bytes", report.source_bytes));
    if report.calculation_blockers.is_empty() {
        lines.push("The schedule can be calculated.".into());
    } else {
        lines.extend(report.calculation_blockers.iter().map(|b| format!("Schedule blocked: {b}")));
    }
    lines.extend(report.notes.iter().cloned());
    lines
}

pub(crate) fn summary(ui: &mut eframe::egui::Ui, report: &XmlImportReport) {
    for line in summary_lines(report) {
        ui.label(told(line));
    }
}
