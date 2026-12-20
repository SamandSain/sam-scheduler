//! Saved report definitions and running them (INTERFACE-020, part 1 of 2). A report is saved in
//! the project beside its layouts and staged like a layout (Commit keeps it). Running one projects
//! the project through the report's own layout (fields, filter, grouping, sorting) into a
//! `ReportSheet`: a title block, column headings and rows with group headings, the one shape the
//! desktop's PDF, the CSV export and the command line all draw. Reads inputs and ordinary CPM
//! only, like the activity report; no parity claim.
use crate::layouts::{check_references, ActivityReport};
use crate::{json, write_new, Result, Session};
use sam_domain::layouts::ActivityGrouping;
use sam_domain::{baselines::BaselineSlot, reports::{validate_name, ReportDefinition, MAX_REPORTS, baseline_page_field, page_tokens}};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SheetRow {
    /// A group heading: its level (0 first), words, activity count and one total per column.
    Group { level: usize, label: String, count: usize, cells: Vec<String> },
    Activity { id: String, cells: Vec<String> },
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReportSheet {
    pub schema: String,
    pub name: String,
    pub subject: String,
    pub title: String,
    pub description: String,
    pub project_name: String,
    /// The Data Date line, when the report shows it.
    pub data_date: Option<String>,
    pub header: String,
    pub footer: String,
    pub landscape: bool,
    pub headings: Vec<String>,
    /// Each column's width in the layout's screen points; the PDF scales them to the page.
    pub widths: Vec<u16>,
    pub rows: Vec<SheetRow>,
    pub activity_count: usize,
    pub total_activity_count: usize,
    pub notices: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_context: Option<BaselineContext>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BaselineContext {
    pub project_id: String,
    pub project_revision: i64,
    pub working_copy: bool,
    pub assignments: BTreeMap<BaselineSlot, Option<String>>,
    pub values: BTreeMap<String, Option<String>>,
}
pub(crate) fn csv_line<'a>(out: &mut String, cells: impl Iterator<Item = &'a str>) {
    for (i, cell) in cells.enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('"');
        for c in cell.chars() {
            if c == '"' {
                out.push('"');
            }
            out.push(c);
        }
        out.push('"');
    }
    out.push_str("\r\n");
}
/// Guard the beginning of a cell, allowing signed quantities and elapsed times
/// made entirely of numeric parts. Operators and expressions still refuse export.
pub(crate) fn spreadsheet_risky(v: &str) -> bool {
    if v.chars().take_while(|c| c.is_whitespace()).any(|c| matches!(c, '\t' | '\r' | '\n')) {
        return true;
    }
    let trimmed = v.trim_start_matches(char::is_whitespace);
    // A generated positive delta has the sign in the first position. Do not
    // accept a plus hidden behind whitespace in a name or another text field.
    if trimmed != v && trimmed.starts_with('+') {
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix(['-', '+']) {
        return !signed_number_tail(rest) && !elapsed_time_tail(rest);
    }
    trimmed.starts_with(['=', '@'])
}

/// Elapsed dates use spaces ("1d 3h 5m"). Duration sub-units run together
/// ("1d3.5h"). Require a number and a short unit on each part.
fn elapsed_time_tail(mut rest: &str) -> bool {
    for _ in 0..3 {
        let after_number = rest.trim_start_matches(|ch: char| ch.is_ascii_digit() || ch == '.');
        let digits = &rest[..rest.len() - after_number.len()];
        if !digits.starts_with(|ch: char| ch.is_ascii_digit()) || digits.matches('.').count() > 1 || digits.ends_with('.') {
            return false;
        }
        let tail = after_number.trim_start_matches(|ch: char| ch.is_ascii_alphabetic());
        if !(1..=3).contains(&(after_number.len() - tail.len())) {
            return false;
        }
        if tail.is_empty() {
            return true;
        }
        rest = tail.strip_prefix(' ').unwrap_or(tail);
    }
    false
}

fn signed_number_tail(rest: &str) -> bool {
    let rest = rest.strip_prefix(['$', '€', '£', '¥']).unwrap_or(rest);
    let digits_end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')).unwrap_or(rest.len());
    let (number, unit) = rest.split_at(digits_end);
    number.starts_with(|c: char| c.is_ascii_digit())
        && number.matches('.').count() <= 1
        && !number.ends_with(',')
        && (unit.is_empty() || unit == "%" || (unit.len() <= 3 && unit.chars().all(|c| c.is_ascii_alphabetic())))
}
impl ReportSheet {
    pub fn page_text(&self, text: &str, page: usize, pages: usize, date: &str) -> String {
        let page = page.to_string();
        let pages = pages.to_string();
        self.expand(text, |field| match field {
            "project" => Some(self.project_name.as_str()),
            "page" => Some(page.as_str()),
            "pages" => Some(pages.as_str()),
            "date" => Some(date),
            _ => None,
        })
    }

    /// Expand baseline text in unpaginated output while keeping any print variables.
    pub fn baseline_page_text(&self, text: &str) -> String {
        self.expand(text, |_| None)
    }

    fn expand<'a>(&'a self, mut text: &str, standard: impl Fn(&str) -> Option<&'a str>) -> String {
        let mut expanded = String::new();
        while let Some((literal, tail)) = text.split_once('{') {
            expanded.push_str(literal);
            let Some((field, rest)) = tail.split_once('}') else {
                expanded.push('{');
                expanded.push_str(tail);
                return expanded;
            };
            if baseline_page_field(field).is_some() {
                expanded.push_str(self.baseline_context.as_ref().and_then(|context| {
                    context.values.get(field).and_then(Option::as_deref)
                }).unwrap_or_default());
            } else if let Some(value) = standard(field) {
                expanded.push_str(value);
            } else {
                expanded.push('{');
                expanded.push_str(field);
                expanded.push('}');
            }
            text = rest;
        }
        expanded.push_str(text);
        expanded
    }
    /// The sheet as the CSV a spreadsheet opens: headings, then group and activity rows. A value a
    /// spreadsheet could read as a formula is refused, as the activity table's CSV refuses it.
    pub fn csv(&self) -> Result<String> {
        for row in &self.rows {
            let (who, cells, label) = match row {
                SheetRow::Activity { id, cells } => (id.as_str(), cells, None),
                SheetRow::Group { label, cells, .. } => (label.as_str(), cells, Some(label.as_str())),
            };
            if cells.iter().map(String::as_str).chain(label).any(spreadsheet_risky) {
                return Err(format!("CSV export refused a potentially spreadsheet-interpreted value in {who:?} (a formula prefix; signed numbers are written). Use the JSON report for unchanged values."));
            }
        }
        let mut out = String::new();
        csv_line(&mut out, self.headings.iter().map(String::as_str));
        for row in &self.rows {
            match row {
                SheetRow::Activity { cells, .. } => csv_line(&mut out, cells.iter().map(String::as_str)),
                SheetRow::Group { level, label, count, cells } => {
                    let mut shown: Vec<String> = cells.clone();
                    if let Some(first) = shown.first_mut() {
                        *first = format!("{}{label} ({count})", "  ".repeat(*level));
                    }
                    csv_line(&mut out, shown.iter().map(String::as_str));
                }
            }
        }
        Ok(out)
    }
}

/// Build the sheet from a report already projected through the definition's layout.
pub fn sheet_from(name: &str, definition: &ReportDefinition, report: &ActivityReport) -> ReportSheet {
    let columns = report.layout.columns.len();
    let headings: Vec<String> = report.layout.columns.iter().map(|c| report.layout.column_title(*c).to_string()).collect();
    let mut rows = Vec::with_capacity(report.rows.len() + report.group_rows.len());
    let mut headings_at: BTreeMap<usize, Vec<&crate::ReportGroupRow>> = BTreeMap::new();
    for g in &report.group_rows {
        headings_at.entry(g.first_row).or_default().push(g);
    }
    let wbs_names: BTreeMap<&str, &str> = report.groups.iter().map(|g| (g.wbs_id.as_str(), g.wbs_name.as_str())).collect();
    let wbs_headings = report.group_rows.is_empty() && report.layout.grouping == ActivityGrouping::Wbs;
    let mut last_wbs: Option<&str> = None;
    for (i, row) in report.rows.iter().enumerate() {
        for g in headings_at.get(&i).into_iter().flatten() {
            let mut cells: Vec<String> = g.totals.iter().map(|t| t.clone().unwrap_or_default()).collect();
            cells.resize(columns, String::new());
            rows.push(SheetRow::Group { level: g.level, label: format!("{}: {}", g.by, g.label), count: g.count, cells });
        }
        if wbs_headings && last_wbs != Some(row.wbs_id.as_str()) {
            last_wbs = Some(row.wbs_id.as_str());
            let label = wbs_names.get(row.wbs_id.as_str()).copied().unwrap_or(row.wbs_id.as_str());
            let count = report.rows.iter().filter(|r| r.wbs_id == row.wbs_id).count();
            rows.push(SheetRow::Group { level: 0, label: format!("WBS: {label}"), count, cells: vec![String::new(); columns] });
        }
        rows.push(SheetRow::Activity {
            id: row.activity_id.clone(),
            cells: row.cells.iter().map(|c| c.value.clone().unwrap_or_default()).collect(),
        });
    }
    ReportSheet {
        schema: "sam_report_sheet_v1".into(),
        name: name.to_string(),
        subject: definition.subject.label().to_string(),
        title: definition.title.clone(),
        description: definition.description.clone(),
        project_name: report.project_name.clone(),
        data_date: definition.show_data_date.then(|| report.data_date.clone()),
        header: definition.header.clone(),
        footer: definition.footer.clone(),
        landscape: definition.landscape,
        headings,
        widths: report.layout.columns.iter().map(|c| report.layout.width_of(*c)).collect(),
        rows,
        activity_count: report.matched_activity_count,
        total_activity_count: report.total_activity_count,
        notices: report.notices.clone(),
        baseline_context: None,
    }
}

impl Session {
    pub fn preview_report_save(&self, name: &str, definition: &ReportDefinition, replace: bool) -> Result<(ReportSheet, String)> {
        let sheet = self.run_report_definition(name, definition)?;
        let mut staged = Session::from_persisted_state(self.state.clone(), self.revision())?;
        staged.save_report_definition(name, definition.clone(), replace)?;
        let hash = sam_domain::sha256(&json(&(
            "sam_local_report_save_v1", &self.document().input.project.id, self.revision(),
            name, definition, replace, &sheet, staged.state(),
))?);
        Ok((sheet, hash))
    }

    pub fn report_definitions(&self) -> &BTreeMap<String, ReportDefinition> {
        &self.state.activity_layouts.reports
    }
    /// Create is distinct from replacement: a name collision cannot silently overwrite. Staged in
    /// the working copy; Commit keeps it.
    pub fn save_report_definition(&mut self, name: &str, definition: ReportDefinition, replace: bool) -> Result<()> {
        self.require_whole()?;
        validate_name(name)?;
        let exists = self.state.activity_layouts.reports.contains_key(name);
        if exists != replace {
            return Err(if exists {
                format!("A saved report named {name:?} already exists; choose replace to change it, or use another name. Nothing was saved.")
            } else {
                format!("There is no saved report named {name:?} to replace; choose create to save it as a new report. Nothing was saved.")
            });
        }
        if !exists && self.state.activity_layouts.reports.len() >= MAX_REPORTS {
            return Err(format!("A project holds at most {MAX_REPORTS} saved reports."));
        }
        definition.validate()?;
        // Saving writes the current layout schema, as saving a layout does.
        let mut definition = definition;
        definition.layout = definition.layout.migrated();
        check_references(&definition.layout, self.document())?;
        let mut next = self.state.clone();
        next.activity_layouts.reports.insert(name.into(), definition);
        next.activity_layouts.validate()?;
        if json(&next)? != json(&self.state)? {
            self.replace(next);
        }
        Ok(())
    }
    pub fn delete_report_definition(&mut self, name: &str) -> Result<()> {
        self.require_whole()?;
        if let Some((batch, _)) = self.state.activity_layouts.batches.iter().find(|(_, b)| b.reports.iter().any(|r| r == name)) {
            return Err(format!("Report {name:?} is part of batch {batch:?}; take it out of the batch first. Nothing was deleted."));
        }
        let mut next = self.state.clone();
        if next.activity_layouts.reports.remove(name).is_none() {
            return Err(format!("There is no saved report named {name:?}. The project's saved reports are listed by `workspace reports DB ID`. Nothing was deleted."));
        }
        self.replace(next);
        Ok(())
    }
    /// Run a saved report.
    pub fn run_report(&self, name: &str) -> Result<ReportSheet> {
        let definition = self.state.activity_layouts.reports.get(name).ok_or_else(|| format!("There is no saved report named {name:?}."))?;
        self.run_report_definition(name, definition)
    }
    /// Run a definition that is not saved (the wizard's preview). Read-only; no revision or Undo.
    pub fn run_report_definition(&self, name: &str, definition: &ReportDefinition) -> Result<ReportSheet> {
        definition.validate()?;
        let layout = definition.layout.migrated();
        check_references(&layout, self.document())?;
        let report = self.activity_report_for_view(Some(&layout), "")?;
        let mut sheet = sheet_from(name, definition, &report);
        sheet.baseline_context = self.report_baseline_context(definition)?;
        Ok(sheet)
    }

    fn report_baseline_context(&self, definition: &ReportDefinition) -> Result<Option<BaselineContext>> {
        if !definition.uses_baseline_variables() {
            return Ok(None);
        }
        let mut context = BaselineContext {
            project_id: self.document().input.project.id.clone(),
            project_revision: self.revision(),
            working_copy: self.dirty(),
            assignments: BTreeMap::new(),
            values: BTreeMap::new(),
        };
        let mut contents = BTreeMap::new();
        for token in page_tokens(&definition.header).chain(page_tokens(&definition.footer)) {
            let Some((slot, property)) = baseline_page_field(token) else { continue };
            let id = self.state.baseline_assignments.get(&slot);
            if let std::collections::btree_map::Entry::Vacant(entry) = contents.entry(slot) {
                entry.insert(id.map(|id| self.baseline(id)).transpose()?);
                context.assignments.insert(slot, id.cloned());
            }
            let value = contents[&slot].as_ref().and_then(|baseline| {
                let project = &baseline.document.input.project;
                match property {
                    "id" => id.map(|id| self.state.baselines[id].display_id(id)),
                    "name" => Some(baseline.name.clone()),
                    "start" => Some(project.planned_start.clone()),
                    "data_date" => Some(project.data_date.clone()),
                    "finish" => baseline.calculation.as_ref().and_then(|calc| {
                        calc.open_project_finishes_v1.as_ref().and_then(|rows| rows.get(&project.id))
.or(calc.project_finish_v1.as_ref())
.or_else(|| calc.activities.iter().filter(|row| row.key.project == project.id)
.filter_map(|row| row.values.get("early_end_date")).filter(|date| !date.is_empty()).max())
                    }).cloned(),
                    _ => None,
                }
            });
            context.values.insert(token.into(), value);
        }
        Ok(Some(context))
    }
    /// Write a saved report as CSV to a new file.
    pub fn export_report_csv(&self, name: &str, path: &Path) -> Result<()> {
        write_new(path, self.run_report(name)?.csv()?.as_bytes())
    }
}

#[test]
fn csv_accepts_activity_ids_and_signed_deltas_but_refuses_expressions() {
    for safe in ["A1000", "Pour + finish", "+0h", "+1d3.5h", "+5080h", "+889d", "-1d 4h 5m", "+2h 3m", "-$120.00"] {
        assert!(!spreadsheet_risky(safe), "{safe:?}");
    }
    for risky in ["=A1", "  +12", "+A1000", "-A1000", "@SUM(A1)", "\tA", "\rA", " +1+2", "-3h 4m+5", "+", "+1d 2h @A"] {
        assert!(spreadsheet_risky(risky), "{risky:?}");
    }
}
