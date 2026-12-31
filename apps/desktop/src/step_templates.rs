//! Step templates and weighted steps in the Steps tab (ACTIVITIES-013).
//! Every change is one `EditActivityDetails` command through `App::apply`, so a
//! local Apply opens Review Changes and a shared project previews it on the server.
//! The template draft lives in egui memory, not in `App`, so it is not an
//! unfinished-draft guard for Save or Undo.
//! list): the tab applies them and opens Enterprise > Activity Step Templates to change them. The template editor
//! below is a shared project's, whose server keeps the templates with the project.
use crate::lang::{told, tr, trs};
use crate::app::App;
use eframe::egui;
use sam_commands::Command;
use sam_domain::{
    activity_details::{self, Edit, Record, TemplateStep},
    workspace::ProjectDocument,
};

#[derive(Clone, Default)]
struct TemplateDraft {
    id: String,
    name: String,
    steps: String,
    /// UI-02 Activity Step Templates: true while an existing template is loaded for editing, so Save replaces it.
    editing: bool,
    /// The step line (1 is the first) that Shift up and Shift down move.
    shift: usize,
}

/// A template's steps as the form's text, one `Name | weight` line each (the inverse of `parse_template_steps`).
pub(crate) fn template_steps_text(steps: &[TemplateStep]) -> String {
    steps.iter().map(|s| format!("{} | {}", s.name, s.weight)).collect::<Vec<_>>().join("\n")
}

/// Move one step line (1 is the first) up or down among the non-empty lines (the standard Shift up and Shift down on the
/// template's steps); a first line cannot go up nor a last line down, and the text stays as it was then.
pub(crate) fn shift_step_line(text: &str, line: usize, up: bool) -> String {
    let mut lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let Some(from) = line.checked_sub(1).filter(|&i| i < lines.len()) else { return text.to_owned() };
    let to = if up { from.checked_sub(1) } else { Some(from + 1).filter(|&i| i < lines.len()) };
    let Some(to) = to else { return text.to_owned() };
    lines.swap(from, to);
    lines.join("
")
}

/// One template step per line, `Name | weight`; the weight defaults to 1 and
/// must be a positive whole number. Step IDs are S1, S2,... in line order.
pub(crate) fn parse_template_steps(text: &str) -> Result<Vec<TemplateStep>, String> {
    let mut steps = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (name, weight) = match line.rsplit_once('|') {
            Some((n, w)) => (
                n.trim(),
                w.trim().parse::<u32>().map_err(|_| format!("Weight must be a whole number: {line}"))?,
),
            None => (line, 1),
        };
        if weight == 0 {
            return Err(format!("Weight must be at least 1: {line}"));
        }
        steps.push(TemplateStep { id: format!("S{}", steps.len() + 1), name: name.to_owned(), weight, description: String::new() });
    }
    if steps.is_empty() {
        return Err("A template needs at least one step".into());
    }
    Ok(steps)
}

impl App {
    pub(crate) fn send_detail(&mut self, edit: Edit, done: &str) {
        let result = self.apply(Command::EditActivityDetails { edit }).map(|()| done.to_owned());
        self.report(result);
    }

    pub fn step_templates(&mut self, ui: &mut egui::Ui, doc: &ProjectDocument, activity_id: &str) {
        crate::kit::rule(ui);
        let records = match activity_details::editable(doc) {
            Ok(records) => records,
            Err(error) => {
                ui.colored_label(crate::theme::CRITICAL, told(error));
                return;
            }
        };
        // The standard Steps tab shows no weighted summary line or note; the weights are in the rows.
        // list), kept in Enterprise > Activity Step Templates; a shared project's server keeps its own with the project.
        let workspace = !self.lan.active();
        let key = egui::Id::NULL.with("step-template-draft");
        let mut draft = ui.data_mut(|d| d.get_temp::<TemplateDraft>(key)).unwrap_or_default();
        for r in &records {
            match r {
                Record::Step { activity_id: owner, id, name, weight, completed, percent_complete, description } if owner == activity_id => {
                    ui.push_id((owner, id), |ui| {
                        crate::kit::row(ui, |ui| {
                            let save = |percent_complete, completed| Edit::Save {
                                record: Record::Step { activity_id: owner.clone(), id: id.clone(), name: name.clone(), weight: *weight, completed, percent_complete, description: description.clone() },
                                replace: true,
                            };
                            let mut done = *completed;
                            if ui.checkbox(&mut done, trs(format!("{id} / {name} (weight {weight})"))).changed() {
                                self.send_detail(save(None, done), "Step updated");
                            }
                            let key = ui.scope_id().with("step-percent");
                            let saved = percent_complete.as_deref().unwrap_or(if done { "100" } else { "0" });
                            let mut percent = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_else(|| saved.to_owned());
                            let label = ui.label(tr("Step % Complete"));
                            ui.add(egui::TextEdit::singleline(&mut percent).desired_width(45.)).labelled_by(label.id);
                            if ui.add_enabled(percent != saved, crate::kit::cmd("Review progress")).clicked() {
                                let complete = sam_domain::costs::decimal(&percent).is_ok_and(|(amount, scale)| amount == 100 * 10_u128.pow(scale));
                                self.send_detail(save(Some(percent.clone()), complete), "Step progress reviewed");
                                if self.failure {
                                    ui.data_mut(|d| d.insert_temp(key, percent));
                                } else {
                                    ui.data_mut(|d| d.remove::<String>(key));
                                }
                            } else if percent != saved {
                                ui.data_mut(|d| d.insert_temp(key, percent));
                            } else {
                                ui.data_mut(|d| d.remove::<String>(key));
                            }
                            if ui.small_button(tr("Remove")).clicked() {
                                self.send_detail(Edit::RemoveStep { activity_id: owner.clone(), id: id.clone() }, "Step removed");
                            }
                        });
                    });
                }
                Record::Template { id, name, steps } if !workspace => {
                    crate::kit::row(ui, |ui| {
                        let list: Vec<_> = steps.iter().map(|s| format!("{} ({})", s.name, s.weight)).collect();
                        ui.label(trs(format!("Template {id} — {name} ({} steps): {}", steps.len(), list.join(", "))));
                        if ui.small_button(tr("Edit template")).clicked() {
                            draft = TemplateDraft { id: id.clone(), name: name.clone(), steps: template_steps_text(steps), editing: true, shift: 1 };
                        }
                        // The standard Copy: a new template from this one's name and steps, its ID still to be typed.
                        if ui.small_button(tr("Copy")).clicked() {
                            draft = TemplateDraft { id: String::new(), name: name.clone(), steps: template_steps_text(steps), editing: false, shift: 1 };
                        }
                        if ui.small_button(tr("Apply to this activity")).clicked() {
                            self.send_detail(Edit::ApplyTemplate { template_id: id.clone(), activity_id: activity_id.to_owned() }, "Template applied");
                        }
                        // The standard Activity Step Templates button is Delete.
                        if ui.small_button(tr("Delete")).clicked() {
                            self.send_detail(Edit::RemoveTemplate { id: id.clone() }, "Template removed; steps already applied stay");
                        }
                    });
                }
                _ => {}
            }
        }
        if workspace {
            self.workspace_step_templates(ui, doc, activity_id);
            return;
        }
        // An edited template that has since been removed (Undo, another edit) is no longer replaceable.
        if draft.editing && !records.iter().any(|r| matches!(r, Record::Template { id, .. } if *id == draft.id)) {
            draft = TemplateDraft::default();
        }
        // The standard Add: an empty form for a new template.
        if ui.add(crate::kit::cmd("Add")).clicked() {
            draft = TemplateDraft::default();
        }
        ui.label(if draft.editing { tr("Edit template (Save replaces it; steps already applied to activities stay as they are)") } else { tr("New template") });
        crate::kit::row(ui, |ui| {
            let l = ui.label(tr("Template ID"));
            let first = ui.add_enabled(!draft.editing, egui::TextEdit::singleline(&mut draft.id)).labelled_by(l.id);
            crate::kit::first_field(ui, &first);
            let l = ui.label(tr("Template name"));
            ui.text_edit_singleline(&mut draft.name).labelled_by(l.id);
        });
        let l = ui.label(tr("Steps, one per line as Name | weight"));
        ui.add(egui::TextEdit::multiline(&mut draft.steps).desired_rows(3)).labelled_by(l.id);
        crate::kit::row(ui, |ui| {
            // The standard Shift up and Shift down: move the numbered step line.
            let l = ui.label(tr("Step"));
            let mut line = draft.shift.max(1);
            ui.add(egui::DragValue::new(&mut line).range(1..=999)).labelled_by(l.id);
            draft.shift = line;
            if ui.add(crate::kit::cmd("Shift up")).clicked() {
                draft.steps = shift_step_line(&draft.steps, line, true);
                draft.shift = line.saturating_sub(1).max(1);
            }
            if ui.add(crate::kit::cmd("Shift down")).clicked() {
                let moved = shift_step_line(&draft.steps, line, false);
                if moved != draft.steps { draft.shift = line + 1; }
                draft.steps = moved;
            }
        });
        crate::kit::row(ui, |ui| {
            if ui.add(crate::kit::cmd("Save template")).clicked() {
                match parse_template_steps(&draft.steps) {
                    Ok(steps) => {
                        let record = Record::Template { id: draft.id.clone(), name: draft.name.clone(), steps };
                        self.send_detail(Edit::Save { record, replace: draft.editing }, "Template saved; Commit saves changes.");
                        if !self.failure {
                            draft = TemplateDraft::default();
                        }
                    }
                    Err(e) => self.report(Err(e)),
                }
            }
            if draft.editing && ui.add(crate::kit::cmd("Stop editing")).clicked() {
                draft = TemplateDraft::default();
            }
        });
        if ui.add_enabled(!draft.editing && !draft.id.is_empty() && !draft.name.is_empty(), crate::kit::cmd("Save this activity’s steps as template")).clicked() {
            self.send_detail(Edit::CaptureTemplate { activity_id: activity_id.to_owned(), id: draft.id.clone(), name: draft.name.clone() }, "Review the step template");
            if !self.failure { draft = TemplateDraft::default(); }
        }
        ui.data_mut(|d| d.insert_temp(key, draft));
    }

    /// The workspace's Activity Step Templates in a workspace project's Steps tab: each applies to this
    /// activity; Activity Step Templates... opens the standard window over the list, and Save this activity's steps as template
    /// opens it with a new template holding them, for Close and Confirm to keep.
    fn workspace_step_templates(&mut self, ui: &mut egui::Ui, doc: &ProjectDocument, activity_id: &str) {
        let listed = self.session.as_ref().map(|s| s.step_templates()).unwrap_or_default();
        for t in &listed {
            crate::kit::row(ui, |ui| {
                let list: Vec<_> = t.steps.iter().map(|s| format!("{} ({})", s.name, s.weight)).collect();
                ui.label(trs(format!("Template {} — {} ({} steps): {}", t.id, t.name, t.steps.len(), list.join(", "))));
                if ui.small_button(tr("Apply to this activity")).clicked() {
                    self.send_detail(Edit::ApplyTemplate { template_id: t.id.clone(), activity_id: activity_id.to_owned() }, "Template applied");
                }
            });
        }
        let (mut open, mut capture) = (false, false);
        crate::kit::row(ui, |ui| {
            open = ui.add(crate::kit::cmd("Activity Step Templates...")).clicked();
            capture = ui.add(crate::kit::cmd("Save this activity’s steps as template")).clicked();
        });
        if open {
            self.open_step_templates_with(None);
        }
        if capture {
            match sam_commands::step_templates::activity_steps(doc, activity_id) {
                Ok(steps) if !steps.is_empty() => {
                    let name = doc.activity_names.get(activity_id).cloned().unwrap_or_else(|| activity_id.to_owned());
                    self.open_step_templates_with(Some((name, steps)));
                }
                Ok(_) => self.report(Err("Choose an activity with steps to save as a template".into())),
                Err(e) => self.report(Err(e)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_template_steps, shift_step_line, template_steps_text};

    #[test]
    fn an_edited_template_reloads_its_steps_and_weights_unchanged() {
        let steps = parse_template_steps("Inspect | 3\nApprove").unwrap();
        let text = template_steps_text(&steps);
        assert_eq!(text, "Inspect | 3\nApprove | 1");
        let again = parse_template_steps(&text).unwrap();
        let pairs = |s: &[sam_domain::activity_details::TemplateStep]| s.iter().map(|t| (t.id.clone(), t.name.clone(), t.weight)).collect::<Vec<_>>();
        assert_eq!(pairs(&again), pairs(&steps));
    }

    #[test]
    fn lines_become_weighted_steps_with_default_weight_one() {
        let steps = parse_template_steps("Inspect | 3\n\n Approve ").unwrap();
        assert_eq!(steps.len(), 2);
        assert_eq!((steps[0].id.as_str(), steps[0].name.as_str(), steps[0].weight), ("S1", "Inspect", 3));
        assert_eq!((steps[1].id.as_str(), steps[1].name.as_str(), steps[1].weight), ("S2", "Approve", 1));
    }

    #[test]
    fn shift_moves_one_step_line_and_stops_at_the_ends() {
        assert_eq!(shift_step_line("A | 1
B | 2
C | 3", 2, true), "B | 2
A | 1
C | 3");
        assert_eq!(shift_step_line("A | 1
B | 2
C | 3", 2, false), "A | 1
C | 3
B | 2");
        assert_eq!(shift_step_line("A | 1
B | 2", 1, true), "A | 1
B | 2");
        assert_eq!(shift_step_line("A | 1
B | 2", 2, false), "A | 1
B | 2");
        assert_eq!(shift_step_line("A | 1", 5, true), "A | 1");
    }

    #[test]
    fn zero_fractional_and_empty_input_are_refused() {
        assert!(parse_template_steps("A | 0").is_err());
        assert!(parse_template_steps("A | 1.5").is_err());
        assert!(parse_template_steps("  \n ").is_err());
    }
}
