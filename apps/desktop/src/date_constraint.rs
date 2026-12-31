//! A Start or Finish typed on an activity that has not started.
//!
//! The standard rule, the 25.12 release help:
//! - "Enter activity start and finish dates" and "Change an activity's start and finish dates in the Gantt Chart":
//!   when a start or finish date is entered, a Confirmation dialog may offer a constraint, and Yes applies it; a start
//!   or finish entered without a Must Start On or Must Finish On constraint may be changed when the project is
//!   scheduled. The standard behaviour stores those two as Start On (CS_MSO, "must start on") and Finish On (CS_MEO, "must end on").
//! - "Activity dates": a not-started activity's Start is its planned start until the project is scheduled, then its
//!   remaining early start; its Finish the planned finish, then the remaining early finish.
//! - "Enter activity constraints": no constraint on a Level of Effort or WBS Summary activity.
//!
//! SAM keeps no planned dates (Schedule calculates them), so the typed date holds only through the constraint: Yes
//! applies Start On or Finish On on the typed date through Review Changes; No keeps nothing. The help does not name
//! the application setting that switches the Confirmation off, nor its exact words; SAM always asks.
use crate::lang::{told, tr};
use sam_commands::Command;

/// Which date was typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Start,
    Finish,
}

/// The Confirmation's question: the constraint the typed date would hold by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub activity: String,
    pub edge: Edge,
    pub date: String,
}

impl Prompt {
    /// A typed date, read as a date and time ("YYYY-MM-DD HH:MM", the date field's form).
    pub fn new(activity: &str, edge: Edge, date: &str) -> Result<Self, String> {
        let date = date.trim();
        chrono::NaiveDateTime::parse_from_str(date, "%Y-%m-%d %H:%M")
.map_err(|_| format!("\"{date}\" is not a date: choose one in the calendar, or type YYYY-MM-DD HH:MM."))?;
        Ok(Self { activity: activity.to_owned(), edge, date: date.to_owned() })
    }
    /// The constraint names for the typed date: Must Start On (Start On) or Must Finish On (Finish On).
    pub fn constraint(&self) -> &'static str {
        match self.edge {
            Edge::Start => "Start On",
            Edge::Finish => "Finish On",
        }
    }
    /// The command Yes sends: the Status tab's own primary constraint (an existing secondary constraint is kept
    /// when it still pairs with the new primary).
    pub fn command(&self) -> Command {
        let (id, date) = (self.activity.clone(), Some(self.date.clone()));
        match self.edge {
            Edge::Start => Command::StartOn { id, date },
            Edge::Finish => Command::FinishOn { id, date },
        }
    }
    pub fn question(&self) -> String {
        let what = match self.edge {
            Edge::Start => "start",
            Edge::Finish => "finish",
        };
        format!(
            "Activity {} has not started. Apply a {} constraint on {} so the {what} you entered holds when the project is scheduled?",
            self.activity, self.constraint(), self.date,
)
    }
    pub fn declined(&self) -> String {
        let what = match self.edge {
            Edge::Start => "start",
            Edge::Finish => "finish",
        };
        format!(
            "No constraint applied. SAM keeps no planned dates: Schedule (F9) calculates {}'s {what} from its relationships and calendar.",
            self.activity,
)
    }
}

/// The Confirmation body: the question and Yes / No. Returns `Some(true)` for Yes, `Some(false)` for No.
pub(crate) fn show(ui: &mut eframe::egui::Ui, prompt: &Prompt) -> Option<bool> {
    crate::theme::heading(ui, "Confirmation");
    ui.label(told(prompt.question()));
    ui.small(tr("Without a constraint, the date you entered may be changed when the project is scheduled."));
    ui.add_space(crate::layout::SP_SM);
    let mut answer = None;
    crate::kit::row(ui, |ui| {
        // Enter answers Yes, the question's default button as in the standard behaviour.
        if ui.add(crate::kit::cmd("Yes")).clicked() || crate::dialogs::enter_pressed(ui) {
            answer = Some(true);
        }
        if ui.add(crate::kit::cmd("No")).clicked() {
            answer = Some(false);
        }
    });
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_start_offers_start_on_and_a_typed_finish_offers_finish_on() {
        // The 25.12 release help: the dates hold only with a Must Start On or Must Finish On constraint (Start On, Finish On).
        let start = Prompt::new("A100", Edge::Start, " 2160-01-12 08:00 ").unwrap();
        assert_eq!(start.date, "2160-01-12 08:00");
        assert_eq!(start.constraint(), "Start On");
        assert!(matches!(start.command(), Command::StartOn { id, date } if id == "A100" && date.as_deref() == Some("2160-01-12 08:00")));
        assert!(start.question().contains("Start On constraint on 2160-01-12 08:00"), "{}", start.question());
        let finish = Prompt::new("A100", Edge::Finish, "2160-01-20 17:00").unwrap();
        assert_eq!(finish.constraint(), "Finish On");
        assert!(matches!(finish.command(), Command::FinishOn { id, date } if id == "A100" && date.as_deref() == Some("2160-01-20 17:00")));
        assert!(Prompt::new("A100", Edge::Start, "next week").is_err());
        assert!(Prompt::new("A100", Edge::Start, "2160-02-30 08:00").is_err());
    }
}
