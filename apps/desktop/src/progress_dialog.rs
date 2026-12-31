use crate::lang::{told, tr, trs};
use crate::date_picker::{DateEdit, Kind};
use crate::theme::HintResponse;
use eframe::egui;
use sam_commands::Command;
use sam_domain::schedule::{Activity, Hours};
use sam_domain::{
    assignments::{AssignmentProgress, ResourceAssignment},
    workspace::ProjectDocument,
};

#[derive(Debug, PartialEq, Eq)]
struct Fields {
    started: bool,
    finished: bool,
    start: String,
    finish: String,
    remaining: String,
    assignments: Vec<AssignmentProgress>,
    suspend: String,
    resume: String,
    expected: String,
    duration: String,
}
type Validation = Result<(Command, Vec<String>), String>;

/// r28 walk H1: SAM takes no actual date after the data date (it keeps the invalid dates a reviewer flags out of the
/// schedule), so a refusal that names the data date also says how the weekly update goes on: move the data date first,
/// then record the progress up to it. Every progress entry (the Status tab, the table's cells, Activity Status) words
/// its refusal through here.
pub(crate) fn explain_data_date(error: String, data_date: &str) -> String {
    if !error.contains("Data Date") || error.contains("move the data date") {
        return error;
    }
    let shown = crate::gantt::display_date(data_date, false);
    format!("{error}. The data date is {shown}: to record progress after it, move the data date first (Tools > Schedule..., Current Data Date), then enter it.")
}

#[derive(Debug)]
pub struct Draft {
    document: ProjectDocument,
    activity: Activity,
    data_date: String,
    started: bool,
    finished: bool,
    start: String,
    finish: String,
    remaining: String,
    validation: Option<(Fields, Validation)>,
    /// Each assignment's Actual and Remaining Units as typed, in the standard Units Format.
    assignments: Vec<AssignmentProgress>,
    /// The same as first shown, so an untouched box keeps the stored digits.
    original_assignments: Vec<AssignmentProgress>,
    /// The stored values (exact hours).
    stored_assignments: Vec<AssignmentProgress>,
    material: bool,
    suspend: String,
    resume: String,
    expected: String,
    duration: String,
    duration0: String,
    /// The activity's early finish, where the Expected Finish calendar opens when the field is empty (the standard behaviour).
    early_finish: Option<String>,
}
fn duration_text(minutes: Option<i64>) -> String {
    minutes.map(sam_domain::work_time::format_minutes).unwrap_or_default()
}

/// One units box read back as stored hours: the stored digits while the box shows what it first showed, else the
/// typed units.
fn read_units(typed: &str, shown: Option<&str>, stored: Option<&str>) -> Result<String, String> {
    match (shown, stored) {
        (Some(shown), Some(stored)) if shown == typed => Ok(stored.to_owned()),
        _ => crate::rate_display::parse_units(typed),
    }
}

/// The assignments as the command takes them (exact hours) from the boxes in the standard units.
fn assignment_hours(typed: &[AssignmentProgress], shown: &[AssignmentProgress], stored: &[AssignmentProgress]) -> Result<Vec<AssignmentProgress>, String> {
    typed.iter().map(|row| {
        let first = shown.iter().find(|r| r.resource_id == row.resource_id);
        let saved = stored.iter().find(|r| r.resource_id == row.resource_id);
        // A blank box stays blank, so SAM's own refusal of a missing value still names it.
        let read = |typed: &str, shown: Option<&str>, stored: Option<&str>, what: &str| if typed.trim().is_empty() { Ok(String::new()) } else {
            read_units(typed, shown, stored).map_err(|e| format!("{} {what}: {e}", row.resource_id))
        };
        let actual = read(&row.actual_units_hours, first.map(|r| r.actual_units_hours.as_str()), saved.map(|r| r.actual_units_hours.as_str()), "Actual Units")?;
        let remaining = read(&row.remaining_units_hours, first.map(|r| r.remaining_units_hours.as_str()), saved.map(|r| r.remaining_units_hours.as_str()), "Remaining Units")?;
        Ok(AssignmentProgress { actual_units_hours: actual, remaining_units_hours: remaining, ..row.clone() })
    }).collect()
}
impl Draft {
    pub fn new(a: &Activity, document: &ProjectDocument) -> Self {
        let project = &document.input;
        let duration = duration_text(sam_commands::progress_residual::actual_duration_minutes(document, &a.id));
        let material = sam_commands::progress_residual::has_material(document, &a.id).unwrap_or_default();
        let assignments: Vec<_> = a.resources.iter().filter_map(|v| ResourceAssignment::read(v).ok())
.map(|r| AssignmentProgress {
                resource_id: r.resource_id,
                actual_units_hours: r.actual_units_hours.unwrap_or_else(|| "0".into()),
                remaining_units_hours: r.remaining_units_hours,
                actual_start: None,
                actual_finish: None,
            }).collect();
        let stored = assignments.clone();
        let assignments: Vec<_> = stored.iter().map(|r| AssignmentProgress {
            actual_units_hours: crate::rate_display::units_for_edit(&r.actual_units_hours),
            remaining_units_hours: crate::rate_display::units_for_edit(&r.remaining_units_hours),
..r.clone()
        }).collect();
        Self {
            document: document.clone(),
            activity: a.clone(),
            data_date: project.project.data_date.clone(),
            started: a.status != "not_started",
            finished: a.status == "completed",
            start: a.actual_start.clone().unwrap_or_default(),
            finish: a.actual_finish.clone().unwrap_or_default(),
            remaining: a
.remaining_duration_hours
.unwrap_or(a.duration_hours)
.to_string(),
            validation: None,
            material,
            suspend: a.suspend_date.clone().unwrap_or_default(),
            resume: a.resume_date.clone().unwrap_or_default(),
            expected: a.expected_finish.clone().unwrap_or_default(),
            duration0: duration.clone(),
            duration,
            original_assignments: assignments.clone(),
            stored_assignments: stored,
            assignments,
            early_finish: None,
        }
    }
    /// The calculated early finish: The standard behaviour opens an empty Expected Finish's calendar on it.
    pub fn with_early_finish(mut self, early_finish: Option<String>) -> Self {
        self.early_finish = early_finish.filter(|f| !f.is_empty());
        self
    }
    /// Whether the rules' detail fields (Suspend, Resume, Expected Finish, Actual Duration) apply to this activity.
    pub(crate) fn takes_details(&self) -> bool {
        self.details_visible()
    }
    /// Whether Actual Duration may be typed (an activity with no resource or material assignment).
    pub(crate) fn takes_actual_duration(&self) -> bool {
        self.details_visible() && self.actual_duration_editable()
    }
    fn command(&mut self) -> Validation {
        // The baseline is immutable for this modal; Apply revalidates live state.
        let fields = Fields {
            started: self.started,
            finished: self.finished,
            start: self.start.clone(),
            finish: self.finish.clone(),
            remaining: self.remaining.clone(),
            assignments: self.assignments.clone(),
            suspend: self.suspend.clone(),
            resume: self.resume.clone(),
            expected: self.expected.clone(),
            duration: self.duration.clone(),
        };
        if let Some((key, result)) = &self.validation
            && *key == fields
        {
            return result.clone();
        }
        let result = self.validate();
        self.validation = Some((fields, result.clone()));
        result
    }
    fn details_visible(&self) -> bool {
        // Suspend, Resume and Expected Finish: Task and Resource Dependent activities, as in the standard behaviour.
        sam_commands::uses_compat_rules(&self.document) && matches!(self.activity.activity_type.as_str(), "task_dependent" | "resource_dependent")
    }
    fn actual_duration_editable(&self) -> bool {
        self.activity.resources.is_empty() && !self.material
    }
    fn details_changed(&self) -> bool {
        self.details_visible()
            && (self.suspend != self.activity.suspend_date.as_deref().unwrap_or_default()
                || self.resume != self.activity.resume_date.clone().unwrap_or_default()
                || self.expected != self.activity.expected_finish.clone().unwrap_or_default()
                || self.duration != self.duration0)
    }
    fn progress_changed(&self) -> bool {
        let a = &self.activity;
        self.started != (a.status != "not_started")
            || self.finished != (a.status == "completed")
            || self.start != a.actual_start.clone().unwrap_or_default()
            || self.finish != a.actual_finish.clone().unwrap_or_default()
            || self.remaining != a.remaining_duration_hours.unwrap_or(a.duration_hours).to_string()
    }
    fn details(&self) -> Validation {
        if self.progress_changed() || self.assignments != self.original_assignments {
            return Err("Apply the status or date change first; then enter Suspend/Resume, Expected Finish or Actual Duration".into());
        }
        let blank = |t: &String| (!t.trim().is_empty()).then(|| t.trim().to_owned());
        let actual_duration_hours = if self.duration != self.duration0 && !self.duration.trim().is_empty() {
            Some(Hours::parse(self.duration.trim())?)
        } else {
            None
        };
        let command = Command::ActivityProgressDetails {
            id: self.activity.id.clone(),
            suspend_date: blank(&self.suspend),
            resume_date: blank(&self.resume),
            expected_finish: blank(&self.expected),
            actual_duration_hours,
        };
        let mut check = self.document.clone();
        if let Command::ActivityProgressDetails { id, suspend_date, resume_date, expected_finish, actual_duration_hours } = &command {
            sam_commands::progress_residual::apply(&mut check, id, suspend_date.as_deref(), resume_date.as_deref(), expected_finish.as_deref(), *actual_duration_hours)?;
        }
        Ok((command, vec![]))
    }
    fn validate(&self) -> Validation {
        if self.details_changed() {
            return self.details();
        }
        if self.assignments.is_empty() {
            sam_engine::validate_progress_edit_for(&self.activity, true)?;
        } else {
            sam_commands::require_assigned_progress(&self.document, &self.activity.id)?;
        }
        if self.finished && !self.started {
            return Err("Finished also requires Started and both actual dates".into());
        }
        if !self.started && !self.start.is_empty() || !self.finished && !self.finish.is_empty() {
            return Err(
                "Clear the corresponding actual date explicitly when resetting progress".into(),
);
        }
        let remaining = Hours::parse(self.remaining.trim())?;
        let mut a = self.activity.clone();
        a.status = if self.finished {
            "completed"
        } else if self.started {
            "in_progress"
        } else {
            "not_started"
        }
.into();
        a.actual_start = self.started.then(|| self.start.clone());
        a.actual_finish = self.finished.then(|| self.finish.clone());
        a.remaining_duration_hours = Some(remaining);
        if !self.assignments.is_empty() || self.material {
            let command = Command::AssignedActivityProgress {
                id: a.id,
                status: a.status,
                actual_start: a.actual_start,
                actual_finish: a.actual_finish,
                remaining_duration_hours: remaining,
                assignments: assignment_hours(&self.assignments, &self.original_assignments, &self.stored_assignments)?,
            };
            sam_commands::Session::new(self.document.clone())?.route_for_review(command.clone())?;
            return Ok((command, vec![]));
        }
        sam_engine::validate_progress_for(&a, &self.data_date, true)?;
        Ok((
            Command::RepairActivityProgress {
                id: a.id,
                status: a.status,
                actual_start: a.actual_start,
                actual_finish: a.actual_finish,
                remaining_duration_hours: remaining,
            },
            vec![],
))
    }
}
/// One table cell's progress change (cell_edit.rs): what the Status tab's Started and Finished boxes, their dates,
/// Remaining, Expected Finish or an assignment's actual units would change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CellChange {
    /// Activity Status: not_started, in_progress or completed.
    Status(String),
    ActualStart(String),
    ActualFinish(String),
    /// Remaining duration in hours.
    Remaining(String),
    ExpectedFinish(String),
    /// One assignment's actual units (hours).
    AssignmentActual { resource: String, units: String },
    /// Activity Details > Status, Started cleared: Not Started, both actual dates cleared and Remaining
    /// back at the Original Duration, the reset SAM's out-of-sequence guidance asks for.
    NotStarted,
    /// Activity Details > Status: Suspend, Resume and Actual Duration (hours), the rules' detail
    /// fields the dialog entered beside Expected Finish.
    Suspend(String),
    Resume(String),
    ActualDuration(String),
}

impl Draft {
    /// The command this dialog's Apply would send for one cell's change, checked by the dialog's own rules.
    /// `start` and `finish` are the activity's shown start and remaining finish: The standard Started box shows the planned
    /// start and its Finished box the remaining finish, so marking a status takes those dates.
    pub(crate) fn cell_command(mut self, change: CellChange, start: &str, finish: &str) -> Result<Command, String> {
        let milestone = matches!(self.activity.activity_type.as_str(), "start_milestone" | "finish_milestone");
        match change {
            CellChange::Status(status) => {
                let (started, finished) = (status != "not_started", status == "completed");
                if milestone && started != finished {
                    return Err("A milestone is either Not Started or Completed.".into());
                }
                if started && self.start.is_empty() {
                    self.start = start.to_owned();
                }
                if finished && self.finish.is_empty() {
                    self.finish = if milestone { self.start.clone() } else { finish.to_owned() };
                }
                if !started {
                    self.start.clear();
                }
                if !finished {
                    self.finish.clear();
                }
                if finished {
                    self.remaining = "0".into();
                }
                (self.started, self.finished) = (started, finished);
            }
            CellChange::ActualStart(date) | CellChange::ActualFinish(date) if milestone => {
                // A milestone has one date: the dialog writes it as both.
                let date = date.trim().to_owned();
                self.started = !date.is_empty();
                self.finished = self.started;
                self.start.clone_from(&date);
                self.finish = date;
                self.remaining = "0".into();
            }
            CellChange::ActualStart(date) => {
                self.start = date.trim().to_owned();
                self.started = !self.start.is_empty();
            }
            CellChange::ActualFinish(date) => {
                self.finish = date.trim().to_owned();
                self.finished = !self.finish.is_empty();
                if self.finished {
                    self.remaining = "0".into();
                }
            }
            CellChange::Remaining(hours) => self.remaining = hours.trim().to_owned(),
            CellChange::ExpectedFinish(date) => {
                if !self.details_visible() {
                    return Err("Expected Finish is entered for Task Dependent activities under SAM's rules.".into());
                }
                self.expected = date.trim().to_owned();
            }
            CellChange::Suspend(date) | CellChange::Resume(date) | CellChange::ActualDuration(date) if !self.details_visible() => {
                let _ = date;
                return Err("Suspend, Resume and Actual Duration are entered for Task Dependent activities under SAM's rules.".into());
            }
            CellChange::NotStarted => {
                (self.started, self.finished) = (false, false);
                self.start.clear();
                self.finish.clear();
                self.remaining = self.activity.duration_hours.to_string();
            }
            CellChange::Suspend(date) => self.suspend = date.trim().to_owned(),
            CellChange::Resume(date) => self.resume = date.trim().to_owned(),
            CellChange::ActualDuration(hours) => self.duration = hours.trim().to_owned(),
            CellChange::AssignmentActual { resource, units } => {
                let row = self
.assignments
.iter_mut()
.find(|a| a.resource_id == resource)
.ok_or("The assignment is no longer on this activity.")?;
                row.actual_units_hours = units.trim().to_owned();
            }
        }
        // r28 walk I1: a Finished activity's assignments have no work left. The assigned progress command takes no
        // inference (assignment_progress_contract), so the entry names each assignment's zero remaining units itself;
        // marking a resource-loaded activity Finished in the Status tab or a table cell was refused ("A finished assignment
        // (one with an actual finish) has no remaining units").
        if self.finished {
            for row in &mut self.assignments {
                row.remaining_units_hours = "0".into();
            }
        }
        self.validate().map(|(command, _)| command)
    }
}

pub fn show(ui: &mut egui::Ui, draft: &mut Draft) -> (Option<Command>, bool) {
    crate::theme::heading(ui, "Activity Status");
    ui.label(trs(format!(
        "{} | Original Duration: {} | Data Date: {}",
        draft.activity.id,
        crate::rate_display::duration(draft.activity.duration_hours),
        crate::gantt::display_date(&draft.data_date, false)
)));
    crate::kit::rule(ui);
    if matches!(draft.activity.activity_type.as_str(), "start_milestone" | "finish_milestone") {
        let start_milestone = draft.activity.activity_type == "start_milestone";
        if ui.checkbox(&mut draft.finished, tr("Finished")).changed() && !draft.finished {
            draft.start.clear();
            draft.finish.clear();
        }
        draft.started = draft.finished;
        if draft.finished {
            let (label, input, other) = if start_milestone {
                ("Actual Start", &mut draft.start, &mut draft.finish)
            } else {
                ("Actual Finish", &mut draft.finish, &mut draft.start)
            };
            crate::kit::row(ui, |ui| {
                let caption = ui.label(told(label));
                ui.add(DateEdit::new(input, Kind::DateTime).name(label)).labelled_by(caption.id);
            });
            other.clone_from(input);
        }
        draft.remaining = "0".into();
    } else {
        crate::layout::form_grid("progress-fields").num_columns(3)
.show(ui, |ui| {
            ui.checkbox(&mut draft.started, tr("Started"));
            let label = ui.label(tr("Actual Start"));
            ui.add(DateEdit::new(&mut draft.start, Kind::DateTime).name("Actual Start").width(240.)).labelled_by(label.id);
            ui.end_row();
            ui.checkbox(&mut draft.finished, tr("Finished"));
            let label = ui.label(tr("Actual Finish"));
            ui.add(DateEdit::new(&mut draft.finish, Kind::DateTime).name("Actual Finish").width(240.)).labelled_by(label.id);
            ui.end_row();
            ui.label("");
            let label = ui.label(tr("Remaining Duration"));
            crate::compat_fields::hours_text(ui, ("progress-remaining", draft.activity.id.clone()), &mut draft.remaining, false, [240., 24.])
.labelled_by(label.id);
            ui.end_row();
        });
    }
    if draft.details_visible() {
        crate::kit::rule(ui);
        crate::layout::form_grid("progress-detail-fields").num_columns(2).show(ui, |ui| {
            let started = draft.activity.status == "in_progress";
            if started {
                // An imported project's Suspend Date is in the model and the export writes it back, so the
                // field shows for every project.
                let label = ui.label(tr("Suspend Date"));
                ui.add(DateEdit::new(&mut draft.suspend, Kind::DateTime).name("Suspend Date").width(240.)).labelled_by(label.id);
                ui.end_row();
                for (name, value) in [("Resume Date", &mut draft.resume)] {
                    let label = ui.label(told(name));
                    ui.add(DateEdit::new(value, Kind::DateTime).name(name).width(240.)).labelled_by(label.id);
                    ui.end_row();
                }
            }
            if draft.activity.status != "completed" {
                let label = ui.label(tr("Expected Finish"));
                let mut expected = DateEdit::new(&mut draft.expected, Kind::DateTime).name("Expected Finish").width(240.);
                if let Some(early) = &draft.early_finish {
                    expected = expected.open_on(early.clone());
                }
                ui.add(expected).labelled_by(label.id);
                ui.end_row();
            }
            if draft.activity.status != "not_started" && draft.actual_duration_editable() {
                let label = ui.label(tr("Actual Duration"));
                crate::compat_fields::hours_text(ui, ("progress-actual", draft.activity.id.clone()), &mut draft.duration, false, [240., 24.])
.labelled_by(label.id);
                ui.end_row();
            }
        });
        ui.small(sam_commands::progress_residual::SCOPE);
    }
    if !draft.assignments.is_empty() {
        crate::kit::rule(ui);
        // The standard Actual Units and Remaining Units in its Units Format.
        ui.label(tr("Assignment progress — Budgeted Units stay unchanged"));
        let (shown, stored) = (draft.original_assignments.clone(), draft.stored_assignments.clone());
        egui::ScrollArea::vertical()
.max_height(160.)
.show(ui, |ui| {
                crate::layout::form_grid("assignment-progress-fields").num_columns(6)
.show(ui, |ui| {
                        for row in &mut draft.assignments {
                            for (kind, value) in [
                                ("Actual", &mut row.actual_units_hours),
                                ("Remaining", &mut row.remaining_units_hours),
                            ] {
                                let text = format!("{} {kind} Units", row.resource_id);
                                let label = ui
.add_sized([165., 24.], egui::Label::new(told(&text)).truncate())
.with_hint(&text);
                                ui.add_sized([crate::kit::within(ui, 110.), 24.], egui::TextEdit::singleline(value))
.labelled_by(label.id);
                            }
                            // Units % Complete (PROGRESS-C): actual units over at-completion units, entered as a percent.
                            let pid = ui.make_persistent_id(("units-percent", row.resource_id.clone()));
                            let mut percent = ui.data_mut(|d| d.get_temp::<String>(pid)).unwrap_or_default();
                            ui.add_sized([60., 24.], egui::TextEdit::singleline(&mut percent).hint_text(tr("Units %")))
.on_hover_text(tr("Units % Complete: actual units as a percent of at-completion units (actual + remaining)"));
                            let error_key = ui.make_persistent_id(("units-percent-error", row.resource_id.clone()));
                            if ui.add(crate::kit::cmd("Set %")).clicked() {
                                ui.data_mut(|d| d.remove::<String>(error_key));
                                let hours = assignment_hours(std::slice::from_ref(&*row), &shown, &stored)
.and_then(|rows| rows.into_iter().next().ok_or_else(|| "The assignment is no longer on this activity.".to_string()));
                                match hours.and_then(|h| {
                                    let actual = if h.actual_units_hours.is_empty() { "0".to_string() } else { h.actual_units_hours };
                                    sam_domain::costs::sum(&actual, h.remaining_units_hours.trim())
                                })
.and_then(|total| sam_domain::assignments::units_from_percent(&total, percent.trim()))
                                {
                                    Ok((a, r)) => {
                                        row.actual_units_hours = crate::rate_display::units_for_edit(&a);
                                        row.remaining_units_hours = crate::rate_display::units_for_edit(&r);
                                    }
                                    Err(e) => {
                                        ui.data_mut(|d| d.insert_temp(error_key, e));
                                    }
                                }
                            }
                            if let Some(error) = ui.data(|d| d.get_temp::<String>(error_key)) {
                                ui.colored_label(crate::theme::CRITICAL, told(error));
                            }
                            ui.data_mut(|d| d.insert_temp(pid, percent));
                            ui.end_row();
                        }
                    });
            });
    }
    let command = draft.command();
    ui.add_space(crate::layout::SP_XS);
    ui.colored_label(
        if command.is_ok() {
            crate::theme::SECONDARY
        } else {
            crate::theme::CRITICAL
        },
        match &command {
            Err(error) => error.clone(),
            Ok((_, remaining)) if !remaining.is_empty() => trs(format!("Apply this repair. Still needs progress correction: {}. Then Schedule (F9) and Commit (F10).", remaining.join(", "))),
            Ok(_) if !draft.assignments.is_empty() => "Apply sets your inputs. Schedule checks sequence and calculates remaining allocation; Commit saves.".into(),
            Ok(_) => crate::dialogs::APPLY_SCHEDULE_COMMIT.to_owned(),
        },
);
    crate::kit::rule(ui);
    if draft.assignments.is_empty() {
        ui.small(tr("Tasks only; in-sequence FS with signed lag."));
        ui.small(tr("Actuals stay fixed. Early/late dates and float describe remaining work."));
        ui.small(
            tr("Finished tasks have no forecast dates or float. Progress export is unavailable."),
);
        ui.small(
        tr("Costs and units are not calculated. Actual Duration is entered on the source rules only; no other dates are filled automatically."),
);
    } else {
        ui.small(tr("Actual dates and units stay as entered. No historical distribution is inferred."));
        ui.small(told(sam_commands::ASSIGNMENT_PROGRESS_SCOPE));
    }
    let (ok, cancel) = crate::dialogs::footer_enabled(ui, "Apply", command.is_ok());
    (
        if ok {
            command.ok().map(|(command, _)| command)
        } else {
            None
        },
        cancel,
)
}

#[cfg(test)]
mod finished_with_assignments {
    use super::{CellChange, Draft};
    use serde_json::json;

    /// r28 walk I1: the Status tab's Finished tick on a Task Dependent activity with two assignments, started with work
    /// left on each. The entry names each assignment's zero remaining units (the assigned progress command takes no
    /// inference), so the session takes it; it was refused ("A finished assignment... has no remaining units").
    #[test]
    fn finished_names_zero_remaining_units_and_the_session_takes_it() {
        let mut s = sam_commands::Session::new(sam_commands::new_document("FIN-ASG", "Finished with assignments", "2095-02-10 17:00").unwrap()).unwrap();
        s.execute(serde_json::from_value(json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":16})).unwrap()).unwrap();
        let mut changes = vec![];
        for id in ["R1", "R2"] {
            changes.push(json!({"command":"add_resource","id":id,"name":id,"resource_type":"labor"}));
            changes.push(json!({"command":"add_resource_assignment","activity_id":"A","resource_id":id,"planned_units_hours":"8","remaining_units_hours":"8"}));
        }
        let request: sam_commands::resource_network::Request = serde_json::from_value(json!({"expected_revision":1,"changes":changes})).unwrap();
        let staged = sam_commands::resource_network::stage(sam_commands::lan::ProjectRevision { revision: 1, state: s.state().clone() }, &request).unwrap();
        let mut s = sam_commands::Session::new(staged.document().clone()).unwrap();
        let apply = |s: &mut sam_commands::Session, command: sam_commands::Command| match s.route_for_review(command.clone()).unwrap() {
            sam_commands::ReviewRoute::Review(preview) => s.apply_review_preview(preview),
            sam_commands::ReviewRoute::Direct => s.execute(command),
        };
        // Started on the 8th with 6 hours left on each assignment.
        let a = s.document().input.activities[0].clone();
        let started = Draft::new(&a, s.document()).cell_command(CellChange::Status("in_progress".into()), "2095-02-08 08:00", "2095-02-09 17:00").unwrap();
        apply(&mut s, started).unwrap();
        // Finished: what the Status tab sends.
        let a = s.document().input.activities[0].clone();
        let finished = Draft::new(&a, s.document()).cell_command(CellChange::Status("completed".into()), "2095-02-08 08:00", "2095-02-09 17:00").unwrap();
        apply(&mut s, finished).expect("Finished is taken");
        let a = &s.document().input.activities[0];
        assert_eq!(a.status, "completed");
        for value in &a.resources {
            let r = sam_domain::assignments::ResourceAssignment::read(value).unwrap();
            assert!(sam_domain::assignments::zero_hours(&r.remaining_units_hours), "{}: no remaining units", r.resource_id);
            assert_eq!(r.actual_finish.as_deref(), Some("2095-02-09 17:00"), "{}: it finishes with its activity", r.resource_id);
        }
    }
}
