use crate::lang::{told, tr, trs};
use crate::{app::App, theme::*};
use eframe::egui;
use sam_commands::Command;
use sam_domain::{
    cost_accounts::{AccountAssignment, AccountKind, CostAccount, recognized_rows},
    global_dictionaries::{Origin, listed},
    workspace::ProjectDocument,
};

/// lists the enterprise cost accounts a project can use: the workspace's accounts, then the project's own whose ID
/// the workspace does not hold (a project's same-ID account is its retained copy).
pub fn merged_rows(workspace: &[CostAccount], own: &[CostAccount]) -> Vec<(Origin, CostAccount)> {
    listed(workspace, own, |a| a.id.as_str()).into_iter().map(|l| (l.origin, l.item.clone())).collect()
}

/// The project copies an account command needs first: the workspace ancestors a saved account's parent names.
pub fn prerequisites(doc: &ProjectDocument, workspace: &[CostAccount], command: &Command) -> Result<Vec<Command>, String> {
    let Command::SaveCostAccount { account, .. } = command else {
        return Ok(vec![]);
    };
    let Some(parent) = &account.parent_id else {
        return Ok(vec![]);
    };
    Ok(sam_commands::cost_accounts::copies_from_workspace(doc, workspace, parent)?
.into_iter()
.map(|account| Command::SaveCostAccount { account, replace: false })
.collect())
}

impl App {
    /// The workspace's enterprise lists as the project dialogs merge them (read once, kept until the lists change).
    /// Empty on a shared session: the server's dictionaries are not the workspace's.
    pub(crate) fn workspace_lists(&mut self) -> std::sync::Arc<sam_domain::global_dictionaries::GlobalDictionaries> {
        if self.lan.active() {
            return Default::default();
        }
        if self.workspace_lists_cache.is_none() {
            let read = self.store.as_ref().and_then(|s| s.global_dictionaries().ok()).unwrap_or_default();
            self.workspace_lists_cache = Some(std::sync::Arc::new(read));
        }
        self.workspace_lists_cache.clone().unwrap_or_default()
    }

    pub(crate) fn workspace_cost_accounts(&mut self) -> Vec<CostAccount> {
        self.workspace_lists().cost_accounts.clone()
    }

    /// Stages the project copies an account needs (its workspace ancestors), then the command itself, as one change:
    /// one Review Changes and one Undo step (edit_rules.rs rule 2). A copy the same action already sends is not sent
    /// twice.
    pub(crate) fn apply_with_workspace_accounts(&mut self, command: Command) -> Result<(), String> {
        let workspace = self.workspace_cost_accounts();
        let mut commands = Vec::new();
        if let Some(s) = &self.session {
            for copy in prerequisites(s.document(), &workspace, &command)? {
                if !self.group_holds(&copy) {
                    commands.push(copy);
                }
            }
        }
        commands.push(command);
        self.apply_all(commands)
    }

    /// Assigning a workspace account to an expense: the project keeps its own copy, made by the ordinary save command.
    pub(crate) fn apply_expense_with_account(&mut self, command: Command) -> Result<(), String> {
        let workspace = self.workspace_cost_accounts();
        if let (Some(s), Command::SaveExpense { expense, .. }) = (&self.session, &command)
            && let Some(AccountAssignment::Account { id }) = &expense.cost_account
        {
            let copies = sam_commands::cost_accounts::copies_from_workspace(s.document(), &workspace, id)?;
            // The copies and the expense are one change (edit_rules.rs rule 2).
            let mut commands: Vec<Command> = copies.into_iter().map(|account| Command::SaveCostAccount { account, replace: false }).collect();
            commands.push(command);
            return self.apply_all(commands);
        }
        self.apply(command)
    }
}

pub fn label(doc: &ProjectDocument, choice: Option<&AccountAssignment>) -> String {
    match choice {
        None | Some(AccountAssignment::Unassigned) => "Unassigned".into(),
        Some(AccountAssignment::Account { id }) => recognized_rows(doc)
.ok()
.and_then(|rows| rows.into_iter().find(|r| r.id == *id))
.map_or_else(
                || format!("Unknown account: {id}"),
                |r| format!("{} | {}", r.id, r.name),
),
    }
}

/// `label` for an account the project does not hold yet but the workspace does (chosen, copy made on save).
pub fn label_with(doc: &ProjectDocument, workspace: &[CostAccount], choice: Option<&AccountAssignment>) -> String {
    if let Some(AccountAssignment::Account { id }) = choice
        && let Some(row) = workspace.iter().find(|r| &r.id == id)
        && !recognized_rows(doc).is_ok_and(|rows| rows.iter().any(|r| &r.id == id))
    {
        return format!("{} | {}", row.id, row.name);
    }
    label(doc, choice)
}

/// The selected account's Cost Account ID and Cost Account Name as typed (edits them in the details pane, screenblk2).
/// `saved` is the account they belong to; None for the one Add (or Paste) started, which carries its parent and notes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cells {
    pub saved: Option<String>,
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub description: String,
}

/// The account's uses, or why they cannot be read. Read only.
fn in_use_list(ui: &mut egui::Ui, uses: &Result<Vec<sam_commands::in_use::Use>, String>) {
    match uses {
        Err(e) => {
            ui.colored_label(CRITICAL, trs(format!("Uses cannot be listed: {e}")));
        }
        Ok(uses) if uses.is_empty() => {
            ui.small(tr("Not in use in this project."));
        }
        Ok(uses) => {
            ui.colored_label(COPPER_TEXT, trs(format!("In use: {}", sam_commands::in_use::summary(uses))));
            egui::ScrollArea::vertical().id_salt("account-in-use").max_height(140.).show(ui, |ui| {
                for u in uses {
                    ui.small(told(u.line()));
                }
            });
        }
    }
}

#[derive(Debug, Default)]
pub struct Manager {
    pub remove: Option<CostAccount>,
    /// The row chosen in the grid (its account ID).
    pub selected: Option<String>,
    /// The standard open message box: the filter notice of Add, or the question of Del. / Merge.
    pub notice: Option<Notice>,
    /// changes the filter to all cost accounts only on the first Add; later Adds show no box.
    pub filter_notice_done: bool,
    /// The details pane's cells (edits the account in place).
    pub cells: Option<Cells>,
    /// The standard HTML editor on the chosen account's description (Modify), while open.
    pub notes: Option<crate::html_notes::Editor>,
    /// Accounts whose children are folded away (Display: Expand All / Collapse All).
    pub collapsed: std::collections::BTreeSet<String>,
    /// The standard Table Font and Row dialog over this window's font and row height, while open (screenblk3).
    pub table: Option<crate::table_style::Editor>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Add,
    Delete,
}
impl Manager {
    /// The standard behaviour keeps an account's typed cells when the window closes (they are saved as the cell is left); nothing waits.
    pub fn request_close(&mut self) -> bool {
        true
    }
}

/// The commands that keep the typed cells: a new account; a renamed one (or a moved description); or a new Cost Account
/// ID, which the standard behaviour lets the planner type over: SAM saves the account under the new ID, moves its child accounts under it
/// and then replaces the old account by it, which moves every expense and resource link (`replacement::cost_account`).
/// The replacement is planned against the document after the first two steps, so `then` returns it once they ran.
pub enum CellCommands {
    None,
    /// The typed cells are not an account yet (an empty ID or name); the cells go back to what is saved.
    Revert,
    Commands(Vec<Command>),
    /// The steps of a new ID: these commands, then the old account replaced by `new_id`.
    Rename { first: Vec<Command>, old_id: String, new_id: String },
}

pub fn cell_commands(cells: &Cells, rows: &[CostAccount]) -> CellCommands {
    let id = cells.id.trim().to_owned();
    let name = cells.name.trim().to_owned();
    match &cells.saved {
        None => {
            if id.is_empty() || name.is_empty() {
                return CellCommands::Revert;
            }
            CellCommands::Commands(vec![Command::SaveCostAccount {
                account: CostAccount { kind: AccountKind::Local, id, name, description: cells.description.clone(), parent_id: cells.parent_id.clone() },
                replace: false,
            }])
        }
        Some(old) => {
            let Some(row) = rows.iter().find(|r| &r.id == old) else { return CellCommands::None };
            if id == row.id && name == row.name {
                return CellCommands::None;
            }
            if id.is_empty() || name.is_empty() {
                return CellCommands::Revert;
            }
            if id == row.id {
                return CellCommands::Commands(vec![Command::SaveCostAccount { account: CostAccount { name, ..row.clone() }, replace: true }]);
            }
            let mut first = vec![Command::SaveCostAccount { account: CostAccount { id: id.clone(), name, ..row.clone() }, replace: false }];
            for child in rows.iter().filter(|r| r.parent_id.as_deref() == Some(old.as_str())) {
                first.push(Command::SaveCostAccount { account: CostAccount { parent_id: Some(id.clone()), ..child.clone() }, replace: true });
            }
            CellCommands::Rename { first, old_id: old.clone(), new_id: id }
        }
    }
}

/// The standard Display menu of the Cost Accounts window.
fn display_items(tree: bool) -> Vec<crate::compat_dictionary::Item> {
    crate::compat_dictionary::cost_account_items("Cost Accounts Details", tree)
}

impl App {
    /// Applies the typed cells (see `cell_commands`); the message, or None when nothing was typed.
    fn keep_account_cells(&mut self, m: &mut Manager, rows: &[CostAccount]) -> Option<Result<String, String>> {
        let cells = m.cells.clone()?;
        let result = match cell_commands(&cells, rows) {
            CellCommands::None => return None,
            CellCommands::Revert => {
                m.cells = None;
                if cells.saved.is_none() {
                    m.selected = None;
                }
                return Some(Err("A cost account needs a Cost Account ID and a Cost Account Name.".into()));
            }
            // The typed row is one change: one Review Changes and one Undo step (edit_rules.rs rule 2).
            CellCommands::Commands(commands) => self.apply_as_one(|app| commands.into_iter().try_for_each(|c| app.apply_with_workspace_accounts(c))),
            CellCommands::Rename { first, old_id, new_id } => (|| {
                // The resources that name the old account (the replacement's own list), read before the new account
                // exists: the new account and the replacement are then staged together, so a reviewed first step no
                // longer leaves the replacement to fail on a working copy without the new account.
                let session = self.session.as_ref().ok_or("No open project")?;
                let resource_ids: Vec<String> = sam_domain::resource_cost_accounts::read(session.document())?.into_iter()
.filter(|l| l.account_id == old_id).map(|l| l.resource_id)
.collect::<std::collections::BTreeSet<_>>().into_iter().collect();
                self.apply_as_one(|app| {
                    first.into_iter().try_for_each(|c| app.apply_with_workspace_accounts(c))?;
                    app.apply(Command::ReplaceCostAccount { id: old_id.clone(), replacement: Some(new_id.clone()), resource_ids })
                })
            })(),
        };
        m.cells = None;
        Some(match result {
            Ok(()) => {
                m.selected = Some(cells.id.trim().to_owned());
                Ok("Account changed. Commit saves it; Undo and Redo are available.".into())
            }
            Err(e) => {
                // A new account that is refused (an ID in use, for one) is not kept, as the standard behaviour leaves no half-made row.
                if cells.saved.is_none() {
                    m.selected = None;
                }
                Err(e)
            }
        })
    }

    /// Enterprise > Cost Accounts with a project open, the standard window: "Display:
    /// Current Project's Cost Account" over the account tree (Cost Account ID, Cost Account Name); Close, Add, Del. /
    /// Merge, Cut, Copy, Paste, the four arrows and Help in one column; under the tree the chosen account's Cost Account ID
    /// and Cost Account Name, edited in place, and its Cost Account Description: The standard notes box with Modify (the standard HTML
    /// editor), Print and Copy. Add first shows the standard filter notice; Del. / Merge asks the standard question, then lists the uses and
    /// offers a replacement (UI-03). The workspace's accounts are listed first (the standard behaviour shows one enterprise list); their
    /// cells are read only here and Modify opens the workspace's list.
    pub fn cost_accounts_body(
        &mut self,
        ui: &mut egui::Ui,
        m: &mut Manager,
) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Cost Accounts");
        let workspace = self.workspace_cost_accounts();
        let mut open_workspace = false;
        let Some(s) = &self.session else {
            return (true, None);
        };
        let support = sam_commands::require_expense_edit(s.document());
        let own = recognized_rows(s.document());
        // The workspace's accounts first, then the project's own (the standard behaviour shows one enterprise list).
        let merged = merged_rows(&workspace, own.as_ref().map(Vec::as_slice).unwrap_or(&[]));
        let rows: Result<Vec<CostAccount>, String> = match &own {
            Ok(_) => Ok(merged.iter().map(|(_, a)| a.clone()).collect()),
            Err(e) => Err(e.clone()),
        };
        let own_rows = own.clone().unwrap_or_default();
        let from_workspace = |id: &str| merged.iter().any(|(o, a)| *o == Origin::Workspace && a.id == id);
        if let Err(e) = &support {
            ui.colored_label(CRITICAL, told(e));
        }
        let mut command = None;
        let mut back = false;
        let mut close = false;
        let mut outcome: Option<Result<String, String>> = None;
        if let Some(row) = &m.remove {
            crate::kit::rule(ui);
            ui.label(trs(format!("Remove {} | {}?", row.id, row.name)));
            ui.label(
                tr("Parents and assigned accounts cannot be removed. Reparent children and clear or reassign expenses first."),
);
            // UI-03 Cost Account in Use.
            let uses = sam_commands::in_use::cost_account(s.document(), &row.id);
            in_use_list(ui, &uses);
            let free = uses.as_ref().is_ok_and(Vec::is_empty);
            // Select Replacement Cost Account (UI-03): delete it and move every use listed above.
            if support.is_ok() && uses.as_ref().is_ok_and(|u| !u.is_empty()) {
                let others = own.as_ref().map(|rows| crate::replacement_ui::choices(rows.iter().map(|r| (r.id.as_str(), r.name.as_str())), &row.id)).unwrap_or_default();
                let doc = s.document();
                if let Some(replace) = crate::replacement_ui::picker(
                    ui,
                    "cost-account",
                    "Delete and move its uses to another account",
                    "Delete account and move its uses",
                    &others,
                    |to| sam_commands::replacement::cost_account(doc, &row.id, to),
                    |to, plan| Command::ReplaceCostAccount { id: row.id.clone(), replacement: Some(to.to_string()), resource_ids: plan.resource_ids.clone() },
) {
                    command = Some(replace);
                }
                if let Some(delete) = crate::replacement_ui::without_replacement(
                    ui,
                    "cost-account",
                    "Delete without a replacement",
                    "Delete account and clear its uses",
                    sam_commands::replacement::cost_account_without_replacement(doc, &row.id),
                    |plan| Command::ReplaceCostAccount { id: row.id.clone(), replacement: None, resource_ids: plan.resource_ids.clone() },
) {
                    command = Some(delete);
                }
            }
            crate::kit::row(ui, |ui| {
                if ui
.add_enabled(support.is_ok() && free, crate::kit::cmd("Remove account"))
.clicked()
                {
                    command = Some(Command::RemoveCostAccount { id: row.id.clone() });
                }
                if ui.add(crate::kit::cmd("Cancel removal")).clicked() {
                    back = true;
                }
            });
        } else {
            let rows_ok = rows.as_ref().ok().cloned().unwrap_or_default();
            let pending_new = m.cells.as_ref().is_some_and(|c| c.saved.is_none());
            if !pending_new && m.selected.as_ref().is_some_and(|id| !rows_ok.iter().any(|r| &r.id == id)) {
                m.selected = None;
            }
            let chosen = m.selected.as_ref().and_then(|id| rows_ok.iter().find(|r| &r.id == id)).cloned();
            let chosen_in_workspace = chosen.as_ref().is_some_and(|r| from_workspace(&r.id));
            // The details pane shows the chosen account's cells (or the new one's).
            if !pending_new && m.cells.as_ref().map(|c| c.saved.clone()) != Some(chosen.as_ref().map(|r| r.id.clone())) {
                m.cells = chosen.as_ref().map(|r| Cells { saved: Some(r.id.clone()), id: r.id.clone(), name: r.name.clone(), parent_id: r.parent_id.clone(), description: r.description.clone() });
            }
            let order = crate::compat_dictionary::tree_order(&rows_ok, |r| r.id.as_str(), |r| r.parent_id.as_deref());
            let tree = rows_ok.iter().any(|r| r.parent_id.is_some());
            let act = crate::compat_dictionary::display_menu(ui, "cost-accounts", "Display: Current Project's Cost Account", &display_items(tree));
            let look = crate::table_style::look(ui.ctx(), &self.workspace_path, "cost-accounts");
            match act {
                Some(crate::compat_dictionary::DisplayAct::ExpandAll) => m.collapsed.clear(),
                Some(crate::compat_dictionary::DisplayAct::CollapseAll) => m.collapsed = rows_ok.iter().filter_map(|r| r.parent_id.clone()).collect(),
                Some(crate::compat_dictionary::DisplayAct::TableFont) => m.table = Some(crate::table_style::Editor::new("cost-accounts", look.clone())),
                _ => {}
            }
            let row_height = look.row_height_points();
            let (mut add, mut delete_asked, mut cut, mut copy, mut paste) = (false, false, false, false, false);
            let print = act == Some(crate::compat_dictionary::DisplayAct::Print);
            let (mut left, mut right) = (false, false);
            let mut clicked: Option<String> = None;
            let height = (ui.ctx().content_rect().height() - 420.).clamp(100., 175.);
            crate::kit::beside(ui, |ui| {
                ui.vertical(|ui| {
                    crate::kit::set_width(ui, 413.);
                    if let Err(e) = &rows {
                        ui.colored_label(CRITICAL, told(e));
                    }
                    let frame = crate::layout::group_frame(ui).show(ui, |ui| {
                        crate::kit::set_min_width(ui, 401.);
                        // On a phone held upright the names have more of the list.
                        let id_w = if crate::kit::upright(ui) { 130. } else { 180. };
                        ui.horizontal(|ui| {
                            crate::theme::left_cell(ui, [id_w, 18.], egui::Label::new(egui::RichText::new(tr("Cost Account ID")).family(crate::theme::semibold_family())));
                            ui.label(egui::RichText::new(tr("Cost Account Name")).family(crate::theme::semibold_family()));
                        });
                        // r18: the list keeps its height with few rows (it shrank to one line beside the full button column).
                        egui::ScrollArea::vertical().id_salt("account-directory").max_height(height).min_scrolled_height(height).auto_shrink([false, false]).show(ui, |ui| {
                            let mut hide_below: Option<usize> = None;
                            for &(depth, at) in &order {
                                if let Some(d) = hide_below {
                                    if depth > d {
                                        continue;
                                    }
                                    hide_below = None;
                                }
                                let row = &rows_ok[at];
                                if m.collapsed.contains(&row.id) {
                                    hide_below = Some(depth);
                                }
                                let on = m.selected.as_deref() == Some(row.id.as_str()) && !pending_new;
                                let kids = rows_ok.iter().any(|r| r.parent_id.as_deref() == Some(row.id.as_str()));
                                ui.push_id(&row.id, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.add_space(14. * depth as f32);
                                        if kids {
                                            let shut = m.collapsed.contains(&row.id);
                                            if crate::theme::tree_toggle(ui, shut).accessible_name(format!("{} {}", if shut { "Expand" } else { "Collapse" }, row.id)).clicked() {
                                                if shut {
                                                    m.collapsed.remove(&row.id);
                                                } else {
                                                    m.collapsed.insert(row.id.clone());
                                                }
                                            }
                                        }
                                        let id = ui.add_sized([(id_w - 10. - 14. * depth as f32).max(60.), row_height], egui::Button::selectable(on, (crate::table_style::text(&look, &row.id), egui::Atom::grow())).truncate()).accessible_name(row.id.clone());
                                        ui.add(egui::Label::new(crate::table_style::text(&look, &row.name)).truncate());
                                        if id.clicked() {
                                            clicked = Some(row.id.clone());
                                        }
                                    });
                                });
                            }
                            if pending_new {
                                crate::kit::row(ui, |ui| {
                                    let _ = ui.add_sized([crate::kit::within(ui, 170.), 18.], egui::Button::selectable(true, (tr("(New)"), egui::Atom::grow())));
                                });
                            }
                            if rows_ok.is_empty() && !pending_new {
                                ui.label(tr("No cost accounts in this project."));
                            }
                        });
                    });
                    crate::compat_dictionary::mark_grid(ui, frame.response.rect, "Cost Accounts");
                });
                // The standard button column: Close, Add, Del. / Merge, Cut, Copy, Paste, the four arrows, Help.
                ui.vertical(|ui| {
                    let size = egui::vec2(108., 25.);
                    close = crate::dialogs::side_button(ui, true, crate::kit::cmd("Close").min_size(size)).clicked();
                    add = crate::dialogs::side_button(ui, support.is_ok(), crate::kit::cmd("Add").min_size(size)).clicked();
                    delete_asked = crate::dialogs::side_button(ui, support.is_ok() && chosen.is_some(), crate::kit::cmd("Del. / Merge").min_size(size)).clicked();
                    let kept = crate::dictionary_clipboard::kept::<(String, String, Option<String>)>(ui.ctx(), "cost-accounts");
                    cut = crate::dialogs::side_button(ui, support.is_ok() && chosen.is_some() && !chosen_in_workspace, crate::kit::cmd("Cut").min_size(size)).clicked();
                    copy = crate::dialogs::side_button(ui, support.is_ok() && chosen.is_some(), crate::kit::cmd("Copy").min_size(size)).clicked();
                    paste = crate::dialogs::side_button(ui, support.is_ok() && kept.is_some(), crate::kit::cmd("Paste").min_size(size)).clicked();
                    ui.add_space(crate::layout::SP_SM);
                    let on = support.is_ok() && chosen.is_some() && !chosen_in_workspace;
                    // The standard tree rule (screens2): Left needs a parent, Right an account above at the same level (the
                    // one the move reads below).
                    let can = chosen.as_ref().filter(|_| on).map_or_else(crate::compat_dictionary::TreeArrows::default, |row| {
                        let siblings: Vec<&CostAccount> = rows_ok.iter().filter(|r| r.parent_id == row.parent_id).collect();
                        let at = siblings.iter().position(|r| r.id == row.id).unwrap_or(0);
                        crate::compat_dictionary::TreeArrows::of(row.parent_id.is_some(), at, siblings.len())
                    });
                    let (can_left, can_right) = (can.left, can.right);
                    (left, right) = crate::list_dialog::move_levels(ui, can_left, can_right);
                    ui.add_space(crate::layout::SP_SM);
                    crate::dialog_help::column_button(ui, "dlg-dictionaries", size);
                });
            });
            // The chosen account under the tree (the standard details pane): Cost Account ID and Cost Account Name over their
            // boxes, edited in place, then the Cost Account Description with Modify, Print and Copy.
            let mut leave_cells = false;
            if crate::compat_dictionary::details_shown(ui.ctx(), "cost-accounts") {
                let editable = support.is_ok() && !chosen_in_workspace && m.cells.is_some();
                crate::kit::beside(ui, |ui| {
                    ui.vertical(|ui| {
                        let l = ui.label(tr("Cost Account ID"));
                        let mut blank = String::new();
                        let text = m.cells.as_mut().map_or(&mut blank, |c| &mut c.id);
                        let r = ui.add_enabled(editable, egui::TextEdit::singleline(text).desired_width(crate::layout::W_SHORT)).labelled_by(l.id);
                        leave_cells |= r.lost_focus();
                    });
                    ui.vertical(|ui| {
                        let l = ui.label(tr("Cost Account Name"));
                        let mut blank = String::new();
                        let text = m.cells.as_mut().map_or(&mut blank, |c| &mut c.name);
                        let r = ui.add_enabled(editable, egui::TextEdit::singleline(text).desired_width(crate::kit::within(ui, crate::layout::W_LONG))).labelled_by(l.id);
                        leave_cells |= r.lost_focus();
                    });
                });
                if chosen_in_workspace {
                    ui.small(tr("Enterprise account: Modify opens the workspace list, which saves through a reviewed Preview."));
                }
                ui.label(tr("Cost Account Description"));
                let note = chosen.as_ref().map(|r| r.description.clone()).unwrap_or_default();
                crate::html_notes::show_note(ui, "cost-accounts", &note, egui::vec2(389., 114.));
                match crate::html_notes::buttons(ui, support.is_ok() && chosen.is_some() && m.notes.is_none(), !note.trim().is_empty()) {
                    Some(crate::html_notes::Act::Modify) if chosen_in_workspace => open_workspace = true,
                    Some(crate::html_notes::Act::Modify) => m.notes = Some(crate::html_notes::editor(&note)),
                    Some(crate::html_notes::Act::Print) => {
                        let result = crate::html_notes::print(&self.workspace_path, "cost-account-notes", "Cost Account", &note);
                        outcome = Some(result);
                    }
                    Some(crate::html_notes::Act::Copy) => crate::html_notes::copy(ui.ctx(), &note),
                    None => {}
                }
            }
            crate::dialog_help::topic_text(ui, "dlg-dictionaries");
            if let Some(editor) = m.table.as_mut()
                && let Some(result) = crate::table_style::show(ui.ctx(), &self.workspace_path, editor)
            {
                m.table = None;
                if result.as_ref().is_err() || result.as_ref().is_ok_and(|t| !t.is_empty()) {
                    outcome = Some(result);
                }
            }
            if let (Some(editor), Some(row)) = (m.notes.as_mut(), chosen.as_ref()) {
                match crate::html_notes::show_editor(ui.ctx(), "cost-accounts", editor) {
                    Some(crate::html_notes::Done::Keep(html)) => {
                        m.notes = None;
                        if html != row.description {
                            command = Some(Command::SaveCostAccount { account: CostAccount { description: html, ..row.clone() }, replace: true });
                        }
                    }
                    Some(crate::html_notes::Done::Cancel) => m.notes = None,
                    None => {}
                }
            } else if m.notes.is_some() {
                m.notes = None;
            }
            // Leaving a cell keeps it (the standard behaviour saves a cell as it is left); so does choosing another row or a button.
            if leave_cells || clicked.is_some() || add || paste || close || left || right || delete_asked || cut {
                if let Some(result) = self.keep_account_cells(m, &own_rows) {
                    outcome = Some(result);
                }
            }
            if let Some(id) = clicked {
                m.selected = Some(id);
                m.cells = None;
            }
            if add {
                if m.filter_notice_done {
                    m.cells = Some(Cells { parent_id: chosen.as_ref().and_then(|r| r.parent_id.clone()), ..Cells::default() });
                } else {
                    m.notice = Some(Notice::Add);
                }
            }
            if delete_asked {
                if chosen_in_workspace {
                    open_workspace = true;
                } else {
                    m.notice = Some(Notice::Delete);
                }
            }
            match m.notice {
                Some(Notice::Add) => match crate::compat_dictionary::message_box(ui.ctx(), "cost-accounts", "Information", "In order to add a cost account, the filter will be changed to display all cost accounts.", &[crate::compat_dictionary::Answer::Ok, crate::compat_dictionary::Answer::Cancel]) {
                    Some(crate::compat_dictionary::Answer::Ok) => {
                        m.notice = None;
                        m.filter_notice_done = true;
                        m.cells = Some(Cells { parent_id: chosen.as_ref().and_then(|r| r.parent_id.clone()), ..Cells::default() });
                    }
                    Some(_) => m.notice = None,
                    None => {}
                },
                Some(Notice::Delete) => match crate::compat_dictionary::message_box(ui.ctx(), "cost-accounts", "SAM Scheduler", "Are you sure you want to delete the selected cost account(s)?  This cannot be undone.", &[crate::compat_dictionary::Answer::Yes, crate::compat_dictionary::Answer::No, crate::compat_dictionary::Answer::Cancel]) {
                    Some(crate::compat_dictionary::Answer::Yes) => {
                        m.notice = None;
                        if let Some(row) = &chosen {
                            m.remove = Some(row.clone());
                        }
                    }
                    Some(_) => m.notice = None,
                    None => {}
                },
                None => {}
            }
            if (copy || cut) && let Some(row) = &chosen {
                crate::dictionary_clipboard::keep(ui.ctx(), "cost-accounts", (row.name.clone(), row.description.clone(), row.parent_id.clone()));
            }
            if cut && let Some(row) = &chosen {
                m.remove = Some(row.clone());
            }
            // The standard Paste: a new account from the copied one (name, description, parent); its ID is typed in its cell.
            if paste && let Some((name, description, parent_id)) = crate::dictionary_clipboard::kept::<(String, String, Option<String>)>(ui.ctx(), "cost-accounts") {
                m.cells = Some(Cells { saved: None, id: String::new(), name, parent_id, description });
            }
            // Left: out one level (under the parent's parent). Right: in one level (under the account above, at the
            // same level). Both are an ordinary replace of the account's parent.
            if let Some(row) = chosen.as_ref().filter(|_| left || right) {
                let new_parent = if left {
                    row.parent_id.as_ref().map(|p| rows_ok.iter().find(|r| &r.id == p).and_then(|r| r.parent_id.clone()))
                } else {
                    let siblings: Vec<&CostAccount> = rows_ok.iter().filter(|r| r.parent_id == row.parent_id).collect();
                    siblings.iter().position(|r| r.id == row.id).and_then(|at| at.checked_sub(1)).map(|at| Some(siblings[at].id.clone()))
                };
                match new_parent {
                    Some(parent_id) => {
                        let mut moved = row.clone();
                        moved.parent_id = parent_id;
                        command = Some(Command::SaveCostAccount { account: moved, replace: true });
                    }
                    None => {
                        return (false, Some(Err(if left { format!("Cost account {} is already at the top level.", row.id) } else { format!("Cost account {} has no account above it to move under.", row.id) })));
                    }
                }
            }
            if print {
                let table: Vec<Vec<String>> = order.iter().map(|&(depth, at)| {
                    let r = &rows_ok[at];
                    vec![format!("{}{}", "    ".repeat(depth), r.id), r.name.clone(), crate::html_notes::plain(&r.description)]
                }).collect();
                let html = crate::compat_dictionary::print_html("Cost Accounts", &["Cost Account ID", "Cost Account Name", "Description"], &table);
                let result = crate::compat_dictionary::write_print(&self.workspace_path, "cost-accounts", &html);
                self.report(result);
            }
        }
        if back {
            m.remove = None;
        }
        if open_workspace {
            self.open_global_dictionary(crate::global_dictionary_window::Kind::CostAccounts);
        }
        if let Some(c) = command {
            match self.apply_with_workspace_accounts(c) {
                Ok(()) => {
                    m.remove = None;
                    self.dialog_error = None;
                    self.report(Ok(
                        "Account changed. Commit saves it; Undo and Redo are available.".into(),
));
                }
                Err(e) => return (false, Some(Err(e))),
            }
        }
        if m.remove.is_some() {
            // The removal page keeps the standard Close at its foot.
            crate::kit::rule(ui);
            close |= crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
        }
        (close && m.request_close(), outcome)
    }
}

#[cfg(test)]
mod merge_tests {
    use super::*;

    fn account(id: &str, parent: Option<&str>) -> CostAccount {
        CostAccount { kind: AccountKind::Local, id: id.into(), name: format!("{id} name"), description: String::new(), parent_id: parent.map(str::to_owned) }
    }

    #[test]
    fn project_lists_workspace_accounts_first_and_hides_a_retained_copy() {
        let workspace = vec![account("W1", None), account("SAME", None)];
        let own = vec![account("OWN", None), account("same", None)];
        let rows = merged_rows(&workspace, &own);
        let ids: Vec<(&str, Origin)> = rows.iter().map(|(o, a)| (a.id.as_str(), *o)).collect();
        assert_eq!(ids, [("W1", Origin::Workspace), ("SAME", Origin::Workspace), ("OWN", Origin::Project)]);
    }

    #[test]
    fn saving_under_a_workspace_parent_first_copies_the_workspace_chain() {
        let doc = sam_commands::new_document("D", "D", "2145-04-01 08:00").unwrap();
        let workspace = vec![account("A", None), account("B", Some("A"))];
        let command = Command::SaveCostAccount { account: account("NEW", Some("B")), replace: false };
        let first = prerequisites(&doc, &workspace, &command).unwrap();
        let ids: Vec<&str> = first
.iter()
.filter_map(|c| match c {
                Command::SaveCostAccount { account, replace: false } => Some(account.id.as_str()),
                _ => None,
            })
.collect();
        assert_eq!(ids, ["A", "B"]);
        assert!(prerequisites(&doc, &workspace, &Command::SaveCostAccount { account: account("TOP", None), replace: false }).unwrap().is_empty());
    }
}
