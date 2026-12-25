//! Admin > Admin Categories (ADMINISTRATION-014 part 3), over the one revisioned workspace record of
//! section 4): eight tabs in the standard order (Baseline Types, Expense Categories, WBS Categories, Document Categories,
//! Document Status, Risk Categories, Notebook Topics, Units of Measure), each a grid with Add, Delete, Shift up and
//! Shift down (Risk Categories also shows Shift Left and Shift Right, greyed as in the standard behaviour), Close at the foot (no Help button).
//! The WBS tab holds the category's own name in an edit beside the heading; Notebook Topics carries the EPS, Proj,
//! WBS and Act check boxes. Units of Measure live in the currency dictionary: that tab shows and edits them in the standard
//! layout and reviews them through that dictionary (screenblk; the same list as Admin > Units of Measure). Standalone, the dialog reads and saves the local workspace; with a shared server it uses SAM's own
//! (any account reads; only a server administrator reviews and commits). Every change goes through Review Changes,
//! and a change the assignment guard would refuse is shown in the review and cannot be confirmed.
use crate::lang::{told, tr, trs};
use crate::grid_role::CellWidth;
use crate::{app::App, dialogs::{footer_enabled, Dialog}};
use eframe::egui;
use crate::grid_role::GridRole;
use sam_commands::{admin_categories::{self, Preview, Request}, lan::PreviewCommit};
use sam_domain::categories::{Change, Dictionary, NotebookTopic, Saved, Usage, MAX_ROWS};
use crate::jobs::wait;
use sam_lan_client::Client;
use sam_storage::Workspace;
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tab { Baseline, Expense, Wbs, Documents, Status, Risk, Notebook, Units }

const TABS: [(Tab, &str); 8] = [
    (Tab::Baseline, "Baseline Types"), (Tab::Expense, "Expense Categories"), (Tab::Wbs, "WBS Categories"),
    (Tab::Documents, "Document Categories"), (Tab::Status, "Document Status"), (Tab::Risk, "Risk Categories"),
    (Tab::Notebook, "Notebook Topics"), (Tab::Units, "Units of Measure"),
];

/// A window the dialog hands over to (only offered while nothing is unsaved here).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Next { ProjectExpenseCategories }

enum Operation {
    Read,
    Preview(Request),
    Commit(PreviewCommit<Request>),
}

enum Reply {
    Read(Result<Saved, String>),
    Preview(Result<(Preview, Vec<String>), String>),
    Commit(Result<Saved, String>),
}

fn start(ctx: &egui::Context, origin: String, operation: Operation) -> Result<Receiver<Reply>, String> {
    crate::jobs::spawn("sam-admin-categories", ctx, crate::jobs::job!(move {
        let reply = match Client::from_env(&origin) {
            Err(error) => match operation {
                Operation::Read => Reply::Read(Err(error)),
                Operation::Preview(_) => Reply::Preview(Err(error)),
                Operation::Commit(_) => Reply::Commit(Err(error)),
            },
            Ok(client) => match operation {
                Operation::Read => Reply::Read(wait!(client.admin_categories()).map_err(|e| e.to_string())),
                Operation::Preview(request) => Reply::Preview(
                    wait!(client.admin_post::<serde_json::Value>("/api/v1/admin/admin-categories-preview", &request))
.map_err(|e| e.to_string()).and_then(parse_preview)),
                Operation::Commit(commit) => Reply::Commit(
                    wait!(client.admin_post::<serde_json::Value>("/api/v1/admin/admin-categories", &commit)).map_err(|e| e.to_string())
.and_then(|v| serde_json::from_value::<Saved>(v["after"].clone())
.map_err(|_| "The server returned an unexpected answer. Read the categories again.".to_string()))),
            },
        };
        reply
    })).map_err(|error| format!("Could not start the Admin Categories request: {error}"))
}

/// The server's Preview answer: the Preview itself plus `refusals` (what the assignment guard would refuse now).
fn parse_preview(value: serde_json::Value) -> Result<(Preview, Vec<String>), String> {
    let refusals = value["refusals"].as_array()
.map(|a| a.iter().filter_map(|l| l.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let preview = serde_json::from_value::<Preview>(value)
.map_err(|_| "The server returned an unexpected answer. Review the change again.".to_string())?;
    Ok((preview, refusals))
}

/// The values stored work in this workspace still uses (every saved project), for the local guard.
fn local_usage(store: &Workspace) -> Result<Usage, String> {
    let summaries = store.list()?;
    let ids: Vec<&str> = summaries.iter().map(|s| s.id.as_str()).collect();
    let records = store.load_project_group(&ids)?;
    let documents: Vec<&sam_domain::workspace::ProjectDocument> = records.iter().map(|r| &r.state.document).collect();
    let mut usage = admin_categories::usage_from_documents(&documents);
    // Baseline Types of the projects' baselines.
    for record in &records {
        usage.baseline_types.extend(sam_domain::baselines::types_in_use(&record.state));
    }
    Ok(usage)
}

#[derive(Debug)]
struct Review {
    request: Request,
    sha: String,
    lines: Vec<String>,
    refusals: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct AdminCategories {
    /// The SAM server when a shared workspace is open; None for the local workspace.
    origin: Option<String>,
    started: bool,
    saved: Option<Saved>,
    draft: Option<Dictionary>,
    tab: Tab,
    selected: [Option<usize>; 8],
    review: Option<Review>,
    waiting: Option<Receiver<Reply>>,
    committing: bool,
    next: Option<Next>,
    /// The Units of Measure tab: the currency dictionary's units, read and reviewed on their own (screenblk).
    units: Option<crate::currency_ui::Currencies>,
}

fn unique(taken: impl Fn(&str) -> bool, stem: &str) -> String {
    (1..).map(|n| format!("{stem} {n}")).find(|c| !taken(c)).unwrap_or_default()
}

fn has(list: &[String], name: &str) -> bool { list.iter().any(|x| x.eq_ignore_ascii_case(name)) }

/// Move row `i` one place (`up` true) or down; returns the new position when it moved.
fn shift<T>(rows: &mut [T], i: usize, up: bool) -> Option<usize> {
    let j = if up { i.checked_sub(1)? } else { i + 1 };
    if i >= rows.len() || j >= rows.len() { return None; }
    rows.swap(i, j);
    Some(j)
}

fn tab_index(tab: Tab) -> usize { TABS.iter().position(|(t, _)| *t == tab).unwrap_or(0) }

impl AdminCategories {
    pub(crate) fn new(origin: Option<String>) -> Self {
        Self { origin, started: false, saved: None, draft: None, tab: Tab::Baseline, selected: [None; 8], review: None,
               waiting: None, committing: false, next: None, units: None }
    }

    /// The window to open next, if the author asked for the Units editor or the project's own expense categories.
    pub(crate) fn take_next(&mut self) -> Option<Dialog> {
        Some(match self.next.take()? {
            Next::ProjectExpenseCategories => Dialog::ExpenseCategories { manager: Box::default() },
        })
    }

    fn request(&self) -> Result<Request, String> {
        let (saved, draft) = self.saved.as_ref().zip(self.draft.as_ref()).ok_or("The categories are not loaded.")?;
        Ok(Request { change: Change { expected_revision: saved.revision, dictionary: draft.clone() } })
    }

    fn adopt(&mut self, saved: Saved) {
        self.draft = Some(saved.dictionary.clone());
        self.saved = Some(saved);
        self.review = None;
        self.committing = false;
        self.selected = [None; 8];
    }

    fn begin(&mut self, ctx: &egui::Context, operation: Operation) -> Result<(), String> {
        let origin = self.origin.clone().ok_or("No SAM server is open.")?;
        self.waiting = Some(start(ctx, origin, operation)?);
        Ok(())
    }

    fn receive(&mut self, reply: Reply) -> Result<String, String> {
        match reply {
            Reply::Read(result) => {
                self.adopt(result?);
                Ok("Admin Categories loaded.".into())
            }
            Reply::Preview(result) => {
                let (preview, refusals) = result.map_err(|e| { self.review = None; e })?;
                let blocked = !refusals.is_empty();
                self.review = Some(Review { request: self.request()?, sha: preview.preview_sha256, lines: preview.lines, refusals });
                Ok(if blocked { "The change would break assignments; it cannot be confirmed.".into() }
                   else { "Review the changes, then confirm them.".into() })
            }
            Reply::Commit(result) => {
                self.review = None;
                self.committing = false;
                let saved = result?;
                let revision = saved.revision;
                self.adopt(saved);
                Ok(format!("Admin Categories saved."))
            }
        }
    }

    /// The local workspace's answer, or the start of the server request. `Some` is an immediate result.
    fn run(&mut self, app: &mut App, ctx: &egui::Context, operation: Operation) -> Option<Result<String, String>> {
        if self.origin.is_some() {
            return self.begin(ctx, operation).err().map(Err);
        }
        let Some(store) = app.store.as_mut() else { return Some(Err("No workspace is open.".into())) };
        let reply = match operation {
            Operation::Read => Reply::Read(admin_categories::read(store)),
            Operation::Preview(request) => Reply::Preview(
                admin_categories::preview(store, &request).and_then(|p| {
                    let refusals = admin_categories::refusals(&p.before, &request, &local_usage(store)?);
                    Ok((p, refusals))
                })),
            Operation::Commit(commit) => Reply::Commit(
                local_usage(store).and_then(|usage| admin_categories::commit_checked(store, commit, &usage))),
        };
        let result = self.receive(reply);
        if result.is_err() { self.committing = false; }
        Some(result)
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Admin Categories");
        let mut outcome = None;
        if let Some(receiver) = &self.waiting {
            match receiver.try_recv() {
                Ok(reply) => {
                    self.waiting = None;
                    let result = self.receive(reply);
                    if result.is_err() { self.committing = false; }
                    outcome = Some(result);
                }
                Err(TryRecvError::Empty) => {
                    ui.label(tr("Contacting the SAM server…"));
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                    return (false, None);
                }
                Err(TryRecvError::Disconnected) => {
                    self.waiting = None;
                    self.review = None;
                    self.committing = false;
                    outcome = Some(Err("The Admin Categories request stopped. Open Admin Categories again.".into()));
                }
            }
        }
        if !self.started {
            self.started = true;
            if let Some(result) = self.run(app, ctx, Operation::Read) { outcome = Some(result); }
            if self.waiting.is_some() { return (false, outcome); }
        }
        let mut close = false;
        let mut operation = None;
        if let Some((lines, refusals, sha, reviewed)) =
            self.review.as_ref().map(|r| (r.lines.clone(), r.refusals.clone(), r.sha.clone(), r.request.clone()))
        {
            crate::theme::heading(ui, "Review Changes");
            egui::ScrollArea::vertical().max_height(360.).show(ui, |ui| {
                for line in &lines { ui.label(told(line)); }
                if !refusals.is_empty() {
                    ui.add_space(crate::layout::SP_SM);
                    crate::theme::strong(ui, tr("These would break assignments, so nothing can be saved:"));
                    for line in &refusals { ui.colored_label(crate::theme::CRITICAL, told(line)); }
                }
            });
            let (confirm, cancel) = footer_enabled(ui, "Confirm", !self.committing && refusals.is_empty());
            if confirm {
                self.committing = true;
                operation = Some(Operation::Commit(PreviewCommit { request: reviewed, preview_sha256: sha }));
            }
            if cancel { self.review = None; }
        } else if self.draft.is_none() {
            ui.label(tr("The categories could not be read. Close this window and open it again."));
            close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        } else {
            // Where these are kept, who may change them and the built-in lists are in Help (dlg-admin); the standard window names
            // no store and shows no note.
            let changed = self.saved.as_ref().zip(self.draft.as_ref()).is_some_and(|(s, d)| s.dictionary != *d);
            let project_open = app.session.is_some() || app.lan.can_edit();
            // The standard tab column on the left and Help, Close at the foot, as its other preference windows (theme::side_tabs;
            let (draft, selected, units, origin, next) = (&mut self.draft, &mut self.selected, &mut self.units, &self.origin, &mut self.next);
            crate::theme::side_tabs(ui, &TABS, &mut self.tab, |ui, tab| {
            let slot = tab_index(tab);
            if tab == Tab::Units {
                // The standard Units of Measure tab: the grid with Add, Delete, Shift up and Shift down
                // and its Display: menu. The units are the currency dictionary's (Admin > Units of Measure shows the same
                // list), so the tab reviews and saves them through that dictionary.
                crate::theme::strong(ui, tr("Units Of Measure"));
                let units = units.get_or_insert_with(|| crate::currency_ui::Currencies::new(origin.clone(), crate::currency_ui::Page::Units));
                if let Some(result) = units.units_tab(app, ui, ctx) { outcome = Some(result); }
            } else if let Some(draft) = draft.as_mut() {
                let sel = &mut selected[slot];
                match tab {
                    Tab::Baseline => list_page(ui, "Baseline Types", "Baseline Type", &mut draft.baseline_types, sel),
                    Tab::Expense => {
                        list_page(ui, "Expense Categories", "Expense Category", &mut draft.expense_categories, sel);
                        ui.add_space(crate::layout::SP_SM);
                        if ui.add_enabled(project_open && !changed, crate::kit::cmd("Project expense categories…"))
.on_disabled_hover_text(tr("Open a project, and review or discard your changes here first.")).clicked() {
                            *next = Some(Next::ProjectExpenseCategories);
                        }
                    }
                    Tab::Wbs => {
                        ui.horizontal(|ui| {
                            crate::theme::strong(ui, tr("WBS Category:"));
                            ui.add(egui::TextEdit::singleline(&mut draft.wbs_category).desired_width(crate::layout::W_LONG)).accessible_name(tr("WBS Category"));
                        });
                        list_page(ui, "", "Category Value", &mut draft.wbs_values, sel);
                    }
                    Tab::Documents => list_page(ui, "Document Categories", "Category", &mut draft.document_categories, sel),
                    Tab::Status => list_page(ui, "Document Status Codes", "Status Code", &mut draft.document_status, sel),
                    Tab::Risk => list_page(ui, "Risk Categories", "Risk Category", &mut draft.risk_categories, sel),
                    Tab::Notebook => notebook_page(ui, &mut draft.notebook_topics, sel),
                    // Drawn above, from the currency dictionary.
                    Tab::Units => {}
                }
            }
            });
            let units_tab = self.tab == Tab::Units;
            ui.add_space(crate::layout::SP_MD);
            crate::kit::rule(ui);
            close = crate::theme::help_close_row(ui, "dlg-admin", |ui| {
                // The Units tab reviews the units with their own buttons; the categories keep theirs on the other tabs.
                if !units_tab {
                    if ui.add_enabled(changed, crate::kit::cmd("Review Changes…")).clicked() {
                        match self.request() {
                            Ok(request) => operation = Some(Operation::Preview(request)),
                            Err(error) => outcome = Some(Err(error)),
                        }
                    }
                    if ui.add_enabled(changed, crate::kit::cmd("Discard Changes")).clicked() {
                        self.draft = self.saved.as_ref().map(|s| s.dictionary.clone());
                        self.selected = [None; 8];
                    }
                }
            });
        }
        if let Some(operation) = operation {
            if let Some(result) = self.run(app, ctx, operation) { outcome = Some(result); }
        }
        (close, outcome)
    }
}

/// all eight tabs). `risk` adds the Risk tab's greyed Shift Left / Shift Right.
fn buttons<T>(ui: &mut egui::Ui, rows: &mut Vec<T>, selected: &mut Option<usize>, make: impl FnOnce(&[T]) -> T, risk: bool) {
    let len = rows.len();
    let sel = selected.filter(|&i| i < len);
    ui.vertical(|ui| {
        use crate::compat_dictionary::column_button as button;
        if button(ui, len < MAX_ROWS, crate::kit::cmd("Add")).clicked() {
            let row = make(rows);
            rows.push(row);
            *selected = Some(rows.len() - 1);
        }
        if button(ui, sel.is_some(), crate::kit::cmd("Delete")).clicked() {
            if let Some(i) = sel {
                rows.remove(i);
                *selected = (!rows.is_empty()).then(|| i.min(rows.len() - 1));
            }
        }
        if button(ui, sel.is_some_and(|i| i > 0), crate::kit::cmd("Shift up")).clicked() {
            if let Some(i) = sel { *selected = shift(rows, i, true); }
        }
        if button(ui, sel.is_some_and(|i| i + 1 < len), crate::kit::cmd("Shift down")).clicked() {
            if let Some(i) = sel { *selected = shift(rows, i, false); }
        }
        if risk {
            button(ui, false, crate::kit::cmd("Shift Left")).on_disabled_hover_text(tr("SAM's risk categories are a flat list."));
            button(ui, false, crate::kit::cmd("Shift Right")).on_disabled_hover_text(tr("SAM's risk categories are a flat list."));
        }
    });
}

fn list_page(ui: &mut egui::Ui, heading: &str, column: &str, list: &mut Vec<String>, selected: &mut Option<usize>) {
    if !heading.is_empty() { crate::theme::strong(ui, told(heading)); }
    // The standard "Display: <list>" button over the grid (Document Status's list is "Document Status Codes").
    crate::display_menu::display_menu(ui, if heading.is_empty() { "WBS Categories" } else { heading });
    let mut pick = None;
    // The standard behaviour opens each list with its first row selected, so Delete and Shift down are enabled.
    if selected.is_none() && !list.is_empty() { *selected = Some(0); }
    ui.horizontal_top(|ui| {
    // Window rules 3 and 10 (r18 walk): the list framed with its headings band, as wide as its cells (it was sized from the
    // room the window had, and the window grew by a button column every frame: Admin Categories never settled).
    crate::kit::list_frame(ui, ("cat-scroll", column), egui::vec2(340., 300.), |ui| {
        crate::kit::flat_cells(ui, |ui| { crate::kit::with_heading_band(ui, |ui| crate::layout::table_grid(("cat-grid", column)).num_columns(1).min_col_width(240.).striped(true).show(ui, |ui| {
            crate::theme::strong(ui, column);
            ui.end_row();
            for (i, name) in list.iter_mut().enumerate() {
                let response = ui.add(egui::TextEdit::singleline(name).cell_width(320.)).accessible_name(format!("{column} {}", i + 1));
                if response.has_focus() || response.clicked() { pick = Some(i); }
                ui.end_row();
            }
        })).as_grid(ui, if heading.is_empty() { "WBS Categories" } else { heading }); });
    });
    if pick.is_some() { *selected = pick; }
    let risk = column == "Risk Category";
    buttons(ui, list, selected, |rows| unique(|c| has(rows, c), "New"), risk);
    });
}

fn notebook_page(ui: &mut egui::Ui, topics: &mut Vec<NotebookTopic>, selected: &mut Option<usize>) {
    crate::theme::strong(ui, tr("Notebook"));
    crate::display_menu::display_menu(ui, "Notebook Topics");
    let mut pick = None;
    if selected.is_none() && !topics.is_empty() { *selected = Some(0); }
    ui.horizontal_top(|ui| {
    egui::ScrollArea::vertical().max_height(300.).id_salt("cat-notebook-scroll").show(ui, |ui| {
        crate::layout::table_grid("cat-notebook-grid").num_columns(5).striped(true).show(ui, |ui| {
            for title in ["Notebook Topic", "EPS", "Proj", "WBS", "Act"] { crate::theme::strong(ui, told(title)); }
            ui.end_row();
            for (i, t) in topics.iter_mut().enumerate() {
                let name = ui.add(egui::TextEdit::singleline(&mut t.name).cell_width(260.)).accessible_name(trs(format!("Notebook Topic {}", i + 1)));
                let mut touched = name.has_focus() || name.clicked();
                for (value, hint) in [(&mut t.eps, "EPS"), (&mut t.project, "Project"), (&mut t.wbs, "WBS"), (&mut t.activity, "Activity")] {
                    touched |= ui.checkbox(value, "").on_hover_text(told(hint)).accessible_name(trs(format!("{hint} for topic {}", i + 1))).clicked();
                }
                if touched { pick = Some(i); }
                ui.end_row();
            }
        }).as_grid(ui, "Notebook Topics");
    });
    if pick.is_some() { *selected = pick; }
    buttons(ui, topics, selected, |rows| NotebookTopic {
        name: unique(|c| rows.iter().any(|t| t.name.eq_ignore_ascii_case(c)), "New Topic"),
        eps: true, project: true, wbs: true, activity: true,
    }, false);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_moves_a_row_and_stops_at_the_ends() {
        let mut rows = vec!["a", "b", "c"];
        assert_eq!(shift(&mut rows, 1, true), Some(0));
        assert_eq!(rows, ["b", "a", "c"]);
        assert_eq!(shift(&mut rows, 0, true), None);
        assert_eq!(shift(&mut rows, 2, false), None);
        assert_eq!(shift(&mut rows, 0, false), Some(1));
        assert_eq!(rows, ["a", "b", "c"]);
    }

    #[test]
    fn new_names_are_unique_ignoring_case() {
        let list = vec!["new 1".to_string(), "New 2".to_string()];
        assert_eq!(unique(|c| has(&list, c), "New"), "New 3");
    }

    #[test]
    fn the_eight_tabs_are_in_compat_order_and_each_has_a_selection_slot() {
        let names: Vec<&str> = TABS.iter().map(|(_, n)| *n).collect();
        assert_eq!(names, ["Baseline Types", "Expense Categories", "WBS Categories", "Document Categories",
                           "Document Status", "Risk Categories", "Notebook Topics", "Units of Measure"]);
        for (i, (tab, _)) in TABS.iter().enumerate() { assert_eq!(tab_index(*tab), i); }
    }

    #[test]
    fn a_preview_with_refusals_is_kept_and_blocks_confirmation() {
        let mut dialog = AdminCategories::new(None);
        dialog.adopt(Saved::default());
        dialog.draft.as_mut().unwrap().risk_categories.retain(|c| c != "Schedule");
        let request = dialog.request().unwrap();
        let preview = admin_categories::preview_against(&Saved::default(), &request).unwrap();
        let usage = Usage { risk_categories: ["Schedule".to_string()].into(), ..Usage::default() };
        let refusals = admin_categories::refusals(&preview.before, &request, &usage);
        assert_eq!(refusals.len(), 1);
        dialog.receive(Reply::Preview(Ok((preview, refusals)))).unwrap();
        assert_eq!(dialog.review.as_ref().unwrap().refusals.len(), 1);
    }

    #[test]
    fn the_server_preview_answer_carries_its_refusals() {
        let request = Request { change: Change { expected_revision: 0, dictionary: Saved::default().dictionary } };
        let mut dictionary = Saved::default().dictionary;
        dictionary.document_status.push("Archived".into());
        let request = Request { change: Change { dictionary, ..request.change } };
        let preview = admin_categories::preview_against(&Saved::default(), &request).unwrap();
        let mut value = serde_json::to_value(&preview).unwrap();
        value["refusals"] = serde_json::json!(["Schedule is used."]);
        let (parsed, refusals) = parse_preview(value).unwrap();
        assert_eq!(parsed, preview);
        assert_eq!(refusals, ["Schedule is used."]);
    }
}
