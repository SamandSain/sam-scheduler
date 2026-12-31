use crate::lang::{told, tr, trs};
use crate::grid_role::CellWidth;
use crate::theme::HintResponse;
use crate::{app::App, dialogs::Dialog, theme::*};
use eframe::egui::{self, RichText};
use sam_commands::Command;
use sam_domain::{
    assignments::{
        LATE_WINDOW_FIELD, RESULT_FIELD, ResourceAssignment, ResourceCalculation,
        ResourceLateWindow,
    },
    schedule::Activity,
    workspace::{LocalResource, ProjectDocument, ResourceType},
};

pub const SCOPE: &str = "Schedule: exact allocation on the activity calendar for Fixed Duration & Units tasks. Planned uses Original Duration; remaining uses Remaining Duration. Enter actual/remaining in Status > Edit progress. Flat local money estimates and explicit actual costs are in Costs. No historical work distribution, dated prices, leveling or source resource exchange.";
#[derive(Debug)]
pub struct Draft {
    pub activity_id: String,
    pub resource_id: String,
    /// Budgeted and Remaining Units as typed, in the standard units.
    pub planned: String,
    pub remaining: String,
    pub existing: bool,
    pub choices: Vec<LocalResource>,
    /// An existing assignment's units as first shown and as stored: an untouched box keeps the stored digits.
    pub stored: Option<[String; 4]>,
}

impl Draft {
    /// An existing assignment's draft, its units shown in the standard Units Format with every digit.
    pub fn existing(activity_id: &str, row: &ResourceAssignment) -> Self {
        let (planned, remaining) = (crate::rate_display::units_for_edit(&row.planned_units_hours), crate::rate_display::units_for_edit(&row.remaining_units_hours));
        Self {
            activity_id: activity_id.to_owned(),
            resource_id: row.resource_id.clone(),
            stored: Some([planned.clone(), remaining.clone(), row.planned_units_hours.clone(), row.remaining_units_hours.clone()]),
            planned,
            remaining,
            existing: true,
            choices: vec![],
        }
    }

    /// The Budgeted and Remaining Units as SAM stores them (exact hours), read from the standard units.
    pub fn hours(&self) -> Result<(String, String), String> {
        let read = |typed: &str, shown: Option<&String>, stored: Option<&String>, label: &str| match (shown, stored) {
            (Some(shown), Some(stored)) if shown == typed => Ok(stored.clone()),
            _ => crate::rate_display::parse_units(typed).map_err(|e| format!("{label}: {e}")),
        };
        let s = self.stored.as_ref();
        Ok((
            read(&self.planned, s.map(|s| &s[0]), s.map(|s| &s[2]), "Budgeted Units")?,
            read(&self.remaining, s.map(|s| &s[1]), s.map(|s| &s[3]), "Remaining Units")?,
))
    }
}
pub fn form(ui: &mut egui::Ui, d: &mut Draft) -> (Option<Command>, bool) {
    crate::theme::heading(ui, if d.existing {
        "Edit Assignment"
    } else {
        "Assign Resource"
    });
    ui.label(trs(format!("Activity: {}", d.activity_id)));
    crate::layout::form_grid("assignment-fields")
.show(ui, |ui| {
            let resource_label = ui.label(tr("Resource"));
            if d.existing {
                crate::theme::strong(ui, &d.resource_id);
            } else {
                egui::ComboBox::from_id_salt("assignment-resource")
.selected_text(if d.resource_id.is_empty() {
                        tr("Select a resource")
                    } else {
                        &d.resource_id
                    })
.width(280.)
.show_ui(ui, |ui| {
                        for r in &d.choices {
                            ui.selectable_value(
                                &mut d.resource_id,
                                r.id.clone(),
                                format!("{} — {} ({})", r.id, r.name, r.resource_type.label()),
);
                        }
                    })
.response
.labelled_by(resource_label.id);
            }
            ui.end_row();
            // The standard column names and units: a value is typed and shown in the Units Format of User
            // Preferences > Time Units ("18.25", "2d", "40h"), and stored as exact hours.
            for (label, value) in [
                ("Budgeted Units", &mut d.planned),
                ("Remaining Units", &mut d.remaining),
            ] {
                let label = ui.label(told(label));
                ui.add(egui::TextEdit::singleline(value).cell_width(crate::kit::within(ui, 280.)))
.labelled_by(label.id);
                ui.end_row();
            }
        });
    let parsed = d.hours();
    if let Err(error) = &parsed
        && (!d.planned.trim().is_empty() || !d.remaining.trim().is_empty())
    {
        ui.colored_label(CRITICAL, told(error));
    }
    ui.label(told(SCOPE));
    crate::kit::rule(ui);
    let mut command = None;
    let mut close = false;
    crate::kit::row(ui, |ui| {
        if ui
.add_enabled(
                !d.resource_id.is_empty() && parsed.is_ok(),
                egui::Button::new(if d.existing { tr("Apply") } else { tr("Assign") }),
)
.clicked()
            && let Ok((planned, remaining)) = parsed.clone()
        {
            command = Some(if d.existing {
                Command::EditResourceAssignment {
                    activity_id: d.activity_id.clone(),
                    resource_id: d.resource_id.clone(),
                    planned_units_hours: planned,
                    remaining_units_hours: remaining,
                }
            } else {
                add_command(&d.activity_id, &d.resource_id, planned, remaining)
            });
        }
        close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
    });
    (command, close)
}

/// The command that adds `resource_id` to `activity_id` with these units (exact hours): the user's Calculations
/// preference may recalculate the activity's other assignments (RES-16). Shared by the Assign Resource form and the standard
/// Assign Resources window (assign_picker.rs).
pub(crate) fn add_command(activity_id: &str, resource_id: &str, planned: String, remaining: String) -> Command {
    if crate::rate_display::assignment_calculations().resource_assignments
        == sam_domain::user_preferences::AssignmentRecalc::Recalculate
        && planned == remaining
    {
        Command::EditAssignmentWithPreferences {
            edit: sam_commands::assignment_preferences::Edit::Add {
                activity_id: activity_id.to_owned(),
                resource_id: resource_id.to_owned(),
                planned_units_hours: planned,
                resource_assignments: sam_domain::user_preferences::AssignmentRecalc::Recalculate,
            },
        }
    } else {
        Command::AddResourceAssignment {
            activity_id: activity_id.to_owned(),
            resource_id: resource_id.to_owned(),
            planned_units_hours: planned,
            remaining_units_hours: remaining,
        }
    }
}

/// The command that takes `resource_id` off `activity_id` (the Remove Assignment dialog's, with the same preference).
pub(crate) fn remove_command(activity_id: &str, resource_id: &str) -> Command {
    if crate::rate_display::assignment_calculations().resource_assignments == sam_domain::user_preferences::AssignmentRecalc::Recalculate {
        Command::EditAssignmentWithPreferences {
            edit: sam_commands::assignment_preferences::Edit::Remove {
                activity_id: activity_id.to_owned(),
                resource_id: resource_id.to_owned(),
                resource_assignments: sam_domain::user_preferences::AssignmentRecalc::Recalculate,
            },
        }
    } else {
        Command::RemoveResourceAssignment { activity_id: activity_id.to_owned(), resource_id: resource_id.to_owned() }
    }
}
/// The command that swaps `from` for `to` on `activity_id`, keeping the assignment's work (r30-replace). `basis` is the
/// user's Calculations choice or the answer to its prompt; the other assignments follow the Calculations preference
/// as for Assign and Remove. Shared by the Assign Resources window.
pub(crate) fn replace_command(activity_id: &str, from: &str, to: &str, basis: sam_domain::user_preferences::ReplaceBasis) -> Command {
    Command::EditAssignmentWithPreferences {
        edit: sam_commands::assignment_preferences::Edit::Replace {
            activity_id: activity_id.to_owned(),
            from_resource_id: from.to_owned(),
            to_resource_id: to.to_owned(),
            basis,
            choice: Some(basis),
            resource_assignments: crate::rate_display::assignment_calculations().resource_assignments,
        },
    }
}
/// A Resources-tab units cell being typed in: the assignment's resource, the grid column, the text as shown
/// when the cell opened and as typed, and whether the cell has taken the keyboard yet.
#[derive(Clone, Debug, Default)]
struct UnitsCell {
    resource: String,
    column: usize,
    original: String,
    text: String,
    focused: bool,
}

impl App {
    // New assignments go through the standard Assign Resources window; this form edits one.
    pub fn assignment_details(&mut self, ui: &mut egui::Ui, doc: &ProjectDocument, a: &Activity) {
        let guard = sam_commands::require_assignment_edit(doc, &a.id);
        let estimates = guard.is_ok() && a.status == "not_started";
        if a.activity_type == "resource_dependent" {
            ui.label(told(sam_commands::RESOURCE_SCHEDULE_SCOPE))
.with_hint(crate::activity_work_type::SCHEDULE);
        } else {
        }
        // r18: why resources cannot be added here is a plain note, not an error in red (a milestone showed "Local hour
        // assignments support Task Dependent or Resource Dependent Fixed Units/Time inputs only..." in red).
        if guard.is_err() {
            let why = if a.activity_type.ends_with("milestone") {
                "A milestone has no duration, so it takes no resources.".to_owned()
            } else {
                guard.as_ref().err().cloned().unwrap_or_default()
            };
            crate::file_grid::empty_note(ui, &why);
        }
        let rows: Vec<_> = a
.resources
.iter()
.filter_map(|v| ResourceAssignment::read(v).ok())
.collect();
        let choices: Vec<_> = doc
.resource_directory
.iter()
.filter(|r| {
                r.resource_type != ResourceType::Material
                    && !rows.iter().any(|row| row.resource_id == r.id)
            })
.cloned()
.collect();
        // The standard Resources tab: the assignments grid comes first and
        // shows its header even when the activity has no assignment; Add Resource, Add Role, Assign by Role and Remove
        // sit beneath it. No caption naming the activity (the tab's header row already shows it).
        if rows.len() != a.resources.len() {
            ui.label(trs(format!(
                "{} unrecognized record(s) kept unchanged. A SAM project export keeps them; an XER export of an edited project is not allowed.",
                a.resources.len() - rows.len()
)));
        }
        // The standard list is a grid: reported as one Grid node, its rows drawn in a
        // fixed area so the buttons stay under it as the standard do.
        let grid = ui.scope(|ui| {
            ui.set_min_height(150.);
            self.assignment_grid(ui, doc, a, &rows);
        });
        crate::grid_role::GridRole::as_grid(grid, ui, "Resources");
        let takes_resources = !matches!(a.activity_type.as_str(), "start_milestone" | "finish_milestone");
        crate::kit::row(ui, |ui| {
            if ui.add_enabled(estimates && takes_resources && !choices.is_empty(),crate::kit::cmd("Add Resource")).with_disabled_hint(if takes_resources { "Add Labor or Nonlabor resources in Enterprise > Resources; each can be assigned once per activity. Data SAM does not recognize is kept and cannot be edited." } else { "A milestone takes no resources." }).clicked() {
                // The standard Add Resource opens the Assign Resources window.
                self.open_assign_resources(&a.id);
            }
            // The standard Resources tab buttons Add Role, Assign by Role and Remove. SAM keeps role demands in
            // Enterprise > Roles (Resources tab), so both role buttons open that window; Remove takes the selected row.
            let has_roles = sam_domain::resource_details::role_rows(doc).map_or(false, |r| !r.is_empty());
            let role_hint = "The project needs roles first: add them in Enterprise > Roles.";
            if ui.add_enabled(estimates && takes_resources && has_roles, crate::kit::cmd("Add Role")).with_disabled_hint(role_hint).clicked() {
                self.open_assign_roles(&a.id);
            }
            if ui.add_enabled(estimates && takes_resources && has_roles, crate::kit::cmd("Assign by Role")).with_disabled_hint(role_hint).clicked() {
                self.selected = a.id.clone();
                self.open_resources_by_role();
            }
            let selected = rows.iter().find(|r| self.selected_assignment == format!("{}
{}", a.id, r.resource_id));
            if ui.add_enabled(guard.is_ok() && selected.is_some(), crate::kit::cmd("Remove")).with_disabled_hint("Select an assignment first.").clicked() {
                if let Some(row) = selected {
                    self.open_dialog(Dialog::RemoveAssignment { activity_id: a.id.clone(), resource_id: row.resource_id.clone() });
                }
            }
        // The standard behaviour shows no note when every resource is assigned: Add Resource greys and its hint says why.
        });
        // The standard behaviour has nothing under the grid for progress: the units are typed in the grid's cells, the whole
        // progress form opens from the grid's right-click menu, and Auto Compute Actuals and Leveling Priority are
        // Activities columns.
        self.material_assignments(ui, doc, a);
        if let Some(row) = rows
.iter()
.find(|r| self.selected_assignment == format!("{}\n{}", a.id, r.resource_id))
        {
            self.allocation_details(ui, doc, a, row);
            self.assignment_distribution_control(ui, doc, a, row);
            crate::kit::row(ui, |ui| {
                if ui.add_enabled(sam_commands::require_cost_edit(doc).is_ok(),crate::kit::cmd("Costs")).with_disabled_hint("Costs require local data with resolved references.").clicked(){self.open_cost(Some(a.id.clone()),row.resource_id.clone(),row.actual_cost.clone());}
                if ui.add_enabled(sam_commands::require_cost_edit(doc).is_ok(),crate::kit::cmd("Pricing")).with_disabled_hint("Pricing requires local data with resolved references.").clicked(){self.open_assignment_pricing(&a.id,&row.resource_id);}
                if ui.add_enabled(guard.is_ok() && doc.source_xer.is_none(),crate::kit::cmd("Fixed Rate")).with_disabled_hint("Assignments in your own workspace only; the imported source file stays unchanged.").clicked() {
                    self.open_dialog(Dialog::AssignmentFixedRate {activity_id:a.id.clone(),resource_id:row.resource_id.clone(),enabled:row.fixed_units_per_hour.is_some(),rate:row.fixed_units_per_hour.clone().unwrap_or_default(),drives:row.drives_activity});
                }
                if ui.add_enabled(guard.is_ok() && doc.source_xer.is_none() && doc.input.activities.iter().all(|a|a.status == "not_started"),crate::kit::cmd("Preview Dates")).with_disabled_hint("Preview requires every activity Not Started, local assignments and resolved references.").with_hint("Use every saved assignment rate and explicit resource calendar for this activity. Missing or unsupported input is reported.").clicked() {
                    match serde_json::to_vec(doc).map_err(|e|e.to_string()).and_then(|bytes|sam_commands::preview_saved_resource_rates(&bytes,&a.id)) {
                        Ok(report)=>self.open_dialog(Dialog::SavedResourcePreview{report:Box::new(report)}),
                        Err(reason)=> {self.failure=true;self.message=reason;}
                    }
                }
                let derived_units = a.duration_type == "fixed_duration" && row.fixed_units_per_hour.is_some();
                if ui
.add_enabled(estimates && !derived_units, crate::kit::cmd("Edit Assignment"))
.with_disabled_hint(if derived_units {"Use Fixed Rate to update the planned and remaining units."} else {"Use Status > Edit progress to enter all assignment actual and remaining hours together."})
.clicked()
                {
                    self.open_dialog(Dialog::Assignment {
                        draft: Box::new(Draft::existing(&a.id, row)),
                    });
                }
                if ui
.add_enabled(guard.is_ok(), crate::kit::cmd("Remove Assignment"))
.clicked()
                {
                    self.open_dialog(Dialog::RemoveAssignment {
                        activity_id: a.id.clone(),
                        resource_id: row.resource_id.clone(),
                    });
                }
            });
            ui.small(trs(format!(
                "Saved fixed rate: {}. {}",
                row.fixed_units_per_hour
.as_ref()
.map(|v| crate::rate_display::units_per_time(v))
.unwrap_or_else(|| "not set".into()),
                if a.activity_type == "resource_dependent" {
                    "Used by Resource Dependent Schedule."
                } else if a.duration_type == "fixed_duration" {
                    "Original duration and this rate determine planned and remaining units."
                } else {
                    "Scenario input; not used by Task Dependent Schedule."
                }
)));
        }
        // The standard behaviour shows no hint under the grid when no assignment is selected.
    }
    /// The standard Resources grid (25.12): Resource ID Name ("EXCV.Excavation"), Price / Unit, Rate Type, Rate Source, Primary
    /// Resource (a box), Budgeted Units, Actual Units, Remaining Units, Remaining Units / Time and Role, in that order;
    /// units in the standard Units Format. A row click selects the assignment.
    ///
    /// double-click) opens it (Enter or
    /// leaving it commits, Escape cancels) and the value goes through the Resource Assignments window's own cell route
    /// (Budgeted and Remaining: the assignment edit; Actual: the progress form's cell command). Right-click on the grid
    /// offers SAM's whole progress form (Edit progress...), which the standard behaviour has no button for under the grid.
    fn assignment_grid(&mut self, ui: &mut egui::Ui, doc: &ProjectDocument, a: &Activity, rows: &[ResourceAssignment]) {
        const HEADINGS: [&str; 10] = [
            "Resource ID Name", "Price / Unit", "Rate Type", "Rate Source", "Primary Resource",
            "Budgeted Units", "Actual Units", "Remaining Units", "Remaining Units / Time", "Role",
        ];
        const BUDGETED: usize = 5;
        const ACTUAL: usize = 6;
        const REMAINING: usize = 7;
        let width = ui.available_width().max(700.);
        let weights = [16., 9., 10., 9., 8., 10., 9., 10., 11., 8.];
        let total: f32 = weights.iter().sum();
        let mut cols = vec![0.];
        for w in weights { let last = *cols.last().unwrap(); cols.push(last + width * w / total); }
        let header = crate::table::header(ui, width, 26., &cols, &HEADINGS);
        crate::grid_role::header_labels(ui, ("activity-resources-grid", a.id.as_str()), header, &cols, &HEADINGS);
        let rate_titles = crate::rate_display::rate_types();
        let cell_key = egui::Id::NULL.with(("activity-resources-units-cell", a.id.as_str()));
        let mut editing: Option<UnitsCell> = ui.data(|d| d.get_temp::<UnitsCell>(cell_key));
        if editing.as_ref().is_some_and(|e| !rows.iter().any(|r| r.resource_id == e.resource)) {
            editing = None;
        }
        let cells_editable = self.details_take_edits() && sam_commands::require_assignment_edit(doc, &a.id).is_ok();
        let progress_unavailable = self.assignment_progress_unavailable(doc, a);
        let mut finished: Option<Option<UnitsCell>> = None;
        let mut open_progress = false;
        let header_menu = ui.interact(header, egui::Id::NULL.with(("activity-resources-header", a.id.as_str())), egui::Sense::click());
        let progress_menu = |ui: &mut egui::Ui, open: &mut bool| {
            let button = ui.add_enabled(progress_unavailable.is_none(), crate::kit::cmd("Edit progress\u{2026}"));
            let button = match &progress_unavailable { Some(reason) => button.on_disabled_hover_text(told(reason.as_str())), None => button };
            if button.clicked() {
                *open = true;
                ui.close();
            }
        };
        header_menu.context_menu(|ui| progress_menu(ui, &mut open_progress));
        for (i, row) in rows.iter().enumerate() {
            let key = format!("{}\n{}", a.id, row.resource_id);
            let (rect, response) =
                crate::table::row(ui, width, 26., i, self.selected_assignment == key, false);
            response.context_menu(|ui| progress_menu(ui, &mut open_progress));
            let stored = |column: usize| match column {
                BUDGETED => row.planned_units_hours.clone(),
                ACTUAL => row.actual_units_hours.clone().unwrap_or_else(|| "0".into()),
                _ => row.remaining_units_hours.clone(),
            };
            // As in the standard grids: a click on a cell of the selected row (or a double-click) opens it.
            let second_click = response.clicked() && self.selected_assignment == key;
            if cells_editable && (response.double_clicked() || second_click) {
                if let Some(pos) = response.interact_pointer_pos() {
                    let x = pos.x - rect.left();
                    if let Some(column) = [BUDGETED, ACTUAL, REMAINING].into_iter().find(|&c| x >= cols[c] && x < cols[c + 1]) {
                        let text = crate::rate_display::units_for_edit(&stored(column));
                        editing = Some(UnitsCell { resource: row.resource_id.clone(), column, original: text.clone(), text, focused: false });
                    }
                }
            }
            let resource = doc.resource_directory.iter().find(|r| r.id == row.resource_id);
            let name = resource.map(|r| r.name.as_str()).unwrap_or("Unknown resource");
            // The standard behaviour shows no actual units as zero.
            let actual = crate::rate_display::units(row.actual_units_hours.as_deref().unwrap_or("0"));
            let price_type = row.pricing.as_ref().map_or(1, |p| p.price_type).clamp(1, 5);
            let rate_type = rate_titles[usize::from(price_type) - 1].clone();
            let rate_role = row.pricing.as_ref().and_then(|p| p.rate_role.clone());
            let own_price = row.pricing.as_ref().and_then(|p| p.override_price_per_hour.clone());
            let price = own_price.or_else(|| resource.and_then(|r| {
                r.dated_prices.last().and_then(|d| d.price_of_type(price_type).cloned()).or_else(|| r.flat_price_per_hour.clone().filter(|_| price_type == 1))
            }));
            let price_text = price.map(|m| format!("{}/h", crate::rate_display::money(&m.currency, &m.amount))).unwrap_or_default();
            const PRIMARY: usize = 4;
            let cells = [
                format!("{}.{}", row.resource_id, name),
                price_text,
                rate_type,
                if rate_role.is_some() { "Role".to_owned() } else { "Resource".to_owned() },
                String::new(),
                crate::rate_display::units(&row.planned_units_hours),
                actual,
                crate::rate_display::units(&row.remaining_units_hours),
                row.fixed_units_per_hour.as_deref().map(crate::rate_display::units_per_time).unwrap_or_default(),
                rate_role.unwrap_or_default(),
            ];
            for (column, text) in cells.iter().enumerate() {
                if let Some(cell) = editing.as_mut().filter(|e| e.resource == row.resource_id && e.column == column) {
                    let place = egui::Rect::from_min_max(
                        egui::pos2(rect.left() + cols[column] + 2., rect.top() + 2.),
                        egui::pos2(rect.left() + cols[column + 1] - 2., rect.bottom() - 2.),
);
                    let typed = ui
.put(place, egui::TextEdit::singleline(&mut cell.text))
.accessible_name(format!("{} {}", row.resource_id, HEADINGS[column]));
                    if !cell.focused {
                        typed.request_focus();
                        cell.focused = true;
                    } else if typed.lost_focus() {
                        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
                        finished = Some((!escape).then(|| cell.clone()));
                    }
                    continue;
                }
                if column == PRIMARY {
                    // The standard behaviour draws Primary Resource as a check box in the cell: ticking it makes this the activity's primary
                    // resource, clearing it leaves none (SAM's SetPrimaryResource, the Primary Resource dialog's command).
                    let cell = egui::Rect::from_min_max(
                        egui::pos2(rect.left() + cols[column] + 6., rect.top()),
                        egui::pos2(rect.left() + cols[column + 1] - 4., rect.bottom()),
);
                    let editable = sam_commands::require_resource_directory_edit(doc).is_ok() && (self.can_edit_project());
                    let mut on = row.primary;
                    let changed = ui
.put(cell, |ui: &mut egui::Ui| ui.add_enabled(editable, egui::Checkbox::without_text(&mut on)))
.accessible_name(trs(format!("{} Primary Resource", row.resource_id)))
.changed();
                    if changed {
                        let result = self
.apply(Command::SetPrimaryResource { activity_id: a.id.clone(), resource_id: on.then(|| row.resource_id.clone()) })
.map(|()| "Primary Resource changed. F10 commits.".to_owned());
                        self.report(result);
                    }
                    continue;
                }
                crate::table::cell(
                    ui,
                    rect,
                    cols[column] + 6.,
                    cols[column + 1] - 4.,
                    RichText::new(told(text.as_str())),
)
.with_hint(text.as_str());
            }
            if response.clicked() {
                self.selected_assignment = key;
            }
        }
        if let Some(done) = finished {
            editing = None;
            if let Some(cell) = done.filter(|c| c.text.trim() != c.original.trim()) {
                use sam_domain::planner_profiles::Column as P;
                let column = match cell.column { BUDGETED => P::PlannedUnits, ACTUAL => P::ActualUnits, _ => P::RemainingUnits };
                let result = self.commit_assignment_units(&a.id, &cell.resource, column, cell.text.trim());
                self.report(result);
            }
        }
        match &editing {
            Some(cell) => {
                ui.data_mut(|d| d.insert_temp(cell_key, cell.clone()));
            }
            None => {
                ui.data_mut(|d| d.remove_temp::<UnitsCell>(cell_key));
            }
        }
        if open_progress {
            self.open_assignment_progress(doc, a);
        }
    }
    fn allocation_details(
        &self,
        ui: &mut egui::Ui,
        doc: &ProjectDocument,
        a: &Activity,
        row: &ResourceAssignment,
) {
        let calculated = self
.session
.as_ref()
.and_then(|s| s.state().calculation.as_ref())
.and_then(|c| c.activities.iter().find(|r| r.key.activity == a.id))
.and_then(|r| r.values.get(RESULT_FIELD))
.and_then(|v| serde_json::from_str::<Vec<ResourceCalculation>>(v).ok())
.and_then(|rows| rows.into_iter().find(|r| r.resource_id == row.resource_id));
        if let Some(result) = calculated {
            if a.activity_type != "resource_dependent" {
                // The standard Budgeted and Remaining Units / Time in its Units/Time Format ("4h/d" or "50%"); the exact
                // fractions are in the hint.
                ui.label(trs(format!(
                    "{}: Budgeted Units / Time {} | Remaining Units / Time {}",
                    result.resource_id,
                    crate::rate_display::units_per_time(&result.planned_units_per_hour),
                    crate::rate_display::units_per_time(&result.remaining_units_per_hour)
))).with_hint(format!("Exact: {} h/h budgeted, {} h/h remaining. Budgeted uses Original Duration; remaining uses Remaining Duration. No availability check or leveling.", result.planned_units_per_hour, result.remaining_units_per_hour));
            }
            if a.status == "completed" {
                ui.label(tr("No remaining allocation (Finished)."));
            } else {
                ui.label(trs(format!(
                    "Remaining allocation: {} to {}",
                    crate::gantt::display_date_time(&result.start, false),
                    crate::gantt::display_date_time(&result.finish, false)
)));
            }
            if a.activity_type == "resource_dependent" {
                let late = self
.session
.as_ref()
.and_then(|s| s.state().calculation.as_ref())
.and_then(|c| c.activities.iter().find(|r| r.key.activity == a.id))
.and_then(|r| r.values.get(LATE_WINDOW_FIELD))
.and_then(|v| serde_json::from_str::<Vec<ResourceLateWindow>>(v).ok())
.and_then(|rows| rows.into_iter().find(|r| r.resource_id == row.resource_id));
                if let Some(late) = late {
                    ui.label(trs(format!("Late window: {} to {}",crate::gantt::display_date_time(&late.late_start,false),crate::gantt::display_date_time(&late.late_finish,false))))
.with_hint("Exact fixed rate on this resource calendar. Driving assignments set the dates; a nondriving one takes the activity dates. No availability check or leveling.");
                }
            }
        } else {
            match sam_commands::require_schedule_calculation(doc) {
                Ok(()) => {
                    ui.label(tr("Rates and allocation: not calculated. Run Schedule after editing."));
                }
                Err(reason) => {
                    ui.colored_label(CRITICAL, told(reason));
                }
            }
        }
    }
}
