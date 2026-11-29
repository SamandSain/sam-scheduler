//! Round 14 (deadcmd): one rule for every menu, toolbar and key command. A command is either enabled and visibly does
//! what it says in the current window, or it is disabled and its tooltip gives a plain reason. `command_hold` is the
//! gate's own list of window and state conditions (it feeds `command_available`), `disabled_why` turns any refusal
//! into words, and `run` reports the same words as a calm status line instead of a generic failure.
use crate::app::{App, View};
use crate::menus::{Cmd, When};
use eframe::egui;

/// The command-state check lists the old behaviour too (the gate without its holds): set while it measures "before".
#[cfg(all(test, feature = "headless-qa"))]
pub(crate) static HOLDS_OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl App {
    /// A reason this command cannot act in the current window or state, or None. Used by `command_available`.
    pub(crate) fn command_hold(&self, cmd: Cmd) -> Option<String> {
        #[cfg(all(test, feature = "headless-qa"))]
        if HOLDS_OFF.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        let words = |s: &str| Some(s.to_owned());
        match cmd {
            Cmd::ProjectsFilter(_) | Cmd::ProjectsGroup(_) | Cmd::ProjectsGroupBy(_) | Cmd::ProjectsColumns(_) if self.view != View::Projects => {
                words("This choice belongs to the Projects window. Go to the Projects window, or use Customize... on this menu for the window you are in.")
            }
            Cmd::ChartArrange(_) | Cmd::ChartAlign(_) | Cmd::ChartTemplate(_) | Cmd::ChartCustomize | Cmd::ChartFontColors
                if !self.chart_kind().is_some_and(|k| self.charts.is_on(k)) =>
            {
                words("Chart boxes only appear in the Activity Network and the chart views. Choose View > Activity Network first.")
            }
            Cmd::ScheduleView(_) if self.view != View::Activities => {
                words("Check Schedule checks pick out activities. Go to the Activities window to use them.")
            }
            Cmd::TabGroupMerge if self.frame.group_count() < 2 => words("Only one tab group is open, so there is nothing to merge."),
            Cmd::TileHorizontally | Cmd::TileVertically if self.frame.group_count() < 2 => words("Tiling needs at least two tab groups."),
            Cmd::Undo if !self.lan.active() && !self.enabled(When::CanUndo) => words("There is nothing to undo."),
            Cmd::Redo if !self.lan.active() && !self.enabled(When::CanRedo) => words("There is nothing to redo."),
            Cmd::SourceReport if self.session.is_some() && !self.lan.active() && !self.enabled(When::HasSource) => {
                words("This project was not imported from a source file, so there is no source report.")
            }
            Cmd::Commit if self.session.is_some() && !self.lan.active() && !self.dirty() => words("There are no unsaved changes to commit."),
            Cmd::CurtainsShown(_) if self.session.is_some() && self.visible_layout().gantt.curtains.is_empty() => {
                words("This layout has no curtains. Add one with View > Attachments > Curtain > Add Curtain.")
            }
            Cmd::LinkActivities | Cmd::UnlinkActivities if self.selected_activities.len() < 2 => words("Select two or more activities first."),
            Cmd::CutActivities | Cmd::CopyActivities | Cmd::PasteActivities if self.session.is_none() && self.view != View::Projects => {
                words("Open a project first.")
            }
            _ => None,
        }
    }

    pub(crate) fn when_reason(&self, when: When) -> &'static str {
        match when {
            When::Always => "This command is not available right now.",
            When::Open | When::ChartLayout | When::OpenOrProjects => "Open a project first.",
            When::CanUndo => "There is nothing to undo.",
            When::CanRedo => "There is nothing to redo.",
            When::HasSource => "This project was not imported from a source file.",
            When::Selection | When::ActivitySelection | When::RowCopy | When::RowDelete => "Select a row first.",
            When::ActivityPaste => "Copy or cut something first, then paste it here.",
            When::FindMatches => "Type something in the Find box first.",
            When::ActivityGroups => "The activities are not grouped. Group them with View > Group and Sort by > Customize.",
            When::History => "This project has no revision history to show.",
            When::MultiProject => "Open two or more projects together first.",
            When::ChartWindow => "Chart View is not available in this window.",
            When::ChartShown => "Chart boxes only appear in the Activity Network and the chart views. Choose View > Activity Network first.",
            When::ProjectsWindow => "This choice belongs to the Projects window. Go to the Projects window, or use Customize... on this menu.",
            When::WbsWindow => "This command works in the WBS window.",
            When::RecentSlot(_) => "There is no recent project in this place yet.",
            When::TabGroups => "Only one tab group is open, so there is nothing to merge.",
            When::RowRange => "Select two or more rows first.",
            When::LaunchDocument | When::LaunchPart(_) => "Select a document that has a file location first.",
            When::CriticalFewer => "Only one critical path is showing.",
            When::Never => "SAM does not use this command.",
            When::ActivitiesWindow => "Open the Activities window of a project first.",
            When::ResourcesWindow => "Open the Resources window of a project first.",
            When::CodeSlot(_) => "There is no project code of this number.",
            When::Unsaved => "There are no unsaved changes to commit.",
            When::NotResourcesWindow => "This command does not apply to the Resources window.",
            When::Collapsible => "Group the activities first, or open the Projects or WBS window.",
            When::Expandable => "Nothing is collapsed.",
            When::TabSplit => "Open a second tab in this tab group first.",
        }
    }

    /// The window header's filter line: the filter that is on, and how many of the rows it keeps. Nothing is drawn
    /// while no filter is on.
    pub(crate) fn view_choice_strip(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.view == View::Projects && self.projects_filter != 0 {
            let name = match self.projects_filter {
                1 => "Currently Open", 2 => "Checked Out", 3 => "Status: Active", 4 => "Status: Inactive",
                5 => "Status: Planned", 6 => "Status: What-if", _ => "Status: Non What-if",
            };
            let shown = self.projects.items.iter().filter(|r| !r.group).count();
            let total = self.projects_total.max(shown);
            let mut all = false;
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(crate::theme::COPPER_TEXT, format!("Filter: {name} (showing {shown} of {total} projects)"));
                all = ui.small_button("Show All Projects").clicked();
                if shown == 0 {
                    ui.label("No projects match this filter.");
                }
            });
            if all {
                self.run(Cmd::ProjectsFilter(0), ctx);
            }
        }
        if self.view == View::Activities
            && let Some(check) = self.schedule_view.active
        {
            let (found, total) = (self.schedule_view.found, self.schedule_view.total);
            let mut off = false;
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(crate::theme::COPPER_TEXT, format!(
                    "Check Schedule: {} (showing {found} of {total} activities)", crate::layouts::schedule_check_name(check)));
                off = ui.small_button("Show All Activities").clicked();
                if found == 0 {
                    ui.label("No activities match this check.");
                }
            });
            if off {
                if let Some(i) = crate::layouts::SCHEDULE_VIEW_CHECKS.iter().position(|c| *c == check) {
                    self.run(Cmd::ScheduleView(i as u8), ctx);
                }
            }
        }
    }
}
