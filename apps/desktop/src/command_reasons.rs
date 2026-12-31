//! Round 14 (deadcmd): one rule for every menu, toolbar and key command. A command is either enabled and visibly does
//! what it says in the current window, or it is disabled and its tooltip gives a plain reason. `command_hold` is the
//! gate's own list of window and state conditions (it feeds `command_available`), `disabled_why` turns any refusal
//! into words, and `run` reports the same words as a calm status line instead of a generic failure.
use crate::lang::{tr, trs};
use crate::app::{App, View};
use crate::menus::{Cmd, When};
use eframe::egui;

/// The command-state check lists the old behaviour too (the gate without its holds): set while it measures "before".

/// The reason a command that acts on a project gives while none is open.
pub(crate) const NEEDS_PROJECT: &str = "Open a project first.";

/// The commands that act on the open project and so need one open in the browser (company projects are the only projects there).
pub(crate) const fn needs_project_in_browser(cmd: Cmd) -> bool {
    matches!(
        cmd,
        Cmd::ActivityCodes
            | Cmd::AssignmentCodes
            | Cmd::ProjectCodes
            | Cmd::ResourceCodes
            | Cmd::RoleCodes
            | Cmd::Calendars
            | Cmd::ResourceCurves
            | Cmd::ResourceShifts
            | Cmd::Reports
            | Cmd::Tracking
            | Cmd::GlobalChange
            | Cmd::GlobalChangeFile
            | Cmd::GlobalNames
            | Cmd::ProjectExpenses
            | Cmd::Replace
            | Cmd::ResourcesByRole
            | Cmd::SpellCheck
            | Cmd::TopDown
            | Cmd::Layouts
            | Cmd::SaveLayout
            | Cmd::SaveLayoutAs
)
}

/// The true reason a command still cannot act on a company project, or None when it can. These write something that is
/// kept inside the project's own saved state, and the company's server has no change route for it.
pub(crate) const fn company_reason(cmd: Cmd) -> Option<&'static str> {
    match cmd {
        Cmd::PasteProject => Some("Paste Project follows Cut or Copy Project in the Projects window of a local workspace. Add a project to the company with File > Import or File > New."),
        Cmd::PerformanceInputs => Some("Performance inputs are kept inside the project, and the company's server does not take that change yet. Earned Cost still reads them."),
        Cmd::BatchReports => Some("A report batch is kept inside the project, and the company's server does not take that change yet. Reports can still be run and exported."),
        _ => None,
    }
}

/// Why a command is off in the browser, or None when it works there (SAM in the browser). In the browser every project
/// is a shared one on the company's server, the files a person brings in are uploads (files.rs), and what SAM writes
/// is a download. `signed_in` is true while the page is signed in to its server (or a shared project is open); `project_open` while any project is. A command that
/// truly needs a local workspace, a folder, a printer, another program or the computer's own files stays off, and its
/// reason says what to use instead.
pub(crate) fn browser_reason(cmd: Cmd, signed_in: bool, project_open: bool) -> Option<&'static str> {
    const LOCAL_WORKSPACE: &str = "A local workspace is a folder on one computer. In the browser the company's projects are on its SAM server: use File > Open Project...";
    match cmd {
        Cmd::Open => Some("Open a project from the server with File > Open Project..."),
        Cmd::NewWorkspace | Cmd::OpenWorkspace => Some(LOCAL_WORKSPACE),
        Cmd::BackupWorkspace | Cmd::WorkspaceAdmin => Some("A local workspace is backed up and managed on the computer that holds it. The company's server is backed up by whoever runs it."),
        // Import goes to the server: a project is not needed first, only the sign-in (the window itself checks it).
        Cmd::Import if !signed_in => Some("Sign in to the server first (File > Open Project...). Import then adds the file to the server."),
        Cmd::UndoLastImport => Some("Undo Last Import is for a local workspace. The server keeps every saved version of a shared project."),
        Cmd::ImportObsXer | Cmd::ImportObsXml => Some("Import OBS needs a review step with the server that the browser cannot take yet. Add OBS elements in Enterprise > OBS."),
        Cmd::ImportCodesXer | Cmd::ImportCodesXml | Cmd::ImportThresholdsXer | Cmd::ImportProgressSheet | Cmd::Export | Cmd::ExportProgressSheet
            if !project_open => Some(NEEDS_PROJECT),
        Cmd::ExportSource => Some("Use File > Export... to download the project in the format you need."),
        Cmd::PrintSetup => Some("Print Setup chooses a printer, and the browser prints to a PDF download instead. Use Print... for the PDF; Page Setup sets the paper and orientation."),
        Cmd::Website => Some("Publish Project Website writes a folder of web pages, which the browser cannot. Download Schedule Reports or the Submission Pack instead."),
        Cmd::OpenCompatDatabase => Some("Opening a database file is not available in the browser."),
        Cmd::BringDatabase => Some("A database is inside your network, where the browser cannot reach it. Use SAM on a computer there; the projects arrive in SAM Cloud all the same."),
        Cmd::SendProject => Some("Send Project opens this computer's mail program, which the browser cannot. Use File > Export... and attach the download to an email."),
        Cmd::WorkOffline => Some("Work Offline keeps a copy of a project on this computer's disk. The browser always works on the server."),
        Cmd::ConnectAiAgent if !signed_in => Some("Sign in to your server first with File > Open Shared Project."),
        Cmd::Exit => Some("Close this browser tab to leave SAM. File > Open Project... has Sign Out."),
        _ => None,
    }
}

impl App {
    /// A reason this command cannot act in the current window or state, or None. Used by `command_available`.
    pub(crate) fn command_hold(&self, cmd: Cmd) -> Option<String> {
        let words = |s: &str| Some(s.to_owned());
        // The browser has no local workspace and no folder of files: what truly needs them says so (browser_reason).
        // The browser try-out brings a person's own schedule in with Import (and Open, which goes to Import); no server is
        // needed for that (tryout.rs).
        #[cfg(target_arch = "wasm32")]
        if crate::tryout::active() {
            // In the try-out nothing is greyed for want of a server or a workspace: what the try-out leaves out is
            // answered by its pop-up when chosen (tryout::intercept), the rest works on the project in memory. Only
            // "open a project first" still holds.
            if let Some(why) = browser_reason(cmd, true, self.session.is_some()) && why == NEEDS_PROJECT {
                return words(why);
            }
        } else if let Some(why) = browser_reason(cmd, self.import_server().is_some(), self.session.is_some()) {
            return words(why);
        } else if let Some(why) = company_reason(cmd) {
            return words(why);
        } else if needs_project_in_browser(cmd) && self.session.is_none() && self.planner_view().is_none() {
            // (The layout commands also work on the Projects and WBS windows' own layouts.)
            return words(NEEDS_PROJECT);
        }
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
                ui.colored_label(crate::theme::COPPER_TEXT, trs(format!("Filter: {name} (showing {shown} of {total} projects)")));
                all = ui.small_button(tr("Show All Projects")).clicked();
                if shown == 0 {
                    ui.label(tr("No projects match this filter."));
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
                ui.colored_label(crate::theme::COPPER_TEXT, trs(format!(
                    "Check Schedule: {} (showing {found} of {total} activities)", crate::layouts::schedule_check_name(check))));
                off = ui.small_button(tr("Show All Activities")).clicked();
                if found == 0 {
                    ui.label(tr("No activities match this check."));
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

#[cfg(test)]
mod browser_tests {
    use super::browser_reason;
    use crate::menus::Cmd;

    #[test]
    fn what_works_in_the_browser_is_not_refused_and_what_needs_local_files_says_why() {
        // Reach the browser's upload, download and in-memory paths on a shared project.
        for cmd in [Cmd::Import, Cmd::Export, Cmd::Print, Cmd::PrintPreview, Cmd::PageSetup, Cmd::ExportProgressSheet, Cmd::ImportProgressSheet,
            Cmd::ImportCodesXer, Cmd::ImportCodesXml, Cmd::ImportThresholdsXer, Cmd::WindowAnalysisExport] {
            assert_eq!(browser_reason(cmd, true, true), None, "{cmd:?} works on a shared project in the browser");
        }
        // Without a project the ones that act on a project say so; Import only needs the sign-in.
        assert_eq!(browser_reason(Cmd::ConnectAiAgent, true, false), None);
        assert!(browser_reason(Cmd::ConnectAiAgent, false, false).is_some());
        assert!(browser_reason(Cmd::Export, true, false).is_some());
        assert!(browser_reason(Cmd::ImportThresholdsXer, true, false).is_some());
        assert!(browser_reason(Cmd::Import, false, false).is_some());
        // Truly local: off, with a reason that names what to use instead where there is one.
        for cmd in [Cmd::Open, Cmd::NewWorkspace, Cmd::OpenWorkspace, Cmd::BackupWorkspace, Cmd::WorkspaceAdmin, Cmd::UndoLastImport,
            Cmd::ImportObsXer, Cmd::ImportObsXml, Cmd::ExportSource, Cmd::PrintSetup, Cmd::Website, Cmd::OpenCompatDatabase, Cmd::BringDatabase, Cmd::SendProject,
            Cmd::WorkOffline, Cmd::Exit] {
            let why = browser_reason(cmd, true, true).unwrap_or_else(|| panic!("{cmd:?} must stay off in the browser"));
            assert!(why.len() > 20 && !why.contains("Not available in the browser."), "{cmd:?}: {why}");
        }
    }
}
