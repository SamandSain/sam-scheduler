//! Resource shifts (STRUCTURE-013): the "Shift..." dialog opened from a resource's Units & Prices tab. One window,
//! two parts. "Define a shift" adds, replaces or removes a catalog shift (ID, name and the hour each period starts);
//! "This resource's shift" picks the resource's shift and states its Max Units/Time and price per shift period at
//! each effective date. Each Apply sends one command (`EditResourceDetails` for the catalog, `SetResourceShift` for
//! the resource), so a local Apply stages it for Review Changes. A shared project does not open the dialog.
use crate::lang::{told, tr, trs};
use crate::grid_role::CellWidth;
use crate::{app::App, dialogs::Dialog, theme::CRITICAL};
use eframe::egui;
use crate::grid_role::GridRole;
use sam_commands::Command;
use sam_domain::{
    costs::Money,
    resource_details::{Edit, Record},
    shifts::{self, ResourceShift, Shift, ShiftRate},
    workspace::{ProjectDocument, ResourceType},
};

pub const SCOPE: &str = "A shift is a named set of hourly periods (each runs from its start hour to the next). A resource with a shift states Max Units/Time and a price for every period at each effective date; Level Resources then uses the limit of the period covering each hour. With a shift, the resource's own flat or dated prices and capacity are empty. Schedule and the cost reports do not price by shift period yet.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Define,
    Assign,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodDraft {
    pub start: u8,
    pub price: String,
    pub units: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetDraft {
    pub effective: String,
    pub periods: Vec<PeriodDraft>,
}

#[derive(Debug)]
pub struct Draft {
    pub resource_id: String,
    pub material: bool,
    pub mode: Mode,
    /// The catalog when the dialog opened.
    pub shifts: Vec<Shift>,
    /// The workspace's Global Resource Shifts (the dictionary window's list; one model: the same `Shift`). A global
    /// shift a resource picks is copied into the project's catalog when Apply runs (see `adoption`).
    pub global: Vec<Shift>,
    pub new_id: String,
    pub new_name: String,
    /// Period start hours, comma separated (for example "0, 12").
    pub new_starts: String,
    pub chosen: Option<String>,
    pub currency: String,
    pub sets: Vec<SetDraft>,
    /// The effective time a new rate set starts with: the project's planned start.
    pub default_effective: String,
    /// The shift selected in the grid (the standard Resource Shifts window; Delete and Modify... act on it).
    pub selected: Option<String>,
    /// "Define Resource Shifts: <name>" is open (the standard Modify... window): the periods of one shift.
    pub modify: bool,
    /// The period selected in the Modify... window, for its Delete.
    pub period: Option<usize>,
}

fn blank_set(effective: &str, shift: &Shift) -> SetDraft {
    SetDraft {
        effective: effective.into(),
        periods: shift
.period_starts
.iter()
.map(|s| PeriodDraft { start: *s, price: String::new(), units: String::new() })
.collect(),
    }
}

/// Parse "0, 12" into start hours.
pub fn parse_starts(text: &str) -> Result<Vec<u8>, String> {
    text.split([',', ' ', ';'])
.filter(|part| !part.is_empty())
.map(|part| part.parse::<u8>().map_err(|_| format!("{part:?} is not an hour from 0 to 23")))
.collect()
}

impl Draft {
    /// The dialog's starting state, or the reason it cannot open.
    pub fn new(doc: &ProjectDocument, resource_id: &str) -> Result<Self, String> {
        sam_commands::require_capacity_edit(doc)?;
        let resource = doc
.resource_directory
.iter()
.find(|r| r.id == resource_id)
.ok_or("Select an existing resource")?;
        let catalog = shifts::catalog(doc);
        let default_effective = doc.input.project.planned_start.clone();
        let (chosen, currency, sets) = match &resource.shift {
            Some(carried) => {
                let shift = catalog.iter().find(|s| s.id == carried.shift_id);
                let width = shift.map_or(1, |s| s.period_starts.len().max(1));
                let sets = carried
.rates
.chunks(width)
.map(|group| SetDraft {
                        effective: group[0].effective.clone(),
                        periods: group
.iter()
.map(|r| PeriodDraft {
                                start: r.period_start,
                                price: r.price_per_hour.amount.clone(),
                                units: r.max_units_per_hour.clone().unwrap_or_default(),
                            })
.collect(),
                    })
.collect();
                let currency = carried.rates.first().map_or_else(|| "USD".to_string(), |r| r.price_per_hour.currency.clone());
                (Some(carried.shift_id.clone()), currency, sets)
            }
            None => (None, "USD".to_string(), Vec::new()),
        };
        Ok(Self {
            resource_id: resource_id.into(),
            material: resource.resource_type == ResourceType::Material,
            mode: Mode::Define,
            shifts: catalog,
            global: Vec::new(),
            new_id: String::new(),
            new_name: String::new(),
            new_starts: String::new(),
            chosen,
            currency,
            sets,
            default_effective,
            selected: None,
            modify: false,
            period: None,
        })
    }

    /// The shifts a resource may pick: the project's catalog, then the workspace's Global Resource Shifts it lacks.
    pub fn pickable(&self) -> Vec<Shift> {
        let mut all = self.shifts.clone();
        all.extend(self.global.iter().filter(|g| !self.shifts.iter().any(|s| s.id == g.id)).cloned());
        all
    }

    /// The command that copies the chosen shift from the workspace's global list into the project's catalog, when the
    /// project does not hold it yet. Send it before `assign_command`.
    pub fn adoption(&self) -> Option<Command> {
        let id = self.chosen.as_ref()?;
        if self.shifts.iter().any(|s| s.id == *id) {
            return None;
        }
        let g = self.global.iter().find(|s| s.id == *id)?;
        Some(Command::EditResourceDetails {
            edit: Edit::Save { record: Record::Shift { id: g.id.clone(), name: g.name.clone(), period_starts: g.period_starts.clone() }, replace: false },
        })
    }

    /// Pick the resource's shift; its rate sets restart with one blank set stating every period.
    pub fn choose(&mut self, shift_id: Option<String>) {
        if self.chosen == shift_id {
            return;
        }
        let all = self.pickable();
        self.sets = match shift_id.as_ref().and_then(|id| all.iter().find(|s| s.id == *id)) {
            Some(shift) => vec![blank_set(&self.default_effective, shift)],
            None => Vec::new(),
        };
        self.chosen = shift_id;
    }

    /// Add (or replace, when the ID exists) the shift typed in the Define part.
    pub fn define_command(&self) -> Result<Command, String> {
        let shift = Shift {
            id: self.new_id.trim().into(),
            name: self.new_name.trim().into(),
            period_starts: parse_starts(&self.new_starts)?,
        };
        shifts::validate_shift(&shift)?;
        let replace = self.shifts.iter().any(|s| s.id == shift.id);
        Ok(Command::EditResourceDetails {
            edit: Edit::Save {
                record: Record::Shift { id: shift.id, name: shift.name, period_starts: shift.period_starts },
                replace,
            },
        })
    }

    pub fn remove_command(shift_id: &str) -> Command {
        Command::EditResourceDetails { edit: Edit::Remove { key: format!("shift:{shift_id}") } }
    }

    /// Set the resource's shift and rates, or clear the shift when none is chosen.
    pub fn assign_command(&self) -> Result<Command, String> {
        let Some(shift_id) = &self.chosen else {
            return Ok(Command::SetResourceShift { resource_id: self.resource_id.clone(), shift: None });
        };
        let mut rates = Vec::new();
        for set in &self.sets {
            for period in &set.periods {
                if period.price.trim().is_empty() {
                    return Err(format!(
                        "State a price for the period starting at hour {} on {}",
                        period.start, set.effective
));
                }
                rates.push(ShiftRate {
                    effective: set.effective.trim().into(),
                    period_start: period.start,
                    price_per_hour: Money {
                        currency: self.currency.trim().into(),
                        amount: period.price.trim().into(),
                    },
                    other_prices: Vec::new(),
                    max_units_per_hour: (!period.units.trim().is_empty()).then(|| period.units.trim().to_owned()),
                });
            }
        }
        Ok(Command::SetResourceShift {
            resource_id: self.resource_id.clone(),
            shift: Some(ResourceShift { shift_id: shift_id.clone(), rates }),
        })
    }
}

/// The dialog body; returns the command Apply sends and whether to close.
pub fn form(ui: &mut egui::Ui, d: &mut Draft) -> (Option<Command>, bool) {
    crate::theme::heading(ui, "Resource Shifts");
    ui.label(trs(format!("Resource: {}", d.resource_id)));
    let mut close_early: Option<bool> = None;
    ui.horizontal(|ui| {
        ui.selectable_value(&mut d.mode, Mode::Define, tr("Define a shift"));
        let material = d.material;
        ui.add_enabled_ui(!material, |ui| ui.selectable_value(&mut d.mode, Mode::Assign, tr("This resource's shift")));
    });
    crate::kit::rule(ui);
    let mut command = None;
    let mut error = None;
    match d.mode {
        Mode::Define if d.modify => {
            // The standard "Define Resource Shifts: <name>" window: the shift's periods with Add, Delete and Close.
            let shown = if d.new_name.trim().is_empty() { d.new_id.clone() } else { d.new_name.clone() };
            crate::theme::strong(ui, trs(format!("Define Resource Shifts: {shown}")));
            crate::layout::form_grid("shift-define").num_columns(2).show(ui, |ui| {
                let caption = ui.label(tr("Shift ID"));
                ui.text_edit_singleline(&mut d.new_id).labelled_by(caption.id);
                ui.end_row();
                let caption = ui.label(tr("Shift Name"));
                ui.text_edit_singleline(&mut d.new_name).labelled_by(caption.id);
                ui.end_row();
            });
            let mut hours: Vec<String> = d.new_starts.split([',', ' ', ';']).filter(|p| !p.is_empty()).map(str::to_owned).collect();
            ui.horizontal(|ui| {
                if ui.add(crate::kit::cmd("Add")).clicked() {
                    let next = hours.last().and_then(|h| h.parse::<u8>().ok()).map_or(0, |h| (h + 1).min(23));
                    hours.push(next.to_string());
                    d.period = Some(hours.len() - 1);
                }
                if ui.add_enabled(d.period.is_some_and(|i| i < hours.len()), crate::kit::cmd("Delete")).clicked() {
                    if let Some(i) = d.period.take() {
                        hours.remove(i);
                    }
                }
            });
            crate::layout::table_grid("shift-periods").num_columns(2).striped(true).show(ui, |ui| {
                crate::theme::strong(ui, tr("Period"));
                crate::theme::strong(ui, tr("Start hour"));
                ui.end_row();
                for (i, hour) in hours.iter_mut().enumerate() {
                    if crate::file_grid::cell(ui, d.period == Some(i), format!("{}", i + 1)).clicked() {
                        d.period = Some(i);
                    }
                    ui.add(egui::TextEdit::singleline(hour).cell_width(60.)).accessible_name(&trs(format!("Period {} start hour", i + 1)));
                    ui.end_row();
                }
            }).as_grid(ui, "Shift Periods");
            d.new_starts = hours.join(", ");
            ui.small(tr("Hours 0 to 23, ascending. A period runs until the next one starts."));
            match d.define_command() {
                Ok(c) => {
                    if ui.add(crate::kit::cmd("Save shift")).clicked() {
                        command = Some(c);
                        d.modify = false;
                        d.selected = Some(d.new_id.trim().to_owned());
                    }
                }
                Err(e) => error = Some(e),
            }
            if crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked() {
                d.modify = false;
                d.period = None;
            }
        }
        Mode::Define => {
            // The standard Resource Shifts window: "Display: Global Resource Shifts", the shift grid, and Add, Delete and
            // Modify... acting on the selected shift. Delete and Modify... start disabled.
            crate::kit::display_menu(ui, "Display: Global Resource Shifts", |ui| {
                ui.add_enabled(false, egui::Button::selectable(true, tr("Global Resource Shifts")));
            });
            let picked = d.selected.as_ref().and_then(|id| d.shifts.iter().find(|s| &s.id == id)).cloned();
            // One column: Close, Add, Delete, Modify..., then Help.
            close_early = Some(crate::list_dialog::close_button(ui));
            {
                if crate::dialogs::column_button(ui, crate::kit::cmd("Add")).clicked() {
                    let mut n = d.shifts.len() + 1;
                    while d.shifts.iter().any(|s| s.id == format!("SHIFT{n}")) {
                        n += 1;
                    }
                    d.new_id = format!("SHIFT{n}");
                    d.new_name = format!("Shift {n}");
                    d.new_starts = "0".into();
                    d.period = None;
                    d.modify = true;
                }
                if crate::dialogs::column_button(ui, |ui: &mut egui::Ui| ui.add_enabled(picked.is_some(), crate::kit::cmd("Delete"))).clicked() {
                    if let Some(shift) = &picked {
                        command = Some(Draft::remove_command(&shift.id));
                        d.selected = None;
                    }
                }
                if crate::dialogs::column_button(ui, |ui: &mut egui::Ui| ui.add_enabled(picked.is_some(), crate::kit::cmd("Modify..."))).clicked() {
                    if let Some(shift) = &picked {
                        d.new_id = shift.id.clone();
                        d.new_name = shift.name.clone();
                        d.new_starts = shift.period_starts.iter().map(u8::to_string).collect::<Vec<_>>().join(", ");
                        d.period = None;
                        d.modify = true;
                    }
                }
            }
            if d.shifts.is_empty() {
                crate::list_dialog::empty_note(ui, "No shifts are defined yet. Choose Add to create one.");
            }
            crate::layout::table_grid("shift-grid").num_columns(3).striped(true).show(ui, |ui| {
                crate::theme::strong(ui, tr("Shift ID"));
                crate::theme::strong(ui, tr("Shift Name"));
                crate::theme::strong(ui, tr("Period start hours"));
                ui.end_row();
                for shift in d.shifts.clone() {
                    if crate::file_grid::cell(ui, d.selected.as_deref() == Some(shift.id.as_str()), &shift.id).clicked() {
                        d.selected = Some(shift.id.clone());
                    }
                    ui.label(&shift.name);
                    ui.label(shift.period_starts.iter().map(u8::to_string).collect::<Vec<_>>().join(", "));
                    ui.end_row();
                }
            }).as_grid(ui, "Resource Shifts");
        }
        Mode::Assign => {
            let mut pick = d.chosen.clone();
            egui::ComboBox::from_label(tr("Shift"))
.selected_text(pick.clone().unwrap_or_else(|| "None".into()))
.show_ui(ui, |ui| {
                    ui.selectable_value(&mut pick, None, tr("None"));
                    for shift in &d.pickable() {
                        ui.selectable_value(&mut pick, Some(shift.id.clone()), format!("{}  {}", shift.id, shift.name));
                    }
                });
            d.choose(pick);
            if d.chosen.is_some() {
                ui.horizontal(|ui| {
                    let caption = ui.label(tr("Currency"));
                    ui.add(egui::TextEdit::singleline(&mut d.currency).desired_width(60.)).labelled_by(caption.id);
                });
                let mut remove = None;
                for (i, set) in d.sets.iter_mut().enumerate() {
                    crate::layout::group(ui, |ui| {
                        ui.horizontal(|ui| {
                            let caption = ui.label(tr("Effective"));
                            ui.add(crate::date_picker::DateEdit::new(&mut set.effective, crate::date_picker::Kind::DateTime).name("Effective")).labelled_by(caption.id);
                            if ui.small_button(tr("Remove set")).clicked() {
                                remove = Some(i);
                            }
                        });
                        crate::layout::table_grid(("shift-rates", i)).num_columns(3).show(ui, |ui| {
                            crate::theme::strong(ui, tr("Period starts at"));
                            crate::theme::strong(ui, tr("Max Units/Time (h/h)"));
                            crate::theme::strong(ui, tr("Price / Unit"));
                            ui.end_row();
                            for p in &mut set.periods {
                                ui.label(format!("{:02}:00", p.start));
                                ui.add(egui::TextEdit::singleline(&mut p.units).cell_width(90.))
.accessible_name(&trs(format!("Max Units/Time from {:02}:00", p.start)));
                                ui.add(egui::TextEdit::singleline(&mut p.price).cell_width(90.))
.accessible_name(&trs(format!("Price / Unit from {:02}:00", p.start)));
                                ui.end_row();
                            }
                        });
                    });
                }
                if let Some(i) = remove {
                    d.sets.remove(i);
                }
                if ui.add(crate::kit::cmd("Add rate set")).clicked() {
                    let shift = d.chosen.as_ref().and_then(|id| d.shifts.iter().find(|s| s.id == *id)).cloned();
                    if let Some(shift) = shift {
                        d.sets.push(blank_set(&d.default_effective, &shift));
                    }
                }
                ui.small(tr("Every effective date states every period. Max Units/Time may stay blank on all rows, but Level Resources needs it."));
            }
            match d.assign_command() {
                Ok(c) => {
                    let label = if d.chosen.is_some() { "Apply shift" } else { "Clear shift" };
                    if ui.button(told(label)).clicked() {
                        command = Some(c);
                    }
                }
                Err(e) => error = Some(e),
            }
        }
    }
    if let Some(e) = error {
        ui.colored_label(CRITICAL, told(e));
    }
    // The standard window closes with Close (always enabled), with no Cancel beside it.
    ui.add_space(crate::layout::SP_MD);
    crate::kit::rule(ui);
    let close = close_early.unwrap_or_else(|| crate::list_dialog::close_button(ui));
    (command, close)
}

impl App {
    pub(crate) fn open_resource_shifts(&mut self, resource_id: &str) {
        let draft = match self.session.as_ref() {
            Some(s) => Draft::new(s.document(), resource_id),
            None => Err("No open project".to_string()),
        }
.map(|mut d| {
            d.global = self.workspace_lists().shifts.clone();
            d
        });
        match draft {
            Ok(draft) => self.open_dialog(Dialog::ResourceShifts { draft: Box::new(draft) }),
            Err(error) => self.report(Err(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> Draft {
        Draft {
            resource_id: "R1".into(),
            material: false,
            mode: Mode::Define,
            shifts: vec![Shift { id: "S1".into(), name: "Two".into(), period_starts: vec![0, 12] }],
            global: Vec::new(),
            new_id: String::new(),
            new_name: String::new(),
            new_starts: String::new(),
            chosen: None,
            currency: "USD".into(),
            sets: Vec::new(),
            default_effective: "2026-01-01 00:00".into(),
            selected: None,
            modify: false,
            period: None,
        }
    }

    #[test]
    fn start_hours_parse_and_refuse_text() {
        assert_eq!(parse_starts("0, 12").unwrap(), vec![0, 12]);
        assert_eq!(parse_starts("6 14;22").unwrap(), vec![6, 14, 22]);
        assert!(parse_starts("0, noon").is_err());
        assert!(parse_starts("300").is_err());
    }

    #[test]
    fn defining_a_shift_saves_or_replaces_by_id() {
        let mut d = draft();
        d.new_id = "S2".into();
        d.new_name = "Day".into();
        d.new_starts = "6, 18".into();
        match d.define_command().unwrap() {
            Command::EditResourceDetails {
                edit: Edit::Save { record: Record::Shift { id, period_starts, .. }, replace },
            } => {
                assert_eq!((id.as_str(), period_starts, replace), ("S2", vec![6, 18], false));
            }
            other => panic!("{other:?}"),
        }
        d.new_id = "S1".into();
        assert!(matches!(
            d.define_command().unwrap(),
            Command::EditResourceDetails { edit: Edit::Save { replace: true, .. } }
));
        d.new_starts = "12, 0".into();
        assert!(d.define_command().is_err());
    }

    #[test]
    fn choosing_a_shift_starts_one_blank_set_and_apply_builds_one_row_per_period() {
        let mut d = draft();
        d.choose(Some("S1".into()));
        assert_eq!(d.sets.len(), 1);
        assert_eq!(d.sets[0].periods.iter().map(|p| p.start).collect::<Vec<_>>(), vec![0, 12]);
        assert!(d.assign_command().is_err(), "a blank price is refused");
        d.sets[0].periods[0].price = "10".into();
        d.sets[0].periods[0].units = "1".into();
        d.sets[0].periods[1].price = "15".into();
        d.sets[0].periods[1].units = "2".into();
        match d.assign_command().unwrap() {
            Command::SetResourceShift { resource_id, shift: Some(shift) } => {
                assert_eq!(resource_id, "R1");
                assert_eq!(shift.rates.len(), 2);
                assert_eq!(shift.rates[1].period_start, 12);
                assert_eq!(shift.rates[1].max_units_per_hour.as_deref(), Some("2"));
            }
            other => panic!("{other:?}"),
        }
        d.choose(None);
        assert!(matches!(d.assign_command().unwrap(), Command::SetResourceShift { shift: None, .. }));
    }
}
