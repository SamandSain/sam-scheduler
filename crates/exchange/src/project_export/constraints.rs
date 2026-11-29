//! The constraint columns of TASK (cstr_type, cstr_date, cstr_type2, cstr_date2).
//! Edited by: X-A1. Kinds are the inverse of `project_import::constraint_kind`.
//! The type codes are from the 22.12 release XER mapping; the date cell format
//! is the one release writes for every TASK date. reference cases imported
//! and re-exported every type and every primary/secondary pair it was given unchanged.
use super::task::exact_date;
use sam_domain::schedule::Activity;
use serde_json::Value;

const KINDS: [(&str, &str); 8] = [
    ("sam_start_on_v1", "CS_MSO"),
    ("sam_start_on_or_after_v1", "CS_MSOA"),
    ("sam_start_on_or_before_v1", "CS_MSOB"),
    ("sam_finish_on_v1", "CS_MEO"),
    ("sam_finish_on_or_after_v1", "CS_MEOA"),
    ("sam_finish_on_or_before_v1", "CS_MEOB"),
    ("sam_mandatory_start_v1", "CS_MANDSTART"),
    ("sam_mandatory_finish_v1", "CS_MANDFIN"),
];
const ALAP: &str = "sam_as_late_as_possible_v1";
/// One constraint as type and date cells.
fn one(id: &str, value: &Value) -> Result<(&'static str, String), String> {
    let object = value
.as_object()
.ok_or_else(|| format!("Activity {id}: an opaque constraint cannot be exported"))?;
    let kind = object
.get("kind")
.and_then(Value::as_str)
.ok_or_else(|| format!("Activity {id}: a constraint has no kind"))?;
    if kind == ALAP {
        if object.len() != 1 {
            return Err(format!("Activity {id}: As Late As Possible carries no date"));
        }
        return Ok(("CS_ALAP", String::new()));
    }
    let code = KINDS
.iter()
.find(|(k, _)| *k == kind)
.map(|(_, c)| *c)
.ok_or_else(|| format!("Activity {id}: constraint {kind:?} cannot be exported"))?;
    let date = object
.get("date")
.and_then(Value::as_str)
.filter(|_| object.len() == 2)
.ok_or_else(|| format!("Activity {id}: a {kind} constraint has exactly a kind and a date"))?;
    exact_date(date, &format!("Activity {id} constraint date"))?;
    Ok((code, date.to_owned()))
}

/// The four TASK columns for an activity's constraints, refusing what cannot carry.
pub(crate) fn columns(a: &Activity) -> Result<[String; 4], String> {
    match a.constraints.as_slice() {
        [] => Ok(Default::default()),
        [primary] => {
            let (code, date) = one(&a.id, primary)?;
            Ok([code.into(), date, String::new(), String::new()])
        }
        [primary, secondary] => {
            let (code, date) = one(&a.id, primary)?;
            let (code2, date2) = one(&a.id, secondary)?;
            // own Status window does not offer: Start On with a secondary Finish On (reference cases
            // MOX1 X1110, which the standard behaviour then shows as primary and secondary), a secondary As Late As
            // Possible or Mandatory Start (MOX3 K1100, K1110), and the one-side windows in 181 of
            // project holding such a pair exports instead of being refused (the four H4
            // start/finish pairing rule, so SAM never authors the others.
            // The same kind twice stays refused: SAM's rule, as in the engine
            // (sam_engine::constraints::check_record_kinds); no receipt holds such a pair.
            // Mandatory Start twice is the exception: The 25.12 release keeps both.
            if code == code2 && code != "CS_MANDSTART" {
                return Err(format!(
                    "Activity {}: XER holds a primary and a different secondary constraint, not {code} twice",
                    a.id
));
            }
            Ok([code.into(), date, code2.into(), date2])
        }
        _ => Err(format!("Activity {}: An activity holds at most a primary and a secondary constraint", a.id)),
    }
}
