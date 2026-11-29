pub const REVIEW_REQUIRED: &str = "Distribution plan and template changes require Preview and Commit through the distribution workflow: use preview-distribution / commit-distribution (workspace or lan)";
/// Direct import/recovery/clipboard paths cannot create or remove reviewed distribution data.
pub fn require_unplanned_recovery(doc: &ProjectDocument) -> Result<(), String> {
    if sam_domain::resource_distribution::present(&doc.input)
        || doc.resource_details.iter().any(|v| v.get("kind").and_then(serde_json::Value::as_str)==Some("sam_resource_curve_v1")) {
        return Err(REVIEW_REQUIRED.into());
    }
    Ok(())
}
/// Curve dictionary template edits only (save/replace/remove of a curve). The standalone desktop shows these in
/// Review Changes with distribution authority; assignment plan edits stay on the dedicated distribution routes.
pub(crate) fn is_curve_template(command: &crate::Command) -> bool {
    use sam_domain::resource_details::{Edit as DetailEdit, Record};
    match command {
        crate::Command::EditResourceDetails { edit: DetailEdit::Save { record: Record::Curve { .. }, .. } } => true,
        crate::Command::EditResourceDetails { edit: DetailEdit::Remove { key } } => key.starts_with("curve:"),
        _ => false,
    }
}
pub(crate) fn requires_review(command: &crate::Command) -> bool {
    use sam_domain::resource_details::{Edit as DetailEdit, Record};
    match command {
        crate::Command::EditResourceDistribution { .. } => true,
        crate::Command::EditResourceDetails { edit: DetailEdit::Save { record: Record::Curve { .. }, .. } } => true,
        crate::Command::EditResourceDetails { edit: DetailEdit::Remove { key } } => key.starts_with("curve:"),
        _ => false,
    }
}
use sam_domain::{assignments::ResourceAssignment,resource_distribution::{AssignmentDistribution,Edit},resource_details::Record,workspace::ProjectDocument};
pub(crate) fn apply(doc:&mut ProjectDocument,edit:Edit)->Result<(),String>{
    crate::require_resource_directory_edit(doc)?;
    if doc.source_xer.is_some()||doc.original_source_xer.is_some(){return Err("Resource distributions are available only on a project made in SAM, not on one imported from a file. The imported file is unchanged".into());}
    let (activity_id,resource_id)=match &edit{Edit::SetCurve{activity_id,resource_id,..}|Edit::SetManual{activity_id,resource_id,..}|Edit::Clear{activity_id,resource_id}=>(activity_id.clone(),resource_id.clone())};
    let index=doc.input.activities.iter().position(|a|a.id==activity_id).ok_or("Unknown distribution activity")?;
    let position=doc.input.activities[index].resources.iter().position(|v|v["resource_id"]==resource_id).ok_or("Assign recognized Labor/Nonlabor hours before distribution planning")?;
    let mut row=ResourceAssignment::read(&doc.input.activities[index].resources[position])?;
    let basis_sha256=sam_engine::resource_distribution_basis(doc)?;
    let check=|replace:bool,curve:bool|->Result<(),String>{
        if row.distribution.is_some()!=replace{return Err("Choose an unplanned assignment or explicitly replace its distribution".into());}
        if row.distribution.as_ref().is_some_and(|p|matches!(p,AssignmentDistribution::Curve{..})!=curve){return Err("Explicitly clear the old curve/manual mode before switching; no implicit plan removal".into());}Ok(())
    };
    row.distribution=match edit {
        Edit::Clear{..}=>{if row.distribution.is_none(){return Err("Assignment has no distribution to clear".into());}None},
        Edit::SetCurve{curve_id,replace,..}=>{check(replace,true)?;let rows=sam_domain::resource_details::editable(doc)?;
            let (name,weights)=rows.iter().find_map(|r|if let Record::Curve{id,name,weights}=r{if sam_domain::legacy_names::standard_curve_id(id)==sam_domain::legacy_names::standard_curve_id(&curve_id){Some((name.clone(),weights.clone()))}else{None}}else{None}).or_else(||sam_domain::resource_distribution::standard_curve(&curve_id)).ok_or("Unknown resource curve")?;
            Some(AssignmentDistribution::Curve{basis_sha256,curve_id,curve_name:name,weights})},
        Edit::SetManual{buckets,replace,..}=>{check(replace,false)?;Some(AssignmentDistribution::Manual{basis_sha256,buckets})},
    };
    row.validate_units()?;doc.input.activities[index].resources[position]=serde_json::to_value(row).map_err(|e|e.to_string())?;
    sam_engine::resource_distribution_report(doc)?;Ok(())
}
pub fn report(doc:&ProjectDocument)->Result<sam_domain::resource_distribution::Report,String>{crate::validate(doc)?;crate::require_resource_directory_edit(doc)?;sam_engine::resource_distribution_report(doc)}
/// Read-only: a dictionary curve applied to one assignment and bucketed by timescale (nothing is saved).
pub fn curve_preview(doc:&ProjectDocument,request:&sam_domain::resource_distribution::CurveRequest)->Result<sam_domain::resource_distribution::CurvePreview,String>{
    crate::validate(doc)?;crate::require_resource_directory_edit(doc)?;sam_engine::curve_preview(doc,request)
}
/// Read-only: a dictionary curve's percent of units per 5% of duration (sums to 100).
pub fn curve_profile(doc:&ProjectDocument,curve_id:&str)->Result<sam_domain::resource_distribution::CurveProfile,String>{
    crate::validate(doc)?;sam_engine::curve_profile(doc,curve_id)
}
