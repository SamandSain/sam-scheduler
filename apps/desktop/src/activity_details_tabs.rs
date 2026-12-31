//! 2026, "Same as in how it works; SAM keeps its own look").
//!
//! The 25.12 release's layout: the Activity / Project line above
//! every tab; General holds Activity Type, Duration Type, % Complete Type, Activity Calendar, WBS, Responsible Manager
//! and Primary Resource; Status holds the Duration, Status, Labor Units, Float and Constraints boxes. Each field
//! commits when its edit is over (Enter, leaving it, a pick), as commits a field, through the same SAM command the
//! retired dialogs sent (the Activity Details form, the progress draft, the constraint draft), so SAM's rules decide
//! and Review Changes lists the change exactly as before. A refused value is reported and the field shows the
//! activity's value again. The header and General fields are named "Details..." for screen readers and tests, so
//! they stay apart from the Add Activity dialog's fields of the same captions.
use crate::lang::{told, tr, word};
use crate::activity_form::Form;
use crate::app::App;
use crate::date_picker::Kind;
use crate::compat_fields::{self, Choice, DurationEdit};
use crate::progress_dialog::CellChange;
use eframe::egui;
use sam_commands::Command;
use sam_domain::schedule::Activity;
use sam_domain::workspace::ProjectDocument;

/// The General tab's values of `a`, as the retired Activity Details dialog held them.
pub(crate) fn form_of(d: &ProjectDocument, a: &Activity) -> Form {
    Form {
        old: Some(a.id.clone()),
        id: a.id.clone(),
        name: d.activity_names.get(&a.id).cloned().unwrap_or_default(),
        wbs: a.wbs.clone(),
        duration: DurationEdit::hours(a.duration_hours, d.input.calendar_by_id(&a.calendar)),
        activity_type: a.activity_type.clone(),
        duration_type: a.duration_type.clone(),
        percent_complete_type: a.percent_complete_type.clone(),
        calendar: a.calendar.clone(),
    }
}

fn milestone(a: &Activity) -> bool {
    matches!(a.activity_type.as_str(), "start_milestone" | "finish_milestone")
}

/// A captioned box of the Status tab (the standard group boxes).
fn group<R>(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    crate::layout::group_frame(ui)
.inner_margin(egui::Margin::symmetric(8, 6))
.show(ui, |ui| {
            crate::theme::strong(ui, told(title));
            body(ui)
        })
.inner
}

impl App {
    fn details_editable(&self) -> bool {
        self.can_edit_project()
    }

    /// One General value changed in the tab: the activity form with that value, applied as the retired Activity
    /// Details dialog applied it (each changed value through SAM's own command; Review Changes as before).
    fn commit_general(&mut self, d: &ProjectDocument, a: &Activity, change: impl FnOnce(&mut Form)) {
        let mut form = form_of(d, a);
        change(&mut form);
        let original = Some((a.activity_type.clone(), a.duration_type.clone(), a.percent_complete_type.clone(), a.calendar.clone()));
        let result = self.apply_activity_form(form, original);
        self.report(result);
    }

    /// Activity Type changed to or from Resource Dependent: SAM's work-type command, as the retired Activity / Duration
    /// Type form sent it. Decided: the Duration Type stays when SAM calculates the new pair, else it becomes
    /// the one SAM calculates for that type (Resource Dependent: Fixed Units/Time; Task Dependent: Fixed Duration &
    /// Units), because changes the two fields one at a time and SAM refuses the pairs it cannot calculate.
    fn commit_work_type(&mut self, d: &ProjectDocument, a: &Activity, kind: &str) {
        // The pair SAM's Help names for the new type (whether the standard behaviour keeps the Duration Type here is not captured), so the
        // widened pairs of the Duration Type list do not change what an Activity Type change gives.
        // The 25.12 release keeps the Duration Type through a change among Task Dependent, Resource Dependent, Level of Effort and
        // WBS Summary, all four values: no default pair.
        let duration_type = a.duration_type.clone();
        let result = sam_commands::work_type_availability(d, &a.id)
.map_err(|reason| format!("Unavailable: {reason}"))
.and_then(|()| self.apply(Command::SetActivityWorkType { activity_id: a.id.clone(), activity_type: kind.to_owned(), duration_type }))
.map(|()| "Work type applied. Run Schedule to restore results. Commit saves the project.".to_owned());
        self.report(result);
    }

    /// Original Duration typed in the tab: a shared project stages it as its Activity Details did; a local one sends
    /// it through the activity form.
    fn commit_original(&mut self, d: &ProjectDocument, a: &Activity, typed: &str) {
        let calendar = d.input.calendar_by_id(&a.calendar);
        let mut edit = DurationEdit::hours(a.duration_hours, calendar);
        edit.text = typed.to_owned();
        if self.lan.active() {
            let result = edit.to_hours(calendar).and_then(|hours| self.stage_shared_duration(&a.id, hours));
            self.report(result);
        } else {
            self.commit_general(d, a, |f| f.duration = edit);
        }
    }

    /// One Status field changed in the tab, through the progress draft's one-change entry that the table cells use too
    /// (`progress_dialog::Draft::cell_command`). A ticked Started or Finished takes the activity's shown start or
    /// finish, as the standard boxes do (the data date before a Schedule, and when the shown date is later: SAM refuses an
    /// actual date after the data date).
    fn commit_progress(&mut self, d: &ProjectDocument, a: &Activity, change: CellChange) {
        let data_date = d.input.project.data_date.clone();
        let or_data_date = |v: String| if v.is_empty() || v > data_date { data_date.clone() } else { v };
        let (start, finish) = (or_data_date(self.calculated(&a.id, "early_start_date")), or_data_date(self.calculated(&a.id, "early_end_date")));
        let result = crate::progress_dialog::Draft::new(a, d).cell_command(change, &start, &finish).and_then(|command| {
            let assigned = matches!(command, Command::AssignedActivityProgress { .. });
            self.apply(command).map(|()| if assigned { "Assignment progress applied. F9 checks sequence and recalculates; F10 commits." } else { "Progress applied. F9 recalculates; F10 commits." }.to_owned())
        });
        self.report(result.map_err(|e| crate::progress_dialog::explain_data_date(e, &data_date)));
    }

    /// A constraint changed in the tab, through the constraint draft the retired Edit constraint dialog used.
    fn commit_constraints(&mut self, d: &ProjectDocument, a: &Activity, change: impl FnOnce(&mut crate::constraint_dialog::Draft)) {
        let mut draft = crate::constraint_dialog::Draft::new(a).with_descriptions(d);
        change(&mut draft);
        let result = draft.command().and_then(|command| self.apply(command)).map(|()| "Constraint applied. F9 recalculates; F10 commits.".to_owned());
        self.report(result);
    }

    /// The calculated value `key` of the activity (early dates, float, remaining duration), or "" before a Schedule.
    fn calculated(&self, id: &str, key: &str) -> String {
        self.session
.as_ref()
.and_then(|s| s.state().display_calculation())
.and_then(|c| c.activities.iter().find(|r| r.key.activity == id))
.and_then(|r| r.values.get(key).cloned())
.unwrap_or_default()
    }

    /// The standard line above every Activity Details tab: Activity [ID] [Name], then Project [ID] (read only).
    pub(crate) fn activity_detail_header(&mut self, ui: &mut egui::Ui, d: &ProjectDocument, a: &Activity) {
        let editable = self.details_editable();
        let mut step = None;
        crate::kit::row(ui, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                let size = egui::vec2(26., 13.);
                // r18: a plain up and down arrow, as the reference draws them (the move icons shrank to unreadable marks).
                let arrow = |ui: &mut egui::Ui, up: bool, name: &str| {
                    let r = ui.add(egui::Button::new("").min_size(size)).on_hover_text(name).accessible_name(told(name));
                    let c = r.rect.center();
                    let (dy, color) = (if up { -1. } else { 1. }, if r.hovered() { crate::theme::BLUE } else { crate::theme::INK });
                    ui.painter().add(egui::Shape::convex_polygon(
                        vec![egui::pos2(c.x - 4., c.y - 2. * dy), egui::pos2(c.x + 4., c.y - 2. * dy), egui::pos2(c.x, c.y + 2.5 * dy)],
                        color,
                        egui::Stroke::NONE,
));
                    r.clicked()
                };
                if arrow(ui, true, "Previous activity") {
                    step = Some(false);
                }
                if arrow(ui, false, "Next activity") {
                    step = Some(true);
                }
            });
            ui.label(tr("Activity"));
            if let Some(id) = compat_fields::commit_field(ui, ("detail-activity-id", a.id.as_str()), &a.id, "Details Activity ID", 110., editable) {
                self.commit_general(d, a, |f| f.id = id.trim().to_owned());
            }
            let name = d.activity_names.get(&a.id).cloned().unwrap_or_default();
            if let Some(name) = compat_fields::commit_field(ui, ("detail-activity-name", a.id.as_str()), &name, "Details Activity Name", 380., editable) {
                self.commit_general(d, a, |f| f.name = name.trim().to_owned());
            }
            ui.add_space(crate::layout::SP_XL);
            ui.label(tr("Project"));
            compat_fields::shown_field(ui, &d.input.project.id, "Details Project", 160.);
        });
        ui.add_space(crate::layout::SP_XS);
        if let Some(down) = step {
            self.step_activity(down);
        }
    }

    /// The header's up / down buttons: select the activity above or below the selected one in the Activities table as
    /// it was last drawn (filter, grouping and sort applied), as the standard buttons walk its table. At either end nothing
    /// changes.
    pub(crate) fn step_activity(&mut self, down: bool) {
        use crate::cell_edit::Table;
        let rows = &self.cells.get(Table::Activities).rows;
        let Some(at) = rows.iter().position(|r| *r == self.selected) else { return };
        let next = if down { rows.get(at + 1) } else { at.checked_sub(1).and_then(|i| rows.get(i)) };
        let Some(next) = next.cloned() else { return };
        if self.select_activity(next.clone()) {
            let grid = self.cells.get_mut(Table::Activities);
            grid.row.clone_from(&next);
            grid.scroll_to = Some(next);
        }
    }

    /// Activity Details > General, the standard fields edited in place.
    pub(crate) fn activity_general_tab(&mut self, ui: &mut egui::Ui, d: &ProjectDocument, a: &Activity) {
        use compat_fields::{ACTIVITY_TYPES, DURATION_TYPES, PERCENT_COMPLETE_TYPES};
        let editable = self.details_editable();
        let id = a.id.as_str();
        crate::layout::table_grid(("activity-general", id)).num_columns(4).show(ui, |ui| {
            for caption in ["Activity Type", "Duration Type", "% Complete Type", "Activity Calendar"] {
                ui.label(told(caption));
            }
            ui.end_row();
            if let Some(kind) = compat_fields::commit_choice(ui, ("general-activity-type", id), &a.activity_type, &ACTIVITY_TYPES, "Details Activity Type", 190., editable) {
                if kind == "resource_dependent" || a.activity_type == "resource_dependent" {
                    self.commit_work_type(d, a, &kind);
                } else {
                    // The standard behaviour gives a milestone no duration; a milestone made a task again takes the project's default.
                    let to_milestone = matches!(kind.as_str(), "start_milestone" | "finish_milestone");
                    let calendar = d.input.calendar_by_id(&a.calendar);
                    let default = sam_domain::schedule::Hours::from_whole(sam_domain::project_record::effective(d).defaults.duration_hours);
                    self.commit_general(d, a, |f| {
                        if to_milestone {
                            f.duration = DurationEdit::new(0, calendar);
                        } else if a.duration_hours.minutes() == 0 {
                            f.duration = DurationEdit::hours(default, calendar);
                        }
                        f.activity_type = kind;
                    });
                }
            }
            // The standard behaviour greys Duration Type on a milestone.
            if let Some(kind) = compat_fields::commit_choice(ui, ("general-duration-type", id), &a.duration_type, &DURATION_TYPES, "Details Duration Type", 230., editable && !milestone(a)) {
                self.commit_general(d, a, |f| f.duration_type = kind);
            }
            if let Some(kind) = compat_fields::commit_choice(ui, ("general-percent-type", id), &a.percent_complete_type, &PERCENT_COMPLETE_TYPES, "Details % Complete Type", 190., editable) {
                self.commit_general(d, a, |f| f.percent_complete_type = kind);
            }
            crate::kit::row(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                if let Some(typed) = compat_fields::commit_field(ui, ("general-calendar", id), compat_fields::calendar_shown(&a.calendar), "Details Activity Calendar", 220., editable) {
                    match d.input.calendars().find(|c| c.id.eq_ignore_ascii_case(typed.trim()) || compat_fields::calendar_shown(&c.id).eq_ignore_ascii_case(typed.trim())) {
                        Some(calendar) => {
                            let calendar = calendar.id.clone();
                            self.commit_general(d, a, |f| f.calendar = calendar);
                        }
                        None => self.report(Err(format!("There is no calendar {}. Choose one with the ... button.", typed.trim()))),
                    }
                }
                if compat_fields::lookup_button(ui, "Select Activity Calendar", editable) {
                    self.open_dialog(crate::dialogs::Dialog::AssignCalendar { activity_id: a.id.clone(), calendar_id: a.calendar.clone() });
                }
            });
            ui.end_row();
            for caption in ["WBS", "Responsible Manager", "Primary Resource"] {
                ui.label(told(caption));
            }
            ui.end_row();
            crate::kit::row(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                // the name after it, still picks the element.
                let wbs_name = d.wbs_names.get(&a.wbs).map(String::as_str).unwrap_or("");
                let wbs_shown = if wbs_name.is_empty() { a.wbs.clone() } else { format!("{} {wbs_name}", a.wbs) };
                if let Some(typed) = compat_fields::commit_field(ui, ("general-wbs", id), &wbs_shown, "Details WBS", 190., editable) {
                    let typed = typed.trim();
                    let lower = typed.to_lowercase();
                    let picked = d.wbs_names.keys().find(|w| w.eq_ignore_ascii_case(typed)).or_else(|| {
                        d.wbs_names.keys().filter(|w| lower.starts_with(&format!("{} ", w.to_lowercase()))).max_by_key(|w| w.len())
                    });
                    match picked {
                        Some(wbs) => {
                            let wbs = wbs.clone();
                            self.commit_general(d, a, |f| f.wbs = wbs);
                        }
                        None => self.report(Err(format!("There is no WBS {}. Choose one with the ... button.", typed.trim()))),
                    }
                }
                if compat_fields::lookup_button(ui, "Select WBS", editable) {
                    self.open_dialog(crate::dialogs::Dialog::AssignWbs { activity_id: a.id.clone(), wbs: a.wbs.clone() });
                }
            });
            // The WBS's Responsible Manager (else the project's): The standard behaviour shows it here and takes it from the WBS.
            let manager = sam_domain::project_record::effective(d);
            let manager = manager.responsible_managers.get(&format!("wbs:{}", a.wbs)).or_else(|| manager.responsible_managers.get("project")).cloned().unwrap_or_default();
            // The standard behaviour shows the OBS node's name, not its ID.
            let manager = if manager.is_empty() { manager } else { crate::planner_table::manager_name(&manager, crate::obs_ui::known(self).as_ref()) };
            compat_fields::shown_field(ui, &manager, "Details Responsible Manager", 230.);
            crate::kit::row(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                let primary = sam_domain::primary_resource::primary_of(a).ok().flatten().unwrap_or_default();
                if let Some(typed) = compat_fields::commit_field(ui, ("general-primary-resource", id), &primary, "Details Primary Resource", 190., editable) {
                    let typed = typed.trim();
                    let choice = crate::primary_resource_ui::choices_of(d, a).into_iter().find(|c| c.id.eq_ignore_ascii_case(typed));
                    match (typed.is_empty(), choice) {
                        (true, _) => {
                            let result = self.apply(Command::SetPrimaryResource { activity_id: a.id.clone(), resource_id: None }).map(|()| "Primary resource applied. Commit saves the project.".to_owned());
                            self.report(result);
                        }
                        (false, Some(choice)) => {
                            let result = self.apply(Command::SetPrimaryResource { activity_id: a.id.clone(), resource_id: Some(choice.id) }).map(|()| "Primary resource applied. Commit saves the project.".to_owned());
                            self.report(result);
                        }
                        (false, None) => self.report(Err(format!("{typed} is not a resource assigned to this activity. Choose one with the ... button."))),
                    }
                }
                if compat_fields::lookup_button(ui, "Select Primary Resource", editable) {
                    self.open_primary_resource(&a.id);
                }
            });
            ui.end_row();
        });
    }

    /// Activity Details > Status, the standard boxes with their fields edited in place.
    pub(crate) fn activity_status_tab(&mut self, ui: &mut egui::Ui, d: &ProjectDocument, a: &Activity) {
        let editable = self.details_editable();
        let id = a.id.as_str();
        let calendar = d.input.calendar_by_id(&a.calendar);
        let data_date = d.input.project.data_date.clone();
        let started = a.status != "not_started";
        let finished = a.status == "completed";
        let fixed_duration = milestone(a) || matches!(a.activity_type.as_str(), "level_of_effort" | "wbs_summary");
        let draft = crate::progress_dialog::Draft::new(a, d);
        let actual_minutes = sam_commands::progress_residual::actual_duration_minutes(d, id);
        let remaining_minutes = if a.activity_type == "resource_dependent" {
            crate::rate_display::parse_duration(&format!("{}h", self.calculated(id, "remain_drtn_hr_cnt")), calendar).ok()
        } else {
            Some(i64::from(a.remaining_duration_hours.unwrap_or(a.duration_hours).minutes()))
        };
        let shown = |minutes: Option<i64>| minutes.map(|m| compat_fields::duration_shown(m, calendar)).unwrap_or_default();
        let early_start = self.calculated(id, "early_start_date");
        let early_finish = self.calculated(id, "early_end_date");
        crate::kit::beside(ui, |ui| {
            ui.vertical(|ui| {
                group(ui, "Duration", |ui| {
                    crate::layout::table_grid(("status-duration", id)).num_columns(2).show(ui, |ui| {
                        ui.label(tr("Original"));
                        if let Some(typed) = compat_fields::commit_field(ui, ("status-original", id), &shown(Some(i64::from(a.duration_hours.minutes()))), "Original Duration", 90., editable && !fixed_duration) {
                            self.commit_original(d, a, &typed);
                        }
                        ui.end_row();
                        ui.label(tr("Actual"));
                        let actual_shown = if started { actual_minutes } else { Some(0) };
                        if let Some(typed) = compat_fields::commit_field(ui, ("status-actual", id), &shown(actual_shown), "Actual Duration", 90., editable && started && draft.takes_actual_duration()) {
                            match compat_fields::duration_typed(&typed, calendar) {
                                Ok(minutes) => self.commit_progress(d, a, CellChange::ActualDuration(sam_domain::work_time::format_minutes(minutes))),
                                Err(error) => self.report(Err(error)),
                            }
                        }
                        ui.end_row();
                        ui.label(tr("Remaining"));
                        if let Some(typed) = compat_fields::commit_field(ui, ("status-remaining", id), &shown(remaining_minutes), "Remaining Duration", 90., editable && !finished && !fixed_duration) {
                            match compat_fields::duration_typed(&typed, calendar) {
                                Ok(minutes) => self.commit_progress(d, a, CellChange::Remaining(sam_domain::work_time::format_minutes(minutes))),
                                Err(error) => self.report(Err(error)),
                            }
                        }
                        ui.end_row();
                        // At Complete is Actual plus Remaining; typing it sets Remaining (the standard behaviour).
                        ui.label(tr("At Complete"));
                        let at_complete = remaining_minutes.map(|r| r + if started { actual_minutes.unwrap_or(0) } else { 0 });
                        if let Some(typed) = compat_fields::commit_field(ui, ("status-at-complete", id), &shown(at_complete), "At Complete Duration", 90., editable && !finished && !fixed_duration) {
                            let actual = if started { actual_minutes.unwrap_or(0) } else { 0 };
                            match compat_fields::duration_typed(&typed, calendar) {
                                Ok(minutes) if minutes >= actual => self.commit_progress(d, a, CellChange::Remaining(sam_domain::work_time::format_minutes(minutes - actual))),
                                Ok(_) => self.report(Err("At Complete cannot be less than the Actual Duration.".into())),
                                Err(error) => self.report(Err(error)),
                            }
                        }
                        ui.end_row();
                    });
                });
                group(ui, "Float", |ui| {
                    crate::layout::table_grid(("status-float", id)).num_columns(2).show(ui, |ui| {
                        for (caption, key) in [("Total Float", "total_float_hr_cnt"), ("Free Float", "free_float_hr_cnt")] {
                            ui.label(told(caption));
                            let value = match crate::gantt::FloatValue::activity(&self.calculated(id, key), finished) {
                                crate::gantt::FloatValue::Hours(hours) => crate::rate_display::duration_text(&hours),
                                _ => String::new(),
                            };
                            compat_fields::shown_field(ui, &value, caption, 90.);
                            ui.end_row();
                        }
                    });
                });
            });
            ui.vertical(|ui| {
                group(ui, "Status", |ui| {
                    crate::layout::table_grid(("status-status", id)).num_columns(4).show(ui, |ui| {
                        // Started and its date. A start milestone's one date is its Actual Start (ticks Finished with it).
                        let mut on = started;
                        let start_box = ui.add_enabled(editable && !(a.activity_type == "finish_milestone"), egui::Checkbox::new(&mut on, tr("Started")));
                        if start_box.changed() {
                            // A milestone is Not Started or Completed; a task's tick makes it In Progress, its clearing
                            // Not Started (both actual dates cleared).
                            let change = match (on, milestone(a)) {
                                (false, _) => CellChange::NotStarted,
                                (true, true) => CellChange::Status("completed".into()),
                                (true, false) => CellChange::Status("in_progress".into()),
                            };
                            self.commit_progress(d, a, change);
                        }
                        // not-started Start milestone A1000 of X12-SHIFT-ENDPOINTS-REVERSED-03: 18-Jan-27, its early
                        let start = a.actual_start.clone().unwrap_or_else(|| if started { String::new() } else { early_start.clone() });
                        if let Some(date) = compat_fields::commit_date(ui, ("status-start", id), &start, "Actual Start", Kind::DateTime, editable && started && a.activity_type != "finish_milestone", Some(&early_start)) {
                            self.commit_progress(d, a, CellChange::ActualStart(date));
                        }
                        let percent_caption = match a.percent_complete_type.as_str() {
                            "physical" => "Physical %",
                            "units" => "Units %",
                            _ => "Duration %",
                        };
                        ui.label(told(percent_caption));
                        // Shown to two decimals at most, as the standard behaviour shows a percentage (66.67%, 100%); SAM keeps the exact value.
                        let percent = sam_domain::percent_complete::activity_percent(a).ok().flatten().map(|p| match p.parse::<f64>() {
                            Ok(v) => format!("{}%", format!("{:.2}", v).trim_end_matches('0').trim_end_matches('.')),
                            Err(_) => format!("{p}%"),
                        }).unwrap_or_default();
                        // Physical % is typed; Duration % and Units % follow the durations and units (SAM computes them).
                        if let Some(typed) = compat_fields::commit_field(ui, ("status-percent", id), &percent, percent_caption, 110., editable && a.percent_complete_type == "physical") {
                            let value = typed.trim().trim_end_matches('%').trim().to_owned();
                            let result = self.apply(Command::SetActivityPercentComplete { id: a.id.clone(), percent_complete_type: a.percent_complete_type.clone(), physical_percent_complete: (!value.is_empty()).then_some(value) })
.map(|()| "Percent complete applied. Commit saves the project.".to_owned());
                            self.report(result);
                        }
                        ui.end_row();
                        // Finished and its date: The standard behaviour offers Finished once Started is ticked.
                        let mut done = finished;
                        let finish_open = editable && (started || a.activity_type == "finish_milestone") && a.activity_type != "start_milestone";
                        if ui.add_enabled(finish_open, egui::Checkbox::new(&mut done, tr("Finished"))).changed() {
                            let change = match (done, milestone(a)) {
                                (true, _) => CellChange::Status("completed".into()),
                                (false, true) => CellChange::NotStarted,
                                (false, false) => CellChange::Status("in_progress".into()),
                            };
                            self.commit_progress(d, a, change);
                        }
                        let finish = if a.activity_type == "start_milestone" { String::new() } else { a.actual_finish.clone().unwrap_or_default() };
                        if let Some(date) = compat_fields::commit_date(ui, ("status-finish", id), &finish, "Actual Finish", Kind::DateTime, editable && finished && a.activity_type != "start_milestone", Some(&early_finish)) {
                            self.commit_progress(d, a, CellChange::ActualFinish(date));
                        }
                        ui.label(tr("Suspend"));
                        let suspend = a.suspend_date.clone().unwrap_or_default();
                        let suspend_open = editable && started && !finished && draft.takes_details() && d.source_xer.is_none();
                        if let Some(date) = compat_fields::commit_date(ui, ("status-suspend", id), &suspend, "Suspend", Kind::DateTime, suspend_open, None) {
                            self.commit_progress(d, a, CellChange::Suspend(date));
                        }
                        ui.end_row();
                        ui.label(tr("Exp Finish"));
                        let expected = a.expected_finish.clone().unwrap_or_default();
                        if let Some(date) = compat_fields::commit_date(ui, ("status-expected", id), &expected, "Expected Finish", Kind::DateTime, editable && !finished && draft.takes_details(), Some(&early_finish)) {
                            self.commit_progress(d, a, CellChange::ExpectedFinish(date));
                        }
                        ui.label(tr("Resume"));
                        let resume = a.resume_date.clone().unwrap_or_default();
                        if let Some(date) = compat_fields::commit_date(ui, ("status-resume", id), &resume, "Resume", Kind::DateTime, editable && started && !finished && draft.takes_details(), None) {
                            self.commit_progress(d, a, CellChange::Resume(date));
                        }
                        ui.end_row();
                    });
                });
                self.status_constraints(ui, d, a, editable, (&early_start, &early_finish, &data_date));
            });
            self.status_units_box(ui, a);
        });
        // A relationship the calculation could not honour (SAM's own check after Schedule).
        let conflicts = self.session.as_ref().and_then(|s| s.state().display_calculation()).and_then(|c| c.activities.iter().find(|r| r.key.activity == a.id))
.map(|r| r.relationship_conflicts().map(|v| v.iter().map(|c| c.message(|date| crate::gantt::display_date_time(date, false))).collect::<Vec<_>>().join("\n")).unwrap_or_else(|e| e))
.unwrap_or_default();
        if !conflicts.is_empty() {
            ui.colored_label(crate::theme::NEGATIVE_FLOAT, told(conflicts));
        }
    }

    /// The Constraints box: Primary and its Date, Secondary and its Date.
    fn status_constraints(&mut self, ui: &mut egui::Ui, d: &ProjectDocument, a: &Activity, editable: bool, (early_start, early_finish, data_date): (&str, &str, &str)) {
        let id = a.id.as_str();
        let (primary, secondary) = sam_engine::constraint_pair(a).unwrap_or((None, None));
        let held = sam_engine::constraint_pair(a).is_ok();
        let primary_kind = primary.map(|(k, _)| k);
        let key = |kind: Option<sam_engine::PrimaryKind>| kind.map_or("", |k| k.name()).to_owned();
        let date_of = |entry: Option<sam_engine::ConstraintEntry<'_>>| entry.and_then(|(_, date)| date).unwrap_or("").to_owned();
        // A newly chosen kind takes the activity's current start or finish as its date (the standard behaviour fills the Date box).
        let date_for = |kind: sam_engine::PrimaryKind| {
            let current = if kind.is_finish() { early_finish } else { early_start };
            if current.is_empty() { data_date.to_owned() } else { current.to_owned() }
        };
        group(ui, "Constraints", |ui| {
            crate::layout::table_grid(("status-constraints", id)).num_columns(4).show(ui, |ui| {
                ui.label(tr("Primary"));
                let list = compat_fields::primary_constraints_for(&a.activity_type);
                // SAM's rule for which activities take a constraint (the retired Edit constraint button's).
                let primary_open = editable && held && a.status != "completed" && crate::constraint_dialog::edit_support(a).is_ok();
                if let Some(chosen) = compat_fields::commit_choice(ui, ("status-primary", id), &key(primary_kind), &list, "Primary Constraint", 170., primary_open) {
                    let kind = sam_engine::PrimaryKind::from_name(&chosen);
                    let current = date_of(primary);
                    self.commit_constraints(d, a, |draft| {
                        draft.kind = kind;
                        draft.date = match kind {
                            Some(k) if k.takes_date() && current.is_empty() => date_for(k),
                            _ => current,
                        };
                    });
                }
                ui.label(tr("Secondary"));
                let secondary_open = editable && held && primary_kind.is_some_and(|k| k.can_be_secondary());
                let secondary_list: &[Choice] = &compat_fields::SECONDARY_CONSTRAINTS;
                if let Some(chosen) = compat_fields::commit_choice(ui, ("status-secondary", id), &key(secondary.map(|(k, _)| k)), secondary_list, "Secondary Constraint", 170., secondary_open) {
                    let kind = sam_engine::PrimaryKind::from_name(&chosen);
                    let current = date_of(secondary);
                    self.commit_constraints(d, a, |draft| {
                        draft.secondary_kind = kind;
                        draft.secondary_date = match kind {
                            Some(k) if current.is_empty() => date_for(k),
                            _ => current,
                        };
                    });
                }
                ui.end_row();
                ui.label(tr("Date"));
                let primary_date = date_of(primary);
                let primary_dated = primary_kind.is_some_and(|k| k.takes_date());
                if let Some(date) = compat_fields::commit_date(ui, ("status-primary-date", id), &primary_date, "Primary Constraint Date", Kind::DateTime, editable && held && primary_dated, None) {
                    self.commit_constraints(d, a, |draft| draft.date = date);
                }
                ui.label(tr("Date"));
                let secondary_date = date_of(secondary);
                if let Some(date) = compat_fields::commit_date(ui, ("status-secondary-date", id), &secondary_date, "Secondary Constraint Date", Kind::DateTime, secondary_open && secondary.is_some(), None) {
                    self.commit_constraints(d, a, |draft| draft.secondary_date = date);
                }
                ui.end_row();
                // N19 (the 26.10 release, from the standard release notes, unconfirmed): each constraint's description, edited in
                // place as the tab's other fields are; it lost its place with the retired Edit constraint dialog
                //.
                let saved = crate::constraint_dialog::Draft::new(a).with_descriptions(d);
                for (slot, kind) in [(0usize, primary_kind), (1, secondary.map(|(k, _)| k))] {
                    let label = ui.label(tr("Description"));
                    if let Some(audit) = &saved.audit[slot] {
                        label.on_hover_text(audit);
                    }
                    let stored = saved.saved_descriptions[slot].clone();
                    let open = editable && held && kind.is_some() && (slot == 0 || secondary_open);
                    let name = if slot == 0 { "Primary Constraint Description" } else { "Secondary Constraint Description" };
                    if let Some(text) = compat_fields::commit_field(ui, ("status-constraint-description", id, slot), &stored, name, 170., open) {
                        self.commit_constraints(d, a, |draft| if slot == 0 { draft.description = text.trim().to_owned() } else { draft.secondary_description = text.trim().to_owned() });
                    }
                }
                ui.end_row();
            });
        });
    }

    /// SAM's assignment progress form (Edit progress...) for the activity and all its assignments together. The standard behaviour has no
    /// button under the Resources grid: the form opens from the grid's right-click menu, the units are typed in
    /// the grid's cells, Auto Compute Actuals and Leveling Priority are Activities columns. Why it is unavailable, if so.
    pub(crate) fn assignment_progress_unavailable(&self, d: &ProjectDocument, a: &Activity) -> Option<String> {
        if !self.details_editable() {
            return Some("This shared project is read only for you.".into());
        }
        sam_commands::require_assigned_progress(d, &a.id).err()
    }

    pub(crate) fn open_assignment_progress(&mut self, d: &ProjectDocument, a: &Activity) {
        let early_finish = Some(self.calculated(&a.id, "early_end_date"));
        self.open_dialog(crate::dialogs::Dialog::Progress { draft: Box::new(crate::progress_dialog::Draft::new(a, d).with_early_finish(early_finish)) });
    }

    /// Whether the open project's details take edits here (a shared project needs edit rights).
    pub(crate) fn details_take_edits(&self) -> bool {
        self.details_editable()
    }

    /// The Labor Units box: its title is the standard menu button (Labor Units, Nonlabor Units, Labor Cost, Nonlabor Cost,
    /// Material Cost); Budgeted, Actual, Remaining and At Complete of the chosen one, as SAM reads them.
    fn status_units_box(&mut self, ui: &mut egui::Ui, a: &Activity) {
        const CHOICES: [&str; 5] = ["Labor Units", "Nonlabor Units", "Labor Cost", "Nonlabor Cost", "Material Cost"];
        let key = egui::Id::unique("activity-status-units-choice");
        let mut chosen = ui.data(|d| d.get_temp::<usize>(key)).unwrap_or(0).min(CHOICES.len() - 1);
        let rows = self.session.as_ref().map(|s| sam_commands::activity_summary::status_rows(s, &a.id));
        crate::layout::group_frame(ui).show(ui, |ui| ui.vertical(|ui| {
            ui.menu_button(word(CHOICES[chosen]), |ui| {
                for (i, caption) in CHOICES.iter().enumerate() {
                    if ui.button(told(*caption)).clicked() {
                        chosen = i;
                        ui.close();
                    }
                }
            });
            let row = match &rows {
                Some(Ok(rows)) => rows.get(chosen).cloned(),
                _ => None,
            };
            // Labor and Nonlabor Units in the standard Units Format; costs as SAM reads them.
            let units = chosen < 2;
            let value = |pick: fn(&sam_commands::activity_summary::Row) -> &Option<String>| row.as_ref().and_then(|r| pick(r).clone())
.map(|v| if units { crate::rate_display::units(&v) } else { v }).unwrap_or_default();
            crate::layout::table_grid(("status-units", a.id.as_str())).num_columns(2).show(ui, |ui| {
                for (caption, text) in [
                    ("Budgeted", value(|r| &r.budgeted)),
                    ("Actual", value(|r| &r.actual)),
                    ("Remaining", value(|r| &r.remaining)),
                    ("At Complete", value(|r| &r.at_completion)),
                ] {
                    ui.label(told(caption));
                    compat_fields::shown_field(ui, &text, &format!("{} {caption}", CHOICES[chosen]), 110.);
                    ui.end_row();
                }
            });
        }));
        ui.data_mut(|d| d.insert_temp(key, chosen));
    }
}
