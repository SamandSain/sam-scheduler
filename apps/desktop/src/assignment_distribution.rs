use crate::lang::{tr, trs};
use crate::{app::App, dialogs::Dialog};
use eframe::egui;
use sam_commands::Command;
use sam_domain::{
    assignments::ResourceAssignment,
    resource_details::{self, Record},
    resource_distribution::{AssignmentDistribution, Edit, ManualBucket, COMPAT_STANDARD_CURVES},
    schedule::Activity,
    workspace::ProjectDocument,
};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Curve,
    Manual,
}
#[derive(Debug)]
pub struct Draft {
    activity: String,
    resource: String,
    curves: BTreeMap<String, String>,
    curve: String,
    buckets: String,
    mode: Mode,
    replace: bool,
}

impl Draft {
    fn command(&self) -> Result<Command, String> {
        let activity_id = self.activity.clone();
        let resource_id = self.resource.clone();
        let replace = self.replace;
        let edit = match self.mode {
            Mode::Curve => Edit::SetCurve { activity_id, resource_id, curve_id: self.curve.clone(), replace },
            Mode::Manual => {
                let buckets = crate::resources::exact_rows(&self.buckets).map(|row| {
                    let [start, finish, planned, remaining] = row?;
                    Ok(ManualBucket {
                        start: start.into(), finish: finish.into(),
                        planned_units_hours: planned.into(), remaining_units_hours: remaining.into(),
                    })
                }).collect::<Result<Vec<_>, String>>()?;
                Edit::SetManual { activity_id, resource_id, buckets, replace }
            }
        };
        Ok(Command::EditResourceDistribution { edit })
    }
}

pub fn form(ui: &mut egui::Ui, draft: &mut Draft) -> (Option<Result<Command, String>>, bool) {
    crate::theme::heading(ui, "Assignment Distribution");
    ui.label(format!("{} / {}", draft.activity, draft.resource));
    if !draft.replace {
        crate::kit::row(ui, |ui| {
            ui.selectable_value(&mut draft.mode, Mode::Curve, tr("Curve"));
            ui.selectable_value(&mut draft.mode, Mode::Manual, tr("Manual"));
        });
    }
    match draft.mode {
        Mode::Curve => {
            let label = ui.label(tr("Curve"));
            egui::ComboBox::from_id_salt("assignment-curve")
.selected_text(draft.curves.get(&draft.curve).map(String::as_str).unwrap_or("Select curve"))
.show_ui(ui, |ui| {
                    for (id, name) in &draft.curves {
                        ui.selectable_value(&mut draft.curve, id.clone(), format!("{name} ({})", sam_domain::resource_distribution::curve_display_id(id)));
                    }
                }).response.labelled_by(label.id);
        }
        Mode::Manual => {
            let label = ui.label(tr("One working hour per row: start | finish | planned hours | remaining hours"));
            ui.small(tr("Enter dates as YYYY-MM-DD HH:MM. Bucket totals must match the saved assignment."));
            ui.add(egui::TextEdit::multiline(&mut draft.buckets).desired_rows(7).desired_width(crate::kit::within(ui, 520.))).labelled_by(label.id);
        }
    }
    crate::kit::row(ui, |ui| {
        let ready = draft.mode == Mode::Manual || !draft.curve.is_empty();
        let command = crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Apply"), |ui: &mut eframe::egui::Ui| ui.add_enabled(ready, crate::kit::cmd("Apply"))).clicked().then(|| draft.command());
        let cancel = crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
        (command, cancel)
    }).inner
}

impl App {
    pub(super) fn assignment_distribution_control(
        &mut self, ui: &mut egui::Ui, doc: &ProjectDocument, activity: &Activity, assignment: &ResourceAssignment,
) {
        let allowed = (self.can_edit_project())
            && doc.source_xer.is_none() && doc.original_source_xer.is_none()
            && sam_commands::require_assignment_edit(doc, &activity.id).is_ok();
        let held = &assignment.distribution;
        crate::kit::row(ui, |ui| {
            ui.label(match held {
                Some(AssignmentDistribution::Curve { curve_name, .. }) => trs(format!("Curve {curve_name}")),
                Some(AssignmentDistribution::Manual { buckets, .. }) => trs(format!("Manual distribution ({} working hours)", buckets.len())),
                None => "Distribution follows the standard allocation".into(),
            });
            if ui.add_enabled(allowed && activity.status == "not_started", crate::kit::cmd("Edit Distribution")).clicked() {
                let mut curves: BTreeMap<_, _> = COMPAT_STANDARD_CURVES.iter()
.map(|(id, name, _)| (id.to_string(), name.to_string())).collect();
                if let Ok(records) = resource_details::editable(doc) {
                    for record in records {
                        if let Record::Curve { id, name, .. } = record {
                            curves.insert(sam_domain::legacy_names::standard_curve_id(&id).into_owned(), name);
                        }
                    }
                }
                let mut draft = Draft {
                    activity: activity.id.clone(), resource: assignment.resource_id.clone(),
                    curves, curve: String::new(), buckets: String::new(),
                    mode: Mode::Curve, replace: held.is_some(),
                };
                match held {
                    Some(AssignmentDistribution::Curve { curve_id, curve_name, .. }) => {
                        let held_id = sam_domain::legacy_names::standard_curve_id(curve_id).into_owned();
                        draft.curve = held_id.clone();
                        draft.curves.entry(held_id).or_insert_with(|| curve_name.clone());
                    }
                    Some(AssignmentDistribution::Manual { buckets, .. }) => {
                        draft.mode = Mode::Manual;
                        draft.buckets = buckets.iter().map(|b| {
                            format!("{} | {} | {} | {}", b.start, b.finish, b.planned_units_hours, b.remaining_units_hours)
                        }).collect::<Vec<_>>().join("\n");
                    }
                    None => {}
                }
                self.open_dialog(Dialog::AssignmentDistribution { draft: Box::new(draft) });
            }
            if held.is_some() && ui.add_enabled(allowed, crate::kit::cmd("Clear Distribution")).clicked() {
                let command = Command::EditResourceDistribution {
                    edit: Edit::Clear { activity_id: activity.id.clone(), resource_id: assignment.resource_id.clone() },
                };
                let result = self.apply(command).map(|()| "Clear distribution ready to review.".into());
                self.report(result);
            }
        });
    }
}
