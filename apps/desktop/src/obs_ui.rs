//! Enterprise > OBS (STRUCTURE-004, "Organizational Breakdown Structure"): The standard window with the Display: Current
//! EPS/Projects menu, the tree of elements, Add, Del. / Merge, Cut, Copy, Paste and the four arrows, and the selected
//! element's General tab. The EPS responsible
//! managers sit below the tree. Standalone saves to the workspace; a shared server's OBS is changed by an
//! administrator. Projects, WBS elements, issues and thresholds choose a manager in Project Details >
//! Responsible Managers.
use crate::lang::{told, tr, trs};
use crate::app::App;
use eframe::egui;
use sam_domain::obs::{Change, Directory, Node};
use std::collections::BTreeMap;

/// An element and every descendant, the element first (the standard Cut and Copy of an OBS element take its children along).
pub(crate) fn subtree(nodes: &BTreeMap<String, Node>, top: &str) -> Vec<(String, Node)> {
    let mut out = Vec::new();
    let mut queue = vec![top.to_string()];
    while let Some(id) = queue.pop() {
        if let Some(node) = nodes.get(&id) {
            out.push((id.clone(), node.clone()));
            let mut children: Vec<&String> = nodes.iter().filter(|(_, n)| n.parent.as_deref() == Some(id.as_str())).map(|(k, _)| k).collect();
            children.reverse();
            queue.extend(children.into_iter().cloned());
        }
    }
    out
}

/// Paste a kept subtree under `parent`: the top element takes `new_id`, its descendants keep their IDs (a taken ID
/// gets "-C" added until it is free) and their parents follow the renames. Returns the IDs added.
pub(crate) fn paste_subtree(nodes: &mut BTreeMap<String, Node>, kept: &[(String, Node)], new_id: &str, parent: Option<String>) -> Vec<String> {
    let mut renamed: BTreeMap<String, String> = BTreeMap::new();
    let mut added = Vec::new();
    for (index, (old, node)) in kept.iter().enumerate() {
        let mut id = if index == 0 { new_id.to_string() } else { old.clone() };
        while index > 0 && nodes.contains_key(&id) {
            id.push_str("-C");
        }
        let mut node = node.clone();
        node.parent = if index == 0 { parent.clone() } else { node.parent.as_ref().map(|p| renamed.get(p).cloned().unwrap_or_else(|| p.clone())) };
        renamed.insert(old.clone(), id.clone());
        nodes.insert(id.clone(), node);
        added.push(id);
    }
    added
}

#[cfg(test)]
mod subtree_tests {
    use super::*;
    fn node(parent: Option<&str>) -> Node { Node { name: "n".into(), parent: parent.map(String::from), ..Default::default() } }
    #[test]
    fn cut_takes_the_children_and_paste_moves_them_under_the_new_parent() {
        let mut nodes: BTreeMap<String, Node> = [("A", None), ("B", Some("A")), ("C", Some("B")), ("D", None)].into_iter().map(|(k, p)| (k.to_string(), node(p))).collect();
        let kept = subtree(&nodes, "B");
        assert_eq!(kept.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["B", "C"]);
        for (k, _) in &kept { nodes.remove(k); }
        let added = paste_subtree(&mut nodes, &kept, "B2", Some("D".into()));
        assert_eq!(added, ["B2", "C"]);
        assert_eq!(nodes["B2"].parent.as_deref(), Some("D"));
        assert_eq!(nodes["C"].parent.as_deref(), Some("B2"));
    }
    #[test]
    fn a_taken_descendant_id_gets_a_suffix() {
        let mut nodes: BTreeMap<String, Node> = [("A", None), ("C", Some("A"))].into_iter().map(|(k, p)| (k.to_string(), node(p))).collect();
        let kept = vec![("B".to_string(), node(None)), ("C".to_string(), node(Some("B")))];
        let added = paste_subtree(&mut nodes, &kept, "B", None);
        assert_eq!(added, ["B", "C-C"]);
        assert_eq!(nodes["C-C"].parent.as_deref(), Some("B"));
    }
}

/// A client for the open shared project's server.
fn client(app: &App) -> Result<sam_lan_client::Client, String> {
    let origin = app.server_origin().unwrap_or_default();
    if origin.is_empty() {
        return Err("No shared server is open".into());
    }
    sam_lan_client::Client::from_env(&origin).map_err(|e| e.to_string())
}

/// The OBS of the open workspace or shared server.
pub(crate) fn load(app: &App) -> Result<Directory, String> {
    if app.server_origin().is_some() {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let read = ui_blocking!(client(app)?.obs().map_err(|e| e.to_string()));
            seen(app, read.as_ref().ok());
            return read;
        }
        // The browser asks the server as a job. Many windows read the OBS every frame, so the answer is kept until
        // Reload or Save (or another server) replaces it; while the server has not answered this is "Working...".
        #[cfg(target_arch = "wasm32")]
        {
            let origin = app.server_origin().unwrap_or_default();
            if let Some(kept) = OBS_KEPT.with(|k| k.borrow().as_ref().filter(|(o, _)| *o == origin).map(|(_, d)| d.clone())) {
                return Ok(kept);
            }
            let c = client(app)?;
            let directory = crate::dialogs::browser_call::call("obs-load", || async move {
                c.obs().await.map_err(|e| e.to_string())
            })?;
            OBS_KEPT.with(|k| *k.borrow_mut() = Some((origin, directory.clone())));
            return Ok(directory);
        }
    }
    app.store.as_ref().ok_or("No workspace is open")?.obs()
}

/// The OBS for a name that is drawn on every frame. A shared server is asked once, and again after five minutes or a change made
/// here, never on each frame (up to 0.5.4 the Activity's General tab did that as soon as its WBS element had a manager).
pub(crate) fn known(app: &App) -> Option<Directory> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(origin) = app.server_origin() {
        let kept = OBS_SEEN.with(|k| k.borrow().as_ref().filter(|(o, at, _)| *o == origin && at.elapsed().as_secs() < 300).map(|(_, _, d)| d.clone()));
        if let Some(directory) = kept {
            return directory;
        }
        let read = load(app).ok();
        seen(app, read.as_ref());
        return read;
    }
    load(app).ok()
}

/// Keeps what the server last answered for `known`; None is an answer too (no right to read it, no connection).
#[cfg(not(target_arch = "wasm32"))]
fn seen(app: &App, directory: Option<&Directory>) {
    if let Some(origin) = app.server_origin() {
        OBS_SEEN.with(|k| *k.borrow_mut() = Some((origin, std::time::Instant::now(), directory.cloned())));
    }
}

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    /// The shared server's OBS as last read: server address, when, directory.
    static OBS_SEEN: std::cell::RefCell<Option<(String, std::time::Instant, Option<Directory>)>> = const { std::cell::RefCell::new(None) };
}

/// Browser only: drop the OBS answer kept from the server, so the next `load` asks again (the desktop always asks).
pub(crate) fn forget_kept() {
    #[cfg(target_arch = "wasm32")]
    OBS_KEPT.with(|k| *k.borrow_mut() = None);
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    /// The shared server's OBS the browser last read (server address, directory).
    static OBS_KEPT: std::cell::RefCell<Option<(String, Directory)>> = const { std::cell::RefCell::new(None) };
}

/// EPS nodes the managers apply to: (key, label).
fn eps_nodes(app: &App) -> Vec<(String, String)> {
    eps_nodes_checked(app).unwrap_or_default()
}

/// `eps_nodes` that says why it has none (the browser asks the server as a job: "Working..." until it answers).
fn eps_nodes_checked(app: &App) -> Result<Vec<(String, String)>, String> {
    if app.server_origin().is_some() {
        #[cfg(not(target_arch = "wasm32"))]
        let catalog = client(app)
.and_then(|c| ui_blocking!([sam_commands::lan::ProjectCatalog] c.project_catalog().map_err(|e| e.to_string())));
        #[cfg(target_arch = "wasm32")]
        let catalog = client(app).and_then(|c| {
            crate::dialogs::browser_call::call("obs-eps", || async move { c.project_catalog().await.map_err(|e| e.to_string()) })
        });
        return catalog.map(|cat| {
            cat.eps_nodes
.into_iter()
.map(|n| (format!("{}/{}", n.id.source_namespace, n.id.source_id), n.name))
.collect()
        });
    }
    Ok(app.store
.as_ref()
.and_then(|s| s.eps_directory().ok())
.map(|d| d.nodes.into_iter().map(|(id, n)| (id, n.name)).collect())
.unwrap_or_default())
}

#[derive(Debug, Default)]
pub(crate) struct Obs {
    saved: Directory,
    draft: Directory,
    selected: Option<String>,
    removed: Vec<String>,
    /// The standard HTML editor on the selected element's notes (Modify), while open.
    modify: Option<crate::html_notes::Editor>,
    collapsed: std::collections::BTreeSet<String>,
    error: Option<String>,
    note: Option<String>,
    loaded: bool,
    /// Browser only: the EPS list has arrived; a Reload or Save is waiting on the server.
    #[cfg(target_arch = "wasm32")]
    eps_ready: bool,
    #[cfg(target_arch = "wasm32")]
    reloading: bool,
    #[cfg(target_arch = "wasm32")]
    saving: bool,
    eps: Vec<(String, String)>,
    /// The standard open Information box (its filter notice before the first Add, or the refusal to delete the last row).
    notice: Option<Notice>,
    /// changes the filter to all OBS elements only on the first Add; later Adds show no box.
    filter_notice_done: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Notice {
    /// The standard filter notice before the first Add, Del. / Merge, Cut or Copy; OK changes the filter and goes on with it.
    Filter(Pending),
    LastRow,
}

/// The button whose press waits on the standard filter notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    Add,
    Delete,
    Cut,
    Copy,
}

impl Pending {
    /// wording is the standard, the other three follow it with their own verb until a capture reads them).
    fn message(self) -> &'static str {
        match self {
            Pending::Add => "In order to add an OBS element, the filter will be changed to display all OBS elements.",
            Pending::Delete => "In order to delete an OBS element, the filter will be changed to display all OBS elements.",
            Pending::Cut => "In order to cut an OBS element, the filter will be changed to display all OBS elements.",
            Pending::Copy => "In order to copy an OBS element, the filter will be changed to display all OBS elements.",
        }
    }
}

impl Obs {
    fn reload(&mut self, app: &App) {
        // The browser asks the server as jobs, one after the other, and comes back each frame until both have answered.
        #[cfg(target_arch = "wasm32")]
        {
            if !self.eps_ready {
                match eps_nodes_checked(app) {
                    Err(e) if crate::dialogs::browser_call::is_busy(&e) => return,
                    answer => {
                        self.eps = answer.unwrap_or_default();
                        self.eps_ready = true;
                    }
                }
            }
            let answer = load(app);
            if matches!(&answer, Err(e) if crate::dialogs::browser_call::is_busy(e)) {
                return;
            }
            self.loaded = true;
            self.eps_ready = false;
            self.reloading = false;
            match answer {
                Ok(d) => {
                    self.saved = d.clone();
                    self.draft = d;
                    self.removed.clear();
                    self.error = None;
                }
                Err(e) => self.error = Some(e),
            }
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
        self.loaded = true;
        self.eps = eps_nodes(app);
        match load(app) {
            Ok(d) => {
                self.saved = d.clone();
                self.draft = d;
                self.removed.clear();
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
        }
    }

    fn change(&self) -> Change {
        let upsert: BTreeMap<String, Node> = self
.draft
.nodes
.iter()
.filter(|(id, n)| self.saved.nodes.get(*id) != Some(*n))
.map(|(id, n)| (id.clone(), n.clone()))
.collect();
        let mut eps_managers = BTreeMap::new();
        for (k, v) in &self.draft.eps_managers {
            if self.saved.eps_managers.get(k) != Some(v) {
                eps_managers.insert(k.clone(), Some(v.clone()));
            }
        }
        for k in self.saved.eps_managers.keys() {
            if !self.draft.eps_managers.contains_key(k) {
                eps_managers.insert(k.clone(), None);
            }
        }
        Change { expected_revision: self.saved.revision, upsert, remove: self.removed.clone(), eps_managers }
    }

    fn save(&mut self, app: &mut App) {
        let change = self.change();
        let result = if app.server_origin().is_some() {
            #[cfg(not(target_arch = "wasm32"))]
            {
                client(app).and_then(|c| ui_blocking!(c.commit_obs(&change).map_err(|e| e.to_string())))
            }
            #[cfg(target_arch = "wasm32")]
            {
                client(app).and_then(|c| {
                    let change = change.clone();
                    crate::dialogs::browser_call::call("obs-commit", || async move { c.commit_obs(&change).await.map_err(|e| e.to_string()) })
                })
            }
        } else {
            match app.store.as_mut() {
                Some(s) => s.apply_obs(&change),
                None => Err("No workspace is open".into()),
            }
        };
        #[cfg(target_arch = "wasm32")]
        {
            if matches!(&result, Err(e) if crate::dialogs::browser_call::is_busy(e)) {
                self.saving = true;
                return;
            }
            self.saving = false;
            // The saved directory is the server's answer: keep it for the windows that read the OBS.
            if let Ok(d) = &result {
                let origin = app.server_origin().unwrap_or_default();
                OBS_KEPT.with(|k| *k.borrow_mut() = Some((origin, d.clone())));
            }
        }
        match result {
            Ok(d) => {
                self.saved = d.clone();
                self.draft = d;
                self.removed.clear();
                self.error = None;
                self.note = Some("Saved.".into());
                #[cfg(not(target_arch = "wasm32"))]
                seen(app, Some(&self.saved));
            }
            Err(e) => self.error = Some(e),
        }
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, _ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        #[cfg(target_arch = "wasm32")]
        {
            crate::dialogs::browser_call::set_ctx(ui.ctx());
            if !self.loaded && !self.eps_ready && !self.reloading {
                // Opening reads the server, not an answer kept from earlier.
                OBS_KEPT.with(|k| *k.borrow_mut() = None);
                self.reloading = true;
            }
            if self.saving {
                self.save(app);
            }
            if self.reloading {
                self.reload(app);
            }
        }
        if !self.loaded {
            self.reload(app);
        }
        crate::theme::heading(ui, "Organizational Breakdown Structure");
        let mut close = false;
        // The standard "Display: Current EPS/Projects" menu above the tree.
        let act = crate::compat_dictionary::display_menu(ui, "obs", "Display: Current EPS/Projects", &crate::compat_dictionary::tree_items("OBS Details"));
        let print = act == Some(crate::compat_dictionary::DisplayAct::Print);
        let mut print_note: Option<String> = None;
        match act {
            Some(crate::compat_dictionary::DisplayAct::ExpandAll) => self.collapsed.clear(),
            Some(crate::compat_dictionary::DisplayAct::CollapseAll) => {
                self.collapsed = self.draft.nodes.values().filter_map(|n| n.parent.clone()).collect();
            }
            _ => {}
        }
        let tree = self.draft.tree();
        let hidden = |id: &str, draft: &Directory, collapsed: &std::collections::BTreeSet<String>| {
            let mut at = draft.nodes.get(id).and_then(|n| n.parent.clone());
            while let Some(p) = at {
                if collapsed.contains(&p) {
                    return true;
                }
                at = draft.nodes.get(&p).and_then(|n| n.parent.clone());
            }
            false
        };
        let selected_ok = self.selected.as_ref().is_some_and(|id| self.draft.nodes.contains_key(id));
        if !selected_ok {
            // The standard behaviour selects the first element when the window opens.
            self.selected = tree.first().map(|(_, id)| id.clone());
        }
        let on = self.selected.is_some();
        let (mut add, mut delete, mut cut, mut copy, mut paste) = (false, false, false, false, false);
        let (mut left, mut right, mut up, mut down) = (false, false, false, false);
        crate::kit::beside(ui, |ui| {
            ui.vertical(|ui| {
                let frame = crate::layout::group_frame(ui).show(ui, |ui| {
                    ui.set_width(380.);
                    crate::list_dialog::head_row(ui, &[("OBS Name", 360.)]);
                    egui::ScrollArea::vertical().id_salt("obs-tree").max_height(260.).show(ui, |ui| {
                        let _rows = crate::kit::ListRows::begin(ui);
                        if tree.is_empty() {
                            crate::list_dialog::empty_note(ui, "No OBS elements yet. Add one to start the structure.");
                        }
                        for (depth, id) in &tree {
                            if hidden(id, &self.draft, &self.collapsed) {
                                continue;
                            }
                            let name = self.draft.nodes.get(id).map(|n| n.name.clone()).unwrap_or_default();
                            let is_on = self.selected.as_deref() == Some(id.as_str());
                            let has_kids = self.draft.nodes.values().any(|n| n.parent.as_deref() == Some(id.as_str()));
                            let row = crate::file_grid::columns_row(ui, is_on, &format!("{name}  ({id})"), |ui| {
                                ui.add_space(*depth as f32 * 14.);
                                if has_kids {
                                    let shut = self.collapsed.contains(id);
                                    if crate::theme::tree_toggle(ui, shut).accessible_name(format!("{} {id}", if shut { "Expand" } else { "Collapse" })).clicked() {
                                        if shut {
                                            self.collapsed.remove(id);
                                        } else {
                                            self.collapsed.insert(id.clone());
                                        }
                                    }
                                }
                                crate::list_dialog::clipped(ui, name.as_str(), (350. - *depth as f32 * 14.).max(80.));
                            });
                            let row = row.on_hover_text(trs(format!("Internal ID: {id}")));
                            if row.clicked() {
                                self.selected = Some(id.clone());
                                self.modify = None;
                            }
                        }
                    });
                });
                crate::compat_dictionary::mark_grid(ui, frame.response.rect, "OBS");
                // The selected element's General tab: the OBS Name, then its notes
                // (HTML as expected) with Modify, Print and Copy under them; Modify opens the standard HTML editor
                // (screenblk). The controls are there with nothing selected too, greyed, as in the standard behaviour. An element moves in the
                // tree with the arrows beside the list.
                if crate::compat_dictionary::details_shown(ui.ctx(), "obs") {
                    crate::list_dialog::tabs(ui, &mut 0, &["General"]);
                    let id = self.selected.clone();
                    let note = id.as_ref().and_then(|id| self.draft.nodes.get(id)).map(|n| n.description.clone()).unwrap_or_default();
                    crate::kit::row(ui, |ui| {
                        let l = ui.label(tr("OBS Name"));
                        match id.as_ref().and_then(|id| self.draft.nodes.get_mut(id)) {
                            Some(n) => {
                                ui.add(egui::TextEdit::singleline(&mut n.name).desired_width(crate::kit::within(ui, crate::layout::W_LONG))).labelled_by(l.id);
                            }
                            None => {
                                ui.add_enabled(false, egui::TextEdit::singleline(&mut String::new()).desired_width(crate::kit::within(ui, crate::layout::W_LONG))).labelled_by(l.id);
                            }
                        }
                    });
                    crate::list_dialog::caption(ui, "Description");
                    crate::html_notes::show_note(ui, "obs", &note, egui::vec2(394., 64.));
                    match crate::html_notes::buttons(ui, id.is_some() && self.modify.is_none(), !note.trim().is_empty()) {
                        Some(crate::html_notes::Act::Modify) => self.modify = Some(crate::html_notes::editor_titled(&note, "")),
                        Some(crate::html_notes::Act::Print) => print_note = Some(note.clone()),
                        Some(crate::html_notes::Act::Copy) => crate::html_notes::copy(ui.ctx(), &note),
                        None => {}
                    }
                    if let (Some(id), Some(editor)) = (id.as_ref(), self.modify.as_mut()) {
                        match crate::html_notes::show_editor(ui.ctx(), "obs", editor) {
                            Some(crate::html_notes::Done::Keep(html)) => {
                                if let Some(n) = self.draft.nodes.get_mut(id) {
                                    n.description = html;
                                }
                                self.modify = None;
                            }
                            Some(crate::html_notes::Done::Cancel) => self.modify = None,
                            None => {}
                        }
                    }
                }
            });
            // The standard buttons: Add, Del. / Merge, Cut, Copy, Paste, then the four arrows.
            ui.vertical(|ui| {
                let size = egui::vec2(108., 25.);
                // The same column of every list window: Close, the row commands, the moves, Help.
                close = crate::dialogs::side_button(ui, true, crate::kit::cmd("Close").min_size(size)).clicked();
                add = crate::dialogs::side_button(ui, true, crate::kit::cmd("Add").min_size(size)).clicked();
                delete = crate::dialogs::side_button(ui, on, crate::kit::cmd("Del. / Merge").min_size(size)).clicked();
                let kept = crate::dictionary_clipboard::kept::<Vec<(String, Node)>>(ui.ctx(), "obs");
                match crate::dictionary_clipboard::buttons_cut(ui, on, false, kept.is_some()) {
                    Some(crate::dictionary_clipboard::Act::Cut) => cut = true,
                    Some(crate::dictionary_clipboard::Act::Copy) => copy = true,
                    Some(crate::dictionary_clipboard::Act::Paste) => paste = true,
                    None => {}
                }
                ui.add_space(crate::layout::SP_SM);
                // An arrow works only where it can: out needs a parent, in and up need an element above, down one below.
                let (can_left, can_up, can_down) = match self.selected.as_ref().and_then(|id| self.draft.nodes.get(id).map(|n| (id, n.parent.clone()))) {
                    Some((id, parent)) => {
                        let sibs = siblings_of(&self.draft, parent.as_deref());
                        let at = sibs.iter().position(|s| s == id);
                        (parent.is_some(), at.is_some_and(|a| a > 0), at.is_some_and(|a| a + 1 < sibs.len()))
                    }
                    None => (false, false, false),
                };
                let can = crate::compat_dictionary::TreeArrows { left: can_left, right: can_up, up: can_up, down: can_down };
                let pressed = crate::compat_dictionary::arrow_pad(ui, can);
                (left, up, down, right) = (pressed.left, pressed.up, pressed.down, pressed.right);
                // it at the window's top right).
                ui.add_space(crate::layout::SP_SM);
                crate::dialog_help::column_button(ui, "dlg-dictionaries", size);
            });
        });
        crate::dialog_help::topic_text(ui, "dlg-dictionaries");
        // What the buttons do to the draft; Save writes it (Review Changes stays SAM's own save step).
        // changes the filter to every OBS element before the first Add, Del. / Merge, Cut or Copy, after its
        // Information box (OK goes on with the press, Cancel drops it); later presses show no box.
        if !self.filter_notice_done {
            if self.notice.is_none()
                && let Some(p) = [(add, Pending::Add), (delete, Pending::Delete), (cut, Pending::Cut), (copy, Pending::Copy)].into_iter().find(|(on, _)| *on).map(|(_, p)| p)
            {
                self.notice = Some(Notice::Filter(p));
            }
            (add, delete, cut, copy) = (false, false, false, false);
        }
        match self.notice {
            Some(Notice::Filter(p)) => match crate::compat_dictionary::message_box(ui.ctx(), "obs", "Information", p.message(), &[crate::compat_dictionary::Answer::Ok, crate::compat_dictionary::Answer::Cancel]) {
                Some(crate::compat_dictionary::Answer::Ok) => {
                    self.notice = None;
                    self.filter_notice_done = true;
                    match p {
                        Pending::Add => add = true,
                        Pending::Delete => delete = true,
                        Pending::Cut => cut = true,
                        Pending::Copy => copy = true,
                    }
                }
                Some(_) => self.notice = None,
                None => {}
            },
            Some(Notice::LastRow) => match crate::compat_dictionary::message_box(ui.ctx(), "obs", "SAM Scheduler", "Cannot delete this row.  There must always be at least one OBS row.", &[crate::compat_dictionary::Answer::Ok, crate::compat_dictionary::Answer::Cancel]) {
                Some(_) => self.notice = None,
                None => {}
            },
            None => {}
        }
        if delete && self.draft.nodes.len() <= 1 {
            self.notice = Some(Notice::LastRow);
            delete = false;
        }
        if add {
            let id = new_obs_id(&self.draft);
            let node = Node { name: "New OBS".into(), parent: self.selected.clone(), seq: next_seq(&self.draft, self.selected.as_deref()), ..Default::default() };
            self.draft.nodes.insert(id.clone(), node);
            self.selected = Some(id);
        }
        if let Some(id) = self.selected.clone() {
            if copy || cut {
                crate::dictionary_clipboard::keep(ui.ctx(), "obs", subtree(&self.draft.nodes, &id));
            }
            if delete || cut {
                self.remove_branch(&id);
                self.selected = None;
            }
        }
        if paste && let Some(kept) = crate::dictionary_clipboard::kept::<Vec<(String, Node)>>(ui.ctx(), "obs") {
            // Under the selected element when there is one, else at the top (pastes under the selection).
            self.paste_branch(&kept);
        }
        if let Some(id) = self.selected.clone() {
            if left {
                let parent = self.draft.nodes.get(&id).and_then(|n| n.parent.clone());
                match parent {
                    None => self.error = Some(format!("OBS element {id} is already at the top level.")),
                    Some(p) => {
                        let grand = self.draft.nodes.get(&p).and_then(|n| n.parent.clone());
                        let seq = next_seq(&self.draft, grand.as_deref());
                        if let Some(n) = self.draft.nodes.get_mut(&id) {
                            n.parent = grand;
                            n.seq = seq;
                        }
                    }
                }
            } else if right {
                let parent = self.draft.nodes.get(&id).and_then(|n| n.parent.clone());
                let siblings = siblings_of(&self.draft, parent.as_deref());
                match siblings.iter().position(|s| *s == id).and_then(|at| at.checked_sub(1)) {
                    None => self.error = Some(format!("OBS element {id} has no element above it to move under.")),
                    Some(at) => {
                        let above = siblings[at].clone();
                        let seq = next_seq(&self.draft, Some(&above));
                        if let Some(n) = self.draft.nodes.get_mut(&id) {
                            n.parent = Some(above);
                            n.seq = seq;
                        }
                    }
                }
            } else if up || down {
                let parent = self.draft.nodes.get(&id).and_then(|n| n.parent.clone());
                let mut order = siblings_of(&self.draft, parent.as_deref());
                if let Some(at) = order.iter().position(|s| *s == id) {
                    let to = if up { at.checked_sub(1) } else { (at + 1 < order.len()).then_some(at + 1) };
                    if let Some(to) = to {
                        order.swap(at, to);
                        for (n, sibling) in order.iter().enumerate() {
                            if let Some(node) = self.draft.nodes.get_mut(sibling) {
                                node.seq = n as i32;
                            }
                        }
                    }
                }
            }
        }
        if print {
            let rows: Vec<Vec<String>> = self.draft.tree().into_iter().map(|(depth, id)| {
                let n = &self.draft.nodes[&id];
                vec![format!("{}{}", "    ".repeat(depth), n.name), id.clone(), crate::html_notes::plain(&n.description)]
            }).collect();
            let html = crate::compat_dictionary::print_html("Organizational Breakdown Structure", &["OBS Name", "OBS ID", "Description"], &rows);
            self.note = None;
            match crate::compat_dictionary::write_print(&app.workspace_path, "obs", &html) {
                Ok(message) => self.note = Some(message),
                Err(e) => self.error = Some(e),
            }
        }
        if let Some(note) = print_note {
            self.note = None;
            match crate::html_notes::print(&app.workspace_path, "obs-notes", "OBS", &note) {
                Ok(message) => self.note = Some(message),
                Err(e) => self.error = Some(e),
            }
        }
        crate::kit::rule(ui);
        ui.collapsing(tr("EPS responsible managers"), |ui| {
            if self.eps.is_empty() {
                ui.label(tr("No project groups have been added yet."));
            }
            let tree = self.draft.tree();
            for (key, name) in self.eps.clone() {
                crate::kit::row(ui, |ui| {
                    ui.label(format!("{name} ({key})"));
                    let current = self.draft.eps_managers.get(&key).cloned();
                    let mut choice = current.clone();
                    egui::ComboBox::from_id_salt(("obs-eps", &key))
.selected_text(current.as_deref().map(|o| self.draft.path(o)).unwrap_or_else(|| "(none)".into()))
.show_ui(ui, |ui| {
                            ui.selectable_value(&mut choice, None, tr("(none)"));
                            for (depth, id) in &tree {
                                let label = format!("{}{}", "  ".repeat(*depth), self.draft.nodes[id].name);
                                ui.selectable_value(&mut choice, Some(id.clone()), told(label));
                            }
                        }).response.accessible_name(tr("EPS manager"));
                    if choice != current {
                        match choice {
                            Some(c) => {
                                self.draft.eps_managers.insert(key.clone(), c);
                            }
                            None => {
                                self.draft.eps_managers.remove(&key);
                            }
                        }
                    }
                });
            }
        });
        crate::kit::rule(ui);
        if let Some(e) = &self.error {
            ui.colored_label(crate::theme::CRITICAL, told(e));
        } else if let Some(n) = &self.note {
            ui.label(n);
        }
        crate::kit::row(ui, |ui| {
            let dirty = self.draft != self.saved || !self.removed.is_empty();
            if ui.add_enabled(dirty, crate::kit::cmd("Save")).clicked() {
                self.save(app);
            }
            if ui.add(crate::kit::cmd("Reload")).clicked() {
                // The browser reads the server again, not the answer it kept.
                #[cfg(target_arch = "wasm32")]
                {
                    OBS_KEPT.with(|k| *k.borrow_mut() = None);
                    self.reloading = true;
                }
                self.reload(app);
            }
            #[cfg(target_arch = "wasm32")]
            if self.saving || self.reloading {
                ui.label(crate::dialogs::browser_call::BUSY);
            }
        });
        (close, None)
    }

    /// Remove `id` and everything under it from the draft; saved ones are listed for the save.
    fn remove_branch(&mut self, id: &str) {
        for (k, _) in subtree(&self.draft.nodes, id) {
            self.draft.nodes.remove(&k);
            if self.saved.nodes.contains_key(&k) && !self.removed.contains(&k) {
                self.removed.push(k);
            }
        }
    }

    /// A copied or cut branch under the selected element (or at the top); its top element takes a new ID.
    fn paste_branch(&mut self, kept: &[(String, Node)]) {
        let id = new_obs_id(&self.draft);
        let seq = next_seq(&self.draft, self.selected.as_deref());
        let added = paste_subtree(&mut self.draft.nodes, kept, &id, self.selected.clone());
        // An ID cut earlier and pasted back is an upsert, not a removal.
        self.removed.retain(|r| !added.contains(r));
        if let Some(n) = self.draft.nodes.get_mut(&id) {
            n.seq = seq;
        }
        self.selected = Some(id);
    }
}

/// The first free ID of a new element: OBS1, OBS2...
fn new_obs_id(draft: &Directory) -> String {
    (1..).map(|n| format!("OBS{n}")).find(|id| !draft.nodes.contains_key(id)).unwrap_or_default()
}

/// The elements under `parent` (None: the top level), in sibling order.
fn siblings_of(draft: &Directory, parent: Option<&str>) -> Vec<String> {
    draft.tree().into_iter().filter(|(_, id)| draft.nodes.get(id).is_some_and(|n| n.parent.as_deref() == parent)).map(|(_, id)| id).collect()
}

/// The sequence after the last of `parent`'s children.
fn next_seq(draft: &Directory, parent: Option<&str>) -> i32 {
    draft.nodes.values().filter(|n| n.parent.as_deref() == parent).map(|n| n.seq + 1).max().unwrap_or(0)
}
