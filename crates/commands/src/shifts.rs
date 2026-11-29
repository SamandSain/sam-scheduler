//! Resource shifts (STRUCTURE-013): attach or clear a resource's shift and its per-period rate rows. The catalog
//! itself is edited through `EditResourceDetails` with `Record::Shift`; domain/shifts.rs holds the rules.
use sam_domain::{shifts::ResourceShift, workspace::ProjectDocument};

/// Set (Some) or clear (None) a resource's shift. The staged document is validated whole, so a refused shift
/// leaves the resource unchanged.
pub(crate) fn set(doc: &mut ProjectDocument, id: &str, shift: Option<ResourceShift>) -> Result<(), String> {
    crate::require_capacity_edit(doc)?;
    let mut staged = doc.clone();
    let resource = staged.resource_directory.iter_mut().find(|r| r.id == id).ok_or("Unknown Resource ID")?;
    resource.shift = shift;
    sam_domain::shifts::validate_document(&staged)?;
    *doc = staged;
    Ok(())
}

/// The refusal for removing a shift that a resource still carries, for `resource_details::apply`.
pub(crate) fn removal_refusal(doc: &ProjectDocument, shift_id: &str) -> Option<String> {
    sam_domain::shifts::removal_refusal(doc, shift_id)
}
