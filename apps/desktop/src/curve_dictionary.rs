//! Resource Curves dialog (Resources > Units & Prices > Resource Curves...): the project's curve dictionary
//! (21 density weights per curve), its percent-per-5% profile, and a read-only preview of a curve spread over
//! one assignment into the INTERFACE-012 timescale buckets (day, week, month, quarter, year). The preview
//! saves nothing; attaching a curve to an assignment stays on the dedicated distribution routes.
//! Saving or removing a curve is one `edit_resource_details` command shown in Review Changes with
//! distribution authority (`sam_commands` desktop review), so Undo/Redo and Commit apply as for any edit.
use crate::lang::{told, tr, trs, word};
use crate::grid_role::CellWidth;
use crate::{app::App, dialogs::Dialog, rate_display::exact, theme::*};
use eframe::egui;
use crate::grid_role::GridRole;
use sam_commands::Command;
use sam_domain::{
    resource_details::{self, Edit, Record},
    resource_distribution::{CurvePreview, CurveRequest},
    usage_grid::Timescale,
};

pub const SCOPE: &str = "Curve dictionary of this project: 21 point weights (0-1,000,000, positive total) spread (CAP-CURVES): point 0 on the first working day, points 1-20 each over a successive 5% of the working duration, exact. A source curve is entered as its 21 percentages. Preview is read-only and shows exact hours.";
const POINTS: usize = 21;

pub fn save_command(id: &str, name: &str, weights: Vec<u32>, replace: bool) -> Command {
    Command::EditResourceDetails {
        edit: Edit::Save { record: Record::Curve { id: id.trim().to_string(), name: name.trim().to_string(), weights }, replace },
    }
}
pub fn remove_command(id: &str) -> Command {
    Command::EditResourceDetails { edit: Edit::Remove { key: format!("curve:{id}") } }
}
/// The 21 typed weights as whole numbers; a blank or non-numeric box is named in the refusal.
pub fn parse_weights(text: &[String]) -> Result<Vec<u32>, String> {
    if text.len() != POINTS {
        return Err("A curve needs exactly 21 weights.".into());
    }
    text.iter()
.enumerate()
.map(|(i, t)| {
            t.trim().parse::<u32>().map_err(|_| format!("Weight at {}% must be a whole number from 0 to 1000000.", i * 5))
        })
.collect()
}

#[derive(Debug)]
pub struct Draft {
    pub id: String,
    pub name: String,
    pub weights: Vec<String>,
    pub replace: bool,
    original: (String, String, Vec<String>),
    pub discard: bool,
}
impl Draft {
    pub fn new(row: Option<(&str, &str, &[u32])>) -> Self {
        let (id, name, weights) = row.map_or_else(
            || (String::new(), String::new(), vec!["1".to_string(); POINTS]),
            |(i, n, w)| (i.to_string(), n.to_string(), w.iter().map(u32::to_string).collect()),
);
        Self { original: (id.clone(), name.clone(), weights.clone()), id, name, weights, replace: row.is_some(), discard: false }
    }
    pub fn changed(&self) -> bool {
        (&self.id, &self.name, &self.weights) != (&self.original.0, &self.original.1, &self.original.2)
    }
    pub fn command(&self) -> Result<Command, String> {
        Ok(save_command(&self.id, &self.name, parse_weights(&self.weights)?, self.replace))
    }
}

#[derive(Debug)]
pub struct Preview {
    pub activity_id: String,
    pub resource_id: String,
    pub curve_id: String,
    pub scale: Timescale,
    /// Document hash the result was made against; a different hash hides the stale numbers.
    pub result: Option<(String, Result<CurvePreview, String>)>,
}
impl Default for Preview {
    fn default() -> Self {
        Self { activity_id: String::new(), resource_id: String::new(), curve_id: String::new(), scale: Timescale::Week, result: None }
    }
}

#[derive(Debug, Default)]
pub struct Manager {
    pub draft: Option<Draft>,
    pub remove: Option<String>,
    pub selected: Option<String>,
    pub preview: Preview,
}
impl Manager {
    pub fn request_close(&mut self) -> bool {
        if let Some(d) = &mut self.draft
            && d.changed()
        {
            d.discard = true;
            return false;
        }
        true
    }
}

/// Every Labor/Nonlabor-style assignment as (activity id, resource id); eligibility is checked by the preview.
fn assignments(doc: &sam_domain::workspace::ProjectDocument) -> Vec<(String, String)> {
    doc.input
.activities
.iter()
.flat_map(|a| a.resources.iter().filter_map(|r| r["resource_id"].as_str().map(|id| (a.id.clone(), id.to_string()))))
.collect()
}
fn document_hash(doc: &sam_domain::workspace::ProjectDocument) -> String {
    serde_json::to_vec(doc).map(|b| sam_domain::sha256(&b)).unwrap_or_default()
}

impl App {
    pub fn open_curve_dictionary(&mut self) {
        if self.session.is_some() {
            self.open_dialog(Dialog::CurveDictionary { manager: Box::default() });
        }
    }
    pub fn curve_dictionary_body(&mut self, ui: &mut egui::Ui, m: &mut Manager) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Resource Curves");
        let Some(s) = &self.session else {
            return (true, None);
        };
        let doc = s.document();
        let rows = resource_details::editable(doc);
        // A shared project's curve changes go to the server's resource Preview like other resource details (B28).
        let ok = rows.is_ok() && (self.can_edit_project());
        if let Err(e) = &rows {
            ui.colored_label(CRITICAL, told(e));
        }
        if self.lan.active() && !self.lan.can_edit() {
            ui.colored_label(COPPER_TEXT, tr("This account can read the curves of this shared project but not change them."));
        }
        let curves: Vec<(String, String, Vec<u32>)> = rows
.iter()
.flatten()
.filter_map(|r| if let Record::Curve { id, name, weights } = r { Some((id.clone(), name.clone(), weights.clone())) } else { None })
.collect();
        let mut command: Option<Result<Command, String>> = None;
        // B17 follow-up: The 22.12 release's built-in curves this project does not hold yet, staged one Save each.
        let mut standard: Vec<Command> = Vec::new();
        let mut back = false;
        // The reference's list window (r17; DESIGN-MEMORY Window rules): "Display: Resource Curves" over the curves at the
        // left, Close | Add, Delete | Modify... | Add standard curves (SAM's own) | Help at the right. A curve's fields, its
        // profile and its preview open in their own window over the list (Add, Modify..., a row's double click), as the
        // reference's Modify... opens its curve window.
        let missing: Vec<_> = sam_domain::resource_distribution::COMPAT_STANDARD_CURVES
.iter()
.filter(|(id, _, _)| !curves.iter().any(|c| sam_domain::legacy_names::standard_curve_id(&c.0).as_ref() == *id))
.collect();
        let picked = m.selected.as_ref().and_then(|id| curves.iter().find(|c| &c.0 == id)).cloned();
        let cols = [crate::kit::Col::new("Curve ID", 110.), crate::kit::Col::new("Curve Name", 230.)];
        let empty = curves.is_empty().then_some("No curves yet. Add makes one; Add standard curves brings in the usual ones.");
        let (mut close, mut add, mut delete, mut modify, mut add_standard) = (false, false, false, false, false);
        let mut pick: Option<(String, bool)> = None;
        let selected = m.selected.clone();
        let (panel, ()) = crate::kit::list_window(
            ui,
            "project-curves",
            &cols,
            8,
            Some("Display: Resource Curves"),
            empty,
            |ui| {
                for (id, name, _) in &curves {
                    let shown = sam_domain::resource_distribution::curve_display_id(id);
                    let row = crate::kit::list_row(ui, &cols, selected.as_deref() == Some(id.as_str()), Some(crate::icons::IconId::Curves), &[&shown, name]);
                    if row.double_clicked() {
                        pick = Some((id.clone(), true));
                    } else if row.clicked() {
                        pick = Some((id.clone(), false));
                    }
                }
            },
            |col| {
                use crate::kit::Btn;
                let why = "Choose a curve in the list first.";
                let locked = "This account cannot change the curves of this project.";
                close = col.button(Btn::new("Close"));
                col.gap();
                add = col.button(Btn::new("&Add").enabled(ok).why(locked));
                delete = col.button(Btn::new("&Delete").enabled(ok && picked.is_some()).why(why));
                col.gap();
                modify = col.button(Btn::new("&Modify...").enabled(ok && picked.is_some()).why(why));
                col.gap();
                add_standard = col.button(
                    Btn::new("Add standard curves")
.icon(crate::icons::IconId::Curves)
.enabled(ok && !missing.is_empty())
.why("The project has every standard curve already.")
.hint("Adds the 13 standard curves (Linear, Bell Shaped, Front Loaded and the others) that this project does not have yet, so they can be edited here."),
);
                col.gap();
                crate::dialog_help::column_help(col, "dlg-dictionaries");
            },
);
        if let Some(bar) = &panel.display {
            egui::Popup::menu(bar).show(|ui| {
                ui.add_enabled(false, egui::Button::selectable(true, tr("Resource Curves")));
            });
        }
        if let Some((id, open)) = pick {
            m.preview.curve_id = id.clone();
            m.selected = Some(id);
            modify |= open && ok;
        }
        if add {
            m.draft = Some(Draft::new(None));
        }
        if delete {
            m.remove = picked.as_ref().map(|c| c.0.clone());
        }
        if modify && let Some((id, name, weights)) = &picked {
            m.draft = Some(Draft::new(Some((id, name, weights))));
        }
        if add_standard {
            standard = missing.iter().map(|(id, name, weights)| save_command(id, name, weights.to_vec(), false)).collect();
        }
        if m.selected.as_ref().is_some_and(|id| !curves.iter().any(|c| &c.0 == id)) {
            m.selected = None;
        }
        // The curve's own window: its ID and name, the 21 weights, its profile and its preview; OK (Add or Replace), Cancel,
        // Make uniform and Help in the column.
        if let Some(d) = &mut m.draft {
            let title = if d.replace { format!("Resource Curve: {}", d.name.trim()) } else { "Resource Curve: (new curve)".to_owned() };
            let editor = crate::theme::Modal::new(egui::Id::new("project-curve-definition")).show(ui.ctx(), |ui| {
                crate::theme::heading(ui, title);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = crate::kit::COLUMN_GAP;
                    ui.vertical(|ui| {
                        ui.set_max_width(560.);
                        crate::layout::form_grid("curve-fields").show(ui, |ui| {
                            let l = ui.label(tr("Curve ID"));
                            let first = ui.add_enabled(!d.replace, egui::TextEdit::singleline(&mut d.id).desired_width(crate::layout::W_MEDIUM)).labelled_by(l.id);
                            crate::kit::first_field(ui, &first);
                            ui.end_row();
                            let l = ui.label(tr("Curve Name"));
                            ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(crate::layout::W_LONG)).labelled_by(l.id);
                            ui.end_row();
                        });
                        ui.add_space(crate::layout::SP_SM);
                        crate::kit::band_section(ui, "Weights at 0%, 5%, ... 100% of the working duration", 560., |ui| {
                            crate::layout::table_grid("curve-weights").show(ui, |ui| {
                                for (i, w) in d.weights.iter_mut().enumerate() {
                                    let l = ui.label(format!("{}%", i * 5));
                                    ui.add(egui::TextEdit::singleline(w).desired_width(54.)).labelled_by(l.id);
                                    if i % 6 == 5 {
                                        ui.end_row();
                                    }
                                }
                            });
                            ui.weak(tr("Whole numbers from 0 to 1,000,000; at least one above zero."));
                        });
                        if d.replace {
                            ui.add_space(crate::layout::SP_SM);
                            if let Ok(weights) = parse_weights(&d.weights) {
                                profile_section(ui, doc, &d.id, &weights);
                            }
                            ui.add_space(crate::layout::SP_SM);
                            preview_section(ui, doc, &curves, &mut m.preview);
                        }
                        if d.discard {
                            ui.colored_label(COPPER_TEXT, tr("Discard this unsaved curve?"));
                            ui.horizontal(|ui| {
                                if ui.add(crate::kit::cmd("Discard curve draft")).clicked() {
                                    back = true;
                                }
                                if ui.add(crate::kit::cmd("Keep editing")).clicked() {
                                    d.discard = false;
                                }
                            });
                        }
                    });
                    crate::kit::command_column(ui, |col| {
                        use crate::kit::Btn;
                        if col.button(Btn::new("OK").default().enabled(ok).why("This account cannot change the curves of this project.")) {
                            command = Some(d.command());
                        }
                        if col.button(Btn::new("Cancel")) {
                            if d.changed() {
                                d.discard = true;
                            } else {
                                back = true;
                            }
                        }
                        col.gap();
                        if col.button(Btn::new("Make uniform").icon(crate::icons::IconId::Curves)) {
                            d.weights = vec!["1".to_string(); POINTS];
                        }
                        col.gap();
                        crate::dialog_help::column_help(col, "dlg-dictionaries");
                    });
                });
            });
            if crate::kit::dismissed(&editor) && !d.discard {
                if d.changed() {
                    d.discard = true;
                } else {
                    back = true;
                }
            }
        } else if let Some(id) = m.remove.clone() {
            // Delete asks first, in a small window of its own.
            let ask = crate::theme::Modal::new(egui::Id::new("project-curve-delete")).show(ui.ctx(), |ui| {
                crate::theme::heading(ui, "Delete Resource Curve");
                ui.label(trs(format!("Delete curve {id}?")));
                ui.weak(tr("Assignments that already use this curve keep their own copy of it."));
                ui.add_space(crate::layout::SP_SM);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = crate::layout::SP_SM;
                    let yes = crate::kit::button(ui, crate::kit::Btn::new("&Delete").default().enabled(ok));
                    if crate::kit::pressed(ui, &yes) {
                        command = Some(Ok(remove_command(&id)));
                    }
                    let no = crate::kit::button(ui, crate::kit::Btn::new("Cancel"));
                    if crate::kit::pressed(ui, &no) {
                        back = true;
                    }
                });
            });
            if crate::kit::dismissed(&ask) {
                back = true;
            }
        }
        if back {
            m.draft = None;
            m.remove = None;
        }
        if let Some(c) = command {
            match c.and_then(|c| self.apply(c)) {
                Ok(()) => {
                    m.draft = None;
                    m.remove = None;
                    self.dialog_error = None;
                    self.report(Ok("Curve changed. Review it, then Commit saves it; Undo and Redo are available.".into()));
                }
                Err(e) => return (false, Some(Err(e))),
            }
        }
        if !standard.is_empty() {
            let count = standard.len();
            // The standard curves are one action: one Review Changes and one Undo step (edit_rules.rs rule 2).
            if let Err(e) = self.apply_all(standard) {
                return (false, Some(Err(e)));
            }
            self.dialog_error = None;
            self.report(Ok(format!("{count} standard curves changed. Review them, then Commit saves it; Undo and Redo are available.")));
        }
        (close && m.request_close(), None)
    }
}

/// Density shape and the exact percent of units per 5% of duration.
fn profile_section(ui: &mut egui::Ui, doc: &sam_domain::workspace::ProjectDocument, id: &str, weights: &[u32]) {
    crate::kit::rule(ui);
    crate::theme::strong(ui, trs(format!("Profile of {id}")));
    let (response, painter) = ui.allocate_painter(egui::vec2(21. * 14., 56.), egui::Sense::hover());
    let top = weights.iter().copied().max().unwrap_or(1).max(1) as f32;
    for (i, w) in weights.iter().enumerate() {
        let h = 52. * (*w as f32) / top;
        let x = response.rect.left() + i as f32 * 14.;
        let bar = egui::Rect::from_min_max(egui::pos2(x + 1., response.rect.bottom() - h - 2.), egui::pos2(x + 13., response.rect.bottom() - 2.));
        painter.rect_filled(bar, 0.0, crate::theme::BLUE_BRIGHT);
    }
    match sam_commands::resource_distribution::curve_profile(doc, id) {
        Ok(p) => {
            ui.small(tr("Percent of the assignment's units in each 5% of duration (sums to 100):"));
            egui::ScrollArea::horizontal().id_salt("curve-profile").show(ui, |ui| {
                crate::layout::table_grid("curve-profile-grid").striped(true).show(ui, |ui| {
                    for i in 0..p.percent_per_five.len() {
                        crate::theme::strong(ui, format!("{}-{}%", i * 5, i * 5 + 5));
                    }
                    ui.end_row();
                    for v in &p.percent_per_five {
                        ui.label(exact(v));
                    }
                    ui.end_row();
                }).as_grid(ui, "Curve Profile");
            });
        }
        Err(e) => {
            ui.colored_label(CRITICAL, told(e));
        }
    }
}

/// Read-only preview of one curve over one assignment in the chosen timescale.
fn preview_section(ui: &mut egui::Ui, doc: &sam_domain::workspace::ProjectDocument, curves: &[(String, String, Vec<u32>)], p: &mut Preview) {
    crate::theme::strong(ui, tr("Preview on an assignment"));
    let pairs = assignments(doc);
    if pairs.is_empty() {
        crate::list_dialog::empty_note(ui, "This project has no resource assignments to preview a curve on.");
    }
    ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_id_salt("curve-preview-assignment")
.selected_text(told(if p.activity_id.is_empty() { "Choose an assignment".to_string() } else { format!("{} | {}", p.activity_id, p.resource_id) }))
.show_ui(ui, |ui| {
                for (a, r) in &pairs {
                    if ui.selectable_label(p.activity_id == *a && p.resource_id == *r, format!("{a} | {r}")).clicked() {
                        p.activity_id = a.clone();
                        p.resource_id = r.clone();
                    }
                }
            })
.response
.accessible_name(tr("Preview assignment"));
        egui::ComboBox::from_id_salt("curve-preview-curve")
.selected_text(told(if p.curve_id.is_empty() { "Choose a curve".to_string() } else { sam_domain::resource_distribution::curve_display_id(&p.curve_id) }))
.show_ui(ui, |ui| {
                for (id, name, _) in curves {
                    ui.selectable_value(&mut p.curve_id, id.clone(), format!("{} | {name}", sam_domain::resource_distribution::curve_display_id(id)));
                }
            })
.response
.accessible_name(tr("Preview curve"));
        ui.label(tr("Timescale"));
        egui::ComboBox::from_id_salt("curve-preview-scale").selected_text(word(p.scale.name())).show_ui(ui, |ui| {
            for t in Timescale::ALL {
                ui.selectable_value(&mut p.scale, t, t.name());
            }
        }).response.accessible_name(tr("Preview timescale"));
        let ready = !p.activity_id.is_empty() && !p.curve_id.is_empty();
        if ui.add_enabled(ready, crate::kit::cmd("Preview buckets")).clicked() {
            let request = CurveRequest {
                activity_id: p.activity_id.clone(),
                resource_id: p.resource_id.clone(),
                curve_id: p.curve_id.clone(),
                timescale: p.scale,
            };
            p.result = Some((document_hash(doc), sam_commands::resource_distribution::curve_preview(doc, &request)));
        }
    });
    let Some((hash, result)) = &p.result else { return };
    if *hash != document_hash(doc) {
        ui.colored_label(CRITICAL, tr("Inputs changed. Press Preview buckets again; previous values are hidden."));
        return;
    }
    match result {
        Err(e) => {
            ui.colored_label(CRITICAL, told(e));
        }
        Ok(r) => {
            ui.label(trs(format!("{} on {} | {} | Planned {} | Remaining {}", r.curve_name, r.activity_id, r.resource_id, crate::rate_display::units(&r.planned_units_hours), crate::rate_display::units(&r.remaining_units_hours))))
.on_hover_text(trs(format!("Planned {} h, remaining {} h (exact)", exact(&r.planned_units_hours), exact(&r.remaining_units_hours))));
            ui.small(tr("Units in your Units Format (Edit > User Preferences > Time Units); exact hours in each hover."));
            egui::ScrollArea::both().id_salt("curve-buckets").max_height(240.).show(ui, |ui| {
                crate::layout::table_grid("curve-bucket-grid").striped(true).show(ui, |ui| {
                    crate::theme::strong(ui, tr("Bucket"));
                    crate::theme::strong(ui, tr("Planned"));
                    crate::theme::strong(ui, tr("Remaining"));
                    ui.end_row();
                    for b in &r.buckets {
                        ui.label(&b.bucket.label);
                        ui.label(crate::rate_display::units(&b.planned_units_hours)).on_hover_text(format!("{} h", exact(&b.planned_units_hours)));
                        ui.label(crate::rate_display::units(&b.remaining_units_hours)).on_hover_text(format!("{} h", exact(&b.remaining_units_hours)));
                        ui.end_row();
                    }
                }).as_grid(ui, "Curve Buckets");
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn draft_commands_map_to_the_documented_curve_keys() {
        let key = |c: Command| match c {
            Command::EditResourceDetails { edit: Edit::Remove { key } } => key,
            Command::EditResourceDetails { edit: Edit::Save { record, .. } } => record.key(),
            _ => panic!("not a resource detail edit"),
        };
        assert_eq!(key(remove_command("S")), "curve:S");
        let d = Draft::new(None);
        assert!(!d.changed());
        assert_eq!(key(d.command().unwrap().clone()), "curve:");
        let mut d = Draft::new(Some(("S", "Slow", &[1; 21])));
        d.id = "S".into();
        assert!(d.replace && !d.changed());
        d.weights[3] = "x".into();
        assert!(d.changed());
        assert!(d.command().unwrap_err().contains("15%"));
    }
    #[test]
    fn weights_parse_whole_numbers_only() {
        let ok: Vec<String> = (0..21).map(|i| (i * 10).to_string()).collect();
        assert_eq!(parse_weights(&ok).unwrap()[20], 200);
        assert!(parse_weights(&ok[..20]).is_err());
        let mut bad = ok.clone();
        bad[0] = "-1".into();
        assert!(parse_weights(&bad).is_err());
        bad[0] = "1.5".into();
        assert!(parse_weights(&bad).is_err());
    }
}
