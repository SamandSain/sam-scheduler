//! DECISIONS, "Same as in how it works; SAM keeps its own look").
//!
//! Project Leveling Priority, Check Out Status, Checked Out By, Date Checked Out and Project Web Site URL with Launch...;
//! Defaults the "Defaults for New Activities" and "Auto-numbering Defaults" boxes; Resources the "Assignment Defaults"
//! and "Resource Assignments" boxes; Settings the "Summarized Data", "Project Settings" and "Define Critical
//! Activities" boxes; Calculations the "Activities" and "Resource Assignments" boxes. Each field commits when its edit
//! is over (Enter, leaving it, a pick), as commits a field, through the Project Details form's own commands
//! (`Command::EditProjectRecord`, the schedule-settings command for Define Critical Activities, the Project ID rename
//! through Review Changes, `Command::SetActivityNumbering`), so SAM's rules decide and Review Changes lists the change
//! as the dialog sent it. A refused value is reported and the field shows the project's value again. The WBS window's
//! General and Earned Value tabs are edited the same way (below).
use crate::lang::{told, tr, trs, word};
use super::{Draft, Tab};
use crate::app::App;
use crate::menus::Body;
use crate::compat_fields::{self, Choice};
use eframe::egui;
use sam_domain::finance::EtcPolicy;
use sam_domain::project_record::{self, ProjectStatus, FISCAL_MONTHS};
use sam_domain::workspace::ProjectDocument;

/// The standard group box: a captioned frame (SAM's look).
pub(crate) fn group<R>(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    crate::layout::group_frame(ui)
.inner_margin(egui::Margin::symmetric(8, 6))
.show(ui, |ui| {
            ui.strong(told(title));
            ui.add_space(crate::layout::SP_XS);
            body(ui)
        })
.inner
}

/// A caption above its field, as lays out the General and Defaults tabs.
pub(crate) fn above<R>(ui: &mut egui::Ui, caption: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.vertical(|ui| {
        // SAM's dump: Project Issues' Date Identified 9 px wide and 255 tall, the WBS Anticipated Dates).
        ui.add(egui::Label::new(told(caption)).wrap_mode(egui::TextWrapMode::Extend));
        add(ui)
    })
.inner
}

/// The standard spin box (Project Leveling Priority, Summarize to WBS Level), committed as `compat_fields::commit_field` commits
/// text: the typed or dragged value is kept while `stored` is unchanged and returned once the edit is over.
pub(crate) fn commit_spinner(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash + std::fmt::Debug,
    stored: u32,
    range: std::ops::RangeInclusive<u32>,
    name: &str,
    enabled: bool,
) -> Option<u32> {
    let key = ui.make_persistent_id(("compat-commit-spinner", salt));
    let mut value = ui.data(|d| d.get_temp::<(u32, u32)>(key)).filter(|(_, s)| *s == stored).map_or(stored, |(v, _)| v);
    let response = ui
.add_enabled(enabled, egui::DragValue::new(&mut value).range(range).speed(0.1))
.accessible_name(told(name));
    let done = response.drag_stopped() || response.lost_focus() || (response.changed() && !response.dragged() && !response.has_focus());
    ui.data_mut(|d| {
        if done || value == stored {
            d.remove::<(u32, u32)>(key);
        } else {
            d.insert_temp(key, (value, stored));
        }
    });
    (done && value != stored).then_some(value)
}

/// A field with its "..." button (TCDBEditButton): the value in a box and a list to pick from beside it. Returns
/// the key picked, if any.
fn pick_field(ui: &mut egui::Ui, value: &str, name: &str, width: f32, enabled: bool, choices: impl FnOnce() -> Vec<(String, String)>) -> Option<String> {
    let mut picked = None;
    crate::kit::row(ui, |ui| {
        compat_fields::shown_field(ui, value, name, width);
        ui.add_enabled_ui(enabled, |ui| {
            ui.menu_button("...", |ui| {
                for (key, label) in choices() {
                    if ui.button(told(label)).clicked() {
                        picked = Some(key);
                        ui.close();
                    }
                }
            })
.response
.on_hover_text(trs(format!("Select {name}")));
        });
    });
    picked
}

/// The project's statuses as a list (label = key).
fn statuses() -> Vec<Choice> {
    ProjectStatus::ALL.iter().map(|s| Choice { key: s.label(), label: s.label() }).collect()
}

/// A WBS element's statuses as a list.
fn wbs_statuses() -> Vec<Choice> {
    sam_domain::wbs_details::WbsStatus::ALL.iter().map(|s| Choice { key: s.label(), label: s.label() }).collect()
}

fn months() -> Vec<Choice> {
    FISCAL_MONTHS.iter().map(|m| Choice { key: *m, label: *m }).collect()
}

/// The standard Rate Type list for new assignments.
const RATE_TYPES: [Choice; 5] = [
    Choice { key: "1", label: "Price / Unit" },
    Choice { key: "2", label: "Price / Unit2" },
    Choice { key: "3", label: "Price / Unit3" },
    Choice { key: "4", label: "Price / Unit4" },
    Choice { key: "5", label: "Price / Unit5" },
];

/// Default Price / Unit as the standard behaviour shows it in one box ("$0.00/h"): the price in the user's Currency format (the base
/// currency; fmtsweep) and its time unit.
fn price_shown(price: &str, unit: &str) -> String {
    let short = match unit {
        "Day" => "d",
        "Week" => "w",
        "Month" => "mo",
        "Year" => "y",
        _ => "h",
    };
    let price = if price.trim().is_empty() { String::new() } else { crate::rate_display::money(&crate::rate_display::base_currency(), price) };
    format!("{price}/{short}")
}

/// A typed Default Price / Unit: the price (a currency sign and separators dropped) and the time unit after "/" (kept
/// when none is typed).
fn price_typed(text: &str, unit: &str) -> (String, String) {
    let (price, per) = text.split_once('/').unwrap_or((text, ""));
    let price = crate::rate_display::amount_typed(price.trim());
    let unit = match per.trim().to_ascii_lowercase().as_str() {
        "h" | "hr" | "hour" => "Hour",
        "d" | "day" => "Day",
        "w" | "wk" | "week" => "Week",
        "mo" | "m" | "month" => "Month",
        "y" | "yr" | "year" => "Year",
        _ => unit,
    };
    (price, unit.to_owned())
}

impl App {
    /// One in-place change: the Project Details form of `d` with `change` applied, sent as its Apply sends it.
    fn commit_project(&mut self, d: &ProjectDocument, change: impl FnOnce(&mut Draft)) {
        let mut draft = Draft::new(d, Tab::General);
        change(&mut draft);
        let result = self.apply_details(&draft);
        self.report(result);
    }

    /// The Projects window's General tab for the open project, edited in place.
    pub(crate) fn project_general_in_place(&mut self, ui: &mut egui::Ui, d: &ProjectDocument, editable: bool) {
        let record = project_record::effective(d);
        let id = d.input.project.id.clone();
        // The Projects list knows the name; a shared project has no row of its own there with it.
        let manager = match record.responsible_managers.get("project").filter(|_| self.lan.active()) {
            Some(node) => crate::planner_table::manager_name(node, crate::obs_ui::known(self).as_ref()),
            None => self.planner_project_extra.get(&id).map(|e| e.manager.clone()).unwrap_or_default(),
        };
        let lock = self.store.as_ref().and_then(|s| s.project_lock(&id).ok().flatten())
.filter(|l| l.kind == sam_storage::locks::LockKind::CheckedOut);
        let url = record.web_site_url.clone().unwrap_or_default();
        crate::kit::row(ui, |ui| {
            above(ui, "Project ID", |ui| {
                // A new Project ID goes on its own to Review Changes, as the ID cell sends it.
                if let Some(new_id) = compat_fields::commit_field(ui, "project-details-id", &id, "Details Project ID", 120., editable) {
                    let result = self.rename_project(new_id.trim()).map(|()| format!("Project ID {}: Confirm in Review Changes.", new_id.trim()));
                    self.report(result);
                }
            });
            above(ui, "Project Name", |ui| {
                if let Some(name) = compat_fields::commit_field(ui, "project-details-name", &d.name, "Details Project Name", 390., editable) {
                    self.commit_project(d, |f| f.name = name);
                }
            });
        });
        ui.add_space(crate::layout::SP_SM);
        crate::kit::row(ui, |ui| {
            above(ui, "Status", |ui| {
                if let Some(label) = compat_fields::commit_choice(ui, "project-details-status", record.status.label(), &statuses(), "Details Status", 110., editable)
                    && let Some(status) = ProjectStatus::ALL.into_iter().find(|s| s.label() == label)
                {
                    self.commit_project(d, |f| f.status = status);
                }
            });
            above(ui, "Responsible Manager", |ui| {
                let app: &App = self;
                let picked = pick_field(ui, &manager, "Details Responsible Manager", 190., editable, || {
                    let mut out = vec![(String::new(), "(none)".to_owned())];
                    if let Ok(obs) = crate::obs_ui::load(app) {
                        for (depth, node) in obs.tree() {
                            let name = obs.nodes.get(&node).map(|n| n.name.clone()).unwrap_or_default();
                            out.push((node, format!("{}{name}", "  ".repeat(depth))));
                        }
                    }
                    out
                });
                if let Some(node) = picked {
                    self.commit_project(d, |f| {
                        if node.is_empty() { f.responsible_managers.remove("project"); } else { f.responsible_managers.insert("project".into(), node); }
                    });
                }
            });
            above(ui, "Project Leveling Priority", |ui| {
                if let Some(priority) = commit_spinner(ui, "project-details-priority", record.leveling_priority, 1..=100, "Project Leveling Priority", editable) {
                    self.commit_project(d, |f| f.priority = priority.to_string());
                }
            });
        });
        ui.add_space(crate::layout::SP_SM);
        // The standard behaviour greys the check-out fields (File > Check Out and Check In change them); SAM's lock keeps who holds the
        // project, not when, so Date Checked Out stays empty.
        crate::kit::row(ui, |ui| {
            above(ui, "Check Out Status", |ui| {
                let shown = if lock.is_some() { "Checked Out" } else { "Checked In" };
                // The 22.12 release's project row has the combo live: choosing the other value opens the
                // check-out / check-in window (File > Project Access), which reviews the change before anything moves.
                let mut open_access = false;
                egui::ComboBox::from_id_salt("project-details-checkout").selected_text(word(shown)).width(crate::kit::within(ui, 110.))
.show_ui(ui, |ui| {
                        for choice in ["Checked In", "Checked Out"] {
                            if ui.selectable_label(choice == shown, word(choice)).clicked() && choice != shown {
                                open_access = true;
                            }
                        }
                    }).response.accessible_name(tr("Details Check Out Status"));
                if open_access {
                    let ctx = ui.ctx().clone();
                    self.run(crate::menus::Cmd::ProjectAccess, &ctx);
                }
            });
            above(ui, "Checked Out By", |ui| compat_fields::shown_field(ui, lock.as_ref().map_or("", |l| l.holder.as_str()), "Details Checked Out By", 170.));
            above(ui, "Date Checked Out", |ui| compat_fields::shown_field(ui, "", "Details Date Checked Out", 120.));
        });
        ui.add_space(crate::layout::SP_SM);
        above(ui, "Project Web Site URL", |ui| {
            crate::kit::row(ui, |ui| {
                if let Some(typed) = compat_fields::commit_field(ui, "project-details-url", &url, "Project Web Site URL", 420., editable) {
                    self.commit_project(d, |f| f.web_site_url = typed.trim().to_owned());
                }
                // The 22.12 release's project row has Launch... enabled; with no address the click opens nothing.
                let launch = ui.add(egui::Button::new(tr("Launch...")));
                if launch.clicked() && !url.trim().is_empty() { ui.ctx().open_url(egui::OpenUrl::new_tab(url.trim())); }
            });
        });
        // The standard Financial Period Calendar box: the project's financial period calendar (Admin > Financial Period
        // Calendars gives a new project the default one; the project's Funding and Spending Plan use it).
        let calendar = sam_domain::finance::read(d).unwrap_or_default().into_iter().find_map(|r| match r {
            sam_domain::finance::Record::Calendar { name, .. } => Some(name),
            _ => None,
        });
        ui.add_space(crate::layout::SP_SM);
        above(ui, "Financial Period Calendar", |ui| compat_fields::shown_field(ui, calendar.as_deref().unwrap_or(""), "Details Financial Period Calendar", 200.));
    }

    /// The Projects window's General tab with an EPS row selected: the
    /// same layout as a project's, its first fields captioned EPS ID and EPS Name, the project-only fields greyed
    /// (Status Active, Project Leveling Priority 10, Check Out Status Checked In, Web Site URL and Launch...). EPS Name
    /// and Responsible Manager save in place through the EPS dialog's own changes (`apply_eps`, the OBS's EPS
    /// managers); the EPS ID changes in Enterprise > EPS, which re-keys its projects and children. The Projects
    /// window's top row, the root EPS ("Enterprise" / "All Initiatives" until renamed), has its EPS ID, EPS Name and
    /// Responsible Manager editable as the 25.12 release's root: the ID and name are the EPS
    /// directory's root (`rename_eps_root`), the manager the OBS's EPS manager under the root's own key.
    pub(crate) fn eps_general_in_place(&mut self, ui: &mut egui::Ui, eps: &str, caption: &str) {
        // The EPS directory the Projects window was built from (refresh_projects keeps it).
        let directory = Some(self.planner_eps.clone());
        let node = self.planner_eps.nodes.get(eps).cloned();
        let root = node.is_none() && eps == self.planner_eps.root_id();
        let key = if root { sam_domain::eps::ROOT_KEY } else { eps };
        let obs = self.store.as_ref().and_then(|s| s.obs().ok());
        let manager_id = obs.as_ref().and_then(|o| o.eps_managers.get(key).cloned()).unwrap_or_default();
        let manager = obs.as_ref().and_then(|o| o.nodes.get(&manager_id).map(|n| n.name.clone())).unwrap_or(manager_id);
        let editable = (node.is_some() || root) && !self.lan.active() && self.store.is_some();
        let mut result: Option<Result<String, String>> = None;
        crate::kit::row(ui, |ui| {
            above(ui, "EPS ID", |ui| {
                if !root {
                    compat_fields::shown_field(ui, eps, "Details EPS ID", 120.);
                    return;
                }
                if let Some(typed) = compat_fields::commit_field(ui, ("eps-details-root-id", eps), eps, "Details EPS ID", 120., editable)
                    && let Some(directory) = &directory
                {
                    let name = directory.root_name().to_owned();
                    result = Some(self.store.as_mut().ok_or_else(|| "The local workspace is closed.".to_owned())
.and_then(|s| s.rename_eps_root(directory.revision, &typed, &name))
.and_then(|saved| {
                            let id = saved.root_id().to_owned();
                            self.selected_project = id.clone();
                            self.refresh_projects().map(|()| format!("EPS ID of the root EPS saved as {id}."))
                        }));
                }
            });
            above(ui, "EPS Name", |ui| {
                let name = node.as_ref().map_or(caption, |n| n.name.as_str());
                let typed = compat_fields::commit_field(ui, ("eps-details-name", eps), name, "Details EPS Name", 390., editable);
                if root && let (Some(typed), Some(directory)) = (&typed, &directory) {
                    let id = directory.root_id().to_owned();
                    result = Some(self.store.as_mut().ok_or_else(|| "The local workspace is closed.".to_owned())
.and_then(|s| s.rename_eps_root(directory.revision, &id, typed))
.and_then(|_| self.refresh_projects().map(|()| "EPS Name of the root EPS saved.".to_owned())));
                }
                if let Some(typed) = typed
                    && let (Some(directory), Some(node)) = (&directory, &node)
                {
                    let typed = typed.trim().to_owned();
                    result = Some(if typed.is_empty() {
                        Err("Enter an EPS Name.".to_owned())
                    } else {
                        let mut change = sam_domain::eps::Change {
                            expected_revision: directory.revision,
                            nodes: Default::default(), placements: Default::default(),
                            remove_nodes: Vec::new(), remove_placements: Vec::new(), order: None,
                        };
                        change.nodes.insert(eps.to_owned(), sam_domain::eps::Node { name: typed, parent_source_id: node.parent_source_id.clone() });
                        match self.store.as_mut().ok_or_else(|| "The local workspace is closed.".to_owned()).and_then(|s| s.apply_eps(change)) {
                            Ok(_) => self.refresh_projects().map(|()| format!("EPS Name of {eps} saved.")),
                            Err(error) => Err(error),
                        }
                    });
                }
            });
        });
        ui.add_space(crate::layout::SP_SM);
        crate::kit::row(ui, |ui| {
            above(ui, "Status", |ui| {
                ui.add_enabled_ui(false, |ui| {
                    egui::ComboBox::from_id_salt(("eps-details-status", eps)).selected_text(tr("Active")).width(crate::kit::within(ui, 110.))
.show_ui(ui, |_| {}).response.accessible_name(tr("Details Status"));
                });
            });
            above(ui, "Responsible Manager", |ui| {
                let picked = pick_field(ui, &manager, "Details Responsible Manager", 190., editable && obs.is_some(), || {
                    let mut out = vec![(String::new(), "(none)".to_owned())];
                    if let Some(obs) = &obs {
                        for (depth, id) in obs.tree() {
                            let name = obs.nodes.get(&id).map(|n| n.name.clone()).unwrap_or_default();
                            out.push((id, format!("{}{name}", "  ".repeat(depth))));
                        }
                    }
                    out
                });
                if let (Some(node), Some(obs)) = (picked, &obs) {
                    let mut eps_managers = std::collections::BTreeMap::new();
                    // The root's manager is kept under the root's own key, so it stays when the root's ID changes.
                    eps_managers.insert(key.to_owned(), (!node.is_empty()).then_some(node));
                    let change = sam_domain::obs::Change { expected_revision: obs.revision, upsert: Default::default(), remove: Vec::new(), eps_managers };
                    result = Some(self.store.as_mut().ok_or_else(|| "The local workspace is closed.".to_owned())
.and_then(|s| s.apply_obs(&change)).map(|_| format!("Responsible Manager of EPS node {eps} saved.")));
                }
            });
            above(ui, "Project Leveling Priority", |ui| {
                let mut priority = 10u32;
                ui.add_enabled(false, egui::DragValue::new(&mut priority)).accessible_name(tr("Project Leveling Priority"));
            });
        });
        ui.add_space(crate::layout::SP_SM);
        crate::kit::row(ui, |ui| {
            above(ui, "Check Out Status", |ui| {
                ui.add_enabled_ui(false, |ui| {
                    egui::ComboBox::from_id_salt(("eps-details-checkout", eps)).selected_text(tr("Checked In")).width(crate::kit::within(ui, 110.))
.show_ui(ui, |_| {}).response.accessible_name(tr("Details Check Out Status"));
                });
            });
            above(ui, "Checked Out By", |ui| compat_fields::shown_field(ui, "", "Details Checked Out By", 170.));
            above(ui, "Date Checked Out", |ui| compat_fields::shown_field(ui, "", "Details Date Checked Out", 120.));
        });
        ui.add_space(crate::layout::SP_SM);
        above(ui, "Project Web Site URL", |ui| {
            crate::kit::row(ui, |ui| {
                compat_fields::shown_field(ui, "", "Project Web Site URL", 420.);
                ui.add_enabled(false, egui::Button::new(tr("Launch...")));
            });
        });
        ui.add_space(crate::layout::SP_SM);
        // The standard behaviour keeps the box's "..." beside it, greyed on an EPS row (capplan C04 c04-projects-general: TCDBEdit and a
        above(ui, "Financial Period Calendar", |ui| {
            crate::kit::row(ui, |ui| {
                compat_fields::shown_field(ui, "", "Details Financial Period Calendar", 200.);
                // Captioned "..." as the standard (its Responsible Manager "..." reads the same); nothing to pick on an EPS row.
                ui.add_enabled(false, egui::Button::new("...").min_size(egui::vec2(22., 20.)));
            });
        });
        if let Some(result) = result {
            self.report(result);
        }
    }

    /// The Defaults tab: Defaults for New Activities and Auto-numbering Defaults, edited in place.
    pub(crate) fn project_defaults_in_place(&mut self, ui: &mut egui::Ui, d: &ProjectDocument, editable: bool) {
        let record = project_record::effective(d);
        let defaults = &record.defaults;
        group(ui, "Defaults for New Activities", |ui| {
            crate::layout::form_grid("project-details-defaults").num_columns(4).show(ui, |ui| {
                ui.label(tr("Duration Type"));
                if let Some(kind) = compat_fields::commit_choice(ui, "project-details-duration-type", &defaults.duration_type, &compat_fields::DURATION_TYPES, "Default Duration Type", 180., editable) {
                    self.commit_project(d, |f| f.duration_type = kind);
                }
                ui.label(tr("Cost Account"));
                let accounts = Draft::new(d, Tab::Defaults).accounts;
                let shown = defaults.cost_account_id.as_ref().map(|id| accounts.iter().find(|(a, _)| a == id).map_or_else(|| id.clone(), |(a, n)| format!("{a}  {n}"))).unwrap_or_default();
                if let Some(account) = pick_field(ui, &shown, "Default Cost Account", 190., editable, || {
                    let mut out = vec![(String::new(), "None".to_owned())];
                    out.extend(accounts.iter().map(|(a, n)| (a.clone(), format!("{a}  {n}"))));
                    out
                }) {
                    self.commit_project(d, |f| f.cost_account_id = account);
                }
                ui.end_row();
                ui.label(tr("Percent Complete Type"));
                if let Some(kind) = compat_fields::commit_choice(ui, "project-details-percent-type", &defaults.percent_complete_type, &compat_fields::PERCENT_COMPLETE_TYPES, "Default Percent Complete Type", 180., editable) {
                    self.commit_project(d, |f| f.percent_complete_type = kind);
                }
                ui.label(tr("Calendar"));
                let own = d.input.calendar.id.clone();
                let calendar = defaults.calendar_id.clone().unwrap_or_else(|| own.clone());
                if let Some(chosen) = pick_field(ui, compat_fields::calendar_shown(&calendar), "Default Calendar", 190., editable, || {
                    d.input.calendars().map(|c| (c.id.clone(), compat_fields::calendar_shown(&c.id).to_owned())).collect()
                }) {
                    // The project's own calendar is kept as "no default" (the form's empty calendar).
                    self.commit_project(d, |f| f.calendar_id = if chosen == own { String::new() } else { chosen });
                }
                ui.end_row();
                ui.label(tr("Activity Type"));
                let types: Vec<Choice> = compat_fields::ACTIVITY_TYPES.iter().copied().filter(|c| project_record::ACTIVITY_TYPES.contains(&c.key)).collect();
                if let Some(kind) = compat_fields::commit_choice(ui, "project-details-activity-type", &defaults.activity_type, &types, "Default Activity Type", 180., editable) {
                    self.commit_project(d, |f| f.activity_type = kind);
                }
                ui.end_row();
            });
        });
        ui.add_space(crate::layout::SP_SM);
        group(ui, "Auto-numbering Defaults", |ui| {
            match sam_commands::activity_numbering_defaults(d) {
                Ok(numbering) => {
                    let mut changed = None;
                    crate::kit::row(ui, |ui| {
                        // The 25.12 release: three 86-wide boxes 110 apart.
                        ui.spacing_mut().item_spacing.x = 24.;
                        for (caption, value, which) in [("Activity ID Prefix", &numbering.prefix, 0), ("Activity ID Suffix", &numbering.base, 1), ("Increment", &numbering.step, 2)] {
                            above(ui, caption, |ui| {
                                if let Some(typed) = compat_fields::commit_field(ui, ("project-details-numbering", which), value, caption, 86., editable) {
                                    changed = Some((which, typed.trim().to_owned()));
                                }
                            });
                        }
                    });
                    if let Some((which, typed)) = changed {
                        let mut numbering = numbering.clone();
                        match which { 0 => numbering.prefix = typed, 1 => numbering.base = typed, _ => numbering.step = typed }
                        let result = self.apply(sam_commands::Command::SetActivityNumbering { numbering }).map(|()| "Auto-numbering defaults updated".to_owned());
                        self.report(result);
                    }
                }
                Err(error) => { ui.colored_label(crate::theme::CRITICAL, told(error)); }
            }
            let mut from_selected = record.options.id_from_selected;
            if ui.add_enabled(editable, egui::Checkbox::new(&mut from_selected, tr("Increment Activity ID based on selected activity"))).changed() {
                self.commit_project(d, |f| f.options.id_from_selected = from_selected);
            }
        });
    }

    /// date boxes). Schedule Dates: Project Planned Start and Must Finish By, Data Date and Finish, then Actual Start and
    /// Actual Finish; beside them the Anticipated Dates box. Planned Start and Data Date go through the Project Details
    /// command (`Command::ProjectDetails`, as the retired Project Details dialog sent them), Must Finish By through
    /// `Command::SetProjectMustFinishBy`, and the anticipated dates through `Command::SetWbsDetails` on the project's own
    /// WBS element (the standard behaviour keeps the project's anticipated dates there: XML writes them on the Project from the root WBS;
    /// `sam_domain::wbs_details`). Finish is the scheduled finish; Actual Start is the earliest activity actual start and
    /// Actual Finish the latest actual finish once every activity is finished: read only as expected.
    pub(crate) fn project_dates_in_place(&mut self, ui: &mut egui::Ui, d: &ProjectDocument, editable: bool) {
        use crate::date_picker::Kind;
        let project = &d.input.project;
        let finish = self.session.as_ref().and_then(|s| s.scheduled_finish()).unwrap_or_default().to_owned();
        let actual_start = d.input.activities.iter().filter_map(|a| a.actual_start.as_deref()).filter(|s| !s.is_empty()).min().unwrap_or("").to_owned();
        let all_finished = !d.input.activities.is_empty() && d.input.activities.iter().all(|a| a.actual_finish.as_deref().is_some_and(|f| !f.is_empty()));
        let actual_finish = if all_finished {
            d.input.activities.iter().filter_map(|a| a.actual_finish.as_deref()).max().unwrap_or("").to_owned()
        } else {
            String::new()
        };
        let shown = |date: &str| if date.is_empty() { String::new() } else { crate::gantt::display_date(date, false) };
        let root = d.input.wbs.iter().find(|w| w.parent.is_none()).map(|w| w.id.clone());
        let anticipated = root.as_deref().map(|id| sam_domain::wbs_details::of(d, id)).unwrap_or_default();
        let mut new_start = None;
        let mut new_data_date = None;
        let mut new_must_finish = None;
        let mut new_anticipated = None;
        crate::kit::beside(ui, |ui| {
            group(ui, "Schedule Dates", |ui| {
                crate::layout::form_grid("project-details-dates").num_columns(2).show(ui, |ui| {
                    above(ui, "Project Planned Start", |ui| {
                        new_start = compat_fields::commit_date(ui, "project-dates-start", &project.planned_start, "Project Planned Start", Kind::DateTime, editable, None);
                    });
                    above(ui, "Must Finish By", |ui| {
                        let stored = project.must_finish_by.clone().unwrap_or_default();
                        new_must_finish = compat_fields::commit_date(ui, "project-dates-must-finish", &stored, "Must Finish By", Kind::DateTime, editable, Some(&finish));
                    });
                    ui.end_row();
                    above(ui, "Data Date", |ui| {
                        new_data_date = compat_fields::commit_date(ui, "project-dates-data-date", &project.data_date, "Data Date", Kind::DateTime, editable, None);
                    });
                    above(ui, "Finish", |ui| compat_fields::shown_field(ui, &shown(&finish), "Finish", 132.));
                    ui.end_row();
                });
                ui.separator();
                crate::kit::row(ui, |ui| {
                    above(ui, "Actual Start", |ui| compat_fields::shown_field(ui, &shown(&actual_start), "Actual Start", 132.));
                    ui.add_space(crate::layout::SP_XL);
                    above(ui, "Actual Finish", |ui| compat_fields::shown_field(ui, &shown(&actual_finish), "Actual Finish", 132.));
                });
            });
            group(ui, "Anticipated Dates", |ui| {
                let open = root.is_some() && editable;
                above(ui, "Anticipated Start", |ui| {
                    let stored = anticipated.anticipated_start.clone().unwrap_or_default();
                    if let Some(date) = compat_fields::commit_date(ui, "project-anticipated-start", &stored, "Anticipated Start", Kind::DateTime, open, None) {
                        let date = Some(date.trim().to_owned()).filter(|t| !t.is_empty());
                        new_anticipated = Some(sam_domain::wbs_details::WbsDetails { anticipated_start: date, ..anticipated.clone() });
                    }
                });
                ui.add_space(crate::layout::SP_SM);
                above(ui, "Anticipated Finish", |ui| {
                    let stored = anticipated.anticipated_finish.clone().unwrap_or_default();
                    if let Some(date) = compat_fields::commit_date(ui, "project-anticipated-finish", &stored, "Anticipated Finish", Kind::DateTime, open, anticipated.anticipated_start.as_deref()) {
                        let date = Some(date.trim().to_owned()).filter(|t| !t.is_empty());
                        new_anticipated = Some(sam_domain::wbs_details::WbsDetails { anticipated_finish: date, ..new_anticipated.clone().unwrap_or_else(|| anticipated.clone()) });
                    }
                });
            });
        });
        if new_start.is_some() || new_data_date.is_some() {
            let planned_start = new_start.map_or_else(|| project.planned_start.clone(), |s| s.trim().to_owned());
            let data_date = new_data_date.map_or_else(|| project.data_date.clone(), |s| s.trim().to_owned());
            let result = self.apply(sam_commands::Command::ProjectDetails { name: d.name.clone(), planned_start, data_date })
.map(|()| "Project dates updated".to_owned());
            self.report(result);
        }
        if let Some(date) = new_must_finish {
            let date = Some(date.trim().to_owned()).filter(|t| !t.is_empty());
            let result = self.apply(sam_commands::Command::SetProjectMustFinishBy { date }).map(|()| "Must Finish By updated".to_owned());
            self.report(result);
        }
        if let (Some(changed), Some(root)) = (new_anticipated.filter(|n| *n != anticipated), root) {
            let result = self.apply(sam_commands::Command::SetWbsDetails { id: root, details: changed })
.map(|()| "Anticipated dates updated".to_owned());
            self.report(result);
        }
    }

    /// 25.12 C04 c04-wbs-notebook): the element's topics in a grid (Notebook Topic, Notes), the picked topic's notes in
    /// a box under it (committed when its edit is over), and Add (a new topic name) and Delete. Saved in the project
    /// record (`ProjectOptions::wbs_notebook`, keyed by the element's code) through the Project Details command, as the
    /// project's own notebook is; the XER writer puts them in WBSMEMO on the element.
    pub(crate) fn wbs_notebook_in_place(&mut self, ui: &mut egui::Ui, d: &ProjectDocument, wbs: &str, editable: bool) {
        use crate::grid_role::GridRole;
        use sam_domain::project_options::{wbs_notebook_key, NotebookTopic};
        let key = wbs_notebook_key(wbs);
        let topics: Vec<NotebookTopic> = project_record::effective(d).options.wbs_notebook.get(&key).cloned().unwrap_or_default();
        let pick_key = ui.make_persistent_id(("wbs-notebook-pick", wbs));
        let mut picked: Option<usize> = ui.data(|m| m.get_temp::<usize>(pick_key)).filter(|i| *i < topics.len());
        crate::layout::table_grid(("wbs-notebook", wbs)).num_columns(2).striped(true).min_col_width(140.).show(ui, |ui| {
            ui.strong(tr("Notebook Topic"));
            ui.strong(tr("Notes"));
            ui.end_row();
            for (i, topic) in topics.iter().enumerate() {
                if ui.selectable_label(picked == Some(i), topic.topic.as_str()).clicked() {
                    picked = Some(i);
                }
                let plain = sam_domain::rich_text::to_plain(&topic.html);
                ui.label(plain.lines().next().unwrap_or_default());
                ui.end_row();
            }
        }).as_grid(ui, "Notebook");
        let mut changed: Option<Vec<NotebookTopic>> = None;
        if let Some(i) = picked {
            let stored = sam_domain::rich_text::to_plain(&topics[i].html);
            let text_key = ui.make_persistent_id(("wbs-notebook-text", wbs, i));
            let mut text = ui.data(|m| m.get_temp::<(String, String)>(text_key)).filter(|(_, s)| *s == stored).map_or_else(|| stored.clone(), |(t, _)| t);
            let response = ui.add_enabled(editable, egui::TextEdit::multiline(&mut text).desired_rows(4).desired_width(crate::kit::within(ui, 520.))).accessible_name(tr("WBS notebook notes"));
            let done = response.lost_focus();
            ui.data_mut(|m| {
                if done || text == stored {
                    m.remove::<(String, String)>(text_key);
                } else {
                    m.insert_temp(text_key, (text.clone(), stored.clone()));
                }
            });
            if done && text != stored {
                let mut next = topics.clone();
                next[i].html = if text.trim().is_empty() { String::new() } else { sam_domain::rich_text::from_plain(&text) };
                changed = Some(next);
            }
        }
        let name_key = ui.make_persistent_id(("wbs-notebook-new", wbs));
        let mut name: String = ui.data(|m| m.get_temp::<String>(name_key)).unwrap_or_default();
        crate::kit::row(ui, |ui| {
            ui.add_enabled(editable, egui::TextEdit::singleline(&mut name).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM)).hint_text(tr("Notebook topic"))).accessible_name(tr("New notebook topic"));
            let fresh = !name.trim().is_empty() && !topics.iter().any(|t| t.topic.eq_ignore_ascii_case(name.trim()));
            if ui.add_enabled(editable && fresh, egui::Button::new(tr("Add"))).clicked() {
                let mut next = topics.clone();
                next.push(NotebookTopic { topic: name.trim().to_owned(), html: String::new() });
                picked = Some(next.len() - 1);
                changed = Some(next);
                name.clear();
            }
            if ui.add_enabled(editable && picked.is_some(), egui::Button::new(tr("Delete"))).clicked()
                && let Some(i) = picked
            {
                let mut next = topics.clone();
                next.remove(i);
                picked = None;
                changed = Some(next);
            }
        });
        ui.data_mut(|m| {
            m.insert_temp(name_key, name);
            match picked {
                Some(i) => {
                    m.insert_temp(pick_key, i);
                }
                None => m.remove::<usize>(pick_key),
            }
        });
        if let Some(next) = changed {
            self.commit_project(d, |f| {
                if next.is_empty() { f.options.wbs_notebook.remove(&key); } else { f.options.wbs_notebook.insert(key.clone(), next); }
            });
        }
    }

    /// The Resources, Settings and Calculations tabs, edited in place.
    pub(crate) fn project_switches_in_place(&mut self, ui: &mut egui::Ui, body: Body, d: &ProjectDocument, editable: bool) {
        let record = project_record::effective(d);
        let o = record.options.clone();
        match body {
            Body::Resources => {
                group(ui, "Assignment Defaults", |ui| {
                    above(ui, "Specify the default Rate Type for new assignments", |ui| {
                        let rate = record.default_rate_type.unwrap_or(1).clamp(1, 5).to_string();
                        if let Some(chosen) = compat_fields::commit_choice(ui, "project-details-rate-type", &rate, &RATE_TYPES, "Specify the default Rate Type for new assignments", 130., editable) {
                            let chosen: u8 = chosen.parse().unwrap_or(1);
                            self.commit_project(d, |f| f.default_rate_type = Some(chosen));
                        }
                    });
                    let mut drive = o.drive_dates_by_default;
                    if ui.add_enabled(editable, egui::Checkbox::new(&mut drive, tr("Drive activity dates by default"))).changed() {
                        self.commit_project(d, |f| f.options.drive_dates_by_default = drive);
                    }
                });
                ui.add_space(crate::layout::SP_SM);
                group(ui, "Resource Assignments", |ui| {
                    let mut multi = o.multi_assign;
                    if ui.add_enabled(editable, egui::Checkbox::new(&mut multi, tr("Resources can be assigned to the same activity more than once"))).changed() {
                        self.commit_project(d, |f| f.options.multi_assign = multi);
                    }
                });
            }
            Body::Settings => {
                crate::kit::beside(ui, |ui| {
                    group(ui, "Summarized Data", |ui| {
                        // SAM does not summarize: the date stays empty, as the standard does before a first Summarize.
                        above(ui, "Last Summarized On", |ui| compat_fields::shown_field(ui, "", "Last Summarized On", 120.));
                        above(ui, "Summarize to WBS Level", |ui| {
                            if let Some(level) = commit_spinner(ui, "project-details-summarize", o.summarize_to_level, 1..=u32::MAX, "Summarize to WBS Level", editable) {
                                self.commit_project(d, |f| f.options.summarize_to_level = level);
                            }
                        });
                    });
                    ui.vertical(|ui| {
                        group(ui, "Project Settings", |ui| {
                            crate::layout::form_grid("project-details-settings").num_columns(2).show(ui, |ui| {
                                ui.label(tr("Character for separating code fields for the WBS tree"));
                                if let Some(typed) = compat_fields::commit_field(ui, "project-details-separator", &o.code_separator, "Character for separating code fields for the WBS tree", 30., editable) {
                                    self.commit_project(d, |f| f.options.code_separator = typed);
                                }
                                ui.end_row();
                                ui.label(tr("Fiscal year begins on the 1st day of"));
                                let month = FISCAL_MONTHS[(record.fiscal_start_month.clamp(1, 12) - 1) as usize];
                                if let Some(chosen) = compat_fields::commit_choice(ui, "project-details-fiscal", month, &months(), "Fiscal year begins on the 1st day of", 110., editable)
                                    && let Some(i) = FISCAL_MONTHS.iter().position(|m| *m == chosen)
                                {
                                    self.commit_project(d, |f| f.fiscal_start_month = i as u32 + 1);
                                }
                                ui.end_row();
                            });
                            ui.label(tr("Baseline for earned value calculations"));
                            crate::kit::row(ui, |ui| {
                                let mut project = o.use_project_baseline;
                                let a = ui.add_enabled(editable, egui::RadioButton::new(project, tr("Project baseline")));
                                let b = ui.add_enabled(editable, egui::RadioButton::new(!project, tr("User's primary baseline")));
                                if a.clicked() { project = true; }
                                if b.clicked() { project = false; }
                                if project != o.use_project_baseline {
                                    self.commit_project(d, |f| f.options.use_project_baseline = project);
                                }
                            });
                        });
                        ui.add_space(crate::layout::SP_SM);
                        group(ui, "Define Critical Activities", |ui| self.critical_in_place(ui, d, editable));
                    });
                });
            }
            Body::Calculations => {
                crate::kit::beside(ui, |ui| {
                    group(ui, "Activities", |ui| {
                        crate::kit::row(ui, |ui| {
                            ui.label(tr("Default Price / Unit for activities without resource or role Price / Units"));
                            let shown = price_shown(&o.default_price_per_unit, &o.default_price_time_unit);
                            if let Some(typed) = compat_fields::commit_field(ui, "project-details-price", &shown, "Default Price / Unit for activities without resource or role Price / Units", 90., editable) {
                                let (price, unit) = price_typed(&typed, &o.default_price_time_unit);
                                self.commit_project(d, |f| {
                                    f.price = price;
                                    f.options.default_price_time_unit = unit;
                                });
                            }
                        });
                        let mut steps = o.percent_from_steps;
                        if ui.add_enabled(editable, egui::Checkbox::new(&mut steps, tr("Activity percent complete based on activity steps"))).changed() {
                            self.commit_project(d, |f| f.options.percent_from_steps = steps);
                        }
                        // asks before it links: ticking the box raises a Yes / No question; No leaves it unticked.
                        let asking_key = ui.make_persistent_id("project-details-link-budget-asking");
                        let asking = ui.data(|m| m.get_temp::<bool>(asking_key)).unwrap_or(false);
                        let mut linked = o.link_budget_at_completion || asking;
                        if ui.add_enabled(editable && !asking, egui::Checkbox::new(&mut linked, tr("Link Budget and At Completion for not started activities"))).changed() {
                            if linked {
                                ui.data_mut(|m| m.insert_temp(asking_key, true));
                            } else {
                                self.commit_project(d, |f| f.options.link_budget_at_completion = false);
                            }
                        }
                        if asking {
                            ui.label(tr("All of the Remaining Cost and Unit values for not started activities will be recalculated from the Budgeted Cost and Units. Do you wish to continue?"));
                            crate::kit::row(ui, |ui| {
                                if ui.button(tr("Yes")).clicked() {
                                    ui.data_mut(|m| m.remove::<bool>(asking_key));
                                    self.commit_project(d, |f| f.options.link_budget_at_completion = true);
                                }
                                if ui.button(tr("No")).clicked() { ui.data_mut(|m| m.remove::<bool>(asking_key)); }
                            });
                        }
                        // One PROJECT column (reset_planned_flag) as the standard radio pair.
                        let mut reset = o.reset_original_to_remaining;
                        let a = ui.add_enabled(editable, egui::RadioButton::new(reset, tr("Reset Original Duration and Units to Remaining")));
                        let b = ui.add_enabled(editable, egui::RadioButton::new(!reset, tr("Reset Remaining Duration and Units to Original")));
                        if a.clicked() { reset = true; }
                        if b.clicked() { reset = false; }
                        if reset != o.reset_original_to_remaining {
                            self.commit_project(d, |f| f.options.reset_original_to_remaining = reset);
                        }
                    });
                    group(ui, "Resource Assignments", |ui| {
                        ui.label(tr("When updating Actual Units or Cost"));
                        let mut add = record.add_actual_to_remaining;
                        let a = ui.add_enabled(editable, egui::RadioButton::new(add, tr("Add Actual to Remaining")));
                        let b = ui.add_enabled(editable, egui::RadioButton::new(!add, tr("Subtract Actual from At Completion")));
                        if a.clicked() { add = true; }
                        if b.clicked() { add = false; }
                        if add != record.add_actual_to_remaining {
                            self.commit_project(d, |f| f.add_actual_to_remaining = add);
                        }
                        type Switch = fn(&mut sam_domain::project_options::ProjectOptions) -> &mut bool;
                        let switches: [(&str, Switch); 3] = [
                            ("Recalculate Actual Units and Cost when duration % complete changes", |o| &mut o.recalc_actuals_on_percent),
                            ("Update units when costs change on resource assignments", |o| &mut o.update_units_on_cost),
                            ("Link actual to date and actual this period units and costs", |o| &mut o.link_actual_this_period),
                        ];
                        for (caption, field) in switches {
                            let mut current = o.clone();
                            let value = field(&mut current);
                            let mut ticked = *value;
                            if ui.add_enabled(editable, egui::Checkbox::new(&mut ticked, told(caption))).changed() {
                                self.commit_project(d, |f| *field(&mut f.options) = ticked);
                            }
                        }
                    });
                });
            }
            _ => {}
        }
    }

    /// Define Critical Activities: Total Float less than or equal to [a duration] or Longest Path, as the Settings tab
    /// shows them; sent as the Project Details form sends its schedule setting.
    fn critical_in_place(&mut self, ui: &mut egui::Ui, d: &ProjectDocument, editable: bool) {
        let longest = d.settings.critical_method == "longest_path";
        let mut method = d.settings.critical_method.clone();
        let mut hours = d.settings.critical_threshold_hours;
        let error_key = ui.make_persistent_id("project-details-threshold-error");
        crate::kit::row(ui, |ui| {
            if ui.add_enabled(editable, egui::RadioButton::new(!longest, tr("Total Float less than or equal to"))).clicked() {
                method = "total_float".into();
            }
            let shown = crate::rate_display::float_hours(i64::from(hours));
            if let Some(typed) = compat_fields::commit_field(ui, "project-details-threshold", &shown, "Total Float less than or equal to threshold", 70., editable && !longest) {
                let read = crate::rate_display::parse_signed_duration(&typed, None).and_then(|m| {
                    if m % 60 != 0 {
                        Err("The Total Float threshold is kept in whole hours.".to_owned())
                    } else {
                        i32::try_from(m / 60).map_err(|_| "The Total Float threshold is out of range.".to_owned())
                    }
                });
                match read {
                    Ok(h) => { hours = h; ui.data_mut(|m| m.remove::<String>(error_key)); }
                    Err(error) => { ui.data_mut(|m| m.insert_temp(error_key, error)); }
                }
            }
            if let Some(error) = ui.data(|m| m.get_temp::<String>(error_key)) {
                ui.colored_label(crate::theme::CRITICAL, told(error));
            }
        });
        if ui.add_enabled(editable, egui::RadioButton::new(longest, tr("Longest Path"))).clicked() {
            method = "longest_path".into();
        }
        if method != d.settings.critical_method || hours != d.settings.critical_threshold_hours {
            self.commit_project(d, |f| {
                f.settings.critical_method = method;
                f.settings.critical_threshold_hours = hours;
            });
        }
    }
}

/// The standard ETC techniques on the WBS Earned Value tab, in its order, with SAM's saved policy.
static ETC_RADIOS: [(EtcPolicy, &str); 4] = [
    (EtcPolicy::Remaining, "ETC = remaining cost for activity"),
    (EtcPolicy::BudgetRate, "PF = 1"),
    (EtcPolicy::InverseCpi, "PF = 1 / Cost Performance Index"),
    (EtcPolicy::InverseCpiSpi, "PF = 1 / (Cost Performance Index * Schedule Performance Index)"),
];

/// The standard performance percent complete techniques, with SAM's saved choice (wbs_controls::CHOICES).
const TECHNIQUE_RADIOS: [(&str, &str); 4] = [
    ("wbs_milestones", "WBS Milestones percent complete"),
    ("zero_hundred", "0/100"),
    ("fifty_fifty", "50/50"),
    ("custom_start", "Custom percent complete"),
];

impl App {
    /// as the WBS Code cell sends it), Status, Responsible Manager through the Project Details record, and WBS Category
    /// with its Select window; beside it the standard Anticipated Dates box. Status and the anticipated dates go through
    /// `Command::SetWbsDetails`; the project's own element shows the project's Status and changes it in Project
    /// Details, as the standard behaviour keeps one status for the project and its element. The project's own element is named by the
    /// project, so its code is not typed here.
    pub(crate) fn wbs_general_in_place(&mut self, ui: &mut egui::Ui, d: &ProjectDocument, w: &sam_domain::schedule::Wbs, editable: bool) {
        let name = d.wbs_names.get(&w.id).cloned().unwrap_or_default();
        let record = project_record::effective(d);
        let key = format!("wbs:{}", w.id);
        let manager_id = record.responsible_managers.get(&key).cloned();
        let obs = if manager_id.is_some() { crate::obs_ui::known(self) } else { None };
        let manager = manager_id.as_deref().map(|id| crate::planner_table::manager_name(id, obs.as_ref())).unwrap_or_default();
        let mut category = false;
        let details = sam_domain::wbs_details::of(d, &w.id);
        let mut new_details: Option<sam_domain::wbs_details::WbsDetails> = None;
        crate::kit::beside(ui, |ui| {
        group(ui, "General", |ui| {
            crate::kit::row(ui, |ui| {
                above(ui, "WBS Code", |ui| {
                    let code_editable = editable && w.parent.is_some();
                    if let Some(code) = compat_fields::commit_field(ui, ("wbs-details-code", w.id.as_str()), &w.id, "Details WBS Code", 160., code_editable) {
                        let edit = sam_commands::Command::EditWbs { id: code.trim().to_owned(), name: name.clone(), parent: w.parent.clone() };
                        let result = self.rename_wbs_with(&w.id, edit).map(|()| "WBS Code changed; every record naming it follows. Confirm in Review Changes.".to_owned());
                        if result.is_ok() { self.selected_wbs = code.trim().to_owned(); }
                        self.report(result);
                    }
                });
                above(ui, "WBS Name", |ui| {
                    if let Some(typed) = compat_fields::commit_field(ui, ("wbs-details-name", w.id.as_str()), &name, "Details WBS Name", 390., editable) {
                        let result = self.apply(sam_commands::Command::EditWbs { id: w.id.clone(), name: typed, parent: w.parent.clone() })
.map(|()| "WBS updated".to_owned());
                        self.report(result);
                    }
                });
            });
            ui.add_space(crate::layout::SP_SM);
            crate::kit::row(ui, |ui| {
                // The standard Status under WBS Code: the element's own, or the project's for the project's element.
                above(ui, "Status", |ui| {
                    if w.parent.is_none() {
                        if let Some(label) = compat_fields::commit_choice(ui, ("wbs-details-status", w.id.as_str()), record.status.label(), &statuses(), "Details WBS Status", 140., editable)
                            && let Some(status) = ProjectStatus::ALL.into_iter().find(|s| s.label() == label)
                        {
                            self.commit_project(d, |f| f.status = status);
                        }
                    } else if let Some(label) = compat_fields::commit_choice(ui, ("wbs-details-status", w.id.as_str()), details.status.label(), &wbs_statuses(), "Details WBS Status", 140., editable)
                        && let Some(status) = sam_domain::wbs_details::WbsStatus::from_label(&label)
                    {
                        new_details = Some(sam_domain::wbs_details::WbsDetails { status, ..details.clone() });
                    }
                });
                above(ui, "Responsible Manager", |ui| {
                    let app: &App = self;
                    let picked = pick_field(ui, &manager, "Details WBS Responsible Manager", 190., editable, || {
                        let mut out = vec![(String::new(), "(none)".to_owned())];
                        if let Ok(obs) = crate::obs_ui::load(app) {
                            for (depth, node) in obs.tree() {
                                let label = obs.nodes.get(&node).map(|n| n.name.clone()).unwrap_or_default();
                                out.push((node, format!("{}{label}", "  ".repeat(depth))));
                            }
                        }
                        out
                    });
                    if let Some(node) = picked {
                        let key = key.clone();
                        self.commit_project(d, |f| {
                            if node.is_empty() { f.responsible_managers.remove(&key); } else { f.responsible_managers.insert(key, node); }
                        });
                    }
                });
                // The standard WBS Category field with its Select window.
                above(ui, "WBS Category", |ui| {
                    crate::kit::row(ui, |ui| {
                        compat_fields::shown_field(ui, d.wbs_categories.get(&w.id).map(String::as_str).unwrap_or(""), "WBS Category", 160.);
                        category = compat_fields::lookup_button(ui, "Select WBS Category Value", editable);
                    });
                });
            });
        });
        // The standard Anticipated Dates box: Anticipated Start and Anticipated Finish, each with its calendar.
        group(ui, "Anticipated Dates", |ui| {
            use crate::date_picker::Kind;
            above(ui, "Anticipated Start", |ui| {
                let stored = details.anticipated_start.clone().unwrap_or_default();
                if let Some(date) = compat_fields::commit_date(ui, ("wbs-anticipated-start", w.id.as_str()), &stored, "Anticipated Start", Kind::DateTime, editable, None) {
                    let date = Some(date.trim().to_owned()).filter(|t| !t.is_empty());
                    new_details = Some(sam_domain::wbs_details::WbsDetails { anticipated_start: date, ..new_details.clone().unwrap_or_else(|| details.clone()) });
                }
            });
            ui.add_space(crate::layout::SP_SM);
            above(ui, "Anticipated Finish", |ui| {
                let stored = details.anticipated_finish.clone().unwrap_or_default();
                if let Some(date) = compat_fields::commit_date(ui, ("wbs-anticipated-finish", w.id.as_str()), &stored, "Anticipated Finish", Kind::DateTime, editable, details.anticipated_start.as_deref()) {
                    let date = Some(date.trim().to_owned()).filter(|t| !t.is_empty());
                    new_details = Some(sam_domain::wbs_details::WbsDetails { anticipated_finish: date, ..new_details.clone().unwrap_or_else(|| details.clone()) });
                }
            });
        });
        });
        if let Some(changed) = new_details.filter(|n| *n != details) {
            let result = self.apply(sam_commands::Command::SetWbsDetails { id: w.id.clone(), details: changed })
.map(|()| "WBS updated".to_owned());
            self.report(result);
        }
        if category { self.run(crate::menus::Cmd::WbsCategory, ui.ctx()); }
    }

    /// The WBS window's Earned Value tab, edited in place as the standard is: the technique for
    /// performance percent complete and for the Estimate to Complete, each saved at once through the WBS earned value
    /// record (`Command::EditFinance`), as the WBS Earned Value window saves it. "Use resource curves / future period
    /// buckets" is the standard check box under Activity percent complete: available
    /// while Activity percent complete is chosen, as the standard behaviour greys it otherwise.
    pub(crate) fn wbs_earned_value_in_place(&mut self, ui: &mut egui::Ui, d: &ProjectDocument, wbs: &str, editable: bool) {
        let rows = sam_domain::finance::read(d).unwrap_or_default();
        let saved = rows.iter().find_map(|r| match r {
            sam_domain::finance::Record::WbsTechnique { wbs_id, technique, etc } if wbs_id == wbs => {
                Some((crate::wbs_controls::choice_of(technique), etc.unwrap_or_default()))
            }
            _ => None,
        });
        let is_saved = saved.is_some();
        let ((choice, percent), etc) = saved.unwrap_or((("manual", String::new()), EtcPolicy::Remaining));
        let mut new_choice: Option<(String, String)> = None;
        let mut new_etc: Option<EtcPolicy> = None;
        crate::kit::beside(ui, |ui| {
            group(ui, "Technique for computing performance percent complete", |ui| {
                // Activity percent complete, with or without resource curves (one radio and its check box).
                let activity_percent = choice == "manual" || choice == "resource_curves";
                if ui.add_enabled(editable, egui::RadioButton::new(activity_percent, tr("Activity percent complete"))).clicked() && !activity_percent {
                    new_choice = Some(("manual".into(), String::new()));
                }
                crate::kit::row(ui, |ui| {
                    ui.add_space(crate::layout::SP_LG);
                    let mut curves = choice == "resource_curves";
                    if ui.add_enabled(editable && activity_percent, egui::Checkbox::new(&mut curves, tr("Use resource curves / future period buckets"))).changed() {
                        new_choice = Some((if curves { "resource_curves" } else { "manual" }.into(), String::new()));
                    }
                });
                for (key, caption) in TECHNIQUE_RADIOS {
                    crate::kit::row(ui, |ui| {
                        if ui.add_enabled(editable, egui::RadioButton::new(choice == key, told(caption))).clicked() && choice != key {
                            let start = if key == "custom_start" && percent.is_empty() { "0".to_owned() } else { percent.clone() };
                            new_choice = Some((key.to_owned(), start));
                        }
                        if key == "custom_start" {
                            let stored = percent.trim().parse::<f64>().map_or(0, |p| p.round().clamp(0., 100.) as u32);
                            // complete with it.
                            if let Some(value) = commit_spinner(ui, ("wbs-ev-custom", wbs), stored, 0..=100, "Custom percent complete value", editable) {
                                new_choice = Some(("custom_start".into(), value.to_string()));
                            }
                        }
                    });
                }
            });
            group(ui, "Technique for computing Estimate to Complete (ETC)", |ui| {
                let (first, factors) = ETC_RADIOS.split_at(1);
                let (policy, caption) = first[0];
                if ui.add_enabled(editable, egui::RadioButton::new(etc == policy, told(caption))).clicked() && etc != policy {
                    new_etc = Some(policy);
                }
                ui.label(tr("or"));
                ui.label(tr("ETC = PF * (Budget at Completion - Earned Value), where:"));
                for (policy, caption) in factors {
                    if ui.add_enabled(editable, egui::RadioButton::new(etc == *policy, told(*caption))).clicked() && etc != *policy {
                        new_etc = Some(*policy);
                    }
                }
                crate::kit::row(ui, |ui| {
                    let fixed = matches!(etc, EtcPolicy::Fixed { .. });
                    let shown = match etc { EtcPolicy::Fixed { hundredths } => format!("{}.{:02}", hundredths / 100, hundredths % 100), _ => String::new() };
                    if ui.add_enabled(editable, egui::RadioButton::new(fixed, tr("PF ="))).clicked() && !fixed {
                        new_etc = Some(EtcPolicy::Fixed { hundredths: 100 });
                    }
                    // The standard behaviour keeps the PF = box enabled whatever technique is chosen; a factor typed here chooses PF =.
                    if let Some(typed) = compat_fields::commit_field(ui, ("wbs-ev-factor", wbs), &shown, "PF = value", 70., editable) {
                        match crate::wbs_controls::completion_policy(EtcPolicy::Fixed { hundredths: 100 }, &typed) {
                            Ok(policy) => new_etc = Some(policy),
                            Err(error) => self.report(Err(error)),
                        }
                    }
                });
            });
        });
        if new_choice.is_some() || new_etc.is_some() {
            let (choice, percent) = new_choice.unwrap_or((choice.to_owned(), percent));
            let etc = new_etc.unwrap_or(etc);
            let result = crate::wbs_controls::technique_edit(wbs, &choice, &percent, etc, is_saved)
.and_then(|edit| self.apply(sam_commands::Command::EditFinance { edit }))
.map(|()| "WBS earned value technique saved.".to_owned());
            self.report(result);
        }
    }
}

impl App {
    /// The WBS window's WPs & Docs tab: the work products and documents assigned to
    /// the WBS element (Title, Status Code, Work Product) with Assign, Remove and Details... under the list. A document's
    /// WBS assignments are its own field (UI-07, `details.wbs_ids`), saved through the reviewed document command
    /// (`Command::EditActivityDetails`), as the project's Work Products and Documents list saves it.
    pub(crate) fn wbs_documents_in_place(&mut self, ui: &mut egui::Ui, d: &ProjectDocument, wbs: &str, editable: bool) {
        use crate::grid_role::GridRole;
        use sam_domain::activity_details::{Edit, Record};
        let rows = match sam_domain::activity_details::editable(d) {
            Ok(rows) => rows,
            Err(error) => {
                ui.colored_label(crate::theme::CRITICAL, told(error));
                return;
            }
        };
        let on_wbs = |r: &Record| matches!(r, Record::Document { details, .. } if details.wbs_ids.iter().any(|w| w == wbs));
        let assigned: Vec<&Record> = rows.iter().filter(|r| on_wbs(*r)).collect();
        let pick_key = ui.make_persistent_id(("wbs-doc-pick", wbs));
        let show_key = ui.make_persistent_id(("wbs-doc-details", wbs));
        let mut picked: Option<String> = ui.data(|m| m.get_temp::<String>(pick_key))
.filter(|id| assigned.iter().any(|r| matches!(r, Record::Document { id: d, .. } if d == id)));
        let mut show = ui.data(|m| m.get_temp::<bool>(show_key)).unwrap_or(false);
        crate::layout::table_grid(("wbs-documents", wbs)).striped(true).num_columns(3).show(ui, |ui| {
            for head in ["Title", "Status Code", "Work Product"] {
                ui.strong(head);
            }
            ui.end_row();
            for row in &assigned {
                let Record::Document { id, name, details, .. } = row else { continue };
                if ui.selectable_label(picked.as_ref() == Some(id), name.as_str()).clicked() {
                    picked = Some(id.clone());
                }
                ui.label(told(details.status.as_str()));
                ui.label(if details.work_product { tr("Yes") } else { "" });
                ui.end_row();
            }
        })
.as_grid(ui, "WPs & Docs");
        let mut change = None;
        crate::kit::row(ui, |ui| {
            let unassigned: Vec<&Record> = rows.iter().filter(|r| matches!(r, Record::Document { .. }) && !on_wbs(*r)).collect();
            // The standard Assign is enabled on any WBS row; with nothing left to assign its
            // list says so.
            ui.add_enabled_ui(editable, |ui| {
                ui.menu_button(tr("Assign"), |ui| {
                    if unassigned.is_empty() {
                        ui.add_enabled(false, egui::Button::new(tr("No work products or documents to assign")));
                    }
                    for row in &unassigned {
                        let Record::Document { id, name, .. } = row else { continue };
                        if ui.button(format!("{name} ({id})")).clicked() {
                            let mut record = (*row).clone();
                            if let Record::Document { details, .. } = &mut record {
                                details.wbs_ids.push(wbs.to_owned());
                            }
                            change = Some(Edit::Save { record, replace: true });
                            ui.close();
                        }
                    }
                });
            });
            if ui.add_enabled(editable && picked.is_some(), egui::Button::new(tr("Remove"))).on_hover_text(tr("Unassign the picked document from the WBS element")).clicked()
                && let Some(row) = assigned.iter().find(|r| matches!(r, Record::Document { id, .. } if Some(id) == picked.as_ref()))
            {
                let mut record = (*row).clone();
                if let Record::Document { details, .. } = &mut record {
                    details.wbs_ids.retain(|w| w != wbs);
                }
                change = Some(Edit::Save { record, replace: true });
            }
            if ui.add_enabled(picked.is_some(), egui::Button::new(tr("Details..."))).clicked() {
                show = !show;
            }
        });
        // Details...: the picked document's fields (the project's Work Products and Documents list edits them).
        if show && let Some(Record::Document { id, name, author, reference_number, details, .. }) = assigned.iter().copied().find(|r| matches!(r, Record::Document { id, .. } if Some(id) == picked.as_ref())) {
            crate::layout::table_grid(("wbs-document-details", wbs)).num_columns(2).show(ui, |ui| {
                for (label, value) in [
                    ("Document ID", id.as_str()), ("Title", name.as_str()), ("Reference no.", reference_number.as_deref().unwrap_or_default()),
                    ("Version", details.version.as_str()), ("Author", author.as_deref().unwrap_or_default()),
                    ("Category", details.category.as_str()), ("Status", details.status.as_str()),
                ] {
                    ui.label(told(label));
                    ui.label(value);
                    ui.end_row();
                }
            });
        }
        ui.data_mut(|m| {
            if let Some(id) = &picked {
                m.insert_temp(pick_key, id.clone());
            } else {
                m.remove::<String>(pick_key);
            }
            m.insert_temp(show_key, show);
        });
        if let Some(edit) = change {
            let result = self.apply(sam_commands::Command::EditActivityDetails { edit }).map(|()| "Document change ready for review".to_owned());
            self.report(result);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_price_reads_and_shows_reference_one_box() {
        // In the base currency; the Currency format applies once User Preferences are loaded (fmtsweep).
        assert_eq!(price_shown("12.5", "Hour"), "USD 12.5/h");
        assert_eq!(price_shown("3", "Day"), "USD 3/d");
        assert_eq!(price_typed("$12.50/d", "Hour"), ("12.50".to_owned(), "Day".to_owned()));
        assert_eq!(price_typed("7", "Week"), ("7".to_owned(), "Week".to_owned()));
        assert_eq!(price_typed("1,000.00/mo", "Hour"), ("1000.00".to_owned(), "Month".to_owned()));
    }
}
