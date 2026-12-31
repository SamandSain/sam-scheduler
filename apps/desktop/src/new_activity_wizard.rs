//! ACTIVITIES-017: the New Activity wizard. Edit > Add (and the Add toolbar button) in the Activities
//! window opens it instead of the single Add Activity dialog when "Use New Activity Wizard" is on. Its pages are
//! The 25.12 release's: Activity Name, Work Breakdown Structure, Activity Type, Duration
//! Type, Assign Resources, Activity Units and Duration, Dependent Activities, More Details and Congratulations, each
//! with the standard sentence; behind the two Yes answers SAM's own Predecessors, Successors and Calendar pages stand until
//! The standard pages there are captured (all captured since: pages 11 to 16 below). Finish (on any page) sends the Add Activity dialog's own command followed by the
//! commands the Activity Calendar, Assign Resource and relationship dialogs use, and the Duration Type change after
//! the confirmed activity, so the activity equals a table-created one. On a local project the whole Finish is one
//! reviewed proposal (one Confirm, one Undo step); a shared project's later pages follow the server's approval. The step logic is in
//! `sam_commands::new_activity_wizard`.
//!
//! "Use New Activity Wizard" is a persisted preference (User Preferences > Assistance, read through
//! `rate_display::use_new_activity_wizard`), on by default as in the standard behaviour; the "Do not show this wizard again."
//! check box on each page sets it for this session and saves it to the local workspace's preferences.
use crate::lang::{told, tr, trs, word};
use crate::grid_role::CellWidth;
use crate::app::App;
use crate::theme::display_value;
use eframe::egui;
use crate::grid_role::GridRole;
use sam_commands::new_activity_wizard::{Draft, Step};
use sam_domain::workspace::ResourceType;

const RELATIONSHIP_TYPES: [&str; 4] = ["FS", "SS", "FF", "SF"];

impl App {
    /// Open the wizard for a new activity of the open project (a local or a shared one).
    pub fn open_new_activity_wizard(&mut self) {
        let Some(s) = &self.session else { return };
        let mut draft = Draft::start(s.document(), &self.selected_wbs, &self.project_root());
        // Page 13's Budgeted Cost is in the workspace's base currency (the standard base currency).
        let base = self.currency_dictionary().map(|d| d.base)
.or_else(|| self.store.as_ref().and_then(|w| w.currency_dictionary().ok()).map(|d| d.dictionary.base));
        if let Some(base) = base {
            draft.currency = base;
        }
        self.open_dialog(crate::dialogs::Dialog::NewActivityWizard { draft: Box::new(draft) });
    }

    /// The standard behaviour keeps "Do not show this wizard again." as the user's Assistance preference (the standard help: to use the wizard
    /// again, mark Use New Activity Wizard on the Assistance tab of User Preferences). With the local workspace it is
    /// saved at once through the preferences' own save route (revision-checked, digest-stored); with a shared project
    /// open the account's preferences are saved from Edit > User Preferences, so this session keeps the choice.
    fn remember_wizard_choice(&mut self, on: bool) {
        if self.lan.active() { return; }
        let Some(store) = self.store.as_mut() else { return };
        let Ok(saved) = store.user_preferences() else { return };
        if saved.settings.assistance.use_new_activity_wizard == on { return; }
        let mut settings = saved.settings.clone();
        settings.assistance.use_new_activity_wizard = on;
        let change = sam_domain::user_preferences::Change { expected_revision: saved.revision, settings };
        match store.apply_user_preferences(&change) {
            Ok(_) => crate::rate_display::refresh_from(store),
            Err(error) => self.message = format!("The wizard choice applies to this session only; it was not saved: {error}"),
        }
    }

    pub fn new_activity_wizard_body(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> (bool, Option<Result<String, String>>) {
        // The 25.12 release's wizard: the window "New Activity",
        // each page headed by its name, no step counter.
        // The window's title first (the standard title bar "New Activity"; SAM's dialogs are titled by their first heading,
        // INGEST section 5 Edit > Add), then the page's own heading in the standard large bold type. The page carries the standard page
        // number (its TPage index, `Step::compat_page`) for the screen dump's "Edit > Add > page <N>" records.
        crate::theme::heading(ui, "New Activity");
        crate::kit::rule(ui);
        let Some(doc) = self.session.as_ref().map(|s| s.document().clone()) else {
            ui.label(tr("Open a project to add activities."));
            return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
        };
        // The 25.12 release's pages: each page's sentence in the standard words, its field at the foot.
        let sentence = |ui: &mut egui::Ui, text: &str| {
            ui.label(told(text));
            ui.add_space(crate::layout::SP_XL);
        };
        let current = Step::ALL.iter().position(|step| *step == draft.step).unwrap_or(0);
        crate::dialogs::wizard_pages(ui, "new-activity", Step::ALL.len(), current, |ui, page| {
            let step = Step::ALL[page];
            ui.label(egui::RichText::new(told(step.label())).font(crate::theme::semibold(crate::theme::TITLE)));
            match step {
                Step::Id => {
                    // The standard "Activity Name" page: its sentence, then Activity ID and Activity Name ("New Activity" proposed).
                    sentence(ui, "Enter an Activity ID and Activity Name.  The Activity ID uniquely identifies the activity.");
                    let caption = ui.label(tr("Activity ID"));
                    ui.add_sized([crate::layout::W_SHORT, ui.spacing().interact_size.y], egui::TextEdit::singleline(&mut draft.id)).labelled_by(caption.id);
                    if let Some(error) = &draft.numbering_error {
                        ui.colored_label(crate::theme::CRITICAL, trs(format!("Auto-numbering unavailable: {error}")));
                    }
                    let caption = ui.label(tr("Activity Name"));
                    let name = ui.add_sized([crate::kit::within(ui, crate::layout::W_LONG), ui.spacing().interact_size.y], egui::TextEdit::singleline(&mut draft.name)).labelled_by(caption.id);
                    crate::kit::first_field(ui, &name);
                }
                Step::Wbs => {
                    sentence(ui, "Select a Work Breakdown Structure (WBS) element for this activity.\n\nThe WBS is a hierarchical arrangement of the products and services produced by a project. Project management responsibilities are assigned via the WBS.");
                    // The standard WBS field is a box with a "..." button that opens the WBS to pick from (TCDBEditButton).
                    let caption = ui.label(tr("WBS"));
                    let mut current = doc.wbs_names.get(&draft.wbs).map(|n| format!("{}  {}", draft.wbs, n)).unwrap_or_else(|| draft.wbs.clone());
                    crate::kit::row(ui, |ui| {
                        ui.add(egui::TextEdit::singleline(&mut current).interactive(false).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM))).labelled_by(caption.id);
                        ui.menu_button("...", |ui| {
                            for (id, name) in &doc.wbs_names {
                                if ui.selectable_label(draft.wbs == *id, format!("{id}  {name}")).clicked() {
                                    draft.wbs = id.clone();
                                    ui.close();
                                }
                            }
                        }).response.accessible_name(tr("Select WBS"));
                    });
                }
                Step::Type => {
                    sentence(ui, "Choose an Activity Type for this activity.\n\nUse Task Dependent for most activities.  Use Resource Dependent when the assigned resources' availability controls the activity schedule. Milestones are zero-duration activities which mark significant project events.  Level of Effort activities have durations which are driven by other activities.  Administration activities are examples of Level of Effort.");
                    let caption = ui.label(tr("Activity Type"));
                    let choices = draft.type_choices();
                    egui::ComboBox::from_id_salt("new-activity-wizard-type").selected_text(word(display_value(&draft.activity_type))).width(crate::kit::within(ui, 145.)).show_ui(ui, |ui| {
                        for t in choices {
                            ui.selectable_value(&mut draft.activity_type, t.clone(), word(display_value(&t)));
                        }
                    }).response.labelled_by(caption.id);
                }
                Step::DurationType => {
                    sentence(ui, "Choose a Duration Type for this activity.\n\nFixed Duration and Units/Time activities will take the same amount of time no matter what resources are assigned to it. Fixed Units activities require a fixed amount of work and will be finished faster if more resources are assigned. Fixed Units/Time activities have resources with fixed productivity output per time period.  Fixed Duration and Units activities indicate that neither the activity's duration nor units will change regardless of the number of resources assigned to the activity.");
                    let caption = ui.label(tr("Duration Type"));
                    let choices = draft.duration_type_choices();
                    egui::ComboBox::from_id_salt("new-activity-wizard-duration-type")
.selected_text(told(crate::project_fields_ui::duration_type_label(&draft.duration_type)))
.width(crate::kit::within(ui, 172.))
.show_ui(ui, |ui| {
                            for t in choices {
                                let label = crate::project_fields_ui::duration_type_label(&t).to_owned();
                                ui.selectable_value(&mut draft.duration_type, t, told(label));
                            }
                        })
.response
.labelled_by(caption.id);
                }
                Step::Resources => {
                    // The standard page 5: the Resource ID / Resource Name grid with Assign and Remove beneath it.
                    sentence(ui, "Assign one or more resources to this activity.");
                    let mut picked = None;
                    crate::layout::group_frame(ui).show(ui, |ui| {
                        crate::kit::set_min_size(ui, egui::vec2(460., 80.));
                        crate::layout::table_grid("new-activity-wizard-resources").num_columns(2).striped(true).min_col_width(100.).show(ui, |ui| {
                            crate::theme::strong(ui, tr("Resource ID"));
                            crate::theme::strong(ui, tr("Resource Name"));
                            ui.end_row();
                            for (i, row) in draft.resources.iter().enumerate() {
                                let name = doc.resource_directory.iter().find(|r| r.id == row.resource_id).map(|r| r.name.clone()).unwrap_or_default();
                                if crate::file_grid::cell(ui, draft.resource_selected == Some(i), row.resource_id.as_str()).clicked() {
                                    picked = Some(i);
                                }
                                ui.label(name);
                                ui.end_row();
                            }
                        }).as_grid(ui, "Resources");
                    });
                    if picked.is_some() {
                        draft.resource_selected = picked;
                    }
                    let available: Vec<(String, String)> = doc.resource_directory.iter()
.filter(|r| r.resource_type != ResourceType::Material && !draft.resources.iter().any(|a| a.resource_id == r.id))
.map(|r| (r.id.clone(), r.name.clone()))
.collect();
                    crate::kit::row(ui, |ui| {
                        // The standard Assign opens the resources to pick; SAM lists the project's Labor and Nonlabor resources.
                        ui.menu_button(tr("Assign"), |ui| {
                            for (id, name) in &available {
                                if ui.button(format!("{id}  {name}")).clicked() {
                                    draft.assign(id);
                                    ui.close();
                                }
                            }
                        });
                        if ui.add_enabled(draft.resource_selected.is_some(), crate::kit::cmd("Remove")).clicked() {
                            draft.remove_selected();
                        }
                    });
                }
                Step::Duration => {
                    // The standard page 6: High Labor Units, High Nonlabor Units and High Duration side by side.
                    sentence(ui, "Provide low and high estimates of activity Labor and Nonlabor Units.Labor Units and Nonlabor Units are the total work effort to be performed on this activity.  Duration, which is the amount of working time it will take to complete the activity, is calculated assuming that resources are working 8 hours per day.");
                    crate::kit::beside(ui, |ui| {
                        for (labor, caption) in [(true, "High Labor Units"), (false, "High Nonlabor Units")] {
                            ui.vertical(|ui| {
                                let label = ui.label(told(caption));
                                let assigned = draft.assigned_of_kind(&doc, labor);
                                match draft.units_row(&doc, labor) {
                                    // SAM keeps units on assignments: the one assigned resource of the kind takes them.
                                    Some(row) => {
                                        ui.add(egui::TextEdit::singleline(&mut row.planned_hours).desired_width(67.)).labelled_by(label.id);
                                    }
                                    // Several assigned: the units are each assignment's (rolls them up, read only).
                                    None if assigned > 1 => {
                                        let mut shown = "0".to_owned();
                                        ui.add_enabled(false, egui::TextEdit::singleline(&mut shown).desired_width(67.)).labelled_by(label.id)
.on_disabled_hover_text(tr("Several resources of this kind are assigned: edit each assignment's units in the Resources tab after Finish."));
                                    }
                                    // None assigned: The standard behaviour keeps the box live. A value other than 0 is refused on Next with the way to keep it.
                                    None => {
                                        ui.add(egui::TextEdit::singleline(draft.loose_units_mut(labor)).desired_width(67.)).labelled_by(label.id);
                                    }
                                }
                            });
                            ui.add_space(40.);
                        }
                        ui.vertical(|ui| {
                            let caption = ui.label(tr("High Duration"));
                            crate::compat_fields::hours_text(ui, "new-activity-wizard-duration", &mut draft.hours, false, [67., 20.]).labelled_by(caption.id);
                        });
                    });
                }
                Step::Relationships => {
                    sentence(ui, "Would you like to assign predecessor and successor activities?");
                    ui.radio_value(&mut draft.relationships, true, tr("Yes, I would like to configure relationships now."));
                    ui.radio_value(&mut draft.relationships, false, tr("No, continue."));
                }
                Step::Predecessors | Step::Successors => {
                    // The standard pages 11 and 12: Activity ID, Activity Name and Relationship Type, with Assign and Remove.
                    let successor = step == Step::Successors;
                    sentence(ui, if successor {
                        "Assign successors to this activity.\n\nSuccessor activities logically follow the current activity.  In most cases, successor activities cannot start until the current activity is completed."
                    } else {
                        "Assign predecessors to this activity.\n\nPredecessor activities logically precede the current activity.  In most cases, the current activity cannot start until predecessor activities are completed."
                    });
                    let mut picked = None;
                    let rows = if successor { &mut draft.successors } else { &mut draft.predecessors };
                    let selected = draft.row_selected;
                    crate::layout::group_frame(ui).show(ui, |ui| {
                        crate::kit::set_min_size(ui, egui::vec2(460., 80.));
                        crate::layout::table_grid(("new-activity-wizard-links", successor)).num_columns(3).striped(true).min_col_width(80.).show(ui, |ui| {
                            crate::theme::strong(ui, tr("Activity ID"));
                            crate::theme::strong(ui, tr("Activity Name"));
                            crate::theme::strong(ui, tr("Relationship Type"));
                            ui.end_row();
                            for (i, row) in rows.iter_mut().enumerate() {
                                if crate::file_grid::cell(ui, selected == Some(i), row.activity_id.as_str()).clicked() {
                                    picked = Some(i);
                                }
                                ui.label(doc.activity_names.get(&row.activity_id).cloned().unwrap_or_default());
                                egui::ComboBox::from_id_salt(("new-activity-wizard-link-type", successor, i)).selected_text(word(row.relationship_type.clone())).width(60.).show_ui(ui, |ui| {
                                    for t in RELATIONSHIP_TYPES { ui.selectable_value(&mut row.relationship_type, t.to_string(), told(t)); }
                                }).response.accessible_name(&trs(format!("{} Relationship Type", row.activity_id)));
                                ui.end_row();
                            }
                        }).as_grid(ui, if successor { "Successors" } else { "Predecessors" });
                    });
                    if picked.is_some() {
                        draft.row_selected = picked;
                    }
                    let listed: Vec<String> = if successor { &draft.successors } else { &draft.predecessors }.iter().map(|r| r.activity_id.clone()).collect();
                    let available: Vec<(String, String)> = doc.input.activities.iter()
.filter(|a| !listed.contains(&a.id))
.map(|a| (a.id.clone(), doc.activity_names.get(&a.id).cloned().unwrap_or_default()))
.collect();
                    crate::kit::row(ui, |ui| {
                        ui.menu_button(tr("Assign"), |ui| {
                            for (id, name) in &available {
                                if ui.button(format!("{id}  {name}")).clicked() {
                                    draft.assign_link(successor, id);
                                    ui.close();
                                }
                            }
                        });
                        if ui.add_enabled(draft.row_selected.is_some(), crate::kit::cmd("Remove")).clicked() {
                            draft.remove_row();
                        }
                    });
                }
                Step::MoreDetails => {
                    sentence(ui, "Would you like to configure more activity details?\n\nEach activity can be assigned:\n- Project Expenses\n- Activity Codes\n- Work Products and Documents");
                    ui.radio_value(&mut draft.more_details, true, tr("Yes, continue configuring activity information."));
                    ui.radio_value(&mut draft.more_details, false, tr("No, thanks."));
                }
                Step::Expenses => {
                    // The standard page 13: Expense Item and Budgeted Cost, with Add and Delete.
                    sentence(ui, "Add expenses to this activity.\n\nExpenses are one-time expenditures for non-resource items, such as materials, facilities, travel, overhead, and training.");
                    let mut picked = None;
                    let selected = draft.row_selected;
                    crate::layout::group_frame(ui).show(ui, |ui| {
                        crate::kit::set_min_size(ui, egui::vec2(460., 80.));
                        crate::layout::table_grid("new-activity-wizard-expenses").num_columns(3).striped(true).show(ui, |ui| {
                            ui.label("");
                            crate::theme::strong(ui, tr("Expense Item"));
                            crate::theme::strong(ui, trs(format!("Budgeted Cost ({})", draft.currency)));
                            ui.end_row();
                            for (i, row) in draft.expenses.iter_mut().enumerate() {
                                if crate::file_grid::cell(ui, selected == Some(i), format!("{}", i + 1)).clicked() {
                                    picked = Some(i);
                                }
                                ui.add(egui::TextEdit::singleline(&mut row.name).cell_width(crate::kit::within(ui, 220.))).accessible_name(&trs(format!("Expense Item {}", i + 1)));
                                ui.add(egui::TextEdit::singleline(&mut row.cost).cell_width(90.)).accessible_name(&trs(format!("Budgeted Cost {}", i + 1)));
                                ui.end_row();
                            }
                        }).as_grid(ui, "Expenses");
                    });
                    if picked.is_some() {
                        draft.row_selected = picked;
                    }
                    crate::kit::row(ui, |ui| {
                        if ui.add(crate::kit::cmd("Add")).clicked() {
                            draft.expenses.push(sam_commands::new_activity_wizard::ExpenseRow::default());
                            draft.row_selected = Some(draft.expenses.len() - 1);
                        }
                        if ui.add_enabled(draft.row_selected.is_some(), crate::kit::cmd("Delete")).clicked() {
                            draft.remove_row();
                        }
                    });
                }
                Step::ActivityCodes => {
                    // The standard page 15: Activity Code, Activity Code Value and Description, with Assign and Remove.
                    sentence(ui, "Assign activity codes to this activity.\n\nActivity codes allow you to classify and categorize activities according to your particular organization's and project's needs.");
                    let codes = sam_commands::activity_code_directory(&doc).unwrap_or_default();
                    let mut picked = None;
                    let selected = draft.row_selected;
                    crate::layout::group_frame(ui).show(ui, |ui| {
                        crate::kit::set_min_size(ui, egui::vec2(460., 80.));
                        crate::layout::table_grid("new-activity-wizard-codes").num_columns(3).striped(true).min_col_width(80.).show(ui, |ui| {
                            crate::theme::strong(ui, tr("Activity Code"));
                            crate::theme::strong(ui, tr("Activity Code Value"));
                            crate::theme::strong(ui, tr("Description"));
                            ui.end_row();
                            for (i, row) in draft.codes.iter().enumerate() {
                                let code = codes.iter().find(|c| c.id == row.code_id);
                                let value = code.and_then(|c| c.values.iter().find(|v| v.id == row.value_id));
                                if crate::file_grid::cell(ui, selected == Some(i), code.map(|c| c.name.clone()).unwrap_or_else(|| row.code_id.clone())).clicked() {
                                    picked = Some(i);
                                }
                                ui.label(value.map(|v| v.name.clone()).unwrap_or_else(|| row.value_id.clone()));
                                ui.label(value.map(|v| v.description.clone()).unwrap_or_default());
                                ui.end_row();
                            }
                        }).as_grid(ui, "Activity Codes");
                    });
                    if picked.is_some() {
                        draft.row_selected = picked;
                    }
                    crate::kit::row(ui, |ui| {
                        ui.menu_button(tr("Assign"), |ui| {
                            for code in &codes {
                                ui.menu_button(code.name.clone(), |ui| {
                                    for value in &code.values {
                                        if ui.button(format!("{}  {}", value.name, value.description)).clicked() {
                                            draft.assign_code(&code.id, &value.id);
                                            ui.close();
                                        }
                                    }
                                });
                            }
                        });
                        if ui.add_enabled(draft.row_selected.is_some(), crate::kit::cmd("Remove")).clicked() {
                            draft.remove_row();
                        }
                    });
                }
                Step::WorkProducts => {
                    // The standard page 16: Title and Work Product, with Assign and Remove.
                    sentence(ui, "Assign work products and documents to this activity.\n\nWork Products and Documents include reference documents which act as standards and guidelines for performing the work, or outputs or deliverables of an activity, such as design documents and testing plans.");
                    let documents: Vec<(String, String)> = sam_domain::activity_details::editable(&doc).unwrap_or_default().into_iter()
.filter_map(|r| match r { sam_domain::activity_details::Record::Document { id, name, .. } => Some((id, name)), _ => None })
.collect();
                    let mut picked = None;
                    let selected = draft.row_selected;
                    crate::layout::group_frame(ui).show(ui, |ui| {
                        crate::kit::set_min_size(ui, egui::vec2(460., 80.));
                        crate::layout::table_grid("new-activity-wizard-documents").num_columns(2).striped(true).min_col_width(80.).show(ui, |ui| {
                            crate::theme::strong(ui, tr("Title"));
                            crate::theme::strong(ui, tr("Work Product"));
                            ui.end_row();
                            for (i, id) in draft.documents.iter().enumerate() {
                                let title = documents.iter().find(|d| &d.0 == id).map(|d| d.1.clone()).unwrap_or_else(|| id.clone());
                                if crate::file_grid::cell(ui, selected == Some(i), title).clicked() {
                                    picked = Some(i);
                                }
                                ui.label(tr("No"));
                                ui.end_row();
                            }
                        }).as_grid(ui, "Work Products and Documents");
                    });
                    if picked.is_some() {
                        draft.row_selected = picked;
                    }
                    crate::kit::row(ui, |ui| {
                        let unassigned: Vec<(String, String)> = documents.iter().filter(|d| !draft.documents.contains(&d.0)).cloned().collect();
                        ui.menu_button(tr("Assign"), |ui| {
                            for (id, name) in &unassigned {
                                if ui.button(name.as_str()).clicked() {
                                    draft.assign_document(id);
                                    ui.close();
                                }
                            }
                        });
                        if ui.add_enabled(draft.row_selected.is_some(), crate::kit::cmd("Remove")).clicked() {
                            draft.remove_row();
                        }
                    });
                }
                Step::Review => {
                    // The standard last page (18). SAM adds the activity when Finish is pressed, on this page or any other.
                    ui.label(tr("You have successfully added a new activity.  You may update information for this activity at any time from the Activity Grid."));
                }
            }
        });
        ui.add_space(crate::layout::SP_SM);
        // The standard "Do not show this wizard again." (the inverse of User Preferences > Assistance > Use New Activity Wizard).
        let mut wizard_off = !self.use_new_activity_wizard.unwrap_or_else(crate::rate_display::use_new_activity_wizard);
        if ui.checkbox(&mut wizard_off, tr("Do not show this wizard again.")).changed() {
            self.use_new_activity_wizard = Some(!wizard_off);
            self.remember_wizard_choice(!wizard_off);
        }
        ui.add_space(crate::layout::SP_SM);
        crate::kit::rule(ui);
        // The standard buttons: Cancel at the left; Prev, Next and Finish at the right. Finish is open on every page: the pages
        // not visited keep their proposed values (the standard behaviour).
        // The one wizard footer: Finish is SAM's blue main button, Prev is greyed on the first page and Next on the last.
        let clicks = crate::dialogs::wizard_footer(ui, ("Prev", draft.previous_step().is_some()), draft.next_step().is_some(), Some(("Finish", true)), Some("Cancel"));
        let (back, next, finish, cancel) = (clicks.back, clicks.next, clicks.finish, clicks.cancel);
        if back {
            if let Some(previous) = draft.previous_step() {
                draft.step = previous;
                draft.row_selected = None;
                self.dialog_error = None;
            }
        }
        if next {
            match draft.check_step(draft.step, &doc) {
                Ok(()) => {
                    self.dialog_error = None;
                    if let Some(following) = draft.next_step() {
                        draft.step = following;
                        draft.row_selected = None;
                    }
                }
                Err(e) => self.dialog_error = Some(e),
            }
        }
        let mut outcome = None;
        if finish {
            outcome = Some(draft.check_step(Step::Review, &doc).and_then(|()| draft.network_changes()).and_then(|changes| {
                // Page 4's Duration Type, and the expenses, codes and documents of the Yes pages, ride after the confirmed
                // new activity, each through its own window's command (as the Add Activity dialog's Duration Type does).
                let steps = draft.follow_steps(&doc)?;
                let added = crate::review::Follow::NewActivity { id: draft.id.clone(), wbs: draft.wbs.clone() };
                if self.lan.active() {
                    // A shared project's server takes the other pages' changes through their own routes, each its own
                    // Preview after the new activity is committed (EDITPATHS.md: no one server Preview spans routes).
                    let follow = Some(if steps.is_empty() {
                        added
                    } else {
                        crate::review::Follow::FormSteps { id: draft.id.clone(), wbs: draft.wbs.clone(), steps }
                    });
                    self.queue_shared_network_changes(changes, follow)?;
                } else {
                    self.require_project_editable()?;
                    // Finish is one change (edit_rules.rs rule 2): the new activity and every Yes page's expenses, codes,
                    // documents and Duration Type in ONE Review Changes, one Undo step. Before, the other pages each
                    // ran after the confirmed activity, each its own Preview and Undo step.
                    let session = self.session.as_ref().ok_or("No project is open.")?;
                    let sam_commands::ReviewRoute::Review(preview) = session.review_new_activity(&changes, &steps)? else {
                        return Err("The new activity requires Review Changes.".into());
                    };
                    self.review_staged = Some(crate::review::Staged { preview, done: Some("Activity added. Commit saves the project.".into()), follow: Some(added), shared: false });
                }
                Ok("New activity ready to review.".to_string())
            }));
        }
        (cancel, outcome)
    }
}
