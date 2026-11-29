//! Pure request checks for the shared server's access items (ADMINISTRATION-002 part 2, SAM-only).
//!
//! `secure_code_reason` says whether a code request touches a secure code type, which needs the access item
//! edit_secure_codes. `touched_resources` lists the resource IDs a resource request writes, which must lie inside the
//! grant's resource access roots. Both are decided by the server inside the acting transaction (apps/server).
use crate::structure_codes::{Change, Request};
use sam_domain::{structure_codes::{Codes, Subject}, workspace::ProjectDocument};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;

/// The code type a code change writes, other than saving the type itself.
fn code_target(change: &Change) -> Option<(Subject, &str)> {
    match change {
        Change::RemoveCodeType { subject, id } | Change::UseEnterpriseCodeType { subject, id, .. } | Change::MoveCodeType { subject, id, .. } => Some((*subject, id)),
        Change::SaveCodeValue { subject, code_id, .. } | Change::SetCodeValueParent { subject, code_id, .. }
        | Change::RemoveCodeValue { subject, code_id, .. } | Change::AssignCode { subject, code_id, .. }
        | Change::ClearCode { subject, code_id, .. } | Change::MoveCodeValue { subject, code_id, .. }
        | Change::SetCodeDefault { subject, code_id, .. } | Change::OrderCodeValues { subject, code_id, .. } => Some((*subject, code_id)),
        Change::SaveCodeType { .. } | Change::ApplyCodeDefaults { .. } | Change::UndoLatest => None,
    }
}

/// Why this request needs edit_secure_codes, or None. Secure types are those the stored document marks secure, plus
/// any the request itself marks secure (marking a type secure, or lifting that mark, needs the item as well).
/// Unreadable code records are left to the staging step, which refuses them.
pub fn secure_code_reason(document: &ProjectDocument, request: &Request) -> Option<String> {
    let codes = Codes::read(document).ok()?;
    let mut secure: BTreeSet<(Subject, String)> = codes.types.iter().filter(|t| t.secure).map(|t| (t.subject, t.id.clone())).collect();
    for change in &request.changes {
        let reason = match change {
            Change::SaveCodeType { subject, id, secure: flag, .. } => {
                let key = (*subject, id.clone());
                let was = secure.contains(&key);
                match flag {
                    Some(true) => {
                        secure.insert(key);
                        Some(format!("it marks the {} code type {id} secure", subject.label()))
                    }
                    Some(false) if was => {
                        secure.remove(&key);
                        Some(format!("it lifts the secure mark of the {} code type {id}", subject.label()))
                    }
                    _ if was => Some(format!("it changes the secure {} code type {id}", subject.label())),
                    _ => None,
                }
            }
            Change::UndoLatest => {
                let restores = codes.undo.as_ref().is_some_and(|undo| undo.before.types.iter().any(|t| t.secure));
                (restores || !secure.is_empty()).then(|| "it undoes the latest code change while secure code types exist".to_string())
            }
            // Earlier assignment changes may make a secure default eligible. Setting one or
            // copying a secure type is checked separately on the same request.
            Change::ApplyCodeDefaults { subject, .. } => codes.types.iter()
.find(|row| row.subject == *subject && row.secure && row.default_value_id.is_some())
.map(|row| format!("it can apply a default for the secure {} code type {}", subject.label(), row.id)),
            other => code_target(other).filter(|(subject, id)| secure.contains(&(*subject, id.to_string())))
.map(|(subject, id)| format!("it changes the secure {} code type {id}", subject.label())),
        };
        if reason.is_some() {
            return reason;
        }
    }
    None
}

/// Why this activity code request needs edit_secure_codes, or None. Secure types are those the stored directory
/// marks secure plus any the request marks secure; every write to one needs the item (its definition, its values,
/// its order and colors), and so does marking a type secure or lifting the mark. Assigning a value to an activity is
/// an activity command and is checked where it arrives (`secure_assignment_reason`). An unreadable directory is
/// left to the staging step, which refuses it.
/// Why an activity fields request needs the see_costs access item: it sets or clears a value of a
/// Cost field (a reader without see_costs never receives Cost values). None when it touches none.
pub fn activity_cost_value_reason(
    document: &sam_domain::workspace::ProjectDocument,
    request: &crate::activity_udf_definitions::Request,
) -> Option<String> {
    let definitions = crate::activity_udf::read(document).map(|(d, _)| d).unwrap_or_default();
    request.changes.iter().filter_map(|c| c.value_field()).find_map(|field| {
        definitions
.iter()
.find(|d| d.id == field && d.data_type == sam_domain::activity_udf::DataType::Cost)
.map(|d| format!("sets or clears a value of the Cost field {} ({})", d.id, d.name))
    })
}

/// Why a Global Change request needs see_costs (GC-3): a rule it saves or applies names an expense cost field
/// (price per unit, actual or remaining cost) in a condition, an assignment or an expression, or it undoes an
/// application that changed one. A preview carries those amounts as plain text.
pub fn global_change_cost_reason(
    document: &sam_domain::workspace::ProjectDocument,
    request: &crate::global_change::Request,
) -> Option<String> {
    use crate::global_change::Change;
    use sam_domain::global_change::{Field, Rule};
    let costly = |rule: &Rule| {
        let mut names: Vec<Field> = rule.all_conditions().into_iter().filter_map(|c| c.validate().ok()).collect();
        for a in rule.then.iter().chain(&rule.otherwise) {
            names.extend(a.validate().ok());
            names.extend(a.reads().unwrap_or_default());
        }
        names.iter().any(Field::is_cost)
    };
    let stored = crate::global_change::rules(document).unwrap_or_default();
    request.changes.iter().find_map(|change| match change {
        Change::SaveRule { rule, .. } | Change::ApplySpecification { rule, .. } if costly(rule) => {
            Some(format!("global change rule {} reads or writes expense costs", rule.id))
        }
        Change::ApplyRule { id, .. } => {
            let saved_here = request.changes.iter().find_map(|c| match c {
                Change::SaveRule { rule, .. } if rule.id.eq_ignore_ascii_case(id) => Some(rule.clone()),
                _ => None,
            });
            saved_here
.or_else(|| stored.iter().find(|r| r.id.eq_ignore_ascii_case(id)).cloned())
.filter(costly)
.map(|_| format!("global change rule {id} reads or writes expense costs"))
        }
        Change::UndoApplication { application } => crate::global_change::history(document)
.unwrap_or_default()
.iter()
.find(|a| a.application == *application)
.filter(|a| a.rows.iter().flat_map(|r| &r.changes).any(|c| Field::parse(&c.field).is_ok_and(|f| f.is_cost())))
.map(|_| format!("it undoes global change application {application}, which changed expense costs")),
        _ => None,
    })
}

/// Why a fields request of the other subject areas needs see_costs: it sets or clears a value of a
/// Cost field, or restores earlier values with Undo while the project has a Cost field.
pub fn subject_cost_value_reason(
    document: &sam_domain::workspace::ProjectDocument,
    request: &crate::subject_udf::Request,
) -> Option<String> {
    use crate::subject_udf::Change;
    use sam_domain::subject_udf::{DataType, Fields};
    let fields = Fields::read(document).unwrap_or_default();
    let cost = |subject, field: &str| {
        fields.definitions.iter().any(|d| d.subject == subject && d.id == field && d.data_type == DataType::Cost)
            || request.changes.iter().any(|c| matches!(c, Change::SaveField { subject: s, id, data_type: DataType::Cost, .. } if *s == subject && id == field))
    };
    request.changes.iter().find_map(|change| match change {
        Change::SetValue { subject, field_id, .. } | Change::ClearValue { subject, field_id, .. } if cost(*subject, field_id) => {
            Some(format!("sets or clears a value of the Cost {} field {field_id}", subject.label()))
        }
        Change::SetDefault { subject, field_id, .. } | Change::ApplyDefault { subject, field_id, .. } if cost(*subject, field_id) => {
            Some(format!("changes or applies a default of the Cost {} field {field_id}", subject.label()))
        }
        Change::UndoLatest if fields.definitions.iter().any(|d| d.data_type == DataType::Cost) => {
            Some("undoes a field change in a project that has Cost fields".to_string())
        }
        _ => None,
    })
}

pub fn secure_activity_code_reason(document: &ProjectDocument, request: &crate::activity_code_definitions::Request) -> Option<String> {
    use crate::activity_code_definitions::Change as C;
    let rows = crate::activity_codes::read(document).ok()?;
    let mut secure: BTreeSet<String> = rows.iter().filter(|code| code.secure).map(|code| code.id.to_ascii_lowercase()).collect();
    for change in &request.changes {
        let (id, reason) = match change {
            C::SetActivityCodeSecure { id, secure: flag } => {
                let key = id.to_ascii_lowercase();
                let reason = if *flag { format!("it marks the activity code type {id} secure") } else { format!("it lifts the secure mark of the activity code type {id}") };
                if *flag { secure.insert(key) } else { secure.remove(&key) };
                return Some(reason);
            }
            C::SaveActivityCodeDefinition { id, .. } | C::RemoveActivityCodeDefinition { id } => (id, "changes"),
            C::CopyCompanyActivityCode { source } if source.code.secure => {
                return Some(format!("it copies the secure activity code type {}", source.code.id));
            }
            C::CopyCompanyActivityCode { source } => (&source.code.id, "copies"),
            C::SaveActivityCodeValue { code_id, .. } | C::SetActivityCodeValueParent { code_id, .. } | C::RemoveActivityCodeValue { code_id, .. }
            | C::MoveActivityCodeValue { code_id, .. } | C::SetActivityCodeValueColor { code_id, .. } => (code_id, "changes"),
            C::AssignActivityCode { code_id, .. } | C::ClearActivityCode { code_id, .. } => (code_id, "assigns or clears a value of"),
            C::AssignActivityCodeValue { workspace_code: Some(code), .. } if code.secure => {
                return Some(format!("it copies the secure activity code type {}", code.id));
            }
            C::AssignActivityCodeValue { code_id, .. } | C::ClearActivityCodeValue { code_id, .. } => (code_id, "assigns or clears a value of"),
        };
        if secure.contains(&id.to_ascii_lowercase()) {
            return Some(format!("it {reason} the secure activity code type {id}"));
        }
    }
    None
}

/// Why assigning or clearing codes with these commands needs edit_secure_codes, or None: a secure activity code
/// type's values are assigned only by a profile that holds the item.
pub fn secure_assignment_reason(document: &ProjectDocument, code_ids: &[&str]) -> Option<String> {
    let rows = crate::activity_codes::read(document).ok()?;
    code_ids.iter().find(|id| rows.iter().any(|code| code.secure && code.id.eq_ignore_ascii_case(id)))
.map(|id| format!("it assigns or clears a value of the secure activity code type {id}"))
}

/// The secure activity code types of a project and its assignments as they stand before a request is staged
/// (CODES-DICT-2). A global change, a reflection merge or edit, and Paste write activity code assignments through
/// the commands they replay, so the check is made on what staging actually changed, not on the request's shape:
/// `reason_after` compares the staged document's assignments with these and names the first secure type whose
/// assignment rows differ. A project with no secure type skips the comparison.
pub struct SecureAssignments {
    secure: BTreeSet<String>,
    rows: Vec<sam_domain::activity_codes::CodeAssignment>,
}

impl SecureAssignments {
    /// None when the project has no secure activity code type (nothing can need the item) or its codes are unreadable.
    pub fn of(document: &ProjectDocument) -> Option<Self> {
        let codes = crate::activity_codes::read(document).ok()?;
        let secure: BTreeSet<String> = codes.iter().filter(|code| code.secure).map(|code| code.id.to_ascii_lowercase()).collect();
        if secure.is_empty() {
            return None;
        }
        let rows = crate::activity_codes::assignments(document).ok()?;
        Some(Self { secure, rows })
    }

    /// Why the staged document needs edit_secure_codes, or None: an assignment row of a secure type was added,
    /// removed or given another value (an activity added or deleted by the same request counts, because its secure
    /// rows come or go with it).
    pub fn reason_after(&self, staged: &ProjectDocument) -> Option<String> {
        let after = crate::activity_codes::assignments(staged).ok()?;
        let changed = |from: &[sam_domain::activity_codes::CodeAssignment], to: &[sam_domain::activity_codes::CodeAssignment]| {
            from.iter().find(|row| self.secure.contains(&row.code_id.to_ascii_lowercase()) && !to.contains(row)).cloned()
        };
        let row = changed(&self.rows, &after).or_else(|| changed(&after, &self.rows))?;
        Some(format!("it assigns or clears a value of the secure activity code type {} (activity {})", row.code_id, row.activity_id))
    }
}

fn collect(value: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                if matches!(key.as_str(), "resource_id" | "from_resource_id" | "to_resource_id") && let Some(id) = child.as_str() {
                    found.insert(id.to_string());
                }
                // A delete with replacement names every resource it rewrites (UI-03, `crate::replacement`).
                if key == "resource_ids" {
                    found.extend(child.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string));
                }
                collect(child, found);
            }
        }
        Value::Array(rows) => rows.iter().for_each(|row| collect(row, found)),
        _ => {}
    }
}

/// The resource IDs the changes write: every `resource_id` (also `from_resource_id` and `to_resource_id`) and every
/// entry of a `resource_ids` list anywhere in a change, the `id` of add_resource, edit_resource and delete_resource,
/// and the `id` of each imported resource.
pub fn touched_resources<T: Serialize>(changes: &[T]) -> Vec<String> {
    let mut found = BTreeSet::new();
    for change in changes {
        let Ok(value) = serde_json::to_value(change) else { continue };
        collect(&value, &mut found);
        match value.get("command").and_then(Value::as_str) {
            Some("add_resource" | "edit_resource" | "delete_resource") => {
                if let Some(id) = value.get("id").and_then(Value::as_str) {
                    found.insert(id.to_string());
                }
            }
            Some("import_resource_directory") => {
                for row in value.get("resources").and_then(Value::as_array).into_iter().flatten() {
                    if let Some(id) = row.get("id").and_then(Value::as_str) {
                        found.insert(id.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    found.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn document(types: Value) -> ProjectDocument {
        let mut document = crate::new_document("P1", "Project", "2026-01-05 08:00").unwrap();
        document.structure_codes = types.as_array().cloned().unwrap_or_default();
        document
    }

    fn request(changes: Value) -> Request {
        serde_json::from_value(json!({"expected_revision": 1, "changes": changes})).unwrap()
    }

    fn type_row(id: &str, secure: bool) -> Value {
        let mut row = json!({"kind": "sam_structure_code_type_v1", "subject": "resource", "id": id, "name": id, "max_length": 8, "values": []});
        if secure {
            row["secure"] = json!(true);
        }
        row
    }

    #[test]
    fn a_plain_code_type_needs_no_secure_item() {
        let doc = document(json!([type_row("PLAIN", false)]));
        let r = request(json!([{"command": "save_code_value", "subject": "resource", "code_id": "PLAIN",
            "value": {"id": "V", "name": "V", "description": ""}, "replace": false}]));
        assert_eq!(secure_code_reason(&doc, &r), None);
    }

    #[test]
    fn every_write_to_a_secure_code_type_needs_the_item() {
        let doc = document(json!([type_row("SEC", true)]));
        for change in [
            json!({"command": "save_code_value", "subject": "resource", "code_id": "SEC", "value": {"id": "V", "name": "V", "description": ""}, "replace": false}),
            json!({"command": "assign_code", "subject": "resource", "subject_id": "R1", "code_id": "SEC", "value_id": "V", "replace": false}),
            json!({"command": "clear_code", "subject": "resource", "subject_id": "R1", "code_id": "SEC"}),
            json!({"command": "remove_code_value", "subject": "resource", "code_id": "SEC", "id": "V"}),
            json!({"command": "remove_code_type", "subject": "resource", "id": "SEC"}),
            json!({"command": "save_code_type", "subject": "resource", "id": "SEC", "name": "n", "max_length": 8, "replace": true}),
            json!({"command": "undo_latest"}),
        ] {
            assert!(secure_code_reason(&doc, &request(json!([change.clone()]))).is_some(), "{change}");
        }
    }

    #[test]
    fn marking_a_type_secure_needs_the_item_and_later_changes_in_the_same_request_follow() {
        let doc = document(json!([]));
        let r = request(json!([
            {"command": "save_code_type", "subject": "resource", "id": "NEW", "name": "n", "max_length": 8, "replace": false, "secure": true},
            {"command": "assign_code", "subject": "resource", "subject_id": "R1", "code_id": "NEW", "value_id": "V", "replace": false}]));
        assert!(secure_code_reason(&doc, &r).unwrap().contains("secure"));
    }

    #[test]
    fn touched_resources_reads_every_resource_bearing_command() {
        let changes = vec![
            json!({"command": "add_resource", "id": "R9", "name": "n", "resource_type": "labor"}),
            json!({"command": "set_resource_price", "resource_id": "R1", "price": null}),
            json!({"command": "edit_resource_details", "edit": {"operation": "substitute_role", "activity_id": "A", "role_id": "L", "from_resource_id": "R2", "to_resource_id": "R3"}}),
            json!({"command": "import_resource_directory", "resources": [{"id": "R7"}]}),
            json!({"command": "add_calendar"}),
        ];
        assert_eq!(touched_resources(&changes), vec!["R1", "R2", "R3", "R7", "R9"]);
    }
}
