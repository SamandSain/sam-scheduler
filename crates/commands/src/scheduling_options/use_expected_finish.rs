//! Use Expected Finish Dates (EF-1, SCHEDULE-004).
//!
//! On the 22.12 release rules both values are calculated: with the option selected, a not completed
//! Task Dependent activity with an Expected Finish takes its remaining duration from the work
//! time between its early start and that date (0 once the date has passed), except a Not Started
//! As Late As Possible activity, which keeps its original duration
//! (`sam_engine::compat::expected_finish`); with it cleared the date is kept and not used (R14). Both
//! values are therefore admitted for a project moved to the rules. Sam's own bounded rules
//! calculate no Expected Finish, so the option stays at its standard (selected) value there and
//! `schedule_options::outside_standard` refuses a cleared box in words. Neither value is a
//! parity claim beyond the retained receipts named; the XER export
//! still writes the flag selected and refuses a project that clears it.
//!
//! Notice: after a Schedule on the rules the log says how many Expected Finish dates the
//! Schedule used, how many Not Started As Late As Possible activities kept their original
//! duration, and how many dates it left unused because the option is cleared.
use super::{Admits, Entry, Staged, rows};
use sam_engine::compat::{self, ExpectedFinishUsage};

pub(super) const ENTRY: Entry = Entry::new("use_expected_finish", Admits::Bools(&[false, true]), &[rows::SINGLE_PROJECT])
.post_schedule(post_schedule);

fn post_schedule(staged: &Staged<'_>) -> Vec<String> {
    let doc = &staged.after.document;
    if doc.settings.calculation_rules.as_deref() != Some(compat::RULES) {
        return vec![];
    }
    notices(compat::expected_finish_usage(&doc.settings, &doc.input.activities))
}

/// The log lines for one Schedule's use of Expected Finish dates.
pub(super) fn notices(u: ExpectedFinishUsage) -> Vec<String> {
    let mut lines = vec![];
    if u.used > 0 {
        lines.push(format!(
            "Expected Finish: {} {} took {} remaining duration from {} Expected Finish date.",
            u.used,
            if u.used == 1 { "activity" } else { "activities" },
            if u.used == 1 { "its" } else { "their" },
            if u.used == 1 { "its" } else { "their" },
));
    }
    if u.kept_original > 0 {
        lines.push(format!(
            "Expected Finish: {} Not Started As Late As Possible {} kept the original duration.",
            u.kept_original,
            if u.kept_original == 1 { "activity" } else { "activities" },
));
    }
    if u.ignored > 0 {
        lines.push(format!(
            "Expected Finish: {} {} not used because Use Expected Finish Dates is cleared.",
            u.ignored,
            if u.ignored == 1 { "date was" } else { "dates were" },
));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_values_are_admitted_on_the_compat_rules() {
        assert!(ENTRY.admits.allows(&serde_json::json!(true)));
        assert!(ENTRY.admits.allows(&serde_json::json!(false)));
        assert!(!ENTRY.admits.allows(&serde_json::json!("yes")));
    }

    #[test]
    fn notices_say_what_the_schedule_did() {
        assert!(notices(ExpectedFinishUsage::default()).is_empty());
        let on = notices(ExpectedFinishUsage { used: 2, kept_original: 1, ignored: 0 });
        assert_eq!(on.len(), 2);
        assert!(on[0].contains("2 activities took their remaining duration from their Expected Finish"));
        assert!(on[1].contains("1 Not Started As Late As Possible activity kept"));
        let off = notices(ExpectedFinishUsage { used: 0, kept_original: 0, ignored: 3 });
        assert_eq!(off, vec!["Expected Finish: 3 dates were not used because Use Expected Finish Dates is cleared."]);
    }
}
