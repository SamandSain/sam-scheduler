//! Delete with replacement and merge pickers: Select Replacement Calendar, Cost Account,
//! Funding Source and Role, Merge selected resource with its parent, and Replace selected role(s) with. From
//! The standard help, to be confirmed by the interface inventory; the labels are SAM's own. A picker lists every
//! reference that will move before its command is sent. The command still goes through Review Changes (standalone)
//! or the server's Preview and Commit (shared), so nothing is saved from here.
use crate::lang::{told, tr};
use eframe::egui;
use sam_commands::{Command, replacement::Plan};

/// A collapsible replacement picker. `candidates` are (ID, label) pairs, never the record itself. `plan` works out
/// what the chosen replacement would move; `command` builds the change from it. Returns the command once the
/// button is pressed with a valid plan.
pub fn picker(
    ui: &mut egui::Ui,
    salt: &str,
    heading: &str,
    button: &str,
    candidates: &[(String, String)],
    plan: impl Fn(&str) -> Result<Plan, String>,
    command: impl Fn(&str, &Plan) -> Command,
) -> Option<Command> {
    picker_with_preset(ui, salt, heading, button, candidates, None, plan, command)
}

/// A one-click choice beside the picker (UI-03 Link to Default Global Calendar): its button label, the record it
/// selects (None disables it) and why it is unavailable. It only selects; the plan and the command follow as usual.
pub struct Preset<'a> {
    pub label: &'a str,
    pub choice: Option<String>,
    pub unavailable: &'a str,
}

/// `picker` with an optional `Preset`.
#[allow(clippy::too_many_arguments)]
pub fn picker_with_preset(
    ui: &mut egui::Ui,
    salt: &str,
    heading: &str,
    button: &str,
    candidates: &[(String, String)],
    preset: Option<Preset<'_>>,
    plan: impl Fn(&str) -> Result<Plan, String>,
    command: impl Fn(&str, &Plan) -> Command,
) -> Option<Command> {
    let memory = ui.make_persistent_id(("replacement-choice", salt));
    let mut chosen: String = ui.data_mut(|d| d.get_temp::<String>(memory)).unwrap_or_default();
    if !candidates.iter().any(|(id, _)| *id == chosen) {
        chosen.clear();
    }
    let mut out = None;
    egui::CollapsingHeader::new(told(heading)).id_salt(("replacement", salt)).show(ui, |ui| {
        if candidates.is_empty() {
            ui.small(tr("There is no other record to take its place."));
            return;
        }
        if let Some(preset) = &preset {
            let available = preset.choice.as_ref().filter(|id| candidates.iter().any(|(c, _)| c == *id));
            if ui
.add_enabled(available.is_some(), crate::kit::cmd(preset.label))
.on_disabled_hover_text(preset.unavailable)
.clicked()
                && let Some(id) = available
            {
                chosen = id.clone();
            }
        }
        crate::kit::row(ui, |ui| {
            let label = ui.label(tr("Replacement"));
            egui::ComboBox::from_id_salt(("replacement-picker", salt))
.selected_text(told(if chosen.is_empty() { "Choose\u{2026}".to_string() } else { chosen.clone() }))
.width(280.)
.show_ui(ui, |ui| {
                    for (id, text) in candidates {
                        ui.selectable_value(&mut chosen, id.clone(), told(text));
                    }
                })
.response
.labelled_by(label.id);
        });
        if chosen.is_empty() {
            ui.small(tr("Choose the record that takes over every use."));
            return;
        }
        match plan(&chosen) {
            Err(error) => {
                ui.colored_label(crate::theme::CRITICAL, told(error));
            }
            Ok(p) => {
                plan_list(ui, salt, &p);
                if ui.button(button).clicked() {
                    out = Some(command(&chosen, &p));
                }
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(memory, chosen));
    out
}

/// Delete without a replacement (UI-03): lists what loses its reference or is deleted with the item, then a button that
/// returns the command. A refused plan shows the standard reason and offers nothing.
pub fn without_replacement(
    ui: &mut egui::Ui,
    salt: &str,
    heading: &str,
    button: &str,
    plan: Result<Plan, String>,
    command: impl Fn(&Plan) -> Command,
) -> Option<Command> {
    let mut out = None;
    egui::CollapsingHeader::new(told(heading)).id_salt(("without-replacement", salt)).show(ui, |ui| match &plan {
        Err(error) => {
            ui.colored_label(crate::theme::CRITICAL, told(error));
        }
        Ok(p) => {
            plan_list(ui, salt, p);
            if ui.button(button).clicked() {
                out = Some(command(p));
            }
        }
    });
    out
}

/// The references that move and the records deleted with the item, one line each.
pub fn plan_list(ui: &mut egui::Ui, salt: &str, plan: &Plan) {
    let lines = plan.lines();
    if lines.is_empty() {
        ui.small(tr("Nothing names it, so it is only deleted."));
    }
    egui::ScrollArea::vertical().id_salt(("replacement-plan", salt)).max_height(140.).show(ui, |ui| {
        for line in &lines {
            ui.small(told(line));
        }
    });
    ui.small(tr("Review Changes lists every value before anything is saved."));
}

/// "ID Name" choices for a picker, leaving out the record being replaced.
pub fn choices<'a>(rows: impl IntoIterator<Item = (&'a str, &'a str)>, except: &str) -> Vec<(String, String)> {
    rows.into_iter()
.filter(|(id, _)| *id != except)
.map(|(id, name)| (id.to_string(), if name.is_empty() || name == id { id.to_string() } else { format!("{id}  {name}") }))
.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_leave_out_the_record_and_name_the_rest() {
        let rows = [("A", "Alpha"), ("B", "B"), ("C", "")];
        assert_eq!(
            choices(rows, "A"),
            vec![("B".to_string(), "B".to_string()), ("C".to_string(), "C".to_string())]
);
        assert_eq!(choices([("A", "Alpha")], "Z")[0].1, "A  Alpha");
    }
}
