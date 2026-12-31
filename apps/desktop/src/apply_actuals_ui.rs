//! Tools > Apply Actuals, laid out as the 25.12 release's window: the
//! "Project(s) to be updated:" grid (Project ID, Project Name, Current Data Date, New Data Date, Project Planned
//! Start) with one row per open project, "A new data date is used when actuals are applied." with its two choices and
//! the New Data Date box (live only for the same date), "When actuals are applied, calculate activity remaining
//! durations:" with its two choices, and Apply, Cancel and Help in the button column. Apply stages the command for
//! each open project at its own date (the open project through Review Changes, as before); the calculation is the
//! apply-actuals command's, unchanged.
use crate::lang::{told, tr};
use crate::app::App;
use crate::grid_role::GridRole;
use eframe::egui;
use sam_commands::{Command, apply_actuals::Plan};
use std::collections::BTreeMap;

/// What the window keeps between frames besides the open project's plan (`Dialog::ApplyActuals { date, shown }`).
#[derive(Debug)]
pub(crate) struct Draft {
    /// "The same new data date is used for all projects" (the standard behaviour opens on "Each project uses its own new data date").
    pub same: bool,
    /// Each open project's New Data Date (its grid cell), starting at its Current Data Date as the standard does.
    pub dates: BTreeMap<String, String>,
    /// "Always recalculate".
    pub always: bool,
    /// The grid's current row.
    pub chosen: Option<String>,
}

impl Draft {
    pub(crate) fn new() -> Self {
        Self { same: false, dates: BTreeMap::new(), always: true, chosen: None }
    }

    /// The New Data Date a project is updated to: the shared date, or its own cell.
    fn date_for(&self, shared: &str, project: &str, current: &str) -> String {
        if self.same { shared.to_owned() } else { self.dates.get(project).cloned().unwrap_or_else(|| current.to_owned()) }
    }
}

/// One grid row: an open project and its plan at its New Data Date.
struct Row {
    id: String,
    name: String,
    current: String,
    planned_start: String,
    plan: Result<Plan, String>,
}

fn shown(stored: &str) -> String {
    crate::date_picker::shown(stored, crate::date_picker::Kind::Date, crate::rate_display::date_format().as_ref())
}

/// Something to apply: a change to an activity or to the Data Date.
fn changes(plan: &Plan) -> bool {
    !plan.rows.is_empty() || plan.data_date_before != plan.data_date_after
}

impl App {
    pub(crate) fn apply_actuals_body(
        &mut self, ui: &mut egui::Ui, date: &mut String, shown_plan: &mut Option<(String, Result<Plan, String>)>, draft: &mut Draft,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Apply Actuals");
        let Some(session) = self.session.as_ref() else { return (true, None) };
        let open = session.document().input.project.clone();
        let open_name = session.document().name.clone();
        // lists every open project; a shared project is the only one open in its window.
        let others: Vec<String> = if self.lan.active() { vec![] } else { self.open_projects.other.keys().cloned().collect() };
        for (id, current) in std::iter::once((open.id.clone(), open.data_date.clone()))
.chain(others.iter().filter_map(|id| self.open_projects.other.get(id).map(|s| (id.clone(), s.document().input.project.data_date.clone()))))
        {
            draft.dates.entry(id).or_insert(current);
        }
        let effective = draft.date_for(date, &open.id, &open.data_date);
        if shown_plan.as_ref().is_none_or(|(for_date, _)| *for_date != effective) {
            *shown_plan = Some((effective.clone(), sam_commands::apply_actuals::plan(session.state(), effective.trim())));
        }
        let mut rows = vec![Row {
            id: open.id.clone(), name: open_name, current: open.data_date.clone(), planned_start: open.planned_start.clone(),
            plan: shown_plan.as_ref().map_or_else(|| Err(String::new()), |(_, plan)| plan.clone()),
        }];
        for id in &others {
            let Some(s) = self.open_projects.other.get(id) else { continue };
            let p = &s.document().input.project;
            let at = draft.date_for(date, id, &p.data_date);
            rows.push(Row {
                id: id.clone(), name: s.document().name.clone(), current: p.data_date.clone(), planned_start: p.planned_start.clone(),
                plan: sam_commands::apply_actuals::plan(s.state(), at.trim()),
            });
        }
        if draft.chosen.as_ref().is_none_or(|c| !rows.iter().any(|r| &r.id == c)) {
            draft.chosen = Some(open.id.clone());
        }
        let refused: Vec<String> = rows.iter().filter_map(|r| r.plan.as_ref().err().filter(|e| !e.is_empty()).map(|e| {
            if rows.len() > 1 { format!("{}: {e}", r.id) } else { e.clone() }
        })).collect();
        // The standard behaviour keeps Apply live (capplan C07 c07-apply-actuals); Apply then says why nothing can be applied.
        let can_apply = self.can_edit_project();

        let (mut apply, mut cancel) = (false, false);
        crate::kit::beside(ui, |ui| {
            ui.vertical(|ui| {
                crate::kit::set_width(ui, 480.);
                crate::layout::group_frame(ui).show(ui, |ui| {
                    crate::kit::set_width(ui, 468.);
                    ui.label(tr("Project(s) to be updated:"));
                    egui::ScrollArea::both().id_salt("apply-actuals-projects").max_height(170.).show(ui, |ui| {
                        let _rows = crate::kit::ListRows::begin(ui);
                        crate::kit::with_heading_band(ui, |ui| crate::layout::table_grid("apply-actuals-projects-grid").num_columns(5).striped(true).show(ui, |ui| {
                            for head in ["Project ID", "Project Name", "Current Data Date", "New Data Date", "Project Planned Start"] {
                                crate::theme::strong(ui, head);
                            }
                            ui.end_row();
                            for row in &rows {
                                let on = draft.chosen.as_deref() == Some(row.id.as_str());
                                if crate::file_grid::cell(ui, on, &row.id).clicked() {
                                    draft.chosen = Some(row.id.clone());
                                }
                                ui.add(egui::Label::new(&row.name).truncate());
                                ui.label(shown(&row.current));
                                if draft.same {
                                    ui.label(shown(date));
                                } else if let Some(cell) = draft.dates.get_mut(&row.id) {
                                    ui.add(crate::date_picker::DateEdit::new(cell, crate::date_picker::Kind::DateTime)
.name(format!("New Data Date {}", row.id)).width(104.));
                                }
                                ui.label(shown(&row.planned_start));
                                ui.end_row();
                            }
                        })).as_grid(ui, "Project(s) to be updated");
                    });
                });
                crate::layout::group_frame(ui).show(ui, |ui| {
                    crate::kit::set_width(ui, 468.);
                    ui.label(tr("A new data date is used when actuals are applied."));
                    ui.radio_value(&mut draft.same, false, tr("Each project uses its own new data date"));
                    ui.radio_value(&mut draft.same, true, tr("The same new data date is used for all projects"));
                    crate::kit::row(ui, |ui| {
                        ui.add_space(crate::layout::SP_XL);
                        // With "Each project uses its own new data date" The standard date pane stays enabled while its text and
                        // "..." are greyed (C07 c07-apply-actuals: TCCalendarDBEdit enabled, its TCDBEdit and TBitBtn
                        // not): the shared read-only date box, text greyed as the standard.
                        let caption = ui.add_enabled(draft.same, egui::Label::new(tr("New Data Date")));
                        let mut edit = crate::date_picker::DateEdit::new(date, crate::date_picker::Kind::DateTime).name("New Data Date").width(130.)
.read_only(!draft.same);
                        if !draft.same {
                            edit = edit.text_color(ui.visuals().weak_text_color());
                        }
                        ui.add(edit).labelled_by(caption.id);
                    });
                });
                crate::layout::group_frame(ui).show(ui, |ui| {
                    crate::kit::set_width(ui, 468.);
                    ui.label(tr("When actuals are applied, calculate activity remaining durations:"));
                    // Both choices are live. The 25.12 release gave the same results for "Based on activity duration type" as for
                    // "Always recalculate" on a clean four-duration-type test, so the command
                    // recalculates alike for either (r8 look).
                    ui.radio_value(&mut draft.always, false, tr("Based on activity duration type"));
                    ui.radio_value(&mut draft.always, true, tr("Always recalculate"));
                });
                for why in &refused {
                    ui.colored_label(crate::theme::CRITICAL, told(why));
                }
            });
            ui.vertical(|ui| {
                let size = egui::vec2(108., 25.);
                apply = crate::dialogs::side_button(ui, can_apply, crate::kit::cmd("Apply").min_size(size)).clicked();
                cancel = crate::dialogs::side_button(ui, true, crate::kit::cmd("Cancel").min_size(size)).clicked();
                crate::dialog_help::column_button(ui, "dlg-progress", size);
            });
        });
        crate::dialog_help::topic_text(ui, "dlg-progress");
        apply |= can_apply && crate::dialogs::enter_pressed(ui);
        if !apply {
            return (cancel, None);
        }
        if !refused.is_empty() {
            return (false, Some(Err(refused.join(" "))));
        }
        if !rows.iter().any(|r| r.plan.as_ref().is_ok_and(changes)) {
            return (false, Some(Ok("Nothing to apply: no activity needs actuals at the new data date.".into())));
        }
        // The open project first, through Review Changes (shared: the server's reviewed route); then each other open
        // project at its own New Data Date, staged in its session as before (Commit saves every open project).
        let open_plan = rows[0].plan.as_ref().is_ok_and(changes);
        let mut result = if open_plan {
            self.apply(Command::ApplyActuals { data_date: effective.trim().into() }).map(|()| vec![open.id.clone()])
        } else {
            Ok(vec![])
        };
        for row in rows.iter().skip(1) {
            let Ok(done) = &mut result else { break };
            if !row.plan.as_ref().is_ok_and(changes) { continue }
            let at = draft.date_for(date, &row.id, &row.current);
            let Some(s) = self.open_projects.other.get_mut(&row.id) else { continue };
            match s.execute(Command::ApplyActuals { data_date: at.trim().into() }) {
                Ok(()) => done.push(row.id.clone()),
                Err(e) => result = Err(format!("Project {}: {e}. The projects before it were changed; Undo or Discard them.", row.id)),
            }
        }
        (false, Some(result.map(|done| format!("Apply Actuals done for {}. Commit saves every open project.", if done.is_empty() { "no project".into() } else { done.join(", ") }))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_project_keeps_its_own_new_data_date_until_the_same_date_is_chosen() {
        let mut draft = Draft::new();
        assert!(!draft.same && draft.always, "The standard behaviour opens on its own date per project and Always recalculate");
        draft.dates.insert("A".into(), "2027-04-19 08:00".into());
        assert_eq!(draft.date_for("2027-05-03 08:00", "A", "2027-04-12 08:00"), "2027-04-19 08:00");
        assert_eq!(draft.date_for("2027-05-03 08:00", "B", "2027-04-12 08:00"), "2027-04-12 08:00", "a project with no cell keeps its Current Data Date");
        draft.same = true;
        assert_eq!(draft.date_for("2027-05-03 08:00", "A", "2027-04-12 08:00"), "2027-05-03 08:00");
    }
}
