//! Default-deny ownership boundary for complete resource records.
use sam_domain::workspace::ProjectDocument;
use serde_json::{Value,json};

fn owned_collection(key:&str)->bool {
    key.starts_with("resource_") || matches!(key,"cost_accounts"|"expense_categories"|"activity_expenses")
}

pub const REVIEW_REQUIRED: &str = "Resource-owned inputs and costs require Preview and Commit: use workspace preview-resources / commit-resources (or lan preview-resources / commit-resources); reviewed cost, availability, distribution, finance, calendar-binding and reflection workflows retain their scoped operations";

// Resource-prefixed document collections and complete assignment values are owned
// structurally. New optional fields/record kinds cannot silently escape this gate.
fn inputs(doc: &ProjectDocument) -> Value {
    let value=json!(doc);
    let collections:std::collections::BTreeMap<_,_>=value.as_object().unwrap().iter()
.filter(|(key,_)|owned_collection(key)).collect();
    let assignments:Vec<_>=doc.input.activities.iter().filter(|a|!a.resources.is_empty())
.map(|a|json!([a.id,a.resources])).collect();
    json!([collections,assignments])
}

// A LOCAL capability is deliberately narrower than resource/network authority.
// Strip only its established core fields; all remaining/new fields still deny.
// It cannot silently delete a priced/bound resource or move money-bearing rows.
fn outside_local_scope(doc:&ProjectDocument)->Value {
    let value=json!(doc);
    let collections:std::collections::BTreeMap<_,_>=value.as_object().unwrap().iter()
.filter(|(key,_)|owned_collection(key) && key.as_str()!="resource_directory").collect();
    let directory:Vec<_>=doc.resource_directory.iter().filter_map(|r| {
        let mut v=json!(r);let object=v.as_object_mut().unwrap();
        for key in ["id","name","resource_type","calendar_id"] {object.remove(key);}
        (!object.is_empty()).then(||json!([r.id,v]))
    }).collect();
    let assignments:Vec<_>=doc.input.activities.iter().filter_map(|a| {
        let rows:Vec<_>=a.resources.iter().filter_map(|r| {
            let mut v=r.clone();
            if r.get("kind").and_then(Value::as_str)==Some("sam_resource_assignment_v1") {
                let object=v.as_object_mut().unwrap();
                for key in ["kind","resource_id","planned_units_hours","remaining_units_hours","actual_units_hours","fixed_units_per_hour","primary"] {object.remove(key);}
            }
            (!v.as_object().is_some_and(|o|o.is_empty())).then(||json!([r.get("resource_id"),v]))
        }).collect();
        (!rows.is_empty()).then(||json!([a.id,rows]))
    }).collect();
    json!([collections,directory,assignments])
}

pub(crate) fn require_local_scope(before:&ProjectDocument,after:&ProjectDocument)->Result<(),String>{
    if outside_local_scope(before)!=outside_local_scope(after) {Err(REVIEW_REQUIRED.into())} else {Ok(())}
}

pub fn require_review(before:&ProjectDocument,after:&ProjectDocument)->Result<(),String>{
    if inputs(before)!=inputs(after) {Err(REVIEW_REQUIRED.into())} else {Ok(())}
}

/// A report-bound resource edit cannot approve a state the stores cannot save.
pub(crate) fn require_payload(before:&sam_domain::workspace::ProjectState,after:&sam_domain::workspace::ProjectState)->Result<(),String>{
    // The stores' limit since X2: project data of 64 MiB, retained XER bytes counted separately (as the
    use sam_domain::workspace::{MAX_PROJECT_DATA_BYTES, MAX_PROJECT_DATA_MIB};
    // Measured first: whether the edit touched resources at all takes far longer to tell, and only matters over the limit.
    let bytes=sam_domain::json_len(after).map_err(|e|e.to_string())?;
    if bytes.saturating_sub(after.document.xer_payload_allowance())>MAX_PROJECT_DATA_BYTES
        && (inputs(&before.document)!=inputs(&after.document) || crate::activity_choices::pair_changed(&before.document, &after.document)) {
        return Err(format!("Resource edit would make the saved state {bytes} bytes, over the {MAX_PROJECT_DATA_MIB} MiB project data storage limit. Nothing was written"));
    }
    Ok(())
}

pub fn contains_hours(doc:&ProjectDocument)->bool {
    doc.input.activities.iter().any(|a|a.resources.iter().any(|r|r.get("kind").and_then(Value::as_str)==Some("sam_resource_assignment_v1")))
}
