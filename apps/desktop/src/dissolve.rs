//! Edit > Dissolve (ACTIVITIES-018): remove the selected activity and reconnect its predecessors to its
//! successors. The lag choice is the user's Application preference (Edit > User Preferences). Standalone
//! the change runs through the same Review step as Delete; a shared project sends it through the
//! activity-network route, so SQLite and the server give the same result.
use crate::app::{App, View};
use sam_commands::Command;

impl App {
    pub(crate) fn dissolve_selected(&mut self) {
        if self.view != View::Activities {
            self.report(Err("Select an activity in the Activities window to dissolve it.".into()));
            return;
        }
        let ids = self.ordered_activity_selection();
        if ids.is_empty() {
            self.report(Err("Select an activity to dissolve.".into()));
            return;
        }
        if self.lan.active() && ids.len() > 1 {
            self.report(Err("Dissolve one activity at a time in a shared project. Nothing was changed.".into()));
            return;
        }
        let retain_lag = crate::rate_display::dissolve_retain_lag();
        // Every selected activity is one Dissolve: one Review Changes and one Undo step, all or none (edit_rules.rs
        // rule 2). Before, a reviewed first dissolve stopped the rest unseen and each one was its own Undo step.
        let done = ids.len();
        let commands = ids.into_iter().map(|id| Command::DissolveActivity { id, retain_lag }).collect();
        if let Err(error) = self.apply_all(commands) {
            self.report(Err(error));
            return;
        }
        self.select_activity(String::new());
        self.report(Ok(if done == 1 { "Dissolved 1 activity. Undo is available.".to_owned() } else { format!("Dissolved {done} activities. Undo is available.") }));
    }
}
