//! Which links to a closed (reference-only) project the rules can schedule. One rule, used by
//! the calculation (`external::closed_links`) and by the read-only External Relationships report
//! (`closed_link_refusal`), so the report can never admit a link the calculation refuses.
//!
//! The 22.12 release help ("Schedule Options", General tab): Retained Logic, Progress Override and Actual
//! Dates describe how the standard behaviour treats a progressed activity's logic. An activity that has not started
//! has no progress to retain or override, so the option does not decide its date from a closed
//! predecessor. That is the standard help, not an observation; reference cases confirms it.
use super::*;

pub const CLOSED_PEER_REFUSAL: &str = "Closed-peer scheduling requires zero-lag Finish-to-Start links on Not Started tasks without ALAP or external date fields";

/// What the rule needs to know about the local end of a link to a closed project.
pub(super) struct LocalEnd {
    pub(super) task: bool,
    pub(super) not_started: bool,
    pub(super) alap: bool,
    pub(super) external_dates: bool,
}

pub(super) fn admits(relationship_type: &str, lag_minutes: i64, end: &LocalEnd) -> bool {
    relationship_type == "FS" && lag_minutes == 0 && end.task && end.not_started && !end.alap && !end.external_dates
}

/// None when the closed-peer profile can schedule this link at the local activity; otherwise the reason.
/// The progress option no longer matters (see the module note).
pub fn closed_link_refusal(activity: &Activity, relationship_type: &str, lag_minutes: i64) -> Option<&'static str> {
    let alap = activity.constraints.iter().any(|c| matches!(constraint(c), Ok((Cstr::AsLateAsPossible, _))));
    let end = LocalEnd {
        task: activity.activity_type == "task_dependent",
        not_started: activity.status == "not_started",
        alap,
        external_dates: activity.external_early_start.is_some() || activity.external_late_finish.is_some(),
    };
    if admits(relationship_type, lag_minutes, &end) { None } else { Some(CLOSED_PEER_REFUSAL) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end() -> LocalEnd {
        LocalEnd { task: true, not_started: true, alap: false, external_dates: false }
    }

    #[test]
    fn zero_lag_fs_on_a_not_started_task_is_admitted() {
        assert!(admits("FS", 0, &end()));
    }

    #[test]
    fn other_types_lag_and_started_or_constrained_ends_are_refused() {
        assert!(!admits("SS", 0, &end()));
        assert!(!admits("FS", 60, &end()));
        assert!(!admits("FS", 0, &LocalEnd { not_started: false, ..end() }));
        assert!(!admits("FS", 0, &LocalEnd { alap: true, ..end() }));
        assert!(!admits("FS", 0, &LocalEnd { external_dates: true, ..end() }));
        assert!(!admits("FS", 0, &LocalEnd { task: false, ..end() }));
    }
}
