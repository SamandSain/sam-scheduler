use crate::lang::{told, tr, trs, word};
use crate::theme::HintResponse;
use crate::{app::App, dialogs::Dialog, theme::*};
use eframe::egui::{self, RichText};
use crate::grid_role::GridRole;
use sam_commands::Command;
use sam_domain::workspace::ResourceType;

pub const SCOPE: &str = "Edit the open project's resource directory here. Assign Labor and Nonlabor hours or Material quantities in Activities > Resources. Resource Details holds the calendar and parent. Units & Prices holds capacity and rates.";
pub const CALENDAR_NOTICE: &str = "Not assigned means no resource calendar. Task Dependent uses the activity calendar. Resource Dependent uses each assigned resource's calendar.";

#[derive(Debug)]
pub struct Draft {
    pub existing: bool,
    /// The Resource ID the dialog opened with (empty for a new resource): a different `id` renames it.
    pub original: String,
    pub id: String,
    pub name: String,
    pub resource_type: ResourceType,
}
pub fn form(ui: &mut egui::Ui, d: &mut Draft) -> (Option<Command>, bool) {
    let mut command = None;
    let mut cancel = false;
    crate::theme::heading(ui, if d.existing {
        "Edit Resource"
    } else {
        "Add Resource"
    });
    crate::theme::strong(ui, tr("General"));
    crate::kit::row(ui, |ui| {
        let label = ui.label(tr("Resource ID"));
        // The 25.12 release help, "General tab - Resource Details": "You can type a new ID".
        ui.add(egui::TextEdit::singleline(&mut d.id).desired_width(crate::kit::within(ui, crate::layout::W_LONG)))
.labelled_by(label.id);
    });
    crate::kit::row(ui, |ui| {
        let label = ui.label(tr("Resource Name"));
        ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(crate::kit::within(ui, crate::layout::W_LONG)))
.labelled_by(label.id);
    });
    crate::theme::strong(ui, tr("Details"));
    crate::kit::row(ui, |ui| {
        ui.label(tr("Resource Type"));
        for kind in [
            ResourceType::Labor,
            ResourceType::Nonlabor,
            ResourceType::Material,
        ] {
            ui.radio_value(&mut d.resource_type, kind, told(kind.label()));
        }
    });
    ui.label(told(SCOPE));
    if d.resource_type == ResourceType::Material {
        ui.small(
            tr("Set the base unit and prices in Units & Prices before adding Material assignments."),
);
    }
    ui.small(
        tr("A new Resource ID carries to every record that names the resource (assignments, prices, codes, fields, issues). Apply makes the changes; Commit saves the project."),
);
    crate::kit::rule(ui);
    crate::kit::row(ui, |ui| {
        if ui.add(crate::kit::cmd("Apply")).clicked() {
            command = Some(if d.existing {
                Command::EditResource {
                    id: d.id.clone(),
                    name: d.name.clone(),
                    resource_type: d.resource_type,
                }
            } else {
                Command::AddResource {
                    id: d.id.clone(),
                    name: d.name.clone(),
                    resource_type: d.resource_type,
                }
            });
        }
        cancel = crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
    });
    (command, cancel)
}
impl App {
    pub fn edit_resource(&mut self, existing: bool) {
        let Some(session) = &self.session else {
            return;
        };
        if let Err(error) = sam_commands::require_resource_directory_edit(session.document()) {
            self.report(Err(error));
            return;
        }
        let draft = if existing {
            let Some(r) = session
.document()
.resource_directory
.iter()
.find(|r| r.id == self.selected_resource)
            else {
                return;
            };
            Draft {
                existing,
                original: r.id.clone(),
                id: r.id.clone(),
                name: r.name.clone(),
                resource_type: r.resource_type,
            }
        } else {
            Draft {
                existing,
                original: String::new(),
                id: String::new(),
                name: String::new(),
                resource_type: ResourceType::Labor,
            }
        };
        self.open_dialog(Dialog::Resource {
            draft: Box::new(draft),
        });
    }
    pub fn resource_table(&mut self, ui: &mut egui::Ui) {
        // The standard options bar button above the resource grid.
        let mut display = None;
        let details = self.details_visible;
        let bar = crate::kit::display_menu(ui, "Display: Current Project's Resources", |ui| {
            crate::gantt::resource_context_entries(ui, crate::menus::RESOURCE_OPTIONS_CONTEXT, &mut display, details, true);
        }).response;
        // The standard behaviour opens the same menu with a right-click on the bar (menus.rs RESOURCE_OPTIONS_CONTEXT: mnuRsrc on cmdOptBar); its own
        // popup id, as the Projects and WBS option bars have (r13-uiwalk2).
        egui::Popup::context_menu(&bar).id(bar.id.with("right-click-menu"))
.show(|ui| crate::gantt::resource_context_entries(ui, crate::menus::RESOURCE_OPTIONS_CONTEXT, &mut display, details, true));
        if let Some(cmd) = display {
            let ctx = ui.ctx().clone();
            self.run(cmd, &ctx);
        }
        let Some(session) = &self.session else {
            return;
        };
        let rows = sam_commands::resource_copy::view_directory(session.document());
        // The standard default Resources columns after Resource Type: Unit of Measure (a
        // material's base unit), Primary Role and Default Units / Time (the resource's units per time, in the Units/Time
        // Format of User Preferences).
        let extra = resource_columns(session.document());
        let code_filter = self.resource_code_filter.show(ui, session.document(), sam_domain::structure_codes::Subject::Resource);
        let guard = sam_commands::require_resource_directory_edit(session.document());
        if let Err(error) = &guard {
            ui.colored_label(CRITICAL, told(error));
        }
        let filter = self.filter.to_lowercase();
        let mut shown: Vec<_> = rows
.iter()
.filter(|r| {
                format!("{} {} {}", r.id, r.name, r.resource_type.label())
.to_lowercase()
.contains(&filter)
                    && code_filter.as_ref().is_none_or(|codes| codes.includes(&r.id))
            })
.collect();
        let grouped = code_filter.as_ref().filter(|codes| codes.group);
        if let Some(codes) = grouped {
            shown.sort_by_key(|r| codes.group_of(&r.id).0);
        }
        crate::kit::row(ui, |ui| {
            if ui
.add_enabled(guard.is_ok(), crate::kit::cmd("Add Resource"))
.clicked()
            {
                self.edit_resource(false);
            }
            let count = if rows.len() == 1 {
                "resource"
            } else {
                "resources"
            };
            ui.label(if shown.len() == rows.len() {
                format!("{} {count}", rows.len())
            } else {
                trs(format!("{} of {} {count}", shown.len(), rows.len()))
            });
        });
        if shown.is_empty() {
            ui.label(if rows.is_empty() {
                tr("No local resources. Add a resource to begin.")
            } else {
                tr("No resources match the current filters.")
            });
        }
        let width = ui.available_width();
        let fixed = 120. + 110. + 110. + 140. + 120.;
        let name_end = (width - fixed + 120.).max(240.);
        let grouped_cols = [0., width * 0.15, width * 0.15 + 110., name_end.max(width * 0.15 + 220.), name_end.max(width * 0.15 + 220.) + 110., name_end.max(width * 0.15 + 220.) + 220., name_end.max(width * 0.15 + 220.) + 360., width.max(name_end.max(width * 0.15 + 220.) + 480.)];
        let plain_cols = [0., 120., name_end, name_end + 110., name_end + 220., name_end + 360., width.max(name_end + 480.)];
        let (cols, headers): (&[f32], &[&str]) = if grouped.is_some() {
            (&grouped_cols, &["Code value", "Resource ID", "Resource Name", "Resource Type", "Unit of Measure", "Primary Role", "Default Units / Time"])
        } else {
            (&plain_cols, &["Resource ID", "Resource Name", "Resource Type", "Unit of Measure", "Primary Role", "Default Units / Time"])
        };
        let header = crate::table::header(
            ui,
            width,
            30.,
            cols,
            headers,
);
        // The column names are read by a screen reader as the standard grid headers are.
        crate::grid_role::header_labels(ui, "resource-directory-header", header, cols, headers);
        // The standard column headers carry the table's right-click menu.
        {
            let response = ui.interact(header, ui.scope_id().with("resource-header-menu"), egui::Sense::click()).accessible_name(tr("Column headers"));
            let mut context = None;
            response.context_menu(|ui| crate::gantt::resource_context_entries(ui, crate::menus::RESOURCE_CONTEXT, &mut context, self.details_visible, guard.is_ok()));
            if let Some(cmd) = context { self.run(cmd, ui.ctx()); }
        }
        ui.spacing_mut().item_spacing.y = 0.;
        // In-cell editing (cell_edit.rs): Resource Name and Resource Type edit in the table, as in the standard Resources window.
        use crate::cell_edit::{Column as K, Table as T};
        let columns = if grouped.is_some() {
            vec![K::ResourceCodeValue, K::ResourceId, K::ResourceName, K::ResourceType]
        } else {
            vec![K::ResourceId, K::ResourceName, K::ResourceType]
        };
        // The cells in-cell editing knows; the three columns after them are shown, not edited here.
        let editable = columns.len();
        let ctx = ui.ctx().clone();
        self.cells.get_mut(T::Resources).on_table(T::Resources, shown.iter().map(|r| r.id.clone()).collect(), columns, ctx.cumulative_pass_nr());
        let table = egui::ScrollArea::vertical()
.id_salt("resource-directory")
.auto_shrink([false, false])
.show_rows(ui, 28., shown.len(), |ui, range| {
                let top = ui.cursor().top() - range.start as f32 * 28.;
                if let Some(target) = self.cells.get_mut(T::Resources).scroll_to.take()
                    && let Some(at) = shown.iter().position(|r| r.id == target)
                {
                    ui.scroll_to_rect(egui::Rect::from_min_size(egui::pos2(ui.cursor().left(), top + at as f32 * 28.), egui::vec2(width, 28.)), None);
                }
                for i in range {
                    let r = shown[i];
                    let (rect, response) =
                        crate::table::row(ui, width, 28., i, r.id == self.selected_resource, false);
                    let group = grouped.map(|codes| codes.group_of(&r.id).1);
                    let (unit, primary, per_time) = extra.get(&r.id).cloned().unwrap_or_default();
                    for (column, text) in group.into_iter()
.chain([r.id.as_str(), r.name.as_str(), r.resource_type.label(), unit.as_str(), primary.as_str(), per_time.as_str()]).enumerate()
                    {
                        crate::table::cell(
                            ui,
                            rect,
                            cols[column] + 6.,
                            cols[column + 1] - 4.,
                            RichText::new(told(text)),
)
.with_hint(text);
                    }
                    {
                        let grid = self.cells.get_mut(T::Resources);
                        let cell_rect = |col: usize| egui::Rect::from_min_max(
                            egui::pos2(rect.left() + cols[col], rect.top()),
                            egui::pos2(rect.left() + cols[col + 1], rect.bottom()),
);
                        if (response.clicked() || response.double_clicked())
                            && let Some(p) = response.interact_pointer_pos()
                            && let Some(col) = crate::cell_edit::column_at(cols, rect.left(), p.x)
                            && col < editable
                        {
                            crate::cell_edit::click(grid, T::Resources, &r.id, col, response.double_clicked());
                        }
                        if let Some(col) = grid.editing.as_ref().filter(|e| e.row == r.id).map(|e| e.col) {
                            crate::cell_edit::editor(ui, grid, cell_rect(col), headers.get(col).copied().unwrap_or_default());
                        } else if grid.is_current(T::Resources, &r.id, grid.col) && grid.col < editable {
                            crate::cell_edit::outline(ui, cell_rect(grid.col));
                        }
                    }
                    let mut context = None;
                    response.context_menu(|ui| crate::gantt::resource_context_entries(ui, crate::menus::RESOURCE_CONTEXT, &mut context, self.details_visible, guard.is_ok()));
                    if response.clicked() || response.secondary_clicked() || context.is_some() {
                        self.selected_resource = r.id.clone();
                    }
                    if let Some(cmd) = context { self.run(cmd, ui.ctx()); }
                }
            });
        let blank_top = (table.inner_rect.top() + table.content_size.y - table.state.clamped_offset().y)
.max(table.inner_rect.top());
        if blank_top < table.inner_rect.bottom() {
            let blank = egui::Rect::from_min_max(
                egui::pos2(table.inner_rect.left(), blank_top), table.inner_rect.max,
);
            let response = ui.interact(blank, ui.scope_id().with("resource-directory-blank"), egui::Sense::click());
            let mut context = None;
            response.context_menu(|ui| crate::gantt::resource_context_entries(ui, crate::menus::RESOURCE_CONTEXT, &mut context, self.details_visible, guard.is_ok()));
            if let Some(cmd) = context { self.run(cmd, ui.ctx()); }
        }
        self.run_cells(&ctx, T::Resources);
    }
    pub fn resource_details(&mut self, ui: &mut egui::Ui) {
        crate::theme::strong(ui, tr("Resource Details"));
        let Some(s) = &self.session else {
            return;
        };
        let found = sam_commands::resource_copy::view_directory(s.document()).into_iter().find(|r| r.id == self.selected_resource);
        let selected = found.is_some();
        let r = found.unwrap_or_else(|| sam_domain::workspace::LocalResource {
            contact: None, active: None, dated_capacities: Vec::new(), capacity_units_per_hour: None, flat_price_per_hour: None,
            dated_prices: Vec::new(), mspdi_rates: None, overtime_factor: None, shift: None, parent_id: None, id: String::new(),
            name: String::new(), resource_type: ResourceType::Labor, calendar_id: None, notes: None,
        });
        let allowed = selected && sam_commands::require_resource_directory_edit(s.document()).is_ok();
        let (unit_of_measure, _, units_per_time) = resource_columns(s.document()).get(&r.id).cloned().unwrap_or_default();
        crate::kit::rule(ui);
        // Customize Resource Details (U2) may hide tabs for this session.
        let shown: Vec<bool> = crate::menus::RESOURCE_TABS.iter()
.map(|t| self.detail_tab_shown(crate::menus::Pane::Resources, t.caption)).collect();
        // The same boxed tabs as the Activities and Projects details (r19: Resources drew them as plain selectable words).
        let chosen = if shown.get(self.detail).copied().unwrap_or(false) { self.detail } else { shown.iter().position(|s| *s).unwrap_or(0) };
        crate::theme::tab_strip(ui, "resource-details-tabs", |ui| {
            for (i, tab) in crate::menus::RESOURCE_TABS.iter().enumerate() {
                if !shown[i] { continue; }
                if crate::theme::tab(ui, chosen == i, tab.caption).clicked() {
                    self.detail = i;
                }
            }
        });
        crate::kit::rule(ui);
        let index = if shown.get(self.detail).copied().unwrap_or(false) { self.detail } else { shown.iter().position(|s| *s).unwrap_or(0) };
        let body = crate::menus::RESOURCE_TABS.get(index).unwrap_or(&crate::menus::RESOURCE_TABS[0]).body;
        if !selected {
            // The tabs still switch; their fields are greyed (this Ui ends with the details pane).
            ui.disable();
        }
        let mut pick_shift = false;
        if body == crate::menus::Body::General {
            // The standard General tab: Employee ID, Title, Email Address, Office Phone and the Active check box,
            // saved together as one reviewed SetResourceGeneral.
            let held = r.contact.clone().unwrap_or_default();
            let held_active = r.active != Some(false);
            let key = ui.make_persistent_id(("resource-general-draft", r.id.clone()));
            let mut draft: (String, String, String, String, bool) = ui
.data_mut(|d| d.get_temp::<(String, String, String, String, bool)>(key))
.unwrap_or_else(|| (held.employee_id.clone(), held.title.clone(), held.email.clone(), held.office_phone.clone(), held_active));
            // One compact grid (ID and Name, Employee ID and Title, Email Address and Office Phone) and one line for
            // Active and Save General, so the General tab stays as short as the standard.
            let edit = |ui: &mut egui::Ui, label: &str, text: &mut String| {
                let caption = ui.label(told(label));
                ui.add_enabled(allowed, egui::TextEdit::singleline(text).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM))).labelled_by(caption.id);
            };
            let mut save = false;
            // Resource ID and Resource Name are edited in place, as the standard are: a new ID through the reviewed rename
            // (every record naming the resource follows), a new name through the resource edit.
            let mut renamed = None;
            let mut new_name = None;
            crate::layout::table_grid("resource-general").num_columns(4).show(ui, |ui| {
                ui.label(tr("Resource ID"));
                renamed = crate::compat_fields::commit_field(ui, ("resource-details-id", r.id.as_str()), &r.id, "Details Resource ID", 200., allowed);
                ui.label(tr("Resource Name"));
                new_name = crate::compat_fields::commit_field(ui, ("resource-details-name", r.id.as_str()), &r.name, "Details Resource Name", 200., allowed);
                ui.end_row();
                edit(ui, "Employee ID", &mut draft.0);
                edit(ui, "Title", &mut draft.1);
                ui.end_row();
                edit(ui, "Email Address", &mut draft.2);
                edit(ui, "Office Phone", &mut draft.3);
                ui.end_row();
                let changed = draft.0 != held.employee_id || draft.1 != held.title || draft.2 != held.email || draft.3 != held.office_phone || draft.4 != held_active;
                ui.add_enabled(allowed, egui::Checkbox::new(&mut draft.4, tr("Active")));
                ui.label("");
                save = ui.add_enabled(allowed && changed, crate::kit::cmd("Save General")).clicked();
                ui.end_row();
            });
            if let Some(new_id) = renamed {
                let new_id = new_id.trim().to_owned();
                let result = self.review_resource_changes(vec![Command::RenameResource { id: r.id.clone(), new_id: new_id.clone() }])
.map(|()| "Resource ID change ready: confirm it in Review Changes; every record naming the resource follows.".to_string());
                if result.is_ok() { self.selected_resource = new_id; }
                self.report(result);
            } else if let Some(name) = new_name {
                let result = self.apply(Command::EditResource { id: r.id.clone(), name, resource_type: r.resource_type })
.map(|()| "Resource applied. Commit saves the project.".to_string());
                self.report(result);
            } else if save {
                let result = self
.apply(Command::SetResourceGeneral {
                        resource_id: r.id.clone(),
                        active: draft.4,
                        employee_id: draft.0.clone(),
                        title: draft.1.clone(),
                        email: draft.2.clone(),
                        office_phone: draft.3.clone(),
                    })
.map(|()| "Resource General fields changed. Commit to keep them.".to_string());
                if result.is_ok() {
                    ui.data_mut(|d| d.remove_temp::<(String, String, String, String, bool)>(key));
                } else {
                    ui.data_mut(|d| d.insert_temp(key, draft.clone()));
                }
                self.report(result);
            } else {
                ui.data_mut(|d| d.insert_temp(key, draft));
            }
        } else if body == crate::menus::Body::UnitsAndPrices && r.resource_type == ResourceType::Material {
            self.material_spec_controls(ui, &r.id, allowed && (self.can_edit_project()));
        } else if body == crate::menus::Body::UnitsAndPrices {
            // The standard Units & Prices top row and rate grid: Shift Calendar with its "..."
            // (SAM's Shift window), the Shift spin box (which shift period the grid shows), then Effective Date, Max
            // Units / Time and Price / Unit: the shift's rates of that period, else the resource's dated prices.
            let catalog = sam_domain::shifts::catalog(s.document());
            let shift_name = r.shift.as_ref().map(|sh| catalog.iter().find(|c| c.id == sh.shift_id).map_or_else(|| sh.shift_id.clone(), |c| c.name.clone())).unwrap_or_default();
            let periods: Vec<u8> = r.shift.as_ref().map(|sh| {
                let mut starts: Vec<u8> = sh.rates.iter().map(|x| x.period_start).collect();
                starts.sort_unstable();
                starts.dedup();
                starts
            }).unwrap_or_default();
            let period_key = ui.make_persistent_id(("resource-shift-period", r.id.as_str()));
            let mut period: u32 = ui.data(|m| m.get_temp::<u32>(period_key)).unwrap_or(1).clamp(1, periods.len().max(1) as u32);
            let can_shift = allowed && (self.can_edit_project());
            crate::kit::row(ui, |ui| {
                ui.label(tr("Shift Calendar:"));
                crate::compat_fields::shown_field(ui, &shift_name, "Details Shift Calendar", 160.);
                pick_shift = crate::compat_fields::lookup_button(ui, "Select Shift Calendar", can_shift);
                ui.label(tr("Shift:"));
                // The standard behaviour keeps the Shift spin box live (value 1) with or without a shift calendar.
                ui.add(egui::DragValue::new(&mut period).range(1..=periods.len().max(1) as u32)).accessible_name(tr("Details Shift"));
            });
            ui.data_mut(|m| m.insert_temp(period_key, period));
            // The standard cells in the user's formats (fmtsweep): Effective Date in the Dates format, Max Units / Time in the
            // Units/Time Format, Price / Unit in the Currency format per hour.
            let money = |m: &sam_domain::costs::Money| format!("{}/h", crate::rate_display::money(&m.currency, &m.amount));
            let max = |v: &Option<String>| v.as_deref().map(crate::rate_display::units_per_time).unwrap_or_default();
            let rate_rows: Vec<[String; 3]> = match &r.shift {
                Some(sh) => {
                    let start = periods.get(period as usize - 1).copied();
                    sh.rates.iter().filter(|x| Some(x.period_start) == start)
.map(|x| [crate::rate_display::date(&x.effective), max(&x.max_units_per_hour), money(&x.price_per_hour)]).collect()
                }
                None => r.dated_prices.iter().map(|p| [crate::rate_display::date(&p.effective), max(&p.max_units_per_hour), money(&p.price_per_hour)]).collect(),
            };
            crate::layout::table_grid(("resource-rate-rows", r.id.as_str())).striped(true).num_columns(3).show(ui, |ui| {
                for head in ["Effective Date", "Max Units / Time", "Price / Unit"] {
                    crate::theme::strong(ui, head);
                }
                ui.end_row();
                for row in &rate_rows {
                    for cell in row {
                        ui.label(cell);
                    }
                    ui.end_row();
                }
            })
.as_grid(ui, "Units & Prices");
            ui.label(trs(format!(
                "Max units/time: {}",
                r.capacity_units_per_hour
.as_ref()
.map(|v| crate::rate_display::units_per_time(v))
.unwrap_or_else(|| "Not entered / unknown".into())
)));
            // The shift's periods with their price and Max Units/Time at the latest effective date (B28).
            if let Some(shift) = &r.shift {
                let catalog = sam_domain::shifts::catalog(s.document());
                let name = catalog.iter().find(|c| c.id == shift.shift_id).map_or(shift.shift_id.clone(), |c| format!("{} ({})", c.name, c.id));
                let latest = shift.rates.iter().map(|rate| rate.effective.as_str()).max().unwrap_or_default();
                ui.label(trs(format!("Shift: {name}, rates effective {}", crate::rate_display::date(latest))));
                crate::layout::table_grid("resource-shift-periods").striped(true).show(ui, |ui| {
                    crate::theme::strong(ui, tr("Period from"));
                    crate::theme::strong(ui, tr("Price / unit"));
                    crate::theme::strong(ui, tr("Max units/time"));
                    ui.end_row();
                    for rate in shift.rates.iter().filter(|rate| rate.effective == latest) {
                        ui.label(crate::rate_display::clock_hour(rate.period_start));
                        ui.label(format!("{}/h", crate::rate_display::money(&rate.price_per_hour.currency, &rate.price_per_hour.amount)));
                        ui.label(rate.max_units_per_hour.as_deref().map_or_else(|| "Not entered".to_string(), crate::rate_display::units_per_time));
                        ui.end_row();
                    }
                }).as_grid(ui, "Resource Shift Rates");
            }
            crate::kit::row(ui, |ui| {
                let local = selected
                    && sam_commands::require_capacity_edit(self.session.as_ref().unwrap().document())
.is_ok();
                if ui
.add_enabled(
                        local && r.resource_type != ResourceType::Material,
                        crate::kit::cmd("Edit Capacity"),
)
.clicked()
                {
                    self.open_dialog(Dialog::ResourceCapacity {
                        resource_id: r.id.clone(),
                        enabled: r.capacity_units_per_hour.is_some(),
                        value: r.capacity_units_per_hour.clone().unwrap_or_default(),
                    });
                }
                // A shared project edits shifts through the server's resource Preview (B28).
                if ui
.add_enabled(local && (self.can_edit_project()), crate::kit::cmd("Shift\u{2026}"))
.with_hint(crate::resource_shifts_ui::SCOPE)
.clicked()
                {
                    self.open_resource_shifts(&r.id.clone());
                }
                if ui
.add_enabled(local, crate::kit::cmd("Remaining Usage"))
.with_hint(sam_domain::resource_usage::SCOPE)
.clicked()
                {
                    self.open_resource_usage();
                }
                if ui
.add_enabled(!self.lan.group_active(), crate::kit::cmd("Usage Spreadsheet"))
.with_hint(sam_domain::usage_grid::SCOPE)
.clicked()
                {
                    self.open_usage_grid();
                }
                if ui
.add_enabled(!self.lan.group_active(), crate::kit::cmd("Usage Profile"))
.with_hint(sam_domain::usage_profile::SCOPE)
.clicked()
                {
                    self.open_usage_profile(&r.id.clone());
                }
                if ui
.add_enabled(local, crate::kit::cmd("Resource Curves"))
.with_hint(crate::curve_dictionary::SCOPE)
.clicked()
                {
                    self.open_curve_dictionary();
                }
            });
            ui.small(
                tr("Capacity uses the calendar in Details; absent calendar or capacity stays unknown."),
);

            ui.label(trs(format!(
                "Flat price per hour: {} | Dated prices: {}",
                crate::costs::label(r.flat_price_per_hour.as_ref()),
                r.dated_prices.len()
)));
            let cost_allowed = allowed
                && r.resource_type != ResourceType::Material
                && sam_commands::require_cost_edit(self.session.as_ref().unwrap().document())
.is_ok();
            crate::kit::row(ui, |ui| {
                if ui
.add_enabled(cost_allowed, crate::kit::cmd("Edit Price"))
.clicked()
                {
                    self.open_cost(None, r.id.clone(), r.flat_price_per_hour.clone());
                }
                if ui
.add_enabled(cost_allowed, crate::kit::cmd("Edit Dated Prices"))
.clicked()
                {
                    self.open_dated_prices(&r.id);
                }
                // The standard price-row buttons: both work in the dated prices dialog, which adds
                // and removes the rows.
                if ui.add_enabled(cost_allowed, crate::kit::cmd("Add")).clicked() {
                    self.open_dated_prices(&r.id);
                }
                if ui.add_enabled(cost_allowed && !r.dated_prices.is_empty(), crate::kit::cmd("Delete")).clicked() {
                    self.open_dated_prices(&r.id);
                }
            });
            ui.small(tr("Costs: Activities > Resources > Costs. Clear and Apply the current price mode before switching."));
            if pick_shift {
                self.open_resource_shifts(&r.id.clone());
            }
        } else if body == crate::menus::Body::ResourceDetails {
            // The standard Details fields: Unit of Measure, Currency, Calendar with its Select window and
            // Default Units / Time, in the standard boxes. SAM edits the unit in Units & Prices, the units per time with Edit
            // Capacity and the price's currency with Edit Price, so those boxes show the resource's values.
            let currency = r.flat_price_per_hour.as_ref().map(|m| m.currency.clone()).unwrap_or_default();
            let mut select_calendar = false;
            crate::layout::table_grid("resource-details").num_columns(2).show(ui, |ui| {
                field(ui, "Resource Type", r.resource_type.label());
                ui.label(tr("Unit of Measure"));
                crate::compat_fields::shown_field(ui, &unit_of_measure, "Details Unit of Measure", 200.);
                ui.end_row();
                ui.label(tr("Currency"));
                crate::compat_fields::shown_field(ui, &currency, "Details Currency", 200.);
                ui.end_row();
                ui.label(tr("Calendar"));
                crate::kit::row(ui, |ui| {
                    crate::compat_fields::shown_field(ui, sam_domain::calendars::display_name(r.calendar_id.as_deref().unwrap_or("")), "Details Resource Calendar", 200.);
                    select_calendar = crate::compat_fields::lookup_button(ui, "Select Calendar", allowed && r.resource_type != ResourceType::Material);
                });
                ui.end_row();
                ui.label(tr("Default Units / Time"));
                crate::compat_fields::shown_field(ui, &units_per_time, "Details Default Units / Time", 200.);
                ui.end_row();
            });
            if select_calendar
            {
                self.open_dialog(Dialog::AssignResourceCalendar {
                    resource_id: r.id.clone(),
                    calendar_id: r.calendar_id.clone().unwrap_or_default(),
                });
            }
            ui.small(told(CALENDAR_NOTICE));
            // Resource hierarchy (XER-ROLES-2, B29): the resource's parent in the resource directory.
            let others: Vec<String> = self.session.as_ref().map(|s| s.document().resource_directory.iter().filter(|x| x.id != r.id).map(|x| x.id.clone()).collect()).unwrap_or_default();
            let key = ui.make_persistent_id(("resource-parent", r.id.clone()));
            let mut parent: Option<String> = ui.data_mut(|d| d.get_temp::<Option<String>>(key)).unwrap_or_else(|| r.parent_id.clone());
            crate::kit::row(ui, |ui| {
                let caption = ui.label(tr("Parent resource"));
                egui::ComboBox::from_id_salt(("resource-parent-pick", r.id.clone())).selected_text(parent.clone().unwrap_or_else(|| "(none)".into())).show_ui(ui, |ui| {
                    ui.selectable_value(&mut parent, None, tr("(none)"));
                    for o in &others { ui.selectable_value(&mut parent, Some(o.clone()), word(o)); }
                }).response.labelled_by(caption.id);
                if ui.add_enabled(allowed && parent != r.parent_id, crate::kit::cmd("Set Parent")).clicked() && selected {
                    let result = self.apply(Command::SetResourceParent { resource_id: r.id.clone(), parent_id: parent.clone() })
.map(|()| "Resource parent changed. Commit to keep it.".to_string());
                    self.report(result);
                }
            });
            ui.data_mut(|d| d.insert_temp(key, parent));
            // The standard Details tab: the resource type (fixed once the resource exists), the calendar button
            // and the three check boxes the standard behaviour greys out here (Admin Preferences and the project's Calculations settings
            // govern them): SAM always computes actuals and costs from units, and overtime is allowed when the
            // resource has an overtime factor.
            crate::kit::row(ui, |ui| {
                ui.label(tr("Resource Type"));
                for kind in [ResourceType::Labor, ResourceType::Nonlabor, ResourceType::Material] {
                    ui.add_enabled(false, egui::RadioButton::new(r.resource_type == kind, told(kind.label())));
                }
            });
            if ui
.add_enabled(allowed && r.resource_type != ResourceType::Material, crate::kit::cmd("Create Personal Calendar"))
.on_hover_text(tr("Opens Calendars: add a Resource calendar marked personal, then select it with Select Calendar."))
.clicked()
            {
                self.run(crate::menus::Cmd::Calendars, &ui.ctx().clone());
            }
            ui.add_enabled(false, egui::Checkbox::new(&mut true, tr("Auto Compute Actuals")))
.on_disabled_hover_text(tr("SAM computes a resource's actuals from its activities' progress (Admin Preferences and the project's Calculations govern it)"));
            ui.add_enabled(false, egui::Checkbox::new(&mut true, tr("Calculate costs from units")))
.on_disabled_hover_text(tr("SAM always prices a resource's units at its rate"));
            ui.add_enabled(false, egui::Checkbox::new(&mut r.overtime_factor.is_some(), tr("Overtime Allowed")));
        } else if body == crate::menus::Body::Codes {
            // The standard Codes tab of a resource.
            self.resource_codes_tab(ui, &r.id);
        } else if body == crate::menus::Body::ResourceRoles {
            // The standard Roles tab of a resource.
            self.resource_roles_tab(ui, &r.id);
        } else if body == crate::menus::Body::UserDefinedFields {
            // The standard User Defined Fields tab: subject_udf_tab.rs.
            self.subject_udf_tab(ui, sam_domain::subject_udf::Subject::Resource, &r.id);
        } else if body == crate::menus::Body::ResourceNotes {
            let doc = s.document();
            if retains_compat_resources(ui, doc, s.revision()) {
                // N32: a resource's notes stay in the retained source and are read only when asked for here.
                let object = sam_commands::project_payload::Object::ResourceNotes { resource_id: r.id.clone() };
                crate::lan::large_text::retained_detail(ui, doc, s.revision(), object, "Read the source resource notes");
            } else {
                // Resource notes (X11): plain text with line breaks, kept from an MPX import (record 51) or typed here.
                // Save Notes stages SetResourceNotes through the same reviewed route as every resource edit. A
                // source that retains no resource records keeps its resources' notes here too.
                if doc.has_compat_source() {
                    ui.small(tr("This source file keeps no resource records; these notes are kept in SAM."));
                }
                let notes_key = ui.make_persistent_id(("resource-notes", r.id.clone()));
                let mut notes: String = ui.data_mut(|d| d.get_temp::<String>(notes_key)).unwrap_or_else(|| r.notes.clone().unwrap_or_default());
                ui.label(tr("Notes"));
                ui.add_enabled(allowed, egui::TextEdit::multiline(&mut notes).desired_rows(4).desired_width(f32::INFINITY));
                let saved = r.notes.clone().unwrap_or_default();
                if ui.add_enabled(allowed && notes != saved, crate::kit::cmd("Save Notes")).clicked() {
                    let text = (!notes.trim().is_empty()).then(|| notes.clone());
                    let result = self.apply(Command::SetResourceNotes { resource_id: r.id.clone(), notes: text })
.map(|()| "Resource notes changed. Commit to keep them.".to_string());
                    self.report(result);
                }
                ui.data_mut(|d| d.insert_temp(notes_key, notes));
            }
        }
        crate::kit::row(ui, |ui| {
            if ui
.add_enabled(allowed, crate::kit::cmd("Edit Resource"))
.clicked()
            {
                self.edit_resource(true);
            }
            if ui
.add_enabled(allowed, crate::kit::cmd("Delete Resource"))
.clicked()
            {
                self.open_dialog(Dialog::DeleteResource { id: r.id.clone() });
            }
        });
    }
}

/// Whether the open project is a source whose retained file holds resource records, so its Notes tab reads the
/// retained notes. Worked out once per project revision, because it parses the retained file. An unreadable source
/// counts as retaining them, so the retained read reports its own error.
fn retains_compat_resources(ui: &egui::Ui, doc: &sam_domain::workspace::ProjectDocument, revision: i64) -> bool {
    let Some(source) = doc.source_xer.as_ref().filter(|_| doc.has_compat_source()) else { return false };
    let key = egui::Id::unique(("retains-compat-resources", doc.input.project.id.as_str(), revision));
    if let Some(known) = ui.data_mut(|d| d.get_temp::<bool>(key)) {
        return known;
    }
    let known = sam_exchange::source_details::retains_resources(source).unwrap_or(true);
    ui.data_mut(|d| d.insert_temp(key, known));
    known
}

pub(super) fn exact_rows<const N: usize>(input: &str) -> impl Iterator<Item = Result<[&str; N], String>> {
    input.lines().filter(|line| !line.trim().is_empty()).map(|line| {
        line.split('|').map(str::trim).collect::<Vec<_>>().try_into()
.map_err(|_| format!("Expected {N} fields separated by | in {line:?}"))
    })
}

/// Each resource's Unit of Measure, Primary Role and Default Units / Time as the Resources table shows them (the standard
/// default columns; screenblk3).
fn resource_columns(doc: &sam_domain::workspace::ProjectDocument) -> std::collections::BTreeMap<String, (String, String, String)> {
    use sam_domain::resource_details::Record;
    let details = sam_commands::resource_copy::view_records(doc).unwrap_or_default();
    let role_name = |id: &str| {
        details.iter().find_map(|r| match r {
            Record::Role { id: role, name, .. } if role == id => Some(name.clone()),
            _ => None,
        })
    };
    sam_commands::resource_copy::view_directory(doc)
.iter()
.map(|r| {
            let unit = details
.iter()
.find_map(|d| match d {
                    Record::Material { resource_id, base_unit, .. } if *resource_id == r.id => Some(base_unit.clone()),
                    _ => None,
                })
.unwrap_or_default();
            let primary = details
.iter()
.find_map(|d| match d {
                    Record::PrimaryRole { resource_id, role_id } if *resource_id == r.id => Some(role_name(role_id).unwrap_or_else(|| role_id.clone())),
                    _ => None,
                })
.unwrap_or_default();
            let per_time = r.capacity_units_per_hour.as_deref().map(crate::rate_display::units_per_time).unwrap_or_default();
            (r.id.clone(), (unit, primary, per_time))
        })
.collect()
}

impl App {
    /// The standard Codes tab of a resource: the resource code types with the value this
    /// resource holds, Assign by choosing a value and Remove; each change is the reviewed codes command.
    fn resource_codes_tab(&mut self, ui: &mut egui::Ui, resource_id: &str) {
        use sam_commands::structure_codes::Change;
        use sam_domain::structure_codes::{Codes, Subject};
        let Some(s) = &self.session else { return };
        let codes = match Codes::read(s.document()) {
            Ok(codes) => codes,
            Err(e) => {
                ui.colored_label(CRITICAL, told(e));
                return;
            }
        };
        let types: Vec<_> = codes.types.iter().filter(|t| t.subject == Subject::Resource).cloned().collect();
        let held = |code: &str| codes.assignments.iter().find(|a| a.subject == Subject::Resource && a.subject_id == resource_id && a.code_id == code).map(|a| a.value_id.clone());
        let mut change: Option<Change> = None;
        // The standard behaviour draws the grid's headings over no rows when no resource code is defined (capplan C04 c04-resources-codes:
        crate::layout::table_grid(("resource-codes-tab", resource_id)).num_columns(3).striped(true).show(ui, |ui| {
            crate::theme::strong(ui, tr("Resource Code"));
            crate::theme::strong(ui, tr("Code Value"));
            crate::theme::strong(ui, "");
            ui.end_row();
            for t in &types {
                ui.label(&t.name);
                let current = held(&t.id);
                let shown = current.as_ref().and_then(|v| t.values.iter().find(|x| &x.id == v)).map_or_else(String::new, |v| format!("{} | {}", v.name, v.description));
                egui::ComboBox::from_id_salt(("resource-code-value", resource_id, t.id.as_str()))
.width(crate::kit::within(ui, 240.))
.selected_text(word(shown))
.show_ui(ui, |ui| {
                        for v in &t.values {
                            if ui.selectable_label(current.as_deref() == Some(v.id.as_str()), format!("{} | {}", v.name, v.description)).clicked() {
                                change = Some(Change::AssignCode { subject: Subject::Resource, subject_id: resource_id.to_owned(), code_id: t.id.clone(), value_id: v.id.clone(), replace: current.is_some() });
                            }
                        }
                    })
.response
.accessible_name(trs(format!("{} value", t.name)));
                if ui.add_enabled(current.is_some(), crate::kit::cmd("Remove")).accessible_name(trs(format!("Remove {}", t.name))).clicked() {
                    change = Some(Change::ClearCode { subject: Subject::Resource, subject_id: resource_id.to_owned(), code_id: t.id.clone() });
                }
                ui.end_row();
            }
        })
.as_grid(ui, "Resource Codes");
        if types.is_empty() {
            ui.label(tr("No resource codes are defined. Enterprise > Resource Codes adds them."));
        }
        if let Some(change) = change {
            let result = self.apply(sam_commands::Command::EditStructureCodes { changes: vec![change] }).map(|()| "Resource code change ready for review.".to_owned());
            self.report(result);
        }
    }

    /// The standard Roles tab of a resource: the roles the resource is qualified for with
    /// their proficiency and which one is primary; Assign adds a role, Remove takes the chosen one off. Each change is
    /// the reviewed resource-details command.
    fn resource_roles_tab(&mut self, ui: &mut egui::Ui, resource_id: &str) {
        use sam_domain::resource_details::{Edit, Proficiency, Record};
        let Some(s) = &self.session else { return };
        let details = match sam_commands::resource_copy::view_records(s.document()) {
            Ok(details) => details,
            Err(e) => {
                ui.colored_label(CRITICAL, told(e));
                return;
            }
        };
        let roles: Vec<(String, String)> = details.iter().filter_map(|d| match d {
            Record::Role { id, name, .. } => Some((id.clone(), name.clone())),
            _ => None,
        }).collect();
        let held: Vec<(String, Proficiency)> = details.iter().filter_map(|d| match d {
            Record::Qualification { resource_id: r, role_id, proficiency } if r == resource_id => Some((role_id.clone(), proficiency.clone())),
            _ => None,
        }).collect();
        let primary = details.iter().find_map(|d| match d {
            Record::PrimaryRole { resource_id: r, role_id } if r == resource_id => Some(role_id.clone()),
            _ => None,
        });
        let key = egui::Id::new(("resource-roles-tab", resource_id));
        let mut chosen = ui.ctx().data(|d| d.get_temp::<String>(key)).unwrap_or_default();
        let mut commands: Vec<sam_commands::Command> = vec![];
        let save = |record: Record, replace: bool| sam_commands::Command::EditResourceDetails { edit: Edit::Save { record, replace } };
        crate::kit::beside(ui, |ui| {
            crate::layout::table_grid(("resource-roles-grid", resource_id)).num_columns(4).striped(true).show(ui, |ui| {
                for title in ["Role ID", "Role Name", "Proficiency", "Primary Role"] {
                    crate::theme::strong(ui, told(title));
                }
                ui.end_row();
                for (role, proficiency) in &held {
                    if crate::file_grid::cell(ui, chosen == *role, role.as_str()).clicked() {
                        chosen = role.clone();
                    }
                    ui.label(roles.iter().find(|(id, _)| id == role).map_or("", |(_, n)| n.as_str()));
                    let mut level = proficiency.clone();
                    egui::ComboBox::from_id_salt(("resource-role-proficiency", resource_id, role.as_str()))
.selected_text(told(level.label()))
.show_ui(ui, |ui| {
                            for p in Proficiency::ALL {
                                let text = p.label();
                                ui.selectable_value(&mut level, p, told(text));
                            }
                        })
.response
.accessible_name(trs(format!("{role} proficiency")));
                    if level != *proficiency {
                        commands.push(save(Record::Qualification { resource_id: resource_id.to_owned(), role_id: role.clone(), proficiency: level }, true));
                    }
                    let mut is_primary = primary.as_deref() == Some(role.as_str());
                    if ui.checkbox(&mut is_primary, "").accessible_name(trs(format!("{role} primary role"))).changed() {
                        commands.push(if is_primary {
                            crate::roles::set_primary_command(resource_id, role, primary.is_some())
                        } else {
                            crate::roles::clear_primary_command(resource_id)
                        });
                    }
                    ui.end_row();
                }
            })
.as_grid(ui, "Roles");
            ui.vertical(|ui| {
                ui.menu_button(tr("Assign"), |ui| {
                    for (id, name) in roles.iter().filter(|(id, _)| !held.iter().any(|(h, _)| h == id)) {
                        if ui.button(format!("{id} | {name}")).clicked() {
                            commands.push(save(Record::Qualification { resource_id: resource_id.to_owned(), role_id: id.clone(), proficiency: Proficiency::Skilled }, false));
                            ui.close();
                        }
                    }
                });
                let can_remove = held.iter().any(|(h, _)| *h == chosen);
                if ui.add_enabled(can_remove, crate::kit::cmd("Remove")).clicked() {
                    if primary.as_deref() == Some(chosen.as_str()) {
                        commands.push(crate::roles::clear_primary_command(resource_id));
                    }
                    commands.push(sam_commands::Command::EditResourceDetails { edit: Edit::Remove { key: format!("qualification:{resource_id}:{chosen}") } });
                }
            });
        });
        ui.ctx().data_mut(|d| d.insert_temp(key, chosen));
        if held.is_empty() {
            ui.label(tr("No roles assigned. Assign adds one."));
        }
        if !commands.is_empty() {
            let result = self.review_resource_changes(commands).map(|()| "Role change ready to review.".to_owned());
            self.report(result);
        }
    }
}
