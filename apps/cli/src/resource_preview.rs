use std::path::Path;
pub const DEADLINE_HELP: &str = "\nResource finish-by scenario (read only):\n  sam-scheduler preview-resource-deadline SAVED_SAM_JSON DEADLINE_REQUEST_JSON NEW_REPORT_JSON\nWrap the rate request in scenario; kind is sam_resource_deadline_request_v1, with explicit finish_by.\nReports separate latest resource windows and signed resource-calendar start margins, not activity float.\nNo Schedule integration or saved constraint.";
pub fn run_deadline(document: &str, request: &str, out: &str) -> Result<u8, String> {
    let report = sam_commands::preview_resource_deadline(
        &sam_compare::read_bounded(Path::new(document))?,
        &sam_compare::read_bounded(Path::new(request))?,
)?;
    super::write_new(
        Path::new(out),
        &serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
)?;
    println!(
        "Resource finish-by scenario saved: {out}. Project and Schedule unchanged; margins are not activity float. No compatibility claim."
);
    Ok(0)
}
pub fn run_saved(document: &str, activity: &str, out: &str) -> Result<u8, String> {
    let report = sam_commands::preview_saved_resource_rates(
        &sam_compare::read_bounded(Path::new(document))?,
        activity,
)?;
    super::write_new(
        Path::new(out),
        &serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
)?;
    println!(
        "Saved-rate scenario: {out}. Project and Schedule unchanged; no type conversion or compatibility."
);
    Ok(0)
}
pub const HELP: &str = "\nResource Dependent scenario (read only):\n  sam-scheduler preview-resource-dates SAVED_SAM_JSON RATE_REQUEST_JSON NEW_REPORT_JSON\n  sam-scheduler preview-saved-resource-dates SAVED_SAM_JSON ACTIVITY_ID NEW_REPORT_JSON\nSaved-rate variant reads every assignment fixed_units_per_hour.\nRequest pins saved document SHA256 and explicit positive hours/hour for every selected assignment.\nSeparate resource calendars; all driving, isolated unstarted local activity only.\nNo changes to the project, persisted schedule or rates. No lag/float/leveling or compatibility. See the project documentation.";
pub fn run(document: &str, request: &str, out: &str) -> Result<u8, String> {
    let report = sam_commands::preview_resource_dependent(
        &sam_compare::read_bounded(Path::new(document))?,
        &sam_compare::read_bounded(Path::new(request))?,
)?;
    super::write_new(
        Path::new(out),
        &serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
)?;
    println!(
        "Resource date scenario saved: {out}. Project and Schedule unchanged; no lag/float or compatibility."
);
    Ok(0)
}
