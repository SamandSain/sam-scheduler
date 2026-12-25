//! Primary and secondary constraints under the rules (ACTIVITIES-009): one command sets
//! both, on tasks and milestones, started or not.
use super::*;
use sam_engine::{ConstraintSpec, PrimaryKind};

/// One constraint as submitted: a kind name (`start_on_or_after`) and, except for
/// `as_late_as_possible`, its date (`YYYY-MM-DD HH:MM`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConstraintInput {
    pub kind: String,
    #[serde(default)]
    pub date: Option<String>,
    /// N19 (the 26.10 release, unconfirmed): the slot's description. Absent keeps the slot's current description while the
    /// slot keeps a constraint; an empty text clears it (crate::constraint_descriptions).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

const KINDS: &str = "mandatory_start, mandatory_finish, as_late_as_possible, finish_on, start_on, start_on_or_after, start_on_or_before, finish_on_or_before, finish_on_or_after";

fn spec(input: &ConstraintInput) -> Result<ConstraintSpec> {
    let kind = PrimaryKind::from_name(&input.kind)
.ok_or_else(|| format!("Unknown constraint kind {:?}; use one of {KINDS}", input.kind))?;
    Ok(ConstraintSpec { kind, date: input.date.clone() })
}

/// A single-constraint command (start_on, finish_on_or_before,...) on the rules (CONSTRAINTS-2): it sets the
/// primary through the rules, so milestones and started tasks take it as `set_activity_constraints` allows; an
/// existing secondary that still pairs with the new primary stays, one that no longer pairs is removed. No date
/// clears both, as a missing primary does.
pub(crate) fn set_primary(doc: &mut ProjectDocument, id: &str, date: Option<String>, kind: &str) -> Result<()> {
    let Some(date) = date else {
        return set_activity_constraints(doc, id, None, None);
    };
    let name = kind.strip_prefix("sam_").and_then(|k| k.strip_suffix("_v1")).ok_or("Unknown constraint kind")?;
    // Descriptions are kept as they are (N19): `None` keeps a slot's description while the slot keeps a constraint.
    let primary = ConstraintInput { kind: name.into(), date: Some(date), description: None };
    let secondary = {
        let a = doc.input.activities.iter().find(|a| a.id == id).ok_or_else(|| format!("Unknown activity {id}: this project has no activity with that Activity ID. Check the ID against the activity list."))?;
        sam_engine::constraint_pair(a)?;
        a.constraints.get(1).and_then(|v| {
            let k = v.get("kind")?.as_str()?.strip_prefix("sam_")?.strip_suffix("_v1")?.to_string();
            Some(ConstraintInput { kind: k, date: v.get("date").and_then(|d| d.as_str()).map(str::to_string), description: None })
        })
    };
    if let Some(kept) = secondary {
        let mut trial = doc.clone();
        if set_activity_constraints(&mut trial, id, Some(&primary), Some(&kept)).is_ok() {
            *doc = trial;
            return Ok(());
        }
    }
    set_activity_constraints(doc, id, Some(&primary), None)
}

/// Start On or After for an activity that is not in the project yet (a pasted row).
pub(crate) fn hold_start(activity: &mut sam_domain::schedule::Activity, date: &str) -> Result<()> {
    let start = spec(&ConstraintInput { kind: "start_on_or_after".into(), date: Some(date.to_owned()), description: None })?;
    sam_engine::validate_compat_constraint_edit(activity, Some(&start), None)?;
    activity.constraints = vec![start.record()];
    Ok(())
}

/// Replace an activity's constraints with the given primary and optional secondary
/// (`None` primary clears both). Opaque records already on the activity are never discarded.
/// Each slot's description follows the slot (N19, crate::constraint_descriptions): kept, set or cleared as the
/// input says, and removed with a slot that no longer holds a constraint. Descriptions never reach schedule math.
pub(crate) fn set_activity_constraints(
    doc: &mut ProjectDocument,
    id: &str,
    primary: Option<&ConstraintInput>,
    secondary: Option<&ConstraintInput>,
) -> Result<()> {
    let descriptions = [primary.and_then(|p| p.description.as_deref()), secondary.and_then(|s| s.description.as_deref())];
    let (primary, secondary) = (primary.map(spec).transpose()?, secondary.map(spec).transpose()?);
    let a = doc
.input
.activities
.iter_mut()
.find(|a| a.id == id)
.ok_or_else(|| format!("Unknown activity {id}: this project has no activity with that Activity ID. Check the ID against the activity list."))?;
    // Recognition first: an opaque or malformed record blocks every edit of this field.
    sam_engine::constraint_pair(a)?;
    sam_engine::validate_compat_constraint_edit(a, primary.as_ref(), secondary.as_ref())?;
    a.constraints = [primary, secondary].into_iter().flatten().map(|s| s.record()).collect();
    let held = [!a.constraints.is_empty(), a.constraints.len() > 1];
    crate::constraint_descriptions::reconcile(doc, id, held, descriptions)
}
