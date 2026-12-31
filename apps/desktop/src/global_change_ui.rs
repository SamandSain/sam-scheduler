//! CONTROLS-006 before it). Named activity rules with All/Any conditions and ordered Then/Else assignments (activity
//! fields, expressions, user-defined fields): New... and Modify... save one, Apply Change applies it, Delete removes
//! it, Copy and Paste add a copy, Import and Export read and write.pcf files, and the undo history takes back the
//! newest application. SAM specification: the rules
//! are crates/commands global_change.rs; nothing here decides one. Every change is a
//! Preview of the command layer's own staging (exact per-activity before and after values), then a Commit of exactly
//! that Preview. With a SAM server named it works on that server's project through the planner's own account; with
//! the server left empty it works on the open standalone workspace file. Each call runs on its own thread so the
//! window never blocks. The activity-name window is Tools > Global Change Activity Names... (SAM's own).
use crate::lang::{told, tr, trs, word};
#[cfg(target_arch = "wasm32")]
use sam_commands::SessionLocal as _;
use crate::app::{Action, App};
use crate::grid_role::GridRole;
use eframe::egui;
use sam_commands::{
    global_change::{self, Change, Request},
    lan::{PreviewCommit, ProjectRevision},
    Session,
};
use sam_domain::global_change::{Assignment, AssignmentOperator, MatchMode, RowKey, Rule};
use sam_domain::planner_profiles::{Change as ScopeChange, Scope, Selection, SpecificationPin};
use sam_lan_client::Client;
use sam_storage::Workspace;
use serde_json::Value;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, TryRecvError},
};

#[derive(Clone, Debug)]
struct Reviewed {
    request: Request,
    sha256: String,
    report: Value,
}

enum Task {
    Load,
    Preview(Vec<Change>, Option<i64>),
    Commit(Request, String),
}

enum Outcome {
    Report(Value),
    Reviewed(Reviewed),
    Done(String, Value),
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
async fn load(server: &str, workspace: &Path, id: &str) -> Result<ProjectRevision, String> {
    if server.is_empty() {
        let session = Session::open(&Workspace::open_read_only(workspace)?, id)?;
        Ok(ProjectRevision { revision: session.revision(), state: session.state().clone() })
    } else {
        Ok(Client::from_env(server)?.open(id).await.map_err(|e| e.to_string())?.project)
    }
}

fn work_in_memory(session: &mut Session, task: Task) -> Result<Outcome, String> {
    match task {
        Task::Load => Ok(Outcome::Report(global_change::report(session)?)),
        Task::Preview(changes, revision) => {
            let request = Request { expected_revision: revision.unwrap_or(session.revision()), changes, schedule: false };
            let preview = global_change::preview_in_memory(session, &request)?;
            Ok(Outcome::Reviewed(Reviewed {
                request, sha256: preview.preview_sha256, report: preview.global_change_report,
            }))
        }
        Task::Commit(request, sha256) => {
            let report = global_change::apply_in_memory(session, &request, &sha256)?;
            Ok(Outcome::Done("Changes kept in this browser.".into(), report))
        }
    }
}

fn report_of(current: ProjectRevision) -> Result<Value, String> {
    global_change::report(&Session::from_persisted_state(current.state, current.revision)?)
}

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
async fn work(server: &str, workspace: &Path, id: &str, task: Task) -> Result<Outcome, String> {
    let shared = !server.is_empty();
    let fail = |e: sam_lan_client::RequestError| e.to_string();
    match task {
        Task::Load => Ok(Outcome::Report(report_of(load(server, workspace, id).await?)?)),
        Task::Preview(changes, revision) => {
            let current = load(server, workspace, id).await?;
            let request = Request { expected_revision: revision.unwrap_or(current.revision), changes, schedule: false };
            let (sha256, report) = if shared {
                let preview = Client::from_env(server)?.preview_global_change(id, &request).await.map_err(fail)?;
                (preview.preview_sha256, preview.global_change_report)
            } else {
                check_local_specifications(workspace, &request)?;
                let (session, operations) = global_change::stage(current, &request)?;
                let preview = global_change::preview(&session, operations)?;
                (preview.preview_sha256, preview.global_change_report)
            };
            Ok(Outcome::Reviewed(Reviewed { request, sha256, report }))
        }
        Task::Commit(request, sha256) => {
            let revision = if shared {
                Client::from_env(server)?
.commit_global_change(id, &PreviewCommit { request, preview_sha256: sha256 })
.await
.map_err(fail)?
            } else {
                let current = load(server, workspace, id).await?;
                check_local_specifications(workspace, &request)?;
                let (session, operations) = global_change::stage(current, &request)?;
                if global_change::preview(&session, operations)?.preview_sha256 != sha256 {
                    return Err("The project changed since this Preview. Preview the change again. Nothing was saved.".into());
                }
                let saved = Workspace::open(workspace)?.save_project_with_specifications(
                    session.revision(), session.state(), session.dirty(), &request.pinned_specifications(),
)?;
                ProjectRevision { revision: saved, state: session.state().clone() }
            };
            let message = "Saved.".to_string();
            Ok(Outcome::Done(message, report_of(revision)?))
        }
    }
}

fn check_local_specifications(workspace: &Path, request: &Request) -> Result<(), String> {
    let pins = request.pinned_specifications();
    if !pins.is_empty() {
        Workspace::open_read_only(workspace)?.planner_profiles()?.check_specifications(&pins)?;
    }
    Ok(())
}

/// Run the work on the command stack (a large-stack thread) on the desktop; await it in the browser.
#[cfg(not(target_arch = "wasm32"))]
macro_rules! on_stack {
    ($work:expr) => {
        sam_commands::on_command_stack(|| $work)
    };
}
#[cfg(target_arch = "wasm32")]
macro_rules! on_stack {
    ($work:expr) => {
        $work.await
    };
}

fn start(
    ctx: &egui::Context, server: String, workspace: PathBuf, id: String, task: Task,
) -> Result<Receiver<Result<Outcome, String>>, String> {
    crate::jobs::spawn("sam-global-change", ctx, crate::jobs::job!(move {
        let result = on_stack!(work(&server, &workspace, &id, task));
        result
    }))
.map_err(|error| format!("Could not start the global change request: {error}"))
}

const ASSIGNMENTS: [(AssignmentOperator, &str); 9] = [
    (AssignmentOperator::Set, "set to"),
    (AssignmentOperator::Clear, "clear"),
    (AssignmentOperator::Append, "append"),
    (AssignmentOperator::Prepend, "prepend"),
    (AssignmentOperator::Add, "add"),
    (AssignmentOperator::Subtract, "subtract"),
    (AssignmentOperator::Multiply, "multiply by"),
    (AssignmentOperator::Divide, "divide by"),
    (AssignmentOperator::Expression, "expression"),
];

/// Field names a rule may name; a project's own codes and fields are typed as activity_code:ID, text_field:ID or udf_field:ID.
const FIELDS: [&str; 27] = [
    "activity_id", "activity_name", "wbs_id", "status", "activity_type", "calendar_id", "original_duration_hours", "remaining_duration_hours", "actual_duration_hours",
    "constraint_date", "actual_start", "actual_finish", "expected_finish",
    // GC-3: a rule that assigns these works on each resource assignment or each expense.
    "assignment:resource_id", "assignment:planned_units_hours", "assignment:remaining_units_hours", "assignment:actual_units_hours",
    "assignment:role_id", "assignment:start", "assignment:planned_cost",
    "expense:name", "expense:vendor", "expense:planned_units", "expense:price_per_unit", "expense:actual_cost", "expense:remaining_cost",
    "expense:accrual_type",
];

fn assignment_label(op: AssignmentOperator) -> &'static str {
    ASSIGNMENTS.iter().find(|(o, _)| *o == op).map_or("?", |(_, l)| l)
}

fn text_of<'a>(row: &'a Value, key: &str) -> &'a str {
    row.get(key).and_then(Value::as_str).unwrap_or("")
}

fn shown(value: &Value) -> String {
    match value {
        Value::Null => "(none)".into(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Lines for a Preview's operations: what each does and, for an apply or undo, every activity's before and after.
fn operation_lines(report: &Value, include_apply_rows: bool) -> Vec<String> {
    let mut lines = vec![];
    for op in report.get("operations").and_then(Value::as_array).into_iter().flatten() {
        let name = text_of(op, "operation");
        match name {
            // changed_activities counts the rows that change after the N7 exclusions, so the header keeps "changed"
            // and names the excluded rows only when there are any ("1 selected, (none) excluded" read as a count of
            "apply" => {
                let excluded = match op["excluded_rows"].as_u64() {
                    Some(0) | None => String::new(),
                    Some(rows) => format!(", {rows} row(s) excluded"),
                };
                lines.push(format!(
                    "Apply {} \"{}\": {} evaluated, {} changed, {} unchanged{excluded}. {} undo record(s) discarded.",
                    text_of(op, "rule_id"), text_of(op, "rule_name"), shown(&op["evaluated_activities"]),
                    shown(&op["changed_activities"]), shown(&op["unchanged_activities"]),
                    shown(&op["undo_records_discarded"]),
));
            }
            "undo" => lines.push(format!("Undo application {} of {} \"{}\".", shown(&op["application"]), text_of(op, "rule_id"), text_of(op, "rule_name"))),
            "save_rule" => lines.push(format!("Save rule {}{}.", text_of(op, "rule_id"), if op["replace"] == Value::Bool(true) { " (replacing the existing rule)" } else { "" })),
            "remove_rule" => lines.push(format!("Remove rule {}.", text_of(op, "rule_id"))),
            "clear_undo_history" => lines.push(format!("Clear the undo history ({} record(s)).", shown(&op["records_removed"]))),
            other => lines.push(other.to_owned()),
        }
        if let Some(specification) = op.get("specification")
            && let Ok(pin) = serde_json::from_value::<SpecificationPin>(specification.clone())
        {
            lines.push(format!("Specification {} · {}", pin.selection.name, pin.selection.scope.label()));
        }
        for row in op.get("rows").and_then(Value::as_array).into_iter().flatten().filter(|_| include_apply_rows || name != "apply") {
            for change in row.get("changes").and_then(Value::as_array).into_iter().flatten() {
                let item = row.get("item").and_then(Value::as_str).map(|i| format!(" / {i}")).unwrap_or_default();
                let scope = match (row["project_id"].as_str(), row["wbs_code"].as_str()) {
                    (Some(project), Some(wbs)) => format!("{project} / {wbs} / "),
                    _ => String::new(),
                };
                lines.push(format!("  {scope}{}{item}: {} {} → {}", text_of(row, "activity_id"), text_of(change, "field"), shown(&change["before"]), shown(&change["after"])));
            }
        }
        for value in op.get("restored_values").and_then(Value::as_array).into_iter().flatten() {
            lines.push(format!("  restored {}: {} → {}", text_of(value, "path"), shown(&value["from"]), shown(&value["to"])));
        }
    }
    lines
}

fn schedule_lines(report: &Value) -> impl Iterator<Item = String> + '_ {
    report["operations"].as_array().into_iter().flatten().filter_map(|op| op.get("schedule_effect"))
.flat_map(|effect| effect["rows"].as_array().into_iter().flatten().map(move |row| {
            if effect["calculated"] == true {
                format!("Schedule {}: {}", text_of(row, "activity_id"), shown(&row["after"]))
            } else {
                format!("Schedule {} needs recalculation", text_of(row, "activity_id"))
            }
        }))
}

fn selection_rows(report: &Value) -> impl Iterator<Item = &Value> {
    report["operations"].as_array().into_iter().flatten()
.flat_map(|op| op["reviewed_rows"].as_array().into_iter().flatten())
}

fn row_key(row: &Value) -> Option<RowKey> {
    serde_json::from_value(row["row_id"].clone()).ok()
}

fn show_selection(ui: &mut egui::Ui, report: &Value, selected: &mut BTreeSet<RowKey>) {
    let mut rows = selection_rows(report).peekable();
    if rows.peek().is_none() { return; }
    crate::layout::table_grid("global-change-report-rows").striped(true).show(ui, |ui| {
        for label in ["Include", "Project ID", "WBS Code", "Activity ID", "Item", "Changes"] {
            crate::theme::strong(ui, told(label));
        }
        ui.end_row();
        for entry in rows {
            let Some(key) = row_key(entry) else { continue };
            let row = &entry["row"];
            let mut include = selected.contains(&key);
            if ui.checkbox(&mut include, "").accessible_name(trs(format!("Include {} {}", text_of(row, "activity_id"), text_of(row, "item")))).changed() {
                if include { selected.insert(key); } else { selected.remove(&key); }
            }
            for field in ["project_id", "wbs_code", "activity_id", "item"] {
                ui.label(text_of(row, field));
            }
            ui.vertical(|ui| {
                for change in row["changes"].as_array().into_iter().flatten() {
                    // Not wrapped: in a window that sizes itself to its table a wrapped cell made every row a hundred points
                    // tall and kept the window moving while it settled.
                    ui.add(egui::Label::new(format!("{}  {} → {}", text_of(change, "field"), shown(&change["before"]), shown(&change["after"]))).extend());
                }
            });
            ui.end_row();
        }
    });
}

/// The saved rules of a report.
pub(crate) fn rules_of(report: &Value) -> Vec<Rule> {
    report.get("rules").and_then(Value::as_array).into_iter().flatten()
.filter_map(|r| serde_json::from_value::<Rule>(r.clone()).ok()).collect()
}

/// One condition as the list reads it; a range names both ends ("Value to High Value").
fn condition_summary(c: &sam_domain::global_change::Condition) -> String {
    use sam_domain::global_change::ConditionOperator as Op;
    let value = c.value.clone().unwrap_or_default();
    let value = if matches!(c.operator, Op::Between | Op::NotBetween) { format!("{value} to {}", c.high_value.clone().unwrap_or_default()) } else { value };
    format!("{} {} {value}", c.field, crate::global_change_editor::is_words(c.operator))
}

/// The If tree with each nested group in brackets under its own and / or (the tree Apply evaluates).
fn tree_summary(mode: MatchMode, conditions: &[sam_domain::global_change::Condition], groups: &[sam_domain::global_change::ConditionGroup]) -> String {
    let join = if mode == MatchMode::Any { " or " } else { " and " };
    conditions.iter().map(condition_summary)
.chain(groups.iter().map(|g| format!("[{}]", tree_summary(g.match_mode, &g.conditions, &g.groups))))
.collect::<Vec<_>>().join(join)
}

fn rule_summary(rule: &Rule) -> String {
    let join = |rows: &[Assignment]| rows.iter().map(|a| format!("{} {} {}", a.field, assignment_label(a.operator), a.value.clone().unwrap_or_default())).collect::<Vec<_>>().join("; ");
    let when = if rule.all_conditions().is_empty() {
        format!("every {}", rule.subject.name())
    } else {
        tree_summary(rule.match_mode, &rule.conditions, &rule.groups)
    };
    let mut text = format!("{} \"{}\": if {when}, then {}", rule.id, rule.name, join(&rule.then));
    if !rule.otherwise.is_empty() {
        text.push_str(&format!("; else {}", join(&rule.otherwise)));
    }
    text
}

/// Up and Down for one editor row (UI-06): the row moves one place; Then and Else assignments apply in this order.
/// The ID a copied rule starts with: the original ID with -COPY (and a number if needed) that no rule uses.
fn copy_id(id: &str, rules: &[Rule]) -> String {
    let taken = |c: &str| rules.iter().any(|r| r.id.eq_ignore_ascii_case(c));
    let first = format!("{id}-COPY");
    if !taken(&first) { return first; }
    (2..).map(|n| format!("{id}-COPY{n}")).find(|c| !taken(c)).unwrap_or(first)
}

/// The field names a rule may name, picked into `field` (shared with the Modify Global Change window).
pub(crate) fn field_picker(ui: &mut egui::Ui, id: String, field: &mut String) {
    egui::ComboBox::from_id_salt(id).selected_text(tr("Fields")).show_ui(ui, |ui| {
        for name in FIELDS {
            if ui.selectable_label(field.as_str() == name, word(name)).clicked() {
                *field = name.to_owned();
            }
        }
        ui.label(tr("Project codes and fields: activity_code:ID, text_field:ID, udf_field:ID"));
    })
.response
.accessible_name(tr("Fields"));
}

/// One row of the standard Global Change list: a rule saved in the project, or a saved specification (Current User or All
/// Users) when the target is this workspace or server.
#[derive(Clone, Debug)]
enum Entry {
    Project(Rule),
    Saved(Selection, Rule),
}

impl Entry {
    fn rule(&self) -> &Rule {
        match self {
            Entry::Project(rule) | Entry::Saved(_, rule) => rule,
        }
    }

    fn place(&self) -> String {
        match self {
            Entry::Project(_) => "In this project".into(),
            Entry::Saved(selection, _) => selection.scope.label().into(),
        }
    }
}

/// Where New... or Modify... saves on OK: the project's rules, or a saved specification scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SaveTo {
    Project,
    Scope(Scope),
}

impl SaveTo {
    fn label(self) -> &'static str {
        match self {
            SaveTo::Project => "In this project",
            SaveTo::Scope(scope) => scope.label(),
        }
    }
}

/// Import reads a.pcf file into the project's rules; Export writes the chosen one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FileStep {
    Import,
    Export,
}

/// Tools > Global Change as the 25.12 release's window: the
/// list of global changes by Name and the button column Close, Apply Change, New..., Delete, Modify..., Copy, Paste,
/// Import, Export and Help. New... and Modify... open the editor; Apply Change shows the Global Change Report (SAM's
/// Preview of exactly what would change, every row with its own check box) with Commit Changes and Cancel.
#[derive(Debug)]
pub(crate) struct GlobalChangeRules {
    server: String,
    project: String,
    /// New... or Modify...: The standard Modify Global Change window (global_change_editor.rs, gapsF2c).
    editor: Option<crate::global_change_editor::Editor>,
    report: Option<Value>,
    review: Option<Reviewed>,
    selected: BTreeSet<RowKey>,
    status: Option<String>,
    waiting: Option<Receiver<Result<Outcome, String>>>,
    loaded: bool,
    reopen: bool,
    /// The chosen row (its ID and place), so the list read again keeps it.
    chosen: Option<(String, String)>,
    /// New... or Modify... is open: where OK saves.
    editing: Option<SaveTo>,
    /// Copy's global change, which Paste adds under a new ID.
    clipboard: Option<Rule>,
    file_step: Option<FileStep>,
    specification_file: String,
}

impl GlobalChangeRules {
    /// A read, review or save is still on its worker thread (the window keeps its shape and shows no words meanwhile).
    #[cfg(test)]
    pub(crate) fn busy(&self) -> bool {
        self.waiting.is_some()
    }

    pub(crate) fn new(app: &App) -> Self {
        let (server, shared_id) = app.lan.target();
        let project = if shared_id.is_empty() {
            app.session.as_ref().map(|s| s.document().input.project.id.clone()).unwrap_or_default()
        } else {
            shared_id
        };
        let folder = app.workspace_path.parent().unwrap_or(Path::new("."));
        let specification_file = folder.join(format!("{}-global-change.pcf", if project.is_empty() { "SAM" } else { project.as_str() })).display().to_string();
        Self {
            server, project, editor: None, report: None, review: None, selected: BTreeSet::new(), status: None, waiting: None, loaded: false, reopen: false,
            chosen: None, editing: None, clipboard: None, file_step: None, specification_file,
        }
    }

    /// The open project needs reading again after a saved global change in the open workspace file.
    pub(crate) fn take_action(&mut self) -> Option<Action> {
        std::mem::take(&mut self.reopen).then_some(Action::Refresh)
    }

    fn load_rule(&mut self, rule: &Rule) {
        self.editor = Some(crate::global_change_editor::Editor::from_rule(rule));
    }

    /// New...: an empty global change under the next free ID (GC1, GC2,...).
    fn clear_editor(&mut self, taken: &[Rule]) {
        let id = (1..).map(|n| format!("GC{n}")).find(|id| !taken.iter().any(|r| r.id.eq_ignore_ascii_case(id))).unwrap_or_default();
        self.editor = Some(crate::global_change_editor::Editor::new_rule(id));
    }

    fn accept(&mut self, app: &mut App, result: Result<Outcome, String>) -> Result<String, String> {
        match result {
            Ok(Outcome::Report(report)) => {
                self.report = Some(report);
                Ok("Global changes read.".to_owned())
            }
            Ok(Outcome::Reviewed(reviewed)) => {
                self.selected = selection_rows(&reviewed.report)
.filter(|row| row["included"] == true)
.filter_map(row_key).collect();
                self.review = Some(reviewed);
                Ok("Review the Global Change Report, then confirm or cancel.".to_owned())
            }
            Ok(Outcome::Done(message, report)) => {
                self.review = None;
                self.report = Some(report);
                if crate::app::in_tryout() { app.refresh_rows(); }
                let open = app.session.as_ref().map(|s| s.document().input.project.id.clone());
                self.reopen = !crate::app::in_tryout() && self.server.trim() == app.lan.target().0
                    && open.as_deref() == Some(self.project.trim());
                self.status = Some(message.clone());
                Ok(message)
            }
            Err(error) => Err(error),
        }
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Global Change");
        if !crate::app::in_tryout() && app.planner_profiles.review_controls(ui, ctx) { return (false, None); }
        let mut outcome = None;
        let mut busy = false;
        if let Some(receiver) = &self.waiting {
            match receiver.try_recv() {
                Ok(result) => {
                    self.waiting = None;
                    outcome = Some(self.accept(app, result));
                }
                Err(TryRecvError::Empty) => {
                    // The window keeps its shape while the project is read (r17: it showed one line in a large empty window).
                    busy = true;
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                }
                Err(TryRecvError::Disconnected) => {
                    self.waiting = None;
                    outcome = Some(Err("The request stopped. Read the global changes again before trying again.".into()));
                }
            }
        }
        let idle = self.waiting.is_none();
        let profiles_match_target = !crate::app::in_tryout() && self.server.trim() == app.lan.target().0;
        let profiles = profiles_match_target && app.planner_profiles.listing.is_some();
        let mut task = None;
        if !self.loaded {
            self.loaded = true;
            task = Some(Task::Load);
        }
        let unavailable = self.report.as_ref().and_then(|r| r.get("unavailable")).and_then(Value::as_str).map(str::to_owned);
        let mut entries: Vec<Entry> = self.report.as_ref().map(rules_of).unwrap_or_default().into_iter().map(Entry::Project).collect();
        if profiles_match_target && let Some(listing) = &app.planner_profiles.listing {
            for scope in [Scope::CurrentUser, Scope::Everyone] {
                for rule in listing.book(scope).rules.values() {
                    entries.push(Entry::Saved(Selection { scope, name: rule.id.clone() }, rule.clone()));
                }
            }
        }
        let mut chosen_index = self.chosen.as_ref()
.and_then(|(id, place)| entries.iter().position(|e| &e.rule().id == id && &e.place() == place));
        // The standard behaviour opens the list with its first global change chosen, so Apply Change, Delete, Modify..., Copy and Export are
        // all five enabled; screens2). After a Delete the first row is chosen again.
        if chosen_index.is_none() && let Some(first) = entries.first() {
            self.chosen = Some((first.rule().id.clone(), first.place()));
            chosen_index = Some(0);
        }
        let chosen = chosen_index.map(|i| entries[i].clone());
        let (mut close, mut apply, mut new, mut delete, mut modify) = (false, false, false, false, false);
        let (mut copy, mut paste, mut import, mut export, mut read) = (false, false, false, false, false);
        let mut next: Option<Vec<Change>> = None;
        let mut scope_change: Option<(Scope, ScopeChange)> = None;
        let history = self.report.as_ref().and_then(|r| r.get("undo_history")).and_then(Value::as_array).cloned().unwrap_or_default();
        // The reference's list window: the "Name" list at the left, the command column
        // at the right (Close, Apply Change | New..., Delete | Modify... | Copy, Paste | Import, Export | Help).
        let cols = [crate::kit::Col::new("Name", 420.)];
        let empty = if busy && entries.is_empty() {
            Some("Reading the global changes…")
        } else if entries.is_empty() && self.report.is_some() && unavailable.is_none() {
            Some("No global changes are saved. New... makes one.")
        } else {
            None
        };
        let has_clip = self.clipboard.is_some();
        let (mut pick, mut open_row): (Option<usize>, bool) = (None, false);
        crate::kit::list_window(
            ui,
            "global-change",
            &cols,
            12,
            None,
            empty,
            |ui| {
                for (i, entry) in entries.iter().enumerate() {
                    let rule = entry.rule();
                    let name = if rule.name.trim().is_empty() { rule.id.as_str() } else { rule.name.as_str() };
                    let row = crate::kit::list_row(ui, &cols, chosen_index == Some(i), Some(crate::icons::IconId::GlobalChange), &[name])
.on_hover_text(format!("{} · {}\n{}", rule.id, entry.place(), rule_summary(rule)));
                    if row.double_clicked() {
                        pick = Some(i);
                        open_row = true;
                    } else if row.clicked() {
                        pick = Some(i);
                    }
                }
            },
            |col| {
                use crate::kit::Btn;
                let why = "Choose a global change in the list first.";
                let live = idle && chosen.is_some();
                close = col.button(Btn::new("&Close"));
                apply = col.button(Btn::new("&Apply Change").enabled(live).why(why));
                col.gap();
                new = col.button(Btn::new("&New...").enabled(idle).why("Wait until the project has been read."));
                delete = col.button(Btn::new("&Delete").enabled(live).why(why));
                col.gap();
                modify = col.button(Btn::new("&Modify...").enabled(live).why(why));
                col.gap();
                copy = col.button(Btn::new("C&opy").enabled(chosen.is_some()).why(why));
                paste = col.button(Btn::new("&Paste").enabled(idle && has_clip).why("Copy a global change first."));
                col.gap();
                import = col.button(Btn::new("&Import").enabled(idle).why("Wait until the project has been read."));
                export = col.button(Btn::new("&Export").enabled(chosen.is_some()).why(why));
                col.gap();
                crate::dialog_help::column_help(col, "dlg-global-change");
            },
);
        if let Some(i) = pick {
            self.chosen = Some((entries[i].rule().id.clone(), entries[i].place()));
            modify |= open_row && idle;
        }
        if let Some(reason) = &unavailable {
            ui.label(trs(format!("Global Change is unavailable here: {reason}")));
        }
        if let Some(status) = &self.status {
            ui.label(told(status.as_str()));
        }
        // SAM's own, under the window: the applications that can be undone (each Commit is recorded in the project) and the
        // project Global Change works on.
        crate::kit::row(ui, |ui| {
            ui.collapsing(tr("Undo history"), |ui| {
                if history.is_empty() {
                    ui.label(tr("Nothing to undo."));
                }
                for entry in &history {
                    ui.label(trs(format!(
                        "Application {}: {} \"{}\", {} activity row(s), {} document value(s).",
                        shown(&entry["application"]), text_of(entry, "rule_id"), text_of(entry, "rule_name"),
                        entry.get("rows").and_then(Value::as_array).map_or(0, Vec::len), shown(&entry["document_values"]),
)));
                }
                crate::kit::row(ui, |ui| {
                    if let Some(newest) = history.last().and_then(|e| e.get("application")).and_then(Value::as_u64)
                        && ui.add_enabled(idle, crate::kit::cmd("Undo newest application")).clicked()
                    {
                        next = Some(vec![Change::UndoApplication { application: newest }]);
                    }
                    if !history.is_empty() && ui.add_enabled(idle, crate::kit::cmd("Clear undo history")).clicked() {
                        next = Some(vec![Change::ClearUndoHistory]);
                    }
                });
            });
            if !crate::app::in_tryout() {
                ui.collapsing(tr("Target"), |ui| {
                    if crate::menus::later_ui() {
                        let label = ui.label(tr("SAM Server (leave empty for this workspace)"));
                        ui.add_enabled(self.review.is_none(), egui::TextEdit::singleline(&mut self.server)).labelled_by(label.id);
                    }
                    let label = ui.label(tr("Project ID"));
                    ui.add_enabled(self.review.is_none(), egui::TextEdit::singleline(&mut self.project)).labelled_by(label.id);
                    read = ui.add_enabled(idle, crate::kit::cmd("Read global changes")).clicked();
                });
            }
        });
        crate::dialog_help::topic_text(ui, "dlg-global-change");
        if read {
            self.review = None;
            task = Some(Task::Load);
            if profiles_match_target {
                app.planner_profiles.refresh_if_idle(ctx);
            }
        }
        if apply {
            match &chosen {
                Some(Entry::Project(rule)) => next = Some(vec![Change::ApplyRule { id: rule.id.clone(), included_rows: None }]),
                Some(Entry::Saved(selection, rule)) => {
                    if let Some(listing) = &app.planner_profiles.listing {
                        next = Some(vec![Change::ApplySpecification {
                            rule: rule.clone(), included_rows: None,
                            specification: Some(SpecificationPin { selection: selection.clone(), expected_revision: listing.book(selection.scope).revision }),
                        }]);
                    }
                }
                None => {}
            }
        }
        if delete {
            match &chosen {
                Some(Entry::Project(rule)) => next = Some(vec![Change::RemoveRule { id: rule.id.clone() }]),
                Some(Entry::Saved(selection, rule)) => scope_change = Some((selection.scope, ScopeChange::DeleteRule { id: rule.id.clone() })),
                None => {}
            }
        }
        if new {
            let taken: Vec<Rule> = entries.iter().map(|e| e.rule().clone()).collect();
            self.clear_editor(&taken);
            self.editing = Some(SaveTo::Project);
        }
        if modify && let Some(entry) = &chosen {
            self.load_rule(entry.rule());
            self.editing = Some(match entry {
                Entry::Project(_) => SaveTo::Project,
                Entry::Saved(selection, _) => SaveTo::Scope(selection.scope),
            });
        }
        if copy {
            self.clipboard = chosen.as_ref().map(|e| e.rule().clone());
            self.status = chosen.as_ref().map(|e| format!("Copied {}. Paste adds it under a new ID.", e.rule().id));
        }
        if paste && let Some(rule) = &self.clipboard {
            let taken: Vec<Rule> = entries.iter().map(|e| e.rule().clone()).collect();
            let mut pasted = rule.clone();
            pasted.id = copy_id(&rule.id, &taken);
            next = Some(vec![Change::SaveRule { rule: pasted, replace: false }]);
        }
        if import {
            self.file_step = Some(FileStep::Import);
        }
        if export {
            self.file_step = Some(FileStep::Export);
        }
        // New... and Modify...: The standard Modify Global Change window (global_change_editor.rs), saved on OK through a Preview.
        if let (Some(save_to), Some(editor)) = (self.editing, self.editor.as_mut()) {
            let mut target = save_to;
            let mut outcome = crate::global_change_editor::Outcome::Open;
            let new = !editor.replace;
            crate::theme::Modal::new(egui::Id::unique("sam-global-change-editor")).show(ctx, |ui| {
                outcome = editor.show(ui, idle, |ui| {
                    // SAM's own: where a new global change is saved (the project, or a saved specification scope).
                    if profiles && new {
                        crate::kit::row(ui, |ui| {
                            let label = ui.label(tr("Save in"));
                            egui::ComboBox::from_id_salt("global-change-save-to").selected_text(told(target.label())).show_ui(ui, |ui| {
                                for choice in [SaveTo::Project, SaveTo::Scope(Scope::CurrentUser), SaveTo::Scope(Scope::Everyone)] {
                                    ui.selectable_value(&mut target, choice, told(choice.label()));
                                }
                            }).response.labelled_by(label.id);
                        });
                    }
                });
            });
            self.editing = Some(target);
            match outcome {
                crate::global_change_editor::Outcome::Ok => {
                    let rule = editor.rule();
                    let replace = editor.replace;
                    match target {
                        SaveTo::Project => next = Some(vec![Change::SaveRule { rule, replace }]),
                        SaveTo::Scope(scope) => scope_change = Some((scope, ScopeChange::SaveRules { rules: vec![rule], replace })),
                    }
                    self.editing = None;
                }
                crate::global_change_editor::Outcome::Cancel => self.editing = None,
                crate::global_change_editor::Outcome::Open => {}
            }
        }
        // Import and Export: the.pcf file (the standard file dialog; SAM's path box with Browse...).
        if let Some(step) = self.file_step {
            let (mut ok, mut cancel) = (false, false);
            crate::theme::Modal::new(egui::Id::unique("sam-global-change-file")).show(ctx, |ui| {
                crate::theme::heading(ui, if step == FileStep::Import { "Import Global Change" } else { "Export Global Change" });
                let kind = if step == FileStep::Import { crate::file_picker::Kind::Open } else { crate::file_picker::Kind::Save };
                let label = ui.label(tr("Specification File (.pcf)"));
                crate::file_picker::path_box(ui, &mut self.specification_file, kind, "Specification File (.pcf)", 360.).labelled_by(label.id);
                crate::kit::row(ui, |ui| {
                    ok = crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "OK"), crate::kit::cmd("OK")).clicked();
                    cancel = crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
                });
            });
            if ok {
                self.file_step = None;
                match step {
                    FileStep::Import => match crate::planner_print::read_file(&self.specification_file)
.and_then(|bytes| String::from_utf8(bytes).map_err(|e| e.to_string()))
.and_then(|text| sam_exchange::pcf::parse(&text))
                    {
                        Ok(rules) if rules.is_empty() => outcome = Some(Err("The file holds no global change.".into())),
                        Ok(rules) => next = Some(rules.into_iter().map(|rule| Change::SaveRule { rule, replace: false }).collect()),
                        Err(e) => outcome = Some(Err(e)),
                    },
                    FileStep::Export => {
                        if let Some(entry) = &chosen {
                            outcome = Some(sam_exchange::pcf::export(std::slice::from_ref(entry.rule())).and_then(|text| {
                                crate::files::write_new(Path::new(self.specification_file.trim()), text.as_bytes())?;
                                Ok(format!("Exported {} to {}.", entry.rule().id, self.specification_file.trim()))
                            }));
                        }
                    }
                }
            } else if cancel {
                self.file_step = None;
            }
        }
        if let Some((scope, change)) = scope_change {
            self.review = None;
            app.planner_profiles.preview(ctx, scope, change);
        }
        if let Some(changes) = next {
            self.review = None;
            task = Some(Task::Preview(changes, None));
        }
        // Apply Change's Global Change Report: SAM's Preview of exactly what would change, each row with its check box.
        if let Some(reviewed) = self.review.clone() {
            let approved: BTreeSet<_> = selection_rows(&reviewed.report)
.filter(|row| row["included"] == true).filter_map(row_key).collect();
            let mut cancel = false;
            crate::theme::Modal::new(egui::Id::unique("sam-global-change-report")).show(ctx, |ui| {
                crate::theme::heading(ui, "Global Change Report");
                egui::ScrollArea::both().max_height((ctx.content_rect().height() - 220.).max(160.)).id_salt("global-change-preview").show(ui, |ui| {
                    for line in operation_lines(&reviewed.report, false) {
                        ui.label(told(line));
                    }
                    show_selection(ui, &reviewed.report, &mut self.selected);
                    for line in schedule_lines(&reviewed.report) {
                        ui.label(told(line));
                    }
                });
                let selection_changed = self.selected != approved;
                crate::kit::row(ui, |ui| {
                    if let [change] = reviewed.request.changes.as_slice()
                        && !approved.is_empty()
                        && ui.add_enabled(idle && selection_changed && !self.selected.is_empty(),
                            crate::kit::cmd("Preview selected rows")).clicked()
                        && let Some(change) = change.with_selected_rows(self.selected.iter().cloned().collect())
                    {
                        task = Some(Task::Preview(vec![change], Some(reviewed.request.expected_revision)));
                    }
                    if ui.add_enabled(idle && !selection_changed, crate::kit::cmd(if crate::app::in_tryout() { "Confirm" } else { "Commit Changes" })).clicked() {
                        task = Some(Task::Commit(reviewed.request.clone(), reviewed.sha256.clone()));
                    }
                    if ui.add(crate::kit::cmd("Copy reviewed report")).clicked() {
                        ui.ctx().copy_text(serde_json::to_string_pretty(&reviewed.report).unwrap_or_default());
                    }
                    cancel = crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
                });
            });
            if cancel {
                self.review = None;
                outcome = Some(Ok("Review cancelled. Nothing changed.".into()));
            }
        }
        if let Some(task) = task {
            let dirty_here = self.server.trim().is_empty()
                && !matches!(task, Task::Load)
                && app.session.as_ref().is_some_and(|s| s.dirty() && s.document().input.project.id == self.project.trim());
            if crate::app::in_tryout() {
                let result = (|| {
                    if matches!(&task, Task::Commit(..)) {
                        app.require_modal_drafts_saved()?;
                        app.require_project_editable()?;
                    }
                    let session = app.session.as_mut().ok_or("Open a project to use Global Change.")?;
                    if session.document().input.project.id != self.project {
                        return Err("The open project changed. Reopen Global Change.".into());
                    }
                    work_in_memory(session, task)
                })();
                outcome = Some(self.accept(app, result));
            } else if dirty_here {
                outcome = Some(Err("Commit or discard the pending edits to this project (F10) before using Global Change.".into()));
            } else {
                match start(ctx, self.server.trim().to_owned(), app.workspace_path.clone(), self.project.trim().to_owned(), task) {
                    Ok(receiver) => self.waiting = Some(receiver),
                    Err(error) => outcome = Some(Err(error)),
                }
            }
        }
        (close, outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn global_change_reviews_and_confirms_on_an_uncommitted_project() {
        let mut s = Session::new(sam_commands::new_document("TRY", "Try", "2026-11-09 08:00").unwrap()).unwrap();
        s.execute(sam_commands::Command::UpsertActivity {
            previous_id: None, id: "A1000".into(), name: "Pour".into(), wbs: "ROOT".into(), duration_hours: 8,
        }).unwrap();
        let rule: Rule = serde_json::from_value(json!({"id":"R1","name":"Rename","match_mode":"all",
            "conditions":[{"field":"wbs_id","operator":"equals","value":"ROOT"}],
            "then":[{"field":"activity_name","operator":"append","value":"!"}]})).unwrap();
        assert!(s.dirty());
        let Outcome::Report(before) = work_in_memory(&mut s, Task::Load).unwrap() else { panic!() };
        let save = Change::SaveRule { rule, replace: false };
        let Outcome::Reviewed(review) = work_in_memory(&mut s, Task::Preview(vec![save], None)).unwrap() else { panic!() };
        assert_eq!(global_change::report(&s).unwrap(), before);
        assert!(work_in_memory(&mut s, Task::Commit(review.request.clone(), "stale".into())).is_err());
        work_in_memory(&mut s, Task::Commit(review.request, review.sha256)).unwrap();
        let apply = Change::ApplyRule { id: "R1".into(), included_rows: None };
        let Outcome::Reviewed(review) = work_in_memory(&mut s, Task::Preview(vec![apply], None)).unwrap() else { panic!() };
        assert_eq!(s.document().activity_names["A1000"], "Pour");
        work_in_memory(&mut s, Task::Commit(review.request, review.sha256)).unwrap();
        assert_eq!(s.document().activity_names["A1000"], "Pour!");
        assert!(s.undo());
        assert_eq!(s.document().activity_names["A1000"], "Pour");
    }

    #[test]
    fn a_saved_rule_round_trips_through_the_editor_and_its_summary() {
        let report = json!({"rules": [{"id":"R1","name":"Rename","match_mode":"all",
            "conditions":[{"field":"wbs_id","operator":"equals","value":"A"}],
            "then":[{"field":"activity_name","operator":"append","value":"!"}]}]});
        let rules = rules_of(&report);
        assert_eq!(rules.len(), 1);
        let summary = rule_summary(&rules[0]);
        assert!(summary.contains("wbs_id equals A") && summary.contains("activity_name append !"));
        // The standard Modify Global Change window shows it and saves it back unchanged (gapsF2c).
        let rebuilt = crate::global_change_editor::Editor::from_rule(&rules[0]).rule();
        assert_eq!(rebuilt, rules[0]);
    }

    #[test]
    fn a_preview_lists_every_activity_before_and_after_and_the_undo_values_restored() {
        let report = json!({"operations": [
            {"operation":"apply","rule_id":"R1","rule_name":"Rename","evaluated_activities":2,"changed_activities":1,"unchanged_activities":1,
             "undo_records_discarded":0,"rows":[{"activity_id":"A1","branch":"then","changes":[{"field":"activity_name","before":"Old","after":"Old!"}]}]},
            {"operation":"undo","application":4,"rule_id":"R1","rule_name":"Rename","rows":[],
             "restored_values":[{"path":"/activity_names/A1","from":"Old!","to":"Old"}]}]});
        let lines = operation_lines(&report, true);
        assert!(lines[0].contains("2 evaluated, 1 changed, 1 unchanged"));
        assert!(lines.iter().any(|l| l.contains("A1: activity_name Old → Old!")));
        assert!(lines.iter().any(|l| l.contains("Undo application 4")));
        assert!(lines.iter().any(|l| l.contains("restored /activity_names/A1: Old! → Old")));
    }

    #[test]
    fn a_copied_rule_takes_an_unused_id() {
        let report = json!({"rules": [{"id":"R1","name":"Rename","match_mode":"all","conditions":[],"then":[{"field":"activity_name","operator":"append","value":"!"}]},
            {"id":"r1-copy","name":"Rename","match_mode":"all","conditions":[],"then":[{"field":"activity_name","operator":"append","value":"!"}]}]});
        let rules = rules_of(&report);
        assert_eq!(rules.len(), 2);
        assert_eq!(copy_id("R1", &rules), "R1-COPY2");
        assert_eq!(copy_id("R2", &rules), "R2-COPY");
    }
}
