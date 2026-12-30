//! The App half of in-cell editing (cell_edit.rs): which editor each table cell opens, and the command a
//! committed value sends. Each column sends the very command its details tab or dialog sends, built by that
//! dialog's own draft where one exists (progress_dialog, primary_resource_ui, activity_udf_ui,
//! activity_code_assignments_ui, project_fields_ui), and always through `App::apply`: the same checks, the same
//! Undo, and on a shared project the same Preview and commit. Read-only cells say why.
#[cfg(target_arch = "wasm32")]
use sam_commands::SessionLocal as _;
use crate::app::{App, View};
use crate::cell_edit::{self, CellEvent, Column, Editor, Move, Spec, Table};
use crate::progress_dialog::CellChange;
use crate::project_fields_ui::ProjectCell;
use crate::theme::display_value;
use eframe::egui;
use sam_commands::Command;
use sam_domain::layout_fields::{CustomField, FieldSource};
use sam_domain::layouts::ActivityColumn as A;
use sam_domain::planner_profiles::Column as P;
use sam_domain::schedule::Activity;
use sam_domain::workspace::ProjectDocument;

/// Why a calculated cell does not edit (the standard behaviour shows calculated values read-only).
const CALCULATED: &str = "Calculated: Schedule (F9) sets this value; it is not typed in.";
const FINISH_REMAINING: &str = "An in-progress activity's Finish is its remaining finish, calculated from its Remaining Duration: change the Remaining Duration, or mark it finished (Actual Finish).";

/// Est Weight of a project that keeps its file: the weights are the file's (TASK / PROJWBS est_wt).
const EST_WEIGHT_RETAINED: &str = "Est Weight of an imported source file comes from the file; change it in the source file.";

/// The Est Weight a WBS element (`wbs`) or activity carries: its saved top-down estimation weight, else 1.
fn est_weight(doc: &ProjectDocument, id: &str, wbs: bool) -> String {
    let store = sam_domain::top_down::read(doc).unwrap_or_default();
    let map = if wbs { &store.wbs_weights } else { &store.activity_weights };
    map.get(id).cloned().unwrap_or_else(|| sam_domain::top_down::DEFAULT_WEIGHT.to_owned())
}

/// The key of a Resource Assignments row: activity and resource.
pub(crate) fn assignment_key(activity: &str, resource: &str) -> String {
    format!("{activity}\u{1f}{resource}")
}
fn assignment_parts(key: &str) -> Result<(&str, &str), String> {
    key.split_once('\u{1f}').ok_or_else(|| "Select an assignment row.".to_owned())
}

fn text(value: impl Into<String>) -> Result<Spec, String> {
    Ok(Spec { editor: Editor::Text, value: value.into() })
}
fn choice(options: Vec<(String, String)>, value: impl Into<String>) -> Result<Spec, String> {
    Ok(Spec { editor: Editor::Choice(options), value: value.into() })
}
fn date(value: Option<&str>) -> Result<Spec, String> {
    Ok(Spec { editor: Editor::Date(crate::date_picker::Kind::DateTime), value: value.unwrap_or_default().to_owned() })
}
fn labelled(values: &[&str]) -> Vec<(String, String)> {
    values.iter().map(|v| ((*v).to_owned(), display_value(v))).collect()
}

/// The Activity Type list a cell offers: the Activity Details dialog's own list (Task Dependent and the
/// milestones, with the project's default type), and Resource Dependent through the work type form.
fn activity_types(doc: &ProjectDocument, a: &Activity) -> Result<Vec<String>, String> {
    let default = sam_domain::project_record::effective(doc).defaults.activity_type;
    let basic = ["task_dependent", "start_milestone", "finish_milestone"];
    match a.activity_type.as_str() {
        t if basic.contains(&t) => {
            let mut list: Vec<String> = basic.iter().map(|s| (*s).to_owned()).collect();
            if !basic.contains(&default.as_str()) && default != "resource_dependent" {
                list.push(default);
            }
            if t == "task_dependent" && sam_commands::work_type_availability(doc, &a.id).is_ok() {
                list.insert(1, "resource_dependent".into());
            }
            Ok(list)
        }
        "resource_dependent" => Ok(vec!["task_dependent".into(), "resource_dependent".into()]),
        other => Err(format!("A {} activity's type is set in Activity Details, not in the table.", display_value(other))),
    }
}

/// The constraint cell a column is, if it is one.
fn constraint_cell(column: A) -> Option<crate::constraint_dialog::Cell> {
    use crate::constraint_dialog::Cell;
    Some(match column {
        A::PrimaryConstraint => Cell::Primary,
        A::SecondaryConstraint => Cell::Secondary,
        A::PrimaryConstraintDate => Cell::PrimaryDate,
        A::SecondaryConstraintDate => Cell::SecondaryDate,
        _ => return None,
    })
}

/// The Duration Type list: The standard four Duration Types for a Task or Resource Dependent activity (`supported_work_type`).
fn duration_types(a: &Activity) -> Result<Vec<&'static str>, String> {
    let all = ["fixed_duration_and_units", "fixed_units", "fixed_duration", "fixed_units_per_time"];
    let list: Vec<&str> = all.into_iter().filter(|d| sam_commands::supported_work_type(&a.activity_type, d)).collect();
    if list.len() < 2 {
        return Err(format!("A {} activity keeps its duration type ({}).", display_value(&a.activity_type), display_value(&a.duration_type)));
    }
    Ok(list)
}

impl App {
    fn cell_doc(&self) -> Result<&ProjectDocument, String> {
        Ok(self.session.as_ref().ok_or("Open a project first.")?.document())
    }
    fn cell_activity(&self, id: &str) -> Result<(&ProjectDocument, &Activity), String> {
        let doc = self.cell_doc()?;
        let a = doc.input.activities.iter().find(|a| a.id == id).ok_or("Select an activity row.")?;
        Ok((doc, a))
    }
    fn cell_editable(&self) -> Result<(), String> {
        // A shared project without Editor access, or a local one checked out or held by someone else (edit_rules.rs
        // rule 5): every cell is read-only and says why.
        match self.read_only_reason() {
            Some(reason) => Err(reason),
            None => Ok(()),
        }
    }
    /// The activity's shown start and remaining finish (the Status tab's Started and Finished dates).
    fn cell_dates(&self, id: &str) -> (String, String) {
        let calc = self.session.as_ref().and_then(|s| s.state().display_calculation()).and_then(|c| c.activities.iter().find(|r| r.key.activity == id));
        let value = |key: &str| calc.and_then(|c| c.values.get(key)).cloned().unwrap_or_default();
        (value("early_start_date"), value("early_end_date"))
    }

    /// The editor a cell opens, or why it is read-only.
    pub(crate) fn cell_spec(&self, table: Table, row: &str, col: usize) -> Result<Spec, String> {
        self.cell_editable()?;
        let column = self.cells.get(table).columns.get(col).cloned().ok_or("Select a cell in the table.")?;
        match column {
            Column::Activity(c) => self.activity_cell_spec(row, c),
            Column::Custom(field) => self.custom_cell_spec(row, &field),
            Column::Planner(c) => self.planner_cell_spec(table, row, c),
            Column::ProjectName => self.project_cell_spec(row, ProjectCell::Name),
            Column::ProjectPlannedStart => self.project_cell_spec(row, ProjectCell::PlannedStart),
            Column::ProjectId => self.project_id_spec(row),
            Column::ProjectLock => Err("Shows who has the project checked out or open exclusively.".into()),
            Column::ProjectFinish | Column::Calculated => Err(CALCULATED.into()),
            Column::WbsCode => self.wbs_code_spec(row),
            Column::WbsName => {
                let doc = self.cell_doc()?;
                text(doc.wbs_names.get(row).cloned().ok_or("Select a WBS row.")?)
            }
            Column::ResourceCodeValue => Err("The resource's code value: assign it in Resource Codes.".into()),
            Column::ResourceId => {
                let doc = self.cell_doc()?;
                sam_commands::require_resource_directory_edit(doc)?;
                text(doc.resource_directory.iter().find(|r| r.id == row).ok_or("Select a resource row.")?.id.clone())
            }
            Column::ResourceName | Column::ResourceType => {
                let doc = self.cell_doc()?;
                sam_commands::require_resource_directory_edit(doc)?;
                let r = doc.resource_directory.iter().find(|r| r.id == row).ok_or("Select a resource row.")?;
                if matches!(self.cells.get(table).columns.get(col), Some(Column::ResourceName)) {
                    text(r.name.clone())
                } else {
                    use sam_domain::workspace::ResourceType as R;
                    let options = [R::Labor, R::Nonlabor, R::Material].iter().map(|t| (t.label().to_owned(), t.label().to_owned())).collect();
                    choice(options, r.resource_type.label())
                }
            }
        }
    }

    fn activity_cell_spec(&self, row: &str, c: A) -> Result<Spec, String> {
        let (doc, a) = self.cell_activity(row)?;
        let resource = a.activity_type == "resource_dependent";
        match c {
            A::Id if resource => Err(crate::activity_work_type::EDIT_UNAVAILABLE.into()),
            A::Id => text(a.id.clone()),
            A::Name => text(doc.activity_names.get(&a.id).cloned().unwrap_or_default()),
            A::Wbs => choice(doc.wbs_names.iter().map(|(id, name)| (id.clone(), format!("{id}  {name}"))).collect(), a.wbs.clone()),
            A::OriginalDurationHours if resource => Err(crate::activity_work_type::EDIT_UNAVAILABLE.into()),
            A::OriginalDurationHours => Ok(Spec { editor: Editor::Duration, value: cell_edit::duration_text(a.duration_hours, doc.input.calendar_by_id(&a.calendar)) }),
            A::RemainingDurationHours => Ok(Spec {
                editor: Editor::Duration,
                value: cell_edit::duration_text(a.remaining_duration_hours.unwrap_or(a.duration_hours), doc.input.calendar_by_id(&a.calendar)),
            }),
            A::ActivityType => {
                let list = activity_types(doc, a)?;
                choice(list.iter().map(|t| (t.clone(), display_value(t))).collect(), a.activity_type.clone())
            }
            A::DurationType => {
                let list = duration_types(a)?;
                let options = list.iter().map(|d| ((*d).to_owned(), crate::project_fields_ui::duration_type_label(d).to_owned())).collect();
                choice(options, a.duration_type.clone())
            }
            A::LevelingPriority if doc.source_xer.is_some() => Err("Leveling Priority of an imported source file comes from the file; change it in the source file.".into()),
            A::LevelingPriority => choice(
                sam_domain::schedule::LevelingPriority::ALL.iter().map(|p| (p.label().to_owned(), p.label().to_owned())).collect(),
                a.leveling_priority.label(),
),
            // edits Auto Compute Actuals in its column: the Status tab's former check box command.
            A::AutoComputeActuals => choice(
                vec![("Yes".to_owned(), "Yes".to_owned()), ("No".to_owned(), "No".to_owned())],
                if a.auto_compute_actuals { "Yes" } else { "No" },
),
            A::Calendar => {
                let options = doc.input.calendars().filter(|c| crate::calendar_dialog::serves_activities(c) || c.id == a.calendar)
.map(|c| (c.id.clone(), sam_domain::calendars::display_label(&doc.input, &c.id))).collect();
                choice(options, a.calendar.clone())
            }
            A::Status => choice(labelled(&["not_started", "in_progress", "completed"]), a.status.clone()),
            A::ActualStart => date(a.actual_start.as_deref()),
            A::ActualFinish => date(a.actual_finish.as_deref()),
            A::Start | A::ActualStart if a.activity_type == "finish_milestone" => Err("A finish milestone has a finish and no start.".into()),
            A::Finish | A::ActualFinish if a.activity_type == "start_milestone" => Err("A start milestone has a start and no finish.".into()),
            A::Start if a.actual_start.is_some() => date(a.actual_start.as_deref()),
            A::Start => self.unstarted_date_spec(a, crate::date_constraint::Edge::Start),
            A::Finish if a.actual_finish.is_some() => date(a.actual_finish.as_deref()),
            A::Finish if a.actual_start.is_none() => self.unstarted_date_spec(a, crate::date_constraint::Edge::Finish),
            A::Finish => Err(FINISH_REMAINING.into()),
            A::ExpectedFinish if sam_commands::uses_compat_rules(doc) && a.activity_type == "task_dependent" => date(a.expected_finish.as_deref()),
            A::ExpectedFinish => Err("Expected Finish is entered for Task Dependent activities under SAM's rules.".into()),
            A::PrimaryResource => {
                let draft = crate::primary_resource_ui::Draft::new(doc, &a.id)?;
                let options = std::iter::once((String::new(), "None".to_owned()))
.chain(draft.choices.iter().map(|c| (c.id.clone(), format!("{}  {}", c.id, c.name))))
.collect();
                choice(options, draft.current.unwrap_or_default())
            }
            A::WbsName => Err("The WBS element's name: change it in the WBS window or the WBS column's element.".into()),
            A::Owner | A::UnreadComments => Err("Kept by the shared server.".into()),
            A::CriticalPathNumber => Err("Set by the Activity Critical Path view; not typed in.".into()),
            A::EstWeight if doc.source_xer.is_some() => Err(EST_WEIGHT_RETAINED.into()),
            A::EstWeight => Ok(Spec { editor: Editor::Number, value: est_weight(doc, &a.id, false) }),
            A::Indicators => Err("Signs of what the activity holds: finished, a constraint, a note.".into()),
            A::TaskMode => Err("A Mandatory Start or Finish holds an activity's dates whatever its links say. Set it in Activity Details, Status.".into()),
            A::NewFeedback => Err("Resource feedback: read it in the Feedback tab.".into()),
            A::HasExternalRelationships | A::BlProjectMatch | A::Bl1Match | A::Bl2Match | A::Bl3Match => Err("Compared or derived; not typed in.".into()),
            A::EarlyStart | A::EarlyFinish | A::LateStart | A::LateFinish | A::TotalFloatHours | A::FreeFloatHours
            | A::EstimateTimeToComplete | A::EtcLaborUnits | A::LongestPath | A::Critical => Err(CALCULATED.into()),
            A::PrimaryConstraint | A::SecondaryConstraint | A::PrimaryConstraintDate | A::SecondaryConstraintDate => {
                let cell = constraint_cell(c).ok_or("Select a cell in the table.")?;
                let (options, value) = crate::constraint_dialog::Draft::new(&a).offered(cell)?;
                if options.is_empty() { date(Some(&value)) } else { choice(options, value) }
            }
            A::ProjectStatus => Err("Project Status: set it in the Projects window's General tab.".into()),
            // The standard behaviour calculates Duration % Complete from the durations, and lists Resources from the assignments.
            A::DurationPercentComplete | A::SchedulePercentComplete => Err(CALCULATED.into()),
            A::Resources => {
                let shown = sam_commands::resource_copy::view_document(&doc);
                let a = shown.input.activities.iter().find(|x| x.id == a.id).unwrap_or(&a);
                text(sam_commands::typed_resources::Resources::of(&shown).written(a))
            }
            A::Predecessors => text(sam_commands::typed_links::written(doc, &a.id, sam_commands::typed_links::Side::Predecessors)),
            A::Successors => text(sam_commands::typed_links::written(doc, &a.id, sam_commands::typed_links::Side::Successors)),
            A::BudgetedTotalCost => Err("Budgeted Total Cost: set the budgets in Activity Details > Resources and Expenses.".into()),
        }
    }

    /// Start or Finish of an activity that has not started (the 25.12 release help, "Activity dates"): the shown date is the
    /// calculated start or finish; a typed one is offered a Start On or Finish On constraint (date_constraint.rs).
    fn unstarted_date_spec(&self, a: &Activity, edge: crate::date_constraint::Edge) -> Result<Spec, String> {
        // The 25.12 release help, "Enter activity constraints": no constraint on a Level of Effort or WBS Summary activity.
        if matches!(a.activity_type.as_str(), "level_of_effort" | "wbs_summary") {
            return Err(format!("A {} activity takes no constraint: its dates come from the activities it spans.", display_value(&a.activity_type)));
        }
        let (start, finish) = self.cell_dates(&a.id);
        date(Some(if edge == crate::date_constraint::Edge::Start { &start } else { &finish }))
    }

    /// WBS Code (the 25.12 release help, "General tab - WBS Details": "You can type a new code"). The project's own element
    /// is named by the project.
    fn wbs_code_spec(&self, row: &str) -> Result<Spec, String> {
        let doc = self.cell_doc()?;
        let node = doc.input.wbs.iter().find(|w| w.id == row).ok_or("Select a WBS row.")?;
        if node.parent.is_none() {
            return Err("The project's own WBS element is named by the project: change the Project ID or Project Name instead.".into());
        }
        text(node.id.clone())
    }

    /// Project ID (the 25.12 release help, "General tab - Project Details": "You can type a new unique ID... directly in the ID
    /// cell"). SAM edits the open project.
    fn project_id_spec(&self, row: &str) -> Result<Spec, String> {
        let open = "Open this project to change its ID: SAM edits the open project.";
        let doc = self.cell_doc().map_err(|_| open.to_owned())?;
        if doc.input.project.id != row {
            return Err(open.into());
        }
        text(doc.input.project.id.clone())
    }

    /// A typed Project ID goes to Review Changes (project_rename_ui.rs); Confirm writes it at once.
    fn commit_project_id(&mut self, row: &str, value: &str) -> Result<String, String> {
        if value == row {
            return Ok(String::new());
        }
        self.rename_project(value)?;
        if self.review_staged.is_some() {
            return Ok(format!("Project ID {row} to {value}: Confirm in Review Changes; it is saved at once, with every record naming it."));
        }
        if self.lan.active() {
            return Ok(format!("Project ID {row} to {value}: reading the shared Preview\u{2026}"));
        }
        self.rekey_cell_row(Table::Projects, row, value);
        Ok(format!("Project ID changed to {value}; Commit saves the new project with it."))
    }

    /// A row whose key was renamed keeps its place, so Enter and Tab move on from it.
    pub(crate) fn rekey_cell_row(&mut self, table: Table, old: &str, new: &str) {
        let grid = self.cells.get_mut(table);
        for key in grid.rows.iter_mut().filter(|key| **key == old) {
            *key = new.to_owned();
        }
        if grid.row == old {
            grid.row = new.to_owned();
        }
    }

    /// WBS Code and Resource ID renames (sam_commands renames.rs): every record naming them follows, in one Review
    /// and one Undo. A reviewed change waits for Confirm, so the row is re-keyed once the code has changed.
    fn commit_rename(&mut self, table: Table, row: &str, value: &str) -> Result<String, String> {
        let new_id = value.to_owned();
        let (command, what) = if table == Table::Resources {
            (Command::RenameResource { id: row.to_owned(), new_id: new_id.clone() }, "Resource ID")
        } else {
            (Command::RenameWbsCode { id: row.to_owned(), new_id: new_id.clone() }, "WBS Code")
        };
        self.apply(command)?;
        if self.review_staged.is_some() {
            return Ok(format!("{what} {row} to {new_id}: Confirm in Review Changes; every record naming it follows."));
        }
        let renamed = |doc: &ProjectDocument| if table == Table::Resources {
            doc.resource_directory.iter().any(|r| r.id == new_id)
        } else {
            doc.input.wbs.iter().any(|w| w.id == new_id)
        };
        if self.cell_doc().is_ok_and(renamed) {
            self.rekey_cell_row(table, row, &new_id);
            if table == Table::Resources {
                self.selected_resource.clone_from(&new_id);
            } else {
                self.selected_wbs.clone_from(&new_id);
            }
        }
        Ok(format!("{what} changed to {new_id}; every record naming it follows. Undo is available."))
    }

    /// Edit WBS with a new code: the rename and the dialog's name and parent edit on the new code,
    /// staged together as one Review Changes and one Undo, or as one Preview of the server's WBS route.
    pub(crate) fn rename_wbs_with(&mut self, original: &str, edit: Command) -> Result<(), String> {
        let Command::EditWbs { id, name, parent } = &edit else { return Err("Edit WBS sends the new code with its edit.".into()) };
        let rename = Command::RenameWbsCode { id: original.to_owned(), new_id: id.clone() };
        let doc = self.cell_doc()?;
        let edits_more = doc.wbs_names.get(original) != Some(name)
            || doc.input.wbs.iter().find(|w| w.id == original).is_none_or(|w| &w.parent != parent);
        if !edits_more {
            return self.apply(rename);
        }
        if self.lan.active() {
            return self.apply_all(vec![rename, edit]);
        }
        self.require_modal_drafts_saved()?;
        let session = self.session.as_ref().ok_or("No project is open")?;
        if let sam_commands::ReviewRoute::Review(preview) = session.review_commands(vec![rename, edit])? {
            self.review_staged = Some(crate::review::Staged { preview, done: None, follow: None, shared: false });
        }
        Ok(())
    }

    fn custom_cell_spec(&self, row: &str, field: &CustomField) -> Result<Spec, String> {
        let s = self.session.as_ref().ok_or("Open a project first.")?;
        self.cell_activity(row)?;
        match field.source {
            FieldSource::ActivityCode => {
                let codes = sam_commands::activity_code_directory(s.document())?;
                let code = codes.iter().find(|c| c.id == field.id).ok_or("The activity code is no longer in the project.")?;
                let current = sam_commands::activity_code_assignments(s.document())?
.into_iter().find(|r| r.activity_id == row && r.code_id == field.id).map(|r| r.value_id).unwrap_or_default();
                let options = std::iter::once((String::new(), "(none)".to_owned()))
.chain(code.values.iter().map(|v| (v.id.clone(), format!("{}  {}", v.id, v.name))))
.collect();
                choice(options, current)
            }
            FieldSource::ActivityUdf => {
                use sam_domain::activity_udf::DataType as D;
                let draft = crate::activity_udf_ui::Draft::value(s, row, &field.id, false)?;
                Ok(match draft.data_type {
                    D::Text => Spec { editor: Editor::Text, value: draft.text },
                    D::Integer | D::Number | D::Cost => Spec { editor: Editor::Number, value: draft.text },
                    D::StartDate | D::FinishDate => Spec { editor: Editor::Date(crate::date_picker::Kind::DateTime), value: draft.text },
                    D::Indicator => {
                        let options = std::iter::once((String::new(), "(none)".to_owned()))
.chain(["red", "yellow", "green", "blue"].iter().map(|c| ((*c).to_owned(), display_value(c))))
.collect();
                        let value = draft.color.and_then(|c| serde_json::to_value(c).ok()).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
                        Spec { editor: Editor::Choice(options), value }
                    }
                })
            }
            other => Err(format!("A {} shown in the Activities table belongs to its own record; edit it there.", other.label().to_lowercase())),
        }
    }

    fn project_cell_spec(&self, row: &str, field: ProjectCell) -> Result<Spec, String> {
        let doc = self.cell_doc().map_err(|_| "Open this project to edit it: SAM edits the open project.".to_owned())?;
        if doc.input.project.id != row {
            return Err("Open this project to edit it: SAM edits the open project.".into());
        }
        let draft = crate::project_fields_ui::Draft::new(doc, crate::project_fields_ui::Tab::General);
        let value = draft.cell(field);
        match field {
            ProjectCell::Name => text(value),
            ProjectCell::Status => {
                let options = sam_domain::project_record::ProjectStatus::ALL.iter().map(|s| (s.label().to_owned(), s.label().to_owned())).collect();
                choice(options, value)
            }
            ProjectCell::PlannedStart | ProjectCell::DataDate | ProjectCell::MustFinishBy => date(Some(&value)),
        }
    }

    fn planner_cell_spec(&self, table: Table, row: &str, c: P) -> Result<Spec, String> {
        match (table, c) {
            (Table::Projects, P::Name) => self.project_cell_spec(row, ProjectCell::Name),
            (Table::Projects, P::PlannedStart) => self.project_cell_spec(row, ProjectCell::PlannedStart),
            (Table::Projects, P::DataDate) => self.project_cell_spec(row, ProjectCell::DataDate),
            (Table::Projects, P::MustFinishBy) => self.project_cell_spec(row, ProjectCell::MustFinishBy),
            (Table::Projects, P::Status) => self.project_cell_spec(row, ProjectCell::Status),
            (Table::Projects, P::Id) => self.project_id_spec(row),
            (Table::Projects, P::Eps) | (Table::Projects, P::EpsId) | (Table::Projects, P::EpsName) => Err("Project Placement… moves a project in the EPS.".into()),
            (Table::Projects | Table::Wbs, P::Manager) => Err("Responsible Manager is chosen from the OBS in Project Details > Responsible Managers.".into()),
            (Table::Wbs, P::Id) => self.wbs_code_spec(row),
            (Table::Wbs, P::Name) => {
                let doc = self.cell_doc()?;
                text(doc.wbs_names.get(row).cloned().ok_or("Select a WBS row.")?)
            }
            (Table::Wbs, P::Parent) => {
                let doc = self.cell_doc()?;
                let node = doc.input.wbs.iter().find(|w| w.id == row).ok_or("Select a WBS row.")?;
                let Some(parent) = &node.parent else { return Err("The project root has no parent WBS.".into()) };
                let options = doc.wbs_names.iter().filter(|(id, _)| *id != row).map(|(id, name)| (id.clone(), format!("{id}  {name}"))).collect();
                choice(options, parent.clone())
            }
            (Table::Assignments, P::PlannedUnits | P::RemainingUnits | P::ActualUnits) => {
                let (activity, resource) = assignment_parts(row)?;
                let (_, a) = self.cell_activity(activity)?;
                let assignment = a.resources.iter().filter_map(|v| sam_domain::assignments::ResourceAssignment::read(v).ok())
.find(|r| r.resource_id == resource).ok_or("The assignment is no longer on this activity.")?;
                let value = match c {
                    P::PlannedUnits => assignment.planned_units_hours,
                    P::RemainingUnits => assignment.remaining_units_hours,
                    _ => assignment.actual_units_hours.unwrap_or_else(|| "0".into()),
                };
                // The standard units in the cell: every digit with the Units Format's unit.
                Ok(Spec { editor: Editor::Number, value: crate::rate_display::units_for_edit(&value) })
            }
            (Table::Assignments, P::Resource) => Err("Replace the resource with Assign Resources on the activity.".into()),
            (Table::Wbs, P::EstWeight) => {
                let doc = self.cell_doc()?;
                if doc.source_xer.is_some() {
                    return Err(EST_WEIGHT_RETAINED.into());
                }
                doc.input.wbs.iter().find(|w| w.id == row).ok_or("Select a WBS row.")?;
                Ok(Spec { editor: Editor::Number, value: est_weight(doc, row, true) })
            }
            (_, P::Start | P::Finish) => Err(CALCULATED.into()),
            _ => Err("Shown from the activity, the project or the layout; not typed in here.".into()),
        }
    }

    /// Save a cell's value with its column's command. Returns the status line's words.
    pub(crate) fn commit_cell(&mut self, table: Table, row: &str, col: usize, value: &str) -> Result<String, String> {
        self.cell_spec(table, row, col)?;
        let column = self.cells.get(table).columns.get(col).cloned().ok_or("Select a cell in the table.")?;
        match column {
            Column::Activity(c) => self.commit_activity_cell(row, c, value),
            Column::Custom(field) => self.commit_custom_cell(row, &field, value),
            Column::ProjectName => self.commit_project_cell(ProjectCell::Name, value),
            Column::ProjectPlannedStart => self.commit_project_cell(ProjectCell::PlannedStart, value),
            Column::ProjectId => self.commit_project_id(row, value),
            Column::WbsName => self.commit_wbs_cell(row, Some(value), None),
            Column::WbsCode => self.commit_rename(Table::Wbs, row, value),
            Column::ResourceId => self.commit_rename(Table::Resources, row, value),
            Column::ResourceName | Column::ResourceType => {
                let doc = self.cell_doc()?;
                let r = doc.resource_directory.iter().find(|r| r.id == row).ok_or("Select a resource row.")?.clone();
                let (name, resource_type) = if matches!(column, Column::ResourceName) {
                    (value.to_owned(), r.resource_type)
                } else {
                    use sam_domain::workspace::ResourceType as R;
                    let kind = [R::Labor, R::Nonlabor, R::Material].into_iter().find(|t| t.label() == value).ok_or("Choose Labor, Nonlabor or Material.")?;
                    (r.name.clone(), kind)
                };
                self.apply(Command::EditResource { id: r.id, name, resource_type })?;
                Ok("Resource updated. Undo is available; Commit saves it.".into())
            }
            Column::Planner(c) => self.commit_planner_cell(table, row, c, value),
            _ => Err("This column is read-only.".into()),
        }
    }

    fn upsert(&mut self, a: &Activity, name: &str, id: &str, wbs: &str, hours: sam_domain::schedule::Hours, kind: Option<String>) -> Result<(), String> {
        self.apply(Command::UpsertActivityPrecise {
            previous_id: Some(a.id.clone()),
            id: id.to_owned(),
            name: name.to_owned(),
            wbs: wbs.to_owned(),
            duration_hours: hours,
            activity_type: kind,
        })
    }

    fn commit_activity_cell(&mut self, row: &str, c: A, value: &str) -> Result<String, String> {
        let (doc, a) = self.cell_activity(row)?;
        let (doc, a) = (doc.clone(), a.clone());
        let name = doc.activity_names.get(&a.id).cloned().unwrap_or_default();
        let progress = |change: CellChange, app: &mut App| -> Result<String, String> {
            let (start, finish) = app.cell_dates(&a.id);
            let early_finish = (!finish.is_empty()).then(|| finish.clone());
            let explain = |e: String| crate::progress_dialog::explain_data_date(e, &doc.input.project.data_date);
            let command = crate::progress_dialog::Draft::new(&a, &doc).with_early_finish(early_finish).cell_command(change, &start, &finish).map_err(explain)?;
            let assigned = matches!(command, Command::AssignedActivityProgress { .. });
            app.apply(command).map_err(explain)?;
            Ok(if assigned { "Assignment progress applied. F9 checks sequence and recalculates; F10 commits." } else { "Progress applied. F9 recalculates; F10 commits." }.into())
        };
        match c {
            A::Id => {
                let id = value.trim();
                self.upsert(&a, &name, id, &a.wbs, a.duration_hours, None)?;
                self.select_activity(id.to_owned());
                // The row keeps its place under its new key, so Enter and Tab move on from it.
                let grid = self.cells.get_mut(Table::Activities);
                for key in grid.rows.iter_mut().filter(|key| **key == a.id) {
                    *key = id.to_owned();
                }
                grid.row = id.to_owned();
                Ok("Activity ID changed. Undo is available.".into())
            }
            A::Name => {
                self.upsert(&a, value, &a.id, &a.wbs, a.duration_hours, None)?;
                Ok("Activity name changed. Undo is available.".into())
            }
            A::Wbs => {
                self.upsert(&a, &name, &a.id, value, a.duration_hours, None)?;
                self.selected_wbs = value.to_owned();
                Ok("Activity moved to WBS ".to_owned() + value + ". Undo is available.")
            }
            A::Predecessors | A::Successors => {
                use sam_commands::typed_links::{Side, changes};
                let side = if c == A::Predecessors { Side::Predecessors } else { Side::Successors };
                let commands = changes(&doc, &a.id, side, value, |line| self.cells.get(Table::Activities).on_line(line).cloned())?;
                if commands.is_empty() { return Ok(String::new()); }
                self.apply_as_one(|app| commands.into_iter().try_for_each(|command| app.apply(command)))?;
                Ok("Relationships changed. F9 recalculates; F10 commits.".into())
            }
            A::Resources => {
                let commands = {
                    let shown = sam_commands::resource_copy::view_document(&doc);
                    let a = shown.input.activities.iter().find(|x| x.id == a.id).unwrap_or(&a);
                    sam_commands::typed_resources::changes(&shown, a, value)?
                };
                if commands.is_empty() { return Ok(String::new()); }
                self.apply_as_one(|app| commands.into_iter().try_for_each(|command| app.apply(command)))?;
                Ok("Resources changed. F9 recalculates; F10 commits.".into())
            }
            A::OriginalDurationHours => {
                let hours = cell_edit::duration_hours(value, doc.input.calendar_by_id(&a.calendar))?;
                self.upsert(&a, &name, &a.id, &a.wbs, hours, sam_commands::type_for_duration(&doc, &a, hours))?;
                Ok("Original Duration changed. F9 recalculates; F10 commits.".into())
            }
            A::ActivityType => {
                if value == a.activity_type {
                    return Ok(String::new());
                }
                if value == "resource_dependent" || a.activity_type == "resource_dependent" {
                    // The Activity / Duration Type form's pairs (activity_work_type.rs).
                    use crate::activity_work_type::WorkType as W;
                    let (activity_type, duration_type) = if value == "resource_dependent" { W::Resource.pair() } else { W::TaskUnits.pair() };
                    sam_commands::work_type_availability(&doc, &a.id)?;
                    self.apply(Command::SetActivityWorkType { activity_id: a.id.clone(), activity_type: activity_type.into(), duration_type: duration_type.into() })?;
                } else {
                    // The standard behaviour gives a milestone no duration; a milestone made a task again takes the project's default duration.
                    let milestone = matches!(value, "start_milestone" | "finish_milestone");
                    let hours = if milestone {
                        sam_domain::schedule::Hours::parse("0")?
                    } else if a.duration_hours.to_string() == "0" {
                        sam_domain::schedule::Hours::parse(&sam_domain::project_record::effective(&doc).defaults.duration_hours.to_string())?
                    } else {
                        a.duration_hours
                    };
                    self.upsert(&a, &name, &a.id, &a.wbs, hours, Some(value.to_owned()))?;
                }
                Ok("Activity Type changed. F9 recalculates; F10 commits.".into())
            }
            A::DurationType => {
                sam_commands::work_type_availability(&doc, &a.id)?;
                self.apply(Command::SetActivityWorkType { activity_id: a.id.clone(), activity_type: a.activity_type.clone(), duration_type: value.to_owned() })?;
                Ok("Duration Type changed. Undo is available.".into())
            }
            A::EstWeight => {
                self.apply(Command::TopDown { op: sam_domain::top_down::Op::SetActivityWeight { id: a.id.clone(), weight: Some(value.trim().to_owned()) } })?;
                Ok("Est Weight changed. Undo is available; Top Down Estimation spreads by it.".into())
            }
            A::LevelingPriority => {
                let priority = sam_domain::schedule::LevelingPriority::from_label(value).ok_or("Leveling Priority is Top, High, Normal, Low or Lowest")?;
                self.apply(Command::SetActivityLevelingPriority { id: a.id.clone(), priority })?;
                Ok("Leveling Priority changed. Undo is available; Level Resources uses it.".into())
            }
            A::AutoComputeActuals => {
                let enabled = match value {
                    "Yes" => true,
                    "No" => false,
                    _ => return Err("Auto Compute Actuals is Yes or No".into()),
                };
                if enabled == a.auto_compute_actuals {
                    return Ok(String::new());
                }
                self.apply(Command::SetActivityAutoComputeActuals { id: a.id.clone(), enabled })?;
                Ok("Auto Compute Actuals changed. Undo is available; Commit keeps it.".into())
            }
            A::Calendar => {
                self.apply(Command::AssignActivityCalendar { activity_id: a.id.clone(), calendar_id: value.to_owned() })?;
                Ok("Calendar assigned. F9 recalculates; F10 commits.".into())
            }
            A::Status => progress(CellChange::Status(value.to_owned()), self),
            A::RemainingDurationHours => {
                let hours = cell_edit::duration_hours(value, doc.input.calendar_by_id(&a.calendar))?;
                progress(CellChange::Remaining(hours.to_string()), self)
            }
            // The standard behaviour: a Start or Finish typed on an activity that has not started is offered a constraint.
            A::Start if a.actual_start.is_none() => self.offer_date_constraint(&doc, &a, crate::date_constraint::Edge::Start, value),
            A::Finish if a.actual_start.is_none() => self.offer_date_constraint(&doc, &a, crate::date_constraint::Edge::Finish, value),
            A::ActualStart | A::Start => progress(CellChange::ActualStart(value.to_owned()), self),
            A::ActualFinish | A::Finish => progress(CellChange::ActualFinish(value.to_owned()), self),
            A::ExpectedFinish => progress(CellChange::ExpectedFinish(value.to_owned()), self),
            A::PrimaryResource => {
                let mut draft = crate::primary_resource_ui::Draft::new(&doc, &a.id)?;
                draft.selected = (!value.is_empty()).then(|| value.to_owned());
                let Some(command) = draft.command() else { return Ok(String::new()) };
                self.apply(command)?;
                Ok("Primary resource changed. Undo is available.".into())
            }
            A::PrimaryConstraint | A::SecondaryConstraint | A::PrimaryConstraintDate | A::SecondaryConstraintDate => {
                let cell = constraint_cell(c).ok_or("This column is read-only.")?;
                let mut draft = crate::constraint_dialog::Draft::new(&a).with_descriptions(&doc);
                if draft.offered(cell)?.1 == value.trim() { return Ok(String::new()); }
                let (start, finish) = self.cell_dates(&a.id);
                let or_data_date = |date: String| if date.is_empty() { doc.input.project.data_date.clone() } else { date };
                draft.take(cell, value, (&or_data_date(start), &or_data_date(finish)));
                self.apply(draft.command()?)?;
                Ok("Constraint applied. F9 recalculates; F10 commits.".into())
            }
            _ => Err("This column is read-only.".into()),
        }
    }

    /// The Confirmation for a typed Start or Finish (date_constraint.rs). The constraint is tried on a copy first,
    /// so a date or activity the Status tab would refuse is refused in the cell, which stays open.
    fn offer_date_constraint(&mut self, doc: &ProjectDocument, a: &Activity, edge: crate::date_constraint::Edge, value: &str) -> Result<String, String> {
        let prompt = crate::date_constraint::Prompt::new(&a.id, edge, value)?;
        if let Ok(mut trial) = sam_commands::Session::new(doc.clone()) {
            trial.execute(prompt.command())?;
        }
        // The Confirmation asks; the status line stays as it was until it is answered.
        self.open_dialog(crate::dialogs::Dialog::DateConstraint(prompt));
        Ok(String::new())
    }

    fn commit_custom_cell(&mut self, row: &str, field: &CustomField, value: &str) -> Result<String, String> {
        let s = self.session.as_ref().ok_or("Open a project first.")?;
        let command = match field.source {
            FieldSource::ActivityCode => {
                let existing = sam_commands::activity_code_assignments(s.document())?.into_iter().any(|r| r.activity_id == row && r.code_id == field.id);
                if value.is_empty() && !existing {
                    return Ok(String::new());
                }
                let mut draft = crate::activity_code_assignments_ui::Draft::new(s, row, if existing { &field.id } else { "" }, value.is_empty())?;
                draft.code_id.clone_from(&field.id);
                draft.value_id = value.to_owned();
                draft.command(s)?
            }
            FieldSource::ActivityUdf => {
                use sam_domain::activity_udf::DataType as D;
                let clear = value.trim().is_empty();
                let draft = match crate::activity_udf_ui::Draft::value(s, row, &field.id, clear) {
                    Ok(draft) => draft,
                    // Clearing a field that holds no value changes nothing.
                    Err(_) if clear => return Ok(String::new()),
                    Err(e) => return Err(e),
                };
                let mut draft = draft;
                if draft.data_type == D::Indicator {
                    draft.color = (!clear).then(|| serde_json::from_value(serde_json::Value::String(value.to_owned()))).transpose().map_err(|_| "Choose Red, Yellow, Green or Blue.".to_owned())?;
                } else {
                    draft.text = value.trim().to_owned();
                }
                draft.command(s)?
            }
            _ => return Err("This column is read-only.".into()),
        };
        self.apply(command)?;
        Ok("Value changed. Undo is available.".into())
    }

    /// New names for projects that are not open (the Projects window's Replace and Spell Check, r8 look): each project is
    /// read from the workspace, its name set through the same project edit as the Name cell, and saved at once. Returns
    /// how many were saved and, for each project left alone, why (shared workspace, open in another tab, edit refused).
    pub(crate) fn rename_closed_projects(&mut self, names: &[(String, String)]) -> (usize, Vec<String>) {
        let mut done = 0;
        let mut left = Vec::new();
        for (id, name) in names {
            if self.lan.active() {
                left.push(format!("{id}: a shared workspace project's name is changed from the shared project"));
                continue;
            }
            if self.open_projects.other.contains_key(id) {
                left.push(format!("{id}: it is open in another tab; close it first"));
                continue;
            }
            let Some(store) = self.store.as_mut() else {
                left.push(format!("{id}: no workspace is open"));
                continue;
            };
            let result = sam_commands::Session::open(store, id).and_then(|mut session| {
                let mut draft = crate::project_fields_ui::Draft::new(session.document(), crate::project_fields_ui::Tab::General);
                draft.set_cell(ProjectCell::Name, name)?;
                // A new name also names the root WBS, so it goes through the reviewed route (the desktop's Review step).
                match session.route_for_review(draft.command()?)? {
                    sam_commands::ReviewRoute::Review(preview) => session.apply_review_preview(preview)?,
                    sam_commands::ReviewRoute::Direct => session.execute(draft.command()?)?,
                }
                session.save(store).map(|_| ())
            });
            match result {
                Ok(()) => done += 1,
                Err(e) => left.push(format!("{id}: {e}")),
            }
        }
        if done > 0 {
            if let Err(e) = self.refresh_projects() {
                self.report(Err(e));
            }
        }
        (done, left)
    }

    /// The Projects window's name changes (Replace All, Spell Check): the open project's own edit, the others saved
    /// through `rename_closed_projects`. Returns the words for the status line.
    pub(crate) fn apply_project_names(&mut self, names: &[(String, String)]) -> Result<String, String> {
        let open_id = self.session.as_ref().map(|s| s.document().input.project.id.clone());
        let mut done = 0;
        let mut closed = Vec::new();
        for (id, name) in names {
            if open_id.as_deref() == Some(id.as_str()) {
                self.commit_project_name(name)?;
                done += 1;
            } else {
                closed.push((id.clone(), name.clone()));
            }
        }
        let (saved, left) = self.rename_closed_projects(&closed);
        let mut text = format!("{} project name(s) changed.", done + saved);
        if !left.is_empty() {
            text.push_str(&format!(" Not changed: {}.", left.join("; ")));
        }
        Ok(text)
    }

    pub(crate) fn commit_project_name(&mut self, name: &str) -> Result<String, String> {
        self.commit_project_cell(ProjectCell::Name, name)
    }

    fn commit_project_cell(&mut self, field: ProjectCell, value: &str) -> Result<String, String> {
        let doc = self.cell_doc()?;
        let mut draft = crate::project_fields_ui::Draft::new(doc, crate::project_fields_ui::Tab::General);
        draft.set_cell(field, value)?;
        let command = draft.command()?;
        self.apply(command)?;
        Ok("Project details updated. Undo is available.".into())
    }

    fn commit_wbs_cell(&mut self, row: &str, name: Option<&str>, parent: Option<&str>) -> Result<String, String> {
        let doc = self.cell_doc()?;
        let node = doc.input.wbs.iter().find(|w| w.id == row).ok_or("Select a WBS row.")?;
        let command = Command::EditWbs {
            id: node.id.clone(),
            name: name.map_or_else(|| doc.wbs_names.get(row).cloned().unwrap_or_default(), str::to_owned),
            parent: parent.map(str::to_owned).or_else(|| node.parent.clone()),
        };
        self.apply(command)?;
        Ok("WBS updated. Undo is available.".into())
    }

    fn commit_planner_cell(&mut self, table: Table, row: &str, c: P, value: &str) -> Result<String, String> {
        match (table, c) {
            (Table::Projects, P::Name) => self.commit_project_cell(ProjectCell::Name, value),
            (Table::Projects, P::PlannedStart) => self.commit_project_cell(ProjectCell::PlannedStart, value),
            (Table::Projects, P::DataDate) => self.commit_project_cell(ProjectCell::DataDate, value),
            (Table::Projects, P::MustFinishBy) => self.commit_project_cell(ProjectCell::MustFinishBy, value),
            (Table::Projects, P::Status) => self.commit_project_cell(ProjectCell::Status, value),
            (Table::Projects, P::Id) => self.commit_project_id(row, value),
            (Table::Wbs, P::Name) => self.commit_wbs_cell(row, Some(value), None),
            (Table::Wbs, P::Id) => self.commit_rename(Table::Wbs, row, value),
            (Table::Wbs, P::Parent) => self.commit_wbs_cell(row, None, Some(value)),
            (Table::Wbs, P::EstWeight) => {
                self.apply(Command::TopDown { op: sam_domain::top_down::Op::SetWbsWeight { id: row.to_owned(), weight: Some(value.trim().to_owned()) } })?;
                Ok("Est Weight changed. Undo is available; Top Down Estimation spreads by it.".into())
            }
            (Table::Assignments, P::PlannedUnits | P::RemainingUnits) => {
                let (activity, resource) = assignment_parts(row)?;
                let (_, a) = self.cell_activity(activity)?;
                let r = a.resources.iter().filter_map(|v| sam_domain::assignments::ResourceAssignment::read(v).ok())
.find(|r| r.resource_id == resource).ok_or("The assignment is no longer on this activity.")?;
                // Typed in the standard units; a cell left as it was shown keeps the stored digits.
                let read = |stored: &str| if value.trim() == crate::rate_display::units_for_edit(stored) { Ok(stored.to_owned()) } else { crate::rate_display::parse_units(value) };
                let (planned, remaining) = if c == P::PlannedUnits { (read(&r.planned_units_hours)?, r.remaining_units_hours) } else { (r.planned_units_hours.clone(), read(&r.remaining_units_hours)?) };
                self.apply(Command::EditResourceAssignment {
                    activity_id: activity.to_owned(),
                    resource_id: resource.to_owned(),
                    planned_units_hours: planned,
                    remaining_units_hours: remaining,
                })?;
                Ok("Assignment updated. Undo is available.".into())
            }
            (Table::Assignments, P::ActualUnits) => {
                let (activity, resource) = assignment_parts(row)?;
                let (doc, a) = self.cell_activity(activity)?;
                let (doc, a) = (doc.clone(), a.clone());
                let (start, finish) = self.cell_dates(activity);
                let command = crate::progress_dialog::Draft::new(&a, &doc)
.cell_command(CellChange::AssignmentActual { resource: resource.to_owned(), units: value.to_owned() }, &start, &finish)?;
                self.apply(command)?;
                Ok("Assignment progress applied. F9 checks sequence and recalculates; F10 commits.".into())
            }
            _ => Err("This column is read-only.".into()),
        }
    }

    /// The Activity Details Resources tab's Budgeted, Actual and Remaining Units cells: the Resource Assignments
    /// window's own cell route for the assignment of `resource` on `activity`, typed in the standard units.
    pub(crate) fn commit_assignment_units(&mut self, activity: &str, resource: &str, column: P, value: &str) -> Result<String, String> {
        self.commit_planner_cell(Table::Assignments, &assignment_key(activity, resource), column, value)
    }

    /// The table the main window shows (the Resource Assignments table lives in its own window).
    pub(crate) fn main_cell_table(&self) -> Table {
        match self.view {
            View::Activities => Table::Activities,
            View::Wbs => Table::Wbs,
            View::Projects => Table::Projects,
            View::Resources => Table::Resources,
            View::Assignments => Table::Assignments,
            // Risks, Project Issues and Project Thresholds have no in-cell table; the Activities grid stays idle.
            View::Risks | View::Issues | View::Thresholds | View::Tracking | View::Reports | View::WindowAnalysis => Table::Activities,
        }
    }

    /// The table's keys (cell_edit::keys), read before the window's other shortcuts.
    pub(crate) fn cell_keys(&mut self, ctx: &egui::Context, table: Table) {
        if ctx.egui_wants_keyboard_input() || !self.cells.shown(table, ctx.cumulative_pass_nr()) {
            return;
        }
        let events = cell_edit::keys(ctx, self.cells.get(table));
        if !events.is_empty() {
            self.cells.get_mut(table).drop_focus = true;
        }
        self.cells.get_mut(table).outbox.extend(events);
    }

    /// Whether a double-click opened (or will open) a cell editor, so the row's own double-click action waits.
    pub(crate) fn cell_takes_double_click(&self, table: Table) -> bool {
        let grid = self.cells.get(table);
        grid.editing.is_some()
            || grid.outbox.iter().any(|e| matches!(e, CellEvent::Begin { row, col, double: true, .. } if self.cell_spec(table, row, *col).is_ok()))
    }

    /// Carry out what the user did in a table this frame.
    pub(crate) fn run_cells(&mut self, ctx: &egui::Context, table: Table) {
        let events = std::mem::take(&mut self.cells.get_mut(table).outbox);
        for event in events {
            self.cell_event(ctx, table, event);
        }
        if std::mem::take(&mut self.cells.get_mut(table).drop_focus) {
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
    }

    fn cell_event(&mut self, ctx: &egui::Context, table: Table, event: CellEvent) {
        match event {
            CellEvent::Begin { row, col, seed, double } => {
                // In the Projects window a double-click opens the project (SAM's choice, kept); F2, typing and a
                // second click on the current cell edit it.
                if double && table == Table::Projects {
                    return;
                }
                match self.cell_spec(table, &row, col) {
                    Ok(spec) => self.cells.get_mut(table).begin(row, col, spec, seed),
                    // A double-click on a read-only cell keeps the row's own double-click action.
                    Err(_) if double => {}
                    // r28 walk A5: a cell that cannot be edited says why, as a note rather than a failure: a second click on
                    // the project's own WBS row showed "The project's own WBS element is named by the project..." as an error.
                    Err(reason) => {
                        self.message = reason;
                        self.failure = false;
                    }
                }
            }
            CellEvent::Commit { row, col, text, then } => {
                let unchanged = self.cells.get(table).editing.as_ref().is_some_and(|e| e.original == text);
                let result = if unchanged { Ok(String::new()) } else { self.commit_cell(table, &row, col, &text) };
                match result {
                    Ok(message) => {
                        cell_edit::release_focus(ctx, self.cells.get(table));
                        self.cells.get_mut(table).editing = None;
                        if !message.is_empty() {
                            self.report(Ok(message));
                        }
                        self.cell_move(table, then);
                    }
                    Err(error) => {
                        // The standard behaviour keeps the cell open on a value it refuses, and the cell stays the current one.
                        self.report(Err(error));
                        let grid = self.cells.get_mut(table);
                        if let Some(editing) = grid.editing.as_mut() {
                            editing.fresh = true;
                            editing.select_all = false;
                            grid.row.clone_from(&editing.row);
                            grid.col = editing.col;
                        }
                    }
                }
            }
            CellEvent::Cancel => {
                cell_edit::release_focus(ctx, self.cells.get(table));
                self.cells.get_mut(table).editing = None;
            }
            CellEvent::Move(step) => self.cell_move(table, step),
            CellEvent::FillDown => self.fill_down(table),
            CellEvent::RangeCopy => self.range_copy(ctx, table),
            CellEvent::RangePaste => self.range_paste(table),
        }
    }

    /// Move the current cell and select its row, as the standard arrows do.
    fn cell_move(&mut self, table: Table, step: Move) {
        if step == Move::Stay {
            return;
        }
        let before = self.cells.get(table).row.clone();
        let Some(row) = self.cells.get_mut(table).go(step) else { return };
        if row == before {
            return;
        }
        match table {
            Table::Activities => {
                if self.select_activity(row.clone()) {
                    self.selected_activities = std::iter::once(row.clone()).collect();
                    self.selection_anchor.clone_from(&row);
                    if let Some(wbs) = self.session.as_ref().and_then(|s| s.document().input.activities.iter().find(|a| a.id == row).map(|a| a.wbs.clone())) {
                        self.selected_wbs = wbs;
                    }
                } else {
                    self.cells.get_mut(table).row = before;
                }
            }
            Table::Wbs => self.selected_wbs = row,
            Table::Projects => self.selected_project = row,
            Table::Resources => self.selected_resource = row,
            Table::Assignments => self.selected_assignment = row,
        }
    }

    /// The selected rows in table order: the rows Fill Down and Range Paste write to.
    fn cell_selected_rows(&self, table: Table) -> Vec<String> {
        let grid = self.cells.get(table);
        match table {
            Table::Activities => grid.rows.iter().filter(|r| self.selected_activities.contains(*r)).cloned().collect(),
            _ => grid.rows.iter().filter(|r| **r == grid.row).cloned().collect(),
        }
    }

    /// Edit > Fill Down (Ctrl+E): the first selected row's value to the other selected rows, in the current column.
    /// The standard behaviour: "The text will always be copied from the first row you select to the subsequent rows you select"; the
    /// source cell must be editable.
    pub(crate) fn fill_down(&mut self, table: Table) {
        let rows = self.cell_selected_rows(table);
        if rows.len() < 2 {
            self.report(Ok(crate::menus::key_label("Select two or more rows (Ctrl+click), then Fill Down copies the first one's value in the current column to the others.")));
            return;
        }
        let col = self.cells.get(table).col;
        let first = self.cells.get(table).first.clone();
        let first = if rows.contains(&first) { first } else { rows[0].clone() };
        let value = match self.cell_spec(table, &first, col) {
            Ok(spec) => spec.value,
            Err(reason) => {
                self.report(Err(format!("Fill Down copies from an editable cell: {reason}")));
                return;
            }
        };
        let targets: Vec<String> = rows.into_iter().filter(|r| *r != first).collect();
        // Activity names fill down as one change (one Undo, one Review), like Global Change of names.
        if matches!(self.cells.get(table).columns.get(col), Some(Column::Activity(A::Name))) {
            let changes = targets.iter().filter_map(|id| {
                let old = self.session.as_ref()?.document().activity_names.get(id)?.clone();
                (old != value).then(|| sam_commands::GlobalNameChange { activity_id: id.clone(), old_name: old, new_name: value.clone() })
            }).collect::<Vec<_>>();
            let n = changes.len();
            let result = if n == 0 { Ok(()) } else { self.apply(Command::GlobalNames { changes }) };
            self.report(result.map(|()| format!("Filled down to {n} row(s). Undo is available.")));
            return;
        }
        let targets: Vec<(String, String)> = targets.into_iter().map(|row| (row, value.clone())).collect();
        let result = self.commit_cells_as_one(table, col, targets, "Fill Down", true);
        self.report(result.map(|(done, _, confirming)| if confirming {
            "Confirm the first row's change, then Fill Down again for the other rows.".to_owned()
        } else {
            format!("Filled down to {done} row(s). Undo is available.")
        }));
    }

    /// Several cells of one column changed by ONE action (Fill Down, Range Paste): every row's command is gathered and
    /// applied as one change, one Review Changes and one Undo step, all or none (edit_rules.rs rule 2). Before, each
    /// row was its own Undo step and a reviewed or shared row stopped the rest. A row whose value is already there is
    /// skipped; with `skip_read_only`, a read-only cell is skipped as the standard behaviour skips it (else it refuses the action). A row
    /// whose column asks a Confirmation of its own (a typed date of an unstarted activity) refuses the action when
    /// other rows are filled with it; as the first row it opens that Confirmation as one typed cell does and the rest
    /// wait. Returns (changed, skipped, waiting on the first row's Confirmation).
    fn commit_cells_as_one(&mut self, table: Table, col: usize, targets: Vec<(String, String)>, what: &str, skip_read_only: bool) -> Result<(usize, usize, bool), String> {
        let (mut done, mut skipped) = (0, 0);
        let dialog_before = self.dialog.is_some();
        let gathered = self.apply_as_one(|app| {
            for (row, value) in &targets {
                match app.cell_spec(table, row, col) {
                    Ok(spec) if spec.value == *value => continue,
                    Ok(_) => {}
                    Err(_) if skip_read_only => {
                        skipped += 1;
                        continue;
                    }
                    Err(e) => return Err(format!("{what} stopped at {row}: {e}. Nothing was changed.")),
                }
                app.commit_cell(table, row, col, value).map_err(|e| format!("{what} stopped at {row}: {e}. Nothing was changed."))?;
                done += 1;
                // A row that took a route of its own (a Confirmation, or a change staged outside the gathered action)
                // cannot be part of one change with other rows.
                if (app.dialog.is_some() && !dialog_before) || app.review_staged.is_some() {
                    if done == 1 && app.edit_group.as_ref().is_some_and(Vec::is_empty) {
                        return Ok(true);
                    }
                    app.review_staged = None;
                    if !dialog_before {
                        app.dialog = None;
                    }
                    return Err(format!("{what} stopped at {row}: this row asks for a Confirmation of its own; change it on its own. Nothing was changed."));
                }
            }
            Ok(false)
        });
        // When the first row opened its own Confirmation, it is answered as one typed cell is; the rest are not filled.
        Ok((done, skipped, gathered?))
    }

    /// Range Copy (Shift+Ctrl+C): the current column's values of the selected rows, kept for Range Paste and put on
    /// the clipboard (one value per line).
    fn range_copy(&mut self, ctx: &egui::Context, table: Table) {
        let col = self.cells.get(table).col;
        let rows = self.cell_selected_rows(table);
        let values: Vec<String> = rows.iter().filter_map(|r| self.cell_spec(table, r, col).ok().map(|s| s.value)).collect();
        if values.is_empty() {
            self.report(Err("Range Copy copies editable cells: select a row and an editable column.".into()));
            return;
        }
        ctx.copy_text(values.join("\n"));
        let n = values.len();
        self.cells.get_mut(table).range = values;
        self.report(Ok(crate::menus::key_label(&format!("{n} cell(s) copied. Range Paste (Shift+Ctrl+V) pastes them from the current cell down."))));
    }

    /// Range Paste (Shift+Ctrl+V): the copied values from the current cell down, one per row (one value fills every
    /// selected row). Read-only cells are skipped as expected.
    fn range_paste(&mut self, table: Table) {
        let values = self.cells.get(table).range.clone();
        if values.is_empty() {
            self.report(Err(crate::menus::key_label("Range Copy (Shift+Ctrl+C) a cell or column first.")));
            return;
        }
        let grid = self.cells.get(table);
        let col = grid.col;
        let selected = self.cell_selected_rows(table);
        let targets: Vec<(String, String)> = if values.len() == 1 && selected.len() > 1 {
            selected.into_iter().map(|r| (r, values[0].clone())).collect()
        } else {
            let start = grid.rows.iter().position(|r| *r == grid.row).unwrap_or(0);
            grid.rows.iter().skip(start).cloned().zip(values).collect()
        };
        let result = self.commit_cells_as_one(table, col, targets, "Range Paste", true);
        self.report(result.map(|(done, skipped, confirming)| if confirming {
            "Confirm the first cell's change, then Range Paste again for the rest.".to_owned()
        } else {
            format!("Pasted {done} cell(s){}. Undo is available.", if skipped > 0 { format!("; {skipped} read-only skipped") } else { String::new() })
        }));
    }
}
