//! Primary Resource on an activity (RESOURCES-017, part 2): The standard Select Primary Resource window, opened by the
//! "..." beside the General tab's Primary Resource field. The dialog lists the resources already assigned
//! to the activity (hour assignments only), plus "None"; Apply sends one `set_primary_resource`
//! command, so a local Apply stages it for Review Changes and a shared project sends it to the
//! server's resource Preview (`App::apply` routes both). The Activities table column is the
//! layout column "Primary Resource" (domain `ActivityColumn::PrimaryResource`).
use crate::lang::{told, tr, trs};
use crate::{app::App, dialogs::Dialog};
use eframe::egui;
use sam_commands::Command;
use sam_domain::{
    assignments::ResourceAssignment, primary_resource, schedule::Activity, workspace::ProjectDocument,
};

pub const SCOPE: &str = "Choose from the resources assigned to this activity. Choosing another replaces the current primary resource; None clears it. Removing the assignment also removes the designation.";

/// One assigned resource the dialog offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub name: String,
}

#[derive(Debug)]
pub struct Draft {
    pub activity_id: String,
    /// The primary resource when the dialog opened.
    pub current: Option<String>,
    /// The selected primary resource; None is "None".
    pub selected: Option<String>,
    pub choices: Vec<Choice>,
}

impl Draft {
    /// The dialog's starting state, or the reason it cannot open.
    pub fn new(doc: &ProjectDocument, activity_id: &str) -> Result<Self, String> {
        sam_commands::require_resource_directory_edit(doc)?;
        let activity = doc
.input
.activities
.iter()
.find(|a| a.id == activity_id)
.ok_or("Select an existing activity")?;
        let current = primary_resource::primary_of(activity)?;
        let choices = choices_of(doc, activity);
        if choices.is_empty() {
            return Err("Assign a Labor or Nonlabor resource to this activity before choosing a primary resource".into());
        }
        Ok(Self { activity_id: activity_id.into(), selected: current.clone(), current, choices })
    }
    pub fn changed(&self) -> bool {
        self.selected != self.current
    }
    /// The command Apply sends; None while nothing changed.
    pub fn command(&self) -> Option<Command> {
        self.changed().then(|| Command::SetPrimaryResource {
            activity_id: self.activity_id.clone(),
            resource_id: self.selected.clone(),
        })
    }
}

/// The activity's hour-assigned resources, in assignment order, with directory names.
pub fn choices_of(doc: &ProjectDocument, a: &Activity) -> Vec<Choice> {
    a.resources
.iter()
.filter(|v| ResourceAssignment::recognized(v))
.filter_map(|v| ResourceAssignment::read(v).ok())
.map(|row| Choice {
            name: doc
.resource_directory
.iter()
.find(|r| r.id == row.resource_id)
.map_or_else(|| "Unknown resource".to_string(), |r| r.name.clone()),
            id: row.resource_id,
        })
.collect()
}

pub fn form(ui: &mut egui::Ui, d: &mut Draft) -> (Option<Command>, bool) {
    crate::theme::heading(ui, "Select Primary Resource");
    ui.label(trs(format!("Activity {}", d.activity_id)));
    crate::kit::rule(ui);
    ui.radio_value(&mut d.selected, None, tr("None"));
    for c in &d.choices {
        ui.radio_value(&mut d.selected, Some(c.id.clone()), format!("{}  {}", c.id, c.name));
    }
    crate::kit::rule(ui);
    ui.small(told(SCOPE));
    let (apply, cancel) = crate::dialogs::footer_why(ui, "Apply", (!d.changed()).then_some("Choose another resource to change it."));
    (if apply { d.command() } else { None }, cancel)
}

impl App {
    pub(crate) fn open_primary_resource(&mut self, activity_id: &str) {
        let draft = match self.session.as_ref() {
            Some(s) => Draft::new(s.document(), activity_id),
            None => Err("No open project".to_string()),
        };
        match draft {
            Ok(draft) => self.open_dialog(Dialog::PrimaryResource { draft: Box::new(draft) }),
            Err(error) => self.report(Err(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(current: Option<&str>, selected: Option<&str>) -> Draft {
        Draft {
            activity_id: "A".into(),
            current: current.map(Into::into),
            selected: selected.map(Into::into),
            choices: vec![Choice { id: "L".into(), name: "Lead".into() }],
        }
    }

    #[test]
    fn apply_sends_one_command_only_when_the_choice_changed() {
        assert!(draft(None, None).command().is_none());
        assert!(draft(Some("L"), Some("L")).command().is_none());
        match draft(None, Some("L")).command() {
            Some(Command::SetPrimaryResource { activity_id, resource_id }) => {
                assert_eq!((activity_id.as_str(), resource_id.as_deref()), ("A", Some("L")));
            }
            other => panic!("{other:?}"),
        }
        match draft(Some("L"), None).command() {
            Some(Command::SetPrimaryResource { resource_id, .. }) => assert!(resource_id.is_none()),
            other => panic!("{other:?}"),
        }
    }
}
