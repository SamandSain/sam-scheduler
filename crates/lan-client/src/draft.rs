//! Reconnect rules for a shared desktop draft (ADMINISTRATION-010-SAM-RECOVERY, shared half).
//! SAM's own behaviour. The desktop keeps its one pending Original Duration edit in a draft file
//! (see sam-storage drafts). After a restart or a lost connection it opens the shared project
//! again and asks `plan_reconnect` what the saved edit may do against what the server holds now.
//! Nothing here sends anything: the answer only says whether the edit is staged again for the
//! user's own Schedule and Commit.
use sam_domain::schedule::Hours;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reconnect {
    /// The head is still the revision the edit was staged on: stage it again as it was.
    Reapply,
    /// The head moved, but the activity still has the duration the edit started from, so the edit
    /// does not overwrite anyone else's change to it: stage it onto the new head.
    ReapplyOnto { head: i64 },
    /// The head moved and the activity already has the edited duration: nothing is left to stage.
    AlreadyApplied { head: i64 },
    /// The activity was removed or its duration changed since the edit started. The saved edit is
    /// not applied, so it cannot overwrite that change.
    Conflict { head: i64, now: Option<Hours> },
}

/// `current` is the activity's Original Duration in the project as the server holds it now.
pub fn plan_reconnect(saved_base: i64, original: Hours, edited: Hours, head: i64, current: Option<Hours>) -> Reconnect {
    match current {
        None => Reconnect::Conflict { head, now: None },
        Some(now) if head != saved_base && now == edited => Reconnect::AlreadyApplied { head },
        Some(now) if now == original => {
            if head == saved_base { Reconnect::Reapply } else { Reconnect::ReapplyOnto { head } }
        }
        Some(now) => Reconnect::Conflict { head, now: Some(now) },
    }
}

/// The plain sentence the desktop shows for an answer. It says what was and was not staged.
pub fn sentence(plan: &Reconnect, activity: &str, original: Hours, edited: Hours, saved_base: i64) -> String {
    match plan {
        Reconnect::Reapply => format!(
            "Recovered your unsent edit of {activity}: Original Duration {original} to {edited} hours, staged again on revision {saved_base}. Press F9 to preview it, then F10 to commit."
),
        Reconnect::ReapplyOnto { head } => format!(
            "The shared project moved from revision {saved_base} to {head}, but {activity} still has {original} hours. Your unsent edit to {edited} hours is staged again on revision {head}. Press F9 to preview it, then F10 to commit."
),
        Reconnect::AlreadyApplied { head } => format!(
            "Revision {head} already has {activity} at {edited} hours, so your unsent edit needs nothing more. Nothing is staged."
),
        Reconnect::Conflict { head, now: Some(now) } => format!(
            "Your unsent edit of {activity} ({original} to {edited} hours, made on revision {saved_base}) was not applied: revision {head} has {activity} at {now} hours. Make the edit again if you still want it."
),
        Reconnect::Conflict { head, now: None } => format!(
            "Your unsent edit of {activity} (made on revision {saved_base}) was not applied: revision {head} no longer has that activity."
),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EIGHT: Hours = Hours::from_whole(8);
    const TEN: Hours = Hours::from_whole(10);
    const TWELVE: Hours = Hours::from_whole(12);

    #[test]
    fn same_head_with_the_original_duration_stages_again() {
        assert_eq!(plan_reconnect(5, EIGHT, TEN, 5, Some(EIGHT)), Reconnect::Reapply);
    }

    #[test]
    fn moved_head_with_the_original_duration_stages_onto_the_new_head() {
        assert_eq!(plan_reconnect(5, EIGHT, TEN, 7, Some(EIGHT)), Reconnect::ReapplyOnto { head: 7 });
    }

    #[test]
    fn someone_elses_change_to_the_activity_is_never_overwritten() {
        assert_eq!(plan_reconnect(5, EIGHT, TEN, 7, Some(TWELVE)), Reconnect::Conflict { head: 7, now: Some(TWELVE) });
        assert_eq!(plan_reconnect(5, EIGHT, TEN, 5, Some(TWELVE)), Reconnect::Conflict { head: 5, now: Some(TWELVE) });
        assert_eq!(plan_reconnect(5, EIGHT, TEN, 7, None), Reconnect::Conflict { head: 7, now: None });
    }

    #[test]
    fn a_matching_edit_already_saved_by_someone_else_needs_nothing() {
        assert_eq!(plan_reconnect(5, EIGHT, TEN, 7, Some(TEN)), Reconnect::AlreadyApplied { head: 7 });
    }

    #[test]
    fn sentences_name_what_was_staged() {
        let text = sentence(&Reconnect::ReapplyOnto { head: 7 }, "A100", EIGHT, TEN, 5);
        assert!(text.contains("revision 5 to 7") && text.contains("staged again on revision 7"), "{text}");
        let text = sentence(&Reconnect::Conflict { head: 7, now: Some(TWELVE) }, "A100", EIGHT, TEN, 5);
        assert!(text.contains("was not applied") && text.contains("12"), "{text}");
    }
}
