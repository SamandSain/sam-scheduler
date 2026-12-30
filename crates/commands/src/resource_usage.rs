use sam_domain::{resource_usage::ResourceUsageReport, workspace::ProjectDocument};
pub fn require_capacity_edit(doc: &ProjectDocument) -> Result<(), String> {
    // An imported project is read on the resources and assignments typed from its file (resource_copy::view_document);
    // an edit of them is refused where it is made (execute_inner).
    if doc.source_xer.is_some() && !crate::resource_copy::adopted(doc) {
        return Err(
            "Capacity and usage are available only on a project made in SAM, not on one imported from a file. The imported file is unchanged"
.into(),
);
    }
    crate::require_resource_directory_edit(doc)
}
pub(crate) fn set(
    doc: &mut ProjectDocument,
    id: &str,
    value: Option<String>,
) -> Result<(), String> {
    require_capacity_edit(doc)?;
    let r = doc
.resource_directory
.iter_mut()
.find(|r| r.id == id)
.ok_or("Unknown Resource ID")?;
    if value.is_some() && r.dated_prices.iter().any(|p| p.max_units_per_hour.is_some()) {
        return Err("This resource's capacity is the Max Units/Time of its rate rows; edit the rate rows instead".into());
    }
    r.capacity_units_per_hour = value;
    Ok(())
}
pub fn resource_usage(doc: &ProjectDocument) -> Result<ResourceUsageReport, String> {
    crate::resource_copy::calculate(doc, usage_on)
}
fn usage_on(doc: &ProjectDocument) -> Result<ResourceUsageReport, String> {
    crate::validate(doc)?;
    require_capacity_edit(doc)?;
    crate::require_local_assignment_calculation(doc)?;
    let resources = sam_engine::resource_usage(&doc.input, &doc.settings, &doc.resource_directory)?;
    Ok(ResourceUsageReport {
        kind: "sam_project_remaining_usage_v1".into(),
        document_sha256: sam_domain::sha256(&serde_json::to_vec(doc).map_err(|e| e.to_string())?),
        engine_source_sha256: sam_engine::source_hash(),
        project_id: doc.input.project.id.clone(),
        data_date: doc.input.project.data_date.clone(),
        scope: sam_domain::resource_usage::SCOPE.into(),
        resources,
    })
}

pub(crate) fn set_dated(doc: &mut ProjectDocument, id: &str, rows: Vec<sam_domain::resource_usage::DatedCapacity>) -> Result<(), String> {
    require_capacity_edit(doc)?;
    let r=doc.resource_directory.iter_mut().find(|r|r.id==id).ok_or("Unknown Resource ID")?;
    if r.dated_prices.iter().any(|p|p.max_units_per_hour.is_some()) {
        return Err("This resource's dated capacity is the Max Units/Time of its rate rows; edit the rate rows instead".into());
    }
    r.dated_capacities=rows;
    Ok(())
}
