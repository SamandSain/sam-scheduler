//! Project, activity and WBS editing dialogs.
//!
//! The dialog names and fields come from help and are to be confirmed by
//! the interface inventory; the labels and wording are SAM's own. Every durable change is
//! one existing `Command` sent through `App::apply`, so a standalone project shows Review Changes
//! and stages the change in the working copy for Commit, and a shared project sends it to the
//! server's reviewed route (activity network for relationships and steps, WBS for merge/delete):
//!
//! - `LinkPicker`: Assign Predecessors / Assign Successors as the 25.12 release's windows: one activity per Assign,
//!   The standard default type and no lag (`Command::AddRelationships`), Remove (`Command::Unlink`).
//! - `WbsMergeDelete`: Merge or Delete WBS Element(s) for the selected WBS (`MergeWbs`,
//!   `DeleteWbsBranch`).
//! - `SelectByWbs`: Select Activities by WBS with Select WBS; changes only the selection.
//! - `StepTemplatePicker`: Assign Activity Step Templates to the selected activities
//!   (`Edit::ApplyTemplateToActivities`).
//! - `WorkProducts` (part 2): Project > Work Products and Documents with Assign WBS or Activities; add or
//!   remove a document and assign it to or remove it from one activity per click (`Record::Document`,
//!   `Record::Link`, `Edit::UnlinkDocument`).
//! - `WbsCategoryPicker` (part 3): Select WBS Category Value for the selected WBS element, over the Admin Categories
//!   WBS category values; Select assigns, Clear removes (`Command::SetWbsCategory`, the WBS route). The standard behaviour opens it by
//!   double-clicking the WBS category column of the WBS window; SAM's WBS table has no configurable columns yet, so
//!   it opens from the WBS element's right-click menu.
use crate::lang::{told, tr, trs, word};
#[cfg(target_arch = "wasm32")]
use sam_commands::SessionLocal as _;
use crate::grid_role::CellWidth;
use crate::app::App;
use eframe::egui;
use sam_commands::{Command, editing_batches::NewRelationship};
use sam_domain::{
    activity_details::{self, Edit, Record},
    workspace::ProjectDocument,
};
use std::collections::BTreeSet;

/// One activity offered in Select Activity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub id: String,
    pub name: String,
    pub wbs: String,
    /// A relationship in the dialog's direction already exists; the row is shown but cannot be ticked.
    pub linked: bool,
}

/// The activities Select Activity lists for `target`: every other activity whose ID or name
/// contains `search` (any case), in WBS order and then by Activity ID.
pub fn candidates(doc: &ProjectDocument, target: &str, predecessors: bool, search: &str) -> Vec<Candidate> {
    let needle = search.trim().to_lowercase();
    let wbs_order: std::collections::BTreeMap<&str, usize> =
        doc.input.wbs.iter().enumerate().map(|(i, w)| (w.id.as_str(), i)).collect();
    let mut rows: Vec<Candidate> = doc
.input
.activities
.iter()
.filter(|a| a.id != target)
.map(|a| {
            let name = doc.activity_names.get(&a.id).cloned().unwrap_or_default();
            let linked = doc.input.relationships.iter().any(|r| {
                if predecessors { r.predecessor == a.id && r.successor == target } else { r.predecessor == target && r.successor == a.id }
            });
            Candidate { id: a.id.clone(), name, wbs: a.wbs.clone(), linked }
        })
.filter(|c| needle.is_empty() || c.id.to_lowercase().contains(&needle) || c.name.to_lowercase().contains(&needle))
.collect();
    rows.sort_by(|a, b| {
        let key = |c: &Candidate| (wbs_order.get(c.wbs.as_str()).copied().unwrap_or(usize::MAX), c.id.clone());
        key(a).cmp(&key(b))
    });
    rows
}

/// The relationships an Assign makes: the target is the successor of each chosen predecessor, or
/// the predecessor of each chosen successor.
pub fn links(target: &str, predecessors: bool, chosen: &BTreeSet<String>, relationship_type: &str, lag_hours: i32) -> Vec<NewRelationship> {
    chosen
.iter()
.map(|other| {
            let (predecessor, successor) = if predecessors { (other.clone(), target.to_owned()) } else { (target.to_owned(), other.clone()) };
            NewRelationship { predecessor, successor, relationship_type: relationship_type.to_owned(), lag_hours }
        })
.collect()
}

/// it, Close, Assign, Remove and Help (Assign and Remove greyed until a row allows them). Assign links the chosen
/// activity at once with the standard default type and no lag and the window stays open for the next one; Remove takes the
/// link off. Each change is the relationship command the Relationships tab sends. bands the list by WBS; SAM's
/// list is flat.
#[derive(Debug)]
pub struct LinkPicker {
    pub target: String,
    pub predecessors: bool,
    pub(crate) picker: crate::assign_picker::Picker,
    pub(crate) message: Option<Result<String, String>>,
}

const LINKS_HELP: &str = "Choose an activity and click Assign to link it to the selected activity with the default relationship type (Finish to Start) and no lag; change the type or lag in the Relationships tab. Remove takes the link off. Search narrows the list by Activity ID or name.";

impl LinkPicker {
    pub fn new(target: String, predecessors: bool) -> Self {
        // The standard behaviour opens on "Display: All Activities".
        let picker = crate::assign_picker::Picker { scope: crate::assign_picker::Scope::All, ..Default::default() };
        Self { target, predecessors, picker, message: None }
    }

    pub fn title(&self) -> &'static str {
        if self.predecessors { "Assign Predecessors" } else { "Assign Successors" }
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, self.title());
        let Some(doc) = app.session.as_ref().map(|s| s.document().clone()) else {
            return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
        };
        let candidates = candidates(&doc, &self.target, self.predecessors, "");
        let rows: Vec<crate::assign_picker::Row> = candidates.iter()
.map(|c| crate::assign_picker::Row { id: c.id.clone(), name: c.name.clone(), in_project: true })
.collect();
        let selected = self.picker.selected.clone().and_then(|s| candidates.iter().find(|c| c.id == s).map(|c| (c.id.clone(), c.linked)));
        let can_assign = selected.as_ref().is_some_and(|(_, linked)| !linked);
        let can_remove = selected.as_ref().is_some_and(|(_, linked)| *linked);
        let pressed = crate::assign_picker::show_buttons(ui, &mut self.picker, "Activities", "Activity", &rows, [can_assign, can_remove, false], None, LINKS_HELP);
        if let Some(m) = &self.message {
            match m {
                Ok(t) => ui.label(told(t)),
                Err(t) => ui.colored_label(crate::theme::CRITICAL, told(t)),
            };
        }
        if let Some((other, _)) = selected {
            let (predecessor, successor) = if self.predecessors { (other.clone(), self.target.clone()) } else { (self.target.clone(), other.clone()) };
            if pressed.assign {
                let chosen = BTreeSet::from([other.clone()]);
                let command = Command::AddRelationships {
                    links: links(&self.target, self.predecessors, &chosen, &sam_commands::default_relationship_type(), 0),
                };
                self.message = Some(app.apply(command).map(|()| format!("{predecessor} now precedes {successor}. Review it, then Commit saves.")));
            } else if pressed.remove {
                self.message = Some(app.apply(Command::Unlink { predecessor: predecessor.clone(), successor: successor.clone() })
.map(|()| format!("{predecessor} no longer precedes {successor}. Review it, then Commit saves.")));
            }
        }
        (pressed.close, None)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WbsChoice {
    Merge,
    Delete,
}

#[derive(Debug)]
pub struct WbsMergeDelete {
    pub id: String,
    pub choice: WbsChoice,
}

/// Plain counts for the review text: child WBS elements, and activities directly under the node
/// and anywhere in its branch.
pub fn wbs_contents(doc: &ProjectDocument, id: &str) -> (usize, usize, usize) {
    let children = doc.input.wbs.iter().filter(|w| w.parent.as_deref() == Some(id)).count();
    let direct = doc.input.activities.iter().filter(|a| a.wbs == id).count();
    let branch = sam_domain::wbs::branch_ids(&doc.input.wbs, id).unwrap_or_default();
    let all = doc.input.activities.iter().filter(|a| branch.contains(&a.wbs)).count();
    (children, direct, all)
}

impl WbsMergeDelete {
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Merge or Delete WBS");
        let Some(doc) = app.session.as_ref().map(|s| s.document()) else {
            return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
        };
        let name = doc.wbs_names.get(&self.id).cloned().unwrap_or_default();
        let parent = doc.input.wbs.iter().find(|w| w.id == self.id).and_then(|w| w.parent.clone()).unwrap_or_default();
        let parent_name = doc.wbs_names.get(&parent).cloned().unwrap_or_default();
        let (children, direct, all) = wbs_contents(doc, &self.id);
        ui.label(trs(format!("WBS {}  {name}: {children} child elements, {direct} activities directly under it, {all} in the branch.", self.id)));
        ui.radio_value(&mut self.choice, WbsChoice::Merge, trs(format!("Merge into the parent {parent} {parent_name}")));
        ui.small(tr("Child elements take this element's place under the parent in their current order; its own activities move to the parent."));
        ui.radio_value(&mut self.choice, WbsChoice::Delete, tr("Delete this element and all elements below it"));
        ui.small(tr("Available only when the branch holds no activities. Relationships are never removed by this dialog."));
        let kept = self.choice != WbsChoice::Merge && all != 0;
        let (ok, cancel) = crate::dialogs::footer_why(ui, "Apply", kept.then_some("This branch still has activities, so it cannot be deleted. Move them first, or merge the element."));
        if !ok {
            return (cancel, None);
        }
        let id = self.id.clone();
        let (command, done) = match self.choice {
            WbsChoice::Merge => (Command::MergeWbs { id }, "WBS element merged into its parent. Undo is available."),
            WbsChoice::Delete => (Command::DeleteWbsBranch { id }, "WBS branch deleted. Undo is available."),
        };
        let result = app.apply(command).map(|()| {
            app.selected_wbs = parent;
            done.to_owned()
        });
        (false, Some(result))
    }
}

#[derive(Debug)]
pub struct SelectByWbs {
    pub wbs: String,
    pub include_lower: bool,
}

/// The activities Select Activities by WBS selects.
pub fn activities_in(doc: &ProjectDocument, wbs: &str, include_lower: bool) -> BTreeSet<String> {
    let scope: Vec<String> = if include_lower {
        sam_domain::wbs::branch_ids(&doc.input.wbs, wbs).unwrap_or_default()
    } else {
        vec![wbs.to_owned()]
    };
    doc.input.activities.iter().filter(|a| scope.contains(&a.wbs)).map(|a| a.id.clone()).collect()
}

impl SelectByWbs {
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Select Activities by WBS");
        let Some(doc) = app.session.as_ref().map(|s| s.document()) else {
            return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
        };
        ui.label(tr("Select WBS"));
        let depth = |id: &str| {
            let mut d = 0;
            let mut at = doc.input.wbs.iter().find(|w| w.id == id);
            while let Some(p) = at.and_then(|w| w.parent.as_deref()) {
                d += 1;
                at = doc.input.wbs.iter().find(|w| w.id == p);
                if d > doc.input.wbs.len() { break; }
            }
            d
        };
        // Window rules 8 and 10 (r18 walk): the WBS tree in a framed list as wide as its widest row, each element indented
        // under its parent with the WBS icon (it was bare rows stretched across the whole dialog, "- " for the levels).
        let rows: Vec<(String, usize, String)> = doc
.input
.wbs
.iter()
.map(|w| {
                let name = doc.wbs_names.get(&w.id).cloned().unwrap_or_default();
                let text = match (w.id.as_str(), name.is_empty()) {
                    ("ROOT", false) => name,
                    (_, true) => w.id.clone(),
                    _ => format!("{} ({})", name, w.id),
                };
                (w.id.clone(), depth(&w.id), text)
            })
.collect();
        let widest = rows
.iter()
.map(|(_, d, text)| crate::layout::SP_XL * *d as f32 + 16. + crate::layout::SP_XS + ui.painter().layout_no_wrap(text.clone(), crate::theme::font(crate::theme::BODY), crate::theme::INK).size().x)
.fold(220., f32::max);
        let width = widest + 2. * crate::kit::PAD;
        // A tree row is an interactive row's height (icon and label), taller than the kit's table row: every row shows.
        let row_h = ui.spacing().interact_size.y + 4.;
        let height = (row_h * rows.len() as f32 + 6.).clamp(row_h * 4., 260.);
        crate::kit::list_frame(ui, "select-by-wbs", egui::vec2(width + 14., height), |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            for (id, d, text) in &rows {
                if crate::kit::leaf_row(ui, *d as f32, width, Some(crate::icons::IconId::Wbs), text, self.wbs == *id).clicked() {
                    self.wbs = id.clone();
                }
            }
        });
        ui.checkbox(&mut self.include_lower, tr("Include activities in lower WBS elements"));
        let ids = activities_in(doc, &self.wbs, self.include_lower);
        ui.label(trs(format!("{} activities will be selected", ids.len())));
        let (ok, cancel) = crate::dialogs::footer_why(ui, "Select", ids.is_empty().then_some("There are no activities here. Choose another WBS element."));
        if !ok {
            return (cancel, None);
        }
        let first = ids.iter().next().cloned().unwrap_or_default();
        if !app.select_activity(first.clone()) {
            return (false, Some(Err(app.message.clone())));
        }
        let n = ids.len();
        app.selected_activities = ids;
        app.selection_anchor = first;
        (false, Some(Ok(format!("{n} activities selected"))))
    }
}

#[derive(Debug)]
pub struct StepTemplatePicker {
    pub template: String,
}

/// The templates offered, as (ID, name, step count): the workspace's Activity Step Templates, then any the project
/// still holds itself.
pub fn templates(session: &sam_commands::Session) -> Vec<(String, String, usize)> {
    session.step_templates().into_iter().map(|t| (t.id, t.name, t.steps.len())).collect()
}

impl StepTemplatePicker {
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Assign Step Template");
        let Some(session) = app.session.as_ref() else {
            return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
        };
        let targets: Vec<String> = if app.selected_activities.is_empty() {
            (!app.selected.is_empty()).then(|| app.selected.clone()).into_iter().collect()
        } else {
            app.selected_activities.iter().cloned().collect()
        };
        ui.label(trs(format!("Selected activities: {}", targets.len())));
        let list = templates(session);
        if list.is_empty() {
            ui.label(tr("No step templates yet. Create one in Enterprise > Activity Step Templates."));
        }
        for (id, name, n) in &list {
            ui.radio_value(&mut self.template, id.clone(), trs(format!("{id}  {name}  ({n} steps)")));
        }
        ui.small(tr("The template's steps are added to each selected activity, not yet completed. If an activity already uses one of the step IDs, nothing is added."));
        let why = if targets.is_empty() {
            Some("Select the activities first, in the Activities window.")
        } else if !list.is_empty() && !list.iter().any(|t| t.0 == self.template) {
            Some("Choose a step template.")
        } else if list.is_empty() {
            Some("There is no step template to assign yet.")
        } else {
            None
        };
        let (ok, cancel) = crate::dialogs::footer_why(ui, "Assign", why);
        if !ok {
            return (cancel, None);
        }
        let n = targets.len();
        let edit = Edit::ApplyTemplateToActivities { template_id: self.template.clone(), activity_ids: targets };
        (false, Some(app.apply(Command::EditActivityDetails { edit }).map(|()| format!("Step template added to {n} activities; Commit saves"))))
    }
}

/// Project > Work Products and Documents with Assign WBS or Activities (UI-02 part 2). The project's documents
/// (`Record::Document`) and, for the chosen one, the activities it is assigned to (`Record::Link`). Each button is
/// one `Command::EditActivityDetails` through `App::apply`: Review Changes standalone, the activity-network
/// Preview/Commit route on a shared project. SAM links documents to activities only, not to WBS elements.
#[derive(Debug, Default)]
pub struct WorkProducts {
    pub document: String,
    pub search: String,
    pub new_id: String,
    pub new_name: String,
    pub new_description: String,
    pub new_location: String,
}

/// The project's work products and documents, as (ID, name, location), in record order.
pub fn documents(doc: &ProjectDocument) -> Vec<(String, String, String)> {
    activity_details::editable(doc)
.unwrap_or_default()
.into_iter()
.filter_map(|r| match r {
            Record::Document { id, name, location, .. } => Some((id, name, location)),
            _ => None,
        })
.collect()
}

/// The activities `document_id` is assigned to (IDs compared ignoring case, as the record key does).
pub fn assigned_activities(doc: &ProjectDocument, document_id: &str) -> BTreeSet<String> {
    activity_details::editable(doc)
.unwrap_or_default()
.into_iter()
.filter_map(|r| match r {
            Record::Link { activity_id, document_id: d, .. } if !activity_id.is_empty() && d.eq_ignore_ascii_case(document_id) => Some(activity_id),
            _ => None,
        })
.collect()
}

/// The edit Assign or Remove makes for one activity row.
pub fn assignment_edit(document_id: &str, activity_id: &str, assigned: bool) -> Edit {
    if assigned {
        Edit::UnlinkDocument { activity_id: activity_id.to_owned(), document_id: document_id.to_owned() }
    } else {
        Edit::Save { record: Record::Link { activity_id: activity_id.to_owned(), document_id: document_id.to_owned(), wbs_id: None, work_product: None, source_id: None }, replace: false }
    }
}

impl WorkProducts {
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Work Products and Documents");
        let Some(doc) = app.session.as_ref().map(|s| s.document()) else {
            return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
        };
        if let Err(e) = activity_details::editable(doc) {
            ui.colored_label(crate::theme::CRITICAL, told(e));
            return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
        }
        let list = documents(doc);
        if !list.iter().any(|d| d.0 == self.document) {
            self.document = list.first().map(|d| d.0.clone()).unwrap_or_default();
        }
        let rows = candidates(doc, "", true, &self.search);
        let assigned = assigned_activities(doc, &self.document);
        let mut action: Option<(Edit, String)> = None;
        if list.is_empty() {
            ui.label(tr("This project has no work products or documents yet. Add one below."));
        }
        egui::ScrollArea::vertical().id_salt("wp-documents").max_height(140.).show(ui, |ui| {
            for (id, name, location) in &list {
                let shown = if location.is_empty() { format!("{id}  {name}") } else { format!("{id}  {name}  ({location})") };
                ui.radio_value(&mut self.document, id.clone(), word(shown));
            }
        });
        if !self.document.is_empty() {
            let launch = app.launch_target_for(&self.document);
            if ui.add_enabled(launch.is_some(), crate::kit::cmd("Launch")).on_disabled_hover_text(tr("The document has no private or public file location")).clicked() {
                app.launch_document_by_id(&self.document);
            }
        }
        if !self.document.is_empty() && ui.add(crate::kit::cmd("Remove document")).clicked() {
            action = Some((Edit::RemoveDocument { id: self.document.clone() }, "Document removed; Commit saves".into()));
        }
        ui.collapsing(tr("Add a work product or document"), |ui| {
            crate::layout::form_grid("wp-new").num_columns(2).show(ui, |ui| {
                for (label, value) in [("ID", &mut self.new_id), ("Title", &mut self.new_name), ("Description", &mut self.new_description), ("Location", &mut self.new_location)] {
                    let l = ui.label(told(label));
                    ui.add(egui::TextEdit::singleline(value).cell_width(crate::kit::within(ui, 280.))).labelled_by(l.id);
                    ui.end_row();
                }
            });
            if ui.add_enabled(!self.new_id.trim().is_empty() && !self.new_name.trim().is_empty(), crate::kit::cmd("Add document")).clicked() {
                let record = Record::Document {
                    id: self.new_id.trim().to_owned(),
                    name: self.new_name.trim().to_owned(),
                    description: self.new_description.clone(),
                    location: self.new_location.trim().to_owned(),
                    media_type: String::new(),
                    author: None,
                    reference_number: None,
                    public_location: None,
                    private_location: None,
                    parent_document_id: None,
                    details: Default::default(),
                };
                action = Some((Edit::Save { record, replace: false }, "Document added; Commit saves".into()));
            }
        });
        if !self.document.is_empty() {
            crate::kit::rule(ui);
            crate::theme::strong(ui, trs(format!("Assign WBS or Activities: {}", self.document)));
            ui.small(trs(format!("Assigned to {} activities. SAM assigns documents to activities; WBS elements are not offered.", assigned.len())));
            crate::kit::row(ui, |ui| {
                let l = ui.label(tr("Find"));
                ui.text_edit_singleline(&mut self.search).labelled_by(l.id);
            });
            egui::ScrollArea::vertical().id_salt("wp-activities").max_height(220.).show(ui, |ui| {
                for c in &rows {
                    let on = assigned.contains(&c.id);
                    crate::kit::row(ui, |ui| {
                        ui.label(format!("{}  {}  [{}]{}", c.id, c.name, c.wbs, if on { "  assigned" } else { "" }));
                        if ui.small_button(if on { tr("Remove") } else { tr("Assign") }).clicked() {
                            let said = if on { format!("{} removed from {}; Commit saves", self.document, c.id) } else { format!("{} assigned to {}; Commit saves", self.document, c.id) };
                            action = Some((assignment_edit(&self.document, &c.id, on), said));
                        }
                    });
                }
            });
        }
        if let Some((edit, said)) = action {
            let adding = matches!(edit, Edit::Save { record: Record::Document { .. }, .. });
            let result = app.apply(Command::EditActivityDetails { edit }).map(|()| said);
            if adding && result.is_ok() {
                self.document = self.new_id.trim().to_owned();
                self.new_id.clear();
                self.new_name.clear();
                self.new_description.clear();
                self.new_location.clear();
            }
            return (false, Some(result));
        }
        (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None)
    }
}

/// Select WBS Category Value: the dialog's WBS element, the category's name and values from Admin Categories (or why
/// they could not be read), the highlighted value and the Value column's sort.
#[derive(Debug)]
pub struct WbsCategoryPicker {
    pub id: String,
    pub values: Result<(String, Vec<String>), String>,
    pub chosen: Option<String>,
    /// None: the dictionary's own order. Some(true): A to Z; Some(false): Z to A (clicking the Value label).
    pub sort: Option<bool>,
}

/// The values in the order shown: the dictionary's order, or by name ignoring case when the Value label was clicked.
pub fn category_rows(values: &[String], sort: Option<bool>) -> Vec<String> {
    let mut rows = values.to_vec();
    if let Some(ascending) = sort {
        rows.sort_by_key(|v| v.to_lowercase());
        if !ascending {
            rows.reverse();
        }
    }
    rows
}

/// The change Select (`chosen` Some) or Clear (`chosen` None) makes, or None when it would change nothing.
pub fn category_command(id: &str, current: Option<&str>, chosen: Option<&str>) -> Option<Command> {
    (current != chosen).then(|| Command::SetWbsCategory { id: id.to_owned(), value: chosen.map(str::to_owned) })
}

impl WbsCategoryPicker {
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Select WBS Category Value");
        let Some(doc) = app.session.as_ref().map(|s| s.document()) else {
            return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
        };
        let name = doc.wbs_names.get(&self.id).cloned().unwrap_or_default();
        let current = doc.wbs_categories.get(&self.id).cloned();
        crate::dialogs::browser_call::set_ctx(ui.ctx());
        if self.values.as_ref().is_err_and(|e| crate::dialogs::browser_call::is_busy(e)) {
            // Browser only: the server had not answered when the dialog opened.
            let again = app.read_wbs_category_values();
            if !again.as_ref().is_err_and(|e| crate::dialogs::browser_call::is_busy(e)) {
                self.values = again;
            }
        }
        let (category, values) = match &self.values {
            Ok((category, values)) => (category.clone(), values.clone()),
            Err(e) if crate::dialogs::browser_call::is_busy(e) => {
                ui.label(told(e.as_str()));
                return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
            }
            Err(e) => {
                ui.colored_label(crate::theme::CRITICAL, trs(format!("WBS category values unavailable: {e}")));
                return (crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(), None);
            }
        };
        ui.label(trs(format!("WBS {}  {name}", self.id)));
        ui.label(format!("{category}: {}", current.as_deref().unwrap_or("none assigned")));
        let heading = match self.sort {
            None => "Value",
            Some(true) => "Value (A to Z)",
            Some(false) => "Value (Z to A)",
        };
        if ui.button(told(heading)).on_hover_text(tr("Click to sort the values")).clicked() {
            self.sort = Some(!self.sort.unwrap_or(false));
        }
        let mut picked = None;
        egui::ScrollArea::vertical().max_height(260.).show(ui, |ui| {
            if values.is_empty() {
                ui.label(tr("Admin Categories hold no WBS category values. Add them on the WBS Categories tab."));
            }
            for value in category_rows(&values, self.sort) {
                let row = crate::file_grid::row(ui, self.chosen.as_deref() == Some(value.as_str()), &value);
                if row.clicked() {
                    self.chosen = Some(value.clone());
                }
                // Double-clicking a value assigns it, as Select does.
                if row.double_clicked() {
                    picked = Some(value);
                }
            }
        });
        ui.add_space(crate::layout::SP_MD);
        crate::kit::rule(ui);
        let (mut select, mut clear, mut cancel) = (false, false, false);
        crate::kit::row(ui, |ui| {
            select = crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Select"), |ui: &mut eframe::egui::Ui| ui.add_enabled(self.chosen.is_some() && self.chosen != current, crate::kit::cmd("Select"))).clicked();
            clear = crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Clear"), |ui: &mut eframe::egui::Ui| ui.add_enabled(current.is_some(), crate::kit::cmd("Clear"))).clicked();
            cancel = crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
        });
        let command = if let Some(value) = picked {
            category_command(&self.id, current.as_deref(), Some(&value))
        } else if select {
            category_command(&self.id, current.as_deref(), self.chosen.as_deref())
        } else if clear {
            category_command(&self.id, current.as_deref(), None)
        } else {
            return (cancel, None);
        };
        let Some(command) = command else {
            return (false, Some(Ok("The WBS category value is unchanged.".into())));
        };
        let done = if matches!(&command, Command::SetWbsCategory { value: None, .. }) {
            "WBS category value cleared. Undo is available."
        } else {
            "WBS category value assigned. Undo is available."
        };
        (false, Some(app.apply(command).map(|()| done.to_owned())))
    }
}

impl App {
    /// The Admin Categories WBS category name and values: the local workspace, or the shared server (any account
    /// may read them).
    fn read_wbs_category_values(&self) -> Result<(String, Vec<String>), String> {
        let saved: sam_domain::categories::Saved = if self.lan.active() {
            #[cfg(not(target_arch = "wasm32"))]
            {
                ui_blocking!(sam_lan_client::Client::from_env(&self.lan.target().0)?
.admin_get("/api/v1/admin-categories")
.map_err(|e| e.to_string()))?
            }
            // The browser asks as a job; the picker asks again each frame until the answer arrives.
            #[cfg(target_arch = "wasm32")]
            {
                let client = sam_lan_client::Client::from_env(&self.lan.target().0)?;
                crate::dialogs::browser_call::call("wbs-categories", || async move {
                    client.admin_get::<sam_domain::categories::Saved>("/api/v1/admin-categories").await.map_err(|e| e.to_string())
                })?
            }
        } else {
            match self.store.as_ref() {
                Some(store) => sam_commands::admin_categories::read(store)?,
                // The browser try-out has no workspace lists: the project's own category only.
                None if crate::app::in_tryout() => sam_domain::categories::Saved::default(),
                None => return Err("No workspace is open.".into()),
            }
        };
        Ok((saved.dictionary.wbs_category, saved.dictionary.wbs_values))
    }

    /// WBS window: Select WBS Category Value for the selected WBS element (UI-02).
    pub(crate) fn open_wbs_category_picker(&mut self) {
        let Some(doc) = self.session.as_ref().map(|s| s.document()) else {
            return self.report(Err("No project is open".into()));
        };
        let Some(node) = doc.input.wbs.iter().find(|w| w.id == self.selected_wbs) else {
            return self.report(Err("Select a WBS element first".into()));
        };
        let id = node.id.clone();
        let chosen = doc.wbs_categories.get(&id).cloned();
        let values = self.read_wbs_category_values();
        self.open_dialog(crate::dialogs::Dialog::WbsCategoryPicker(Box::new(WbsCategoryPicker { id, values, chosen, sort: None })));
    }

    pub(crate) fn open_work_products(&mut self) {
        if self.session.is_none() {
            return self.report(Err("No project is open".into()));
        }
        self.open_dialog(crate::dialogs::Dialog::WorkProducts(Box::default()));
    }

    /// Edit > Assign > Predecessors or Successors for the selected activity.
    pub(crate) fn open_link_picker(&mut self, predecessors: bool) {
        if self.selected.is_empty() {
            return self.report(Err("Select an activity first".into()));
        }
        let picker = LinkPicker::new(self.selected.clone(), predecessors);
        self.open_dialog(crate::dialogs::Dialog::LinkPicker(Box::new(picker)));
    }

    /// WBS window: Merge or Delete for the selected element below the project root.
    pub(crate) fn open_wbs_merge_delete(&mut self) {
        let result = self.session.as_ref().ok_or("No project is open".to_string()).and_then(|s| {
            let node = s.document().input.wbs.iter().find(|w| w.id == self.selected_wbs).ok_or("Select a WBS element first")?;
            if node.parent.is_none() {
                return Err("The project root cannot be merged or deleted; select an element below it".to_string());
            }
            Ok(node.id.clone())
        });
        match result {
            Ok(id) => self.open_dialog(crate::dialogs::Dialog::WbsMergeDelete(Box::new(WbsMergeDelete { id, choice: WbsChoice::Merge }))),
            Err(e) => self.report(Err(e)),
        }
    }

    pub(crate) fn open_select_by_wbs(&mut self) {
        let Some(doc) = self.session.as_ref().map(|s| s.document()) else {
            return self.report(Err("No project is open".into()));
        };
        let wbs = if doc.input.wbs.iter().any(|w| w.id == self.selected_wbs) { self.selected_wbs.clone() } else { self.project_root() };
        self.open_dialog(crate::dialogs::Dialog::SelectByWbs(Box::new(SelectByWbs { wbs, include_lower: true })));
    }

    pub(crate) fn open_step_template_picker(&mut self) {
        let Some(session) = self.session.as_ref() else {
            return self.report(Err("No project is open".into()));
        };
        let template = templates(session).into_iter().next().map(|t| t.0).unwrap_or_default();
        self.open_dialog(crate::dialogs::Dialog::StepTemplatePicker(Box::new(StepTemplatePicker { template })));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> ProjectDocument {
        let mut s = sam_commands::Session::new(sam_commands::new_document("P", "Plan", "2026-01-05 08:00").unwrap()).unwrap();
        for (id, parent) in [("A", "ROOT"), ("A1", "A"), ("B", "ROOT")] {
            s.execute(Command::AddWbs { id: id.into(), name: format!("Name {id}"), parent: parent.into() }).unwrap();
        }
        for (id, wbs) in [("T3", "B"), ("T1", "A"), ("T2", "A1"), ("T0", "ROOT")] {
            s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: format!("Task {id}"), wbs: wbs.into(), duration_hours: 8 }).unwrap();
        }
        s.execute(Command::Link { predecessor: "T1".into(), successor: "T3".into() }).unwrap();
        s.document().clone()
    }

    fn session_with_document() -> sam_commands::Session {
        let mut s = sam_commands::Session::new(doc()).unwrap();
        let record = Record::Document { id: "SPEC".into(), name: "Specification".into(), description: String::new(), location: "specs/a.pdf".into(), media_type: String::new(), author: None, reference_number: None, public_location: None, private_location: None, parent_document_id: None, details: Default::default() };
        s.execute(Command::EditActivityDetails { edit: Edit::Save { record, replace: false } }).unwrap();
        s
    }

    #[test]
    fn documents_are_listed_and_assignment_toggles_one_link_per_click_with_undo() {
        let mut s = session_with_document();
        assert_eq!(documents(s.document()), [("SPEC".to_owned(), "Specification".to_owned(), "specs/a.pdf".to_owned())]);
        assert!(assigned_activities(s.document(), "SPEC").is_empty());
        let before = serde_json::to_value(s.document()).unwrap();
        s.execute(Command::EditActivityDetails { edit: assignment_edit("SPEC", "T2", false) }).unwrap();
        assert_eq!(assigned_activities(s.document(), "spec"), BTreeSet::from(["T2".to_owned()]), "document IDs compare ignoring case");
        // Assigning twice is refused and changes nothing.
        let once = serde_json::to_value(s.document()).unwrap();
        assert!(s.execute(Command::EditActivityDetails { edit: assignment_edit("SPEC", "T2", false) }).is_err());
        assert_eq!(serde_json::to_value(s.document()).unwrap(), once);
        // A linked document cannot be removed.
        assert!(s.execute(Command::EditActivityDetails { edit: Edit::RemoveDocument { id: "SPEC".into() } }).is_err());
        assert_eq!(serde_json::to_value(s.document()).unwrap(), once);
        s.execute(Command::EditActivityDetails { edit: assignment_edit("SPEC", "T2", true) }).unwrap();
        assert!(assigned_activities(s.document(), "SPEC").is_empty());
        assert!(s.undo());
        assert_eq!(serde_json::to_value(s.document()).unwrap(), once);
        assert!(s.undo());
        assert_eq!(serde_json::to_value(s.document()).unwrap(), before);
    }

    #[test]
    fn a_link_to_an_unknown_activity_or_document_is_refused() {
        let mut s = session_with_document();
        let before = serde_json::to_value(s.document()).unwrap();
        assert!(s.execute(Command::EditActivityDetails { edit: assignment_edit("SPEC", "NOPE", false) }).is_err());
        assert!(s.execute(Command::EditActivityDetails { edit: assignment_edit("OTHER", "T1", false) }).is_err());
        assert_eq!(serde_json::to_value(s.document()).unwrap(), before);
    }

    #[test]
    fn select_activity_lists_others_in_wbs_order_and_marks_existing_links() {
        let d = doc();
        let rows = candidates(&d, "T3", true, "");
        assert_eq!(rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["T0", "T1", "T2"]);
        assert!(rows.iter().find(|r| r.id == "T1").unwrap().linked);
        assert!(!candidates(&d, "T3", false, "").iter().any(|r| r.linked), "direction matters");
        assert_eq!(candidates(&d, "T3", true, "task t2").len(), 1);
    }

    #[test]
    fn assign_makes_one_link_per_chosen_activity_in_the_dialog_direction() {
        let chosen: BTreeSet<String> = ["T0".to_owned(), "T2".to_owned()].into();
        let preds = links("T3", true, &chosen, "SS", -4);
        assert!(preds.iter().all(|l| l.successor == "T3" && l.relationship_type == "SS" && l.lag_hours == -4));
        let succs = links("T3", false, &chosen, "FS", 0);
        assert!(succs.iter().all(|l| l.predecessor == "T3"));
        assert_eq!(succs.len(), 2);
    }

    #[test]
    fn wbs_category_values_sort_by_the_value_label_and_select_or_clear_only_a_change() {
        let values: Vec<String> = ["Startup", "close-Out", "Procurement"].map(String::from).to_vec();
        assert_eq!(category_rows(&values, None), values, "dictionary order until the label is clicked");
        assert_eq!(category_rows(&values, Some(true)), ["close-Out", "Procurement", "Startup"]);
        assert_eq!(category_rows(&values, Some(false)), ["Startup", "Procurement", "close-Out"]);
        assert!(category_command("A", Some("Startup"), Some("Startup")).is_none());
        assert!(matches!(category_command("A", None, Some("Startup")), Some(Command::SetWbsCategory { id, value: Some(v) }) if id == "A" && v == "Startup"));
        assert!(matches!(category_command("A", Some("Startup"), None), Some(Command::SetWbsCategory { value: None, .. })));
    }

    #[test]
    fn select_wbs_category_value_reads_admin_categories_and_stages_the_wbs_change_for_review() {
        let dir = crate::test_dir::TestDir::new();
        let mut store = sam_storage::Workspace::create(&dir.join("w.db")).unwrap();
        let mut seed = sam_commands::Session::new(doc()).unwrap();
        seed.save(&mut store).unwrap();
        let mut app = App::new(dir.join("w.db"));
        app.session = Some(sam_commands::Session::open(&store, "P").unwrap());
        app.selected_wbs = "A".into();
        app.open_wbs_category_picker();
        let Some(crate::dialogs::Dialog::WbsCategoryPicker(picker)) = &app.dialog else { panic!("the picker opens") };
        let (category, values) = picker.values.as_ref().unwrap();
        assert_eq!((category.as_str(), values.len()), ("WBS Categories", 16), "the built-in Admin Categories set");
        assert!(picker.chosen.is_none());
        let before = serde_json::to_string(app.session.as_ref().unwrap().state()).unwrap();
        app.apply(Command::SetWbsCategory { id: "A".into(), value: Some("Procurement".into()) }).unwrap();
        // Staged only: the working copy is unchanged until the Preview is confirmed.
        let staged = app.review_staged.take().expect("the WBS category change is ready to review");
        assert_eq!(serde_json::to_string(app.session.as_ref().unwrap().state()).unwrap(), before);
        app.confirm_review(staged.preview).unwrap();
        assert_eq!(app.session.as_ref().unwrap().document().wbs_categories.get("A").map(String::as_str), Some("Procurement"));
    }

    #[test]
    fn select_by_wbs_includes_lower_elements_only_when_asked() {
        let d = doc();
        assert_eq!(activities_in(&d, "A", false), BTreeSet::from(["T1".to_owned()]));
        assert_eq!(activities_in(&d, "A", true), BTreeSet::from(["T1".to_owned(), "T2".to_owned()]));
        assert_eq!(wbs_contents(&d, "A"), (1, 1, 2));
    }
}
