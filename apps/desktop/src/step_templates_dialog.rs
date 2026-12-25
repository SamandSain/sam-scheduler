//! Enterprise > Activity Step Templates on a shared project.
//!
//! The standard behaviour keeps one enterprise list of step templates. SAM's workspace keeps it in its global dictionaries, and the menu
//! opens the workspace window (global_dictionary_window.rs) with or without a project open. A shared project's server
//! keeps its templates with the project, so this window shows those in the same layout (`templates_pane`):
//! "Display: Activity Step Templates" over the templates grid with Close, Add, Delete, Shift up, Shift down and Help,
//! the chosen template's steps with their own Add, Delete and arrows, and the step's description with Modify, Print and
//! Copy. Rows are edited in place. Close sends the whole list as one `EditActivityDetails` edit (`SetTemplates`),
//! through the shared project's Preview; with nothing changed it just closes, as in the standard behaviour.
use crate::lang::told;
use crate::{app::App, global_dictionary_window::TemplateLists};
use eframe::egui;
use sam_commands::Command;
use sam_domain::{activity_details::Edit, global_dictionaries::GlobalTemplate};

#[derive(Debug, Default)]
pub struct State {
    /// The lists as edited, and the templates as the project held them when the window opened.
    lists: Option<(TemplateLists, Vec<GlobalTemplate>)>,
    /// Why the last Close was refused (shown under the lists).
    message: Option<String>,
}

impl App {
    pub(crate) fn step_templates_body(&mut self, ui: &mut egui::Ui, st: &mut State) -> (bool, Option<Result<String, String>>) {
        crate::theme::heading(ui, "Activity Step Templates");
        let Some(session) = self.session.as_ref() else {
            return (true, None);
        };
        if st.lists.is_none() {
            match sam_commands::step_templates::project_templates(session.document()) {
                Ok(saved) => st.lists = Some((TemplateLists::over(saved.clone()), saved)),
                Err(e) => {
                    ui.colored_label(crate::theme::CRITICAL, told(e));
                    return (crate::list_dialog::close_button(ui), None);
                }
            }
        }
        let Some((lists, saved)) = st.lists.as_mut() else {
            return (true, None);
        };
        let (mut print_page, mut print_note) = (None, None);
        let close = crate::global_dictionary_window::templates_pane(ui, lists, st.message.as_deref(), &mut print_page, &mut print_note);
        if let Some((stem, page)) = print_page {
            let result = crate::compat_dictionary::write_print(&self.workspace_path, stem, &page);
            self.report(result);
        }
        if let Some((stem, title, note)) = print_note {
            let result = crate::html_notes::print(&self.workspace_path, stem, title, &note);
            self.report(result);
        }
        if !close {
            return (false, None);
        }
        if lists.templates == *saved {
            return (true, None);
        }
        let edit = Edit::SetTemplates { templates: lists.templates.clone() };
        match self.apply(Command::EditActivityDetails { edit }) {
            Ok(()) => (true, Some(Ok("Activity Step Templates changed; Commit saves them.".into()))),
            Err(e) => {
                st.message = Some(e);
                (false, None)
            }
        }
    }
}
