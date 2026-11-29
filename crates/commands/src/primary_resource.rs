//! Set Primary Resource: designate, replace or clear an activity's primary resource.
//! The designation lives on the activity's own hour assignment (domain/primary_resource.rs).
use crate::{require_resource_directory_edit, Result};
use sam_domain::{primary_resource, workspace::ProjectDocument};

/// `resource_id` Some designates (replacing any other primary on the activity); None clears.
/// Material quantities and retained assignments are not hour assignments and are refused
/// by the "not assigned" rule.
pub fn set(
    doc: &mut ProjectDocument,
    activity_id: &str,
    resource_id: Option<&str>,
) -> Result<()> {
    require_resource_directory_edit(doc)?;
    let activity = doc
.input
.activities
.iter_mut()
.find(|a| a.id == activity_id)
.ok_or("Unknown activity")?;
    primary_resource::set_primary(activity, resource_id)?;
    Ok(())
}
