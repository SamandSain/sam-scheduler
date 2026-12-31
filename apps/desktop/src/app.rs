use crate::lang::{told, tr, trs};
#[cfg(target_arch = "wasm32")]
use sam_commands::SessionLocal as _;
#[cfg(target_arch = "wasm32")]
use sam_commands::obs_import::FileRequestLocal as _;
use crate::theme::HintResponse;
use crate::{
    dialogs::{Dialog, FileAction},
    gantt::{self, Row, Rows},
    menus::{BARS, Cmd, Dock, Entry, MAIN_MENU, Pane, Tool, When},
    theme::*,
};
use eframe::egui::{self, Key, Modifiers, RichText};
use sam_commands::{Command, Session};
use sam_storage::Workspace;
use std::{collections::{BTreeMap, BTreeSet}, path::PathBuf};

#[derive(Clone, Copy, PartialEq)]
pub enum View {
    Resources,
    Projects,
    Activities,
    Wbs,
    /// The standard docked windows in the main window (screenblk3, docked_views.rs): Resource Assignments, Risks, Project
    /// Issues and Project Thresholds.
    Assignments,
    Risks,
    Issues,
    Thresholds,
    /// The standard Tracking and Reports windows: docked views that need no open project.
    Tracking,
    Reports,
    /// Tools > Window Analysis's result (0.3, window_analysis_ui.rs): a docked view that needs no open project.
    WindowAnalysis,
}
/// The view a shared menu or tab list names.
/// A menu item whose caption is data (a recent project, a project code type): no access letter.
fn recent_or_code_slot(cmd: Cmd) -> bool {
    matches!(cmd, Cmd::RecentProject(_) | Cmd::ProjectsGroupBy(4..))
}

fn view_of(pane: Pane) -> View {
    match pane {
        Pane::Projects => View::Projects,
        Pane::Resources => View::Resources,
        Pane::Activities => View::Activities,
        Pane::Wbs => View::Wbs,
    }
}
/// Edit > Cut, Copy or Paste pressed on the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClipboardKey {
    Cut,
    Copy,
    Paste,
}
/// The clipboard shortcut pressed this frame, taken once. In the real window egui-winit turns plain Ctrl+X, Ctrl+C
/// and Ctrl+V (and on Windows Shift+Delete, Ctrl+Insert and Shift+Insert) into egui's Cut, Copy and Paste events
/// and sends no key press for them (egui-winit 0.37 `on_keyboard_input`), so a key-press check alone never fires
/// there; a test harness or another back end sends the key press instead. Either one is read here.
pub(crate) fn take_clipboard_key(ctx: &egui::Context) -> Option<ClipboardKey> { take_clipboard(ctx).map(|(key, _)| key) }
/// As `take_clipboard_key`, with the text a Paste brings (none where only the key press is known).
pub(crate) fn take_clipboard(ctx: &egui::Context) -> Option<(ClipboardKey, Option<String>)> {
    ctx.input_mut(|i| {
        if let Some(index) = i.events.iter().position(|e| matches!(e, egui::Event::Cut | egui::Event::Copy | egui::Event::Paste(_))) {
            return Some(match i.events.remove(index) {
                egui::Event::Cut => (ClipboardKey::Cut, None),
                egui::Event::Copy => (ClipboardKey::Copy, None),
                egui::Event::Paste(text) => (ClipboardKey::Paste, Some(text)),
                _ => return None,
            });
        }
        [(Key::X, ClipboardKey::Cut), (Key::C, ClipboardKey::Copy), (Key::V, ClipboardKey::Paste)]
.into_iter()
.find(|(key, _)| i.consume_key(Modifiers::COMMAND, *key))
.map(|(_, clip)| (clip, None))
    })
}
/// Where a toolbar button is drawn: the top strip, the left dock (window tiles) or the right dock (icon column).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ToolPlace {
    Top,
    Left,
    Right,
    /// The one row of a phone (phone.rs): larger, for a finger.
    Phone,
}
/// A left-dock window tile: the icon over its caption (two lines when it needs them), the open window white with a
/// Sam blue marker.
/// A dock tile's spacing at each size: top, icon, gap under the icon, bottom, caption size, least height.
fn dock_tile_metrics(mode: u8) -> (f32, f32, f32, f32, f32, f32) {
    match mode {
        0 => (5., 22., 3., 6., crate::theme::SMALL, 46.),
        1 => (3., 18., 2., 4., crate::theme::CHART, 34.),
        _ => (6., 22., 0., 6., crate::theme::CHART, 34.),
    }
}

/// The caption's size in a tile `room` wide: smaller when one of its words would go on in the next line, because a word never breaks in
/// the middle ("supplémentaire", "Vorgangsansicht"). Asked of the line breaker itself, for both weights a tile draws. Chinese, Japanese
/// and Korean break between any two signs, so they keep their size.
fn dock_text_size(ui: &egui::Ui, caption: &str, size: f32, room: f32) -> f32 {
    if caption.chars().any(|c| c >= '\u{2e80}') {
        return size;
    }
    let mut size = size;
    while size > 7. && [crate::theme::font(size), crate::theme::semibold(size)].into_iter().any(|font| breaks_a_word(ui, caption, font, room)) {
        size -= 0.25;
    }
    size
}

/// Whether this caption, wrapped at `room`, has a word that goes on in the next line (a break after a hyphen is none).
fn breaks_a_word(ui: &egui::Ui, caption: &str, font: egui::FontId, room: f32) -> bool {
    let lines = ui.painter().layout_job(egui::text::LayoutJob::simple(caption.to_owned(), font, INK, room));
    let lines: Vec<String> = lines.rows.iter().map(|r| r.text()).collect();
    let pieces: usize = lines.iter().map(|l| l.split_whitespace().count()).sum();
    let hyphens = lines.iter().rev().skip(1).filter(|l| l.ends_with('-')).count();
    pieces != caption.split_whitespace().count() + hyphens
}

/// A tile's caption: a compound word too long for the tile takes the hyphen a printed page would give it, because at one line it would be
/// too small to read (7 points instead of 12).
fn dock_caption<'a>(ui: &egui::Ui, caption: &'a str, size: f32, room: f32) -> std::borrow::Cow<'a, str> {
    const COMPOUNDS: [(&str, &str); 3] = [("Ressourcenzuordnungen", "Ressourcen-zuordnungen"), ("Resourcetoewijzingen", "Resource-toewijzingen"), ("Voortgangsbewaking", "Voortgangs-bewaking")];
    match COMPOUNDS.iter().find(|(whole, _)| *whole == caption) {
        Some((_, parted)) if breaks_a_word(ui, caption, crate::theme::semibold(size), room) => (*parted).into(),
        _ => caption.into(),
    }
}

/// How tall dock_tile draws a tile with this caption at `mode` in a column `width` wide (side_toolbars picks the size from it).
fn dock_tile_height(ui: &egui::Ui, caption: &str, mode: u8, width: f32) -> f32 {
    let (top, icon_size, gap, bottom, size, least) = dock_tile_metrics(mode);
    let text_height = if mode >= 2 {
        0.
    } else {
        let caption = &*dock_caption(ui, caption, size, width - 6.);
        let size = dock_text_size(ui, caption, size, width - 6.);
        let job = egui::text::LayoutJob::simple(caption.to_owned(), crate::theme::semibold(size), INK, width - 6.);
        ui.painter().layout_job(job).size().y
    };
    (top + icon_size + gap + text_height + bottom).max(least)
}

fn dock_tile(ui: &mut egui::Ui, icon: Option<crate::icons::IconId>, caption: &str, selected: bool) -> egui::Response {
    let enabled = ui.is_enabled();
    let width = ui.available_width().min(86.);
    // A window too short for every tile at full size draws them smaller (side_toolbars sets this); what still does not fit scrolls.
    // 0 full size, 1 compact (smaller icon and caption), 2 icons only (the caption is the hover hint): the smallest window.
    let mode = ui.ctx().data(|d| d.get_temp::<u8>(egui::Id::new("dock-compact"))).unwrap_or(0);
    let (top, icon_size, gap, bottom, size, least) = dock_tile_metrics(mode);
    let color = if !enabled { crate::theme::DISABLED_TEXT } else if selected { crate::theme::BLUE_DEEP } else { INK };
    let caption = &*dock_caption(ui, caption, size, width - 6.);
    let size = if mode >= 2 { size } else { dock_text_size(ui, caption, size, width - 6.) };
    let font = if selected { crate::theme::semibold(size) } else { crate::theme::font(size) };
    let mut job = egui::text::LayoutJob::simple(if mode >= 2 { String::new() } else { caption.to_owned() }, font, color, width - 6.);
    job.halign = egui::Align::Center;
    let galley = ui.painter().layout_job(job);
    let text_height = if mode >= 2 { 0. } else { galley.size().y };
    let height = (top + icon_size + gap + text_height + bottom).max(least);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    let painter = ui.painter();
    let radius = egui::CornerRadius::same(5);
    if selected {
        painter.rect_filled(rect, radius, crate::theme::CANVAS);
        painter.rect_filled(egui::Rect::from_min_size(rect.min + egui::vec2(0., 7.), egui::vec2(3., rect.height() - 14.)), egui::CornerRadius::same(2), crate::theme::BLUE);
    } else if enabled && response.hovered() {
        painter.rect_filled(rect, radius, crate::theme::BLUE_TINT);
    }
    let icon_rect = egui::Rect::from_center_size(egui::pos2(rect.center().x, rect.top() + top + icon_size / 2.), egui::vec2(icon_size, icon_size));
    if let Some(icon) = icon {
        crate::icons::paint(painter, icon_rect, icon, enabled);
    }
    painter.galley(egui::pos2(rect.center().x, icon_rect.bottom() + gap), galley, color);
    response
}
/// Keep the status bar to one line even for an export with many warnings.
/// The original text stays available on hover.
fn status_summary(text: &str) -> String {
    let mut chars = text.chars();
    let mut summary: String = chars.by_ref().take(180).collect();
    if chars.next().is_some() {
        summary.push('…');
    }
    summary.replace(['\r', '\n'], " ")
}

#[test]
fn export_details_do_not_expand_the_status_bar() {
    let text = "Exported XML.\r\n".to_owned() + &"Activity dates were left out. ".repeat(200);
    let summary = status_summary(&text);
    assert_eq!(summary.lines().count(), 1);
    assert!(summary.starts_with("Exported XML.") && summary.ends_with('…'));
    assert!(summary.chars().count() <= 181);
}

/// Whether this is the browser try-out (tryout.rs); never on the desktop.
pub(crate) fn in_tryout() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        crate::tryout::active()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        false
    }
}
/// In the browser try-out: the plain sentence for something the try-out leaves out (`what` starts it), and the
/// matching app or subscription pop-up. Everywhere else None.
#[allow(unused_variables)]
pub(crate) fn tryout_locked(what: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    if crate::tryout::active() {
        return Some(crate::tryout::locked(what));
    }
    None
}
/// Words for the desktop, or the other words for the browser try-out (which has no workspace to mention), in the language spoken.
pub(crate) fn words_for<'a>(desktop: &'a str, tryout: &'a str) -> &'a str {
    crate::lang::tr(if in_tryout() { tryout } else { desktop })
}
#[derive(Clone)]
pub enum Action {
    New,
    Open(String),
    OpenTogether(Vec<String>),
    OpenShared { origin: String, id: String },
    /// What an address points at: a project's link, or a project (share_ui.rs).
    OpenTarget { origin: String, target: sam_domain::sharing::Target },
    OpenSharedGroup { origin: String, ids: Vec<String> },
    Recover(String, i64),
    Close,
    Exit,
    Workspace(PathBuf, bool),
    Import(PathBuf),
    ImportDocument(Box<sam_domain::workspace::ProjectDocument>),
    /// A project read from a file in place of the one of this workspace with its ID; not saved yet.
    ReplaceWithDocument(Box<sam_domain::workspace::ProjectDocument>),
    /// The project of a.schd that was read and shown (schd_ui.rs).
    AddSchd(std::sync::Arc<sam_commands::schd::Opened>, crate::schd_ui::Add),
    CommitLocalWorkbook(Box<sam_commands::obs_import::FileRequest>, String),
    ImportProjects(Vec<sam_domain::workspace::ProjectDocument>),
    ImportCompatProjects(Vec<sam_domain::workspace::ProjectDocument>, sam_domain::obs::ImportPolicy),
    /// Reviewed import of an XML's projects when at least one replaces a saved project (revision 0 is new).
    ReviewXmlReplacement(Vec<(i64, sam_domain::workspace::ProjectDocument)>),
    CommitObsImport(Vec<(i64, sam_domain::workspace::ProjectDocument)>, sam_domain::obs::ImportPolicy, String),
    ImportWithActions(Vec<sam_exchange::project_import::Preview>, std::collections::BTreeMap<String, sam_commands::xer_import_actions::ImportAction>, sam_domain::obs::ImportPolicy, String),
    Refresh,
}
pub struct App {
    /// File > Export > The standard PM (XER): the file version list's entry; empty is the default, "22.12 and later".
    pub(crate) xer_export_version: String,
    /// The standard role-rate message after a version below 25.12 is chosen; the export waits for its OK.
    pub(crate) xer_version_notice: bool,
    /// The Import or Export wizard's last button was pressed: the page it hands over to does its work at once, so nobody is
    /// asked for the same file in a second window. Only for that page's first frame (dialogs.rs `show_dialog` clears it).
    pub(crate) wizard_finishes: bool,
    /// A.schd takes the project's saved analyses, submission records and marks along (the tick where it is saved).
    pub(crate) schd_with_records: bool,
    pub(crate) lan: crate::lan::Lan,
    pub store: Option<Workspace>,
    /// The currency dictionary a shared project's cost entries are checked against (set by the Currencies window).
    pub(crate) shared_currencies: Option<sam_domain::currencies::Dictionary>,
    pub session: Option<Session>,
    pub(crate) open_projects: crate::project_group::OpenProjects,
    pub projects: Rows,
    pub(crate) planner_profiles: crate::planner_profiles::Profiles,
    pub(crate) planner_project_fields: BTreeMap<String, sam_domain::schedule::Project>,
    pub(crate) planner_project_creation: BTreeMap<String, sam_domain::planner_profiles::ProjectCreation>,
    /// Status, responsible manager and scheduled dates of each standalone project.
    pub(crate) planner_project_extra: BTreeMap<String, crate::planner_table::ProjectExtra>,
    /// Every workspace project's report definitions, read with the Projects list.
    pub(crate) workspace_reports: Vec<crate::enterprise_views::WorkspaceReport>,
    /// The project code type names of the listed projects, in first-seen order (View > Group and Sort by, the layout's columns).
    pub(crate) planner_code_types: Vec<String>,
    /// View > Group and Sort by (Projects window): a column the table groups by in place of the layout's grouping.
    pub(crate) projects_group_by: Option<sam_domain::planner_profiles::Column>,
    /// View > Columns (Projects window): a column set shown in place of the layout's columns.
    pub(crate) projects_columns: Option<Vec<sam_domain::planner_profiles::Column>>,
    /// Which View > Columns set (0 Size, 1 Responsible Manager, 2 Dates) is active: shown checked, as checks the active one.
    pub(crate) projects_columns_set: Option<u8>,
    pub(crate) planner_eps: sam_domain::eps::Directory,
    pub rows: Rows,
    pub activity_rows: Rows,
    /// The table SAM put on the computer's clipboard when activities were copied, to know it again at Paste (paste_rows_ui.rs).
    pub(crate) copied_text: Option<String>,
    pub(crate) paste_wait: u8,
    pub collapsed_activity_groups: BTreeSet<String>,
    pub collapsed_activity_project: String,
    /// Tools > Disable Auto-Reorganization.
    pub reorganization: crate::compat_behaviour::Reorganization,
    /// File > Open > Users....
    pub(crate) project_users: Option<crate::compat_windows::Users>,
    /// A Project Users read from the SAM server in flight (a background thread; the window shows it when it lands).
    pub(crate) project_users_wait: Option<std::sync::mpsc::Receiver<crate::compat_windows::Users>>,
    /// Enterprise > Stored Images.
    pub(crate) stored_images: Option<crate::compat_windows::ImagesManager>,
    pub(crate) print_setup: Option<crate::print_setup::PrintSetup>,
    pub(crate) expenses_window: Option<crate::expenses_window::ExpensesWindow>,
    pub(crate) resources_by_role: Option<crate::resources_by_role::ByRole>,
    pub(crate) assign_roles: Option<crate::assign_roles::AssignRoles>,
    /// The standard Assign Resources window while open.
    pub(crate) assign_resources: Option<crate::assign_picker::AssignResources>,
    /// The standard Assign Activity Codes window while open.
    pub(crate) assign_activity_codes: Option<crate::assign_activity_codes::AssignActivityCodes>,
    pub(crate) critical_path: Option<crate::activity_critical_path::CriticalPathView>,
    pub(crate) critical_select: Option<u32>,
    pub(crate) global_layout: Option<sam_domain::layouts::ActivityLayout>,
    pub(crate) global_layout_loaded: bool,
    pub(crate) global_layout_window: Option<crate::global_layout_window::GlobalLayoutWindow>,
    pub(crate) global_dictionary_window: Option<crate::global_dictionary_window::GlobalDictionaryWindow>,
    /// The reference's small layout windows (Save Layout As; r17).
    pub(crate) layout_window: Option<crate::layout_windows::LayoutWindow>,
    /// The workspace's enterprise lists, read once for the project dialogs that merge them in; None until
    /// read and after the lists change.
    pub(crate) workspace_lists_cache: Option<std::sync::Arc<sam_domain::global_dictionaries::GlobalDictionaries>>,
    /// Enterprise > External Applications.
    pub(crate) external_applications: Option<crate::compat_windows::ExternalApplications>,
    pub(crate) featviews: crate::featviews::State,
    /// Open projects another program saved since this window read them (outside_saves.rs).
    pub(crate) outside_saves: crate::outside_saves::Watch,
    /// What the log follows, and the strip that offers to report a crash or a stall (problem_report.rs).
    pub(crate) problem: crate::problem_report::Watch,
    /// The other people in the open shared project (live_ui.rs).
    pub(crate) live: crate::live_ui::Live,
    /// What the Changes tab of the Activity Details has read of the open shared project (history_ui.rs).
    pub(crate) activity_changes: Option<Box<crate::history_ui::History>>,
    /// The exercises of a class, on a server that has some (exercises_ui.rs).
    pub(crate) exercises: crate::exercises_ui::Known,
    /// The questions sent to the site from the open project (progress_links_ui.rs).
    pub(crate) progress_links: crate::progress_links_ui::Known,
    /// A project's link that is being opened, and the one this window visits without a sign-in (share_ui.rs).
    pub(crate) following_link: Option<crate::share_ui::Following>,
    pub(crate) visited: Option<String>,
    pub layout_preview: Option<sam_domain::layouts::ActivityLayout>,
    /// Whether the open project came from a file of Microsoft Project, by the fingerprint of the file it keeps (layouts.rs).
    pub(crate) project_origin: std::cell::RefCell<Option<(String, bool)>>,
    /// The Projects window's chart as View > Bars or Time Scale last applied it there; None: the shown
    /// Projects layout's chart, else the standard.
    pub projects_chart_preview: Option<sam_domain::projects_chart::ProjectsChart>,
    pub quick_find: String,
    pub schedule_view: crate::layouts::ScheduleView,
    pub toolbar_visible: [bool; 20],
    /// Window tabs and tab groups of the main window frame (INTERFACE-027).
    pub(crate) frame: crate::frame_tabs::FrameTabs,
    /// Ctrl+F or Edit > Find: focus the quick-find field on the next draw.
    pub focus_find: bool,
    pub find_scroll_to: Option<String>,
    /// In the browser: a laptop's page is low under the browser's own bars, so a low window gives the schedule its room first
    /// (one row of toolbars, and the details' tabs alone until an activity is chosen).
    pub(crate) saves_height: bool,
    /// The window is a phone's, and whether the details stand under its schedule (phone.rs).
    pub(crate) phone: bool,
    pub(crate) phone_details: bool,
    /// The details showed only their tabs in the last frame.
    details_waited: bool,
    pub step_draft: crate::steps_ui::StepDraft,
    pub notebook_draft: crate::notebook_ui::NotebookDraft,
    pub issue_draft: Option<crate::issue_draft::IssueDraft>,
    pub issues_open: bool,
    pub issue_notify: Option<crate::issue_notify_ui::IssueNotify>,
    pub issue_discard: bool,
    pub issue_removal: Option<sam_domain::project_issues::ProjectIssue>,
    pub risk_ui: crate::risk_ui::RiskUi,
    pub thresholds_open: bool,
    pub threshold_draft: Option<crate::threshold_draft::ThresholdDraft>,
    pub threshold_discard: bool,
    pub threshold_removal: Option<sam_domain::thresholds::Threshold>,
    pub threshold_notice: Option<String>,
    /// The reference's Information box (title, text) with OK, over every window until OK (r18: Summarize).
    pub(crate) info_box: Option<(String, String)>,
    /// Risks, Project Issues and Project Thresholds: chosen rows, details tabs and a Delete question.
    pub(crate) docked: crate::docked_views::Docked,
    /// The open Window Analysis (0.3): its report, the chosen window and tab (window_analysis_ui.rs).
    pub(crate) window_analysis: crate::window_analysis_ui::WaState,
    /// Issue Navigator, Issue History, Monitor Thresholds window choice and Project Checker (UI-06).
    pub(crate) control_windows: crate::issue_navigator_ui::ControlWindows,
    pub layout_report:Option<Result<sam_commands::ActivityReport, String>>,
    pub view: View,
    pub selected_resource: String,
    pub(crate) resource_code_filter: crate::enterprise_codes_ui::CodeFilter,
    pub selected_assignment: String,
    /// In-cell editing of the planner tables (cell_edit.rs, table_cells.rs): each table's current cell and editor.
    pub(crate) cells: crate::cell_edit::Cells,
    pub selected: String,
    pub selected_activities: BTreeSet<String>,
    pub selection_anchor: String,
    pub activity_clipboard: Option<sam_commands::ActivityClipboard>,
    /// (project ID, WBS code) of the branch copied in the WBS window.
    pub wbs_clipboard: Option<(String, String)>,
    /// Resources window Cut or Copy: the resource and whether it was cut (resource_clip.rs).
    pub resource_clip: Option<(String, bool)>,
    /// The clipboard's branch was cut: Paste moves it instead of copying it (WBS-3).
    pub wbs_cut: bool,
    pub copy_options_preference: Option<sam_commands::CopyOptions>,
    pub selected_wbs: String,
    pub selected_project: String,
    /// The Projects window's multi-row selection (Ctrl / Shift click, Select All; r8 look); empty or without
    /// `selected_project` means that one row.
    pub selected_projects: BTreeSet<String>,
    pub project_anchor: String,
    pub project_errors: BTreeMap<String, String>,
    pub list_error: Option<String>,
    pub detail: usize,
    pub details_visible: bool,
    /// INTERFACE-010: the bottom layout shows Trace Logic instead of Activity Details.
    pub bottom_trace: bool,
    pub trace_options: sam_commands::trace_logic::Options,
    /// Trace Logic zoom, 0.5 to 2.
    pub trace_zoom: f32,
    /// STRUCTURE-002: the Projects window shows only this portfolio's members (ID, members).
    pub portfolio_filter: Option<(String, BTreeSet<String>)>,
    /// U2: View > Filter By in the Projects window (Cmd::ProjectsFilter's number; 0 shows all projects).
    pub projects_filter: u8,
    /// Projects listed before the Filter By choice (the window header says "showing n of m").
    pub projects_total: usize,
    /// U2: View > Group and Sort by > List shows the projects without their EPS bands (EPS shows them again).
    pub projects_flat: bool,
    /// U2: details tabs hidden through Customize Details, as "<window>/<tab caption>" (this window's session).
    pub hidden_detail_tabs: BTreeSet<String>,
    /// U2: File > Recent Projects, most recently opened first (this window's session, at most four).
    pub recent_projects: Vec<String>,
    /// The project opened last, when it is on a server.
    pub(crate) last_shared: Option<crate::recent_projects::LastShared>,
    /// File > Sign Out (the browser): the running call that ends the session on the company's server.
    #[cfg(target_arch = "wasm32")]
    pub(crate) sign_out_job: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    pub status_visible: bool,
    pub zoom: f32,
    /// Text size and high contrast (INTERFACE-025), saved beside the workspace.
    pub display: crate::accessibility::Settings,
    pub relationship_lines: bool,
    /// The Activities pane shows the Activity Network instead of the table and chart.
    pub network_view: bool,
    /// How large the network is drawn (network_view.rs).
    pub(crate) network_zoom: crate::network_view::Zoom,
    /// Hierarchy chart views of Projects, WBS and Resources (INTERFACE-032).
    pub charts: crate::chart_boxes::ChartState,
    /// The Activities pane shows the Visualizer (swimlanes) instead of the table and chart.
    pub visualizer_view: bool,
    pub chart_visible: bool,
    pub line_numbers: bool,
    pub filter: String,
    pub dialog: Option<Dialog>,
    /// A reviewed change staged by Apply, waiting to open as the Preview dialog.
    pub review_staged: Option<crate::review::Staged>,
    pub dialog_error: Option<String>,
    /// ACTIVITIES-017: Add opens the New Activity wizard (INTERFACE-019's Assistance preference will persist it).
    /// This window's own choice of the wizard; None follows User Preferences > Assistance (persisted).
    pub(crate) use_new_activity_wizard: Option<bool>,
    pub pending: Option<Action>,
    pub message: String,
    pub failure: bool,
    pub source_blocked: bool,
    pub allow_exit: bool,
    /// SAM was asked to close and a window that stood open took it, in this frame (a frame can be drawn twice).
    close_taken: bool,
    pub workspace_path: PathBuf,
    pub(crate) drafts: crate::draft_recovery::Keeper,
    window_title: String,
    /// The Details pane's copy of the open project's document and the change stamp it was copied at.
    details_doc: Option<(u64, std::rc::Rc<sam_domain::workspace::ProjectDocument>)>,
    /// User Preferences > Application > Application Startup Window: shown once, when the first project of
    /// this run opens; a window that is a command (Resource Assignments, Issues...) runs on the next frame.
    pub(crate) startup_window_shown: bool,
    pub(crate) startup_command: Option<Cmd>,
    /// The folded bands of the Projects (EPS) and WBS trees.
    pub(crate) collapsed_tree: BTreeSet<String>,
    /// The Projects window's cut (true) or copied project, waiting for Paste.
    pub(crate) project_clip: Option<(String, bool)>,
    /// The commands of one user action being gathered by `apply_as_one` (edit_rules.rs, rule 2); None otherwise.
    pub(crate) edit_group: Option<Vec<Command>>,
    /// `sessions_stamp` when the views last read the open projects (edit_rules.rs, rule 4).
    pub(crate) views_stamp: u64,
    /// Whether the retained file's report blocks calculation, with the change stamp of the project it was read for (r30-speed):
    /// the report reads the whole retained file, so it is read again only after the project changed.
    pub(crate) source_blocked_memo: Option<(u64, bool)>,
    /// The workspace lock that makes the open local project read-only here, as its words (rule 5); read with the rows.
    pub(crate) project_lock_note: Option<String>,
}
/// A browser window lower than this keeps its toolbars to one row (a laptop's is 600 to 750 points high).
const LOW_WINDOW: f32 = 700.;

impl App {
    pub fn new(path: PathBuf) -> Self {
        let mut app = Self {
            xer_export_version: String::new(),
            xer_version_notice: false,
            wizard_finishes: false,
            schd_with_records: true,
            lan: Default::default(),
            store: None,
            shared_currencies: None,
            session: None,
            open_projects: Default::default(),
            projects: Rows::default(),
            planner_profiles: Default::default(),
            planner_project_fields: Default::default(),
            planner_project_creation: Default::default(),
            planner_project_extra: Default::default(),
            workspace_reports: Vec::new(),
            planner_code_types: Vec::new(),
            projects_group_by: None,
            projects_columns: None,
            projects_columns_set: None,
            planner_eps: Default::default(),
            rows: Rows::default(),
            activity_rows: Rows::default(),
            copied_text: None,
            paste_wait: 0,
            collapsed_activity_groups: BTreeSet::new(),
            collapsed_activity_project: String::new(),
            reorganization: Default::default(),
            project_users: None,
            project_users_wait: None,
            stored_images: None,
            print_setup: None,
            expenses_window: None,
            resources_by_role: None,
            assign_roles: None,
            assign_resources: None,
            assign_activity_codes: None,
            critical_path: None,
            critical_select: None,
            global_layout: None,
            global_layout_loaded: false,
            global_layout_window: None,
            global_dictionary_window: None,
            layout_window: None,
            workspace_lists_cache: None,
            external_applications: None,
            featviews: Default::default(),
            outside_saves: Default::default(),
            problem: Default::default(),
            live: Default::default(),
            activity_changes: None,
            exercises: Default::default(),
            progress_links: Default::default(),
            layout_preview: None,
            project_origin: Default::default(),
            projects_chart_preview: None,
            quick_find: String::new(),
            schedule_view: Default::default(),
            toolbar_visible: crate::menus::TOOLBAR_DEFAULTS,
            frame: Default::default(),
            focus_find: false,
            find_scroll_to: None,
            saves_height: crate::menus::browser(),
            phone: false,
            phone_details: false,
            details_waited: false,
            step_draft: Default::default(),
            notebook_draft: Default::default(),
            issue_draft: None,
            issues_open: false,
            issue_notify: None,
            issue_discard: false,
            issue_removal: None,
            risk_ui: Default::default(),
            thresholds_open: false,
            threshold_draft: None,
            threshold_discard: false,
            threshold_removal: None,
            threshold_notice: None,
            info_box: None,
            docked: Default::default(),
            window_analysis: Default::default(),
            control_windows: Default::default(),
            layout_report: None,
            selected_resource: String::new(),
            resource_code_filter: Default::default(),
            selected_assignment: String::new(),
            cells: Default::default(),
            view: View::Projects,
            selected: String::new(),
            selected_activities: BTreeSet::new(),
            selection_anchor: String::new(),
            activity_clipboard: None,
            wbs_clipboard: None,
            resource_clip: None,
            wbs_cut: false,
            copy_options_preference: None,
            selected_wbs: "ROOT".into(),
            selected_project: String::new(),
            selected_projects: BTreeSet::new(),
            project_anchor: String::new(),
            project_errors: BTreeMap::new(),
            list_error: None,
            detail: crate::menus::detail_index(Pane::Activities, crate::menus::Body::General),
            details_visible: true,
            bottom_trace: false,
            trace_options: Default::default(),
            trace_zoom: 1.0,
            portfolio_filter: None,
            projects_filter: 0,
            projects_total: 0,
            projects_flat: false,
            hidden_detail_tabs: crate::menu_commands::compat_hidden_detail_tabs(),
            recent_projects: Vec::new(),
            last_shared: None,
            #[cfg(target_arch = "wasm32")]
            sign_out_job: None,
            following_link: None,
            visited: None,
            status_visible: crate::frame_tabs::load_status_visible(&path),
            zoom: 1.,
            display: crate::accessibility::load(&path),
            relationship_lines: false,
            network_view: false,
            network_zoom: Default::default(),
            charts: Default::default(),
            visualizer_view: false,
            chart_visible: true,
            line_numbers: false,
            filter: String::new(),
            dialog: None,
            review_staged: None,
            dialog_error: None,
            use_new_activity_wizard: None,
            pending: None,
            // In the browser projects live on the company's server: File > New is a local workspace's command there.
            message: if cfg!(target_arch = "wasm32") { "Open a project, or create one, in File → Open Project…" } else { "Create a project with File → New, or open a saved project." }.into(),
            failure: false,
            source_blocked: false,
            allow_exit: false,
            close_taken: false,
            workspace_path: path.clone(),
            drafts: Default::default(),
            window_title: String::new(),
            details_doc: None,
            startup_window_shown: false,
            startup_command: None,
            collapsed_tree: BTreeSet::new(),
            project_clip: None,
            edit_group: None,
            views_stamp: 0,
            source_blocked_memo: None,
            project_lock_note: None,
        };
        let result = (|| {
            if !path.exists() {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                let mut created = Workspace::create(&path)?;
                // delivers global changes with a new database.
                created.seed_delivered_global_changes()?;
                app.store = Some(created);
            } else {
                app.store = Some(Workspace::open(&path)?);
            }
            if let Some(store) = app.store.as_ref() { crate::rate_display::refresh_from(store); }
            // File > Recent Projects as the user left it in this workspace.
            app.recent_projects = crate::recent_projects::load(&path);
            #[cfg(not(target_arch = "wasm32"))]
            { app.last_shared = crate::recent_projects::last_shared(); }
            app.refresh_projects()
        })();
        if let Err(e) = result {
            // In the browser having no local workspace is normal, not a failure: the Sign In is already on screen.
            #[cfg(target_arch = "wasm32")]
            let normal = sam_storage::is_no_workspace(&e);
            #[cfg(not(target_arch = "wasm32"))]
            let normal = false;
            if !normal {
                app.report(Err(e));
            }
        }
        app
    }
    fn can_view_retained_activity_fields(&self) -> bool {
        self.lan.project_view().is_none()
            && self.session.as_ref()
.is_some_and(|session| session.document().source_xer.is_some())
    }
    pub fn open_dialog(&mut self, dialog: Dialog) {
        #[cfg(not(target_arch = "wasm32"))]
        let dialog = if matches!(dialog, Dialog::OpenProject) { self.open_project_window() } else { dialog };
        if self.lan.busy() {
            self.report(Err("A shared workspace request is still running.".into()));
            return;
        }
        if let Err(e) = self.require_modal_drafts_saved() { self.report(Err(e)); return; }
        let shared_baseline_dialog = self.session.is_some() && matches!(&dialog,
            Dialog::Baselines { .. } | Dialog::AssignBaselines { .. }
            | Dialog::BaselineComparison { .. } | Dialog::PlannedValue { .. }
);
        // File imports into the shared server (Import..., and the codes and thresholds of an XER or XML): their windows and
        // the review of what they read are open to a shared project, in the browser and on the desktop alike.
        let browser_import_dialog = matches!(&dialog,
            Dialog::ImportXer { .. } | Dialog::ImportXml { .. } | Dialog::ReviewedSharedCompatImport { .. }
            | Dialog::File { action: FileAction::ImportCodesXer | FileAction::ImportCodesXml | FileAction::ImportThresholdsXer, .. }
);
        if self.lan.active() && !shared_baseline_dialog && !browser_import_dialog && !matches!(&dialog,
            Dialog::OpenShared { .. } | Dialog::SharedDuration { .. } | Dialog::SharedSchedule { .. } | Dialog::SharedOptions { .. }
            | Dialog::NewProject { .. } | Dialog::PlannerLayouts(_) | Dialog::PlannerPrint { .. }
            | Dialog::CustomizeDetails { .. }
            | Dialog::SharedEps(_) | Dialog::CompanyCodes(_) | Dialog::Timesheets(_) | Dialog::AiAgent(_)
            | Dialog::Layouts { .. }
            // What the table shows is a person's own view (their layouts are on the server); deleting, the WBS form and Paste Branch
            // send one Preview to the server's routes; Window Analysis and the OBS files read, or have their own server review.
            // The menu items were on and these windows refused (29 Dec 2026; shared_records_headless.rs presses every item).
            | Dialog::Columns { .. } | Dialog::Filters { .. } | Dialog::FilterEdit { .. } | Dialog::CollapseTo { .. }
            | Dialog::Delete { .. } | Dialog::Wbs { .. } | Dialog::WbsPaste { .. }
            | Dialog::WindowAnalysisWizard(_) | Dialog::WindowAnalyses(_) | Dialog::WindowAnalysisNote(_) | Dialog::WindowAnalysisExport(_)
            | Dialog::File { action: FileAction::ImportObsXer | FileAction::ImportObsXml, .. } | Dialog::ReviewedObsImport { .. }
            | Dialog::ViewBars { .. } | Dialog::ViewTimeScale { .. } | Dialog::ViewTableFont { .. }
            | Dialog::Accounts(_)
            | Dialog::AdminPreferences(_)
            | Dialog::UserPreferences(_) | Dialog::MailSettings(_)
            | Dialog::Currencies(_)
            | Dialog::AdminCategories(_) | Dialog::FundingDictionary(_) | Dialog::CompanyCalendars(_) | Dialog::WorkspaceAdmin(_) | Dialog::ScheduleComparison(_) | Dialog::CircularRelationships(_) | Dialog::DrivingPath(_) | Dialog::Portfolios(_) | Dialog::Obs(_) | Dialog::ReviewedObsDirectory { .. } | Dialog::GlobalSecurity(_) | Dialog::ExchangeTemplates(_) | Dialog::Jobs(_)
            | Dialog::ProjectAccess(_) | Dialog::BringDatabase(_)
            | Dialog::ProjectCopyDelete(_) | Dialog::WorkOffline(_) | Dialog::RecordMerge(_) | Dialog::LdapSettings(_) | Dialog::LdapSignIn(_) | Dialog::Reflections(_) | Dialog::GlobalChangeRules(_) | Dialog::SendProject(_)
            | Dialog::ProjectCopyDelete(_)
            | Dialog::DefaultProject(_)
            | Dialog::GroupSchedule(_)
            | Dialog::GroupLevel(_)
            | Dialog::CopyActivityOptions { .. } | Dialog::RenumberActivities { .. } | Dialog::DuplicateActivityIds { .. }
            | Dialog::Resource { .. } | Dialog::DeleteResource { .. } | Dialog::ResourceCapacity { .. } | Dialog::ResourceShifts { .. } | Dialog::Material { .. }
            | Dialog::DatedPrices { .. } | Dialog::AssignResourceCalendar { .. } | Dialog::Assignment { .. }
            | Dialog::RemoveAssignment { .. } | Dialog::AssignmentFixedRate { .. } | Dialog::AssignmentPricing { .. } | Dialog::AssignmentDistribution { .. } | Dialog::PrimaryResource { .. } | Dialog::RecalculateAssignmentCosts { .. }
            | Dialog::Expense { .. } | Dialog::RemoveExpense { .. } | Dialog::ExpenseCategories { .. } | Dialog::CostAccounts { .. } | Dialog::Roles { .. }
            | Dialog::Finance { .. } | Dialog::Summarize { .. }
            | Dialog::WbsEarnedValue(_)
            | Dialog::Progress { .. } | Dialog::ApplyActuals { .. } | Dialog::UpdateProgress { .. }
            | Dialog::History { .. } | Dialog::GlobalChangeFile { .. } | Dialog::GlobalNames { .. } | Dialog::TopDown { .. } | Dialog::Tracking { .. } | Dialog::ReportWizard { .. }
            | Dialog::ActivityCodes { .. } | Dialog::ActivityCodeAssignment { .. } | Dialog::AssignmentCodes { .. } | Dialog::EnterpriseCodes { .. } | Dialog::FindReplace { .. } | Dialog::SpellCheck { .. } | Dialog::Find { .. } | Dialog::StepTemplates { .. }
            | Dialog::ActivityFields { .. }
            | Dialog::Link { .. } | Dialog::DateConstraint(_) | Dialog::AssignCalendar { .. } | Dialog::AssignWbs { .. } | Dialog::Calendar { .. }
            | Dialog::NewActivityWizard { .. }
            // UI-02: relationships and steps use the activity-network route, merge/delete the WBS route.
            | Dialog::LinkPicker(_) | Dialog::WbsMergeDelete(_) | Dialog::WbsCategoryPicker(_) | Dialog::SelectByWbs(_) | Dialog::StepTemplatePicker(_)
            | Dialog::WorkProducts(_)
            | Dialog::CurveDictionary { .. }
            | Dialog::Unsaved | Dialog::About | Dialog::SourceReport { .. }
            | Dialog::Formats(_) | Dialog::FileWizard(_)
            | Dialog::Unsaved | Dialog::About | Dialog::ProblemReport(_) | Dialog::Help(_) | Dialog::WhatsNew | Dialog::SourceReport { .. }
            // ADMINISTRATION-003: Project Details through the project-record route, and the
            // read-only reports, which only read the open project.
            | Dialog::ProjectFields { .. }
            | Dialog::ActivityReport { .. } | Dialog::Print { .. } | Dialog::PageSetup { .. } | Dialog::PrintPreview { .. } | Dialog::ExpenseReport { .. } | Dialog::EarnedCost { .. }
            | Dialog::ResourceUsage { .. } | Dialog::UsageGrid { .. } | Dialog::UsageProfile { .. } | Dialog::CheckSchedule { .. } | Dialog::CheckScheduleReport { .. } | Dialog::ProjectChecker(_)
            // 0.4: Schedule Health, Schedule Reports, the Submission Pack and Time Impact Analysis only read the open project
            // (their own records are the team's, on the server: App::record_store); the progress sheet's export only reads
            // it and its import sends one Preview through the activity route (4 Dec 2026).
            | Dialog::ScheduleHealth(_) | Dialog::HealthMark(_) | Dialog::HealthExport(_) | Dialog::ScheduleReports(_) | Dialog::ReportPreview(_)
            | Dialog::SubmissionPack(_) | Dialog::PackBuilt(_) | Dialog::TimeImpact(_) | Dialog::TimeImpactResult(_) | Dialog::ProgressExport(_)
            | Dialog::ProgressImport(_) | Dialog::PasteRows(_) | Dialog::ProgressLinks(_)
            // A shared project's own file exports (XER, XML, CSV,.sam.json) read only the open project, written from its saved
            // version (browser walkthrough 2, W5; desktop and browser alike).
            | Dialog::File { action: FileAction::ExportSam | FileAction::ExportCsv | FileAction::ExportXer | FileAction::ExportXml, .. }
            // The shared server's own windows (design\0.4\SHARED-SERVER.md, end test pass): signing in and changing one's
            // own password belong to a shared project above all.
            | Dialog::SignIn(_) | Dialog::ChangePassword(_) | Dialog::Share(_) | Dialog::ProjectHistory(_) | Dialog::Exercises(_)
) && !(matches!(&dialog, Dialog::ActivityFields { .. })
            && self.can_view_retained_activity_fields()) {
            self.report(Err("This dialog is unavailable for a shared project.".into()));
            return;
        }
        if self.lan.active() && !self.lan.can_edit() && matches!(&dialog,
            Dialog::Resource { .. } | Dialog::DeleteResource { .. } | Dialog::ResourceCapacity { .. } | Dialog::ResourceShifts { .. } | Dialog::Material { .. }
            | Dialog::DatedPrices { .. } | Dialog::AssignResourceCalendar { .. } | Dialog::Assignment { .. }
            | Dialog::RemoveAssignment { .. } | Dialog::AssignmentFixedRate { .. } | Dialog::AssignmentPricing { .. } | Dialog::AssignmentDistribution { .. } | Dialog::PrimaryResource { .. } | Dialog::RecalculateAssignmentCosts { .. }
            | Dialog::Expense { .. } | Dialog::RemoveExpense { .. } | Dialog::ExpenseCategories { .. } | Dialog::CostAccounts { .. } | Dialog::Roles { .. }
            | Dialog::Progress { .. } | Dialog::ApplyActuals { .. } | Dialog::UpdateProgress { .. }
            // B21 CODES-3 made activity code assignment a shared edit; a Viewer is refused before the editor opens.
            | Dialog::ActivityCodeAssignment { .. }
) {
            self.report(Err("Shared editing is not available. Refresh to check access.".into()));
            return;
        }
        self.dialog_error = None;
        self.dialog = Some(dialog);
    }
    pub fn report(&mut self, result: Result<String, String>) {
        match result {
            Ok(s) => {
                if let Some(staged) = self.review_staged.as_mut() {
                    // The change is only staged: say so, and keep the finished wording for Confirm.
                    staged.done.get_or_insert(s);
                    self.message = "Review the change. Nothing changes until you Confirm.".into();
                } else if self.lan.has_queued_change() {
                    // A shared change waits for the server's Preview: nothing is saved by it.
                    self.message = "Reading the shared preview…".into();
                } else {
                    self.message = s;
                }
                self.failure = false;
            }
            Err(e) => {
                self.message = e;
                self.failure = true;
            }
        }
    }
    pub(crate) fn undo_redo(&mut self, redo: bool) {
        // A shared project's changes are committed on the server one Preview at a time; its downloaded revision has no
        // local history to step back through (Edit > Undo is greyed there; Ctrl+Z reaches this too). edit_rules.rs rule 5.
        if self.lan.active() {
            self.report(Err("Undo and Redo are not available in a shared project: each change is committed on the server through its own Preview.".into()));
            return;
        }
        if let Err(e) = self.require_project_editable() { self.report(Err(e)); return; }
        if let Err(e) = self.require_modal_drafts_saved() { self.report(Err(e)); return; }
        if self.issue_draft_changed() {
            self.report(Err("Save or discard the issue you are editing before Undo or Redo.".into()));
            return;
        }
        if self.risk_draft_changed() {
            self.report(Err("Save or discard the risk you are editing before Undo or Redo.".into()));
            return;
        }
        if self.notebook_draft.has_changes() {
            self.report(Err("Save or discard the notebook entry you are editing before Undo or Redo.".into()));
            return;
        }
        if self.step_draft.has_changes() {
            self.report(Err("Save or discard the step you are editing before Undo or Redo.".into()));
            return;
        }
        let previous_wbs = self.session.as_ref().and_then(|s| {
            s.document().input.activities.iter().find(|a| a.id == self.selected).map(|a| a.wbs.clone())
        });
        let changed = self
.session
.as_mut()
.is_some_and(|s| if redo { s.redo() } else { s.undo() });
        if changed {
            self.step_draft = Default::default();
            self.notebook_draft = Default::default();
            if previous_wbs.as_ref() == Some(&self.selected_wbs) {
                if let Some(wbs) = self.session.as_ref().and_then(|s| {
                    s.document().input.activities.iter().find(|a| a.id == self.selected).map(|a| a.wbs.clone())
                }) {
                    self.selected_wbs = wbs;
                }
            }
            self.layout_preview = None;
            self.report(Ok(if redo { "Redone" } else { "Undone" }.into()));
            self.refresh_rows();
        }
    }
    pub fn refresh_rows(&mut self) {
        self.sign_prints();
        let probe = crate::probe::span("refresh: selection check");
        if let Some(session) = &self.session {
            if !self.selected_activities.is_empty() {
                let known: std::collections::HashSet<&str> = session.document().input.activities.iter().map(|a| a.id.as_str()).collect();
                self.selected_activities.retain(|id| known.contains(id.as_str()));
            }
        } else { self.selected_activities.clear(); self.selection_anchor.clear(); }
        drop(probe);
        let probe = crate::probe::span("refresh: source report");
        self.source_blocked = match (&self.session, self.source_blocked_memo) {
            (Some(s), Some((stamp, blocked))) if stamp == s.change_stamp() => blocked,
            (Some(s), _) => {
                let blocked = sam_commands::source_blocks_schedule(s.document());
                self.source_blocked_memo = Some((s.change_stamp(), blocked));
                blocked
            }
            (None, _) => false,
        };
        drop(probe);
        let probe = crate::probe::span("refresh: rows from state");
        self.rows = self
.session
.as_ref()
.map(|s| gantt::from_state(s.state()))
.unwrap_or_default();
        drop(probe);
        // The windows that hold what they show read it again when a project changed since they last did (edit_rules.rs
        // rule 4), before the layout reads the critical-path view.
        let stamp = self.sessions_stamp();
        let probe = crate::probe::span("refresh: critical path, expenses, project row");
        if stamp != self.views_stamp {
            self.refresh_critical_path();
            self.refresh_expenses_window();
        }
        self.update_open_project_row();
        drop(probe);
        let probe = crate::probe::span("refresh: layout (whole)");
        self.refresh_layout();
        drop(probe);
        // The views now show the projects as they are (rule 4), with the lock read-only note (rule 5).
        self.project_lock_note = self.local_lock_note();
        self.views_stamp = stamp;
    }
    pub(crate) fn update_open_project_row(&mut self) {
        for s in self.open_projects.other.values().filter(|_| self.lan.group_active())
.chain(self.session.iter())
        {
            let d = s.document();
            let finish = s.scheduled_finish().unwrap_or_default().to_owned();
            let row = Row {
                estimates: Default::default(),
                id: d.input.project.id.clone(),
                name: d.name.clone(),
                duration: "\u{2014}".into(),
                start: d.input.project.planned_start.clone(),
                finish,
                group: false,
                depth: 1,
                critical: false,
                milestone: false,
                actual_start: false,
                actual_finish: false,
                remaining_start: String::new(),
                total_float: crate::gantt::FloatValue::Hidden,
            };
            if let Some(existing) = self
.projects
.items
.iter_mut()
.find(|r| !r.group && r.id == row.id)
            {
                let depth = existing.depth;
                *existing = row;
                existing.depth = depth;
            } else {
                self.projects.items.push(row);
            }
            self.projects.data_date = d.input.project.data_date.clone();
        }
        let start = self
.projects
.items
.iter()
.filter(|r| !r.group && !r.start.is_empty())
.map(|r| r.start.clone())
.min()
.unwrap_or_default();
        let finish = self
.projects
.items
.iter()
.filter(|r| !r.group && !r.finish.is_empty())
.map(|r| r.finish.clone())
.max()
.unwrap_or_default();
        if let Some(root) = self.projects.items.iter_mut().find(|r| r.group) {
            root.start = start;
            root.finish = finish;
        }
    }
    pub fn refresh_projects(&mut self) -> Result<(), String> {
        // Clear the old workspace list before any fallible operation.
        self.projects = Rows::default();
        self.planner_project_fields.clear();
        self.planner_project_creation.clear();
        self.planner_project_extra.clear();
        self.workspace_reports.clear();
        self.planner_eps = Default::default();
        self.project_errors.clear();
        self.list_error = None;
        // The browser try-out has no workspace to list: the Projects window shows the projects it holds in memory.
        if self.lan.active() || crate::app::in_tryout() {
            self.update_open_project_row();
            return Ok(());
        }
        let mut rows = Rows::default();
        rows.items.push(Row {
            estimates: Default::default(),
            id: "Enterprise".into(),
            name: "All Initiatives".into(),
            duration: String::new(),
            start: String::new(),
            finish: String::new(),
            group: true,
            depth: 0,
            critical: false,
            milestone: false,
            actual_start: false,
            actual_finish: false,
            remaining_start: String::new(),
            total_float: crate::gantt::FloatValue::Hidden,
        });
        let mut code_types: Vec<String> = Vec::new();
        if let Some(store) = &self.store {
            let creation_dates = store.local_project_creation_dates()?;
            // The OBS names the Projects window's Responsible Manager column; a workspace without one shows IDs.
            let obs = store.obs().ok();
            let summaries = match store.list() {
                Ok(p) => p,
                Err(e) => {
                    self.list_error = Some(e.clone());
                    return Err(e);
                }
            };
            for p in summaries {
                let stored;
                let session = if let Some(open) = self.open_projects.other.get(&p.id) {
                    Ok(open)
                } else {
                    stored = Session::open(store, &p.id);
                    stored.as_ref()
                };
                let checked_out = store.project_lock(&p.id).ok().flatten().is_some_and(|l| l.kind == sam_storage::locks::LockKind::CheckedOut);
                // ADMINISTRATION-004: a lock shows in the Projects list's status column.
                let lock = store.project_lock(&p.id).ok().flatten().map(|l| format!(
                    "{} by {}",
                    if l.kind == sam_storage::locks::LockKind::CheckedOut { "Checked out" } else { "Exclusive" },
                    l.holder
));
                let (start, finish, status) = match session {
                    Ok(s) => {
                        self.planner_project_fields.insert(p.id.clone(), s.document().input.project.clone());
                        let doc = s.document();
                        // The original file names the project by the ID it had there.
                        let creation = sam_commands::lan::project_creation(
                            doc.source_project_code(), doc.original_source_xer.as_ref(), doc.source_xer.as_ref(),
).unwrap_or_else(|| sam_domain::planner_profiles::ProjectCreation::from_source(
                            None, creation_dates.get(&p.id).map(String::as_str),
));
                        self.planner_project_creation.insert(p.id.clone(), creation);
                        let mut extra = crate::planner_table::ProjectExtra::of(s, obs.as_ref());
                        extra.checkout = if checked_out { "Checked Out" } else { "Checked In" }.into();
                        for name in crate::planner_table::project_code_types(s.document()) {
                            if !code_types.contains(&name) { code_types.push(name); }
                        }
                        self.planner_project_extra.insert(p.id.clone(), extra);
                        self.workspace_reports.extend(crate::enterprise_views::WorkspaceReport::of(&p.id, s.report_definitions()));
                        // The standard Summary bar: the stored summary's project start to finish, when the project has
                        // one (Tools > Summarize Project); drawn through the chart's Project baseline span slot.
                        if let Some(span) = summarized_span(s) {
                            rows.baselines.insert(p.id.clone(), span);
                        }
                        (
                            s.document().input.project.planned_start.clone(),
                            s.scheduled_finish().unwrap_or_default().to_owned(),
                            lock.unwrap_or_else(|| "\u{2014}".to_owned()),
)
                    }
                    Err(e) => {
                        self.project_errors.insert(p.id.clone(), e.clone());
                        (String::new(), String::new(), "Unavailable".to_owned())
                    }
                };
                rows.items.push(Row {
                    estimates: Default::default(),
                    id: p.id,
                    name: p.name,
                    duration: status,
                    start,
                    finish,
                    group: false,
                    depth: 1,
                    critical: false,
                    milestone: false,
                    actual_start: false,
                    actual_finish: false,
                    remaining_start: String::new(),
                    total_float: crate::gantt::FloatValue::Hidden,
                });
            }
        }
        self.planner_code_types = code_types;
        rows.items[0].start = rows.items[1..]
.iter()
.filter(|r| !r.start.is_empty())
.map(|r| r.start.clone())
.min()
.unwrap_or_default();
        rows.items[0].finish = rows.items[1..]
.iter()
.filter(|r| !r.finish.is_empty())
.map(|r| r.finish.clone())
.max()
.unwrap_or_default();
        rows.data_date = self
.session
.as_ref()
.map(|s| s.document().input.project.data_date.clone())
.unwrap_or_default();
        self.projects = rows;
        // database, so a deleted project's entry goes with it).
        let known: BTreeSet<&str> = self.projects.items.iter().filter(|r| !r.group).map(|r| r.id.as_str()).collect();
        if crate::recent_projects::drop_missing(&mut self.recent_projects, |id| known.contains(id)) {
            crate::recent_projects::save(&self.workspace_path, &self.recent_projects);
        }
        self.update_open_project_row();
        if let Some(store) = &self.store {
            match store.eps_directory() {
                Ok(directory) => {
                    // The top row is the root EPS, under the names it was given.
                    if let Some(top) = self.projects.items.first_mut().filter(|r| r.group && r.depth == 0) {
                        top.id = directory.root_id().to_owned();
                        top.name = directory.root_name().to_owned();
                    }
                    crate::eps_ui::arrange(&mut self.projects.items, &directory);
                    self.planner_eps = directory;
                }
                Err(error) => {
                    self.list_error = Some(error.clone());
                    return Err(error);
                }
            }
        }
        if let Some((_, members)) = &self.portfolio_filter {
            self.projects.items.retain(|r| r.group || members.contains(&r.id));
        }
        let result = self.apply_projects_view_choices();
        self.focus_first_project_row();
        result
    }
    pub fn history_id(&self) -> Option<String> {
        if self.view == View::Projects && !self.selected_project.is_empty() {
            Some(self.selected_project.clone())
        } else {
            self.session
.as_ref()
.map(|s| s.document().input.project.id.clone())
        }
    }
    pub fn dirty(&self) -> bool {
        if self.lan.active() { return self.lan.dirty(); }
        self.session.as_ref().is_some_and(Session::dirty)
            || self.open_projects.other.values().any(Session::dirty)
    }
    pub(crate) fn issue_draft_changed(&self) -> bool {
        self.issue_draft.as_ref().is_some_and(|draft| draft.changed())
    }
    pub(crate) fn project_save_status(&self) -> &'static str {
        match (self.dirty(), self.notebook_draft.has_changes() || self.step_draft.has_changes() || self.issue_draft_changed() || self.risk_draft_changed() || self.threshold_draft_changed() || self.code_assignment_draft_changed() || self.assignment_codes_draft_changed() || self.enterprise_codes_draft_changed() || self.udf_draft_changed()) {
            (true, true) => "Unsaved changes • Unsaved entry",
            (true, false) => "Unsaved changes",
            (false, true) => "Unsaved entry",
            (false, false) => "Saved",
        }
    }
    /// SAM's own project file: a.schd, or the.sam.json of earlier versions when the name asks for it. Returns what was written.
    pub(crate) fn export_sam_project(&self, path: &std::path::Path) -> Result<String, String> {
        self.require_modal_drafts_saved()?;
        if self.issue_draft_changed() {
            return Err("Save or discard the issue you are editing before exporting the SAM project.".into());
        }
        if self.notebook_draft.has_changes() || self.step_draft.has_changes() {
            return Err("Add or replace the notebook entry and step you are editing, or discard them, before exporting the SAM project.".into());
        }
        if sam_commands::schd::is_schd(path) { return self.write_schd(path); }
        crate::dialogs::export_project_file(self.session.as_ref().ok_or_else(|| "No open project".to_owned())?, path).map(|()| format!("Exported {}", path.display()))
    }
    pub fn project_root(&self) -> String {
        self.session
.as_ref()
.and_then(|s| s.document().input.wbs.iter().find(|w| w.parent.is_none()))
.map(|w| w.id.clone())
.unwrap_or_default()
    }
    /// The export of the open project from its stored export base, or None when it does not apply: the
    /// project has unsaved edits, no base belongs to its saved head, or the base was made for other settings.
    pub(crate) fn stored_export_base(
        &self, session: &sam_commands::Session, path: &std::path::Path, date: &str, currency: &str,
        mode: sam_commands::xer_export::Mode, version: &str, obs: Option<&sam_domain::obs::Directory>,
) -> Result<Option<(sam_commands::xer_export::Preview, Vec<u8>)>, String> {
        if mode != sam_commands::xer_export::Mode::Calculated || session.dirty() {
            return Ok(None);
        }
        // A shared project's export base is not in the local workspace (one may be open beside it on the desktop).
        if self.lan.active() {
            return Ok(None);
        }
        let Some(store) = &self.store else { return Ok(None) };
        let project = session.document().input.project.id.clone();
        let mut found = store.export_base(&project)?;
        if found.is_none() && sam_commands::xer_export::wait_for_base_build(store.path(), &project, session.revision()) {
            found = store.export_base(&project)?;
        }
        let Some(base) = found else { return Ok(None) };
        if base.revision != session.revision() {
            return Ok(None);
        }
        sam_commands::xer_export::export_from_base(base, path, date, currency, mode, Some(version), obs)
    }

    /// Builds the calculated XER of the project just saved and stores it, on a thread of its own.
    fn start_export_base_build(&self) {
        let (Some(store), Some(session)) = (&self.store, &self.session) else { return };
        if session.document().source_xer.is_none() || session.state().calculation.is_none() {
            return;
        }
        let (path, id) = (store.path().to_path_buf(), session.document().input.project.id.clone());
        let _pending = sam_commands::xer_export::mark_base_pending(&path, &id, session.revision());
        let _ = std::thread::Builder::new().name("export-base".into()).spawn(move || {
            let _ = sam_commands::xer_export::build_export_base(&path, &id);
        });
    }

    pub fn save(&mut self) -> Result<String, String> {
        // The browser try-out keeps its work in the browser as it goes: Commit is its Save pop-up (tryout.rs).
        #[cfg(target_arch = "wasm32")]
        if crate::tryout::active() {
            crate::tryout::save_requested();
            return Ok(crate::tryout::SAVE_LINE.to_owned());
        }
        if self.lan.busy() { return Err("A shared workspace request is still running.".into()); }
        if self.lan.active() {
            return Err("Use Commit Changes for the shared workspace.".into());
        }
        self.require_modal_drafts_saved()?;
        if self.issue_draft_changed() {
            return Err("Save or discard the issue you are editing before Commit.".into());
        }
        if self.risk_draft_changed() {
            return Err("Save or discard the risk you are editing before Commit.".into());
        }
        if self.notebook_draft.has_changes() {
            return Err("Add or replace the notebook entry you are editing, or discard it, before Commit.".into());
        }
        if self.step_draft.has_changes() {
            return Err("Add or replace the step you are editing, or discard it, before Commit.".into());
        }
        if let Some(session) = self.session.as_ref().filter(|s| sam_commands::project_creation::needs_review(s)) {
            let preview = sam_commands::project_creation::preview(self.store.as_ref().ok_or("No workspace is open")?, session)?;
            self.open_dialog(Dialog::ReviewNewProject(Box::new(preview)));
            return Ok("Review the new project before saving its first revision.".into());
        }
        // A new Project ID waiting for Commit is written on its own.
        let renaming = self.session.as_ref()
.filter(|s| s.revision() > 0 && s.stored_project_id() != s.document().input.project.id)
.map(|s| (s.stored_project_id().to_owned(), s.document().input.project.id.clone()));
        if renaming.is_some() && !self.open_projects.other.is_empty() {
            return Err("Close the other open projects first: a new Project ID is written to every project that names it. Nothing was saved.".into());
        }
        if !self.open_projects.other.is_empty() {
            return self.save_open_projects();
        }
        let s = self.session.as_mut().ok_or("No project is open")?;
        let revision = s.save(self.store.as_mut().ok_or("No workspace is open")?)?;
        let id = s.document().input.project.id.clone();
        self.start_export_base_build();
        if let Some((old, new)) = renaming {
            self.follow_project_rename(&old, &new);
            return Ok(format!("Changes committed: Project ID {old} is now {new}, with every record naming it."));
        }
        // A completed transaction must never be reported as a failed save because
        // another project or a later list read fails. Update this row from the
        // committed session; F5 explicitly reloads the whole workspace.
        self.update_open_project_row();
        self.project_errors.remove(&id);
        self.refresh_layout();
        Ok(format!("Changes committed"))
    }

    pub(crate) fn commit_new_project(&mut self, approved: &str) -> Result<String, String> {
        let revision = sam_commands::project_creation::commit(
            self.store.as_mut().ok_or("No workspace is open")?,
            self.session.as_mut().ok_or("No project is open")?,
            approved,
)?;
        // A new project takes the enterprise default financial period calendar (the CLI's `workspace new` does the same).
        let id = self.session.as_ref().ok_or("No project is open")?.document().input.project.id.clone();
        let store = self.store.as_mut().ok_or("No workspace is open")?;
        if sam_commands::finance_dictionary::seed_default_calendar_in(store, &id)? {
            self.session = Some(Session::open(self.store.as_ref().ok_or("No workspace is open")?, &id)?);
        }
        self.update_open_project_row();
        self.refresh_layout();
        Ok(format!("New project committed"))
    }
    /// An XER read for a reviewed import into the open project (Windows-1252, the standard default), at most 256 MiB.
    fn read_xer(path: &std::path::Path) -> Result<sam_exchange::XerDocument, String> {
        let size = crate::files::len(path).map_err(|e| crate::exchange_formats_ui::read_error(path, &e))?;
        if size > 256 * 1024 * 1024 {
            return Err("The XER is larger than 256 MiB.".into());
        }
        let bytes = crate::files::read(path).map_err(|e| crate::exchange_formats_ui::read_error(path, &e))?;
        sam_exchange::XerDocument::parse_detected(bytes).map(|(document, _)| document)
    }

    /// File > Import Codes from XER… (B31 follow-up): the file's project, resource and role code types, values and
    /// assignments as one reviewed codes edit, staged in Review Changes.
    pub(crate) fn import_codes_xer(&mut self, path: &std::path::Path) -> Result<String, String> {
        let xer = Self::read_xer(path)?;
        self.stage_codes_import(path, &xer)
    }

    pub(crate) fn import_codes_xml(&mut self, path: &std::path::Path) -> Result<String, String> {
        let session = self.session.as_ref().ok_or("Open a project first.")?;
        let bytes = crate::exchange_formats_ui::read_bounded(path, sam_exchange::project_import::MAX_SOURCE_BYTES as u64)?;
        let context = sam_exchange::project_import::ImportContext::from_settings(&session.document().settings);
        let imported = sam_exchange::xml_import::preview(bytes, context)?;
        let source = imported.document.source_xer.ok_or("The XML has no code source projection.")?;
        let xer = sam_exchange::XerDocument::parse(source.bytes, sam_exchange::TextEncoding::Utf8)?;
        self.stage_codes_import(path, &xer)
    }

    fn stage_codes_import(&mut self, path: &std::path::Path, xer: &sam_exchange::XerDocument) -> Result<String, String> {
        let session = self.session.as_ref().ok_or("Open a project first.")?;
        let (request, notes) = sam_commands::structure_codes::request_from_xer(session.document(), xer, session.revision())?;
        let count = request.changes.len();
        self.apply(Command::EditStructureCodes { changes: request.changes })?;
        Ok(format!("{count} code change(s) from {} ready to review.{}", path.display(), if notes.is_empty() { String::new() } else { format!(" Notes: {}", notes.join("; ")) }))
    }

    /// File > Import OBS from XER…: the XER's OBS elements the workspace (or the shared
    /// server, for an administrator) does not hold yet, added by name path.
    pub(crate) fn import_obs_xer(&self, path: &std::path::Path) -> Result<Dialog, String> {
        let xer = Self::read_xer(path)?;
        let current = crate::obs_ui::load(self)?;
        let (change, notes) = sam_commands::obs_xer::change_from_xer(&current, &xer).map_err(|e| e.to_string())?;
        self.review_obs_directory(&current, change, notes)
    }

    /// File > Import OBS from XML….
    pub(crate) fn import_obs_xml(&self, path: &std::path::Path) -> Result<Dialog, String> {
        let size = crate::files::len(path).map_err(|e| crate::exchange_formats_ui::read_error(path, &e))?;
        if size > 256 * 1024 * 1024 {
            return Err("The XML is larger than 256 MiB.".into());
        }
        let bytes = crate::files::read(path).map_err(|e| crate::exchange_formats_ui::read_error(path, &e))?;
        let current = crate::obs_ui::load(self)?;
        let (change, notes) = sam_commands::obs_xer::change_from_xml(&current, bytes).map_err(|e| e.to_string())?;
        self.review_obs_directory(&current, change, notes)
    }

    fn review_obs_directory(
        &self,
        current: &sam_domain::obs::Directory,
        change: sam_domain::obs::Change,
        notes: Vec<String>,
) -> Result<Dialog, String> {
        let preview = if self.lan.active() {
            let (origin, _) = self.lan.target();
            ui_blocking!(sam_lan_client::Client::from_env(&origin)?.preview_obs_import(&change).map_err(|e| e.to_string()))?
        } else {
            sam_commands::obs_xer::preview_import(current, &change)?
        };
        Ok(Dialog::ReviewedObsDirectory { change, notes, preview })
    }

    /// The server a file import goes to: the open shared project's, and in the browser the page's own server once
    /// signed in, so an import can start a team's first project from a file with no project open.
    /// The company server the company-wide windows (Admin Preferences, Categories, Currencies, Units, Funding Sources,
    /// Financial Period Calendars, User Preferences, OBS, Portfolios, Timesheets) read and write: the open shared
    /// project's server, else the one this page or window is signed in to. None means the local workspace.
    pub(crate) fn server_origin(&self) -> Option<String> {
        self.import_server()
    }
    pub(crate) fn import_server(&self) -> Option<String> {
        if self.lan.active() {
            return Some(self.lan.target().0);
        }
        #[cfg(target_arch = "wasm32")]
        {
            let origin = crate::sign_in_ui::fixed_origin(String::new());
            return (!origin.is_empty() && crate::sign_in_ui::signed_in_as(&origin).is_some()).then_some(origin);
        }
        #[allow(unreachable_code)]
        None
    }

    /// The review of a file import into the shared server. `build` reads the file into its request (run once). The
    /// desktop asks the server on the spot; the browser asks as a job and answers `BUSY` until the server has
    /// answered, so the window asks again each frame (`browser_call`).
    pub(crate) fn preview_shared_compat_import_from(
        &self,
        build: impl FnOnce() -> Result<sam_commands::obs_import::FileRequest, String> + 'static,
        replace: bool,
) -> Result<Dialog, String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.preview_shared_compat_import(build()?, replace)
        }
        #[cfg(target_arch = "wasm32")]
        {
            let origin = self.import_server().ok_or("Sign in to the server first.")?;
            let sent_origin = origin.clone();
            let (request, preview) = crate::dialogs::browser_call::call("shared-import-preview", || async move {
                let mut request = build()?;
                let client = sam_lan_client::Client::from_env(&sent_origin)?;
                if replace {
                    let (members, _) = request.members()?;
                    let catalog = client.project_catalog().await.map_err(|e| e.to_string())?;
                    for project in catalog.projects {
                        if members.iter().any(|(_, doc)| doc.input.project.id == project.id) {
                            request.expected_revisions.insert(project.id, project.revision);
                        }
                    }
                }
                let preview = client.preview_compat_import(&request).await.map_err(|e| e.to_string())?;
                Ok((request, preview))
            })?;
            Ok(Dialog::ReviewedSharedCompatImport { origin, request, preview })
        }
    }

    /// r36-A: a project file imported to a shared server. The projects of the file whose ID the server already holds
    /// are listed for a choice, one by one (replace or add as a copy); a file with none goes straight to the server's
    /// Preview. A workbook never takes copies, so it keeps `preview_shared_compat_import`. `build` reads the file into its
    /// request (run once); in the browser the server is asked as a job, which answers `BUSY` until it is done.
    pub(crate) fn begin_shared_compat_import(
        &self,
        build: impl FnOnce() -> Result<sam_commands::obs_import::FileRequest, String> + 'static,
) -> Result<Dialog, String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let request = build()?;
            let (origin, _) = self.lan.target();
            let client = sam_lan_client::Client::from_env(&origin)?;
            let file_ids = Self::shared_import_ids(&request)?;
            let catalog = client.project_catalog().map_err(|e| e.to_string())?;
            let (held, stored) = Self::held_on_server(&file_ids, &catalog);
            if held.is_empty() {
                return self.finish_shared_compat_import(request, &held, &Default::default());
            }
            let copies = held.keys().cloned().collect();
            Ok(Dialog::SharedImportChoices { request, file_ids, held, stored, copies })
        }
        #[cfg(target_arch = "wasm32")]
        {
            let origin = self.import_server().ok_or("Sign in to the server first.")?;
            let sent_origin = origin.clone();
            let (request, file_ids, held, stored, preview) = crate::dialogs::browser_call::call("shared-import-preview", || async move {
                let request = build()?;
                let client = sam_lan_client::Client::from_env(&sent_origin)?;
                let file_ids = Self::shared_import_ids(&request)?;
                let catalog = client.project_catalog().await.map_err(|e| e.to_string())?;
                let (held, stored) = Self::held_on_server(&file_ids, &catalog);
                let preview = if held.is_empty() {
                    Some(client.preview_compat_import(&request).await.map_err(|e| e.to_string())?)
                } else {
                    None
                };
                Ok((request, file_ids, held, stored, preview))
            })?;
            if let Some(preview) = preview {
                return Ok(Dialog::ReviewedSharedCompatImport { origin, request, preview });
            }
            let copies = held.keys().cloned().collect();
            Ok(Dialog::SharedImportChoices { request, file_ids, held, stored, copies })
        }
    }

    fn shared_import_ids(request: &sam_commands::obs_import::FileRequest) -> Result<Vec<String>, String> {
        Ok(request.members()?.0.into_iter().map(|(_, doc)| doc.input.project.id).collect())
    }

    /// The file's projects the server holds (with their stored revision) and every project ID it holds.
    fn held_on_server(
        file_ids: &[String],
        catalog: &sam_commands::lan::ProjectCatalog,
) -> (std::collections::BTreeMap<String, i64>, std::collections::BTreeSet<String>) {
        (
            catalog.projects.iter().filter(|p| file_ids.contains(&p.id)).map(|p| (p.id.clone(), p.revision)).collect(),
            catalog.projects.iter().map(|p| p.id.clone()).collect(),
)
    }

    /// The request with each held project either replaced (its stored revision) or added as a copy, then the server's
    /// Preview. One request carries both; the server renames the copies and replaces the others in one transaction.
    pub(crate) fn finish_shared_compat_import(
        &self,
        mut request: sam_commands::obs_import::FileRequest,
        held: &std::collections::BTreeMap<String, i64>,
        copies: &std::collections::BTreeSet<String>,
) -> Result<Dialog, String> {
        request.expected_revisions = held.iter().filter(|(id, _)| !copies.contains(*id)).map(|(id, r)| (id.clone(), *r)).collect();
        request.new_copies = held.keys().filter(|id| copies.contains(*id)).cloned().collect();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (origin, _) = self.lan.target();
            let client = sam_lan_client::Client::from_env(&origin)?;
            let preview = client.preview_compat_import(&request).map_err(|e| e.to_string())?;
            Ok(Dialog::ReviewedSharedCompatImport { origin, request, preview })
        }
        #[cfg(target_arch = "wasm32")]
        {
            let origin = self.import_server().ok_or("Sign in to the server first.")?;
            let sent_origin = origin.clone();
            let (request, preview) = crate::dialogs::browser_call::call("shared-import-choices", || async move {
                let client = sam_lan_client::Client::from_env(&sent_origin)?;
                let preview = client.preview_compat_import(&request).await.map_err(|e| e.to_string())?;
                Ok((request, preview))
            })?;
            Ok(Dialog::ReviewedSharedCompatImport { origin, request, preview })
        }
    }

    /// A workbook import (it never takes copies): with `replace`, each project the server holds is replaced; without it,
    /// a stored ID is refused by the server. Project files go through `begin_shared_compat_import`.
    pub(crate) fn preview_shared_compat_import(
        &self,
        mut request: sam_commands::obs_import::FileRequest,
        replace: bool,
) -> Result<Dialog, String> {
        let (origin, _) = self.lan.target();
        let client = sam_lan_client::Client::from_env(&origin)?;
        if replace {
            let (members, _) = request.members()?;
            let catalog = ui_blocking!([sam_commands::lan::ProjectCatalog] client.project_catalog().map_err(|e| e.to_string()))?;
            for project in catalog.projects {
                if members.iter().any(|(_, doc)| doc.input.project.id == project.id) {
                    request.expected_revisions.insert(project.id, project.revision);
                }
            }
        }
        let preview = ui_blocking!(client.preview_compat_import(&request).map_err(|e| e.to_string()))?;
        Ok(Dialog::ReviewedSharedCompatImport { origin, request, preview })
    }

    pub(crate) fn commit_obs_directory(&mut self, change: &sam_domain::obs::Change, approved: &str) -> Result<String, String> {
        let saved = if self.lan.active() {
            let (origin, _) = self.lan.target();
            ui_blocking!(sam_lan_client::Client::from_env(&origin)?.commit_obs_import(change, approved).map_err(|e| e.to_string()))?
        } else {
            let store = self.store.as_mut().ok_or("No workspace is open")?;
            sam_commands::obs_xer::commit_import(store, change, approved)?
        };
        Ok(format!("Added {} OBS element(s).", change.upsert.len()))
    }

    /// File > Import Thresholds from XER… (B13 follow-up): the file's thresholds as threshold saves, staged in Review
    /// Changes.
    pub(crate) fn import_thresholds_xer(&mut self, path: &std::path::Path) -> Result<String, String> {
        let xer = Self::read_xer(path)?;
        let session = self.session.as_ref().ok_or("Open a project first.")?;
        let (request, notes) = sam_commands::thresholds::request_from_xer(session.document(), &xer, session.revision())?;
        let count = request.changes.len();
        // The file's thresholds are one import: one Review Changes and one Undo step (edit_rules.rs rule 2). Before,
        // each threshold staged its own Preview and each one replaced the one before it unseen.
        let commands = request.changes.into_iter().filter_map(|change| match change {
            sam_commands::thresholds::Change::SaveThreshold { threshold, replace } => Some(Command::SaveThreshold { threshold, replace }),
            _ => None,
        }).collect();
        self.apply_all(commands)?;
        Ok(format!("{count} threshold(s) from {} ready to review.{}", path.display(), if notes.is_empty() { String::new() } else { format!(" Notes: {}", notes.join("; ")) }))
    }

    pub(crate) fn review_resource_changes(&mut self, commands: Vec<Command>) -> Result<(), String> {
        if self.lan.active() {
            return self.queue_shared_resource_changes(commands);
        }
        self.require_modal_drafts_saved()?;
        if let Some(dictionary) = self.currency_dictionary() {
            for command in &commands {
                sam_commands::require_command_currencies(command, &dictionary)?;
            }
        }
        let changes = commands.iter().map(crate::lan::resources::change_of).collect::<Result<Vec<_>, _>>()?;
        let session = self.session.as_ref().ok_or("No project is open")?;
        if let sam_commands::ReviewRoute::Review(preview) = session.review_resource_changes(changes)? {
            self.review_staged = Some(crate::review::Staged {
                preview, done: None, follow: None, shared: false,
            });
        }
        Ok(())
    }

    pub fn apply(&mut self, command: Command) -> Result<(), String> {
        if self.lan.busy() { return Err("A shared workspace request is still running.".into()); }
        // One user action whose commands are being gathered (apply_as_one): this one joins it (edit_rules.rs, rule 2).
        if let Some(group) = self.edit_group.as_mut() {
            group.push(command);
            return Ok(());
        }
        if self.lan.active() {
            // Each command goes to its shared route's own Preview (edit_rules.rs `shared_route`, the one list).
            let route = crate::edit_rules::shared_route(&command);
            return self.queue_shared(route, vec![command]);
        }
        self.apply_local(vec![command])
    }
    pub(crate) fn apply_global_names_preview(&mut self, preview: sam_commands::GlobalNamesPreview) -> Result<(), String> {
        self.require_modal_drafts_saved()?;
        self.require_project_editable()?;
        if self.notebook_draft.has_changes() {
            return Err("Save or discard the notebook entry you are editing before changing activities.".into());
        }
        if self.step_draft.has_changes() {
            return Err("Save or discard the step you are editing before changing activities.".into());
        }
        // A company project: the server stages the same names and the person confirms its Preview.
        if self.lan.active() {
            return self.queue_shared_change(Command::GlobalNames { changes: preview.rows().to_vec() });
        }
        self.session.as_mut().ok_or("No project is open")?.apply_global_names_preview(preview)?;
        self.refresh_rows();
        Ok(())
    }
    pub(crate) fn select_activity(&mut self, id: String) -> bool {
        if let Err(e) = self.require_modal_drafts_saved() { self.report(Err(e)); return false; }
        if self.selected != id {
            if self.notebook_draft.has_changes() {
                self.report(Err("Save or discard the notebook entry you are editing before selecting another activity.".into()));
                return false;
            }
            if self.step_draft.has_changes() {
                self.report(Err("Save or discard the step you are editing before selecting another activity.".into()));
                return false;
            }
            self.step_draft = Default::default();
            self.notebook_draft = Default::default();
            self.selected = id;
            self.selected_activities.clear();
            if !self.selected.is_empty() {self.selected_activities.insert(self.selected.clone());}
            self.selection_anchor = self.selected.clone();
        }
        true
    }
    pub fn request(&mut self, action: Action, ctx: &egui::Context) {
        if self.lan.busy() {
            self.report(Err("A shared workspace request is still running.".into()));
            return;
        }
        if self.lan.active() && matches!(&action, Action::Refresh) {
            self.planner_profiles.refresh_if_idle(ctx);
            if let Err(error) = self.start_shared_refresh(ctx) { self.report(Err(error)); }
            return;
        }
        if let Err(e) = self.require_modal_drafts_saved() { self.report(Err(e)); return; }
        if self.issue_draft_changed() {
            self.report(Err("Save or discard the issue you are editing before changing projects or closing.".into()));
            return;
        }
        if self.notebook_draft.has_changes() {
            self.report(Err("Save or discard the notebook entry you are editing before changing projects or closing.".into()));
            return;
        }
        if let Action::Open(id) = &action
            && self
.session
.as_ref()
.is_some_and(|s| &s.document().input.project.id == id)
        {
            self.selected_project = id.clone();
            self.view = View::Activities;
            self.detail = crate::menus::detail_index(Pane::Activities, crate::menus::Body::General);
            return;
        }
        if self.step_draft.has_changes() {
            self.report(Err("Save or discard the step you are editing before changing projects or closing.".into()));
            return;
        }
        let focus_open = matches!(&action, Action::Open(id) if self.open_projects.other.contains_key(id));
        // The browser try-out keeps every change in this browser as it is made, so nothing is left unsaved to ask about.
        #[cfg(target_arch = "wasm32")]
        let kept_here = crate::tryout::active();
        #[cfg(not(target_arch = "wasm32"))]
        let kept_here = false;
        #[cfg(target_arch = "wasm32")]
        if kept_here && let Action::ImportDocument(document) = &action
            && crate::tryout::ask_before_replacing(self, || crate::tryout::Waiting::Document(document.clone()))
        {
            return;
        }
        if self.dirty() && !focus_open && !kept_here {
            self.pending = Some(action);
            self.open_dialog(Dialog::Unsaved);
        } else {
            let result = self.perform(action, ctx);
            if let Err(e) = result {
                self.report(Err(e));
            }
        }
    }
    pub fn perform(&mut self, action: Action, ctx: &egui::Context) -> Result<(), String> {
        if self.lan.busy() { return Err("A shared workspace request is still running.".into()); }
        let focus_shared_member = matches!(&action, Action::Open(id)
            if self.lan.group_active() && self.open_projects.other.contains_key(id));
        if self.lan.active() && !focus_shared_member
            && !matches!(&action, Action::New | Action::Close | Action::Exit | Action::OpenShared { .. } | Action::OpenSharedGroup { .. })
        {
            return Err("Close the shared project before changing the local workspace.".into());
        }
        self.require_modal_drafts_saved()?;
        if self.issue_draft_changed() {
            return Err("Save or discard the issue you are editing before changing projects or closing.".into());
        }
        if self.risk_draft_changed() {
            return Err("Save or discard the risk you are editing before changing projects or closing.".into());
        }
        if self.threshold_draft_changed() {
            return Err("Save or discard the threshold you are editing before changing projects or closing.".into());
        }
        if self.notebook_draft.has_changes() {
            return Err("Save or discard the notebook entry you are editing before changing projects or closing.".into());
        }
        if self.step_draft.has_changes() {
            return Err("Save or discard the step you are editing before changing projects or closing.".into());
        }
        if self.control_windows.history.is_some() && !self.control_windows.history_note.trim().is_empty() {
            return Err("Add or clear the typed Issue History note before changing projects or closing.".into());
        }
        self.issue_draft = None;
        self.issues_open = false;
        self.issue_discard = false;
        self.issue_removal = None;
        self.reset_risk_ui();
        self.thresholds_open = false;
        self.threshold_draft = None;
        self.threshold_discard = false;
        self.threshold_removal = None;
        self.threshold_notice = None;
        self.docked = Default::default();
        self.control_windows.close_project();
        // The browser try-out holds the open project in memory: choosing it in the Projects window shows its activities.
        if let Action::Open(id) = &action
            && crate::app::in_tryout()
            && self.session.as_ref().is_some_and(|s| s.document().input.project.id == *id)
        {
            self.view = View::Activities;
            self.message = format!("Opened {id}");
            self.failure = false;
            return Ok(());
        }
        match action {
            Action::New => self.open_dialog(Dialog::NewProject {
                wizard: Box::new(crate::new_project_ui::Wizard::new(self, ctx)),
            }),
            Action::Open(id) => {
                let (mut recovered, mut adopted) = (None, None);
                let session = if let Some(session) = self.open_projects.other.remove(&id) {
                    if let Some(active) = self.session.take() {
                        let previous = active.document().input.project.id.clone();
                        self.open_projects.other.insert(previous, active);
                    }
                    session
                } else {
                    // N32 / N33: with Large text data fields on demand on, the project opens with its notebook and
                    // feedback text deferred and refuses every edit and save until it is read whole.
                    let store = self.store.as_ref().ok_or("No workspace")?;
                    let defer = store.user_preferences().is_ok_and(|p| p.settings.application.defer_large_text);
                    let mut session = if defer { Session::open_deferred(store, &id)? } else { Session::open(store, &id)? };
                    self.open_projects = Default::default();
                    if session.deferral().is_some() {
                        // Adopting step templates saves, and recovered drafts replay edits: both wait for the whole read.
                        session
                    } else {
                        adopted = self.adopt_step_templates(&mut session);
                        let (session, note) = crate::draft_recovery::recover_standalone(&self.workspace_path, session);
                        recovered = note;
                        session
                    }
                };
                self.show_local_session(session);
                crate::menu_commands::remember_recent(&mut self.recent_projects, &id);
                crate::recent_projects::save(&self.workspace_path, &self.recent_projects);
                #[cfg(not(target_arch = "wasm32"))]
                { self.last_shared = None; crate::recent_projects::opened(None); }
                self.refresh_projects()?;
                let notes: Vec<String> = [adopted, recovered].into_iter().flatten().collect();
                self.message = if notes.is_empty() { format!("Opened {id}") } else { format!("Opened {id}. {}", notes.join(" ")) };
                self.failure = false;
            }
            Action::OpenTogether(ids) => {
                if ids.len() < 2 {
                    return Err("Select at least two projects to open together".into());
                }
                self.reload_project_group(&ids)?;
                self.open_projects.options_from = ids[0].clone();
                self.refresh_projects()?;
                self.message = format!("Opened {} projects", ids.len());
                self.failure = false;
            }
            Action::OpenShared { origin, id } => {
                #[cfg(target_arch = "wasm32")]
                {
                    let shown = Some(id.as_str()).filter(|id| !id.is_empty());
                    crate::browser_storage::keep_project(shown);
                    crate::browser_storage::show_address(&origin, shown, self.visited.is_some());
                }
                self.start_shared_open(origin, id, ctx)?
            }
            Action::OpenTarget { origin, target } => self.open_target(origin, target, ctx)?,
            Action::OpenSharedGroup { origin, ids } => self.start_shared_group_open(origin, ids, ctx)?,
            Action::Recover(id, revision) => {
                let store = self.store.as_ref().ok_or("No workspace")?;
                // Restoring a revision into the working copy is an edit of that project (edit_rules.rs rule 5).
                store.require_local_project_writable(&id).map_err(|refusal| format!("{refusal} Nothing was changed."))?;
                if self
.session
.as_ref()
.is_some_and(|s| s.document().input.project.id == id)
                    && store.load(&id).is_ok()
                {
                    self.session
.as_mut()
.ok_or("No open project")?
.restore(store, revision)?;
                } else {
                    self.session = Some(Session::recover(store, &id, revision)?);
                }
                self.open_projects = Default::default();
                self.step_draft = Default::default();
                self.notebook_draft = Default::default();
                self.selected_project = id;
                self.layout_preview = None;
                self.quick_find.clear();
                self.selected.clear();
                self.selected_activities.clear(); self.selection_anchor.clear();
                self.selected_wbs = self.project_root();
                self.view = View::Activities;
                self.detail = crate::menus::detail_index(Pane::Activities, crate::menus::Body::General);
                self.refresh_rows();
                self.message = if self.session.as_ref().is_some_and(|session| !session.dirty()) {
                    format!("The project already holds revision {revision}'s contents. There is nothing to save.")
                } else {
                    format!("Revision {revision} recovered. Commit creates a new revision. Schedule recalculates CPM.")
                };
                self.failure = false;
            }
            Action::Close => {
                #[cfg(target_arch = "wasm32")]
                {
                    crate::browser_storage::keep_project(None);
                    crate::browser_storage::show_address("", None, false);
                }
                self.lan.close();
                self.session = None;
                self.open_projects = Default::default();
                self.step_draft = Default::default();
                self.notebook_draft = Default::default();
                self.layout_preview = None;
                self.quick_find.clear();
                self.refresh_layout();
                self.rows = Rows::default();
                self.view = View::Projects;
                #[cfg(target_arch = "wasm32")]
                if crate::tryout::active() { let _ = self.refresh_projects(); } else { self.refresh_projects()?; }
                #[cfg(not(target_arch = "wasm32"))]
                self.refresh_projects()?;
                self.message = "Project closed".into();
                self.failure = false;
            }
            Action::Exit => {
                self.allow_exit = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Action::Workspace(path, create) => {
                let store = if create {
                    let mut created = Workspace::create(&path)?;
                    created.seed_delivered_global_changes()?;
                    created
                } else {
                    Workspace::open(&path)?
                };
                crate::rate_display::refresh_from(&store);
                #[cfg(not(target_arch = "wasm32"))]
                crate::workspace_admin_ui::remember(&path);
                // Saved work an older SAM kept in folders beside the workspace is copied into it, once; the open receipt says so.
                let brought_in = sam_commands::local_records::bring_in_side_folders(&store).ok().flatten();
                self.store = Some(store);
                self.workspace_lists_cache = None;
                self.layout_preview = None;
                self.projects_chart_preview = None;
                self.quick_find.clear();
                self.status_visible = crate::frame_tabs::load_status_visible(&path);
                self.display = crate::accessibility::load(&path);
                self.frame = Default::default();
                self.workspace_path = path;
                self.selected_project.clear();
                // File > Recent Projects lists this workspace's projects only (U2), as the user left it there
                //.
                self.recent_projects = crate::recent_projects::load(&self.workspace_path);
                self.session = None;
                self.open_projects = Default::default();
                self.step_draft = Default::default();
                self.notebook_draft = Default::default();
                self.rows = Rows::default();
                self.view = View::Projects;
                self.refresh_projects()?;
                self.message = brought_in.map_or_else(|| "Workspace opened".to_owned(), |note| format!("Workspace opened. {note}"));
                self.failure = false;
            }
            Action::Import(path) => {
                let mut session = sam_commands::import_session(&path)?;
                let id = session.document().input.project.id.clone();
                let copy = self.free_import_id(&id)?;
                if let Some(copy) = &copy {
                    session.as_new_project(copy)?;
                }
                self.stage_session(session, copy.map(|_| id));
            }
            Action::AddSchd(file, add) => self.add_schd(&file, add, ctx)?,
            Action::ImportDocument(doc) => {
                self.stage_import(*doc)?;
            }
            Action::ReplaceWithDocument(doc) => {
                let mut session = Session::open(self.store.as_ref().ok_or("No workspace")?, &doc.input.project.id)?;
                session.take_newer_file(crate::exchange_formats_ui::imported_session(*doc)?.state())?;
                self.stage_session(session, None);
            }
            Action::ImportProjects(documents) => {
                #[cfg(target_arch = "wasm32")]
                if crate::tryout::active() { return crate::tryout::open_first(self, documents); }
                let count = documents.len();
                let first = documents.first().ok_or("No projects to import")?.input.project.id.clone();
                let store = self.store.as_mut().ok_or("No workspace")?;
                sam_commands::import_workspace_projects(store, documents)?;
                self.perform(Action::Open(first), ctx)?;
                self.view = View::Projects;
                self.message = format!("Imported and saved {count} projects.");
            }
            Action::ImportCompatProjects(documents, policy) => {
                let members: Vec<_> = documents.iter().cloned().map(|doc| (0, doc)).collect();
                if !self.review_obs_import(members, policy)? {
                    if documents.len() == 1 {
                        self.stage_import(documents.into_iter().next().ok_or("No projects to import")?)?;
                    } else {
                        self.perform(Action::ImportProjects(documents), ctx)?;
                    }
                }
            }
            Action::ReviewXmlReplacement(members) => {
                // A file of new projects and copies only (revision 0 each) goes on as a plain import if there is
                // nothing to review; a replacement always has a review (an XML file always carries its baselines).
                let documents: Vec<_> = members.iter().filter(|(revision, _)| *revision == 0).map(|(_, doc)| doc.clone()).collect();
                let all_new = documents.len() == members.len();
                if !self.review_obs_import(members, Default::default())? && all_new {
                    self.perform(Action::ImportCompatProjects(documents, Default::default()), ctx)?;
                }
            }
            Action::CommitLocalWorkbook(request, sha) => {
                let store = self.store.as_mut().ok_or("No workspace")?;
                let receipt = request.commit_local_workbook(store, &sha)?;
                let first = receipt.projects.first().ok_or("No projects imported")?.project.clone();
                self.perform(Action::Open(first), ctx)?;
                self.view = View::Projects;
                self.message = format!("Imported {} projects from the workbook.", receipt.projects.len());
            }
            Action::CommitObsImport(members, policy, sha) => {
                let store = self.store.as_mut().ok_or("No workspace")?;
                let receipt = sam_commands::obs_import::commit_with_policy(store, members, policy, &sha)?;
                let first = receipt.projects.first().ok_or("No projects imported")?.project.clone();
                self.perform(Action::Open(first), ctx)?;
                self.view = View::Projects;
                self.message = format!("Imported {} project(s). OBS elements added: {}. OBS elements updated: {}.",
                    receipt.projects.len(), receipt.additions.len(), receipt.updates.len());
            }
            Action::ImportWithActions(projects, choices, policy, approval) => {
                #[cfg(target_arch = "wasm32")]
                if crate::tryout::active() { return Err(crate::tryout::locked("Importing a file of several projects at once")); }
                let store = self.store.as_mut().ok_or("No workspace")?;
                let outcome = sam_commands::xer_import_actions::commit_reviewed_with_policy(store, projects, &choices, policy, &approval)?;
                let first = outcome.imported.first().ok_or("No projects imported")?.project_id.clone();
                // An imported project takes the enterprise default financial period calendar (as `import-xer` does).
                for p in &outcome.imported {
                    let store = self.store.as_mut().ok_or("No workspace")?;
                    sam_commands::finance_dictionary::seed_default_calendar_in(store, &p.project_id)?;
                }
                self.perform(Action::Open(first), ctx)?;
                let replaced = outcome.imported.iter().filter(|p| p.action == sam_commands::xer_import_actions::ImportAction::Replace).count();
                if outcome.imported.len() != 1 || replaced != 0 {
                    self.view = View::Projects;
                }
                self.message = format!("Imported {} projects ({replaced} replaced, {} excluded).", outcome.imported.len(), outcome.excluded.len());
            }
            Action::Refresh => {
                // Undo Last Import's receipt (what was undone and where the backup is) is the answer the planner asked
                // for: the reload that follows it must not replace it (course walk W2, x-import step 10). The same for the
                // check-in's result, which says which revision the open project now shows (r35).
                let receipt = (self.message.starts_with("The import is undone") || self.message.starts_with("Checked in "))
.then(|| self.message.clone());
                if !self.open_projects.other.is_empty() {
                    self.reload_project_group(&self.open_group_ids())?;
                } else if let Some(s) = &self.session {
                    let id = s.document().input.project.id.clone();
                    self.session = Some(Session::open(
                        self.store.as_ref().ok_or("No workspace")?,
                        &id,
)?);
                    self.step_draft = Default::default();
                    self.notebook_draft = Default::default();
                    self.layout_preview = None;
                    self.quick_find.clear();
                    self.refresh_rows();
                }
                self.refresh_projects()?;
                self.message = receipt.unwrap_or_else(|| "Data reloaded".into());
                self.failure = false;
            }
        }
        Ok(())
    }

    pub(crate) fn reload_project_group(&mut self, ids: &[String]) -> Result<(), String> {
        let store = self.store.as_ref().ok_or("No workspace")?;
        let mut sessions = BTreeMap::new();
        for id in ids {
            let session = Session::open(store, id).map_err(|error| format!("Project {id}: {error}"))?;
            if sessions.insert(id.clone(), session).is_some() {
                return Err(format!("Project {id} appears twice in the open group"));
            }
        }
        let active = ids.first().and_then(|first| sessions.remove(first)).ok_or("No open projects")?;
        self.open_projects.other = sessions;
        self.show_local_session(active);
        Ok(())
    }

    /// one enterprise list) and returns what to tell the user. A project with a saved draft keeps them until it is
    /// opened without one, because the move saves a revision and the draft must still fit the stored head.
    fn adopt_step_templates(&mut self, session: &mut Session) -> Option<String> {
        let id = session.document().input.project.id.clone();
        if !matches!(sam_storage::drafts::read_standalone(&self.workspace_path, &id), Ok(None)) {
            return None;
        }
        let store = self.store.as_mut()?;
        match sam_commands::step_templates::adopt(store, session) {
            Ok(notes) if notes.is_empty() => None,
            Ok(notes) => Some(notes.join(" ")),
            Err(e) => Some(e),
        }
    }

    pub(crate) fn show_local_session(&mut self, mut session: Session) {
        self.selected_project = session.document().input.project.id.clone();
        // A session built from a saved draft does not carry the workspace's step templates; every local one applies
        // them. A shared project's server keeps its own.
        if let Some(store) = self.store.as_ref().filter(|_| !self.lan.active()) {
            session.set_workspace_step_templates(store.global_dictionaries().map(|lists| lists.step_templates).unwrap_or_default());
        }
        self.session = Some(session);
        self.step_draft = Default::default();
        self.notebook_draft = Default::default();
        self.layout_preview = None;
        self.quick_find.clear();
        self.selected.clear();
        self.selected_activities.clear();
        self.selection_anchor.clear();
        self.selected_wbs = self.project_root();
        self.detail = crate::menus::detail_index(Pane::Activities, crate::menus::Body::General);
        self.view = View::Activities;
        self.show_startup_window();
        self.refresh_rows();
    }

    /// The standard Application Startup Window: the window the standard behaviour shows each time the
    /// module opens, here when the first project of this run opens. Activities and <None> leave the Activities window.
    fn show_startup_window(&mut self) {
        use sam_domain::user_preferences::StartupWindow as W;
        if std::mem::replace(&mut self.startup_window_shown, true) {
            return;
        }
        match crate::rate_display::application().startup_window {
            W::None | W::Activities => {}
            W::Projects => self.view = View::Projects,
            W::Wbs => self.view = View::Wbs,
            W::Resources => self.view = View::Resources,
            W::ResourceAssignments => self.startup_command = Some(Cmd::AssignmentsWindow),
            W::ProjectIssues => self.startup_command = Some(Cmd::Issues),
            W::ProjectThresholds => self.startup_command = Some(Cmd::Thresholds),
            W::Reports => self.startup_command = Some(Cmd::ReportsView),
            W::Risks => self.startup_command = Some(Cmd::Risks),
            W::Tracking => self.startup_command = Some(Cmd::TrackingView),
            W::WpsDocs => self.startup_command = Some(Cmd::WorkProducts),
        }
    }

    fn review_obs_import(&mut self, members: Vec<(i64, sam_domain::workspace::ProjectDocument)>, policy: sam_domain::obs::ImportPolicy) -> Result<bool, String> {
        #[cfg(target_arch = "wasm32")]
        if self.store.is_none() && crate::tryout::active() { return Ok(false); }
        let store = self.store.as_ref().ok_or("No workspace")?;
        let Some(preview) = sam_commands::obs_import::preview_with_policy(store, &members, policy)? else {
            return Ok(false);
        };
        self.open_dialog(Dialog::ReviewedObsImport { members, preview });
        Ok(true)
    }

    /// The ID an imported project takes when the workspace already holds one with its ID (ID-1, ID-2,...); None when it is free.
    pub(crate) fn free_import_id(&self, id: &str) -> Result<Option<String>, String> {
        let stored: Vec<String> = match self.store.as_ref() {
            Some(store) => store.list()?.into_iter().map(|p| p.id).collect(),
            // The browser try-out holds projects in memory with no workspace.
            #[cfg(target_arch = "wasm32")]
            None if crate::tryout::active() => Vec::new(),
            None => return Err("No workspace".into()),
        };
        if !stored.iter().any(|held| held == id) {
            return Ok(None);
        }
        let taken: std::collections::BTreeSet<String> = stored.iter().map(|id| id.to_lowercase()).collect();
        sam_commands::xer_import_actions::free_copy_id(&taken, id).map(Some)
    }

    pub(crate) fn stage_import(&mut self, doc: sam_domain::workspace::ProjectDocument) -> Result<(), String> {
        // A project ID the workspace already holds is added as a copy, ID-1, ID-2,... (the stored project is untouched).
        let (doc, copied_from) = match self.free_import_id(&doc.input.project.id)? {
            Some(copy) => (sam_commands::xer_import_actions::rename_document(&doc, &copy)?, Some(doc.input.project.id.clone())),
            None => (doc, None),
        };
        self.stage_session(crate::exchange_formats_ui::imported_session(doc)?, copied_from);
        Ok(())
    }

    /// Opens an imported project that is not saved yet; `copied_from` is the ID it had when that one was taken.
    fn stage_session(&mut self, mut session: Session, copied_from: Option<String>) {
        // Edits made before the first save fit the workspace's ID Lengths; the import itself is not an
        // entry of codes.
        session.set_id_lengths(self.store.as_ref().and_then(|store| store.admin_preferences().ok()).map(|p| p.settings.id_lengths));
        self.open_projects = Default::default();
        self.selected_project = session.document().input.project.id.clone();
        self.session = Some(session);
        self.step_draft = Default::default();
        self.notebook_draft = Default::default();
        self.quick_find.clear();
        self.layout_preview = None;
        self.selected.clear();
        self.selected_activities.clear(); self.selection_anchor.clear();
        self.selected_wbs = self.project_root();
        self.view = View::Activities;
        self.refresh_rows();
        self.message = match copied_from {
            Some(old) => format!("{old} is already in this workspace, so this copy is added as a new project {}. Commit Changes (F10) to save it.", self.selected_project),
            None => "Project imported. Commit Changes (F10) to save it.".into(),
        };
        self.failure = false;
        #[cfg(target_arch = "wasm32")]
        if crate::tryout::active() {
            self.message = "Project opened. It is kept in this browser as you work.".into();
            crate::tryout::imported(self);
        }
    }
    pub fn edit_activity(&mut self, existing: bool) {
        if self.lan.active() {
            if existing { self.shared_activity_dialog(); }
            else if self.lan.can_edit() { self.open_activity_dialog(false); }
            return;
        }
        self.open_activity_dialog(existing);
    }
    /// The Add Activity and Activity Details dialog. A shared project opens it too: its Apply
    /// sends the change to the server's Preview instead of editing a local working copy.
    pub fn open_activity_dialog(&mut self, existing: bool) {
        if let Some(s) = &self.session {
            if existing {
                // edits an activity in Activity Details itself: show the pane on its General tab; the
                // separate Activity Details dialog is retired.
                self.details_visible = true;
                self.bottom_trace = false;
                self.detail = crate::menus::detail_index(Pane::Activities, crate::menus::Body::General);
            } else if self.use_new_activity_wizard.unwrap_or_else(crate::rate_display::use_new_activity_wizard) {
                self.open_new_activity_wizard();
            } else {
                let (id, numbering_error) = match sam_commands::next_activity_id(s.document()) {
                    Ok(id) => (id, None),
                    Err(error) => (String::new(), Some(error)),
                };
                let wbs = if s.document().wbs_names.contains_key(&self.selected_wbs) {
                    self.selected_wbs.clone()
                } else {
                    self.project_root()
                };
                if let Some(dialog) = self.activity_form_dialog(None, id, wbs) {
                    self.open_dialog(dialog);
                }
                if let Some(error) = numbering_error {
                    self.dialog_error = Some(format!("Auto-numbering unavailable: {error}. Enter an Activity ID manually or edit the project defaults."));
                }
            }
        }
    }
    pub fn add(&mut self, ctx: &egui::Context) {
        match self.view {
            // The standard Edit > Add in a docked window adds that window's row.
            View::Risks | View::Issues | View::Thresholds => {
                self.docked_add();
            }
            View::Assignments => self.run(Cmd::AssignResources, ctx),
            // The standard Add in the Reports window starts a new report (the Report Wizard); Tracking has no Add.
            View::Reports => self.open_report_wizard(),
            View::Tracking => {}
            // Window Analysis: Add starts a new analysis.
            View::WindowAnalysis => self.run(Cmd::WindowAnalysis, ctx),
            View::Resources => self.edit_resource(false),
            View::Projects => self.request(Action::New, ctx),
            View::Activities => self.edit_activity(false),
            View::Wbs => self.open_dialog(Dialog::Wbs {
                existing: false,
                original: String::new(),
                id: String::new(),
                name: String::new(),
                parent: if self
.session
.as_ref()
.is_some_and(|s| s.document().wbs_names.contains_key(&self.selected_wbs))
                {
                    self.selected_wbs.clone()
                } else {
                    self.project_root()
                },
            }),
        }
    }
    /// The menu bar on the Sam blue band: the Sam mark, then the standard menus in white. The drop-downs keep the light
    /// style (egui gives each menu its own area styled from the context, not from this band).
    fn menus(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        crate::kit::row(ui, |ui| {
            let (frame, _) = ui.allocate_exact_size(egui::vec2(22., 22.), egui::Sense::hover());
            ui.painter().rect_filled(frame, egui::CornerRadius::same(6), crate::theme::CANVAS);
            crate::icons::paint(ui.painter(), frame.shrink(1.), crate::icons::IconId::AppMarkSmall, true);
            ui.add_space(crate::layout::SP_XS);
            egui::MenuBar::new().ui(ui, |ui| {
                let white = crate::theme::CANVAS;
                let deep = crate::theme::BLUE_DEEP;
                let v = ui.visuals_mut();
                for w in [&mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
                    w.weak_bg_fill = deep;
                    w.bg_fill = deep;
                    w.bg_stroke = egui::Stroke::NONE;
                    w.fg_stroke.color = white;
                }
                v.widgets.inactive.fg_stroke.color = white;
                // Alt+letter opens a menu (kit.rs mnemonics; the letters are the first free one of each caption, as in Windows).
                let captions: Vec<&str> = MAIN_MENU.iter().map(|(c, _)| tr(c)).collect();
                let letters = crate::kit::assign(&captions);
                for (i, (caption, entries)) in MAIN_MENU.iter().enumerate() {
                    let text = crate::kit::caption_text(tr(caption), letters[i], white);
                    let (button, _) = egui::containers::menu::MenuButton::new(text).ui(ui, |ui| self.menu_entries(ui, ctx, entries));
                    let mn = crate::kit::Mn { text: tr(caption).to_owned(), at: letters[i] };
                    if crate::kit::alt_pressed(ui, &mn) {
                        egui::Popup::open_id(ctx, egui::Popup::default_response_id(&button));
                    }
                }
                // The standard Main Menu toolbar ends with its More Buttons chevron.
                // The browser leaves it out: View > Toolbars > Reset All Toolbars is the same command.
                if !crate::menus::browser() {
                    let more = ui.menu_button(crate::theme::chevrons_atom(white), |ui| {
                        if ui.add(crate::kit::cmd("Reset All Toolbars")).clicked() {
                            ui.close();
                            self.run(Cmd::ResetToolbars, ctx);
                        }
                    });
                    more.response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, told(crate::menus::MORE_BUTTONS)));
                }
                // The bar takes the whole width, so the people in a live project stand inside it, at its right end.
                self.live_people(ui);
            });
        });
    }
    /// Draws one menu from the shared list in menus.rs. A menu taller than the window scrolls (crate::theme::menu_scroll),
    /// so every item stays reachable at 960x640 and at larger text sizes.
    pub(crate) fn menu_entries(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, entries: &'static [Entry]) {
        crate::theme::menu_scroll(ui, |ui| {
            self.menu_rows(ui, ctx, entries);
            // The browser try-out adds File > Samples and Start over at the end of the File menu (tryout.rs).
            #[cfg(target_arch = "wasm32")]
            if crate::tryout::active() && entries.iter().any(|e| matches!(e, Entry::Item { cmd: Cmd::Commit, .. })) {
                crate::tryout::file_menu_rows(self, ui, ctx);
            }
        });
    }
    fn menu_rows(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, entries: &'static [Entry]) {
        // A group whose every item is hidden (menus::SHARED_SERVER_UI) leaves no empty gap behind its separator.
        let (mut hid, mut drew) = (false, false);
        // The access letters of this menu's items (kit.rs): shown underlined; the bare letter runs the item while the menu is open.
        let captions: Vec<&str> = entries.iter().map(|e| match *e { Entry::Item { caption, cmd, .. } => tr(crate::menus::caption_for(cmd, caption)), Entry::Menu(caption, _) => tr(caption), Entry::Separator => "" }).collect();
        let letters = crate::kit::assign(&captions);
        let text_colour = ui.visuals().widgets.inactive.fg_stroke.color;
        let mut child_open = false;
        let mut by_letter: Vec<(egui::Key, Cmd)> = Vec::new();
        for (index, entry) in entries.iter().enumerate() {
            match *entry {
                // Rows the browser never offers (menus::browser_off), and submenus left with nothing to show.
                Entry::Item { .. } | Entry::Menu(..) if crate::menus::entry_hidden(entry) => {
                    hid = true;
                    continue;
                }
                Entry::Separator if hid && !drew => {
                    hid = false;
                    continue;
                }
                Entry::Separator => (hid, drew) = (false, false),
                _ => drew = true,
            }
            match *entry {
                Entry::Item { caption, shortcut, cmd, when } => {
                    // File > Recent Projects: "n project-ID", and no row for an empty slot.
                    let recent;
                    let caption = match cmd {
                        Cmd::ProjectsGroupBy(n @ 4..) => match self.planner_code_types.get(n as usize - 4) {
                            Some(name) => name.as_str(),
                            None => continue,
                        },
                        Cmd::RecentProject(i) => match self.recent_projects.get(i as usize) {
                            Some(id) => { recent = format!("{} {id}", i + 1); recent.as_str() }
                            None => continue,
                        },
                        _ => crate::menus::caption_for(cmd, caption),
                    };
                    let shortcut = crate::menus::shortcut_for(cmd, shortcut);
                    // The command's icon beside its caption; choice items line up behind an empty slot.
                    let icon = match crate::icons::for_command(cmd, caption, entries) {
                        Some(icon) => crate::icons::atom(icon, 16.),
                        None => crate::icons::blank(16.),
                    };
                    let usable = self.command_available(cmd) && self.enabled(when);
                    let live = recent_or_code_slot(cmd);
                    let caption = if live { caption } else { tr(caption) };
                    let at = if live { None } else { letters[index] };
                    let text = crate::kit::caption_text(caption, at, if usable { text_colour } else { crate::theme::DISABLED_TEXT });
                    if usable && let Some(key) = (crate::kit::Mn { text: caption.to_string(), at }).key() {
                        by_letter.push((key, cmd));
                    }
                    let button = match shortcut {
                        Some(key) => egui::Button::new((icon, text.clone())).shortcut_text(crate::menus::key_label(key)),
                        None => egui::Button::new((icon, text.clone())),
                    };
                    let checked = match cmd {
                        Cmd::ScheduleView(i) => Some(crate::layouts::SCHEDULE_VIEW_CHECKS.get(i as usize).is_some_and(|c| self.schedule_view.active == Some(*c))),
                        Cmd::ScheduleViewThresholds => Some(self.schedule_view.thresholds_open),
                        Cmd::CriticalPaths(n) => Some(self.critical_path.as_ref().is_some_and(|v| v.direction == crate::activity_critical_path::direction_of(n))),
                        Cmd::CriticalGroupSort => Some(self.critical_path.as_ref().is_some_and(|v| v.group_sort)),
                        Cmd::NetworkView => Some(self.network_view),
                        Cmd::HierarchyChart => Some(self.chart_kind().is_some_and(|k| self.charts.is_on(k))),
                        Cmd::ChartArrange(_) | Cmd::ChartAlign(_) | Cmd::ChartTemplate(_) => self.chart_checked(cmd),
                        Cmd::VisualizerView => Some(self.visualizer_view),
                        Cmd::ToggleToolbar(i) => self.toolbar_visible.get(i as usize).copied(),
                        Cmd::ToggleHints => Some(crate::theme::hints_enabled(ctx)),
                        Cmd::HighContrast => Some(self.display.high_contrast),
                        Cmd::Language(code) => Some(crate::lang::spoken() == code),
                        Cmd::ToggleStatusBar => Some(self.status_visible),
                        Cmd::ProjectsFilter(n) => Some(self.projects_filter == n),
                        Cmd::ProjectsColumns(n) => Some(self.projects_columns_set == Some(n)),
                        Cmd::ProjectsGroup(eps) => Some(self.projects_group_by.is_none() && self.projects_flat != eps),
                        Cmd::ProjectsGroupBy(n) => Some(self.projects_group_column(n).is_some() && self.projects_group_by == self.projects_group_column(n)),
                        Cmd::ProgressSpotlight => Some(self.session.is_some() && self.visible_layout().gantt.spotlight.is_some()), Cmd::ProgressLine => Some(self.session.is_some() && self.visible_layout().gantt.options.progress_line), Cmd::AutoReorganize => Some(self.reorganization.disabled),
                        _ => None,
                    };
                    let clicked = if let Some(mut checked) = checked {
                        let enabled = self.command_available(cmd) && self.enabled(when);
                        let reason = if enabled { String::new() } else { self.disabled_why(cmd, when) };
                        match shortcut {
                            // A switch with a key (View > Hint Help, Alt+F1): the key is drawn after the switch.
                            Some(key) => crate::kit::row(ui, |ui| {
                                let clicked = ui.add_enabled(enabled, egui::Checkbox::new(&mut checked, text.clone())).on_disabled_hover_text(told(reason)).clicked();
                                ui.weak(key);
                                clicked
                            }).inner,
                            None => ui.add_enabled(enabled, egui::Checkbox::new(&mut checked, text.clone())).on_disabled_hover_text(told(reason)).clicked(),
                        }
                    } else {
                        let on = self.command_available(cmd) && self.enabled(when);
                        let response = ui.add_enabled(on, button);
                        if on { response.clicked() } else { response.on_disabled_hover_text(told(self.disabled_why(cmd, when))).clicked() }
                    };
                    if clicked {
                        ui.close();
                        self.run(cmd, ctx);
                    }
                }
                Entry::Separator => {
                    crate::kit::rule(ui);
                }
                Entry::Menu(caption, sub) => {
                    // A parent that is also a window (View > Filter By is the Filters window): hovering opens the submenu, clicking
                    // the item opens the window (menus::parent_window).
                    let window = crate::menus::parent_window(caption, sub).filter(|(cmd, when)| self.command_available(*cmd) && self.enabled(*when));
                    let text = crate::kit::caption_text(tr(caption), letters[index], text_colour);
                    let (button, inner) = egui::containers::menu::SubMenuButton::new((crate::icons::blank(16.), text)).ui(ui, |ui| self.menu_entries(ui, ctx, sub));
                    child_open |= inner.is_some();
                    if let Some((cmd, _)) = window
                        && button.clicked_by(egui::PointerButton::Primary)
                    {
                        ui.close();
                        self.run(cmd, ctx);
                    }
                }
            }
        }
        // The bare letter of an item runs it, in the menu that is open deepest.
        if !child_open {
            for (key, cmd) in by_letter {
                if ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                    ui.close();
                    self.run(cmd, ctx);
                    break;
                }
            }
        }
    }
    /// The standard top dock as one strip that wraps when the window is narrow. In a low browser window it keeps to one row, and the bars that
    /// do not fit are behind one chevron at its end.
    fn top_toolbars(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let one_row = self.saves_height && ctx.content_rect().height() < LOW_WINDOW;
        let mut folded: Vec<&crate::menus::Bar> = Vec::new();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(1., 2.);
            ui.spacing_mut().button_padding = egui::vec2(4., 4.);
            let bars = BARS.iter().filter(|b| matches!(b.dock, Dock::Top(_)) && self.toolbar_is_visible(b.name)).collect::<Vec<_>>();
            let last = bars.len().saturating_sub(1);
            for (i, bar) in bars.into_iter().enumerate() {
                // A group wraps whole: its width from the last frame decides whether it starts a new row.
                let key = egui::Id::new(("toolbar-group-width", bar.name));
                let width = ctx.data(|d| d.get_temp::<f32>(key)).unwrap_or(0.);
                let right = ui.max_rect().right();
                let at_start = ui.cursor().min.x <= ui.max_rect().left() + 1.;
                if one_row && i > 0 && (!folded.is_empty() || ui.cursor().min.x + width + 10. + if i == last { 0. } else { 40. } > right) {
                    folded.push(bar);
                    continue;
                }
                if i > 0 && !at_start && ui.cursor().min.x + width + 10. > right {
                    ui.end_row();
                }
                if i > 0 && ui.cursor().min.x > ui.max_rect().left() + 1. {
                    ui.add_space(crate::layout::SP_XS);
                    crate::kit::rule(ui);
                    ui.add_space(crate::layout::SP_XS);
                }
                let group = crate::kit::row(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(1., 2.);
                    if !bar.tools.iter().any(|t| t.shown) {
                        crate::theme::grip(ui, &format!("{} toolbar", bar.name));
                    }
                    for t in bar.tools.iter().filter(|t| t.shown && crate::menus::shown(t.cmd)) {
                        self.tool(ui, ctx, t, ToolPlace::Top);
                    }
                    self.more_buttons(ui, ctx, bar);
                }).response;
                if (group.rect.width() - width).abs() > 0.5 {
                    ctx.data_mut(|d| d.insert_temp(key, group.rect.width()));
                    ctx.request_repaint();
                }
            }
            self.folded_toolbars(ui, ctx, &folded);
        });
    }
    fn toolbar_is_visible(&self, name: &str) -> bool {
        crate::menus::TOOLBAR_NAMES.iter().position(|n| *n == name)
.is_some_and(|i| self.toolbar_visible[i])
    }
    /// The bars docks down one side, a separator between bars: the left dock's windows as icon-over-caption
    /// tiles, the right dock's commands as a slim column of icons (the caption is the hint).
    fn side_toolbars(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, dock: Dock) {
        let place = if dock == Dock::Left { ToolPlace::Left } else { ToolPlace::Right };
        ui.add_space(crate::layout::SP_SM);
        if place == ToolPlace::Left {
            // r19 (the small window, 960 x 640): the tiles take the largest size at which every one shows in the column's
            // height: full, compact, then icons only with the caption as the hint. Worked out from the captions themselves,
            // so the choice never feeds back into the height it is measured against; a window shorter still scrolls. A
            // fixed 700-point switch left the last tiles (Expenses, Risks and the bar's chevron) under the status bar.
            let room = ui.available_height();
            let width = ui.available_width().min(86.);
            let spacing = 2.;
            let bars: Vec<&crate::menus::Bar> = BARS.iter().filter(|b| b.dock == dock && self.toolbar_is_visible(b.name)).collect();
            let chevron = ui.spacing().interact_size.y + 8. + spacing;
            let need = |mode: u8| -> f32 {
                let tiles: f32 = bars.iter().flat_map(|b| b.tools.iter().filter(|t| t.shown && crate::menus::shown(t.cmd)))
.map(|t| dock_tile_height(ui, tr(t.caption()), mode, width) + spacing).sum();
                let chevrons = bars.iter().filter(|b| !b.tools.iter().all(|t| t.shown)).count() as f32 * chevron;
                tiles + chevrons + bars.len().saturating_sub(1) as f32 * (6. + spacing)
            };
            let mode: u8 = (0..=2).find(|&m| need(m) <= room).unwrap_or(2);
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("dock-compact"), mode));
        }
        // A short window cannot show every tile: the column scrolls instead of cutting the last caption off (r13-uiwalk3).
        ui.spacing_mut().scroll = egui::style::ScrollStyle { bar_width: 5., ..egui::style::ScrollStyle::solid() };
        egui::ScrollArea::vertical().id_salt(("side-toolbars", place == ToolPlace::Left)).auto_shrink([false, false]).show(ui, |ui| ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            ui.spacing_mut().button_padding = egui::vec2(4., 4.);
            let bars = BARS.iter().filter(|b| b.dock == dock && self.toolbar_is_visible(b.name)).collect::<Vec<_>>();
            for (i, bar) in bars.into_iter().enumerate() {
                if i > 0 {
                    crate::kit::rule(ui);
                }
                if !bar.tools.iter().any(|t| t.shown) {
                    crate::theme::grip(ui, &format!("{} toolbar", bar.name));
                }
                for t in bar.tools.iter().filter(|t| t.shown && crate::menus::shown(t.cmd)) {
                    self.tool(ui, ctx, t, place);
                }
                self.more_buttons(ui, ctx, bar);
            }
        }));
    }
    /// One toolbar button, drawn with its icon (icons.rs). A view button stays marked while its view shows. The
    /// accessible name stays the standard caption as before (`t.label`).
    pub(crate) fn tool(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, t: &Tool, place: ToolPlace) {
        if t.cmd == Cmd::Find {
            self.find_field(ui, t);
            return;
        }
        let icon = crate::icons::for_tool(t);
        let icon_atom = |size: f32| match icon {
            Some(icon) => crate::icons::atom(icon, size),
            None => egui::Atom::from(t.label),
        };
        if let Some(entries) = t.menu {
            // A drop-down button (U2): lists its menu entries, each enabled and run as in the main menu.
            let enabled = self.command_available(t.cmd) && self.enabled(t.when);
            let response = ui.add_enabled_ui(enabled, |ui| ui.menu_button((icon_atom(20.), crate::theme::caret_atom(true)), |ui| self.menu_entries(ui, ctx, entries)).response).inner;
            response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, told(t.label)));
            let response = response.with_hint(t.caption());
            if !enabled {
                let _ = response.on_disabled_hover_text(format!("{}: {}", tr(t.caption()).trim_end_matches('.'), told(self.disabled_why(t.cmd, t.when))));
            }
            return;
        }
        let selected = match t.cmd {
            Cmd::Go(pane, _) => Some(self.view == view_of(pane) && self.command_available(t.cmd) && self.enabled(t.when)),
            Cmd::NetworkView => Some(self.network_view),
            Cmd::ShowGantt | Cmd::ToggleDetails if self.phone => Some(if t.cmd == Cmd::ShowGantt { !self.network_view } else { self.phone_details }),
            Cmd::HierarchyChart => Some(self.chart_kind().is_some_and(|k| self.charts.is_on(k))),
            Cmd::ChartArrange(_) | Cmd::ChartAlign(_) | Cmd::ChartTemplate(_) => self.chart_checked(t.cmd),
            Cmd::VisualizerView => Some(self.visualizer_view),
            Cmd::ScheduleView(i) => crate::layouts::SCHEDULE_VIEW_CHECKS.get(i as usize).map(|check| self.schedule_view.active == Some(*check)),
            Cmd::ScheduleViewThresholds => Some(self.schedule_view.thresholds_open),
            Cmd::CriticalPaths(n) => Some(self.critical_path.as_ref().is_some_and(|v| v.direction == crate::activity_critical_path::direction_of(n))),
            Cmd::CriticalGroupSort => Some(self.critical_path.as_ref().is_some_and(|v| v.group_sort)),
            Cmd::ToggleHints => Some(crate::theme::hints_enabled(ctx)),
                        Cmd::HighContrast => Some(self.display.high_contrast),
            Cmd::ProgressSpotlight => Some(self.session.is_some() && self.visible_layout().gantt.spotlight.is_some()), Cmd::ProgressLine => Some(self.session.is_some() && self.visible_layout().gantt.options.progress_line), Cmd::AutoReorganize => Some(self.reorganization.disabled),
            _ => None,
        };
        let enabled = self.command_available(t.cmd) && self.enabled(t.when);
        let on = selected == Some(true);
        let mut response = if place == ToolPlace::Left {
            ui.add_enabled_ui(enabled, |ui| dock_tile(ui, icon, tr(t.caption()), on)).inner
        } else {
            let button = if t.accent && place == ToolPlace::Top {
                // The main action keeps its word beside its icon, in copper (Schedule).
                let word = tr(t.caption()).trim_end_matches('.').trim();
                egui::Button::new((icon_atom(20.), RichText::new(word).font(crate::theme::semibold(crate::theme::BODY)).color(COPPER_TEXT)))
.fill(crate::theme::COPPER_TINT)
.stroke(egui::Stroke::new(1., crate::theme::COPPER_EDGE))
.min_size(egui::vec2(28., 28.))
            } else {
                let (width, height, icon) = match place { ToolPlace::Right => (32., 28., 20.), ToolPlace::Phone => (42., 40., 24.), _ => (28., 28., 20.) };
                let button = egui::Button::new(icon_atom(icon)).min_size(egui::vec2(width, height));
                if on {
                    button.fill(crate::theme::BLUE_SELECT).stroke(egui::Stroke::new(1., crate::theme::BLUE_SELECT_EDGE))
                } else {
                    button.frame_when_inactive(false)
                }
            };
            ui.add_enabled(enabled, button)
        };
        response.widget_info(|| match selected {
            Some(selected) => egui::WidgetInfo::selected(egui::accesskit::Role::Button, enabled, selected, told(t.label)),
            None => egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, told(t.label)),
        });
        response = response.with_hint(t.caption());
        if !enabled { response = response.on_disabled_hover_text(told(self.disabled_why(t.cmd, t.when))); }
        if response.clicked() {
            self.run(t.cmd, ctx);
        }
    }
    /// The standard Find button: Sam's quick-find field. Activities quick find, a row
    /// filter elsewhere.
    fn find_field(&mut self, ui: &mut egui::Ui, t: &Tool) {
        let label = ui.label(told(t.label));
        let activities = self.view == View::Activities;
        let text = if activities { &mut self.quick_find } else { &mut self.filter };
        let mut response = ui
.add(egui::TextEdit::singleline(text).desired_width(crate::layout::W_SHORT).hint_text(tr("ID or name")))
.labelled_by(label.id);
        response = response.with_hint(t.caption());
        if std::mem::take(&mut self.focus_find) {
            response.request_focus();
        }
        if activities && response.changed() {
            self.refresh_layout();
        }
    }
    pub(crate) fn enabled(&self, when: When) -> bool {
        match when {
            When::Always => true,
            When::Open => self.session.is_some(),
            When::ChartLayout => self.session.is_some() || self.view == View::Projects,
            When::OpenOrProjects => self.session.is_some() || self.view == View::Projects,
            When::Collapsible => self.enabled(When::ActivityGroups) || self.view == View::Projects
                || (self.view == View::Wbs && self.session.is_some()),
            When::Expandable => self.enabled(When::ActivityGroups)
                || ((self.view == View::Projects || (self.view == View::Wbs && self.session.is_some())) && self.tree_folded()),
            When::TabSplit => self.frame.can_split(),
            When::MultiProject => self.open_group_ids().len() > 1,
            When::CanUndo | When::CanRedo if self.lan.active() => self.can_undo_shared(when == When::CanRedo),
            When::CanUndo => self.session.as_ref().is_some_and(Session::can_undo),
            When::CanRedo => self.session.as_ref().is_some_and(Session::can_redo),
            When::HasSource => self
.session
.as_ref()
.is_some_and(|s| s.document().source_xer.is_some()),
            When::Selection => {
                self.session.is_some()
                    && if self.view == View::Resources {
                        !self.selected_resource.is_empty()
                    } else if self.view == View::Projects {
                        false // Project deletion is not implemented.
                    } else if self.view == View::Wbs {
                        !self.selected_wbs.is_empty()
                    } else {
                        !self.selected.is_empty()
                    }
            }
            When::History => self.history_id().is_some(),
            // fm15); the Resources window's own Display menu keeps its Chart View item (screenblk2).
            When::ChartWindow => self.chart_kind().is_some() && self.view != View::Resources,
            When::ChartShown => self.chart_kind().is_some_and(|k| self.charts.is_on(k)),
            When::ActivitySelection => self.view == View::Activities && self.session.is_some() && !self.selected.is_empty(),
            When::ActivityPaste => (self.view == View::Activities && self.session.is_some() && (self.selected.is_empty() || self.activity_clipboard.is_none())) || self.resource_paste_ready()
                || (self.view == View::Projects && self.project_clip.is_some() && !self.lan.active()),
            When::FindMatches => self.view == View::Activities && !self.quick_find.is_empty() && self.activity_rows.items.iter().any(|r| !r.group),
            When::ActivityGroups => self.view == View::Activities && self.session.is_some() && self.visible_layout().is_grouped(),
            When::ProjectsWindow => self.view == View::Projects,
            When::WbsWindow => self.view == View::Wbs && self.session.is_some(),
            When::RecentSlot(i) => self.recent_projects.len() > i as usize,
            When::TabGroups => self.frame.group_count() > 1,
            When::RowRange => self.session.is_some() && if self.view == View::Activities { self.selected_activities.len() > 1 } else { true },
            When::LaunchDocument => self.launch_target().is_some(),
            When::CriticalFewer => self.view == View::Activities && self.critical_path.as_ref().is_some_and(|v| v.count > 1),
            When::Never => false,
            When::LaunchPart(public) => self.part_path(public).is_some(),
            When::ActivitiesWindow => self.view == View::Activities && self.session.is_some(),
            When::ResourcesWindow => self.view == View::Resources && self.session.is_some(),
            When::Unsaved => self.session.is_some() && self.dirty(),
            When::RowCopy => (self.view == View::Activities && self.session.is_some() && !self.selected.is_empty()) || (self.view == View::Resources && self.session.is_some())
                || (self.view == View::Projects && self.can_cut_copy_project()),
            When::NotResourcesWindow => self.session.is_some() && self.view != View::Resources,
            // Risks, Project Issues and Project Thresholds: their chosen row.
            When::RowDelete => if self.view == View::Resources || self.view.record_view() { self.session.is_some() }
                // The Projects window's focused project row.
                else if self.view == View::Projects { self.can_cut_copy_project() }
                else { self.enabled(When::Selection) },
            When::CodeSlot(i) => self.view == View::Projects && self.planner_code_types.len() > i as usize,
        }
    }
    /// The plain reason a command is unavailable now, shown beside a greyed menu item or button and in the status
    /// line when it is run anyway (r14-winfix1: one source for the "unavailable" wording).
    pub(crate) fn unavailable_reason(&self, cmd: Cmd) -> String {
        if let Some(hold) = self.command_hold(cmd) { return hold; }
        match cmd {
            Cmd::LinkActivities | Cmd::UnlinkActivities if self.selected_activities.len() < 2 => {
                return "Select two or more activities first.".into();
            }
            Cmd::CurtainsShown(_) => {
                return if self.session.is_none() { "Open a project first.".into() } else { "This layout has no curtains to show or hide. Add one from the Gantt chart's Curtains.".into() };
            }
            Cmd::ProjectsGroup(_) | Cmd::ProjectsGroupBy(_) | Cmd::ProjectsFilter(_) | Cmd::ProjectsColumns(_) if self.view != View::Projects => {
                return "This applies to the Projects window. For this window, use View > Group and Sort by > Customize.".into();
            }
            Cmd::SignOut => return "You are not signed in.".into(),
            Cmd::Share => return if self.lan.group_active() { "Open one project by itself to share it.".into() } else { "Only a project on your SAM server can be shared. File > Export sends a copy of this one.".into() },
            Cmd::ProgressLinks => return if self.lan.active() && !self.lan.can_edit() { "You can look at this project and not change it.".into() } else if self.lan.group_active() { "Open one project by itself to ask for its progress.".into() } else { "Progress by phone needs a project on a SAM server, so the site can reach it. Export Progress Sheet makes an Excel sheet to send instead.".into() },
            Cmd::ZoomFit if !self.network_view => return "Zoom To Best Fit works on the Activity Network.".into(),
            _ => {}
        }
        if self.lan.busy() { return "Wait for the server to finish its current request.".into(); }
        if self.session.is_none() && !matches!(cmd, Cmd::Go(..)) { return "Open a project first.".into(); }
        if self.lan.active() {
            match cmd {
                Cmd::Undo if self.saves_at_once() => return "There is nothing of yours to undo.".into(),
                Cmd::Redo if self.saves_at_once() => return "There is nothing of yours to redo.".into(),
                Cmd::Undo | Cmd::Redo => return "Undo and Redo are not available in a company project: each change is saved on the server once you confirm it, and other people may have changed the same data since. Change it back with the same command.".into(),
                Cmd::SelectProjectPortfolio => return "Portfolios are kept in a local workspace.".into(),
                Cmd::LevelResources if !self.lan.group_active() => return "Level Resources works on projects opened together.".into(),
                c if crate::command_reasons::company_reason(c).is_some() => return crate::command_reasons::company_reason(c).unwrap_or_default().into(),
                _ => {}
            }
        }
        if self.lan.active() && !self.lan.can_edit() { return "This shared project is open read-only for you.".into(); }
        "This command does not apply to the window that is showing.".into()
    }
    /// Why a greyed item is greyed: its own condition first, else the command's reason.
    pub(crate) fn disabled_why(&self, cmd: Cmd, when: When) -> String {
        if let Some(hold) = self.command_hold(cmd) { return hold; }
        if let Some(why) = crate::privilege_ui::refusal(self.lan.access(), cmd) { return why; }
        if self.large_text_pending() && !crate::lan::large_text::allowed(cmd) { return crate::lan::large_text::REFUSAL.to_owned(); }
        if !self.command_available(cmd) { return self.unavailable_reason(cmd); }
        match when {
            When::ProjectsWindow | When::CodeSlot(_) if self.view != View::Projects => "This applies to the Projects window.".into(),
            When::CanRedo => "There is nothing to redo.".into(),
            When::CanUndo => "There is nothing to undo.".into(),
            When::HasSource => "This project was not imported from a source file.".into(),
            When::Selection | When::ActivitySelection | When::RowCopy | When::RowDelete => "Select a row first.".into(),
            When::Open | When::ActivitiesWindow | When::ResourcesWindow | When::NotResourcesWindow => "Open a project first.".into(),
            When::Unsaved => "There are no unsaved changes.".into(),
            When::MultiProject => "Open more than one project together first.".into(),
            When::ActivityGroups => "The activity list is not grouped.".into(),
            When::History => "This project has no revision history to show.".into(),
            When::Never => "SAM does not use this command.".into(),
            other => self.when_reason(other).to_owned(),
        }
    }
    pub(crate) fn command_available(&self, cmd: Cmd) -> bool {
        if self.lan.busy() { return false; }
        // Window and state conditions (command_reasons.rs): a command that could not visibly act is refused here.
        if self.command_hold(cmd).is_some() { return false; }
        // Show All and Hide All need a curtain to act on (the standard behaviour greys both when the layout has none).
        if matches!(cmd, Cmd::CurtainsShown(_)) && self.session.as_ref().is_none_or(|_| self.visible_layout().gantt.curtains.is_empty()) { return false; }
        // The standard behaviour greys the schedule layout's items in the Resources window, which has no Gantt, bottom layout or progress
        //: Bars, Time Scale, Progress Line and Spotlight, Line Numbers, Table and Gantt Chart, the
        // usage views, Trace Logic, Relationship Lines, Activity Network, Zoom, Update Progress and Fill Down.
        if self.view == View::Resources
            && matches!(cmd, Cmd::UsageSpreadsheet | Cmd::UsageProfile(_) | Cmd::ShowTraceLogic | Cmd::GanttOptions | Cmd::BarsDialog | Cmd::TimeScaleDialog | Cmd::ProgressSpotlight
                | Cmd::ProgressLine | Cmd::LineNumbers | Cmd::UpdateProgress | Cmd::ShowTable | Cmd::ShowGantt | Cmd::RelationshipLines
                | Cmd::NetworkView | Cmd::ZoomIn | Cmd::ZoomOut | Cmd::ZoomFit | Cmd::FillDown)
        {
            return false;
        }
        // The standard Projects window has no activity logic or usage:
        // Activity Network, Relationship Lines, Trace Logic, the usage views, Line Numbers, Progress Line and Spotlight and
        // Update Progress are greyed there (screenblk2).
        if self.view == View::Projects
            && matches!(cmd, Cmd::NetworkView | Cmd::RelationshipLines | Cmd::ShowTraceLogic | Cmd::UsageSpreadsheet | Cmd::UsageProfile(_)
                | Cmd::LineNumbers | Cmd::ProgressLine | Cmd::ProgressSpotlight | Cmd::UpdateProgress)
        {
            return false;
        }
        if self.docked_greys(cmd) {
            return false;
        }
        // The standard behaviour greys Zoom To Best Fit (View > Zoom and the Display toolbar) whenever the table and Gantt chart fill the
        if cmd == Cmd::ZoomFit {
            return self.session.is_some() && self.view == View::Activities && self.network_view;
        }
        if self.view == View::Resources && matches!(cmd, Cmd::CutActivities | Cmd::CopyActivities | Cmd::PasteActivities) {
            return self.session.is_some() && (cmd == Cmd::CopyActivities || self.can_edit_project());
        }
        if matches!(cmd, Cmd::UnlinkActivities | Cmd::LinkActivities) && self.selected_activities.len() < 2 { return false; }
        if cmd == Cmd::SignOut { return self.import_server().is_some(); }
        if cmd == Cmd::New {
            #[cfg(target_arch = "wasm32")]
            if crate::tryout::active() { return true; }
            return self.store.is_some() || self.lan.active() || self.import_server().is_some();
        }
        // The standard printing items need a printer in Windows.
        if matches!(cmd, Cmd::Print | Cmd::PrintSetup | Cmd::PageSetup | Cmd::PrintPreview) && crate::print_setup::printer_installed() == Some(false) {
            return false;
        }
        if matches!(cmd, Cmd::Print | Cmd::Layouts | Cmd::GroupSort | Cmd::Columns | Cmd::Filters | Cmd::SaveLayout | Cmd::SaveLayoutAs | Cmd::PageSetup | Cmd::PrintPreview) && self.planner_view().is_some() {
            return self.view == View::Projects || self.session.is_some();
        }
        if matches!(cmd, Cmd::Print | Cmd::Layouts | Cmd::GroupSort | Cmd::Columns | Cmd::Filters | Cmd::SaveLayout | Cmd::SaveLayoutAs | Cmd::PageSetup | Cmd::PrintPreview) && self.session.is_none() {
            return false;
        }
        if matches!(cmd, Cmd::HelpContents | Cmd::WhatsNew | Cmd::OnlineHelp | Cmd::ReportProblem | Cmd::TextSizeUp | Cmd::TextSizeDown | Cmd::TextSizeStandard | Cmd::HighContrast | Cmd::Language(_)) { return true; }
        if cmd == Cmd::Share { return self.can_share_project(); }
        if cmd == Cmd::ProgressLinks { return self.can_ask_for_progress(); }
        if !self.lan.active() { return true; }
        // A module the account's profile hides is unavailable (ADM-PRIVILEGES-2); the server enforces regardless.
        if !crate::privilege_ui::allows(self.lan.access(), cmd) { return false; }
        if self.lan.project_view().is_some() {
            // A scoped view keeps the workspace-wide commands. One list: Import (N5/N8), E-Mail settings
            // (I-EMAIL), the funding dictionary and its financial period calendars (FIN-ENT-DICT-2, c2 item 2) and
            // company calendars (CALENDARS-3) were each added on a separate line before; only the first line ran.
            return matches!(cmd, Cmd::Import | Cmd::ConnectAiAgent | Cmd::OpenShared | Cmd::SignOut | Cmd::CloseAll | Cmd::Exit | Cmd::Refresh | Cmd::ManageAccounts
                | Cmd::AdminPreferences | Cmd::UserPreferences | Cmd::MailSettings | Cmd::AdminCategories | Cmd::Currencies
                | Cmd::UnitsOfMeasure | Cmd::FundingDictionary | Cmd::FinancialPeriodCalendars | Cmd::CompanyCalendars
                | Cmd::CompanyCodes | Cmd::About | Cmd::ToggleStatusBar);
        }
        // N32/N33: while large text is deferred, only commands that look at the project stay available.
        if self.large_text_pending() && !crate::lan::large_text::allowed(cmd) { return false; }
        match cmd {
            Cmd::Commit | Cmd::Schedule => self.lan.can_edit() || self.lan.group_editable(),
            Cmd::ApplyActuals | Cmd::UpdateProgress | Cmd::RecalculateAssignmentCosts => self.lan.can_edit() && self.session.is_some(),
            // Reports, Tracking and their windows only read the open project (what is saved with them goes to the server's own routes).
            Cmd::Reports | Cmd::ReportsView | Cmd::Tracking | Cmd::TrackingView => self.session.is_some(),
            Cmd::Website => !self.lan.active() && self.session.is_some(),
            Cmd::Summarize | Cmd::SummarizeNow | Cmd::DeleteSummaries => self.session.is_some(),
            // All Projects works on this workspace file only (summaries_ui.rs).
            Cmd::SummarizeAll => false,
            Cmd::CutProject | Cmd::CopyProject | Cmd::DeleteProject => self.can_cut_copy_project(),
            Cmd::PasteProject => false,
            Cmd::ExpandTree | Cmd::CollapseTree | Cmd::CollapseTreeTo => matches!(self.view, View::Projects | View::Wbs),
            // Top Down sends its change to the server's top-down route (lan/top_down.rs).
            Cmd::TopDown => self.session.is_some() && self.lan.can_edit(),
            // The code dictionaries and calendars of the open project open for any member; their changes go to the server's own
            // Previews (lan/codes.rs, structure_codes.rs, calendars.rs) and a Viewer is refused there.
            Cmd::ActivityCodes | Cmd::AssignmentCodes | Cmd::ProjectCodes | Cmd::ResourceCodes | Cmd::RoleCodes | Cmd::Calendars
            | Cmd::ProjectExpenses | Cmd::GlobalChange | Cmd::GlobalChangeFile => self.session.is_some(),
            // Replace, Spell Check and Global Names change activity names: one Preview on the server's activity route.
            Cmd::Replace | Cmd::SpellCheck | Cmd::GlobalNames => self.session.is_some() && self.lan.can_edit(),
            Cmd::ResourcesByRole => self.session.is_some() && self.lan.can_edit(),
            // A person's layouts live in the server's layout store, never in the project (lan/layouts.rs).
            Cmd::Layouts | Cmd::SaveLayout | Cmd::SaveLayoutAs => self.session.is_some(),
            // The versions the server holds for the open project, read only.
            Cmd::RevisionHistory => self.can_see_history(),
            Cmd::LevelResources => self.lan.group_active(),
            Cmd::ActivityDetails => self.lan.can_edit(),
            Cmd::AssignResources | Cmd::AssignRoles | Cmd::CostAccounts | Cmd::Roles => self.lan.can_edit(),
            Cmd::Finance(_) => self.session.is_some(),
            Cmd::Add | Cmd::Delete if self.view == View::Resources => self.lan.can_edit(),
            Cmd::Add | Cmd::Delete | Cmd::WbsMove(_) | Cmd::PasteWbs if self.view == View::Wbs => self.lan.can_edit(),
            Cmd::CopyWbs => self.session.is_some() && self.view == View::Wbs,
            Cmd::CutWbs => self.lan.can_edit() && self.session.is_some() && self.view == View::Wbs,
            Cmd::WbsEarnedValue => self.lan.can_edit() && self.view == View::Wbs,
            Cmd::MergeDeleteWbs => self.lan.can_edit() && self.session.is_some() && self.view == View::Wbs,
            Cmd::WbsCategory => self.lan.can_edit() && self.session.is_some() && self.view == View::Wbs,
            Cmd::SelectByWbs => self.session.is_some() && self.view == View::Activities,
            Cmd::WorkProducts => self.lan.can_edit() && self.session.is_some(),
            // Risks, Project Issues and Project Thresholds add and delete their rows.
            Cmd::Add | Cmd::Delete if self.view.record_view() => self.lan.can_edit() && self.session.is_some(),
            Cmd::Add | Cmd::Delete | Cmd::AssignPredecessors | Cmd::AssignSuccessors | Cmd::AssignStepTemplates
            | Cmd::CutActivities | Cmd::PasteActivities | Cmd::RenumberActivities | Cmd::DissolveActivity | Cmd::UnlinkActivities
            | Cmd::LinkActivities | Cmd::IndentActivities | Cmd::OutdentActivities =>
                self.lan.can_edit() && self.view == View::Activities,
            Cmd::SelectAll if self.view == View::Projects => true,
            Cmd::CopyActivities | Cmd::SelectAll => self.session.is_some() && self.view == View::Activities,
            // U2 view choices and windows that only read: allowed in a shared workspace as they are locally.
            Cmd::Eps | Cmd::CustomizeDetails => true,
            // The Projects window has its own bars and time scale.
            Cmd::BarsDialog | Cmd::TimeScaleDialog => self.session.is_some() || self.view == View::Projects,
            Cmd::BarChartOptions => self.session.is_some(),
            Cmd::GanttOptions | Cmd::TableFontRow | Cmd::Columns | Cmd::Filters | Cmd::ProgressSpotlight | Cmd::StepTemplates => self.session.is_some(),
            Cmd::ProgressLine | Cmd::AutoReorganize | Cmd::ExportToExcel => self.session.is_some(),
            // Show All and Hide All need a curtain to act on (the standard behaviour greys both when the layout has none).
            Cmd::CurtainsShown(_) => self.session.is_some() && !self.visible_layout().gantt.curtains.is_empty(),
            // The Projects window's filters and list grouping act on the local workspace's project list, and
            // File > Recent Projects lists the local workspace's projects.
            Cmd::ProjectsGroup(eps) => eps,
            Cmd::ProjectsGroupBy(_) | Cmd::ProjectsColumns(_) => true,
            Cmd::ProjectsFilter(n) => n == 0,
            Cmd::RecentProject(_) => false,
            // Curves and shifts are resource details: they go to the server's resource Preview like the other resource edits.
            Cmd::ResourceCurves | Cmd::ResourceShifts => self.session.is_some(),
            // Views and checks that only read the downloaded project and show the result here (nothing is written to the
            // server): Group and Sort, Network Options, the critical path choices, Check Schedule, Project Checker (its own
            // server route) and the usage views.
            Cmd::GroupSort | Cmd::NetworkOptions | Cmd::CriticalGroupSort | Cmd::MorePaths | Cmd::FewerPaths | Cmd::SelectPaths
            | Cmd::ScheduleView(_) | Cmd::ScheduleViewThresholds | Cmd::ProjectChecker | Cmd::UsageSpreadsheet | Cmd::UsageProfile(_) => self.session.is_some(),
            // Fill Down and Assign Activity Codes send their changes through the same server routes as typing in the table.
            Cmd::FillDown | Cmd::AssignActivityCodes => self.lan.can_edit() && self.session.is_some() && self.view == View::Activities,
            Cmd::Issues | Cmd::Risks | Cmd::SendProject => self.session.is_some(),
            Cmd::SetDefaultProject => self.open_group_ids().len() > 1,
            Cmd::Thresholds | Cmd::IssueNavigator | Cmd::MonitorThresholds => self.session.is_some(),
            Cmd::ScheduleComparison | Cmd::CircularRelationships | Cmd::TraceDrivingPath => self.session.is_some(),
            Cmd::WindowAnalysis => self.store.is_some() || self.lan.active(),
            Cmd::WindowAnalysisExport => self.window_analysis.report.is_some(),
            // 0.4: read-only reports of the open project; the progress sheet's import is local only (its edits go through
            // the local Review Changes; a shared project says so).
            Cmd::ScheduleHealth | Cmd::ScheduleReports | Cmd::SubmissionPack | Cmd::ExportProgressSheet => self.session.is_some(),
            Cmd::TimeImpact => true,
            // A shared project's progress sheet import, its codes and thresholds imports and its file exports go through the
            // server's own routes (the browser's upload and download, files.rs); the same code on the desktop (browser
            // walkthrough 2 showed them working; the root-class rule: the desktop's shared project gets them too).
            Cmd::ImportProgressSheet => self.lan.can_edit() && self.session.is_some(),
            Cmd::ImportCodesXer | Cmd::ImportCodesXml | Cmd::ImportThresholdsXer => self.lan.can_edit() && self.session.is_some(),
            Cmd::Export => self.session.is_some(),
            Cmd::Print | Cmd::PageSetup | Cmd::PrintPreview | Cmd::AssignmentsWindow | Cmd::ActivityReport | Cmd::ExpenseReport | Cmd::EarnedCost => self.session.is_some(),
            Cmd::ProjectPortfolios | Cmd::Timesheets | Cmd::EnterpriseObs | Cmd::GlobalSecurity | Cmd::ExchangeTemplates | Cmd::JobServices | Cmd::Import | Cmd::ImportObsXer | Cmd::ImportObsXml => true,
            Cmd::UserDefinedFields => self.can_view_retained_activity_fields(),
            Cmd::MaintainBaselines | Cmd::AssignBaselines | Cmd::BaselineComparison => self.session.is_some(),
            // Tools > Check Schedule Report reads the downloaded revision and writes only its own file (SCHEDULE-021's
            // shared-mode report; open_dialog admits Dialog::CheckSchedule for a shared project), so any member runs it.
            Cmd::CheckSchedule => self.session.is_some(),
            Cmd::ConnectAiAgent | Cmd::OpenShared | Cmd::SignOut | Cmd::CloseAll | Cmd::Exit | Cmd::Refresh | Cmd::About | Cmd::ManageAccounts | Cmd::AdminPreferences | Cmd::AdminCategories | Cmd::Currencies | Cmd::UnitsOfMeasure | Cmd::ProjectAccess | Cmd::CompanyCodes | Cmd::ProjectCopyDelete | Cmd::WorkOffline | Cmd::UserPreferences | Cmd::FundingDictionary | Cmd::FinancialPeriodCalendars | Cmd::CompanyCalendars | Cmd::MailSettings | Cmd::GlobalChangeRules | Cmd::Reflections
            | Cmd::Go(Pane::Projects | Pane::Activities | Pane::Wbs | Pane::Resources, _)
            | Cmd::OpenSelectedProject | Cmd::Find | Cmd::FindNext | Cmd::SourceReport
            | Cmd::ShowDetails | Cmd::HideDetails | Cmd::ToggleDetails | Cmd::ShowTraceLogic
            | Cmd::ZoomIn | Cmd::ZoomOut | Cmd::ZoomFit | Cmd::RelationshipLines | Cmd::NetworkView | Cmd::VisualizerView
            | Cmd::HierarchyChart | Cmd::ChartArrange(_) | Cmd::ChartAlign(_) | Cmd::ChartTemplate(_) | Cmd::ChartCustomize | Cmd::ChartFontColors
            | Cmd::ShowTable | Cmd::ShowGantt | Cmd::LineNumbers | Cmd::ToggleStatusBar
            | Cmd::LaunchDocument | Cmd::LaunchPart(_) | Cmd::CriticalPaths(_) | Cmd::ShowTop(_) | Cmd::ShowBottom(_) | Cmd::AdditionalActivities
            | Cmd::ToggleHints | Cmd::ExpandAll | Cmd::CollapseAll | Cmd::CollapseTo
            | Cmd::ToggleToolbar(_) | Cmd::ResetToolbars
            | Cmd::TabGroupHorizontal | Cmd::TabGroupVertical | Cmd::TabGroupMerge | Cmd::TileHorizontally | Cmd::TileVertically => true,
            _ => false,
        }
    }
    /// True while the open project holds deferred large text, shared or standalone.
    pub(crate) fn large_text_pending(&self) -> bool {
        self.lan.large_text_pending() || self.session.as_ref().is_some_and(|s| s.deferral().is_some())
    }
    /// Reads the open standalone project whole (every notebook and feedback text), replacing the deferred session.
    /// Nothing was edited in a deferred session, so nothing is lost; the planner chooses the command again.
    fn hydrate_standalone(&mut self) -> Result<String, String> {
        let id = self.session.as_ref().ok_or("No project is open")?.document().input.project.id.clone();
        let mut session = Session::open(self.store.as_ref().ok_or("No workspace is open")?, &id)?;
        self.adopt_step_templates(&mut session);
        self.session = Some(session);
        self.step_draft = Default::default();
        self.notebook_draft = Default::default();
        self.layout_preview = None;
        self.refresh_layout();
        Ok("Read every note and feedback text of this project. Choose the command again.".into())
    }
    /// File > Sign Out in the browser: closes the open project (after the unsaved question), ends the session on the
    /// company's server and shows the sign-in window again.
    #[cfg(target_arch = "wasm32")]
    fn sign_out_now(&mut self, ctx: &egui::Context) {
        let Some(origin) = self.import_server() else {
            self.report(Err("You are not signed in.".into()));
            return;
        };
        if self.dirty() {
            self.report(Err("Save your changes first (File > Save Changes), then sign out.".into()));
            return;
        }
        if self.lan.active() && let Err(error) = self.perform(Action::Close, ctx) {
            self.report(Err(error));
            return;
        }
        match crate::sign_in_ui::start_sign_out(&origin, ctx) {
            Ok(receive) => {
                self.sign_out_job = Some(receive);
                self.report(Ok("Signing out...".into()));
            }
            Err(error) => self.report(Err(error)),
        }
    }
    /// Takes the answer of File > Sign Out when it arrives (the browser cannot wait on the server).
    #[cfg(target_arch = "wasm32")]
    fn poll_sign_out(&mut self, ctx: &egui::Context) {
        use std::sync::mpsc::TryRecvError;
        let Some(job) = &self.sign_out_job else { return };
        let answer = match job.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                return;
            }
            Err(TryRecvError::Disconnected) => Err("The request stopped before the server answered. Try again.".into()),
        };
        self.sign_out_job = None;
        let signed_out = answer.is_ok();
        self.report(answer);
        if signed_out {
            let origin = crate::sign_in_ui::fixed_origin(String::new());
            self.open_dialog(Dialog::SignIn(Box::new(crate::sign_in_ui::SignIn::new(origin))));
        }
    }
    /// Runs a menu item or toolbar button.
    pub(crate) fn run(&mut self, cmd: Cmd, ctx: &egui::Context) {
        // The first release shows the standalone app only: nothing that sends a hidden command runs it.
        if !crate::menus::shown(cmd) { return; }
        sam_storage::run_log::line(&format!("Command: {cmd:?}"));
        // The browser try-out answers the commands that need a workspace or a server itself (tryout.rs).
        #[cfg(target_arch = "wasm32")]
        if crate::tryout::intercept(self, cmd, ctx) { return; }
        if !self.command_available(cmd) {
            // N32 hydration: a command that needs the whole project, refused only because large text is still
            // deferred, starts the full read now; the planner chooses it again once every detail is read.
            if crate::lan::large_text::hydrates(self.large_text_pending(), self.lan.busy(), cmd)
                && crate::privilege_ui::refusal(self.lan.access(), cmd).is_none()
            {
                // A standalone deferred open reads the project whole from its own workspace file at once; a shared
                // one starts its full read in the background.
                let result = if self.lan.large_text_pending() {
                    self.start_shared_refresh(ctx).map(|()| crate::lan::large_text::HYDRATING.to_owned())
                } else {
                    self.hydrate_standalone()
                };
                self.report(result);
                return;
            }
            let why = self.command_hold(cmd)
.or_else(|| crate::privilege_ui::refusal(self.lan.access(), cmd))
.or_else(|| self.large_text_pending().then(|| crate::lan::large_text::REFUSAL.to_owned()))
.unwrap_or_else(|| self.unavailable_reason(cmd));
            // A plain reason, not a failure: the status line says why nothing happened (not red).
            self.message = why;
            self.failure = false;
            return;
        }
        // The red line of an earlier failure goes when the person moves on to another command.
        if self.failure {
            self.message.clear();
            self.failure = false;
        }
        match cmd {
            Cmd::New => self.request(Action::New, ctx),
            Cmd::Open => self.open_dialog(Dialog::OpenProject),
            Cmd::OpenShared => {
                let (origin, id) = self.lan.target();
                // The browser's server is always the page's own address.
                let origin = crate::sign_in_ui::initial_server(origin);
                self.open_dialog(Dialog::OpenShared { origin, id, together: self.lan.group_active(), picker: Default::default() });
            }
#[cfg(not(target_arch = "wasm32"))]
            Cmd::DatabaseConnectionSettings => match crate::connection_settings_ui::ConnectionSettings::new(self.workspace_path.clone()) {
                Ok(draft) => self.open_dialog(Dialog::DatabaseConnectionSettings(draft)),
                Err(error) => self.report(Err(error)),
            },
#[cfg(not(target_arch = "wasm32"))]
            Cmd::BringDatabase => self.open_dialog(Dialog::BringDatabase(Box::new(crate::compat_database_ui::BringDatabase::new(&self.workspace_path)))),
            #[cfg(not(target_arch = "wasm32"))]
            Cmd::OpenCompatDatabase => self.open_dialog(Dialog::OpenCompatDatabase(Box::new(crate::compat_database_ui::OpenCompatDatabase::new(&self.workspace_path)))),
#[cfg(not(target_arch = "wasm32"))]
            Cmd::EppmConnections => self.open_dialog(Dialog::EppmConnections(Box::new(crate::eppm_ui::EppmConnections::new()))),
#[cfg(not(target_arch = "wasm32"))]
            Cmd::StatusUpdates => self.open_dialog(Dialog::StatusUpdates(Box::new(crate::status_review_ui::StatusUpdates::new(&self.workspace_path)))),
            Cmd::Share => self.open_share_window(),
            Cmd::ProgressLinks => self.open_progress_links(),
            Cmd::Timesheets => {
                let origin = self.server_origin();
                self.open_dialog(Dialog::Timesheets(Box::new(crate::timesheets_ui::Timesheets::new(origin))));
            }
#[cfg(not(target_arch = "wasm32"))]
            Cmd::ProjectAccess => self.open_dialog(Dialog::ProjectAccess(crate::checkout_ui::Access::new(self))),
            Cmd::SetDefaultProject => self.open_default_project(),
#[cfg(not(target_arch = "wasm32"))]
            Cmd::ProjectCopyDelete => self.open_dialog(Dialog::ProjectCopyDelete(crate::project_copy_ui::CopyDelete::new(self))),
#[cfg(not(target_arch = "wasm32"))]
            Cmd::SendProject => self.open_dialog(Dialog::SendProject(crate::send_project_ui::SendProject::new(self))),
#[cfg(not(target_arch = "wasm32"))]
            Cmd::WorkOffline => self.open_dialog(Dialog::WorkOffline(crate::offline_ui::WorkOffline::new(self))),
            Cmd::ManageAccounts => {
                let (origin, _) = self.lan.target();
                self.open_dialog(Dialog::Accounts(crate::admin_ui::Accounts::new(crate::sign_in_ui::initial_server(origin))));
            }
            Cmd::AdminPreferences => {
                let origin = self.server_origin();
                self.open_dialog(Dialog::AdminPreferences(crate::admin_preferences_ui::AdminPreferences::new(origin)));
            }
            Cmd::UserPreferences => {
                let origin = self.server_origin();
                self.open_dialog(Dialog::UserPreferences(crate::preferences_ui::UserPreferences::new(origin)));
            }
            Cmd::MailSettings => {
                let origin = self.server_origin();
                self.open_dialog(Dialog::MailSettings(crate::mail_ui::MailSettings::new(origin)));
            }
            Cmd::Currencies | Cmd::UnitsOfMeasure => {
                let origin = self.server_origin();
                let page = if cmd == Cmd::UnitsOfMeasure { crate::currency_ui::Page::Units } else { crate::currency_ui::Page::Currencies };
                self.open_dialog(Dialog::Currencies(crate::currency_ui::Currencies::new(origin, page)));
            }
            Cmd::CompanyCalendars => {
                let origin = self.server_origin();
                self.open_dialog(Dialog::CompanyCalendars(Box::new(crate::company_calendars_ui::CompanyCalendars::new(origin))));
            }
            Cmd::FundingDictionary | Cmd::FinancialPeriodCalendars => {
                let origin = self.server_origin();
                // Admin > Financial Period Calendars is the standard window on the same workspace dictionary.
                let dictionary = if cmd == Cmd::FinancialPeriodCalendars { crate::funding_dictionary_ui::FundingDictionary::calendars(origin) } else { crate::funding_dictionary_ui::FundingDictionary::new(origin) };
                self.open_dialog(Dialog::FundingDictionary(dictionary));
            }
            Cmd::SignOut => {
                #[cfg(target_arch = "wasm32")]
                self.sign_out_now(ctx);
            }
            Cmd::CloseAll => self.request(Action::Close, ctx),
            Cmd::Commit => {
                let r = if self.lan.active() { self.start_shared_commit(ctx) } else { self.save() };
                self.report(r);
            }
            Cmd::Import if self.import_server().is_some() => self.open_dialog(Dialog::ImportXer {
                path: String::new(), encoding: "windows1252".into(),
                context: crate::exchange_formats_ui::default_context(), manager_policy: None, globals: Default::default(),
            }),
            Cmd::Import if self.lan.active() => self.open_dialog(Dialog::file(FileAction::Import, &self.workspace_path)),
            Cmd::Import => self.open_file_wizard(crate::import_export_wizards::Direction::Import),
#[cfg(not(target_arch = "wasm32"))]
            Cmd::UndoLastImport => self.open_dialog(Dialog::UndoImport(crate::undo_import_ui::UndoImport::new(self))),
            Cmd::ImportCodesXer => self.open_dialog(Dialog::file(FileAction::ImportCodesXer, &self.workspace_path)),
            Cmd::ImportCodesXml => self.open_dialog(Dialog::file(FileAction::ImportCodesXml, &self.workspace_path)),
            Cmd::ImportThresholdsXer => self.open_dialog(Dialog::file(FileAction::ImportThresholdsXer, &self.workspace_path)),
            Cmd::ImportObsXer => self.open_dialog(Dialog::file(FileAction::ImportObsXer, &self.workspace_path)),
            Cmd::ImportObsXml => self.open_dialog(Dialog::file(FileAction::ImportObsXml, &self.workspace_path)),
            Cmd::Export if self.lan.active() => self.open_dialog(Dialog::Formats(Box::new(crate::exchange_formats_ui::Page::shared_export(&self.workspace_path)))),
            Cmd::Export => self.open_file_wizard(crate::import_export_wizards::Direction::Export),
            Cmd::Print => {
                if let Some(view) = self.planner_view() {
                    let layout = self.planner_profiles.shown(view).map_or_else(
                        || sam_domain::planner_profiles::Layout::window_default(view), |(_, layout)| layout.clone(),
);
                    self.open_dialog(Dialog::PlannerPrint { view, layout: Box::new(layout) });
                    return;
                }
                self.refresh_layout();
                let path = self.default_print_path();
                // The standard built-in one, header and footer sections included). The Visualizer prints its own way.
                let setup = if self.visualizer_view && self.view == View::Activities { self.visible_layout().page.unwrap_or_default() } else { self.layout_page_setup() };
                self.open_dialog(Dialog::Print { setup: Box::new(setup), path });
            }
            // The standard Resource Assignments is a docked window of the main window (screenblk3); its "Layout:" button opens
            // the layouts.
            Cmd::AssignmentsWindow => self.open_docked(View::Assignments),
            Cmd::ActivityReport => {
                self.refresh_layout();
                self.open_dialog(Dialog::ActivityReport {
                    path: self.default_activity_report_path(),
                });
            }
            Cmd::SourceReport => match self
.session
.as_ref()
.ok_or_else(|| "No project".into())
.and_then(|s| sam_commands::source_report(s.document()))
            {
                Ok(report) => self.open_dialog(Dialog::SourceReport {
                    report: Box::new(report),
                }),
                Err(e) => self.report(Err(e)),
            },
            Cmd::ExportSource => {
                self.open_dialog(Dialog::file(FileAction::ExportSource, &self.workspace_path))
            }
            Cmd::NewWorkspace => {
                self.open_dialog(Dialog::file(FileAction::NewWorkspace, &self.workspace_path))
            }
            Cmd::OpenWorkspace => {
                self.open_dialog(Dialog::file(FileAction::OpenWorkspace, &self.workspace_path))
            }
            Cmd::BackupWorkspace => self.open_dialog(Dialog::file(FileAction::Backup, &self.workspace_path)),
            Cmd::ProjectPortfolios => self.open_dialog(Dialog::Portfolios(Box::default())),
            Cmd::SelectProjectPortfolio => self.open_dialog(Dialog::SelectPortfolio(Box::default())),
            Cmd::EnterpriseObs => self.open_dialog(Dialog::Obs(Box::default())),
            Cmd::GlobalSecurity => self.open_dialog(Dialog::GlobalSecurity(Box::default())),
            Cmd::ExchangeTemplates => self.open_dialog(Dialog::ExchangeTemplates(Box::default())),
            Cmd::JobServices => self.open_dialog(Dialog::Jobs(Box::default())),
            Cmd::WindowAnalysis => crate::window_analysis_windows::open_command(self),
            Cmd::WindowAnalysisExport => crate::window_analysis_windows::open_export(self),
            Cmd::ConnectAiAgent => crate::ai_agent_ui::open(self),
            Cmd::ScheduleHealth => crate::schedule_health_ui::open(self),
            Cmd::TimeImpact => crate::time_impact_ui::open(self),
            Cmd::ScheduleReports => crate::schedule_reports_ui::open(self),
            Cmd::SubmissionPack => crate::submission_pack_ui::open(self),
            Cmd::ExportProgressSheet => crate::progress_sheet_ui::open_export(self),
            Cmd::ImportProgressSheet => crate::progress_sheet_ui::open_import(self),
            Cmd::CircularRelationships => self.open_circular(),
            Cmd::TraceDrivingPath => self.open_driving_path(),
            Cmd::ScheduleComparison => {
                let page = crate::schedule_comparison_ui::ScheduleComparison::new(self);
                self.open_dialog(Dialog::ScheduleComparison(Box::new(page)));
            }
#[cfg(not(target_arch = "wasm32"))]
            Cmd::WorkspaceAdmin => {
                let admin = crate::workspace_admin_ui::WorkspaceAdmin::new(&self.workspace_path);
                self.open_dialog(Dialog::WorkspaceAdmin(Box::new(admin)));
            }
            // These need a local workspace or database, which the browser does not have.
            #[cfg(target_arch = "wasm32")]
            Cmd::DatabaseConnectionSettings | Cmd::OpenCompatDatabase | Cmd::BringDatabase | Cmd::EppmConnections | Cmd::StatusUpdates | Cmd::ProjectAccess
            | Cmd::ProjectCopyDelete | Cmd::SendProject | Cmd::WorkOffline | Cmd::UndoLastImport | Cmd::Reflections | Cmd::WorkspaceAdmin => {
                self.report(Err("This is not available in the browser.".into()));
            }
            Cmd::Exit => self.request(Action::Exit, ctx),
            Cmd::Undo | Cmd::Redo if self.saves_at_once() => self.undo_shared(cmd == Cmd::Redo, ctx),
            Cmd::Undo => self.undo_redo(false),
            Cmd::Redo => self.undo_redo(true),
            Cmd::Add => self.add(ctx),
            // enabled with a project selected; screenblk2).
            Cmd::Delete if self.view == View::Projects => self.delete_project(),
            Cmd::CutActivities if self.view == View::Projects => self.clip_project(true),
            Cmd::CopyActivities if self.view == View::Projects => self.clip_project(false),
            Cmd::PasteActivities if self.view == View::Projects => self.paste_project(),
            Cmd::Delete => self.delete(),
            Cmd::CutActivities if self.view == View::Resources => self.copy_selected_resources(true),
            Cmd::CopyActivities if self.view == View::Resources => self.copy_selected_resources(false),
            Cmd::PasteActivities if self.view == View::Resources => self.paste_selected_resources(),
            Cmd::CutActivities => { self.copy_selected_activities(true); self.hand_out_copied(ctx); }
            Cmd::CopyActivities => { self.copy_selected_activities(false); self.hand_out_copied(ctx); }
            Cmd::PasteActivities => self.ask_for_paste(ctx),
            Cmd::WbsMove(direction) => self.move_selected_wbs(direction),
            Cmd::CopyWbs => self.copy_selected_wbs(),
            Cmd::CutWbs => self.cut_selected_wbs(),
            Cmd::PasteWbs => self.paste_selected_wbs(),
            Cmd::WbsEarnedValue => self.open_wbs_earned_value(),
            Cmd::MergeDeleteWbs => self.open_wbs_merge_delete(),
            Cmd::WbsCategory => self.open_wbs_category_picker(),
            Cmd::SelectByWbs => self.open_select_by_wbs(),
            Cmd::AssignStepTemplates => self.open_step_template_picker(),
            Cmd::WorkProducts => self.open_work_products(),
            Cmd::Layouts | Cmd::GroupSort | Cmd::Columns | Cmd::Filters | Cmd::SaveLayout | Cmd::SaveLayoutAs if self.planner_view().is_some() => {
                if let Some(view) = self.planner_view() {
                    // The Projects window's chart as View > Bars or Time Scale applied it is saved with the layout
                    //.
                    let panel = crate::planner_profiles::Panel::new(&self.planner_profiles, view).with_chart(self.projects_chart_preview.clone());
                    self.open_dialog(Dialog::PlannerLayouts(Box::new(panel)));
                }
            }
            // A company project's layouts are the person's own and the ones shared with the project, kept in the server's
            // layout store: Open, Save and Save As all open that page and never touch the project (lan/layouts.rs).
            Cmd::Layouts | Cmd::SaveLayout | Cmd::SaveLayoutAs if self.lan.active() => self.open_shared_layouts(),
            // The reference's own windows (r17): Open Layout and Group and Sort, not the one big layouts window.
            Cmd::Layouts => self.open_open_layout(),
            Cmd::GroupSort => self.open_group_sort(),
            Cmd::Columns => self.open_columns_window(),
            Cmd::Filters => self.open_filters_window(),
            // Edit > Find opens the standard Find dialog on the activities table; elsewhere it still focuses the toolbar Find box.
            Cmd::Find if self.session.is_some() && self.view == View::Activities => {
                let draft = crate::find_dialog::Draft::new(&self.quick_find);
                self.open_dialog(Dialog::Find { draft: Box::new(draft) });
            }
            Cmd::Find => { self.toolbar_visible[11] = true; self.focus_find = true; },
            Cmd::ToggleDetails if self.phone => { self.phone_details = !self.phone_details; self.featviews.bottom = None; }
            Cmd::HideDetails if self.phone => { self.phone_details = false; self.featviews.bottom = None; }
            Cmd::ActivityDetails | Cmd::ShowDetails => { self.phone_details = true; self.details_visible = true; self.bottom_trace = false; self.featviews.bottom = None; }
            Cmd::ShowTraceLogic => { self.phone_details = true; self.details_visible = true; self.bottom_trace = true; self.featviews.bottom = None; }
            Cmd::HideDetails => { self.details_visible = false; self.featviews.bottom = None; }
            Cmd::ToggleStatusBar => {
                self.status_visible = !self.status_visible;
                if let Err(e) = crate::frame_tabs::save_status_visible(&self.workspace_path, self.status_visible) { self.report(Err(e)); }
            }
            Cmd::TabGroupHorizontal | Cmd::TabGroupVertical => {
                let orientation = if cmd == Cmd::TabGroupHorizontal { crate::frame_tabs::Orientation::Horizontal } else { crate::frame_tabs::Orientation::Vertical };
                if !self.frame.new_group(orientation) { self.report(Err("A new tab group needs a second tab in the focused group to move into it.".into())); }
            }
            Cmd::TabGroupMerge => { if !self.frame.merge() { self.report(Ok("There is only one tab group, so there is nothing to merge.".into())); } }
            Cmd::TileHorizontally | Cmd::TileVertically => {
                let orientation = if cmd == Cmd::TileHorizontally { crate::frame_tabs::Orientation::Horizontal } else { crate::frame_tabs::Orientation::Vertical };
                if !self.frame.tile(orientation) { self.report(Ok("Tiling needs at least two tab groups.".into())); }
            }
            Cmd::ToggleHints => { crate::theme::set_hints_enabled(ctx, !crate::theme::hints_enabled(ctx)); }
            Cmd::ToggleDetails => { self.details_visible = !self.details_visible; self.featviews.bottom = None; }
            Cmd::LaunchDocument => self.launch_document(),
            Cmd::LaunchPart(public) => self.launch_part(public),
            Cmd::AdditionalActivities => self.toggle_additional_activities(),
            Cmd::ShowTop(pane) => self.show_top_pane_choice(pane),
            Cmd::ShowBottom(pane) => self.show_bottom_pane_choice(pane),
            // The magnifiers act on what is in front: the network when it is shown, else the timescale.
            Cmd::ZoomIn | Cmd::ZoomOut if self.network_view && self.view == View::Activities => self.network_zoom.step(cmd == Cmd::ZoomIn),
            Cmd::ZoomIn => { self.zoom = (self.zoom / 2.).max(0.125); }
            Cmd::ZoomOut => { self.zoom = (self.zoom * 2.).min(16.); }
            Cmd::ZoomFit => { self.zoom = 1.; self.network_zoom.fit(); }
            Cmd::RelationshipLines => {
                // The button is the open layout's own setting (DependStyles show_depend): flip what the layout
                // shows now and keep it in the layout, so Save keeps it.
                let mut layout = self.visible_layout();
                let on = !layout.gantt.relationship_lines.unwrap_or(self.relationship_lines);
                self.relationship_lines = on;
                layout.gantt.relationship_lines = Some(on);
                self.layout_preview = Some(layout);
                self.refresh_layout();
            }
            Cmd::HierarchyChart => { self.featviews.top = None; self.toggle_chart() }
            Cmd::ChartArrange(n) => self.chart_arrange(n),
            Cmd::ChartAlign(n) => self.chart_align(n),
            Cmd::ChartTemplate(n) => self.chart_template(n),
            Cmd::ChartCustomize => self.chart_customize(),
            Cmd::ChartFontColors => self.chart_font_colors(),
            Cmd::ShowTable => { self.featviews.top = None; if let Some(k) = self.chart_kind() { self.charts.set_on(k, false); } self.chart_visible = false; self.network_view = false; self.visualizer_view = false; }
            Cmd::ShowGantt => { self.featviews.top = None; if let Some(k) = self.chart_kind() { self.charts.set_on(k, false); } self.chart_visible = true; self.network_view = false; self.visualizer_view = false; }
            Cmd::VisualizerView => {
                self.featviews.top = None; self.visualizer_view = true; self.network_view = false;
                if self.view != View::Activities && self.session.is_some() { self.view = View::Activities; }
                // The standard behaviour enables Tools > Visualizer with no project open and its Visualizer opens on a chosen project
                //: SAM asks for
                // the project, which then opens in the Visualizer view (screens2).
                if self.session.is_none() && !self.lan.active() { self.open_dialog(Dialog::OpenProject); }
            }
            Cmd::NetworkView => { self.featviews.top = None; self.network_view = true; self.visualizer_view = false; if self.view != View::Activities && self.session.is_some() { self.view = View::Activities; } }
            Cmd::NetworkOptions => {
                self.network_view = true;
                self.visualizer_view = false;
                if self.view != View::Activities && self.session.is_some() { self.view = View::Activities; }
                // Its own window (r17), not the combined layouts window.
                self.open_layout_part(crate::layout_windows::Part::Network);
            }
            Cmd::LineNumbers => { self.line_numbers = !self.line_numbers; }
            Cmd::ExpandTree => { self.fold_tree(false); crate::planner_table::request_fold(ctx, self.view, 0); }
            Cmd::CollapseTree => { self.fold_tree(true); crate::planner_table::request_fold(ctx, self.view, 1); }
            // The standard Collapse to opens with no level chosen.
            Cmd::CollapseTreeTo => { self.open_dialog(Dialog::CollapseTo { level: 0 }); }
            Cmd::CutProject => self.clip_project(true),
            Cmd::CopyProject => self.clip_project(false),
            Cmd::PasteProject => self.paste_project(),
            Cmd::DeleteProject => self.delete_project(),
            Cmd::DeleteSummaries => self.delete_project_summaries(),
            Cmd::ExpandAll if matches!(self.view, View::Projects | View::Wbs) => {
                self.fold_tree(false);
                crate::planner_table::request_fold(ctx, self.view, 0);
            }
            Cmd::ExpandAll => { self.collapsed_activity_groups.clear(); self.refresh_layout(); }
            // The standard View > Collapse All folds the Projects or WBS window's tree there.
            Cmd::CollapseAll if matches!(self.view, View::Projects | View::Wbs) => {
                self.fold_tree(true);
                crate::planner_table::request_fold(ctx, self.view, 1);
            }
            Cmd::CollapseAll => {
                self.collapsed_activity_groups = match &self.layout_report {
                    Some(Ok(report)) if !report.group_rows.is_empty() => report.group_rows.iter().map(crate::gantt::group_row_id).collect(),
                    _ => self.rows.items.iter().filter(|r| r.group).map(|r| r.id.clone()).collect(),
                };
                self.refresh_layout();
            }
            Cmd::CollapseTo => { self.open_dialog(Dialog::CollapseTo { level: 0 }); }
            Cmd::ToggleToolbar(i) => { if let Some(value) = self.toolbar_visible.get_mut(i as usize) { *value = !*value; } }
            Cmd::ResetToolbars => { self.toolbar_visible = crate::menus::TOOLBAR_DEFAULTS; self.focus_find = false; }
            Cmd::ScheduleView(i) => {
                let result = crate::layouts::SCHEDULE_VIEW_CHECKS.get(i as usize).copied()
.ok_or_else(|| "Unknown schedule check".to_string())
.and_then(|check| self.toggle_schedule_view(check));
                if let Err(error) = result {
                    // A plain reason, in the ordinary colour: the project just needs scheduling first.
                    self.message = error;
                    self.failure = false;
                }
            }
            Cmd::ScheduleViewThresholds => {
                if let Err(error) = self.toggle_schedule_thresholds() { self.report(Err(error)); }
            }
            Cmd::FindNext => {
                let ids: Vec<_> = self.activity_rows.items.iter().filter(|r| !r.group).map(|r| r.id.clone()).collect();
                if !ids.is_empty() {
                    let next = ids.iter().position(|id| id == &self.selected).map_or(0, |i| (i + 1) % ids.len());
                    if self.select_activity(ids[next].clone()) {
                        self.find_scroll_to = Some(ids[next].clone());
                        if let Some(a) = self.session.as_ref().and_then(|s| s.document().input.activities.iter().find(|a| a.id == self.selected)) {
                            self.selected_wbs = a.wbs.clone();
                        }
                    }
                }
            }
            // The reference's Save Layout As window (layout_windows.rs), not the shared layouts window.
            Cmd::SaveLayoutAs => self.open_save_layout_as(),
            Cmd::SaveLayout => {
                let name = self.session.as_ref().and_then(|s| s.state().activity_layouts.active.clone());
                if let Some(name) = name {
                    let layout = self.visible_layout();
                    if layout.uses_visualizer_curtains()
                        || self.session.as_ref().is_some_and(|s| s.state().activity_layouts.current().uses_visualizer_curtains())
                    {
                        self.layout_dialog();
                        return;
                    }
                    let result = self.session.as_mut().ok_or_else(|| "No open project".to_string())
.and_then(|s| s.save_activity_layout(&name, layout, true))
.map(|()| "Layout saved . Commit to keep it.".to_string());
                    if result.is_ok() { self.layout_preview = None; self.refresh_layout(); }
                    self.report(result);
                } else { self.open_save_layout_as(); }
            }
            Cmd::AssignPredecessors | Cmd::AssignSuccessors => {
                // UI-02: Select Activity with several activities at once; the Relationships tab keeps the single-link form.
                if !self.selected.is_empty() {
                    self.open_link_picker(cmd == Cmd::AssignPredecessors);
                }
            }
            // The standard Assign Activity Codes window over the selected activities.
            Cmd::AssignActivityCodes => { let ids = self.assign_targets(); if !ids.is_empty() { self.open_assign_activity_codes(ids); } }
            // The standard Assign Resources window.
            Cmd::AssignResources => {
                let id = self.selected.clone();
                if id.is_empty() { self.report(Err("Select an activity first, then choose Assign > Resources.".into())); } else { self.open_assign_resources(&id); }
            }
            // The standard Assign Roles window: Edit > Assign > Roles and the Assign toolbar.
            Cmd::AssignRoles => { let id = self.selected.clone(); if !id.is_empty() { self.open_assign_roles(&id); } }
            Cmd::OpenSelectedProject => {
                let id = self.selected_project.clone();
                // A selected EPS row opens nothing.
                if !id.is_empty() && !self.projects.items.iter().any(|r| r.group && r.id == id) {
                    self.request(Action::Open(id), ctx);
                    if self.dialog.is_none() && !self.failure { self.view = View::Activities; }
                }
            }
            Cmd::Go(pane, clear_filter) => {
                self.view = view_of(pane);
                if clear_filter {
                    self.filter.clear();
                }
                self.detail = crate::menus::detail_index(pane, crate::menus::Body::General);
            }
            Cmd::Refresh => self.request(Action::Refresh, ctx),
            // The standard behaviour opens these as docked windows of the main window (screenblk3).
            Cmd::Issues => self.open_docked(View::Issues),
            Cmd::Risks => self.open_docked(View::Risks),
            Cmd::Thresholds => self.open_docked(View::Thresholds),
            // The standard Tracking and Reports windows, with or without a project open.
            Cmd::TrackingView => self.open_docked(View::Tracking),
            Cmd::ReportsView => self.open_docked(View::Reports),
            Cmd::BatchReports => self.open_report_batches(),
            Cmd::IssueNavigator => self.control_windows.navigator_open = true,
            Cmd::MonitorThresholds => self.control_windows.monitor_open = true,
            Cmd::MaintainBaselines => self.maintain_baselines(),
            Cmd::AssignBaselines => {
                // The standard behaviour offers Assign Baselines only with a project open; reached without one (a toolbar, a shortcut)
                // it says so instead of failing.
                let Some(session) = self.session.as_ref() else {
                    self.report(Err("Open a project to assign its baselines.".into()));
                    return;
                };
                // The standard window shows all four slots at once.
                let slots = crate::baselines::SLOTS
.into_iter()
.map(|slot| (slot, session.state().baseline_assignments.get(&slot).cloned().unwrap_or_default()))
.collect();
                let summaries = session.list_baselines();
                self.open_dialog(Dialog::AssignBaselines { summaries, slots, picking: None });
            }
            Cmd::BaselineComparison => self.comparison_dialog(),
            Cmd::PerformanceInputs => self.open_performance(),
            Cmd::EarnedCost => self.open_earned_cost(),
            Cmd::Calendars => {
                if let Some(session) = &self.session {
                    self.open_dialog(Dialog::Calendar {
                        copy: Default::default(),
                        adding: false,
                        calendar: Box::new(session.document().input.calendar.clone()),
                        compat: Box::default(),
                    });
                }
                else if !self.lan.active() {
                    // The standard behaviour opens Calendars with no project: the workspace's Global and Resource catalog.
                    self.open_global_calendars();
                }
            }
            // the workspace's lists (global_dictionary_window.rs). A project keeps its own copies; a shared server its own routes.
            Cmd::UserDefinedFields | Cmd::ActivityCodes | Cmd::AssignmentCodes | Cmd::ProjectCodes | Cmd::ResourceCodes | Cmd::RoleCodes
            | Cmd::Roles | Cmd::CostAccounts
                if self.session.is_none() && !self.lan.active() =>
            {
                self.open_workspace_list(cmd);
            }
            Cmd::UserDefinedFields => self.open_dialog(Dialog::ActivityFields { manager: Box::default() }),
            Cmd::ActivityCodes => self.open_dialog(Dialog::ActivityCodes { manager: Box::default() }),
            Cmd::CompanyCodes => self.open_dialog(Dialog::CompanyCodes(crate::company_codes_ui::Shared::new(self.lan.target().0))),
            Cmd::AssignmentCodes => self.open_dialog(Dialog::AssignmentCodes { manager: Box::default() }),
            Cmd::ProjectCodes => self.open_dialog(Dialog::EnterpriseCodes { manager: Box::new(crate::enterprise_codes_ui::Manager::new(sam_domain::structure_codes::Subject::Project)) }),
            Cmd::ResourceCodes => self.open_dialog(Dialog::EnterpriseCodes { manager: Box::new(crate::enterprise_codes_ui::Manager::new(sam_domain::structure_codes::Subject::Resource)) }),
            Cmd::RoleCodes => self.open_dialog(Dialog::EnterpriseCodes { manager: Box::new(crate::enterprise_codes_ui::Manager::new(sam_domain::structure_codes::Subject::Role)) }),
            Cmd::Roles => self.open_dialog(Dialog::Roles { manager: Box::default() }),
            Cmd::CostAccounts => self.open_dialog(Dialog::CostAccounts {
                manager: Box::default(),
            }),
            Cmd::ExpenseReport => self.open_expense_report(),
            Cmd::Schedule => self.schedule_dialog(),
            Cmd::RenumberActivities => self.open_activity_renumber(),
            Cmd::DissolveActivity => self.dissolve_selected(),
            Cmd::UnlinkActivities => {
                if let Some(session) = &self.session {
                    let project = &session.document().input.project.id;
                    let activities = self.ordered_activity_selection().into_iter()
.map(|activity| sam_domain::ActivityKey { project: project.clone(), activity }).collect();
                    if let Err(error) = self.apply(Command::UnlinkActivities { activities }) {
                        self.report(Err(error));
                    }
                }
            }
            Cmd::CheckSchedule => self.open_check_schedule(),
            Cmd::ProjectChecker => self.open_project_checker(),
            Cmd::LevelResources => self.leveling_dialog(),
            Cmd::Replace => {
                if self.view == View::Projects && self.lan.active() {
                    self.report(Err("Replace works on the activity names of the open company project. Rename a project in its Project Details.".into()));
                } else if self.view == View::Projects {
                    let draft = crate::find_replace::Draft::for_projects(&self.quick_find);
                    self.open_dialog(Dialog::FindReplace { draft: Box::new(draft) });
                } else if self.session.is_some() {
                    let draft = crate::find_replace::Draft::new(&self.quick_find);
                    self.open_dialog(Dialog::FindReplace { draft: Box::new(draft) });
                } else { self.report(Err("Open a project to use Replace.".into())); }
            }
            Cmd::FillDown => {
                let table = self.main_cell_table();
                self.fill_down(table);
            }
            Cmd::SpellCheck => {
                if self.view == View::Projects && self.lan.active() {
                    self.report(Err("Spell Check works on the activity names of the open company project. Rename a project in its Project Details.".into()));
                } else if self.view == View::Projects {
                    let names: Vec<(String, String)> = self.projects.items.iter().filter(|r| !r.group).map(|r| (r.id.clone(), r.name.clone())).collect();
                    self.open_dialog(Dialog::SpellCheck { draft: Box::new(crate::spell_check::Draft::for_projects(&names)) });
                } else if let Some(session) = self.session.as_ref() {
                    let draft = crate::spell_check::Draft::new(session);
                    self.open_dialog(Dialog::SpellCheck { draft: Box::new(draft) });
                } else { self.report(Err("Open a project to use Spell Check.".into())); }
            }
            // The standard Global Change list: greyed in with no project, so SAM says why.
            Cmd::GlobalChange => {
                if self.session.is_none() {
                    self.report(Err("Open a project to use Global Change.".into()));
                    return;
                }
                self.open_dialog(Dialog::GlobalChangeRules(Box::new(crate::global_change_ui::GlobalChangeRules::new(self))));
            }
            Cmd::GlobalNames => {
                let Some(session) = self.session.as_ref() else {
                    self.report(Err("Open a project to use Global Change.".into()));
                    return;
                };
                let draft = crate::global_names::Draft::new(session);
                self.open_dialog(Dialog::GlobalNames { draft: Box::new(draft) });
            }
            Cmd::GlobalChangeRules => self.open_dialog(Dialog::GlobalChangeRules(Box::new(crate::global_change_ui::GlobalChangeRules::new(self)))),
#[cfg(not(target_arch = "wasm32"))]
            Cmd::Reflections => self.open_dialog(Dialog::Reflections(Box::new(crate::reflection_ui::Reflections::new(self)))),
            Cmd::GlobalChangeFile => {
                let Some(session) = self.session.as_ref() else {
                    self.report(Err("Open a project to use a Global Change specification.".into()));
                    return;
                };
                let draft = crate::pcf_ui::Draft::new(session, &self.workspace_path);
                self.open_dialog(Dialog::GlobalChangeFile { draft: Box::new(draft) });
            }
            Cmd::ApplyActuals => {
                let date = self.session.as_ref().map(|s| s.document().input.project.data_date.clone()).unwrap_or_default();
                self.open_dialog(Dialog::ApplyActuals { date, shown: None, draft: Box::new(crate::apply_actuals_ui::Draft::new()) });
            }
            Cmd::RecalculateAssignmentCosts => self.open_dialog(Dialog::RecalculateAssignmentCosts { synchronize: true }),
            Cmd::UpdateProgress => {
                let date = self.session.as_ref().map(|s| s.document().input.project.data_date.clone()).unwrap_or_default();
                let ids: Vec<String> = self.selected_activities.iter().cloned().collect();
                // The standard behaviour opens on All highlighted activities.
                self.open_dialog(Dialog::UpdateProgress { date, selected_only: false, ids, shown: None });
            }
            Cmd::Reports => self.open_report_wizard(),
            Cmd::Website => self.open_website_dialog(),
            Cmd::SummarizeAll => self.open_dialog(Dialog::SummarizeAll { draft: Box::default() }),
            Cmd::BarChartOptions => {
                self.run(Cmd::BarsDialog, ctx);
                crate::bar_chart_options::open(ctx, &self.visible_layout().gantt);
            }
            Cmd::SummarizeNow => {
                let done = if self.lan.active() {
                    self.queue_shared_summary(sam_commands::summaries::Change::Summarize { period: Some("totals".into()), financial_calendar: None }).map(|()| "Reading the server's Preview...".to_owned())
                } else {
                    self.apply(sam_commands::Command::Summarize { period: Some("totals".into()) }).map(|()| String::new())
                };
                match done {
                    Ok(said) if said.is_empty() => {
                        self.info_box = Some(("Information".into(), "Summarization of data for the selected project(s) was successful.".into()));
                        self.report(Ok("Summary stored. Commit (F10) saves it; Undo removes it.".into()));
                    }
                    Ok(said) => self.report(Ok(said)),
                    Err(e) => self.report(Err(e)),
                }
            }
            Cmd::Summarize => {
                let calendars = self.session.as_ref().map(crate::summaries_ui::calendars_of).unwrap_or_default();
                self.open_dialog(Dialog::Summarize { draft: Box::new(crate::summaries_ui::Draft::new(calendars)) });
            }
            Cmd::TopDown => {
                let draft = self.session.as_ref().map(|s| crate::top_down_ui::Draft::new(s.document())).unwrap_or_default();
                self.open_dialog(Dialog::TopDown { draft: Box::new(draft) });
            }
            Cmd::Tracking => self.open_dialog(Dialog::Tracking { draft: Box::default() }),
            Cmd::AdminCategories => {
                let origin = self.server_origin();
                self.open_dialog(Dialog::AdminCategories(crate::categories_ui::AdminCategories::new(origin)));
            }
            Cmd::Finance(tab) => self.open_dialog(Dialog::Finance {
                manager: Box::new(crate::finance_ui::Manager::new(match tab {
                    0 => crate::finance_ui::Tab::Periods,
                    1 => crate::finance_ui::Tab::Funding,
                    _ => crate::finance_ui::Tab::Budget,
                })),
            }),
            Cmd::RevisionHistory => {
                if self.lan.active() {
                    self.open_history_window();
                } else if let Some(id) = self.history_id() {
                    self.open_dialog(Dialog::History { id });
                }
            }
            Cmd::About => self.open_dialog(Dialog::About),
            Cmd::ReportProblem => self.report_problem(),
            Cmd::HelpContents => self.open_help(ctx, true),
            Cmd::WhatsNew => self.open_dialog(Dialog::WhatsNew),
            Cmd::OnlineHelp => ctx.open_url(egui::OpenUrl::new_tab(crate::help::online_help().0)),
            Cmd::TextSizeUp | Cmd::TextSizeDown | Cmd::TextSizeStandard | Cmd::HighContrast | Cmd::Language(_) => {
                self.display = match cmd {
                    Cmd::TextSizeUp => crate::accessibility::Settings { percent: crate::accessibility::step(self.display.percent, 1), ..self.display },
                    Cmd::TextSizeDown => crate::accessibility::Settings { percent: crate::accessibility::step(self.display.percent, -1), ..self.display },
                    Cmd::TextSizeStandard => crate::accessibility::Settings { percent: crate::accessibility::STANDARD, ..self.display },
                    Cmd::Language(code) => crate::accessibility::Settings { language: Some(code), ..self.display },
                    _ => crate::accessibility::Settings { high_contrast: !self.display.high_contrast, ..self.display },
                };
                crate::accessibility::apply(ctx, self.display);
                if let Err(e) = crate::accessibility::save(&self.workspace_path, self.display) { self.report(Err(e)); }
            }
            Cmd::LinkActivities | Cmd::IndentActivities | Cmd::OutdentActivities | Cmd::SelectAll | Cmd::Eps | Cmd::ResourceCurves | Cmd::GanttOptions | Cmd::BarsDialog | Cmd::TimeScaleDialog | Cmd::TableFontRow | Cmd::ProgressSpotlight
            | Cmd::CurtainsShown(_) | Cmd::ProjectsFilter(_) | Cmd::ProjectsGroup(_) | Cmd::ProjectsGroupBy(_) | Cmd::ProjectsColumns(_) | Cmd::UsageSpreadsheet | Cmd::UsageProfile(_)
            | Cmd::CustomizeDetails | Cmd::RecentProject(_) | Cmd::ResourceShifts | Cmd::StepTemplates
            | Cmd::ProgressLine | Cmd::AutoReorganize | Cmd::ExportToExcel | Cmd::StoredImages | Cmd::ExternalApplications | Cmd::PrintSetup | Cmd::PageSetup | Cmd::PrintPreview | Cmd::ProjectExpenses | Cmd::ResourcesByRole
            | Cmd::CriticalPaths(_) | Cmd::MorePaths | Cmd::FewerPaths | Cmd::SelectPaths | Cmd::CriticalGroupSort => {
                self.run_menu_command(cmd, ctx);
            }
        }
    }
    /// The name Local Help keys its context topic on.
    pub(crate) fn view_name(&self) -> &'static str {
        match self.view {
            View::Projects => "Projects",
            View::Activities => "Activities",
            View::Wbs => "Wbs",
            View::Resources => "Resources",
            View::Assignments => "Assignments",
            View::Risks => "Risks",
            View::Issues => "Issues",
            View::Thresholds => "Thresholds",
            View::Tracking => "Tracking",
            View::Reports => "Reports",
            View::WindowAnalysis => "Window Analysis",
        }
    }
    /// F1 and Help > Local Help. F1 opens the online location instead when Admin Preferences say so.
    fn open_help(&mut self, ctx: &egui::Context, menu: bool) {
        if !menu {
            if let (url, true) = crate::help::online_help() {
                ctx.open_url(egui::OpenUrl::new_tab(url));
                return;
            }
        }
        self.open_dialog(Dialog::Help(crate::help::HelpState::for_view(self.view_name())));
    }
    fn schedule_dialog(&mut self) {
        if self.lan.group_editable() {
            self.open_group_schedule();
            return;
        }
        if self.loops_instead_of_schedule() {
            return;
        }
        if self.lan.active() {
            if self.lan.can_edit() {
                if let Some(s) = &self.session {
                    self.open_dialog(Dialog::SharedSchedule {
                        date: s.document().input.project.data_date.clone(), settings: Box::new(s.document().settings.clone()),
                    });
                }
            }
            return;
        }
        if !self.open_projects.other.is_empty() {
            self.open_group_schedule();
            return;
        }
        if let Some(s) = &self.session {
            if !s
.document()
.input
.activities
.iter()
.any(|a| a.activity_type == "resource_dependent")
                // A legacy project still opens the dialog: Convert to Scheduling Rules is offered there, and the
                // dialog states why Schedule waits for it (since E3 the admission check refuses legacy projects).
                && !sam_commands::compat_conversion::is_legacy(s.document())
                && let Err(error) = sam_commands::require_schedule_calculation(s.document())
            {
                self.report(Err(error));
                return;
            }
            self.open_dialog(Dialog::Schedule {
                date: s.document().input.project.data_date.clone(),
                log: String::new(),
            });
        }
    }
    fn delete(&mut self) {
        // Risks, Project Issues and Project Thresholds: The standard question for the chosen row.
        if self.docked_delete() {
            return;
        }
        if self.view == View::Resources {
            if let Some(s) = &self.session
                && let Err(error) = sam_commands::require_resource_directory_edit(s.document())
            {
                self.report(Err(error));
                return;
            }
            if self.session.as_ref().is_some_and(|s| {
                s.document()
.resource_directory
.iter()
.any(|r| r.id == self.selected_resource)
            }) {
                self.open_dialog(Dialog::DeleteResource {
                    id: self.selected_resource.clone(),
                });
            }
            return;
        }
        if self.view == View::Activities && !self.selected.is_empty() {
            self.open_dialog(Dialog::Delete {
                id: self.selected.clone(),
                wbs: false,
            });
        } else if self.view == View::Wbs {
            // UI-02: an element with children or activities offers Merge or Delete instead.
            let occupied = self.session.as_ref().is_some_and(|s| {
                let doc = s.document();
                doc.input.wbs.iter().any(|w| w.id == self.selected_wbs && w.parent.is_some())
                    && crate::editing_dialogs::wbs_contents(doc, &self.selected_wbs) != (0, 0, 0)
            });
            if occupied {
                return self.open_wbs_merge_delete();
            }
            self.open_dialog(Dialog::Delete {
                id: self.selected_wbs.clone(),
                wbs: true,
            });
        }
    }
    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() || self.lan.busy() {
            return;
        }
        // The table's own keys first (cell_edit.rs): F2 and typing edit the current cell; arrows, Enter and Tab move
        // it; Ctrl+E fills down; Shift+Ctrl+C and Shift+Ctrl+V copy and paste a range (before Ctrl+C and Ctrl+V).
        let table = self.main_cell_table();
        self.cell_keys(ctx, table);
        let cell_open = self.cells.get(table).editing.is_some();
        // The standard Shift+F12: Tools > Disable Auto-Reorganization.
        if self.session.is_some() && ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::F12)) {
            self.run(Cmd::AutoReorganize, ctx);
        }
        // The standard help keys: Ctrl+Alt+F1 Online Help, Ctrl+F1 Local Help, Alt+F1 Hint Help; F1 context help.
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::ALT, Key::F1)) {
            self.run(Cmd::OnlineHelp, ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F1)) {
            self.run(Cmd::HelpContents, ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::F1)) {
            self.run(Cmd::ToggleHints, ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1)) {
            self.open_help(ctx, false);
        }
        for (modifiers, key, command) in [
            (Modifiers::COMMAND, Key::Plus, Cmd::TextSizeUp),
            (Modifiers::COMMAND, Key::Equals, Cmd::TextSizeUp),
            (Modifiers::COMMAND, Key::Minus, Cmd::TextSizeDown),
            (Modifiers::COMMAND, Key::Num0, Cmd::TextSizeStandard),
        ] {
            if ctx.input_mut(|i| i.consume_key(modifiers, key)) { self.run(command, ctx); }
        }
        // Microsoft Project's keys for links and summaries, in a shared project too.
        if self.view == View::Activities && !ctx.egui_wants_keyboard_input() && !cell_open {
            for (modifiers, key, command) in [
                (Modifiers::COMMAND | Modifiers::SHIFT, Key::F2, Cmd::UnlinkActivities),
                (Modifiers::COMMAND, Key::F2, Cmd::LinkActivities),
                (Modifiers::ALT | Modifiers::SHIFT, Key::ArrowRight, Cmd::IndentActivities),
                (Modifiers::ALT | Modifiers::SHIFT, Key::ArrowLeft, Cmd::OutdentActivities),
                // Smaller and larger units on the time scale: Ctrl+/ and Ctrl+*.
                (Modifiers::COMMAND, Key::Slash, Cmd::ZoomIn),
                (Modifiers::COMMAND | Modifiers::SHIFT, Key::Num8, Cmd::ZoomOut),
            ] {
                if ctx.input_mut(|i| i.consume_key(modifiers, key)) { self.run(command, ctx); }
            }
            // Plus is Shift and the key of = on many keyboards.
            for (key, open) in [(Key::Minus, false), (Key::Plus, true), (Key::Equals, true)] {
                if ctx.input_mut(|i| i.consume_key(Modifiers::ALT | Modifiers::SHIFT, key)) { self.fold_summary(open); }
            }
        }
        if self.lan.active() {
            for (modifiers, key, command) in [
                (Modifiers::COMMAND, Key::O, Cmd::OpenShared),
                (Modifiers::COMMAND, Key::W, Cmd::CloseAll),
                (Modifiers::COMMAND, Key::F, Cmd::Find),
                // The keys the browser would take for itself (print, save the page) are the app's in the browser (index.html).
                (Modifiers::COMMAND, Key::P, Cmd::Print),
                (Modifiers::COMMAND, Key::S, Cmd::Commit),
                (Modifiers::NONE, Key::F5, Cmd::Refresh),
                (Modifiers::NONE, Key::F9, Cmd::Schedule),
                (Modifiers::NONE, Key::F10, Cmd::Commit),
            ] {
                if ctx.input_mut(|i| i.consume_key(modifiers, key)) {
                    self.run(command, ctx);
                }
            }
            // Insert and Delete, where the menu has them on; an open cell and a text field keep them.
            if !ctx.egui_wants_keyboard_input() && !cell_open {
                if self.command_available(Cmd::Add) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Insert)) { self.add(ctx); }
                if self.command_available(Cmd::Delete) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete)) { self.delete(); }
            }
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::N)) {
            self.request(Action::New, ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::O)) {
            self.open_dialog(Dialog::OpenProject);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::W)) {
            self.request(Action::Close, ctx);
        }
        // Ctrl+S saves too: pressed out of habit it did nothing here and said nothing (24 Dec, a first-time user's walk).
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F10) || i.consume_key(Modifiers::COMMAND, Key::S)) {
            // In the browser try-out Save is the try-out's own (its pop-up), as from the menu.
            if in_tryout() {
                self.run(Cmd::Commit, ctx);
            } else {
                let r = self.save();
                self.report(r);
            }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::F9)) {
            self.leveling_dialog();
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F9)) {
            self.schedule_dialog();
        }
        if (self.session.is_some() || self.view == View::Projects) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F7)) {
            self.run(Cmd::SpellCheck, ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5)) {
            self.request(Action::Refresh, ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            self.run(Cmd::Find, ctx);
        }
        // U2: The standard Print (Ctrl+P), Replace (Ctrl+R) and Find Next (F3) keys.
        if self.command_available(Cmd::Print) && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::P)) {
            self.run(Cmd::Print, ctx);
        }
        if (self.session.is_some() || self.view == View::Projects) && self.command_available(Cmd::Replace) && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::R)) {
            self.run(Cmd::Replace, ctx);
        }
        if self.enabled(When::FindMatches) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F3)) {
            self.run(Cmd::FindNext, ctx);
        }
        // An open cell editor keeps the keys (a list cell holds no text focus).
        if !ctx.egui_wants_keyboard_input() && !cell_open {
            if self.view == View::Wbs {
                // WBS window shortcuts (WBS-3): cut, copy and paste a branch; move up, down, out and in.
                match take_clipboard_key(ctx) {
                    Some(ClipboardKey::Cut) => self.cut_selected_wbs(),
                    Some(ClipboardKey::Copy) => self.copy_selected_wbs(),
                    Some(ClipboardKey::Paste) => self.paste_selected_wbs(),
                    None => {}
                }
                for (key, direction) in [
                    (Key::ArrowUp, sam_domain::wbs::Move::Up),
                    (Key::ArrowDown, sam_domain::wbs::Move::Down),
                    (Key::ArrowLeft, sam_domain::wbs::Move::Left),
                    (Key::ArrowRight, sam_domain::wbs::Move::Right),
                ] {
                    if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, key)) { self.move_selected_wbs(direction); }
                }
            }
            if self.view == View::Activities {
                if (self.session.is_some() || self.view == View::Projects) && self.command_available(Cmd::SelectAll) && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) { self.run(Cmd::SelectAll, ctx); }
                // Edit > Cut, Copy and Paste of the selected activities (help, Using Shortcut Keys: Ctrl+X, Ctrl+C,
                // Ctrl+V copy and paste the selected data object).
                match take_clipboard(ctx) {
                    Some((key @ (ClipboardKey::Cut | ClipboardKey::Copy), _)) => { self.copy_selected_activities(key == ClipboardKey::Cut); self.hand_out_copied(ctx); }
                    Some((ClipboardKey::Paste, Some(text))) => { self.paste_wait = 0; self.paste_text(&text); }
                    Some((ClipboardKey::Paste, None)) => self.paste_selected_activities(),
                    None => self.drive_paste(ctx),
                }
            }
            // The keys do what their menu items do, and nothing where the item is greyed (the standard behaviour: Ins, Del, Ctrl+Z and
            // Ctrl+Y act only when Edit > Add, Delete, Undo and Redo are available; edit_rules.rs rules 5 and 6).
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Insert)) {
                if self.view == View::Projects {
                    self.request(Action::New, ctx);
                } else if self.command_available(Cmd::Add) {
                    self.add(ctx);
                }
            }
            if self.command_available(Cmd::Delete) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete)) {
                self.delete();
            }
            if self.command_available(Cmd::Undo) && self.enabled(When::CanUndo) && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z)) {
                self.undo_redo(false);
            }
            if self.command_available(Cmd::Redo) && self.enabled(When::CanRedo) && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Y)) {
                self.undo_redo(true);
            }
        }
    }
    fn details(&mut self, ui: &mut egui::Ui) {
        // Each of these forms scrolls inside the pane, both ways, with bars you can see (r13-uiwalk4).
        if self.view.docked() {
            crate::theme::details_scroll(ui, "details-body-docked", true, |ui| self.docked_details(ui));
            return;
        }
        if self.show_bottom_pane(ui) {
            return;
        }
        if self.bottom_trace && self.view == View::Activities {
            self.trace_logic_panel(ui);
            return;
        }
        if self.view == View::Resources {
            crate::theme::details_scroll(ui, "details-body-resources", true, |ui| self.resource_details(ui));
            return;
        }
        if self.view == View::Projects
            && let Some(band) = self.projects.items.iter().find(|r| r.group && r.id == self.selected_project).cloned()
        {
            // An EPS row selected: The standard behaviour shows it in Details > General as EPS ID and EPS Name
            // and keeps all its Details tabs: the same strip as a project's.
            // General shows the EPS; SAM keeps no EPS-level data for the other tabs, which stay empty.
            let tabs = crate::menus::detail_tabs(Pane::Projects);
            let hidden: Vec<bool> = tabs.iter().map(|t| !self.detail_tab_shown(Pane::Projects, t.caption)).collect();
            crate::theme::tab_strip(ui, "details-tabs", |ui| {
                for (i, tab) in tabs.iter().enumerate() {
                    if hidden[i] { continue; }
                    if crate::theme::tab(ui, self.detail == i, tab.caption).clicked() {
                        self.detail = i;
                    }
                }
            });
            crate::kit::rule(ui);
            let shown = tabs.get(self.detail).filter(|t| self.detail_tab_shown(Pane::Projects, t.caption)).map(|t| t.body);
            if shown.is_none_or(|body| body == crate::menus::Body::General) {
                self.eps_general_in_place(ui, &band.id, &band.name);
            }
            return;
        }
        if self.view == View::Projects
            && !self.selected_project.is_empty()
            && (self.project_errors.contains_key(&self.selected_project)
                || !self
.session
.as_ref()
.is_some_and(|s| s.document().input.project.id == self.selected_project))
        {
            let id = self.selected_project.clone();
            if let Some(row) = self.projects.items.iter().find(|r| r.id == id).cloned() {
                crate::theme::strong(ui, tr("General"));
                crate::kit::rule(ui);
                crate::layout::form_grid("selected-project").show(ui, |ui| {
                    field(ui, "Project ID", &row.id);
                    field(ui, "Project Name", &row.name);
                    field(ui, "Planned Start", &crate::gantt::display_date(&row.start, false));
                    field(ui, "Finish", &crate::gantt::display_date(&row.finish, false));
                });
                if let Some(error) = self.project_errors.get(&id) {
                    ui.colored_label(CRITICAL, told(error));
                } else if ui.add(crate::kit::cmd("Open Project")).clicked() {
                    self.request(Action::Open(id.clone()), &ui.ctx().clone());
                }
                if ui.add(crate::kit::cmd("Revision History\u{2026}")).clicked() {
                    self.open_dialog(Dialog::History { id });
                }
            }
            return;
        }
        let Some(s) = &self.session else {
            ui.label(tr("Open a project to view its details."));
            return;
        };
        // The pane reads its own copy of the document, because its forms edit through `self`. The copy is kept while the
        // project is unchanged (a copy of every activity was made on every frame; r23-speed).
        let stamp = s.change_stamp();
        let d = match &self.details_doc {
            Some((kept, doc)) if *kept == stamp => doc.clone(),
            _ => {
                let _p = crate::probe::span("details: copy of the document");
                let doc = std::rc::Rc::new(s.document().clone());
                self.details_doc = Some((stamp, doc.clone()));
                doc
            }
        };
        let _body_span = crate::probe::span("details: tabs and body (whole)");
        let project = self.view == View::Projects;
        let tabs = crate::menus::detail_tabs(if project {
            Pane::Projects
        } else if self.view == View::Wbs {
            Pane::Wbs
        } else {
            Pane::Activities
        });
        let history = self.can_see_history();
        let comments = crate::discussions_ui::readable(self, ui.ctx());
        // A shared project has every tab a project of one's own has: each change goes to its route on the server (edit_rules.rs).
        let available = |body| match body {
            crate::menus::Body::Discussion => comments && !project,
            crate::menus::Body::Changes => history && !project,
            _ => true,
        };
        let mut tab_context = None;
        let pane = if project { Pane::Projects } else if self.view == View::Wbs { Pane::Wbs } else { Pane::Activities };
        let tab_menu = if self.view == View::Activities { crate::menus::ACTIVITY_DETAIL_TAB_CONTEXT } else { crate::menus::PROJECT_DETAIL_TAB_CONTEXT };
        let hidden: Vec<bool> = tabs.iter().map(|t| !self.detail_tab_shown(pane, t.caption)).collect();
        // One row that scrolls sideways (the standard tab strip), never a wrapped block: a narrow window made the last tab wrap
        // letter by letter and the strip took the chart's height (r7 uifit4a point a).
        crate::theme::tab_strip(ui, "details-tabs", |ui| {
            for (i, tab) in tabs.iter().enumerate() {
                if !available(tab.body) || hidden[i] { continue; }
                let response = crate::theme::tab(ui, self.detail == i, tab.caption);
                response.context_menu(|ui| crate::gantt::context_entries(ui, tab_menu, &mut tab_context, false));
                if response.clicked() {
                    self.detail = i;
                }
            }
        });
        if let Some(cmd) = tab_context { self.run(cmd, ui.ctx()); }
        let body = tabs.get(self.detail).filter(|tab| self.detail_tab_shown(pane, tab.caption)).map(|tab| tab.body)
.filter(|&body| available(body))
.or_else(|| tabs.iter().find(|t| self.detail_tab_shown(pane, t.caption) && available(t.body)).map(|t| t.body))
.unwrap_or(crate::menus::Body::General);
        crate::kit::rule(ui);
        crate::theme::details_scroll(ui, "details-body", false, |ui| {
            if project && body == crate::menus::Body::Defaults {
                // The standard Defaults tab, edited in place: project_fields_ui/inplace.rs.
                let editable = self.can_edit_project();
                self.project_defaults_in_place(ui, &d, editable);
            } else if project && body == crate::menus::Body::Documents {
                self.document_details(ui, &d, None);
            } else if project && crate::project_tabs::is_project_tab(body) {
                self.project_tab_body(ui, body, &d);
            } else if project && body != crate::menus::Body::Dates {
                // The standard General tab, edited in place: project_fields_ui/inplace.rs. A shared project names its
                // backing and offers its Schedule Options below it.
                let editable = self.can_edit_project();
                self.project_general_in_place(ui, &d, editable);
                if let Some(backing) = self.lan.description() {
                    ui.add_space(crate::layout::SP_SM);
                    ui.label(backing);
                    if !self.lan.group_active() && ui.add_enabled(!self.lan.busy(), crate::kit::cmd("Schedule Options...")).clicked() {
                        self.open_dialog(Dialog::SharedOptions {
                            advanced: false, date: d.input.project.data_date.clone(),
                            settings: Box::new(d.settings.clone()), original: Box::new(d.settings.clone()),
                            read_only: !self.lan.can_edit(), asking: false,
                        });
                    }
                }
            } else if project {
                // The standard Dates tab, edited in place: project_fields_ui/inplace.rs. A shared project keeps its
                // backing line and Schedule Options under it; External relationships... stays while the project has some.
                let editable = self.can_edit_project();
                self.project_dates_in_place(ui, &d, editable);
                ui.add_space(crate::layout::SP_SM);
                if let Some(backing) = self.lan.description() {
                    ui.label(backing);
                    if !self.lan.group_active() && ui.add_enabled(!self.lan.busy(), crate::kit::cmd("Schedule Options...")).clicked() {
                        self.open_dialog(Dialog::SharedOptions {
                            advanced: false, date: d.input.project.data_date.clone(),
                            settings: Box::new(d.settings.clone()), original: Box::new(d.settings.clone()),
                            read_only: !self.lan.can_edit(), asking: false,
                        });
                    }
                }
                if !d.interproject_relationships.is_empty() && ui.add(crate::kit::cmd("External relationships…")).clicked() {
                    let report = self.session.as_ref().ok_or_else(|| "Open a project first".to_string())
.and_then(|s| sam_commands::external_report::external_report(s, self.store.as_ref()));
                    match report {
                        Ok(report) => self.open_dialog(Dialog::ExternalRelationships { report: Box::new(report) }),
                        Err(e) => self.report(Err(e)),
                    }
                }
            } else if self.view==View::Wbs {
                let editable = self.can_edit_project();
                if let Some(w)=d.input.wbs.iter().find(|w|w.id==self.selected_wbs){
                    // The standard General and Earned Value tabs, edited in place: project_fields_ui/inplace.rs. The
                    // WBS Earned Value window (menu) keeps the weighted milestones; Edit WBS moves an element.
                    if body==crate::menus::Body::EarnedValue {
                        self.wbs_earned_value_in_place(ui, &d, &w.id, editable);
                    } else if matches!(body, crate::menus::Body::Notebook | crate::menus::Body::BudgetLog | crate::menus::Body::SpendingPlan
                        | crate::menus::Body::BudgetSummary | crate::menus::Body::WbsMilestones) {
                        // The standard WBS record tabs: project_tabs.rs.
                        self.wbs_tab_body(ui, body, &d, w, editable);
                    } else if body==crate::menus::Body::Documents {
                        self.wbs_documents_in_place(ui, &d, &w.id, editable);
                    } else {
                        self.wbs_general_in_place(ui, &d, w, editable);
                        ui.add_space(crate::layout::SP_SM);
                        if editable && ui.add(crate::kit::cmd("Edit WBS…")).clicked(){self.open_dialog(Dialog::Wbs {existing:true,original:w.id.clone(),id:w.id.clone(),name:d.wbs_names[&w.id].clone(),parent:w.parent.clone().unwrap_or_default()});}
                    }
                }
            } else if let Some(a)=d.input.activities.iter().find(|a|a.id==self.selected) {
                // The standard Activity / Project line above every Activity Details tab.
                self.activity_detail_header(ui,&d,a);
                if body==crate::menus::Body::UserDefinedFields {
                    self.udf_details(ui,&d,&a.id);
                } else if body==crate::menus::Body::Notebook {
                    self.notebook_details(ui,&d,&a.id);
                } else if body==crate::menus::Body::Steps {
                    self.steps_details(ui,&d,&a.id);
                } else if body==crate::menus::Body::Documents {
                    self.document_details(ui,&d,Some(&a.id));
                } else if body==crate::menus::Body::Risks {
                    self.risks_details(ui,&d,&a.id);
                } else if body==crate::menus::Body::Feedback {
                    self.feedback_details(ui,&d,&a.id);
                } else if body==crate::menus::Body::Summary {
                    self.summary_details(ui,&a.id);
                } else if body==crate::menus::Body::Codes {
                    self.code_assignment_details(ui,&d,&a.id);
                } else if body==crate::menus::Body::Discussion {
                    self.discussion_details(ui,&a.id);
                } else if body==crate::menus::Body::Changes {
                    self.changes_details(ui,&a.id);
                } else if body==crate::menus::Body::Expenses {
                    self.expense_details(ui,&d,&a.id);
                } else if body==crate::menus::Body::Resources {
                    // An imported project shows the assignments and resources its file holds (resource_copy::view_document).
                    let shown = sam_commands::resource_copy::view_document(&d);
                    let activity = shown.input.activities.iter().find(|x| x.id == a.id).unwrap_or(a);
                    self.assignment_details(ui,&shown,activity);
                } else if body==crate::menus::Body::Relationships {
                    // The standard Relationships tab, edited in place: relationships_tab.rs.
                    self.relationships_tab(ui,&d,a);
                } else if body==crate::menus::Body::Status {
                    // The standard Status tab, edited in place: activity_details_tabs.rs.
                    self.activity_status_tab(ui,&d,a);
                } else if body==crate::menus::Body::General {
                    // The standard General tab, edited in place; the Activity Details dialog is retired.
                    self.activity_general_tab(ui,&d,a);
                }
            } else {ui.label(tr("Select an activity to view details."));}
        });
    }
}
/// A project's summarized start and finish (its stored summary's project row), for the standard Summary bar in the Projects
/// window. None without a stored summary or without both dates.
fn summarized_span(s: &Session) -> Option<(String, String)> {
    let stored = sam_domain::summaries::edit_state(&s.state().summaries).ok().flatten()?;
    let project = stored.values.get("project")?;
    let date = |key: &str| project.get(key).and_then(serde_json::Value::as_str).filter(|d| !d.is_empty()).map(str::to_owned);
    Some((date("start")?, date("finish")?))
}

impl eframe::App for App {
    #[cfg(target_arch = "wasm32")]
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        crate::phone::expect_finger(raw);
    }

    /// SAM closes here also where the system ends the program itself (Quit on a Mac): the log says it closed.
    #[cfg(not(target_arch = "wasm32"))]
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        sam_storage::run_log::finish("Closed.");
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // From here to the end of this picture SAM works; the log's watch tells a stall by it (problem_report.rs).
        let _drawing = sam_storage::run_log::drawing();
        self.follow_in_log();
        { let drag_ctx = ui.ctx().clone(); self.finish_gantt_drag(&drag_ctx); self.finish_gantt_link(&drag_ctx); }
        let ctx = ui.ctx().clone();
        crate::accessibility::apply(&ctx, self.display);
        crate::theme::sync_scale(&ctx);
        #[cfg(not(target_arch = "wasm32"))]
        crate::window_memory::observe(&ctx);
        self.accept_dropped_files(&ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.open_waiting_file(&ctx);
        #[cfg(target_arch = "wasm32")]
        crate::tryout::tick(self, &ctx);
        { let _p = crate::probe::span("app: polls and outside-saves watch");
        self.poll_shared(&ctx);
        self.watch_outside_saves(&ctx);
        self.poll_planner_profiles(&ctx);
        crate::discussions_ui::poll(self, &ctx);
        self.poll_live(&ctx);
        self.poll_link(&ctx);
        self.live_frame(&ctx);
        self.drive_shared_change(&ctx); }
        if let Some(cmd) = self.startup_command.take() { self.run(cmd, &ctx); }
        if self.lan.busy() { ui.disable(); }
        if ctx.current_pass_index() == 0 { self.close_taken = false; }
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_exit {
            if self.lan.busy() || self.close_taken {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else if ctx.memory(|m| m.top_modal_layer()).is_some() {
                // The window in front takes Alt+F4 and the corner's cross as its own Esc, as in every Windows program:
                // New Project half filled in was lost with SAM itself (0.5.4's trial on a clean Windows).
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.close_taken = true;
                // What the window answers, such as "Keep editing or discard?", is in the next picture: without asking for one it came
                // only when the pointer moved.
                ctx.request_repaint();
                ctx.input_mut(|i| i.events.push(egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }));
            } else if self.issue_draft_changed() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.report(Err("Save or discard the issue you are editing before closing.".into()));
            } else if self.notebook_draft.has_changes() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.report(Err("Save or discard the notebook entry you are editing before closing.".into()));
            } else if self.step_draft.has_changes() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.report(Err("Save or discard the step you are editing before closing.".into()));
            } else if self.dirty() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.pending = Some(Action::Exit);
                self.open_dialog(Dialog::Unsaved);
            } else {
                self.allow_exit = true;
            }
        }
        #[cfg(target_arch = "wasm32")]
        self.poll_sign_out(&ctx);
        { let _p = crate::probe::span("app: shortcuts and drafts"); self.shortcuts(&ctx); }
        self.persist_drafts(ctx.input(|i| i.time));
        let project = self
.session
.as_ref()
.map(|s| s.document().name.clone())
.or_else(|| self.lan.project_view().map(|view| view.project_view.name.clone()))
.unwrap_or_else(|| tr("No current project").to_owned());
        let _title = crate::probe::span("app: ui() from the title on (whole)");
        let title = format!(
            "SAM Scheduler — {project}{}{}",
            if self.lan.active() { format!(" · {}", tr("Shared")) } else { String::new() },
            if self.dirty() { " *" } else { "" }
);
        if title != self.window_title {
            self.window_title = title.clone();
            // The page asks before it is closed or reloaded while there are unsaved changes (index.html).
            #[cfg(target_arch = "wasm32")]
            crate::browser_storage::set_unsaved(self.dirty());
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
        // bar instead of the options bar"); its pop-ups come with it (tryout_popups.rs).
        #[cfg(target_arch = "wasm32")]
        if crate::tryout::active() {
            crate::tryout_popups::strip(ui, self, &ctx);
            crate::tryout_popups::show(self, &ctx);
        }
        // The Sam blue menu band, then the toolbars on a white strip (DESIGN-MEMORY.md "Look").
        egui::Panel::top("menu")
.frame(egui::Frame::NONE.fill(crate::theme::BLUE).inner_margin(egui::Margin::symmetric(6, 3)))
.show(ui, |ui| { let _p = crate::probe::span("app: menus"); self.menus(ui, &ctx) });
        // A phone has one row for a finger in the place of the toolbars, the side bars and the status chips (phone.rs).
        let screen = ctx.content_rect().size();
        self.phone = self.saves_height && crate::phone::small(screen);
        crate::gantt::set_finger(&ctx, self.phone);
        crate::kit::set_small(&ctx, self.phone);
        let (phone, sideways) = (self.phone, self.phone && screen.y < 440.);
        if phone {
            egui::Panel::top("phone-row").exact_size(crate::phone::ROW)
.frame(egui::Frame::NONE.fill(crate::theme::CANVAS).inner_margin(egui::Margin::symmetric(4, 2)))
.show(ui, |ui| self.phone_row(ui, &ctx));
        } else {
            egui::Panel::top("toolbars")
.frame(egui::Frame::NONE.fill(crate::theme::CANVAS).inner_margin(egui::Margin::symmetric(6, 3)))
.show(ui, |ui| { let _p = crate::probe::span("app: toolbars"); self.top_toolbars(ui, &ctx) });
        }
        self.outside_saves_strip(ui, &ctx);
        self.problem_strip(ui);
        if self.status_visible && (!sideways || self.failure) { egui::Panel::bottom("status").show(ui, |ui| {
            let status_line = |ui: &mut egui::Ui, text: &str, color| {
                ui.add(egui::Label::new(egui::RichText::new(status_summary(&crate::lang::answer(text))).color(color)).truncate())
.on_hover_text(told(text));
            };
            if let Some(s) = &self.session {
                if !s.notices().is_empty() {
                    status_line(ui, &s.notices().join("\n"), COPPER_TEXT);
                }
            }
            status_line(ui, &self.message, if self.failure { CRITICAL } else { INK });
            if phone { return; }
            crate::kit::row(ui, |ui| {
                match self.lan.description() {
                    Some(text) => {
                        ui.small(told(text));
                        if let Some(live) = self.live.status() { ui.small(live); }
                    }
                    None if in_tryout() => { ui.small(tr("Try-out: kept in this browser")); }
                    // The browser has no workspace folder: the company's server holds the projects.
                    None if crate::menus::browser() => {}
                    None => {
                        // The workspace's name; the full path shows on hover (a raw path in running text reads as clutter).
                        let name = self.workspace_path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Workspace".into());
                        ui.small(trs(format!("Workspace: {name}"))).on_hover_text(self.workspace_path.display().to_string());
                    }
                }
                if let Some(s) = &self.session {
                    // State chips (DESIGN-MEMORY.md "Look"): the project, whether it is saved, whether it is scheduled.
                    crate::kit::rule(ui);
                    chip(ui, &trs(format!("{} • {} activities", s.document().input.project.id, s.document().input.activities.len())), Chip::Slate);
                    // The try-out keeps every change in the browser as it is made, so there is nothing unsaved to warn about.
                    let saved = if in_tryout() { "Kept in this browser" } else { self.project_save_status() };
                    chip(ui, saved, if saved == "Saved" || in_tryout() { Chip::Green } else { Chip::Copper });
                    let (schedule, kind) = if s.state().calculation.is_some() {
                        ("Scheduled", Chip::Blue)
                    } else if s.state().prior_options_schedule_v1.is_some() {
                        ("Last schedule • Options changed", Chip::Copper)
                    } else if self.source_blocked {
                        ("Scheduling blocked: see Source Report", Chip::Copper)
                    } else {
                        ("Not scheduled", Chip::Copper)
                    };
                    chip(ui, schedule, kind);
                }
            });
        }); }
        if self.lan.has_review() {
            egui::Panel::top("shared-review").show(ui, |ui| self.shared_review(ui));
        }
        if self.lan.looking_at().is_some() {
            egui::Panel::top("older-version").show(ui, |ui| self.looking_line(ui));
        }
        if !phone { egui::Panel::left("directory")
.exact_size(96.)
.resizable(false)
.frame(egui::Frame::NONE.fill(crate::theme::PANEL).inner_margin(egui::Margin::symmetric(5, 2)))
.show(ui, |ui| { let _p = crate::probe::span("app: side toolbars"); self.side_toolbars(ui, &ctx, Dock::Left) }); }
        if !phone { egui::Panel::right("edit toolbar")
.exact_size(44.)
.resizable(false)
.frame(egui::Frame::NONE.fill(crate::theme::PANEL).inner_margin(egui::Margin::symmetric(4, 2)))
.show(ui, |ui| self.side_toolbars(ui, &ctx, Dock::Right)); }
        // window gives its Details about 45% of the work area, so its Status tab shows whole; SAM's 30%, at most 330
        // points, cut the tabs to their first line at the standard window size). Users can drag the splitter; the body scrolls.
        // A short window gives the table more of its height: at the smallest window the details took nearly half and left the
        // table three rows (r13-uiwalk).
        // The table keeps a floor of rows (about six with the window's own headings above them) and the Details pane gives way
        // first: a short window, or a larger text size (which makes the same points hold fewer rows), starts with a smaller
        // Details pane and lets it be dragged down to a strip (r14 mainwin; r13-uiwalk had the table at three rows).
        let room = ui.available_height();
        let table_floor = 300.;
        let details_height = (room * if room < 520. { 0.34 } else { 0.45 }).min(room - table_floor).clamp(90., 420.);
        // r28 walk L1: Window Analysis opens its details a little lower, so the windows table and the forecast chart under it
        // show whole at 1440 x 900 (the chart's lowest point was under the pane); the splitter still moves it.
        let details_height = if self.view == View::WindowAnalysis { details_height.min(room * 0.38) } else { details_height };
        // A docked window's details are its own at the bottom (Resource Assignments: General and User Defined Fields;
        // whose tabs always show.
        // Window Analysis: the chosen window's tabs (Longest Path... Note) are its details.
        // A low browser window (saves_height): with no activity chosen the pane would say only that, so its tabs show alone and the
        // schedule has the room. The chosen row stays in sight when the pane opens under it.
        let waits = self.saves_height && room < 520. && self.view == View::Activities && self.session.is_some()
            && self.selected.is_empty() && !self.bottom_trace && !self.bottom_pane_chosen() && !phone;
        if std::mem::replace(&mut self.details_waited, waits) && !waits && !self.selected.is_empty() {
            let table = self.main_cell_table();
            self.cells.get_mut(table).scroll_to = Some(self.selected.clone());
        }
        let bottom = !self.view.docked() || self.view == View::Assignments || self.view.record_view() || self.view == View::WindowAnalysis;
        let details = if phone { self.phone_details } else { self.details_visible || self.view == View::Thresholds };
        // Window Analysis keeps a height of its own: it opens at the share above (its tabs are what a planner reads), not at
        // the strip the Projects view with no project left the shared pane at (the walk's pictures showed only its heading).
        let pane = if phone { "details-phone" } else if self.view == View::WindowAnalysis { "details-window-analysis" } else { "details" };
        if waits && details && self.lan.project_view().is_none() {
            egui::Panel::bottom("details-tabs-alone").exact_size(38.).resizable(false).show(ui, |ui| {
                // What stands under the tabs is cut off, or it would push the tabs and the status bar out of their places.
                let strip = ui.available_rect_before_wrap();
                let mut tabs = ui.new_child(egui::UiBuilder::new().id_salt("details-tabs-alone").max_rect(strip));
                tabs.set_clip_rect(strip.expand(4.).intersect(ui.clip_rect()));
                self.details(&mut tabs);
                ui.advance_cursor_after_rect(strip);
            });
        } else if details && bottom && self.lan.project_view().is_none() { egui::Panel::bottom(pane)
.default_size(details_height)
.min_size(48.)
            // r19: the floor sets where the pane starts; the planner may drag the splitter up until the table keeps its
            // headings and two rows (at 960 x 640 the pane could not grow at all, and the Relationships tab's Assign
            // buttons, Edit Price and the Export buttons stayed below the window).
.max_size((ui.available_height() - 110.).max(96.))
.resizable(true)
.show(ui, |ui| { let _p = crate::probe::span("app: details pane"); self.details(ui) }); }
        { let _p = crate::probe::span("app: additional activities"); self.show_additional_activities(ui); }
        egui::CentralPanel::default().show(ui, |ui| {
            let _central = crate::probe::span("app: central panel (whole)");
            if self.lan.show_project_view(ui) { return; }
            if !sideways { crate::kit::row(ui, |ui| {
                // A phone's row names the window already.
                if !phone {
                    ui.colored_label(BLUE, RichText::new(told(self.view.caption())).family(crate::theme::semibold_family()));
                    crate::kit::rule(ui);
                }
                if self.open_projects.other.is_empty() {
                    ui.label(&project);
                } else {
                    ui.menu_button(trs(format!("Open Projects ({})", self.open_projects.other.len() + 1)), |ui| {
                        for id in self.open_group_ids() {
                            if ui.button(&id).clicked() {
                                ui.close();
                                self.request(Action::Open(id), &ctx);
                            }
                        }
                    });
                    ui.label(&project);
                }
            }); }
            if self
.session
.as_ref()
.is_some_and(|s| s.state().accepted_leveling.is_some())
            {
                let calculated = self
.session
.as_ref()
.is_some_and(|s| s.state().calculation.is_some());
                ui.colored_label(
                    COPPER_TEXT,
                    if calculated {
                        crate::leveling::CPM_NOTICE
                    } else {
                        crate::leveling::CPM_MISSING_NOTICE
                    },
)
.with_hint(
                    "Editing project inputs removes the accepted scenario; Undo restores it.",
);
            }
            self.frame_strip(ui, &ctx);
            self.view_choice_strip(ui, &ctx);
            if !phone && self.view != View::Resources && !self.view.docked() {
                crate::kit::row(ui, |ui| {
                    for &(label, pane) in crate::menus::WINDOW_TABS {
                        if crate::theme::tab(ui, self.view == view_of(pane), label).clicked() {
                            self.run(Cmd::Go(pane, false), &ctx);
                        }
                    }
                });
            }
            if !phone && !self.view.docked() { crate::layout::button_strip(ui, |ui| {
                if self.view == View::Projects
                    && ui.add_enabled(!self.lan.busy(), crate::kit::cmd("Manage Shared EPS…").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.))).clicked()
                {
                    let origin = crate::sign_in_ui::fixed_origin(self.lan.target().0);
                    let shared = if origin.is_empty() { crate::eps_ui::Shared::new(origin) } else { crate::eps_ui::Shared::opened(origin) };
                    self.open_dialog(Dialog::SharedEps(shared));
                }
                if self.view == View::Projects && self.store.is_some() && !self.lan.active() {
                    if let Some((id, _)) = self.portfolio_filter.clone() {
                        ui.label(trs(format!("Portfolio: {id}")));
                        if ui.small_button(tr("Show All Projects")).clicked() {
                            self.portfolio_filter = None;
                            if let Err(e) = self.refresh_projects() { self.report(Err(e)); }
                        }
                    }
                    if crate::layout::strip_button(ui, "Manage EPS…").clicked() {
                        self.open_eps(None);
                    }
                    let selected = self.projects.items.iter().any(|row| !row.group && row.id == self.selected_project);
                    if ui.add_enabled(selected, crate::kit::cmd("Project Placement…").min_size(egui::vec2(crate::layout::STRIP_BUTTON, 0.))).clicked() {
                        self.open_eps(Some(self.selected_project.clone()));
                    }
                }
                if self.view == View::Activities {
                    if let Some(cmd) = self.layout_bar(ui) { self.run(cmd, &ctx); }
                } else {
                    if let Some(view) = self.planner_view() {
                        let text = self.planner_profiles.shown(view).map_or("Layouts…".into(), |(s, _)| format!("Layout · {}", s.name));
                        if crate::layout::strip_button(ui, text).clicked() { self.run(Cmd::Layouts, &ctx); }
                    }
                    // The standard layout options bar: a
                    // button whose menu is the window's layout options, also on right-click. The Resources
                    // window has the standard "Display: Current Project's Resources" bar instead (resources.rs).
                    if matches!(self.view, View::Projects | View::Wbs) {
                        let mut context = None;
                        let (caption, entries) = if self.view == View::Projects {
                            ("Layout: Projects", crate::menus::PROJECT_OPTIONS_CONTEXT)
                        } else {
                            ("Layout:WBS", crate::menus::WBS_OPTIONS_CONTEXT)
                        };
                        let details = self.details_visible;
                        let bar = ui.menu_button(told(caption), |ui| crate::gantt::resource_context_entries(ui, entries, &mut context, details, true)).response;
                        // The right-click menu has its own popup id: with the button's own (the default for a response), the
                        // same entries were drawn twice whenever either menu was open, and egui reported every widget
                        // ID twice (found by the layout context-menu test's ID-clash probe).
                        egui::Popup::context_menu(&bar).id(bar.id.with("right-click-menu"))
.show(|ui| crate::gantt::resource_context_entries(ui, entries, &mut context, details, true));
                        if let Some(cmd) = context { self.run(cmd, &ctx); }
                    } else if self.view != View::Resources {
                        ui.small(tr("Layout: Classic schedule"));
                    }
                    crate::kit::rule(ui);
                    ui.small(if self.view == View::Resources {
                        tr("Flat list")
                    } else if self.view == View::Projects {
                        tr("Group: EPS")
                    } else {
                        tr("Group: WBS")
                    });
                }
            }); }
            if !phone { crate::kit::rule(ui); }
            if !matches!(self.view, View::Projects | View::Tracking | View::Reports | View::WindowAnalysis) && self.session.is_none() {
                ui.vertical_centered(|ui| {
                    ui.add_space(70.);
                    crate::theme::heading(ui, "Open a project to begin");
                    if ui.add(crate::kit::cmd("Open Project…")).clicked() {
                        self.open_dialog(Dialog::OpenProject);
                    }
                    if ui.add(crate::kit::cmd("New Project…")).clicked() {
                        self.request(Action::New, &ctx);
                    }
                });
            } else if self.view.docked() {
                self.docked_body(ui, &ctx);
            } else if self.show_top_pane(ui) {
            } else if self.chart_kind().is_some_and(|k| self.charts.is_on(k)) {
                self.hierarchy_chart_pane(ui);
            } else if self.view == View::Resources {
                self.resource_table(ui);
            } else if { let _p = crate::probe::span("app: planner table call"); self.show_planner_table(ui, &ctx) } {
            } else {
                let rows = if self.view == View::Projects {
                    &self.projects
                } else if self.view == View::Activities {
                    &self.activity_rows
                } else {
                    &self.rows
                };
                let wbs_rows = Rows {
                    items: if self.view == View::Wbs {
                        crate::gantt::wbs_window_rows(&rows.items)
                    } else {
                        vec![]
                    },
                    links: vec![],
                    data_date: rows.data_date.clone(),
                    project_id: self.session.as_ref().map(|s| s.document().input.project.id.clone()).unwrap_or_default(),
                    project_calendar: rows.project_calendar.clone(),
..Default::default()
                };
                let rows = if self.view == View::Wbs {
                    &wbs_rows
                } else {
                    rows
                };
                // A folded EPS or WBS band hides what is under it (the standard Expand All, Collapse All, Collapse To;
                let folded_rows;
                let rows = if matches!(self.view, View::Projects | View::Wbs) && !self.collapsed_tree.is_empty() {
                    folded_rows = Rows {
                        items: crate::tree_commands::visible(&rows.items, &self.collapsed_tree, self.view),
                        links: rows.links.clone(),
                        data_date: rows.data_date.clone(),
                        // The Projects window's Summary bar spans.
                        baselines: rows.baselines.clone(),
                        project_id: rows.project_id.clone(),
                        project_calendar: rows.project_calendar.clone(),
..Default::default()
                    };
                    &folded_rows
                } else {
                    rows
                };
                let selected = if self.view == View::Projects {
                    self.selected_project.as_str()
                } else if self.view == View::Wbs {
                    &self.selected_wbs
                } else {
                    &self.selected
                };
                let report = if self.view == View::Activities {
                    self.layout_report.as_ref().and_then(|r| r.as_ref().ok())
                } else {
                    None
                };
                if let Some(notice) = rows.baseline_notice.as_ref().filter(|_| self.view == View::Activities) {
                    ui.label(told(notice));
                }
                if let Some(notice) = self.rows.critical_notice.as_ref().filter(|_| self.view == View::Activities) {
                    ui.colored_label(crate::theme::COPPER_TEXT, told(notice));
                } else if self.view == View::Activities
                    && let Some(session) = &self.session
                    && self.visible_layout().uses_longest_path()
                    && !crate::layouts::longest_path_calculated(session.state())
                {
                    // The standard Longest Path filter and column read the last Schedule's longest path.
                    ui.colored_label(crate::theme::COPPER_TEXT, told(crate::layouts::LONGEST_PATH_NOT_CALCULATED));
                }
                if self.view == View::Activities {
                    match &self.layout_report {
                        Some(Err(e)) => {
                            ui.colored_label(CRITICAL, told(e));
                        }
                        Some(Ok(r)) if r.rows.is_empty() => {
                            ui.label(told(crate::layouts::empty_message(r)));
                        }
                        _ => {}
                    }
                    if self.schedule_view.active.is_some() {
                        ui.small(tr("A Check Schedule view is on: only the activities the check flags are listed. Choose the same check again to turn it off."));
                        if self.activity_rows.items.iter().all(|r| r.group) {
                            ui.label(tr("No activities match this check."));
                        }
                    }
                }
                if self.visualizer_view && self.view == View::Activities {
                    let settings = report.map(|r| r.layout.visualizer.clone()).unwrap_or_default();
                    let gantt = report.map(|r| r.layout.gantt.clone()).unwrap_or_default();
                    let plan = crate::visualizer::plan(&rows.items, &settings);
                    let show_links = gantt.relationship_lines.unwrap_or(self.relationship_lines);
                    if let Some(id) = crate::visualizer::show(ui, &plan, &settings, &gantt, &rows.links, &rows.data_date, selected, self.zoom, show_links) {
                        self.select_activity(id.clone());
                        self.selected_activities = std::iter::once(id.clone()).collect();
                        self.selection_anchor = id;
                    }
                    return;
                }
                if self.network_view && self.view == View::Activities {
                    let settings = report.map(|r| r.layout.network.clone()).unwrap_or_default();
                    let links: Vec<crate::network_view::Link> = self.session.as_ref().map(|s| s.document().input.relationships.iter().map(|r| {
                        // The lag in the user's Duration Format (fmtsweep).
                        let minutes = i64::from(r.lag_hours.minutes());
                        let label = if minutes == 0 { r.relationship_type.clone() } else { format!("{} {}", r.relationship_type, crate::rate_display::signed_duration(minutes)) };
                        (r.predecessor.clone(), r.successor.clone(), label)
                    }).collect()).unwrap_or_default();
                    // The layout's band colour and text colour per level (the standard Levels), for the network's bands.
                    let band_look: Vec<(Option<[u8; 3]>, Option<[u8; 3]>)> = report
.map(|r| r.layout.band_fonts.iter().map(|f| (f.back.as_deref().and_then(crate::compat_pickers::parse_hex), crate::compat_pickers::parse_hex(&f.color))).collect())
.unwrap_or_default();
                    // groups the network by WBS whatever the table's grouping (its built-in layouts' PertGroupSortBy:
                    // WBS, every level, empty WBS included; C07: WBS bands and the WBS pane beside a flat Gantt). The
                    // table's filter still decides which activities show.
                    let shown: std::collections::BTreeSet<&str> = rows.items.iter().filter(|r| !r.group).map(|r| r.id.as_str()).collect();
                    let by_wbs: Vec<Row> = self.rows.items.iter().filter(|r| r.group || shown.contains(r.id.as_str())).cloned().collect();
                    // The standard network always draws its relationships: the Relationship Lines switch is the Gantt chart's
                    //.
                    let extras = crate::network_view::Extras { remaining: &self.rows.remaining, driving: &self.rows.driving, driving_known: self.rows.driving_known, phone };
                    if let Some(id) = crate::network_view::show(ui, &by_wbs, &links, &settings, selected, true, &rows.calendar_spans, &band_look, extras, &mut self.network_zoom) {
                        self.select_activity(id.clone());
                        self.selected_activities = std::iter::once(id.clone()).collect();
                        self.selection_anchor = id;
                    }
                    return;
                }
                // The Projects window draws its own chart: its bars, options and time scale, with Show
                // Ordinal Dates counted from the projects' dates.
                let projects_chart = (self.view == View::Projects).then(|| self.projects_chart());
                let projects_gantt = projects_chart.as_ref().map(sam_domain::projects_chart::ProjectsChart::gantt);
                let ordinal_rows;
                let rows = match &projects_chart {
                    Some(chart) if chart.timescale.ordinal => {
                        ordinal_rows = crate::projects_chart_ui::with_ordinal(rows, &chart.timescale);
                        &ordinal_rows
                    }
                    _ => rows,
                };
                let cell_table = self.main_cell_table();
                // The Projects window's own Table Font and Row (table_style.rs), when one was saved.
                let projects_look = (self.view == View::Projects)
.then(|| crate::table_style::saved(&ctx, &self.workspace_path, crate::table_style::PROJECTS))
.flatten();
                ui.data_mut(|d| match projects_look {
                    Some(look) => {
                        d.insert_temp(crate::table_style::projects_look_id(), look);
                    }
                    None => d.remove::<sam_domain::layouts::TableLook>(crate::table_style::projects_look_id()),
                });
                // An unscheduled project has no bars to draw: say so, and what to press.
                let mut schedule_now = false;
                if self.view == View::Activities && self.chart_visible && self.session.as_ref().is_some_and(|s| s.state().calculation.is_none()) {
                    // A phone has no F9: there the line itself is pressed.
                    let line = if self.phone { egui::RichText::new(tr("Not scheduled yet. Tap here to schedule.")).color(ui.visuals().hyperlink_color).underline() } else { egui::RichText::new(tr("Not scheduled yet. Press F9 to schedule.")).color(crate::theme::SECONDARY) };
                    schedule_now = ui.add(egui::Label::new(line).selectable(false).sense(if self.phone { egui::Sense::click() } else { egui::Sense::hover() })).clicked();
                }
                let show_span = crate::probe::span("show_layout (table and Gantt)");
                let selection = gantt::show_layout(
                    ui,
                    rows,
                    selected,
                    (self.view == View::Activities).then_some(&self.selected_activities),
                    (self.view == View::Activities).then_some(self.selected_wbs.as_str()),
                    self.view == View::Projects,
                    &self.filter,
                    report,
                    self.view == View::Activities,
                    self.view == View::Wbs,
                    self.zoom,
                    self.relationship_lines,
                    self.chart_visible,
                    self.line_numbers,
                    self.find_scroll_to.as_deref(),
                    self.activity_clipboard.is_some(),
                    self.details_visible,
                    &self.collapsed_activity_groups,
                    Some(self.cells.get_mut(cell_table)),
                    projects_gantt.as_ref(),
);
                drop(show_span);
                let _handling = crate::probe::span("selection handling after show_layout");
                self.find_scroll_to = None;
                if schedule_now {
                    self.run(Cmd::Schedule, &ctx);
                } else if let Some(selection) = selection {
                    if selection.blank {
                        if let Some(cmd) = selection.context { self.run(cmd, &ctx); }
                    } else if self.view == View::Projects && !selection.group {
                        self.selected_project = selection.id.clone();
                        if let Some(cmd) = selection.context { self.run(cmd, &ctx); }
                        else if selection.edit {
                            self.request(Action::Open(selection.id), &ctx);
                            if self.dialog.is_none() && !self.failure {
                                self.view = View::Activities;
                            }
                        }
                    } else if self.view == View::Projects && selection.group && selection.context.is_some() {
                        // A right-click on an EPS band: its menu acts on that band (the standard Paste of a cut project goes
                        self.selected_project = selection.id.clone();
                        if let Some(cmd) = selection.context { self.run(cmd, &ctx); }
                    } else if self.view == View::Projects && selection.group && !selection.toggle_group {
                        self.selected_project = selection.id.clone();
                    } else if selection.toggle_group && self.view == View::Activities {
                        if !self.collapsed_activity_groups.remove(&selection.id) { self.collapsed_activity_groups.insert(selection.id); }
                        self.refresh_layout();
                    } else if selection.group && selection.id.starts_with(crate::gantt::GROUP_ROW_PREFIX) {
                        // A multi-level group heading names no WBS: it only folds and unfolds.
                    } else if selection.group && self.view != View::Projects {
                        if self.view != View::Activities || self.select_activity(String::new()) {
                            self.selected_activities.clear(); self.selection_anchor.clear();
                            self.selected_wbs = selection.id;
                            if let Some(cmd) = selection.context { self.run(cmd, &ctx); }
                        }
                    } else if self.view != View::Projects {
                        let mut selected_set = self.selected_activities.clone();
                        let mut anchor = self.selection_anchor.clone();
                        let id = selection.id.clone();
                        if self.view == View::Activities {
                            let order: Vec<_> = rows.items.iter().filter(|r|!r.group).map(|r|r.id.as_str()).collect();
                            if selection.secondary && selected_set.contains(&id) {
                                // Right-clicking a member keeps the multi-selection.
                            } else if selection.modifiers.shift {
                                if let (Some(a),Some(b)) = (order.iter().position(|v|*v==anchor),order.iter().position(|v|*v==id)) {
                                    if !selection.modifiers.command {selected_set.clear();}
                                    for item in &order[a.min(b)..=a.max(b)] {selected_set.insert((*item).to_owned());}
                                } else {selected_set.clear(); selected_set.insert(id.clone()); anchor=id.clone();}
                            } else if selection.modifiers.command {
                                if !selected_set.remove(&id) {selected_set.insert(id.clone());}
                                anchor=id.clone();
                            } else {selected_set.clear();selected_set.insert(id.clone());anchor=id.clone();}
                        } else {selected_set.clear();selected_set.insert(id.clone());anchor=id.clone();}
                        if !selection.modifiers.command && !selection.modifiers.shift && !selection.secondary {
                            // Fill Down copies from the row a plain click selected first (cell_edit.rs).
                            self.cells.get_mut(cell_table).first.clone_from(&id);
                        }
                        let primary = if selected_set.contains(&id) {id} else {rows.items.iter().find(|r| !r.group && selected_set.contains(&r.id)).map(|r|r.id.clone()).unwrap_or_default()};
                        if !self.select_activity(primary) { return; }
                        self.selected_activities=selected_set;self.selection_anchor=anchor;
                        if let Some(a) = self.session.as_ref().and_then(|s| {
                            s.document()
.input
.activities
.iter()
.find(|a| a.id == self.selected)
                        }) {
                            self.selected_wbs = a.wbs.clone();
                        }
                        // The standard behaviour: a double-click edits the cell; the Activity Details dialog opens from a read-only one.
                        if selection.edit && !self.cell_takes_double_click(cell_table) {
                            self.edit_activity(true);
                        }
                        if let Some(cmd) = selection.context { self.run(cmd, &ctx); }
                    }
                }
                self.run_cells(&ctx, cell_table);
            }
        });
        // Risks, Project Issues and Project Thresholds are docked views of the main window (screenblk3).
        self.sync_docked();
        self.show_issue_notify(&ctx);
        self.show_issue_navigator(&ctx);
        self.show_stored_images(&ctx);
        self.show_print_setup(&ctx);
        if let Some((title, text)) = self.info_box.clone()
            && crate::compat_dictionary::message_box(&ctx, "app-info-box", &title, &text, &[crate::compat_dictionary::Answer::Ok]).is_some()
        {
            self.info_box = None;
        }
        self.show_expenses_window(&ctx);
        self.show_resources_by_role(&ctx);
        self.show_assign_roles(&ctx);
        self.show_assign_resources(&ctx);
        self.show_assign_activity_codes(&ctx);
        self.show_critical_select(&ctx);
        self.show_global_layout_window(&ctx);
        self.show_global_dictionary_window(&ctx);
        self.show_layout_window(&ctx);
        self.publish_critical_path_numbers(&ctx);
        crate::gantt::publish_extra_cell_text(&ctx, extra_cell_text);
        self.show_external_applications(&ctx);
        self.show_launch_warning(&ctx);
        self.show_issue_history(&ctx);
        self.show_monitor_thresholds(&ctx);
        self.show_schedule_thresholds(&ctx);
        self.show_dialog(&ctx);
        self.drive_shared_change(&ctx);
        // Every view follows a change made this frame, by whichever path made it (edit_rules.rs, rule 4).
        self.follow_session_changes(&ctx);
    }
}

#[cfg(test)]
mod review_regressions {
    use super::*;
    #[test]
    fn damaged_project_stays_visible_and_does_not_turn_other_commit_into_failure() {
        let root = crate::test_dir::TestDir::new();
        let path = root.join("recovery.db");
        let mut app = App::new(path.clone());
        let mut bad = Session::new(
            sam_commands::new_document("BAD", "Damaged project", "2026-11-09 08:00").unwrap(),
)
.unwrap();
        let mut good = Session::new(
            sam_commands::new_document("GOOD", "Good project", "2026-11-09 08:00").unwrap(),
)
.unwrap();
        bad.save(app.store.as_mut().unwrap()).unwrap();
        good.save(app.store.as_mut().unwrap()).unwrap();
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute(
            "UPDATE projects SET payload='broken' WHERE project_id='BAD'",
            [],
)
.unwrap();
        app.refresh_projects().unwrap();
        assert_eq!(app.projects.items.len(), 3);
        assert!(app.project_errors.contains_key("BAD"));
        app.session = Some(good);
        app.apply(Command::ProjectDetails {
            name: "Good edit".into(),
            planned_start: "2026-11-09 08:00".into(),
            data_date: "2026-11-09 08:00".into(),
        })
.unwrap();
        assert!(app.save().unwrap().contains("committed"));
        assert!(!app.dirty());
        app.selected_project = "BAD".into();
        assert_eq!(app.history_id().as_deref(), Some("BAD"));
        app.perform(Action::Recover("BAD".into(), 1), &egui::Context::default())
.unwrap();
        assert!(app.dirty());
        app.save().unwrap();
        assert!(!app.project_errors.contains_key("BAD"));
        let next = root.join("other.db");
        app.perform(Action::Workspace(next, true), &egui::Context::default())
.unwrap();
        assert_eq!(app.projects.items.len(), 1);
        assert!(app.project_errors.is_empty());
    }
    /// The enterprise default financial period calendar a new or imported project takes.
    fn dictionary_with_default(app: &mut App) {
        use sam_domain::finance_dictionary::{Change, Dictionary, EnterpriseCalendar, EnterprisePeriod};
        let calendar = EnterpriseCalendar {
            id: "DEF".into(),
            name: "Default calendar".into(),
            default: true,
            periods: vec![EnterprisePeriod { id: "DEF-1".into(), name: "Week 1".into(), start: "2027-02-28".into(), end: "2027-03-06".into() }],
        };
        app.store.as_mut().unwrap().apply_finance_dictionary(Change { expected_revision: 0, dictionary: Dictionary { period_calendars: vec![calendar], ..Dictionary::default() } }).unwrap();
    }
    fn has_default_calendar(session: &Session) -> bool {
        let records = sam_domain::finance::read(session.document()).unwrap();
        records.iter().any(|r| matches!(r, sam_domain::finance::Record::Calendar { id, default: true, .. } if id == "DEF"))
            && records.iter().any(|r| matches!(r, sam_domain::finance::Record::Period { id, .. } if id == "DEF-1"))
    }

    #[test]
    fn a_new_project_takes_the_enterprise_default_calendar() {
        let root = crate::test_dir::TestDir::new();
        let mut app = App::new(root.join("new.db"));
        dictionary_with_default(&mut app);
        app.session = Some(Session::new(sam_commands::new_document("FRESH", "Fresh", "2026-11-09 08:00").unwrap()).unwrap());
        app.save().unwrap();
        let Some(Dialog::ReviewNewProject(preview)) = app.dialog.take() else { panic!("the first save reviews the new project") };
        app.commit_new_project(&preview.preview_sha256).unwrap();
        assert!(has_default_calendar(app.session.as_ref().unwrap()));
        let reopened = Session::open(app.store.as_ref().unwrap(), "FRESH").unwrap();
        assert!(has_default_calendar(&reopened), "the calendar is saved, not only in the open session");
    }

    #[test]
    fn an_imported_project_takes_the_enterprise_default_calendar() {
        let root = crate::test_dir::TestDir::new();
        let mut app = App::new(root.join("import.db"));
        dictionary_with_default(&mut app);
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/commands/tests/fixtures/period-compat/period-cyc1-rl/input.xer");
        let context = sam_exchange::project_import::ImportContext {
            automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false,
            admin_use_assigned_calendar_conversions: true,
        };
        let projects = sam_commands::preview_workspace_xer(&file, sam_exchange::TextEncoding::Windows1252, context).unwrap();
        let id = projects[0].document.input.project.id.clone();
        let choices = Default::default();
        let policy = sam_domain::obs::ImportPolicy::default();
        let review = sam_commands::xer_import_actions::review_with_policy(app.store.as_ref().unwrap(), &projects, &choices, policy).unwrap();
        app.perform(Action::ImportWithActions(projects, choices, policy, review.preview_sha256), &egui::Context::default()).unwrap();
        let reopened = Session::open(app.store.as_ref().unwrap(), &id).unwrap();
        assert!(has_default_calendar(&reopened));
    }

    #[test]
    fn project_overview_never_keeps_dates_from_uncommitted_old_inputs() {
        let root = crate::test_dir::TestDir::new();
        let path = root.join("dates.db");
        let mut app = App::new(path);
        app.session = Some(
            Session::new(
                sam_commands::new_document("LIVE", "Live edit", "2026-11-09 08:00").unwrap(),
)
.unwrap(),
);
        app.apply(Command::UpsertActivity {
            previous_id: None,
            id: "A1".into(),
            name: "Work".into(),
            wbs: "ROOT".into(),
            duration_hours: 8,
        })
.unwrap();
        app.session.as_mut().unwrap().schedule().unwrap();
        app.refresh_rows();
        // Since E1 a new project's first Commit Changes opens Review New Project and saves nothing; its Commit
        // saves revision 1 from the approved Preview. Before, save stored the project at once, so closing found
        // it in the workspace.
        app.save().unwrap();
        let Some(Dialog::ReviewNewProject(preview)) = app.dialog.take() else { panic!("the first save reviews the new project") };
        app.commit_new_project(&preview.preview_sha256).unwrap();
        assert_eq!(
            app.projects
.items
.iter()
.find(|r| r.id == "LIVE")
.unwrap()
.finish,
            "2026-11-09 17:00"
);
        app.apply(Command::UpsertActivity {
            previous_id: Some("A1".into()),
            id: "A1".into(),
            name: "Work".into(),
            wbs: "ROOT".into(),
            duration_hours: 16,
        })
.unwrap();
        assert!(
            app.projects
.items
.iter()
.find(|r| r.id == "LIVE")
.unwrap()
.finish
.is_empty()
);
        app.perform(Action::Close, &egui::Context::default())
.unwrap();
        assert_eq!(
            app.projects
.items
.iter()
.find(|r| r.id == "LIVE")
.unwrap()
.finish,
            "2026-11-09 17:00"
);
    }
}

#[cfg(test)]
mod menu_source {
    use super::*;
    use egui::{Pos2, Rect, Vec2};
    /// One headless frame: each labelled widget and label (not text fields) with its left, top and bottom.
    fn nodes(
        ctx: &egui::Context,
        time: f64,
        events: Vec<egui::Event>,
        mut add: impl FnMut(&mut egui::Ui),
) -> Vec<(String, f64, f64, f64)> {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440., 900.))),
            time: Some(time),
            events,
..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| add(ui));
        output.textures_delta.clear(); // Headless test has no GPU renderer.
        let nodes = output.platform_output.accesskit_update.map(|u| u.nodes).unwrap_or_default();
        nodes
.into_iter()
.filter(|(_, n)| !matches!(n.role(), egui::accesskit::Role::TextInput | egui::accesskit::Role::TextRun))
.filter_map(|(_, n)| {
                let b = n.bounds()?;
                Some((n.label().or(n.value())?.to_string(), b.x0, b.y0, b.y1))
            })
.collect()
    }
    /// One headless frame of the menu bar.
    fn frame(app: &mut App, ctx: &egui::Context, time: f64, events: Vec<egui::Event>) -> Vec<(String, f64, f64, f64)> {
        nodes(ctx, time, events, |ui| {
            egui::Panel::top("menu").show(ui, |ui| app.menus(ui, ctx));
        })
    }
    #[test]
    fn window_toolbars_are_the_printed_toolbars() {
        // Headless egui frames; this does not open or control a Windows window.
        let root = crate::test_dir::TestDir::new();
        let path = root.join("toolbars.db");
        let mut app = App::new(path);
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        ctx.enable_accesskit();
        let printed = crate::menus::dump::toolbar_rows(true);
        for side in ["Left", "Right", "Top"] {
            let mut drawn = Vec::new();
            for t in 0..2 {
                drawn = nodes(&ctx, f64::from(t) / 10., vec![], |ui| match side {
                    "Left" => {
                        egui::Panel::left("bars").resizable(false).show(ui, |ui| app.side_toolbars(ui, &ctx, Dock::Left));
                    }
                    "Right" => {
                        egui::Panel::right("bars").resizable(false).show(ui, |ui| app.side_toolbars(ui, &ctx, Dock::Right));
                    }
                    _ => {
                        egui::Panel::top("bars").resizable(false).show(ui, |ui| app.top_toolbars(ui, &ctx));
                    }
                });
            }
            // Row by row (items in a row share a centre line), left to right.
            drawn.sort_by(|a, b| ((a.2 + a.3).round(), a.1).partial_cmp(&((b.2 + b.3).round(), b.1)).unwrap());
            let drawn: Vec<&str> = drawn.iter().map(|n| n.0.as_str()).filter(|n| !n.ends_with(" toolbar")).collect();
            let want: Vec<&str> = printed
.iter()
.filter(|r| r.dock.as_deref().is_some_and(|d| d.starts_with(side)))
.filter(|r| app.toolbar_is_visible(r.place.strip_prefix("Toolbar > ").unwrap_or("")))
.map(|r| r.label.as_str())
.collect();
            assert_eq!(drawn, want, "the window's {side} toolbars must be the ones dump_menus prints");
        }
        // Later slices added toolbar commands; the window and the printed list still agree (asserted above).
        // 58 until N36 (22562615) put Dangling Start and Dangling Finish on the Check Schedule toolbar beside the
        // Auto-Reorganization by default (the standard behaviour does): the dump prints them as drawn buttons, not hidden ones.
        // Top Layout usage spreadsheet buttons are hidden by default like the standard. 122: +1 Assign > Resources by Role and +9
        // for the Activity Critical Path bar.
        // Chart left it; Visualizer is on the Tools toolbar as in the standard behaviour), which is one button fewer than the 122 above.
        // 109 (r19): a bar prints its More Buttons chevron only when it hides buttons, as the window draws it (be0dca959 r14 mainwin), so the 12
        // bars with every button shown print none.
        assert_eq!(printed.len(), 109);
        for label in ["Dangling Start", "Dangling Finish"] {
            assert!(printed.iter().any(|r| r.label == label && r.place.ends_with("Check Schedule")), "{label}");
        }
        // Every button draws its own icon (icons.rs; no button falls back to letters), and the text a toolbar still
        // draws is in the installed fonts: the main action's word (Schedule). The More Buttons chevron is drawn
        // (theme::chevrons_atom), not a text glyph.
        let unicon: Vec<&str> = BARS.iter().flat_map(|b| b.tools).filter(|t| crate::icons::for_tool(t).is_none()).map(|t| t.label).collect();
        assert!(unicon.is_empty(), "no icon for {unicon:?}");
        let font = egui::FontId::proportional(14.);
        let missing: Vec<char> = ctx.fonts_mut(|fonts| {
            let chars = BARS.iter().flat_map(|b| b.tools).filter(|t| t.accent).flat_map(|t| t.caption().chars());
            chars.filter(|&c| !fonts.has_glyph(&font, c)).collect()
        });
        assert!(missing.is_empty(), "no glyph for {missing:?}");
    }
    #[test]
    fn window_file_menu_is_the_printed_file_menu() {
        // Headless egui event routing; this does not open or control a Windows window.
        let root = crate::test_dir::TestDir::new();
        let path = root.join("menus.db");
        let mut app = App::new(path);
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        ctx.enable_accesskit();
        let bar = frame(&mut app, &ctx, 0., vec![]);
        let file = bar.iter().find(|n| n.0 == "File").expect("File in the menu bar").clone();
        let p = Pos2::new(file.1 as f32 + 8., ((file.2 + file.3) / 2.) as f32);
        let press = |pressed| egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut app, &ctx, 0.1, vec![egui::Event::PointerMoved(p), press(true)]);
        frame(&mut app, &ctx, 0.2, vec![press(false)]);
        let mut open = Vec::new();
        for t in 0..3 {
            open = frame(&mut app, &ctx, 0.3 + f64::from(t) / 10., vec![]);
        }
        // The open File menu is everything drawn below the menu bar's captions, top to bottom. In this bare frame (the menu
        // bar alone, no window below it) the popup's first row is drawn level with the caption ("New..." at y 9 to 34 under
        // a caption at 2 to 27; end test pass, 4 Dec 2026), so the line is the captions' top, not their bottom; the real
        // window opens the menu below the bar (evidence r24-ui shots TOOLS-MENU.png).
        let mut below: Vec<_> = open.into_iter().filter(|n| n.2 > file.2 + 1.).collect();
        below.sort_by(|a, b| a.2.total_cmp(&b.2));
        let drawn: Vec<String> = below.into_iter().map(|n| n.0.trim_end_matches('⏵').trim_end().to_string()).collect();
        let printed: Vec<String> = crate::menus::dump::rows()
.into_iter()
.filter(|r| r.place == "Main menu > File")
.map(|r| r.label)
.collect();
        // All, Print, Import, Export, Send Project, Commit Changes, Refresh Data, Exit) and 10 of SAM's own (the code,
        // threshold and OBS imports, Activity Report, Source Report, Export Original Source, Workspace and "Open
        // Shared Project…"); it was 19 until A1 part 2 (5ea84be6) added "Import Codes from XML..." beside the XER one
        //. U2 part 1 added the standard Page Setup, Print Preview, Select Project Portfolio and Recent
        // Projects; Print Setup is still missing (U3). The window and the printed list must still agree (below).
        assert!(printed.iter().any(|label| label.starts_with("Import from a Database")));
        assert_eq!(printed.len(), 31); // "Import from a Database..." (0.5.8) makes it 31. "Progress by Phone..." (25 Dec 2026) makes it 30. Undo Last Import (r23-import) made it 25; Print Setup made it 25; 0.4's Import and Export Progress Sheet made it 27; "Open Shared Project…" is back with SAM's shared server (4 Dec, menus::SHARED_SERVER_UI) and makes it 28; "Share Project..." makes it 29.
        assert!(printed.iter().any(|label| label == "Open Shared Project…"));
        assert!(printed.iter().any(|label| label == "Import Codes from XML..."));
        assert_eq!(drawn, printed, "the window's File menu must be the list dump_menus prints");
    }
}

/// critical path number.
fn extra_cell_text(ctx: &egui::Context, column: sam_domain::layouts::ActivityColumn, activity: &str) -> String {
    match column {
        sam_domain::layouts::ActivityColumn::CriticalPathNumber => crate::activity_critical_path::number_text(ctx, activity),
        _ => crate::discussions_ui::column_text(ctx, column, activity),
    }
}

#[cfg(test)]
mod window_bar_words {
    use super::*;

    /// Every caption of the window bar, in every language that puts spaces between words: a word never goes on in the next line.
    #[test]
    fn a_caption_never_breaks_a_word() {
        let mut broken = Vec::new();
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        ctx.run_ui(Default::default(), |_| {}).textures_delta.clear();
        let mut drawn = ctx.run_ui(Default::default(), |ui| {
            for language in crate::lang::LANGUAGES.iter().filter(|l| !["zh-CN", "ja", "ko"].contains(&l.code)) {
                crate::lang::speak(language.code);
                let tools = BARS.iter().filter(|b| b.dock == Dock::Left).flat_map(|b| b.tools.iter());
                for (caption, size, width) in tools.flat_map(|t| [0, 1].map(|mode| (tr(t.caption()), dock_tile_metrics(mode).4))).flat_map(|(c, s)| [72., 80., 86.].map(|w| (c, s, w - 6.))) {
                    let caption = &*dock_caption(ui, caption, size, width);
                    let fits = dock_text_size(ui, caption, size, width);
                    if breaks_a_word(ui, caption, crate::theme::font(fits), width) || breaks_a_word(ui, caption, crate::theme::semibold(fits), width) {
                        broken.push(format!("{} {width}: {caption}", language.code));
                    }
                    // At the bar's usual width every caption can be read.
                    if width == 80. && fits < 9. { broken.push(format!("{} {width}: {caption} only {fits} points", language.code)); }
                }
            }
        });
        drawn.textures_delta.clear();
        crate::lang::speak("en");
        assert!(broken.is_empty(), "{broken:#?}");
    }
}
