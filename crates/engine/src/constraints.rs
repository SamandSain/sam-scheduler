//! One explicit primary constraint. Opaque imported constraints are never inferred.
use crate::calendar::{WorkCalendar, date};
use sam_domain::schedule::{Activity, Calendar};

/// Typed calendar rounding; callers choose display formatting without changing dates.
pub struct ConstraintRounding {
    pub kind: PrimaryKind,
    pub early: String,
    pub late: String,
}
impl ConstraintRounding {
    pub fn format_with(&self, display: impl Fn(&str) -> String) -> String {
        let early = display(&self.early);
        let late = display(&self.late);
        let (endpoint, detail) = match self.kind {
            PrimaryKind::MandatoryStart => (
                "start",
                format!("Early start forced to {early}; late start forced to {late}."),
),
            PrimaryKind::MandatoryFinish => (
                "finish",
                format!("Early finish forced to {early}; late finish forced to {late}."),
),
            PrimaryKind::StartOn => ("start", format!("Early >= {early}; late <= {late}.")),
            _ => (
                "finish",
                format!("Early finish >= {early}; late finish <= {late}."),
),
        };
        format!(
            "Constraint Date is not a working {endpoint}. {detail} This rounding alone can give negative total float. Choose a working {endpoint} to avoid it."
)
    }
}
pub fn constraint_rounding(
    calendar: &Calendar,
    value: &str,
    kind: PrimaryKind,
) -> Result<Option<ConstraintRounding>, String> {
    if !matches!(
        kind,
        PrimaryKind::MandatoryStart
            | PrimaryKind::MandatoryFinish
            | PrimaryKind::StartOn
            | PrimaryKind::FinishOn
) {
        return Ok(None);
    }
    let bound = date(value)?;
    let calendar = WorkCalendar::new(calendar)?;
    let (early, late) = if matches!(kind, PrimaryKind::StartOn | PrimaryKind::MandatoryStart) {
        (
            calendar.next_start(bound)?,
            calendar.event_before(bound, false)?,
)
    } else {
        (
            calendar.finish_at_or_after(bound)?,
            calendar.finish_at_or_before(bound)?,
)
    };
    Ok((early != late).then(|| ConstraintRounding {
        kind,
        early: early.format("%Y-%m-%d %H:%M").to_string(),
        late: late.format("%Y-%m-%d %H:%M").to_string(),
    }))
}
pub fn start_on_notice(calendar: &Calendar, value: &str) -> Result<Option<String>, String> {
    Ok(constraint_rounding(calendar, value, PrimaryKind::StartOn)?
.map(|n| n.format_with(str::to_owned)))
}
pub fn finish_on_notice(calendar: &Calendar, value: &str) -> Result<Option<String>, String> {
    Ok(constraint_rounding(calendar, value, PrimaryKind::FinishOn)?
.map(|n| n.format_with(str::to_owned)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrimaryKind {
    MandatoryStart,
    MandatoryFinish,
    AsLateAsPossible,
    FinishOn,
    StartOn,
    StartOnOrAfter,
    StartOnOrBefore,
    FinishOnOrBefore,
    FinishOnOrAfter,
}
impl PrimaryKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::MandatoryStart => "Mandatory Start",
            Self::MandatoryFinish => "Mandatory Finish",
            Self::AsLateAsPossible => "As Late As Possible",
            Self::FinishOn => "Finish On",
            Self::StartOn => "Start On",
            Self::StartOnOrAfter => "Start On or After",
            Self::StartOnOrBefore => "Start On or Before",
            Self::FinishOnOrBefore => "Finish On or Before",
            Self::FinishOnOrAfter => "Finish On or After",
        }
    }
}
pub fn primary_constraint(a: &Activity) -> Result<Option<(PrimaryKind, Option<&str>)>, String> {
    if a.constraints.is_empty() {
        return Ok(None);
    }
    if a.constraints.len() != 1 {
        return Err("Multiple or secondary constraints are retained but unsupported".into());
    }
    parse_record(&a.constraints[0]).map(Some)
}
/// One stored record as an edit reads it: its shape (`record_shape`) and a date the edits accept.
fn parse_record(value: &serde_json::Value) -> Result<(PrimaryKind, Option<&str>), String> {
    let (kind, date) = record_shape(value)?;
    if let Some(date) = date {
        validate_constraint_date(date)?;
    }
    Ok((kind, date))
}
/// One stored record as SAM recognizes it: exactly `kind` (ALAP) or `kind` and a `date`
/// string. Anything else is an opaque record that is kept but never edited or calculated.
/// The date itself is left to the reader: edits take whole hours, the calculation minutes.
pub(crate) fn record_shape(value: &serde_json::Value) -> Result<(PrimaryKind, Option<&str>), String> {
    let obj = value
.as_object()
.ok_or("Opaque constraint retained; editing and calculation are unsupported")?;
    if obj.len() == 1
        && obj.get("kind").and_then(|v| v.as_str()) == Some("sam_as_late_as_possible_v1")
    {
        return Ok((PrimaryKind::AsLateAsPossible, None));
    }
    if obj.len() != 2 {
        return Err("Opaque constraint retained; editing and calculation are unsupported".into());
    }
    let kind = match obj.get("kind").and_then(|v| v.as_str()) {
        Some("sam_mandatory_start_v1") => PrimaryKind::MandatoryStart,
        Some("sam_mandatory_finish_v1") => PrimaryKind::MandatoryFinish,
        Some("sam_finish_on_v1") => PrimaryKind::FinishOn,
        Some("sam_start_on_v1") => PrimaryKind::StartOn,
        Some("sam_start_on_or_after_v1") => PrimaryKind::StartOnOrAfter,
        Some("sam_start_on_or_before_v1") => PrimaryKind::StartOnOrBefore,
        Some("sam_finish_on_or_before_v1") => PrimaryKind::FinishOnOrBefore,
        Some("sam_finish_on_or_after_v1") => PrimaryKind::FinishOnOrAfter,
        _ => {
            return Err(
                "Opaque constraint retained; editing and calculation are unsupported".into(),
);
        }
    };
    let value = obj
.get("date")
.and_then(|v| v.as_str())
.ok_or("Constraint Date must be a string")?;
    Ok((kind, Some(value)))
}
/// The standard behaviour keeps one primary and one secondary (cstr_type, cstr_type2). More records, or the same
/// kind twice, are not constraints it holds: they stay on the activity, retained but unsupported.
pub(crate) fn check_record_kinds(kinds: &[PrimaryKind]) -> Result<(), String> {
    match kinds {
        [_, _, _, ..] => Err("An activity holds at most a primary and a secondary constraint".into()),
        // The 25.12 release imports and schedules a primary and a secondary that are both Mandatory Start (a reference case, a reference case,
        // a reference case, a reference case): the early start takes the secondary's date, the late start the primary's, and it writes
        // both back unchanged.
        [PrimaryKind::MandatoryStart, PrimaryKind::MandatoryStart] => Ok(()),
        [first, second] if first == second => Err(format!(
            "{} twice is retained but unsupported; an activity holds one primary and a different secondary",
            first.label()
)),
        _ => Ok(()),
    }
}

/// A constraint as read from a record: its kind and, except for ALAP, its date.
pub type ConstraintEntry<'a> = (PrimaryKind, Option<&'a str>);
/// The constraints as the rules hold them on an activity: a primary and an optional
/// secondary (the standard behaviour keeps at most these two; the XER carries them as cstr_type/cstr_date and
/// cstr_type2/cstr_date2).
pub fn constraint_pair(
    a: &Activity,
) -> Result<(Option<ConstraintEntry<'_>>, Option<ConstraintEntry<'_>>), String> {
    match a.constraints.as_slice() {
        [] => Ok((None, None)),
        [one] => Ok((Some(parse_record(one)?), None)),
        [first, second] => {
            let (p, s) = (parse_record(first)?, parse_record(second)?);
            check_record_kinds(&[p.0, s.0])?;
            Ok((Some(p), Some(s)))
        }
        _ => Err("An activity holds at most a primary and a secondary constraint".into()),
    }
}

impl PrimaryKind {
    /// The command and JSON name (`start_on_or_after`).
    pub fn name(self) -> &'static str {
        match self {
            Self::MandatoryStart => "mandatory_start",
            Self::MandatoryFinish => "mandatory_finish",
            Self::AsLateAsPossible => "as_late_as_possible",
            Self::FinishOn => "finish_on",
            Self::StartOn => "start_on",
            Self::StartOnOrAfter => "start_on_or_after",
            Self::StartOnOrBefore => "start_on_or_before",
            Self::FinishOnOrBefore => "finish_on_or_before",
            Self::FinishOnOrAfter => "finish_on_or_after",
        }
    }
    pub fn from_name(name: &str) -> Option<Self> {
        [
            Self::MandatoryStart,
            Self::MandatoryFinish,
            Self::AsLateAsPossible,
            Self::FinishOn,
            Self::StartOn,
            Self::StartOnOrAfter,
            Self::StartOnOrBefore,
            Self::FinishOnOrBefore,
            Self::FinishOnOrAfter,
        ]
.into_iter()
.find(|k| k.name() == name)
    }
    /// The stored record kind (`sam_start_on_or_after_v1`).
    pub fn record_kind(self) -> String {
        format!("sam_{}_v1", self.name())
    }
    /// ALAP is the one kind without a date.
    pub fn takes_date(self) -> bool {
        self != Self::AsLateAsPossible
    }
    pub fn is_start(self) -> bool {
        matches!(
            self,
            Self::MandatoryStart | Self::StartOn | Self::StartOnOrAfter | Self::StartOnOrBefore
)
    }
    pub fn is_finish(self) -> bool {
        matches!(
            self,
            Self::MandatoryFinish | Self::FinishOn | Self::FinishOnOrAfter | Self::FinishOnOrBefore
)
    }
    /// The four bounds accepted as a secondary constraint (and carried by the XER writer).
    pub fn can_be_secondary(self) -> bool {
        matches!(
            self,
            Self::StartOnOrAfter
                | Self::StartOnOrBefore
                | Self::FinishOnOrAfter
                | Self::FinishOnOrBefore
)
    }
}

/// One requested constraint: a kind and, except for ALAP, its date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstraintSpec {
    pub kind: PrimaryKind,
    pub date: Option<String>,
}
impl ConstraintSpec {
    pub fn record(&self) -> serde_json::Value {
        match &self.date {
            Some(date) if self.kind.takes_date() => {
                serde_json::json!({"kind": self.kind.record_kind(), "date": date})
            }
            _ => serde_json::json!({"kind": self.kind.record_kind()}),
        }
    }
}

/// Rules for editing constraints under the rules. SAM's specification from the database the standard behaviour
/// Professional 22.12's Activity Details > Status help; the project documentation lists each
/// inferred rule, not yet confirmed against the expected result:
/// - tasks and milestones only (no Level of Effort or WBS Summary), not Completed;
/// - a start milestone takes start-side constraints, a finish milestone finish-side ones,
///   and As Late As Possible for both;
/// - a secondary needs a primary; both are one of the four on-or-after/on-or-before bounds,
///   one on the start and one on the finish;
/// - every constraint except ALAP has a valid date; ALAP has none.
pub fn validate_compat_constraint_edit(
    a: &Activity,
    primary: Option<&ConstraintSpec>,
    secondary: Option<&ConstraintSpec>,
) -> Result<(), String> {
    if primary.is_none() && secondary.is_some() {
        return Err("A secondary constraint needs a primary constraint".into());
    }
    if primary.is_none() {
        return Ok(());
    }
    if !matches!(
        a.activity_type.as_str(),
        "task_dependent" | "start_milestone" | "finish_milestone"
) {
        return Err(
            "Constraints are set on task and milestone activities; Level of Effort and WBS Summary activities take none".into(),
);
    }
    if a.status == "completed" {
        return Err("A Completed activity takes no constraint; remove it instead".into());
    }
    for spec in [primary, secondary].into_iter().flatten() {
        match (&spec.date, spec.kind.takes_date()) {
            (Some(date), true) => validate_constraint_date(date)?,
            (None, true) => {
                return Err(format!("{} needs a Constraint Date", spec.kind.label()));
            }
            (Some(_), false) => {
                return Err("As Late As Possible is date-free; leave the Constraint Date empty".into());
            }
            (None, false) => {}
        }
        let side_ok = match a.activity_type.as_str() {
            "start_milestone" => spec.kind.is_start() || spec.kind == PrimaryKind::AsLateAsPossible,
            "finish_milestone" => spec.kind.is_finish() || spec.kind == PrimaryKind::AsLateAsPossible,
            _ => true,
        };
        if !side_ok {
            return Err(format!(
                "{} is not available on a {}",
                spec.kind.label(),
                if a.activity_type == "start_milestone" { "Start Milestone" } else { "Finish Milestone" }
));
        }
    }
    if let (Some(p), Some(s)) = (primary, secondary) {
        if !p.kind.can_be_secondary() || !s.kind.can_be_secondary() || p.kind.is_start() == s.kind.is_start() {
            return Err(format!(
                "Secondary {} does not pair with Primary {}: a secondary is an on-or-after or on-or-before bound on the other of start and finish; Mandatory, On and As Late As Possible primaries take none",
                s.kind.label(),
                p.kind.label()
));
        }
    }
    Ok(())
}
pub fn start_on_or_after(a: &Activity) -> Result<Option<&str>, String> {
    Ok(primary_constraint(a)?.and_then(|(kind, value)| {
        (kind == PrimaryKind::StartOnOrAfter)
.then_some(value)
.flatten()
    }))
}
pub fn validate_constraint_date(value: &str) -> Result<(), String> {
    date(value)
.map(|_| ())
.map_err(|e| format!("Constraint Date: {e}"))
}
pub fn validate_constraint_edit(a: &Activity) -> Result<(), String> {
    primary_constraint(a)?;
    if a.activity_type != "task_dependent"
        || a.status != "not_started"
        || a.actual_start.is_some()
        || a.actual_finish.is_some()
    {
        return Err(
            "Constraint editing requires an unstarted Task Dependent activity without actual dates"
.into(),
);
    }
    Ok(())
}
