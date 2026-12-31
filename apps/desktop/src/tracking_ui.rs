//! Tracking layouts dialog (CONTROLS-007, desktop): Tools > Tracking Layouts. A Tracking layout is a
//! saved layout (so it is kept, undone and committed like any other) whose Tracking settings choose
//! which rows of the stored summary (CONTROLS-011) to list and with which columns. The table is
//! read through `Session::tracking_report`; nothing here computes values. Standalone projects only:
//! the stored summary is local, and a shared project refuses the dialog.
//!
//! Saving a Tracking layout never changes which layout the Activities view uses: the previously
//! active layout is selected again after the save.
use crate::lang::{told, tr, trs};
use crate::{app::App, theme::*};
use eframe::egui;
use sam_commands::tracking::TrackingReport;
use sam_domain::{
    layouts::ActivityLayout,
    tracking_layout::{TrackingField, TrackingSettings, TrackingSort, TrackingSubject, MAX_WBS_DEPTH},
};

/// Rows beyond this many are not drawn.
pub const MAX_ROWS_SHOWN: usize = 500;

/// Why a Tracking layout is not saved in a company project: it is kept inside the project and the server takes no such change yet.
pub const COMPANY_SAVE: &str = "A Tracking layout is kept inside the project, and the company's server does not take that change yet. The Tracking window itself shows the stored summary as it is.";

pub const SCOPE: &str = "A Tracking layout lists the project, WBS or resource totals from the stored summary. Summarize the project first (Tools > Summarize > Open Projects); the table says when the stored summary is out of date.";

#[derive(Debug, Default)]
pub struct Draft {
    /// The saved Tracking layout shown.
    pub name: String,
    /// Edits to its Tracking settings, not yet saved.
    pub settings: TrackingSettings,
    pub new_name: String,
    pub confirm_delete: bool,
}

impl Draft {
    /// The layout `name`'s saved settings, or the default when it is gone.
    pub fn load(&mut self, session: &sam_commands::Session, name: &str) {
        self.name = name.to_owned();
        self.settings = session.state().activity_layouts.saved.get(name).map(|l| l.tracking.clone()).unwrap_or_default();
        self.confirm_delete = false;
    }
}

/// The text of one drawn row: the WBS level indents the ID.
pub fn id_text(id: &str, depth: u8) -> String {
    format!("{}{}", "    ".repeat(usize::from(depth.saturating_sub(1))), id)
}

/// Save `settings` into the saved layout `name` (created when `create`), keeping the active layout.
pub fn save(session: &mut sam_commands::Session, name: &str, settings: TrackingSettings, create: bool) -> Result<(), String> {
    let active = session.state().activity_layouts.active.clone();
    let mut layout = if create {
        ActivityLayout { version: 5, ..Default::default() }
    } else {
        session.state().activity_layouts.saved.get(name).cloned().ok_or("That layout no longer exists")?
    };
    layout.tracking = settings;
    layout.version = 5;
    session.save_activity_layout(name, layout, !create)?;
    session.select_activity_layout(active.as_deref())
}

impl App {
    pub fn tracking_body(&mut self, ui: &mut egui::Ui, d: &mut Draft) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Tracking Layouts");
        if self.session.is_none() {
            return (true, None);
        }
        ui.label(told(SCOPE));
        let names = self.session.as_ref().map(|s| s.tracking_layout_names()).unwrap_or_default();
        if d.name.is_empty() || !names.contains(&d.name) {
            match names.first() {
                Some(first) => {
                    let first = first.clone();
                    if let Some(s) = &self.session {
                        d.load(s, &first);
                    }
                }
                None => d.name.clear(),
            }
        }
        let mut outcome: Option<Result<String, String>> = None;
        let mut close = false;
        crate::kit::rule(ui);
        crate::kit::row(ui, |ui| {
            let caption = ui.label(tr("Tracking layout"));
            let mut picked: Option<String> = None;
            egui::ComboBox::from_id_salt("tracking-layout").selected_text(told(if d.name.is_empty() { "(none yet)".to_owned() } else { d.name.clone() })).show_ui(ui, |ui| {
                for n in &names {
                    if ui.selectable_label(*n == d.name, n.as_str()).clicked() {
                        picked = Some(n.clone());
                    }
                }
            }).response.labelled_by(caption.id);
            if let (Some(n), Some(s)) = (picked, &self.session) {
                d.load(s, &n);
            }
            ui.label(tr("New"));
            ui.add(egui::TextEdit::singleline(&mut d.new_name).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM)).hint_text(tr("layout name"))).accessible_name(tr("New layout name"));
            if ui.add_enabled(!d.new_name.trim().is_empty(), crate::kit::cmd("Create")).clicked() {
                let name = d.new_name.trim().to_owned();
                let settings = TrackingSettings { subject: Some(TrackingSubject::Wbs), ..Default::default() };
                let result = if self.lan.active() { Err(COMPANY_SAVE.to_owned()) } else { self.session.as_mut().ok_or_else(|| "No open project".to_owned()).and_then(|s| save(s, &name, settings, true)) };
                if result.is_ok() {
                    if let Some(s) = &self.session {
                        d.load(s, &name);
                    }
                    d.new_name.clear();
                    self.layout_preview = None;
                    self.refresh_layout();
                }
                outcome = Some(result.map(|()| "Tracking layout created . Commit to keep it.".into()));
            }
        });
        if d.name.is_empty() {
            ui.label(tr("No Tracking layout yet. Name one above and choose Create."));
        } else {
            self.tracking_editor(ui, d, &mut outcome);
            crate::kit::rule(ui);
            let report = self.session.as_ref().map(|s| s.tracking_report(&d.name));
            match report {
                Some(Ok(r)) => table(ui, &r),
                Some(Err(e)) => {
                    ui.colored_label(COPPER_TEXT, told(e));
                }
                None => {}
            }
        }
        crate::kit::rule(ui);
        if crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked() {
            close = true;
        }
        (close, outcome)
    }

    fn tracking_editor(&mut self, ui: &mut egui::Ui, d: &mut Draft, outcome: &mut Option<Result<String, String>>) {
        let s = &mut d.settings;
        crate::kit::row(ui, |ui| {
            let caption = ui.label(tr("Rows"));
            let mut subject = s.subject.unwrap_or(TrackingSubject::Wbs);
            egui::ComboBox::from_id_salt("tracking-subject").selected_text(told(subject.label())).show_ui(ui, |ui| {
                for k in TrackingSubject::ALL {
                    ui.selectable_value(&mut subject, k, told(k.label()));
                }
            }).response.labelled_by(caption.id);
            if Some(subject) != s.subject {
                s.subject = Some(subject);
                if subject != TrackingSubject::Wbs {
                    s.wbs_depth = None;
                }
                if subject == TrackingSubject::Resources {
                    s.fields.clear();
                    s.sort = None;
                }
            }
            if s.subject == Some(TrackingSubject::Wbs) {
                let mut limited = s.wbs_depth.is_some();
                ui.checkbox(&mut limited, tr("Down to level"));
                let mut depth = s.wbs_depth.unwrap_or(1);
                ui.add_enabled(limited, egui::DragValue::new(&mut depth).range(1..=MAX_WBS_DEPTH)).accessible_name(tr("Down to level"));
                s.wbs_depth = limited.then_some(depth);
            }
            ui.checkbox(&mut s.hide_finished, tr("Hide finished"));
            ui.checkbox(&mut s.period_columns, tr("Period columns"));
        });
        if s.subject != Some(TrackingSubject::Resources) {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Columns"));
                let shown = s.shown_fields();
                for f in TrackingField::ALL {
                    let mut on = shown.contains(&f);
                    if ui.checkbox(&mut on, told(f.label())).changed() {
                        let mut next = shown.clone();
                        if on {
                            next.push(f);
                        } else {
                            next.retain(|x| *x != f);
                        }
                        s.fields = next;
                        if s.sort.is_some_and(|k| !s.shown_fields().contains(&k.field)) {
                            s.sort = None;
                        }
                    }
                }
            });
            if s.subject == Some(TrackingSubject::Wbs) {
                crate::kit::row(ui, |ui| {
                    let caption = ui.label(tr("Sort by"));
                    let text = s.sort.map_or("Tree order", |k| k.field.label());
                    egui::ComboBox::from_id_salt("tracking-sort").selected_text(told(text)).show_ui(ui, |ui| {
                        if ui.selectable_label(s.sort.is_none(), tr("Tree order")).clicked() {
                            s.sort = None;
                        }
                        for f in s.shown_fields() {
                            if ui.selectable_label(s.sort.is_some_and(|k| k.field == f), told(f.label())).clicked() {
                                s.sort = Some(TrackingSort { field: f, descending: s.sort.is_some_and(|k| k.descending) });
                            }
                        }
                    }).response.labelled_by(caption.id);
                    if let Some(k) = &mut s.sort {
                        ui.checkbox(&mut k.descending, tr("Descending"));
                    }
                });
            }
        }
        crate::kit::row(ui, |ui| {
            if ui.add(crate::kit::cmd("Save changes")).clicked() {
                let settings = d.settings.clone();
                let name = d.name.clone();
                let result = if self.lan.active() { Err(COMPANY_SAVE.to_owned()) } else { self.session.as_mut().ok_or_else(|| "No open project".to_owned()).and_then(|s| save(s, &name, settings, false)) };
                if result.is_ok() {
                    self.layout_preview = None;
                    self.refresh_layout();
                }
                *outcome = Some(result.map(|()| "Tracking layout saved . Commit to keep it.".into()));
            }
            if d.confirm_delete {
                ui.colored_label(COPPER_TEXT, tr("Delete this layout?"));
                if ui.add(crate::kit::cmd("Yes, delete")).clicked() {
                    let name = d.name.clone();
                    let result = if self.lan.active() { Err(COMPANY_SAVE.to_owned()) } else { self.session.as_mut().ok_or_else(|| "No open project".to_owned()).and_then(|s| s.delete_activity_layout(&name)) };
                    if result.is_ok() {
                        d.name.clear();
                        self.layout_preview = None;
                        self.refresh_layout();
                    }
                    d.confirm_delete = false;
                    *outcome = Some(result.map(|()| "Tracking layout deleted . Commit to keep it.".into()));
                }
                if ui.add(crate::kit::cmd("Keep")).clicked() {
                    d.confirm_delete = false;
                }
            } else if ui.add(crate::kit::cmd("Delete")).clicked() {
                d.confirm_delete = true;
            }
        });
    }
}

fn table(ui: &mut egui::Ui, r: &TrackingReport) {
    ui.label(trs(format!("{} rows of {}, summary period {}, data date {}", r.rows.len(), r.subject.label(), r.period, r.data_date.as_deref().map_or_else(|| "none".into(), crate::rate_display::date))));
    if !r.current {
        ui.colored_label(COPPER_TEXT, tr("The stored summary is stale:"));
        for reason in &r.stale_reasons {
            ui.colored_label(COPPER_TEXT, format!("  {reason}"));
        }
    }
    for n in &r.notes {
        ui.label(n.as_str());
    }
    if r.rows.len() > MAX_ROWS_SHOWN {
        ui.colored_label(COPPER_TEXT, trs(format!("Showing the first {MAX_ROWS_SHOWN} of {} rows.", r.rows.len())));
    }
    egui::ScrollArea::both().id_salt("tracking-table").max_height(260.).show(ui, |ui| {
        crate::layout::table_grid("tracking-grid").striped(true).num_columns(r.columns.len() + 2).show(ui, |ui| {
            crate::theme::strong(ui, tr("ID"));
            crate::theme::strong(ui, tr("Name"));
            for c in &r.columns {
                crate::theme::strong(ui, c.as_str());
            }
            ui.end_row();
            for row in r.rows.iter().take(MAX_ROWS_SHOWN) {
                ui.label(id_text(&row.id, row.depth));
                ui.label(row.name.as_str());
                for (i, c) in row.cells.iter().enumerate() {
                    ui.label(shown_cell(r.columns.get(i).map_or("", String::as_str), c));
                }
                ui.end_row();
            }
        });
    });
}

/// One Tracking cell as the user reads it (fmtsweep): dates in the Dates format, durations and floats in the Duration
/// Format, labor and period hours in the Units Format; counts and percentages as the summary gives them. `column` is
/// the report's heading for the cell.
pub(crate) fn shown_cell(column: &str, cell: &str) -> String {
    use sam_domain::tracking_layout::TrackingField as F;
    if cell.is_empty() || cell == "n/a" {
        return cell.to_owned();
    }
    match F::ALL.into_iter().find(|f| f.label() == column) {
        Some(F::Start | F::Finish | F::ActualStart | F::ActualFinish) => crate::rate_display::date(cell),
        Some(F::LowestTotalFloat | F::PlannedDuration | F::RemainingDuration) => crate::rate_display::hours_text(cell, None),
        Some(F::LaborHours | F::NonlaborHours) => crate::rate_display::units(cell),
        Some(_) => cell.to_owned(),
        None if column == "Planned Hours" || column.ends_with(" (h)") => crate::rate_display::units(cell),
        None => cell.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wbs_level_indents_the_id() {
        assert_eq!(id_text("EAST", 1), "EAST");
        assert_eq!(id_text("EAST", 3), "        EAST");
    }
    #[test]
    fn default_draft_has_no_layout() {
        let d = Draft::default();
        assert!(d.name.is_empty() && d.settings.is_default());
    }
}
