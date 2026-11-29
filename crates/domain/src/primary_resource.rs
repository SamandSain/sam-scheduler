//! Primary resource of an activity (Activity Details > General > Primary Resource,
//! XER TASK.rsrc_id). The designation is one flag, `primary`, on the activity's own
//! local hour assignment, so removing the assignment removes the designation and an
//! Activity ID change carries it with the activity. At most one assignment per
//! activity is primary. Material quantities and role-only links are never primary.
use crate::{
    assignments::ResourceAssignment,
    schedule::Activity,
    workspace::ProjectDocument,
};
use serde::{Deserialize, Serialize};

/// One row of the dependent view: an activity and its primary resource.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrimaryRow {
    pub activity_id: String,
    pub resource_id: String,
    pub resource_name: String,
}

/// The activity's primary resource ID, or none. Refuses more than one.
pub fn primary_of(activity: &Activity) -> Result<Option<String>, String> {
    let mut found: Option<String> = None;
    for value in &activity.resources {
        if !ResourceAssignment::recognized(value) {
            continue;
        }
        let row = ResourceAssignment::read(value)?;
        if row.primary {
            if found.is_some() {
                return Err(format!(
                    "Activity {} has more than one primary resource",
                    activity.id
));
            }
            found = Some(row.resource_id);
        }
    }
    Ok(found)
}

/// Every activity's primary resource, in activity order. This is what the Activities
/// table's Primary Resource column and the XER TASK.rsrc_id column read.
pub fn view(doc: &ProjectDocument) -> Result<Vec<PrimaryRow>, String> {
    let mut rows = vec![];
    for a in &doc.input.activities {
        if let Some(resource_id) = primary_of(a)? {
            let resource_name = doc
.resource_directory
.iter()
.find(|r| r.id == resource_id)
.map(|r| r.name.clone())
.ok_or("Primary resource references an unknown Resource ID")?;
            rows.push(PrimaryRow {
                activity_id: a.id.clone(),
                resource_id,
                resource_name,
            });
        }
    }
    Ok(rows)
}

/// Document rule: no activity has two primaries. Called by project validation.
pub fn validate(doc: &ProjectDocument) -> Result<(), String> {
    for a in &doc.input.activities {
        primary_of(a)?;
    }
    Ok(())
}

/// Designate `resource_id` as the activity's primary (replacing any other) or, with
/// none, clear the designation. The resource must already be assigned to the activity.
/// Returns the previous primary, so the caller can report what was replaced.
pub fn set_primary(
    activity: &mut Activity,
    resource_id: Option<&str>,
) -> Result<Option<String>, String> {
    let previous = primary_of(activity)?;
    match resource_id {
        Some(id) => {
            if !activity.resources.iter().any(|v| {
                ResourceAssignment::recognized(v)
                    && ResourceAssignment::read(v).is_ok_and(|r| r.resource_id == id)
            }) {
                return Err(format!(
                    "Resource {id} is not assigned to activity {}; assign it before making it primary",
                    activity.id
));
            }
        }
        None if previous.is_none() => {
            return Err(format!("Activity {} has no primary resource to clear", activity.id));
        }
        None => {}
    }
    for value in &mut activity.resources {
        if !ResourceAssignment::recognized(value) {
            continue;
        }
        let mut row = ResourceAssignment::read(value)?;
        let want = resource_id == Some(row.resource_id.as_str());
        if row.primary != want {
            row.primary = want;
            *value = serde_json::to_value(&row).map_err(|e| e.to_string())?;
        }
    }
    Ok(previous)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn activity(rows: &[(&str, bool)]) -> Activity {
        let mut a: Activity = serde_json::from_value(json!({
            "id": "A1", "wbs": "W", "type": "task_dependent", "calendar": "C",
            "duration_hours": 8, "status": "not_started", "duration_type": "fixed_duration",
            "percent_complete_type": "duration", "actual_start": null, "actual_finish": null,
            "constraints": [], "resources": [], "expected_finish": null
        }))
.unwrap_or_else(|_| panic!("activity fixture"));
        for (id, primary) in rows {
            let mut v = json!({
                "kind": "sam_resource_assignment_v1", "resource_id": id,
                "planned_units_hours": "8", "remaining_units_hours": "8"
            });
            if *primary {
                v["primary"] = json!(true);
            }
            a.resources.push(v);
        }
        a
    }

    #[test]
    fn designate_replace_and_clear() {
        let mut a = activity(&[("R1", false), ("R2", false)]);
        assert_eq!(primary_of(&a).unwrap(), None);
        assert_eq!(set_primary(&mut a, Some("R1")).unwrap(), None);
        assert_eq!(primary_of(&a).unwrap(), Some("R1".into()));
        assert_eq!(set_primary(&mut a, Some("R2")).unwrap(), Some("R1".into()));
        assert_eq!(primary_of(&a).unwrap(), Some("R2".into()));
        assert!(a.resources[0].get("primary").is_none(), "a cleared flag is not stored");
        assert_eq!(set_primary(&mut a, None).unwrap(), Some("R2".into()));
        assert_eq!(primary_of(&a).unwrap(), None);
    }

    #[test]
    fn refuses_unassigned_clear_without_primary_and_two_primaries() {
        let mut a = activity(&[("R1", false)]);
        assert!(set_primary(&mut a, Some("R9")).unwrap_err().contains("not assigned"));
        assert!(set_primary(&mut a, None).unwrap_err().contains("no primary"));
        let two = activity(&[("R1", true), ("R2", true)]);
        assert!(primary_of(&two).unwrap_err().contains("more than one"));
    }
}
