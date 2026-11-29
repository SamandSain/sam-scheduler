//! Raw rows of an imported project's retained XER, by table, for typing a family into the document.
//! The commands side (`sam_commands::adopt::<family>`) maps these rows to the family's records; nothing here edits.
use crate::{retained_project, XerDocument};
use sam_domain::workspace::XerSource;
use std::collections::BTreeMap;

/// One row by column name.
pub type Row = BTreeMap<String, String>;

/// The retained file's single project and the rows of the tables a family reads.
pub struct FileRows {
    /// PROJECT.proj_id of the file's project.
    pub project_id: String,
    tables: BTreeMap<String, Vec<Row>>,
}

impl FileRows {
    /// The rows of `table` (those of this project when the table has proj_id; every row of a global table).
    pub fn rows(&self, table: &str) -> &[Row] {
        self.tables.get(table).map_or(&[], Vec::as_slice)
    }
}

/// Reads `tables` of the retained file of project `project_code`. A table the file lacks reads as no rows.
pub fn read(source: &XerSource, project_code: &str, tables: &[&str]) -> Result<FileRows, String> {
    let (xer, project_id) = retained_project(source, Some(project_code))?;
    Ok(from_xer(&xer, project_id, tables))
}

fn from_xer(xer: &XerDocument, project_id: String, tables: &[&str]) -> FileRows {
    let mut out = BTreeMap::new();
    for name in tables {
        let Ok(table) = xer.table(name) else { continue };
        let owner = table.field("proj_id").ok();
        let rows = table.rows.iter()
.filter(|row| owner.is_none_or(|at| row[at] == project_id || row[at].is_empty()))
.map(|row| table.fields.iter().cloned().zip(row.iter().cloned()).collect::<Row>())
.collect();
        out.insert((*name).to_owned(), rows);
    }
    FileRows { project_id, tables: out }
}

/// The text of a cell, empty when the column is missing.
pub fn cell<'a>(row: &'a Row, column: &str) -> &'a str {
    row.get(column).map_or("", String::as_str)
}

/// The risks the retained file's PRORISK holds (with its RISKTYPE tree and scoring matrix when present), read with the
/// importer's own rules (`risk_xer::risks_from_xer`).
pub fn risks(source: &XerSource, project_code: &str) -> Result<crate::risk_xer::Imported, String> {
    let (xer, _) = retained_project(source, Some(project_code))?;
    crate::risk_xer::risks_from_xer(&xer)
}

/// The retained file as a parsed XER, for the project `project_code` (single-project scope, as the other source reads).
pub fn packet(source: &XerSource, project_code: &str) -> Result<XerDocument, String> {
    retained_project(source, Some(project_code)).map(|(xer, _)| xer)
}
