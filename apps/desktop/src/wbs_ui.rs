//! WBS order and branch copy in the Projects/WBS window (STRUCTURE-003, part 2).
//!
//! Move Up/Down/First/Last act on the selected WBS node among its siblings; Copy remembers the
//! selected branch and Paste opens a small dialog (new WBS Code, optional name, whether the
//! branch's activities are copied too). Each action is one `Command` (`MoveWbs`,
//! `PasteWbsBranch`) sent through `App::apply`, so the Review step, Undo and the standalone
//! working copy rules are the ones the other WBS changes use. Shared (LAN) projects refuse
//! these through `command_available`, like Add WBS.
use crate::{
    app::{App, View},
    dialogs::Dialog,
};
use sam_commands::Command;
use sam_domain::wbs::{self, Move};

/// A WBS code for the pasted branch that no node uses yet ("A" becomes "A2", "A3",...).
pub fn proposed_code(nodes: &[sam_domain::schedule::Wbs], source: &str) -> String {
    (2..10_000)
.map(|n| format!("{source}{n}"))
.find(|code| wbs::copy_ids(nodes, source, code).is_ok())
.unwrap_or_else(|| format!("{source}-COPY"))
}

impl App {
    fn require_wbs_window(&self) -> Result<&sam_commands::Session, String> {
        if self.view != View::Wbs {
            return Err("Open the WBS window and select a WBS node".into());
        }
        self.session.as_ref().ok_or_else(|| "No project is open".to_string())
    }

    /// The selected node when it exists in the open project and is not the project root.
    fn selected_wbs_below_root(&self, need: &str, root: &str) -> Result<String, String> {
        let session = self.require_wbs_window()?;
        let node = session
.document()
.input
.wbs
.iter()
.find(|w| w.id == self.selected_wbs)
.ok_or_else(|| need.to_owned())?;
        if node.parent.is_none() {
            return Err(root.to_owned());
        }
        Ok(node.id.clone())
    }

    pub fn move_selected_wbs(&mut self, direction: Move) {
        let result = self.selected_wbs_below_root("Select the WBS element to move", "The project root cannot be moved; select a WBS element below it").and_then(|id| {
            self.apply(Command::MoveWbs { id, direction })
.map(|()| "WBS node moved. Undo is available.".to_string())
        });
        self.report(result);
    }

    pub fn copy_selected_wbs(&mut self) {
        let result = self.selected_wbs_below_root("Select the WBS element to copy", "The project root cannot be copied; select a WBS element below it").map(|id| {
            let project = self
.session
.as_ref()
.map(|s| s.document().input.project.id.clone())
.unwrap_or_default();
            self.wbs_clipboard = Some((project, id));
            self.wbs_cut = false;
            "WBS branch copied; select the WBS node to paste under".to_string()
        });
        self.report(result);
    }

    /// Cut the selected branch: the next Paste moves it under the selected node (WBS-3).
    pub fn cut_selected_wbs(&mut self) {
        let result = self.selected_wbs_below_root("Select the WBS element to cut", "The project root cannot be cut; select a WBS element below it").map(|id| {
            let project = self
.session
.as_ref()
.map(|s| s.document().input.project.id.clone())
.unwrap_or_default();
            self.wbs_clipboard = Some((project, id));
            self.wbs_cut = true;
            "WBS branch cut; select the WBS node to move it under and Paste".to_string()
        });
        self.report(result);
    }

    /// Paste a cut branch: one EditWbs that gives the branch root its new parent; its descendants
    /// and activities go with it. A node inside the branch cannot be the new parent.
    fn paste_cut_wbs(&mut self, source: String, parent: String) {
        let result = (|| {
            let session = self.session.as_ref().ok_or("No project is open")?;
            let doc = session.document();
            if wbs::branch_ids(&doc.input.wbs, &source)?.contains(&parent) {
                return Err("A WBS branch cannot be moved under itself or one of its own nodes".to_string());
            }
            let name = doc.wbs_names.get(&source).cloned().unwrap_or_else(|| source.clone());
            self.apply(Command::EditWbs { id: source.clone(), name, parent: Some(parent.clone()) })?;
            self.wbs_clipboard = None;
            self.wbs_cut = false;
            Ok(format!("WBS branch {source} moved under {parent}. Undo is available."))
        })();
        self.report(result);
    }

    pub fn paste_selected_wbs(&mut self) {
        let opened = self.require_wbs_window().and_then(|session| {
            let doc = session.document();
            let (project, source) = self.wbs_clipboard.clone().ok_or("Copy a WBS branch first")?;
            if project != doc.input.project.id {
                return Err("The copied WBS branch belongs to another project".to_string());
            }
            if !doc.input.wbs.iter().any(|w| w.id == source) {
                return Err("The copied WBS branch no longer exists".to_string());
            }
            let parent = if doc.input.wbs.iter().any(|w| w.id == self.selected_wbs) {
                self.selected_wbs.clone()
            } else {
                self.project_root()
            };
            Ok((source.clone(), parent, proposed_code(&doc.input.wbs, &source)))
        });
        if self.wbs_cut {
            match opened {
                Ok((source, parent, _)) => self.paste_cut_wbs(source, parent),
                Err(e) => self.report(Err(e)),
            }
            return;
        }
        match opened {
            Ok((source, parent, id)) => self.open_dialog(Dialog::WbsPaste {
                source,
                parent,
                id,
                name: String::new(),
                activities: true,
            }),
            Err(e) => self.report(Err(e)),
        }
    }
}
