//! Project risks (PRORISK / RISKTYPE) of an imported project.
//! Typed with the importer's own reading of the file (`sam_exchange::risk_xer::risks_from_xer`): each PRORISK row is a SAM
//! risk that keeps every cell the file wrote (`CompatRisk`), so a risk the edit does not touch goes back cell for cell and an
//! edited field is written afresh. The XER export finds a risk's row by its `risk_id` and writes only the cells an edit
//! changed (`sam_exchange::source_family_rows`). SAM's own cost exposure and activity links have no PRORISK column and are
//! not typed from a file.
use super::{Family, Patch};
use sam_domain::workspace::ProjectDocument;
use std::sync::Arc;

pub const FAMILY: Family = Family { name: "project risks", held, type_from_file };

fn held(doc: &ProjectDocument) -> bool {
    !doc.project_risks.is_empty()
}

fn type_from_file(doc: &ProjectDocument) -> Option<Patch> {
    let source = doc.source_xer.as_ref()?;
    // A file with no PRORISK table has no register to type (the read says so as an error).
    let xer = sam_exchange::source_families::packet(source, doc.source_project_code()).ok()?;
    xer.table(sam_exchange::risk_compat::table_of(&xer)).ok()?;
    let imported = sam_exchange::source_families::risks(source, doc.source_project_code()).ok()?;
    let mut records: Vec<serde_json::Value> = imported.risks.iter().filter_map(|r| sam_domain::risk::write_risk(r).ok()).collect();
    if records.is_empty() {
        return None;
    }
    if let Some(matrix) = imported.matrix.as_ref().and_then(|m| sam_domain::risk::write_matrix(m).ok()) {
        records.push(matrix);
    }
    Some(Arc::new(move |doc: &mut ProjectDocument| doc.project_risks = records.clone()))
}
