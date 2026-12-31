//! Tools > Update Progress, laid out as the 25.12 release's window (TfrmUpdateProgress; capture
//! "When using progress spotlight update progress for" with All highlighted activities (the standard default) and Selected
//! activities only, "When actuals are applied, calculate activity remaining durations:" with Based on activity duration
//! type and Always recalculate, and Apply, Cancel and Help in the button column.
//!
//! The command is SAM's Update Progress (sam_commands::update_progress), unchanged: All highlighted activities is every
//! activity due by the New Data Date (what Progress Spotlight highlights up to that date), Selected activities only the
//! activities selected in the Activities window. Apply stages it for Review Changes. The command always recalculates
//! Actuals.
use crate::lang::{told, tr};
use crate::app::App;
use crate::date_picker::{DateEdit, Kind};
use eframe::egui;
use sam_commands::{Command, apply_actuals::Plan};

/// The window's plan for the date and scope it was read at.
pub(crate) type Shown = Option<(String, bool, Result<Plan, String>)>;

/// The Current Data Date as expected: the date in the user's date format.
fn shown_date(stored: &str) -> String {
    crate::date_picker::shown(stored, Kind::Date, crate::rate_display::date_format().as_ref())
}

/// What Apply does with a plan: nothing to update (no due activity and the same Data Date), a refusal, or the command.
pub(crate) fn nothing_to_update(plan: &Plan) -> bool {
    plan.rows.is_empty() && plan.data_date_before == plan.data_date_after
}

impl App {
    pub(crate) fn update_progress_body(
        &mut self, ui: &mut egui::Ui, date: &mut String, selected_only: &mut bool, ids: &[String], shown: &mut Shown,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Update Progress");
        let Some(session) = self.session.as_ref() else { return (true, None) };
        let current = session.document().input.project.data_date.clone();
        if ids.is_empty() {
            *selected_only = false;
        }
        if shown.as_ref().is_none_or(|(for_date, for_scope, _)| for_date != date || for_scope != selected_only) {
            let scope = if *selected_only { Some(ids) } else { None };
            *shown = Some((date.clone(), *selected_only, sam_commands::update_progress::plan(session.state(), date.trim(), scope)));
        }
        let editable = self.can_edit_project();
        let (mut apply, mut cancel) = (false, false);
        crate::kit::beside(ui, |ui| {
            ui.vertical(|ui| {
                crate::kit::set_width(ui, 460.);
                crate::layout::group_frame(ui).show(ui, |ui| {
                    crate::kit::set_width(ui, 448.);
                    crate::layout::form_grid("update-progress-dates").num_columns(2).show(ui, |ui| {
                        let caption = ui.label(tr("Current Data Date"));
                        ui.label(shown_date(&current)).labelled_by(caption.id);
                        ui.end_row();
                        let caption = ui.label(tr("New Data Date"));
                        ui.add(DateEdit::new(date, Kind::DateTime).name("New Data Date").width(137.)).labelled_by(caption.id);
                        ui.end_row();
                    });
                    ui.add_space(crate::layout::SP_XS);
                    ui.label(tr("When using progress spotlight update progress for"));
                    ui.radio_value(selected_only, false, tr("All highlighted activities"));
                    ui.add_enabled_ui(!ids.is_empty(), |ui| {
                        ui.radio_value(selected_only, true, tr("Selected activities only"));
                    });
                });
                crate::layout::group_frame(ui).show(ui, |ui| {
                    crate::kit::set_width(ui, 448.);
                    ui.label(tr("When actuals are applied, calculate activity remaining durations:"));
                    // Both choices are live, as the standard. On a clean four-duration-type test the 25.12 release gave the same remaining
                    // durations, units and actuals for "Based on activity duration type" as for "Always recalculate"
                    //, so the choice is kept and calculates alike (r8 look).
                    let choice = egui::Id::new("update-progress-recalculate");
                    let mut always = ui.data(|d| d.get_temp::<bool>(choice)).unwrap_or(true);
                    ui.radio_value(&mut always, false, tr("Based on activity duration type"));
                    ui.radio_value(&mut always, true, tr("Always recalculate"));
                    ui.data_mut(|d| d.insert_temp(choice, always));
                });
                if let Some((_, _, Err(why))) = shown.as_ref() {
                    ui.colored_label(crate::theme::CRITICAL, told(why.as_str()));
                }
            });
            ui.vertical(|ui| {
                let size = egui::vec2(108., 25.);
                apply = crate::dialogs::side_button(ui, editable, crate::theme::main_button("Apply", editable).min_size(size)).clicked();
                cancel = crate::dialogs::side_button(ui, true, crate::kit::cmd("Cancel").min_size(size)).clicked();
                crate::dialog_help::column_button(ui, "dlg-progress", size);
            });
        });
        crate::dialog_help::topic_text(ui, "dlg-progress");
        apply |= editable && crate::dialogs::enter_pressed(ui);
        if !apply {
            return (cancel, None);
        }
        match shown.as_ref().map(|(_, _, plan)| plan) {
            Some(Err(why)) => (false, Some(Err(why.clone()))),
            Some(Ok(plan)) if nothing_to_update(plan) => {
                (true, Some(Ok("No activity is due by the New Data Date and the Data Date is the same: nothing to update.".into())))
            }
            _ => {
                let activity_ids = if *selected_only { Some(ids.to_vec()) } else { None };
                let result = self.apply(Command::UpdateProgress { data_date: date.trim().into(), activity_ids })
.map(|()| "Update Progress is ready to review".into());
                (false, Some(result))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_with_no_due_activity_and_the_same_data_date_updates_nothing() {
        let plan = Plan {
            data_date_before: "2027-04-12 08:00".into(),
            data_date_after: "2027-04-12 08:00".into(),
            rows: vec![],
            skipped: vec![],
            derived: vec![],
            unchanged: 3,
            not_selected: 0,
        };
        assert!(nothing_to_update(&plan));
        let moved = Plan { data_date_after: "2027-04-19 08:00".into(), ..plan };
        assert!(!nothing_to_update(&moved), "a later New Data Date is an update even with no due activity");
    }
}
