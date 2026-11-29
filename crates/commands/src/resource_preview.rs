//! Shared read-only scenario boundary: no Session mutations or persisted cache.
use sam_domain::{
    resource_preview::{ResourcePreviewReport, ResourcePreviewRequest},
    workspace::ProjectDocument,
};

/// Saved (or staged desktop) rates, with exactly the same admission rules as a request file.
pub fn preview_saved_resource_rates(
    document: &[u8],
    activity_id: &str,
) -> Result<ResourcePreviewReport, String> {
    if document.len() > 16 * 1024 * 1024 {
        return Err("Resource preview document must be at most 16 MiB".into());
    }
    let doc: ProjectDocument =
        serde_json::from_slice(document).map_err(|e| format!("Invalid SAM document: {e}"))?;
    crate::validate(&doc)?;
    let activity = doc
.input
.activities
.iter()
.find(|a| a.id == activity_id)
.ok_or("Unknown preview Activity ID")?;
    let rates = activity
.resources
.iter()
.map(|v| {
            let row = sam_domain::assignments::ResourceAssignment::read(v)?;
            // A nondriving assignment's rate never sets its dates (RES-13), so it needs none saved.
            let drives_activity = row.drives_activity;
            Ok(sam_domain::resource_preview::ResourcePreviewRate {
                units_per_hour: match (row.fixed_units_per_hour, drives_activity) {
                    (Some(rate), _) => rate,
                    (None, false) => "1".into(),
                    (None, true) => {
                        return Err(format!(
                            "Activity {activity_id}, resource {}: missing saved fixed rate",
                            row.resource_id
));
                    }
                },
                resource_id: row.resource_id,
                drives_activity,
            })
        })
.collect::<Result<Vec<_>, String>>()?;
    let request = ResourcePreviewRequest {
        kind: sam_domain::resource_preview::ResourcePreviewKind::FixedUnitsPerTime,
        document_sha256: sam_domain::sha256(document),
        activity_id: activity_id.into(),
        rates,
    };
    preview_resource_dependent(
        document,
        &serde_json::to_vec(&request).map_err(|e| e.to_string())?,
)
}
pub fn preview_resource_dependent(
    document: &[u8],
    request: &[u8],
) -> Result<ResourcePreviewReport, String> {
    let (doc, req) = validated_preview_inputs(document, request)?;
    let preview = sam_engine::preview_resource_windows(
        &doc.input,
        &doc.settings,
        &doc.resource_directory,
        &req.activity_id,
        &req.rates,
)?;
    Ok(ResourcePreviewReport {
        kind: "sam_resource_dependent_preview_report_v1".into(),
        document_sha256: sam_domain::sha256(document),
        request_sha256: sam_domain::sha256(request),
        engine_source_sha256: sam_engine::source_hash(),
        preview,
    })
}
fn validated_preview_inputs(
    document: &[u8],
    request: &[u8],
) -> Result<(ProjectDocument, ResourcePreviewRequest), String> {
    const MAX_BYTES: usize = 16 * 1024 * 1024;
    if document.len() > MAX_BYTES || request.len() > MAX_BYTES {
        return Err("Resource preview inputs must each be at most 16 MiB".into());
    }
    let req: ResourcePreviewRequest =
        serde_json::from_slice(request).map_err(|e| format!("Invalid preview request: {e}"))?;
    let hash = sam_domain::sha256(document);
    if req.document_sha256 != hash {
        return Err("Preview document hash conflict: export the intended revision and update the request explicitly".into());
    }
    let doc: ProjectDocument =
        serde_json::from_slice(document).map_err(|e| format!("Invalid SAM document: {e}"))?;
    crate::validate(&doc)?;
    // Even a supported imported archive can contain resource semantics we cannot reproduce.
    if doc.source_xer.is_some() {
        return Err("Resource preview accepts local documents only; retained source schedule semantics are not interpreted".into());
    }
    crate::require_resource_directory_edit(&doc)?;
    Ok((doc, req))
}

pub fn preview_resource_deadline(
    document: &[u8],
    request: &[u8],
) -> Result<sam_domain::resource_deadline::ResourceDeadlineReport, String> {
    use sam_domain::resource_deadline::{ResourceDeadlineReport, ResourceDeadlineRequest};
    if document.len() > 16 * 1024 * 1024 || request.len() > 16 * 1024 * 1024 {
        return Err("Resource finish-by inputs must each be at most 16 MiB".into());
    }
    let req: ResourceDeadlineRequest = serde_json::from_slice(request)
.map_err(|e| format!("Invalid resource finish-by request: {e}"))?;
    let scenario = serde_json::to_vec(&req.scenario).map_err(|e| e.to_string())?;
    let (doc, _) = validated_preview_inputs(document, &scenario)?;
    let (preview, deadline) = sam_engine::preview_resource_deadline(
        &doc.input,
        &doc.settings,
        &doc.resource_directory,
        &req.scenario.activity_id,
        &req.scenario.rates,
        &req.finish_by,
)?;
    Ok(ResourceDeadlineReport {
        kind: "sam_resource_deadline_report_v1".into(),
        document_sha256: sam_domain::sha256(document),
        request_sha256: sam_domain::sha256(request),
        engine_source_sha256: sam_engine::source_hash(),
        preview,
        deadline,
    })
}
