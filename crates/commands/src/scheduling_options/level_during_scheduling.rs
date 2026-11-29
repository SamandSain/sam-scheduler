//! Level resources during scheduling (planned owner: LEV-1, LEV-2, LEV-3).
//!
//! The command-level Schedule applies the option after its ordinary CPM pass,
//! using SAM's reviewed leveling placement.
use super::{Admits, Entry, Staged, rows};

pub(super) const ENTRY: Entry = Entry::new("level_during_scheduling", Admits::Bools(&[false, true]), &[rows::SINGLE_PROJECT])
.post_schedule(post_schedule);

fn post_schedule(staged: &Staged<'_>) -> Vec<String> {
    if staged.after.document.settings.level_during_scheduling
        && let Some(scenario) = &staged.after.accepted_leveling
    {
        let mut words = vec![crate::leveling::schedule_notice(scenario)];
        // The scenario is this project's alone: say so when its settings consider other projects.
        if scenario.proposal.closed_project_demand.is_empty() {
            words.extend(crate::leveling::schedule_other_projects_notice(&staged.after.document));
        }
        return words;
    }
    if staged.before.accepted_leveling.is_some() && staged.after.accepted_leveling.is_none() {
        vec!["Accepted leveling scenario removed; Undo restores it.".into()]
    } else {
        vec![]
    }
}
