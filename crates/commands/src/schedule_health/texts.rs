//! The words of Schedule Health: what each check means and how to fix it, in the screens' own voice (plain, no jargon
//! beyond the check's name, no other product's name).

#[allow(dead_code)]
pub struct CheckWords {
    pub number: u32,
    pub id: &'static str,
    pub name: &'static str,
    pub means: &'static str,
    pub how_to_fix: &'static str,
}

pub const WORDS: [CheckWords; 14] = [
    CheckWords {
        number: 1, id: "logic", name: "Logic",
        means: "Every unfinished activity needs work before it and work after it. An activity with nothing before it starts whenever the dates say; one with nothing after it can slip without moving anything else.",
        how_to_fix: "Link each open activity to the work that must happen before it and the work that waits for it, finish to start. Only the first activity may have no predecessor and only the last no successor; everything else should have both.",
    },
    CheckWords {
        number: 2, id: "negative_lags", name: "Leads",
        means: "A lead (a negative lag) starts an activity before the work it follows has finished. Reviewers distrust leads because they hide overlap inside a link, where nobody can progress it.",
        how_to_fix: "Replace a lead with a start-to-start link, or split the earlier activity in two so the overlap is visible as work. Keep none unless the contract needs it; then mark it deliberate with the reason.",
    },
    CheckWords {
        number: 3, id: "lags", name: "Lags",
        means: "A lag holds time between two activities without saying what happens in it. Reviewers ask for the work or the wait to be an activity of its own, so it can be progressed and its delay seen.",
        how_to_fix: "Replace a lag that stands for work or a wait (curing, a delivery, an approval) with an activity of its own, linked finish to start. Remove lags that only hold dates. Short lags that keep start-to-start chains apart are usually accepted; leave those, or mark them deliberate with the reason.",
    },
    CheckWords {
        number: 4, id: "relationship_types", name: "Relationship types",
        means: "A finish-to-start link says plainly that the next work waits for the last. A schedule built from many start-to-start, finish-to-finish or start-to-finish links is hard to read and hides what really drives its dates.",
        how_to_fix: "Change a link to finish to start wherever the work really follows. Keep start-to-start and finish-to-finish for work that truly overlaps, and avoid start-to-finish links altogether.",
    },
    CheckWords {
        number: 5, id: "hard_constraints", name: "Hard constraints",
        means: "A hard constraint holds an activity to a date, or forbids it to go past one, whatever its logic says. Mandatory Start and Finish, Start On, Finish On, and either of these with On or Before all count.",
        how_to_fix: "Replace each with logic. Set the contract's finish as the project's Must Finish By, and use Start On or After for a date the work has to wait for. When a contract date must stay on an activity, mark it deliberate with the reason.",
    },
    CheckWords {
        number: 6, id: "large_float", name: "High float",
        means: "An activity with a great deal of float is not driving anything for a long time, or it is missing a successor. Reviewers read large float as unfinished logic.",
        how_to_fix: "Check that the activity has every successor it needs. If its logic is right the float is real: leave it, or mark it deliberate.",
    },
    CheckWords {
        number: 7, id: "negative_float", name: "Negative float",
        means: "Negative float means the schedule as it stands finishes after a date it must meet. It is the plainest sign the plan cannot be done as drawn.",
        how_to_fix: "Recover time on the activities with negative float (shorter durations, overlapping work, more resources), or agree and record a later date. Do not hide it by removing the constraint that shows it.",
    },
    CheckWords {
        number: 8, id: "large_durations", name: "High duration",
        means: "A long activity cannot be progressed in small steps, and a delay inside it goes unseen until it is over.",
        how_to_fix: "Split it into activities of about a month or less, each with its own start and finish, or mark it deliberate when the work really is continuous (a long hire, a monitoring period).",
    },
    CheckWords {
        number: 9, id: "invalid_progress", name: "Invalid dates",
        means: "Work that has not started cannot begin in the past, and work that has finished cannot finish in the future. Dates on the wrong side of the data date mean the progress was not brought up to date.",
        how_to_fix: "Bring the progress up to the data date: enter actual starts and finishes, move the remaining work to the data date or later, then schedule again.",
    },
    CheckWords {
        number: 10, id: "resource_cost", name: "Resources",
        means: "An activity with a duration but no resource or expense has no effort or cost behind it, so resource and cost reports leave it out.",
        how_to_fix: "Assign the resources or expenses that do the work. An activity that really carries none (a wait, an approval) can be left, or marked deliberate.",
    },
    CheckWords {
        number: 11, id: "late_activities", name: "Missed activities",
        means: "These activities now finish later than the baseline says they would. Reviewers use the count to see how much of the plan is slipping.",
        how_to_fix: "Recover the time (shorter durations, overlapping work, more resources) or agree a revised baseline with the owner. Do not change the baseline to hide the slip.",
    },
    CheckWords {
        number: 12, id: "critical_path_test", name: "Critical path test",
        means: "A delay on the longest path should move the project finish by the same amount. The test adds 600 working days to an activity on it, in a copy, and sees whether the finish follows.",
        how_to_fix: "Remove whatever stops the delay reaching the finish: a hard constraint, an open end, or a lagged or overlapping link on the path.",
    },
    CheckWords {
        number: 13, id: "critical_path_length_index", name: "Critical path length index",
        means: "How much float the longest path has against the finish target, as a share of the path's length. 1.00 is exactly on target; below 0.95 the project has to recover time it does not have.",
        how_to_fix: "Recover time on the longest path (shorter durations, overlapping work, more resources), or agree a new finish target and set it as the project's Must Finish By.",
    },
    CheckWords {
        number: 14, id: "bei", name: "Baseline execution index",
        means: "The activities finished, divided by the activities the baseline says should be finished by the data date. Below the target, the work is falling behind the plan.",
        how_to_fix: "Finish or progress the activities that are due, or recover the time behind them. Do not change the baseline to hide the slip.",
    },
];

/// The names of the checks as the table prints them, indexed by number minus one.
pub fn name(number: u32) -> &'static str {
    WORDS.get(number as usize - 1).map_or("", |w| w.name)
}

pub const NEEDS_BASELINE: &str = "needs a baseline";
/// A schedule nobody loaded with resources or costs is not failed for it (`standard`).
pub const NOT_LOADED: &str = "the schedule carries no resources or costs";
pub const NOT_SCHEDULED: &str = "the project has not been scheduled since it last changed";

/// The "needs a baseline" meaning of check 11 and 14 (the screens' words for check 11).
pub fn no_baseline_means(number: u32) -> &'static str {
    if number == 11 {
        "This check compares each activity's baseline finish with its forecast finish, and the project has no baseline yet, so it is not counted (neither a pass nor a fail). The baseline execution index (14) needs one too."
    } else {
        "This index compares the activities finished with those the baseline says are due by the data date, and the project has no baseline yet, so it is not counted (neither a pass nor a fail). Missed activities (11) needs one too."
    }
}

pub const NO_BASELINE_FIX: &str = "Assign the approved schedule as the project baseline (Project > Assign Baselines...), then choose Run Again.";
pub const NOT_SCHEDULED_FIX: &str = "Schedule the project (Tools > Schedule), then choose Run Again.";

/// "12-Jul-27" style days of a number of working days: whole numbers print whole, others to one or two places.
pub fn days(v: f64) -> String {
    if (v - v.round()).abs() < 0.005 {
        format!("{}", v.round() as i64)
    } else {
        let t = format!("{v:.2}");
        t.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

/// "58d", "-5d".
pub fn days_d(v: f64) -> String {
    format!("{}d", days(v))
}

pub fn relationship_word(kind: &str) -> &'static str {
    match kind {
        "FS" => "finish-to-start",
        "SS" => "start-to-start",
        "FF" => "finish-to-finish",
        "SF" => "start-to-finish",
        _ => "unknown type",
    }
}
