//! schedular", then "do that", "make it go in 0.3.0"): how an AI tool reaches this workspace through `sam-scheduler mcp`
//! (apps/cli/src/mcp.rs), with the tool's server entry for the open workspace or shared server ready to copy.
//!
//! SAM starts nothing here: the AI tool starts the command line itself from the entry. The entry names the program by
//! its full path (it is installed beside the app on Windows and inside the app on a Mac), so it works without PATH.
//! Copy also creates the export and import folders, because the server refuses folders that do not exist. Saving
//! stays with a person: every agent save asks in the AI tool, except on the projects Admin Preferences (Agents) name.
use crate::lang::{told, tr, trs};
use crate::app::App;
use crate::dialogs::Dialog;
pub(crate) mod connections;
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

/// How an AI app takes a server entry.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Format {
    /// A JSON file with an `mcpServers` object; `typed` adds `"type": "stdio"`, which that app's file expects.
    Json { typed: bool },
    /// A TOML file with an `[mcp_servers.NAME]` table.
    Toml,
    /// A command that adds the entry itself.
    Command,
}

/// The AI apps SAM names. Where each keeps its MCP servers and
/// what it needs afterwards were read from each maker's own setup pages on 4 Dec 2026; Other is the plain entry for any
/// app that starts a local program.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum AiApp {
    ClaudeDesktop,
    ClaudeCode,
    ChatGptCodex,
    VsCodeCopilot,
    GrokBuild,
    DevinDesktop,
    GeminiCli,
    Antigravity,
    Other,
}

impl AiApp {
    pub(crate) const ALL: [AiApp; 9] = [
        AiApp::ClaudeDesktop,
        AiApp::ClaudeCode,
        AiApp::ChatGptCodex,
        AiApp::VsCodeCopilot,
        AiApp::GrokBuild,
        AiApp::DevinDesktop,
        AiApp::GeminiCli,
        AiApp::Antigravity,
        AiApp::Other,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            AiApp::ClaudeDesktop => "Claude (desktop app)",
            AiApp::ClaudeCode => "Claude Code",
            AiApp::ChatGptCodex => "ChatGPT desktop app or Codex",
            AiApp::VsCodeCopilot => "VS Code with GitHub Copilot",
            AiApp::GrokBuild => "Grok Build (formerly Cursor)",
            AiApp::DevinDesktop => "Devin Desktop (formerly Windsurf)",
            AiApp::GeminiCli => "Gemini CLI",
            AiApp::Antigravity => "Antigravity",
            AiApp::Other => "Another app that supports MCP",
        }
    }

    fn format(self) -> Format {
        match self {
            AiApp::ClaudeCode => Format::Command,
            AiApp::ChatGptCodex => Format::Toml,
            AiApp::VsCodeCopilot | AiApp::GrokBuild => Format::Json { typed: true },
            _ => Format::Json { typed: false },
        }
    }

    /// Where the entry goes, for this computer.
    pub(crate) fn place(self) -> &'static str {
        let mac = cfg!(target_os = "macos");
        match self {
            AiApp::ClaudeDesktop if mac => "In Claude, open Settings > Developer > Edit Config (~/Library/Application Support/Claude/claude_desktop_config.json) and add the entry to its mcpServers.",
            AiApp::ClaudeDesktop => "In Claude, open Settings > Developer > Edit Config (%APPDATA%\\Claude\\claude_desktop_config.json) and add the entry to its mcpServers.",
            AiApp::ClaudeCode => "Paste the command into a command prompt. It adds SAM for every folder you open in Claude Code.",
            AiApp::ChatGptCodex if mac => "In the ChatGPT desktop app, Settings > MCP servers > Add server > STDIO takes the same program and arguments; or add the entry to ~/.codex/config.toml, which ChatGPT and every Codex app share.",
            AiApp::ChatGptCodex => "In the ChatGPT desktop app, Settings > MCP servers > Add server > STDIO takes the same program and arguments; or add the entry to %USERPROFILE%\\.codex\\config.toml, which ChatGPT and every Codex app share.",
            AiApp::VsCodeCopilot if mac => "Add the entry to ~/.copilot/mcp-config.json, or use Customizations > MCP Servers in VS Code.",
            AiApp::VsCodeCopilot => "Add the entry to %USERPROFILE%\\.copilot\\mcp-config.json, or use Customizations > MCP Servers in VS Code.",
            AiApp::GrokBuild if mac => "Add the entry to ~/.cursor/mcp.json.",
            AiApp::GrokBuild => "Add the entry to %USERPROFILE%\\.cursor\\mcp.json.",
            AiApp::DevinDesktop => "In Devin Desktop, open Customize > MCPs > This computer and add the entry to the configuration file it opens.",
            AiApp::GeminiCli if mac => "Add the entry to ~/.gemini/settings.json.",
            AiApp::GeminiCli => "Add the entry to %USERPROFILE%\\.gemini\\settings.json.",
            AiApp::Antigravity if mac => "Add the entry to ~/.gemini/config/mcp_config.json.",
            AiApp::Antigravity => "Add the entry to %USERPROFILE%\\.gemini\\config\\mcp_config.json.",
            AiApp::Other => "Add the entry where your AI app lists its MCP servers; the names of the fields can differ from app to app.",
        }
    }

    /// What the app needs once the entry is in.
    pub(crate) fn then(self) -> &'static str {
        match self {
            AiApp::ClaudeDesktop => "Then quit Claude completely and start it again. Claude asks you before each tool it uses.",
            AiApp::ClaudeCode => "Then start a new Claude Code session; /mcp shows SAM.",
            AiApp::ChatGptCodex => "Then save and restart the app (in a code editor, restart the extension).",
            AiApp::VsCodeCopilot => "Then accept VS Code's trust question; SAM starts when Copilot first needs it.",
            AiApp::GrokBuild => "Then turn SAM on under Customize.",
            AiApp::DevinDesktop => "Then turn SAM on in the same list. Devin asks you before each tool it uses.",
            AiApp::GeminiCli => "Then trust the folder you work in (gemini trust), or SAM does not start.",
            AiApp::Antigravity => "Then use Restart in the /mcp panel.",
            AiApp::Other => "Then restart the AI app.",
        }
    }
}

/// ChatGPT on the web reaches only servers on the internet, so it cannot start SAM's command line.
const NOT_WEB: &str = "ChatGPT on the web takes only servers on the internet, so use the MCP address of your shared server there.";

#[derive(Debug)]
pub(crate) struct AiAgent {
    reach: Reach,
    connections: connections::Panel,
    app: AiApp,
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
        let (reach, without_asking) = if let Some(origin) = app.import_server() {
            (Reach::Server(origin), None)
        } else {
            let path = app.store.as_ref().map(|s| s.path().to_path_buf()).unwrap_or_else(|| app.workspace_path.clone());
            let list = app.store.as_ref().and_then(|s| s.admin_preferences().ok()).map(|p| p.settings.agent_commits.projects);
            (Reach::Workspace(path), Some(list.unwrap_or_default()))
        };
        let base = app.workspace_path.parent().map(Path::to_path_buf).unwrap_or_default();
        Self {
            reach,
            connections: connections::Panel::default(),
            app: AiApp::ClaudeDesktop,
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

    /// Tests choose the AI app.
    #[cfg(test)]
    pub(crate) fn set_app(&mut self, app: AiApp) {
        self.app = app;
    }

    /// The program and its arguments the AI app starts; None without the command line.
    fn command(&self) -> Option<(String, Vec<String>)> {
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
        Some((program.display().to_string(), args))
    }

    /// The chosen AI app's entry for SAM, in that app's own format; None without the command line.
    pub(crate) fn entry(&self) -> Option<String> {
        let (program, args) = self.command()?;
        // Each option on one line with its value, as every MCP guide shows it.
        let pairs = |quote: &dyn Fn(&str) -> String| -> Vec<String> {
            let mut lines = vec![quote(&args[0])];
            let mut rest = args[1..].iter().peekable();
            while let Some(flag) = rest.next() {
                match rest.peek() {
                    Some(value) if !value.starts_with("--") => lines.push(format!("{}, {}", quote(flag), quote(rest.next().unwrap()))),
                    _ => lines.push(quote(flag)),
                }
            }
            lines
        };
        Some(match self.app.format() {
            Format::Json { typed } => {
                // JSON-quoted, so paths with backslashes stay valid.
                let q = |s: &str| serde_json::to_string(s).unwrap_or_default();
                let kind = if typed { "\n      \"type\": \"stdio\"," } else { "" };
                format!(
                    "{{\n  \"mcpServers\": {{\n    \"sam-scheduler\": {{{kind}\n      \"command\": {},\n      \"args\": [\n        {}\n      ]\n    }}\n  }}\n}}",
                    q(&program),
                    pairs(&q).join(",\n        ")
)
            }
            Format::Toml => {
                // A TOML literal string ('...') takes a Windows path as written; one holding a ' is a basic string instead.
                let q = |s: &str| if s.contains('\'') { serde_json::to_string(s).unwrap_or_default() } else { format!("'{s}'") };
                format!(
                    "[mcp_servers.sam-scheduler]\ncommand = {}\nargs = [\n  {}\n]\nstartup_timeout_sec = 30",
                    q(&program),
                    pairs(&q).join(",\n  ")
)
            }
            Format::Command => {
                // A command prompt and a Mac terminal both take a double-quoted path with spaces; backslashes stay as written.
                let q = |s: &str| if s.contains(' ') || s.is_empty() { format!("\"{s}\"") } else { s.to_owned() };
                format!(
                    "claude mcp add --transport stdio --scope user sam-scheduler -- {} {}",
                    q(&program),
                    args.iter().map(|a| q(a)).collect::<Vec<_>>().join(" ")
)
            }
        })
    }

    /// The one-time sign-in a shared server needs, through the browser.
    pub(crate) fn sign_in(&self) -> Option<String> {
        match (&self.reach, &self.program) {
            (Reach::Server(origin), Some(program)) => Some(format!("\"{}\" login {origin}", program.display())),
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
        Ok(format!("Copied. {} {}", self.app.place(), self.app.then()))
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
        if let Reach::Server(origin) = &self.reach {
            let wide = kit::within(ui, crate::dialogs::TEXT_MEASURE + 140.);
            ui.set_max_width(wide);
            crate::sign_in_ui::status(ui, origin);
            let address = format!("{}/mcp", origin.trim_end_matches('/'));
            ui.strong(tr("1. Add this address to your AI app"));
            code_block(ui,&address);
            if ui.button(tr("Copy address")).clicked() { ctx.copy_text(address); }
            ui.label(tr("Claude or ChatGPT — add a connector and paste the address."));
            ui.label(tr("Cursor, VS Code or Codex — add an HTTP MCP server and paste the address."));
            ui.add_space(SP_SM);
            theme::strong(ui, tr("2. Sign in once through your AI app"));
            ui.label(tr("Check the app and your account, then choose read only or allow reviewed saves."));
            ui.label(told(self.saving()));
            if crate::menus::browser() {
                // On Sam&Sain Cloud: the AI app signs in through the site (OAuth), or an app that cannot uses a personal token.
                ui.label(tr("Most AI apps open a Sam&Sain sign-in page the first time and ask you to allow access."));
                ui.label(tr("An app that cannot do that takes a personal token instead. Make one on your account page:"));
                crate::kit::row(ui, |ui| {
                    ui.hyperlink_to(tr("cloud.samandsain.com/account"), "https://cloud.samandsain.com/account");
                    if ui.button(tr("Copy page address")).clicked() { ctx.copy_text("https://cloud.samandsain.com/account".to_owned()); }
                });
            }
            if !cfg!(target_arch = "wasm32") && let Some(command) = self.sign_in() {
                ui.collapsing(tr("Use the command line"), |ui| {
                    code_block(ui,&command);
                    if ui.button(tr("Copy Sign-in")).clicked() { ctx.copy_text(command); }
                    ui.label(tr("For a local agent, start sam-scheduler mcp --server with your server address after signing in."));
                });
            }
            ui.separator();
            self.connections.show(ui,ctx,origin,None);
            return (ui.button(tr("Close")).clicked(),None);
        }
        crate::kit::beside(ui, |ui| {
            ui.spacing_mut().item_spacing.x = kit::COLUMN_GAP;
            ui.vertical(|ui| {
                let wide = kit::within(ui, crate::dialogs::TEXT_MEASURE + 120.);
                ui.set_max_width(wide);
                ui.label(told(INTRO));
                ui.add_space(SP_SM);
                crate::layout::form_grid("ai-agent").show(ui, |ui| {
                    match &self.reach {
                        Reach::Workspace(path) => {
                            kit::label_cell(ui, "Workspace");
                            kit::held_text(ui, &path.display().to_string());
                        }
                        Reach::Server(origin) => {
                            kit::label_cell(ui, "Shared server");
                            kit::held_text(ui, origin);
                        }
                    }
                    ui.end_row();
                    let w = crate::layout::Width::Long.points(ui);
                    let caption = kit::label_cell(ui, "AI app");
                    egui::ComboBox::from_id_salt("ai-agent-app")
.selected_text(self.app.name())
.width(kit::within(ui, w))
.show_ui(ui, |ui| {
                            for app in AiApp::ALL {
                                ui.selectable_value(&mut self.app, app, app.name());
                            }
                        })
.response
.labelled_by(caption.id);
                    ui.end_row();
                    let caption = kit::label_cell(ui, "Exports go to");
                    crate::file_picker::path_box(ui, &mut self.out_dir, crate::file_picker::Kind::Folder, "Folder for the agent's exports", w).labelled_by(caption.id);
                    ui.end_row();
                    let caption = kit::label_cell(ui, "Imports read from");
                    crate::file_picker::path_box(ui, &mut self.in_dir, crate::file_picker::Kind::Folder, "Folder the agent may import from", w).labelled_by(caption.id);
                    ui.end_row();
                });
                ui.checkbox(&mut self.read_only, tr("Read only: the agent may read and preview, but never save"));
                ui.add_space(SP_SM);
                match self.entry() {
                    Some(entry) => {
                        ui.strong(trs(format!("Entry for {}", self.app.name())));
                        code_block(ui, &entry);
                        ui.label(egui::RichText::new(trs(format!("{} {} Copy also creates the two folders if they are missing.", self.app.place(), self.app.then()))).color(theme::SECONDARY));
                        if self.app == AiApp::ChatGptCodex {
                            ui.label(egui::RichText::new(told(NOT_WEB)).color(theme::SECONDARY));
                        }
                    }
                    None => {
                        ui.colored_label(theme::CRITICAL, tr("The command line (sam-scheduler) is not installed with SAM Scheduler, so an AI tool has nothing to start. Run SAM Scheduler's Setup again, choose Change and include Command line."));
                    }
                }
                ui.add_space(SP_SM);
                ui.strong(tr("Saving"));
                ui.label(egui::RichText::new(told(self.saving())).color(theme::SECONDARY));
                if let Some(status) = &self.status {
                    ui.add_space(SP_XS);
                    match status {
                        Ok(text) => ui.colored_label(theme::GAIN_TEXT, told(text)),
                        Err(text) => ui.colored_label(theme::CRITICAL, told(text)),
                    };
                }
            });
            let installed = self.program.is_some();
            let admin = app.command_available(crate::menus::Cmd::AdminPreferences);
            kit::command_column(ui, |col| {
                if col.button(Btn::new("&Copy").default().enabled(installed).why("The command line is not installed")) {
                    self.status = Some(self.copy(ctx));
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
            ui.add(egui::Label::new(egui::RichText::new(told(text)).monospace()).selectable(true));
        });
}
