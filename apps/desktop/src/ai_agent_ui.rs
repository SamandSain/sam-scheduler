//! schedular", then "do that", "make it go in 0.3.0"): how an AI tool reaches this workspace through `sam-scheduler mcp`
//! (apps/cli/src/mcp.rs), with the tool's server entry for the open workspace or shared server ready to copy.
//!
//! SAM starts nothing here: the AI tool starts the command line itself from the entry. The entry names the program by
//! its full path (it is installed beside the app on Windows and inside the app on a Mac), so it works without PATH.
//! Copy also creates the export and import folders, because the server refuses folders that do not exist. Saving
//! stays with a person: every agent save asks in the AI tool, except on the projects Admin Preferences (Agents) name.
use crate::app::App;
use crate::dialogs::Dialog;
use crate::kit::{self, Btn};
use crate::layout::{SP_SM, SP_XS};
use crate::theme;
use eframe::egui;
use std::path::{Path, PathBuf};

/// What the agent is given: the open local workspace, or the shared server the app is signed in to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Reach {
    Workspace(PathBuf),
    Server(String),
}

const INTRO: &str = "An AI tool that supports MCP (the Model Context Protocol) can plan in SAM through its command line: \
read projects and reports, preview changes, schedule, level and export. It saves a change only after you approve that \
change in the AI tool.";

#[derive(Debug)]
pub(crate) struct AiAgent {
    reach: Reach,
    /// The command-line program beside this app; None when it was not installed.
    program: Option<PathBuf>,
    out_dir: String,
    in_dir: String,
    read_only: bool,
    /// The projects agents may save without asking; None when the shared server keeps the list.
    without_asking: Option<Vec<String>>,
    status: Option<Result<String, String>>,
    pub(crate) next: Option<Dialog>,
}

/// The command-line program installed with this app, if it is there.
fn installed_program() -> Option<PathBuf> {
    let name = if cfg!(windows) { "sam-scheduler.exe" } else { "sam-scheduler" };
    let program = std::env::current_exe().ok()?.parent()?.join(name);
    program.is_file().then_some(program)
}

/// Tools > Connect an AI Agent....
pub(crate) fn open(app: &mut App) {
    let window = AiAgent::new(app);
    app.open_dialog(Dialog::AiAgent(Box::new(window)));
}

impl AiAgent {
    pub(crate) fn new(app: &App) -> Self {
        let (reach, without_asking) = if app.lan.active() {
            (Reach::Server(app.lan.target().0), None)
        } else {
            let path = app.store.as_ref().map(|s| s.path().to_path_buf()).unwrap_or_else(|| app.workspace_path.clone());
            let list = app.store.as_ref().and_then(|s| s.admin_preferences().ok()).map(|p| p.settings.agent_commits.projects);
            (Reach::Workspace(path), Some(list.unwrap_or_default()))
        };
        let base = app.workspace_path.parent().map(Path::to_path_buf).unwrap_or_default();
        Self {
            reach,
            program: installed_program(),
            out_dir: base.join("Agent exports").display().to_string(),
            in_dir: base.join("Agent imports").display().to_string(),
            read_only: false,
            without_asking,
            status: None,
            next: None,
        }
    }

    /// Tests point the window at a program of their own (the test binary has no command line beside it).
    #[cfg(test)]
    pub(crate) fn set_program(&mut self, program: Option<PathBuf>) {
        self.program = program;
    }

    /// Tests show the shared-server state (no server runs in a test) and the paths a planner would see.
    #[cfg(test)]
    pub(crate) fn set_reach(&mut self, reach: Reach, without_asking: Option<Vec<String>>, out_dir: &str, in_dir: &str) {
        self.reach = reach;
        self.without_asking = without_asking;
        self.out_dir = out_dir.to_owned();
        self.in_dir = in_dir.to_owned();
        self.status = None;
    }

    /// The AI tool's server entry, as its MCP settings file takes it; None without the command line.
    pub(crate) fn entry(&self) -> Option<String> {
        let program = self.program.as_ref()?;
        let mut args = vec!["mcp".to_owned()];
        match &self.reach {
            Reach::Workspace(path) => args.extend(["--workspace".to_owned(), path.display().to_string()]),
            Reach::Server(origin) => args.extend(["--server".to_owned(), origin.clone()]),
        }
        for (flag, dir) in [("--out-dir", &self.out_dir), ("--in-dir", &self.in_dir)] {
            if !dir.trim().is_empty() {
                args.extend([flag.to_owned(), dir.trim().to_owned()]);
            }
        }
        if self.read_only {
            args.push("--read-only".to_owned());
        }
        // Written out rather than pretty-printed, so "command" comes before "args" (as every MCP guide shows it) and each
        // option stays on one line with its value. Each string is JSON-quoted, so paths with backslashes stay valid.
        let q = |s: &str| serde_json::to_string(s).unwrap_or_default();
        let mut lines = vec![q(&args[0])];
        let mut rest = args[1..].iter().peekable();
        while let Some(flag) = rest.next() {
            match rest.peek() {
                Some(value) if !value.starts_with("--") => lines.push(format!("{}, {}", q(flag), q(rest.next().unwrap()))),
                _ => lines.push(q(flag)),
            }
        }
        Some(format!(
            "{{
  \"mcpServers\": {{
    \"sam-scheduler\": {{
      \"command\": {},
      \"args\": [
        {}
      ]
    }}
  }}
}}",
            q(&program.display().to_string()),
            lines.join(",
        ")
))
    }

    /// The one-time sign-in a shared server needs, for a command prompt.
    pub(crate) fn sign_in(&self) -> Option<String> {
        match (&self.reach, &self.program) {
            (Reach::Server(origin), Some(program)) => Some(format!("\"{}\" lan sign-in {origin} USERNAME", program.display())),
            _ => None,
        }
    }

    /// Copy: the folders the entry names exist afterwards, and the entry is on the clipboard.
    fn copy(&self, ctx: &egui::Context) -> Result<String, String> {
        let entry = self.entry().ok_or("The command line is not installed.")?;
        for dir in [&self.out_dir, &self.in_dir] {
            let dir = dir.trim();
            if !dir.is_empty() {
                std::fs::create_dir_all(dir).map_err(|e| format!("SAM could not create the folder {dir}: {e}"))?;
            }
        }
        ctx.copy_text(entry);
        Ok("Copied. Add it where your AI tool lists its MCP servers, then restart the AI tool.".to_owned())
    }

    fn saving(&self) -> String {
        match &self.without_asking {
            Some(list) if list.is_empty() => "You approve every save in the AI tool. No project is set to save without approval.".to_owned(),
            Some(list) => format!(
                "You approve every save in the AI tool, except on {}: Admin Preferences lets agents save there without asking.",
                list.join(", ")
),
            None => "You approve every save in the AI tool, except on projects the server's Admin Preferences let agents save without asking.".to_owned(),
        }
    }

    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui, ctx: &egui::Context) -> (bool, Option<Result<String, String>>) {
        let mut close = false;
        theme::heading(ui, "Connect an AI Agent");
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                ui.set_max_width(crate::dialogs::TEXT_MEASURE + 120.);
                ui.label(INTRO);
                ui.add_space(SP_SM);
                crate::layout::form_grid("ai-agent").show(ui, |ui| {
                    match &self.reach {
                        Reach::Workspace(path) => {
                            kit::label_cell(ui, "Workspace");
                            ui.label(path.display().to_string());
                        }
                        Reach::Server(origin) => {
                            kit::label_cell(ui, "Shared server");
                            ui.label(origin.as_str());
                        }
                    }
                    ui.end_row();
                    let w = crate::layout::Width::Long.points(ui);
                    let caption = kit::label_cell(ui, "Exports go to");
                    crate::file_picker::path_box(ui, &mut self.out_dir, crate::file_picker::Kind::Folder, "Folder for the agent's exports", w).labelled_by(caption.id);
                    ui.end_row();
                    let caption = kit::label_cell(ui, "Imports read from");
                    crate::file_picker::path_box(ui, &mut self.in_dir, crate::file_picker::Kind::Folder, "Folder the agent may import from", w).labelled_by(caption.id);
                    ui.end_row();
                });
                ui.checkbox(&mut self.read_only, "Read only: the agent may read and preview, but never save");
                ui.add_space(SP_SM);
                match self.entry() {
                    Some(entry) => {
                        ui.strong("Entry for your AI tool");
                        code_block(ui, &entry);
                        ui.label(egui::RichText::new("Add this entry where your AI tool lists its MCP servers, then restart the AI tool. Copy also creates the two folders if they are missing.").color(theme::SECONDARY));
                    }
                    None => {
                        ui.colored_label(theme::CRITICAL, "The command line (sam-scheduler) is not installed with SAM Scheduler, so an AI tool has nothing to start. Run SAM Scheduler's Setup again, choose Change and include Command line.");
                    }
                }
                if let Some(command) = self.sign_in() {
                    ui.add_space(SP_SM);
                    ui.strong("Sign in once");
                    ui.label(egui::RichText::new("The agent reaches the server with your saved sign-in, so no password goes in the entry. Run this once in a command prompt, with your SAM user name in place of USERNAME:").color(theme::SECONDARY));
                    code_block(ui, &command);
                }
                ui.add_space(SP_SM);
                ui.strong("Saving");
                ui.label(egui::RichText::new(self.saving()).color(theme::SECONDARY));
                if let Some(status) = &self.status {
                    ui.add_space(SP_XS);
                    match status {
                        Ok(text) => ui.colored_label(theme::GAIN_TEXT, text),
                        Err(text) => ui.colored_label(theme::CRITICAL, text),
                    };
                }
            });
            let installed = self.program.is_some();
            let admin = app.command_available(crate::menus::Cmd::AdminPreferences);
            kit::command_column(ui, |col| {
                if col.button(Btn::new("&Copy").default().enabled(installed).why("The command line is not installed")) {
                    self.status = Some(self.copy(ctx));
                }
                if matches!(self.reach, Reach::Server(_)) && col.button(Btn::new("Copy Sign-in").enabled(installed).why("The command line is not installed")) {
                    if let Some(command) = self.sign_in() {
                        ctx.copy_text(command);
                        self.status = Some(Ok("Sign-in command copied. Paste it into a command prompt and put your user name in place of USERNAME.".to_owned()));
                    }
                }
                if col.button(Btn::new("Close")) {
                    close = true;
                }
                col.gap();
                if col.button(Btn::new("Admin Preferences...").enabled(admin).why("Your account cannot change Admin Preferences")) {
                    let origin = match &self.reach {
                        Reach::Server(origin) => Some(origin.clone()),
                        Reach::Workspace(_) => None,
                    };
                    self.next = Some(Dialog::AdminPreferences(crate::admin_preferences_ui::AdminPreferences::new(origin)));
                }
                col.gap();
                crate::dialog_help::column_help(col, "dlg-ai-agent");
            });
        });
        (close, None)
    }
}

/// The entry and the sign-in command: selectable, in the fixed-width face, on the panel tint.
fn code_block(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
.fill(theme::PANEL)
.stroke(egui::Stroke::new(1., theme::BORDER))
.inner_margin(egui::Margin::symmetric(8, 6))
.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(egui::RichText::new(text).monospace()).selectable(true));
        });
}
