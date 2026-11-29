//! Risk register commands (CONTROLS-008 part 1 of 3): save, remove and the scoring matrix.
use crate::Result;
use sam_domain::{
    risk::{self, ProjectRisk, RiskMatrix, MATRIX_KIND, RISK_KIND},
    workspace::ProjectDocument,
};

fn is_kind(record: &serde_json::Value, kind: &str) -> bool {
    record.get("kind").and_then(serde_json::Value::as_str) == Some(kind)
}

pub fn save(doc: &mut ProjectDocument, new: ProjectRisk, replace: bool) -> Result<()> {
    let mut rows = risk::edit_document(doc)?;
    let index = rows.iter().position(|r| r.id.eq_ignore_ascii_case(&new.id));
    if index.is_some() != replace {
        return Err("Choose a new risk ID or explicitly replace an existing risk".into());
    }
    match index {
        Some(i) => rows[i] = new,
        None => rows.push(new),
    }
    risk::validate_risks(&rows)?;
    // Keep the stored matrix record (if any) where it is; rewrite only the risk records.
    let matrix: Vec<_> = doc.project_risks.iter().filter(|r| is_kind(r, MATRIX_KIND)).cloned().collect();
    let mut records = rows.iter().map(risk::write_risk).collect::<Result<Vec<_>>>()?;
    records.extend(matrix);
    let before = std::mem::replace(&mut doc.project_risks, records);
    if let Err(e) = risk::validate_document(doc) {
        doc.project_risks = before;
        return Err(e);
    }
    Ok(())
}

pub fn remove(doc: &mut ProjectDocument, id: &str) -> Result<()> {
    let rows = risk::edit_document(doc)?;
    if !rows.iter().any(|r| r.id.eq_ignore_ascii_case(id)) {
        return Err("Unknown risk".into());
    }
    doc.project_risks.retain(|r| !(is_kind(r, RISK_KIND) && r.get("id").and_then(serde_json::Value::as_str).is_some_and(|x| x.eq_ignore_ascii_case(id))));
    risk::validate_document(doc)
}

/// Replace the scoring matrix. A level a risk still uses cannot be removed or renamed: the
/// refusal names the risk and saves nothing.
pub fn save_matrix(doc: &mut ProjectDocument, matrix: RiskMatrix) -> Result<()> {
    risk::edit_document(doc)?;
    let record = risk::write_matrix(&matrix)?;
    let before = doc.project_risks.clone();
    doc.project_risks.retain(|r| !is_kind(r, MATRIX_KIND));
    doc.project_risks.push(record);
    if let Err(e) = risk::validate_document(doc) {
        doc.project_risks = before;
        return Err(e);
    }
    Ok(())
}
