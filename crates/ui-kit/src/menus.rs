//! The window's menus, toolbars and detail tabs, as data.
//!
//! app.rs and resources.rs draw these lists, and examples/dump_menus.rs prints
//! them (`cargo run -p sam-desktop --example dump_menus -- out.json`), so the
//! printed list is the one the window shows. The example compiles this file by
//! path, so it must stay plain data: nothing from the rest of the crate.
//!
//! Every command sits where the 22.12 release keeps it, under the standard caption
//! and shortcut. Commands doesn't have come
//! after the standard items in the menu where that kind of command lives. Nothing Sam
//! can't do is shown: no disabled placeholders.
//!
//! Context menu rows are drawn and dumped from the same lists.

/// SAM's own shared server: several schedulers in one SAM database.
/// On: File > Open Shared Project..., SAM Accounts, Project Access, the Password tab and the
/// Welcome window's shared project. They were hidden until rebuilt on the 0.4 kit.
pub const SHARED_SERVER_UI: bool = true;

/// The shared server's other windows, which a later round rebuilds on the kit: off until then (design\0.4\SHARED-SERVER.md).
pub const LATER_SERVER_UI: bool = false;

/// Windows that reach another company's database or web service: never offered.
pub const OUTSIDE_UI: bool = false;

/// The commands of SAM's own shared server that this release offers (while [`SHARED_SERVER_UI`] is `true`).
pub const fn server_only(cmd: Cmd) -> bool {
    matches!(cmd, Cmd::OpenShared | Cmd::Share | Cmd::ProgressLinks | Cmd::ManageAccounts | Cmd::ProjectAccess)
}

/// The shared server's commands kept for a later round ([`LATER_SERVER_UI`]).
pub const fn later_server(cmd: Cmd) -> bool {
    matches!(
        cmd,
        Cmd::GlobalSecurity
            | Cmd::JobServices
            | Cmd::WorkOffline
            | Cmd::CompanyCodes
            | Cmd::CompanyCalendars
            | Cmd::MailSettings
            | Cmd::ExchangeTemplates
)
}

/// The commands that reach another database or a web service ([`OUTSIDE_UI`]); Database Connection Settings is that
/// database's connection (its read timeout and SQL Server certificate pin), not SAM's server.
pub const fn outside_only(cmd: Cmd) -> bool {
    matches!(cmd, Cmd::OpenCompatDatabase | Cmd::EppmConnections | Cmd::StatusUpdates | Cmd::DatabaseConnectionSettings)
}

/// Whether the window offers `cmd` at all (not the same as enabled). Hidden commands are left out of the menus, toolbars,
/// right-click menus, Welcome window and shortcuts, and refused if something still sends them; no code is removed.
pub fn shown(cmd: Cmd) -> bool {
    if browser() && browser_off(cmd) {
        false
    } else if !browser() && desktop_off(cmd) {
        false
    } else if outside_only(cmd) {
        outside_ui()
    } else if later_server(cmd) {
        later_ui()
    } else if server_only(cmd) {
        server_ui()
    } else {
        true
    }
}

/// True in the browser build (Sam&Sain Cloud and the try-out), where the window runs in a tab on the company's server.
pub const fn browser() -> bool {
    cfg!(target_arch = "wasm32")
}

/// The one list of commands the browser build never offers: they mean this computer (a local workspace, files and
/// folders, the printer, the mail program, a local program) or the desktop's own window (Exit), so in a tab they could
/// never work. They stay on the desktop. Nothing here is greyed with a reason: a person on the cloud does not see them.
pub const fn browser_off(cmd: Cmd) -> bool {
    matches!(
        cmd,
        Cmd::Open
            | Cmd::NewWorkspace
            | Cmd::OpenWorkspace
            | Cmd::BackupWorkspace
            | Cmd::WorkspaceAdmin
            | Cmd::RecentProject(_)
            | Cmd::Exit
            | Cmd::PrintSetup
            | Cmd::SendProject
            | Cmd::ExportSource
            | Cmd::SourceReport
            | Cmd::UndoLastImport
            | Cmd::ImportObsXer
            | Cmd::ImportObsXml
            | Cmd::LaunchDocument
            | Cmd::LaunchPart(_)
            | Cmd::StoredImages
            | Cmd::ExternalApplications
            | Cmd::Website
            | Cmd::SummarizeAll
            | Cmd::ProjectAccess
            | Cmd::ProjectCopyDelete
            | Cmd::Reflections
            | Cmd::DatabaseConnectionSettings
            | Cmd::OpenCompatDatabase
            | Cmd::BringDatabase
            | Cmd::EppmConnections
            | Cmd::StatusUpdates
            // Portfolios as a local filter, and the Projects window's list tools: in the browser the Projects window
            // shows only the project that is open (the company's projects are listed by File > Open Project), so
            // filtering, grouping, cutting and pasting that list would have nothing to act on.
            | Cmd::SelectProjectPortfolio
            | Cmd::ProjectsFilter(_)
            | Cmd::ProjectsGroup(_)
            | Cmd::ProjectsGroupBy(_)
            | Cmd::ProjectsColumns(_)
            | Cmd::CutProject
            | Cmd::CopyProject
            | Cmd::PasteProject
            | Cmd::DeleteProject
            | Cmd::OpenSelectedProject
)
}

/// Commands that only make sense in the browser (the company's server is the only place work lives).
pub const fn desktop_off(cmd: Cmd) -> bool {
    matches!(cmd, Cmd::SignOut)
}

/// Whether a menu row is left out: a hidden command, a row the standard behaviour shows greyed for good (the stray "1" path entry), or a
/// submenu whose every row is hidden (Workspace, Recent Projects and Launch in the browser).
pub fn entry_hidden(entry: &Entry) -> bool {
    match entry {
        Entry::Item { cmd, when, .. } => !shown(*cmd) || (browser() && *when == When::Never),
        Entry::Menu(_, sub) => {
            let rows = || sub.iter().filter(|e| !matches!(e, Entry::Separator));
            rows().next().is_some() && rows().all(entry_hidden)
        }
        Entry::Separator => false,
    }
}

/// The caption a command carries in the browser, when it differs from the desktop's ("Open Shared Project..." is
/// "Open Project..." on the cloud: every project there is the company's).
pub fn caption_for(cmd: Cmd, caption: &'static str) -> &'static str {
    if matches!(cmd, Cmd::ChartAlign(_)) {
        crate::mirror::side(caption)
    } else if browser() {
        match cmd {
            Cmd::OpenShared => "Open Project...",
            Cmd::Commit => "Save Changes",
            Cmd::HelpContents => "Help",
            Cmd::OnlineHelp => "Help on the Web",
            _ => caption,
        }
    } else {
        caption
    }
}

/// The key a command shows in the browser. The browser keeps Ctrl+N, Ctrl+W, Ctrl+T, F5 reload and page zoom, so those
/// are not advertised; Open Project takes Ctrl+O (the desktop's Open) and Save takes Ctrl+S.
pub fn shortcut_for(cmd: Cmd, shortcut: Option<&'static str>) -> Option<&'static str> {
    if !browser() {
        return shortcut;
    }
    match cmd {
        Cmd::OpenShared => Some("Ctrl+O"),
        Cmd::Commit => Some("Ctrl+S"),
        Cmd::New | Cmd::CloseAll | Cmd::TextSizeUp | Cmd::TextSizeDown | Cmd::TextSizeStandard => None,
        _ => shortcut,
    }
}

thread_local! {
    static TEST_SERVER_UI: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn test_override() -> bool {
    TEST_SERVER_UI.with(|on| on.get())
}

/// Whether SAM's own shared-server windows are offered: the switch, or the test-only override on this thread.
pub fn server_ui() -> bool {
    SHARED_SERVER_UI || test_override()
}

/// Whether the shared server's later windows and fields are offered (the test-only override turns them on for its thread).
pub fn later_ui() -> bool {
    LATER_SERVER_UI || test_override()
}

/// Whether windows and fields that reach another database are offered (only the test-only override).
pub fn outside_ui() -> bool {
    OUTSIDE_UI || test_override()
}

/// Test-only: the headless tests that drive the hidden windows turn them on for their own thread. The product never calls this.
pub fn set_server_ui_for_test(on: bool) {
    TEST_SERVER_UI.with(|cell| cell.set(on));
}

/// A main view of the window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pane {
    Projects,
    Resources,
    Activities,
    Wbs,
}

/// What a menu item or toolbar button does. app.rs runs each one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cmd {
    New,
    Open,
    OpenShared,
    /// File > Share Project: who can open the shared project that is open, and its link.
    Share,
    /// File > Sign Out (the browser build only): ends the session on the company's server.
    SignOut,
    CloseAll,
    Commit,
    Import,
    /// File > Undo Last Import (r23-import, B7).
    UndoLastImport,
    ImportCodesXer,
    ImportCodesXml,
    ImportThresholdsXer,
    Export,
    Print,
    AssignmentsWindow,
    ActivityReport,
    SourceReport,
    ExportSource,
    NewWorkspace,
    OpenWorkspace,
    BackupWorkspace,
    /// ADMIN-DB (B32): schema status, upgrade, rotated backups, single-project restore, recent workspaces.
    WorkspaceAdmin,
    /// Tools > Schedule Comparison... (INTERFACE-023).
    ScheduleComparison,
    CircularRelationships,
    TraceDrivingPath,
    /// Tools > Window Analysis... (0.3): the saved analyses, or a new one.
    WindowAnalysis,
    /// The Window Analysis view's Export....
    WindowAnalysisExport,
    /// Tools > Connect an AI Agent... (0.3.0): the AI tool's MCP server entry for this workspace or shared server.
    ConnectAiAgent,
    /// Tools > Schedule Health... (0.4, submission): the 14 standard checks, review items and deliberate marks.
    ScheduleHealth,
    /// Tools > Time Impact Analysis... (0.4, delay analysis): a delay fragment inserted into a copy of an update.
    TimeImpact,
    /// Tools > Schedule Reports... (0.4): look-ahead, progress, critical, milestones, variance, open ends.
    ScheduleReports,
    /// Tools > Submission Pack... (0.4, submission): the monthly package in one step.
    SubmissionPack,
    /// File > Export Progress Sheet... (0.4, progress update): the workbook the field fills in.
    ExportProgressSheet,
    /// File > Import Progress Sheet... (0.4, progress update): the filled workbook, every change through Review Changes.
    ImportProgressSheet,
    /// File > Progress by Phone...: a link for the site, on a project of a SAM server.
    ProgressLinks,
    /// Enterprise > Project Portfolios... (STRUCTURE-002).
    ProjectPortfolios,
    /// File > Select Project Portfolio....
    SelectProjectPortfolio,
    /// Enterprise > OBS... (STRUCTURE-004).
    EnterpriseObs,
    /// Admin > Users and Global Profiles... (ADMINISTRATION-001, -002).
    GlobalSecurity,
    ExchangeTemplates,
    /// Tools > Job Services... (CONTROLS-014).
    JobServices,
    /// File > Import OBS from XER....
    ImportObsXer,
    /// File > Import OBS from XML....
    ImportObsXml,
    Exit,
    Undo,
    Redo,
    Add,
    Delete,
    CutActivities,
    CopyActivities,
    PasteActivities,
    RenumberActivities,
    /// Edit > Dissolve (ACTIVITIES-018).
    DissolveActivity,
    UnlinkActivities,
    /// Move the selected WBS node among its siblings.
    WbsMove(sam_domain::wbs::Move),
    CopyWbs,
    /// Cut a WBS branch to move it with Paste (WBS-3).
    CutWbs,
    PasteWbs,
    /// The selected WBS's earned-value technique and milestone weights.
    WbsEarnedValue,
    /// UI-02: Merge or Delete WBS for the selected element.
    MergeDeleteWbs,
    /// UI-02 part 3: Select WBS Category Value for the selected element (the standard behaviour: double-click the WBS category column).
    WbsCategory,
    /// UI-02: Select Activities by WBS.
    SelectByWbs,
    /// UI-02: Assign Step Template to the selected activities.
    AssignStepTemplates,
    Layouts,
    /// The reference's Group and Sort window over the Activities layout (r17; group_sort_window.rs).
    GroupSort,
    /// Focus the quick-find field.
    Find,
    /// Show a pane; `true` also clears the directory filter.
    Go(Pane, bool),
    Refresh,
    Issues,
    Risks,
    Thresholds,
    /// Tools > Issue Navigator (UI-06): open issues with jumps to their activity, WBS, resource and Tracking layout.
    IssueNavigator,
    /// Tools > Monitor Thresholds (UI-06): check every threshold with their own windows or one new window.
    MonitorThresholds,
    MaintainBaselines,
    AssignBaselines,
    BaselineComparison,
    PerformanceInputs,
    EarnedCost,
    Calendars,
    UserDefinedFields,
    ActivityCodes,
    CompanyCodes,
    AssignmentCodes,
    ProjectCodes,
    ResourceCodes,
    RoleCodes,
    CostAccounts,
    Roles,
    ExpenseReport,
    Schedule,
    CheckSchedule,
    ProjectChecker,
    ScheduleView(u8),
    ScheduleViewThresholds,
    LevelResources,
    RecalculateAssignmentCosts,
    GlobalChange,
    GlobalChangeFile,
    GlobalChangeRules,
    /// Tools > Global Change Activity Names: SAM's activity-name find and replace.
    GlobalNames,
    Reflections,
    ApplyActuals,
    UpdateProgress,
    Summarize,
    /// Tools > Summarize > Open Projects: summarizes at once and says so in a message box, as the reference does (r18; the
    /// reference opens no window here: r16-atlas captures\summarize-open).
    SummarizeNow,
    /// Tools > Summarize > All Projects (the 25.12 release, live with no project open; screens2).
    SummarizeAll,
    /// Tools > Top Down Estimation (CONTROLS-015).
    TopDown,
    /// Tools > Tracking Layouts: saved layouts that read the stored summary (CONTROLS-007).
    Tracking,
    Reports,
    /// Enterprise > Tracking and the Enterprise toolbar's Tracking: The standard Tracking window as a main-window view, open with
    /// or without a project.
    TrackingView,
    /// The Enterprise toolbar's Reports: The standard Reports window as a main-window view, open with or without a project
    ///.
    ReportsView,
    /// Tools > Reports > Batch Reports.
    BatchReports,
    /// Tools > Publish Project Website (INTERFACE-024).
    Website,
    AdminCategories,
    ManageAccounts,
    AdminPreferences,
    UserPreferences,
    MailSettings,
    Currencies,
    UnitsOfMeasure,
    FundingDictionary,
    /// Admin > Financial Period Calendars: the workspace's (or SAM server's) financial period calendars. The standard
    /// command edits its global dictionary, not the open project, so SAM opens the Enterprise Funding Sources
    /// dialog with its Financial period calendars section in view.
    /// The open project's own financial calendar stays on the project Finance dialog's Financial Periods tab.
    FinancialPeriodCalendars,
    /// Company (Global) calendars on SAM's shared server (CALENDARS-3).
    CompanyCalendars,
    ProjectAccess,
    DatabaseConnectionSettings,
    OpenCompatDatabase,
    /// File > Import from a Database (0.5.8): the projects of a scheduling program's database, to SAM Cloud or into files; it is only read.
    BringDatabase,
    /// Admin > EPPM Connections.
    EppmConnections,
    /// Tools > Approvals > Status Updates.
    StatusUpdates,
    /// Tools > Approvals > Timesheets.
    Timesheets,
    ProjectCopyDelete,
    SendProject,
    WorkOffline,
    SetDefaultProject,
    Finance(u8),
    RevisionHistory,
    About,
    /// Help > Report a Problem...: the log goes to us by email, sent by the person.
    ReportProblem,
    HelpContents,
    WhatsNew,
    OnlineHelp,
    TextSizeUp,
    TextSizeDown,
    TextSizeStandard,
    HighContrast,
    /// View > Language: the code of a language of this build (lang.rs).
    Language(&'static str),
    ActivityDetails,
    ShowDetails,
    HideDetails,
    /// View > Show on Bottom > Trace Logic (INTERFACE-010).
    ShowTraceLogic,
    AssignPredecessors,
    AssignSuccessors,
    AssignActivityCodes,
    AssignResources,
    AssignRoles,
    OpenSelectedProject,
    ZoomIn,
    ZoomOut,
    ZoomFit,
    RelationshipLines,
    ToggleDetails,
    ShowTable,
    ShowGantt,
    NetworkView,
    /// View > Activity Network > Activity Network Options (UI-02).
    NetworkOptions,
    /// Project > Work Products and Documents, with Assign WBS or Activities (UI-02).
    WorkProducts,
    /// View > Show on Top > Visualizer: the Activities pane shows swimlanes of the layout's groups.
    VisualizerView,
    /// View > Show on Top > Hierarchy Chart: Projects, WBS and Resources show a tree of boxes.
    HierarchyChart,
    /// Arrange Children: 0 horizontal, 1 vertical, 2 the other one (toolbar).
    ChartArrange(u8),
    /// Align Children: 0 left, 1 center, 2 right, 3 the next one (toolbar).
    ChartAlign(u8),
    /// Chart Box Template by number; 255 is the next one (toolbar).
    ChartTemplate(u8),
    ChartCustomize,
    ChartFontColors,
    LineNumbers,
    FindNext,
    /// Edit > Replace: find and replace in activity names.
    Replace,
    /// Edit > Spell Check (F7): check activity names against the English dictionary.
    SpellCheck,
    /// Edit > Fill Down (Ctrl+E): the first selected row's cell value to the other selected rows (cell_edit.rs).
    FillDown,
    /// Tools > Disable Auto-Reorganization: a switch that keeps the
    /// Activities rows where they are after an edit (compat_behaviour.rs).
    AutoReorganize,
    /// Export to Excel: the table as shown to a new.xlsx file.
    ExportToExcel,
    /// View > Progress Line and the Tools toolbar's Progress Line switch: the layout's progress line, drawn
    /// as Bar Chart Options' Progress Line tab sets it.
    ProgressLine,
    /// Enterprise > Stored Images: the workspace's images (compat_windows.rs).
    StoredImages,
    /// File > Print Setup: the printer the Windows print dialog starts with (print_setup.rs).
    PrintSetup,
    /// File > Page Setup (printlane batch 3): The standard tabbed Page Setup, kept with the layout (print_dialogs.rs).
    PageSetup,
    /// File > Print Preview and the Print toolbar's Print Preview (printlane batch 3): the printed pages
    /// (print_dialogs.rs).
    PrintPreview,
    /// Project > Expenses: the project-wide Expenses window (expenses_window.rs).
    ProjectExpenses,
    /// Assign > Resources by Role: resources qualified for a role, assigned to the selected activity.
    ResourcesByRole,
    /// View > Activity Critical Path and its toolbar: 0 Backward, 1 Resource, 2 Forward, 3 both ways.
    CriticalPaths(u8),
    MorePaths,
    FewerPaths,
    SelectPaths,
    CriticalGroupSort,
    /// Enterprise > External Applications: project links to external applications; never runs a program.
    ExternalApplications,
    /// View > Launch (featviews): opens the selected document's private or public file in its application.
    LaunchDocument,
    /// View > Launch > Private Location (false) or Public Location (true).
    LaunchPart(bool),
    /// View > Show on Top > Activity or Resource Usage Spreadsheet (featviews).
    ShowTop(TopPane),
    /// View > Show on Bottom > Activity Table, Gantt Chart or a usage spreadsheet or profile (featviews).
    ShowBottom(BottomPane),
    /// Project > Additional Activities View (featviews).
    AdditionalActivities,
    SaveLayout,
    SaveLayoutAs,
    ToggleStatusBar,
    ToggleHints,
    TabGroupHorizontal,
    TabGroupVertical,
    TabGroupMerge,
    TileHorizontally,
    TileVertically,
    ExpandAll,
    CollapseAll,
    CollapseTo,
    ToggleToolbar(u8),
    ResetToolbars,
    /// Edit > Link Activities (U2): finish-to-start links between the selected activities in table order.
    LinkActivities,
    /// Edit > Indent and Outdent: the selected activities go under the one above them, or out to the WBS element above theirs
    /// (sam_commands::outline; the keys are Microsoft Project's).
    IndentActivities,
    OutdentActivities,
    /// Edit > Select All (U2): every activity row the Activities table shows.
    SelectAll,
    /// Enterprise > Enterprise Project Structure (U2): the EPS editor (shared: the server's EPS).
    Eps,
    /// Enterprise > Resource Curves (U2): the project's resource curve dictionary.
    ResourceCurves,
    /// View > Bars, View > Time Scale and View > Attachments > Curtain (U2): the Activities layout's Gantt chart section.
    GanttOptions,
    /// View > Bars: The standard Bars window.
    BarsDialog,
    /// The Gantt chart's right-click Bar Chart Options... (r18): the Bars window with its Bar Chart Options over it.
    BarChartOptions,
    /// View > Time Scale: The standard Timescale window.
    TimeScaleDialog,
    /// View > Table Font and Row on the Activities window.
    TableFontRow,
    /// View > Columns > Customize... and the Activities table's Columns...: The standard Columns window; in the
    /// Projects and WBS windows their layout window, as before.
    Columns,
    /// View > Filters... (the toolbar funnel, View > Filter By > Customize..., the Activities Filters...): The standard Filters
    /// window; in the Projects and WBS windows their layout window, as before.
    Filters,
    /// View > Progress Spotlight (U2): shows or hides the spotlight band in the layout preview.
    ProgressSpotlight,
    /// View > Attachments > Curtain > Show All (true) or Hide All (false) (U2 part 2): every curtain attachment of the
    /// visible layout, in the layout preview.
    CurtainsShown(bool),
    /// View > Filter By in the Projects window (U2): 0 All, 1 Currently Open, 2 Checked Out, 3 Active, 4 Inactive,
    /// 5 Planned, 6 What-if, 7 Non What-if.
    ProjectsFilter(u8),
    /// View > Group and Sort by in the Projects window (U2): true EPS bands, false a plain list.
    ProjectsGroup(bool),
    /// View > Group and Sort by in the Projects window: 0 Responsible Manager, 1 Status,
    /// 2 Check-out Status, 3 Project Leveling Priority, then 4 and up one per project code type, in the order
    /// the listed projects' code types were met.
    ProjectsGroupBy(u8),
    /// View > Columns in the Projects window: 0 Size, 1 Responsible Manager, 2 Dates.
    ProjectsColumns(u8),
    /// View > Show on Bottom > Resource Usage Spreadsheet (U2): the usage spreadsheet.
    UsageSpreadsheet,
    /// View > Show on Bottom > Activity (true) or Resource (false) Usage Profile (U2).
    UsageProfile(bool),
    /// Customize Project/Activity Details and View > Bottom Layout Options (U2): which detail tabs show.
    CustomizeDetails,
    /// File > Recent Projects (U2): reopen the n-th most recently opened project.
    RecentProject(u8),
    /// Enterprise > Resource Shifts (U2): the shift catalog ("Define a shift") of the Resource Shifts dialog.
    ResourceShifts,
    /// Enterprise > Activity Step Templates (U2): the step template editor of the Activities window's Steps tab.
    StepTemplates,
    /// The Projects window's Cut, Copy, Paste and Delete of a project.
    CutProject,
    CopyProject,
    PasteProject,
    DeleteProject,
    /// Delete Project Summaries...: Summarize Project at its delete question.
    DeleteSummaries,
    /// Expand All, Collapse All and Collapse To of the Projects (EPS) and WBS trees.
    ExpandTree,
    CollapseTree,
    CollapseTreeTo,
}

/// The standard top layout choices that are not the table, Gantt chart or network: the usage spreadsheets (Show on Top).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopPane {
    ActivityUsage,
    ResourceUsage,
}

/// The standard bottom layout choices besides Details and Trace Logic (Show on Bottom).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BottomPane {
    ActivityTable,
    Gantt,
    ActivityUsage,
    ResourceUsage,
    ActivityProfile,
    ResourceProfile,
}

/// When an item is enabled.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum When {
    Always,
    /// A project is open.
    Open,
    CanUndo,
    CanRedo,
    /// The open project came from a file and kept its source.
    HasSource,
    /// A project is open and the current view has a selected row.
    Selection,
    ActivitySelection,
    ActivityPaste,
    FindMatches,
    ActivityGroups,
    /// A project's revision history can be shown.
    History,
    /// More than one project is open together.
    MultiProject,
    /// The Projects, WBS or Resources window is showing.
    ChartWindow,
    /// One of those windows is showing its chart.
    ChartShown,
    /// The Projects window is showing (its View > Filter By and Group and Sort by choices).
    ProjectsWindow,
    /// The WBS window is showing (the Move toolbar).
    WbsWindow,
    /// File > Recent Projects has an n-th entry.
    RecentSlot(u8),
    /// More than one tab group exists (View > Tab Groups > Merge; the standard behaviour greys it with a single group).
    TabGroups,
    /// Edit > Fill Down: a range of rows is selected (the standard behaviour greys it with one row or none).
    RowRange,
    /// A document with a private or public file location is selected (View > Launch).
    LaunchDocument,
    /// The selected document has a private (false) or public (true) file location.
    LaunchPart(bool),
    /// More than one critical path shows, so Show Fewer Paths has something to take away.
    CriticalFewer,
    /// Never: the items the standard behaviour shows greyed here.
    Never,
    /// The Activities window is showing with a project open.
    ActivitiesWindow,
    /// The Resources window is showing with a project open.
    ResourcesWindow,
    /// The Projects window lists an n-th project code type (View > Group and Sort by).
    CodeSlot(u8),
    /// The project has changes not yet saved (File > Commit Changes: The standard behaviour greys it when nothing is pending).
    Unsaved,
    /// Cut and Copy: an activity is selected, or the Resources window is showing (resource_clip.rs).
    RowCopy,
    /// Edit > Delete: a selected row, or the Resources window (the standard behaviour keeps it on there).
    RowDelete,
    /// A project is open and the Resources window is not showing (the standard behaviour greys View > Bottom Layout Options there, pass2 S2).
    NotResourcesWindow,
    /// A project is open, or the Projects window is showing: View > Bars and Time Scale, which the standard behaviour opens with no project
    /// open for the Projects window's own chart.
    ChartLayout,
    /// A project is open, or the Projects window is showing: The standard Projects window keeps Edit > Add, View > Show on Top >
    /// Table and Gantt Chart and View > Show on Bottom > No Bottom Layout and Details (menus and toolbars) on with no
    /// project open.
    OpenOrProjects,
    /// View > Collapse All and Collapse To: grouped activity rows, or the Projects or WBS window's tree (the standard behaviour keeps both on
    Collapsible,
    /// View > Expand All: grouped activity rows, or a folded band of the Projects or WBS tree.
    Expandable,
    /// New Horizontal / Vertical Tab Group: the focused tab group holds a second tab to move (the standard behaviour greys both with only the
    TabSplit,
}

/// One line of a menu.
#[derive(Clone, Copy, Debug)]
pub enum Entry {
    /// A command: The standard caption, and the key shown at the right.
    Item { caption: &'static str, shortcut: Option<&'static str>, cmd: Cmd, when: When },
    Separator,
    Menu(&'static str, &'static [Entry]),
}

/// The menu parents that are also a window: clicking the item
/// opens the window, hovering it opens the submenu. The window's own command is found among the submenu's items, so the parent
/// takes that item's availability. Layout opens the Open Layout window, Columns the Columns window, Filter By the Filters window,
/// Group and Sort by the layout window's grouping, Attachments the Gantt section where curtains and text are added. A parent with no
/// window of its own (Zoom, Show on Top, Toolbars,...) stays a plain submenu.
pub fn parent_window(caption: &str, sub: &[Entry]) -> Option<(Cmd, When)> {
    let want = match caption {
        "Layout" => Cmd::Layouts,
        "Columns" => Cmd::Columns,
        "Filter By" => Cmd::Filters,
        "Group and Sort by" => Cmd::GroupSort,
        "Attachments" => Cmd::GanttOptions,
        _ => return None,
    };
    sub.iter().find_map(|e| match *e {
        Entry::Item { cmd, when, .. } if cmd == want => Some((cmd, when)),
        Entry::Menu(_, inner) => inner.iter().find_map(|e| match *e {
            Entry::Item { cmd, when, .. } if cmd == want => Some((cmd, when)),
            _ => None,
        }),
        _ => None,
    })
}

const fn item(caption: &'static str, cmd: Cmd, when: When) -> Entry {
    Entry::Item { caption, shortcut: None, cmd, when }
}

/// A key hint or a sentence naming keys, in the form the platform uses. The text is written with Ctrl; on macOS the
/// Command key does that job (the shortcuts are registered with egui's `command` modifier), so it reads Cmd there.
pub fn key_label(text: &str) -> String {
    let text = crate::lang::tr(text);
    if cfg!(target_os = "macos") { text.replace("Ctrl+", "Cmd+").replace("Ctrl-", "Cmd-") } else { text.to_string() }
}

const fn keyed(caption: &'static str, shortcut: &'static str, cmd: Cmd, when: When) -> Entry {
    Entry::Item { caption, shortcut: Some(shortcut), cmd, when }
}

// The standard File menu: New, Open, Close All | Page Setup, Print Setup, Print Preview,
// Print | Import, Export, Send Project | Select Project Portfolio | Commit Changes, Refresh Data | Recent Projects |
// Exit. Sam prints to PDF from one Print dialog that holds the page setup and the page preview, so Page Setup and
// Print Preview open it; Print Setup (the printer) is U3's print spool.
// Sam's own file commands come after the standard, before Recent Projects and Exit, which stay last as in the standard behaviour.
pub const FILE: &[Entry] = &[
    keyed("New...", "Ctrl+N", Cmd::New, When::Always),
    keyed("Open...", "Ctrl+O", Cmd::Open, When::Always),
    keyed("Close All", "Ctrl+W", Cmd::CloseAll, When::Open),
    Entry::Separator,
    item("Page Setup...", Cmd::PageSetup, When::Always),
    item("Print Setup...", Cmd::PrintSetup, When::Always),
    item("Print Preview", Cmd::PrintPreview, When::Always),
    keyed("Print...", "Ctrl+P", Cmd::Print, When::Always),
    Entry::Separator,
    item("Import...", Cmd::Import, When::Always),
    item("Import from a Database...", Cmd::BringDatabase, When::Always),
    item("Undo Last Import...", Cmd::UndoLastImport, When::Always),
    // 0.4 (the progress update job): the field's workbook out and back, beside the other exchange formats.
    item("Import Progress Sheet...", Cmd::ImportProgressSheet, When::Open),
    // The standard behaviour keeps File > Export live in the Projects window with no project: its
    // wizard asks for an open project on the Project path.
    item("Export...", Cmd::Export, When::OpenOrProjects),
    item("Export Progress Sheet...", Cmd::ExportProgressSheet, When::Open),
    item("Progress by Phone...", Cmd::ProgressLinks, When::Open),
    item("Send Project...", Cmd::SendProject, When::Open),
    item("Import Codes from XER...", Cmd::ImportCodesXer, When::Open),
    item("Import Codes from XML...", Cmd::ImportCodesXml, When::Open),
    item("Import Thresholds from XER...", Cmd::ImportThresholdsXer, When::Open),
    item("Import OBS from XER...", Cmd::ImportObsXer, When::Always),
    item("Import OBS from XML...", Cmd::ImportObsXml, When::Always),
    Entry::Separator,
    item("Select Project Portfolio...", Cmd::SelectProjectPortfolio, When::Always),
    Entry::Separator,
    keyed("Commit Changes", "F10", Cmd::Commit, When::Unsaved),
    keyed("Refresh Data", "F5", Cmd::Refresh, When::Always),
    Entry::Separator,
    item("Activity Report...", Cmd::ActivityReport, When::Open),
    item("Source Report...", Cmd::SourceReport, When::HasSource),
    item("Export Original Source...", Cmd::ExportSource, When::HasSource),
    Entry::Menu("Workspace", WORKSPACE),
    item("Open Shared Project…", Cmd::OpenShared, When::Always),
    item("Share Project...", Cmd::Share, When::Open),
    Entry::Separator,
    Entry::Menu("Recent Projects", RECENT_PROJECTS),
    Entry::Separator,
    item("Sign Out", Cmd::SignOut, When::Always),
    item("Exit", Cmd::Exit, When::Always),
];
/// File > Recent Projects: the window draws each slot as "n project-ID" and leaves out empty slots (U2).
pub const RECENT_PROJECTS: &[Entry] = &[
    item("Recent Project 1", Cmd::RecentProject(0), When::RecentSlot(0)),
    item("Recent Project 2", Cmd::RecentProject(1), When::RecentSlot(1)),
    item("Recent Project 3", Cmd::RecentProject(2), When::RecentSlot(2)),
    item("Recent Project 4", Cmd::RecentProject(3), When::RecentSlot(3)),
];
/// selected the standard behaviour greys the four path switches and Show Fewer Paths and the "1" path entry; More, Select and Group and Sort
/// are enabled. The "1" entry stands for the numbered path list, which SAM shows as the Critical Path Number column.
pub const VIEW_CRITICAL_PATH: &[Entry] = &[
    item("Show Resource Critical Paths", Cmd::CriticalPaths(1), When::ActivitySelection),
    item("Show More Paths", Cmd::MorePaths, When::Open),
    item("1", Cmd::SelectPaths, When::Never),
    item("Show Fewer Paths", Cmd::FewerPaths, When::CriticalFewer),
    item("Select Paths to Show", Cmd::SelectPaths, When::Open),
    item("Enable Group and Sort", Cmd::CriticalGroupSort, When::Open),
    item("Show Backward Activity Critical Paths", Cmd::CriticalPaths(0), When::ActivitySelection),
    item("Show Forward Activity Critical Paths", Cmd::CriticalPaths(2), When::ActivitySelection),
    item("Show Activity Critical Paths", Cmd::CriticalPaths(3), When::ActivitySelection),
];
pub const WORKSPACE: &[Entry] = &[
    item("New...", Cmd::NewWorkspace, When::Always),
    item("Open...", Cmd::OpenWorkspace, When::Always),
    item("Backup...", Cmd::BackupWorkspace, When::Always),
    item("Status, Upgrade and Restore...", Cmd::WorkspaceAdmin, When::Always),
];
// The standard behaviour shows Ins and Del for Add and Delete (TOOLS.md: set in code, not in the DFM).
// Activities, Unlink Activities (25.12), Fill Down | Select All | Find, Find Next, Replace | Spell Check | User
// Preferences. Edit > Assign lists the same Assign choices as the Activities right-click menu (the standard list was
pub const EDIT: &[Entry] = &[
    keyed("Undo", "Ctrl+Z", Cmd::Undo, When::CanUndo),
    Entry::Separator,
    keyed("Cut", "Ctrl+X", Cmd::CutActivities, When::RowCopy),
    keyed("Copy", "Ctrl+C", Cmd::CopyActivities, When::RowCopy),
    keyed("Paste", "Ctrl+V", Cmd::PasteActivities, When::ActivityPaste),
    Entry::Separator,
    keyed("Add", "Ins", Cmd::Add, When::OpenOrProjects),
    keyed("Delete", "Del", Cmd::Delete, When::RowDelete),
    item("Dissolve", Cmd::DissolveActivity, When::ActivitySelection),
    item("Renumber Activity IDs", Cmd::RenumberActivities, When::ActivitySelection),
    Entry::Separator,
    Entry::Menu("Assign", ACTIVITY_ASSIGN),
    Entry::Separator,
    keyed("Link Activities", "Ctrl+F2", Cmd::LinkActivities, When::ActivitySelection),
    keyed("Unlink Activities", "Ctrl+Shift+F2", Cmd::UnlinkActivities, When::ActivitySelection),
    keyed("Indent Activities", "Alt+Shift+Right", Cmd::IndentActivities, When::ActivitySelection),
    keyed("Outdent Activities", "Alt+Shift+Left", Cmd::OutdentActivities, When::ActivitySelection),
    keyed("Fill Down", "Ctrl+E", Cmd::FillDown, When::RowRange),
    Entry::Separator,
    keyed("Select All", "Ctrl+A", Cmd::SelectAll, When::OpenOrProjects),
    Entry::Separator,
    keyed("Find", "Ctrl+F", Cmd::Find, When::Always),
    keyed("Find Next", "F3", Cmd::FindNext, When::FindMatches),
    keyed("Replace...", "Ctrl+R", Cmd::Replace, When::OpenOrProjects),
    item("Select Activities by WBS...", Cmd::SelectByWbs, When::Open),
    keyed("Spell Check", "F7", Cmd::SpellCheck, When::OpenOrProjects),
    Entry::Separator,
    keyed("Redo", "Ctrl+Y", Cmd::Redo, When::CanRedo),
    Entry::Separator,
    item("User Preferences...", Cmd::UserPreferences, When::Always),
    item("E-Mail Settings...", Cmd::MailSettings, When::Always),
];
/// View > Arrange Children (chart views only).
pub const CHART_ARRANGE: &[Entry] = &[
    item("Horizontal", Cmd::ChartArrange(0), When::ChartShown),
    item("Vertical", Cmd::ChartArrange(1), When::ChartShown),
];
/// View > Align Children (chart views only).
pub const CHART_ALIGN: &[Entry] = &[
    item("Left", Cmd::ChartAlign(0), When::ChartShown),
    item("Center", Cmd::ChartAlign(1), When::ChartShown),
    item("Right", Cmd::ChartAlign(2), When::ChartShown),
];
/// View > Chart Box Template (chart views only).
pub const CHART_TEMPLATE: &[Entry] = &[
    item("Standard", Cmd::ChartTemplate(0), When::ChartShown),
    item("Name Only", Cmd::ChartTemplate(1), When::ChartShown),
    item("ID Only", Cmd::ChartTemplate(2), When::ChartShown),
    item("Detailed", Cmd::ChartTemplate(3), When::ChartShown),
    Entry::Separator,
    item("Customize...", Cmd::ChartCustomize, When::ChartShown),
];
// Filter By, Group and Sort by | Progress Spotlight, Progress Line | Attachments | Line Numbers | Activity Critical
// Path, Check Schedule | Table Font and Row | Activity Network, Arrange Children, Align Children, Chart Box Template,
// Chart Font and Colors | Launch | Hint Help, Status Bar, Zoom | Expand All, Collapse All, Collapse To. Bars, Time
// Scale and Attachments open the Activities layout's Gantt chart section, Columns/Filter By/Group and Sort by >
// Customize the window's layout dialog, and Table Font and Row the Activities layout dialog (U2).
pub const VIEW: &[Entry] = &[
    Entry::Menu("Layout", LAYOUT),
    Entry::Menu("Show on Top", VIEW_MAIN_TOP),
    Entry::Menu("Show on Bottom", VIEW_MAIN_BOTTOM),
    item("Bottom Layout Options...", Cmd::CustomizeDetails, When::NotResourcesWindow),
    Entry::Separator,
    item("Bars...", Cmd::BarsDialog, When::ChartLayout),
    Entry::Menu("Columns", VIEW_COLUMNS),
    item("Time Scale...", Cmd::TimeScaleDialog, When::ChartLayout),
    Entry::Menu("Filter By", VIEW_FILTER_BY),
    Entry::Menu("Group and Sort by", VIEW_GROUP_SORT),
    Entry::Separator,
    item("Progress Spotlight", Cmd::ProgressSpotlight, When::Open),
    item("Progress Line", Cmd::ProgressLine, When::Open),
    Entry::Menu("Attachments", VIEW_ATTACHMENTS),
    Entry::Separator,
    item("Line Numbers", Cmd::LineNumbers, When::Open),
    Entry::Menu("Activity Critical Path", VIEW_CRITICAL_PATH),
    Entry::Menu("Check Schedule", VIEW_CHECK_SCHEDULE),
    item("Table Font and Row...", Cmd::TableFontRow, When::OpenOrProjects),
    Entry::Separator,
    Entry::Menu("Activity Network", VIEW_NETWORK),
    Entry::Menu("Arrange Children", CHART_ARRANGE),
    Entry::Menu("Align Children", CHART_ALIGN),
    Entry::Menu("Chart Box Template", CHART_TEMPLATE),
    item("Chart Font and Colors...", Cmd::ChartFontColors, When::ChartShown),
    Entry::Separator,
    Entry::Menu("Launch", VIEW_LAUNCH),
    Entry::Separator,
    keyed("Hint Help", "Alt+F1", Cmd::ToggleHints, When::Always),
    item("Status Bar", Cmd::ToggleStatusBar, When::Always),
    Entry::Menu("Zoom", VIEW_ZOOM),
    Entry::Separator,
    item("Expand All", Cmd::ExpandAll, When::Expandable),
    item("Collapse All", Cmd::CollapseAll, When::Collapsible),
    item("Collapse To...", Cmd::CollapseTo, When::Collapsible),
    Entry::Separator,
    Entry::Menu("Tab Groups", VIEW_TAB_GROUPS),
    Entry::Menu("Text Size", VIEW_TEXT_SIZE),
    Entry::Menu("Language", VIEW_LANGUAGE),
    item("High Contrast", Cmd::HighContrast, When::Always),
    Entry::Menu("Toolbars", VIEW_TOOLBARS),
    item("Reset All Toolbars", Cmd::ResetToolbars, When::Always),
];
/// View > Launch is a submenu in the standard behaviour; its two
/// items open the selected document's private or public file.
pub const VIEW_LAUNCH: &[Entry] = &[
    item("Private Location", Cmd::LaunchPart(false), When::LaunchPart(false)),
    item("Public Location", Cmd::LaunchPart(true), When::LaunchPart(true)),
];
/// View > Columns: the window's layout dialog (Activities layouts, or the Projects/WBS planner layouts). The standard column
pub const VIEW_COLUMNS: &[Entry] = &[
    item("Size", Cmd::ProjectsColumns(0), When::ProjectsWindow),
    item("Responsible Manager", Cmd::ProjectsColumns(1), When::ProjectsWindow),
    item("Dates", Cmd::ProjectsColumns(2), When::ProjectsWindow),
    item("Customize...", Cmd::Columns, When::Always),
];
/// View > Filter By: The standard Projects-window filters, then the layout dialog's filters.
pub const VIEW_FILTER_BY: &[Entry] = &[
    item("All", Cmd::ProjectsFilter(0), When::ProjectsWindow),
    item("Currently Open", Cmd::ProjectsFilter(1), When::ProjectsWindow),
    item("Checked Out", Cmd::ProjectsFilter(2), When::ProjectsWindow),
    Entry::Menu("Status", VIEW_FILTER_STATUS),
    Entry::Separator,
    item("Customize...", Cmd::Filters, When::Always),
];
pub const VIEW_FILTER_STATUS: &[Entry] = &[
    item("Active", Cmd::ProjectsFilter(3), When::ProjectsWindow),
    item("Inactive", Cmd::ProjectsFilter(4), When::ProjectsWindow),
    item("Planned", Cmd::ProjectsFilter(5), When::ProjectsWindow),
    item("What-if", Cmd::ProjectsFilter(6), When::ProjectsWindow),
    item("Non What-if", Cmd::ProjectsFilter(7), When::ProjectsWindow),
];
/// View > Group and Sort by: the layout dialog, then the Projects window's EPS bands or a plain list. The standard other
/// Projects-window groupings (Responsible Manager, Status, Check-out Status, Project Leveling Priority and one per
/// project code type) need Projects-window columns SAM's planner layouts lack.
pub const VIEW_GROUP_SORT: &[Entry] = &[
    item("Customize...", Cmd::GroupSort, When::Always),
    Entry::Separator,
    item("EPS", Cmd::ProjectsGroup(true), When::ProjectsWindow),
    item("List", Cmd::ProjectsGroup(false), When::ProjectsWindow),
    item("Responsible Manager", Cmd::ProjectsGroupBy(0), When::ProjectsWindow),
    item("Status", Cmd::ProjectsGroupBy(1), When::ProjectsWindow),
    item("Check-out Status", Cmd::ProjectsGroupBy(2), When::ProjectsWindow),
    item("Project Leveling Priority", Cmd::ProjectsGroupBy(3), When::ProjectsWindow),
    // One row per project code type (the caption is the code type's name; an empty slot has no row).
    item("Project code 1", Cmd::ProjectsGroupBy(4), When::CodeSlot(0)),
    item("Project code 2", Cmd::ProjectsGroupBy(5), When::CodeSlot(1)),
    item("Project code 3", Cmd::ProjectsGroupBy(6), When::CodeSlot(2)),
    item("Project code 4", Cmd::ProjectsGroupBy(7), When::CodeSlot(3)),
    item("Project code 5", Cmd::ProjectsGroupBy(8), When::CodeSlot(4)),
    item("Project code 6", Cmd::ProjectsGroupBy(9), When::CodeSlot(5)),
    item("Project code 7", Cmd::ProjectsGroupBy(10), When::CodeSlot(6)),
    item("Project code 8", Cmd::ProjectsGroupBy(11), When::CodeSlot(7)),
    item("Project code 9", Cmd::ProjectsGroupBy(12), When::CodeSlot(8)),
    item("Project code 10", Cmd::ProjectsGroupBy(13), When::CodeSlot(9)),
    item("Project code 11", Cmd::ProjectsGroupBy(14), When::CodeSlot(10)),
    item("Project code 12", Cmd::ProjectsGroupBy(15), When::CodeSlot(11)),
    item("Project code 13", Cmd::ProjectsGroupBy(16), When::CodeSlot(12)),
    item("Project code 14", Cmd::ProjectsGroupBy(17), When::CodeSlot(13)),
    item("Project code 15", Cmd::ProjectsGroupBy(18), When::CodeSlot(14)),
    item("Project code 16", Cmd::ProjectsGroupBy(19), When::CodeSlot(15)),
    item("Project code 17", Cmd::ProjectsGroupBy(20), When::CodeSlot(16)),
    item("Project code 18", Cmd::ProjectsGroupBy(21), When::CodeSlot(17)),
    item("Project code 19", Cmd::ProjectsGroupBy(22), When::CodeSlot(18)),
    item("Project code 20", Cmd::ProjectsGroupBy(23), When::CodeSlot(19)),
    item("Project code 21", Cmd::ProjectsGroupBy(24), When::CodeSlot(20)),
    item("Project code 22", Cmd::ProjectsGroupBy(25), When::CodeSlot(21)),
    item("Project code 23", Cmd::ProjectsGroupBy(26), When::CodeSlot(22)),
    item("Project code 24", Cmd::ProjectsGroupBy(27), When::CodeSlot(23)),
];
/// View > Attachments: SAM's curtain band lives in the Activities layout's Gantt chart section.
/// View > Attachments: Curtain (Add Curtain, Show All, Hide All) and Text. Add
/// Curtain and Text open the Activities layout's Gantt section, where SAM adds curtain and text attachments; Show All
/// and Hide All change every curtain of the visible layout in its preview.
pub const VIEW_ATTACHMENTS: &[Entry] = &[
    Entry::Menu("Curtain", VIEW_CURTAIN),
    item("Text", Cmd::GanttOptions, When::Open),
];
pub const VIEW_CURTAIN: &[Entry] = &[
    item("Add Curtain", Cmd::GanttOptions, When::Open),
    item("Show All", Cmd::CurtainsShown(true), When::Open),
    item("Hide All", Cmd::CurtainsShown(false), When::Open),
];
pub const VIEW_TAB_GROUPS: &[Entry] = &[
    item("New Horizontal Tab Group", Cmd::TabGroupHorizontal, When::TabSplit),
    item("New Vertical Tab Group", Cmd::TabGroupVertical, When::TabSplit),
    item("Merge", Cmd::TabGroupMerge, When::TabGroups),
    Entry::Separator,
    item("Tile Horizontally", Cmd::TileHorizontally, When::Always),
    item("Tile Vertically", Cmd::TileVertically, When::Always),
];
pub const TOOLBAR_NAMES: [&str; 20] = ["Project", "Assign", "Edit", "Layout", "Enterprise", "Print", "Action", "Administrator", "Bottom Layout", "Dictionaries", "Display", "Find", "Publish", "Reports", "Standard", "Tools", "Top Layout", "Move", "Activity Critical Path", "Check Schedule"];
pub const TOOLBAR_DEFAULTS: [bool; 20] = [true, true, true, true, true, true, false, false, true, false, true, false, false, false, true, true, true, true, false, false];
pub const VIEW_TOOLBARS: &[Entry] = &[
    item("Project", Cmd::ToggleToolbar(0), When::Always),
    item("Assign", Cmd::ToggleToolbar(1), When::Always),
    item("Edit", Cmd::ToggleToolbar(2), When::Always),
    item("Layout", Cmd::ToggleToolbar(3), When::Always),
    item("Enterprise", Cmd::ToggleToolbar(4), When::Always),
    item("Print", Cmd::ToggleToolbar(5), When::Always),
    item("Move", Cmd::ToggleToolbar(17), When::Always),
    item("Action", Cmd::ToggleToolbar(6), When::Always),
    item("Administrator", Cmd::ToggleToolbar(7), When::Always),
    item("Bottom Layout", Cmd::ToggleToolbar(8), When::Always),
    item("Dictionaries", Cmd::ToggleToolbar(9), When::Always),
    item("Display", Cmd::ToggleToolbar(10), When::Always),
    item("Find", Cmd::ToggleToolbar(11), When::Always),
    item("Standard", Cmd::ToggleToolbar(14), When::Always),
    item("Tools", Cmd::ToggleToolbar(15), When::Always),
    item("Top Layout", Cmd::ToggleToolbar(16), When::Always),
    item("Check Schedule", Cmd::ToggleToolbar(19), When::Always),
];
pub const VIEW_CHECK_SCHEDULE: &[Entry] = &[
    item("Check Schedule Thresholds", Cmd::ScheduleViewThresholds, When::Open),
    item("Relationship Type", Cmd::ScheduleView(0), When::Open),
    item("Logic", Cmd::ScheduleView(1), When::Open),
    item("Negative Lags", Cmd::ScheduleView(2), When::Open),
    item("Positive Lags", Cmd::ScheduleView(3), When::Open),
    item("Long Lags", Cmd::ScheduleView(4), When::Open),
    item("Hard Constraints", Cmd::ScheduleView(5), When::Open),
    item("Soft Constraints", Cmd::ScheduleView(6), When::Open),
    item("Large Float", Cmd::ScheduleView(7), When::Open),
    item("Negative Float", Cmd::ScheduleView(8), When::Open),
    item("Large Durations", Cmd::ScheduleView(9), When::Open),
    item("Invalid Progress Date Before Data Date", Cmd::ScheduleView(10), When::Open),
    item("Invalid Progress Date After Data Date", Cmd::ScheduleView(11), When::Open),
    item("No Resources And No Cost", Cmd::ScheduleView(12), When::Open),
    item("Late Activities", Cmd::ScheduleView(13), When::Open),
    item("Activities Missing in Assigned Baseline", Cmd::ScheduleView(14), When::Open),
    // The 25.12 release's place; 22.12 has no such item.
    item("Out of Sequence Activities", Cmd::ScheduleView(15), When::Open),
    item("Dangling Start", Cmd::ScheduleView(16), When::Open),
    item("Dangling Finish", Cmd::ScheduleView(17), When::Open),
];
/// View > Layout. Sam's layout dialog opens and manages saved layouts.
pub const LAYOUT: &[Entry] = &[
    item("Open...", Cmd::Layouts, When::Always),
    item("Save", Cmd::SaveLayout, When::Always),
    item("Save as...", Cmd::SaveLayoutAs, When::Always),
];
/// View > Show on Top in the 25.12 release's order: Table, Gantt Chart, Chart View
/// (the standard name for the box chart of the Projects, WBS and Resources windows), Activity Usage Spreadsheet, Resource Usage
/// Spreadsheet, Activity Network. Activity Network and the activity usage spreadsheet are the Activities window's (
pub const VIEW_MAIN_TOP: &[Entry] = &[
    item("Table", Cmd::ShowTable, When::OpenOrProjects),
    item("Gantt Chart", Cmd::ShowGantt, When::OpenOrProjects),
    item("Chart View", Cmd::HierarchyChart, When::ChartWindow),
    item("Activity Usage Spreadsheet", Cmd::ShowTop(TopPane::ActivityUsage), When::ActivitiesWindow),
    item("Resource Usage Spreadsheet", Cmd::ShowTop(TopPane::ResourceUsage), When::ResourcesWindow),
    item("Activity Network", Cmd::NetworkView, When::ActivitiesWindow),
];
/// View > Activity Network (UI-02): the layout dialog opened on its Activity Network Options section.
/// From the standard help, to be confirmed by the interface inventory.
pub const VIEW_NETWORK: &[Entry] = &[item("Activity Network Options...", Cmd::NetworkOptions, When::Open)];
/// View > Show on Bottom. SAM's usage spreadsheet (resources by activity) and usage profiles open in their own
/// window rather than the bottom pane (U2).
pub const VIEW_MAIN_BOTTOM: &[Entry] = &[
    item("No Bottom Layout", Cmd::HideDetails, When::OpenOrProjects),
    item("Details", Cmd::ShowDetails, When::OpenOrProjects),
    item("Activity Table", Cmd::ShowBottom(BottomPane::ActivityTable), When::ActivitiesWindow),
    item("Gantt Chart", Cmd::ShowBottom(BottomPane::Gantt), When::ActivitiesWindow),
    item("Activity Usage Spreadsheet", Cmd::ShowBottom(BottomPane::ActivityUsage), When::ActivitiesWindow),
    item("Resource Usage Spreadsheet", Cmd::UsageSpreadsheet, When::ActivitiesWindow),
    item("Activity Usage Profile", Cmd::UsageProfile(true), When::ActivitiesWindow),
    item("Resource Usage Profile", Cmd::UsageProfile(false), When::ActivitiesWindow),
    // The standard behaviour greys Trace Logic outside the Activities window.
    item("Trace Logic", Cmd::ShowTraceLogic, When::ActivitiesWindow),
];
// enabled), where they zoom the Projects window's chart; Zoom To Best Fit only fits the Activity Network
// (App::command_available; screens2).
pub const VIEW_ZOOM: &[Entry] = &[
    item("Zoom In", Cmd::ZoomIn, When::ChartLayout),
    item("Zoom Out", Cmd::ZoomOut, When::ChartLayout),
    item("Zoom To Best Fit", Cmd::ZoomFit, When::Open),
];
/// Assignments, WBS, Assign and Maintain Baselines, WPs & Docs, Thresholds, Issues, Risks, Set Default Project (U2
/// part 2). The standard Additional Activities View and Expenses have no SAM counterpart yet (h6_aliases missing_reasons);
/// SAM's own comparison and performance items follow. With no project open the 25.12 release greys the whole menu, Activities
/// Reports windows: the Project bar's Activities to Risks all disabled), so they need an open project too.
pub const PROJECT: &[Entry] = &[
    item("Activities", Cmd::Go(Pane::Activities, false), When::Open),
    item("Additional Activities View", Cmd::AdditionalActivities, When::Open),
    item("Resource Assignments", Cmd::AssignmentsWindow, When::Open),
    item("WBS", Cmd::Go(Pane::Wbs, false), When::Open),
    Entry::Separator,
    item("Assign Baselines...", Cmd::AssignBaselines, When::Open),
    item("Maintain Baselines...", Cmd::MaintainBaselines, When::Open),
    item("Expenses", Cmd::ProjectExpenses, When::Open),
    Entry::Separator,
    item("Work Products and Documents...", Cmd::WorkProducts, When::Open),
    item("Thresholds...", Cmd::Thresholds, When::Open),
    item("Issues", Cmd::Issues, When::Open),
    item("Risks...", Cmd::Risks, When::Open),
    Entry::Separator,
    item("Set Default Project...", Cmd::SetDefaultProject, When::Open),
    Entry::Separator,
    item("Baseline Comparison...", Cmd::BaselineComparison, When::Open),
    item("Performance Inputs...", Cmd::PerformanceInputs, When::Open),
    item("Earned Cost...", Cmd::EarnedCost, When::Open),
];
// Resource Codes, Project Codes, Activity Codes, Role Codes, Assignment Codes, User Defined Fields | Stored Images |
// Calendars, Resource Shifts, Activity Step Templates, Cost Accounts, Funding Sources, Resource Curves | External
// Applications. Funding Sources is the enterprise funding source dictionary (also under Admin). The standard behaviour enables the
// dictionaries with no project open: with no project they open the workspace's lists
// (global_dictionary_window.rs; Calendars the global calendar catalog), with a project the project's own dialogs.
pub const ENTERPRISE: &[Entry] = &[
    item("Projects", Cmd::Go(Pane::Projects, false), When::Always),
    item("Enterprise Project Structure...", Cmd::Eps, When::Always),
    item("Tracking", Cmd::TrackingView, When::Always),
    item("Project Portfolios...", Cmd::ProjectPortfolios, When::Always),
    Entry::Separator,
    item("Resources", Cmd::Go(Pane::Resources, true), When::Always),
    item("Roles...", Cmd::Roles, When::Always),
    item("OBS...", Cmd::EnterpriseObs, When::Always),
    Entry::Separator,
    item("Resource Codes...", Cmd::ResourceCodes, When::Always),
    item("Project Codes...", Cmd::ProjectCodes, When::Always),
    item("Activity Codes...", Cmd::ActivityCodes, When::Always),
    item("Global and EPS Activity Codes...", Cmd::CompanyCodes, When::Always),
    item("Role Codes...", Cmd::RoleCodes, When::Always),
    item("Assignment Codes...", Cmd::AssignmentCodes, When::Always),
    item("User Defined Fields...", Cmd::UserDefinedFields, When::Always),
    item("Stored Images...", Cmd::StoredImages, When::Always),
    Entry::Separator,
    item("Calendars...", Cmd::Calendars, When::Always),
    item("Company Calendars...", Cmd::CompanyCalendars, When::Always),
    item("Resource Shifts...", Cmd::ResourceShifts, When::Always),
    item("Activity Step Templates...", Cmd::StepTemplates, When::Always),
    item("Cost Accounts...", Cmd::CostAccounts, When::Always),
    item("Funding Sources...", Cmd::FundingDictionary, When::Always),
    item("Resource Curves...", Cmd::ResourceCurves, When::Always),
    item("External Applications...", Cmd::ExternalApplications, When::Always),
    Entry::Separator,
    item("Cost Account Report...", Cmd::ExpenseReport, When::Open),
];
// The standard Tools menu with no project open: Visualizer, Schedule Comparison. SAM's Visualizer is the
// Activities window's swimlane view.
pub const TOOLS: &[Entry] = &[
    item("Visualizer", Cmd::VisualizerView, When::Always),
    Entry::Separator,
    keyed("Schedule ...", "F9", Cmd::Schedule, When::Open),
    item("Check Schedule Report", Cmd::CheckSchedule, When::Open),
    item("Project Checker...", Cmd::ProjectChecker, When::Always),
    // 0.4 (submission): beside the two checks it builds on (design\0.4 TOOLS-MENU).
    item("Schedule Health...", Cmd::ScheduleHealth, When::Open),
    keyed("Level Resources...", "Shift+F9", Cmd::LevelResources, When::Open),
    Entry::Separator,
    // The 25.12 release's Global Change list; its Import and Export read and write
    //.pcf files. The specification file window and the activity-name window are SAM's own.
    item("Global Change...", Cmd::GlobalChange, When::Open),
    item("Global Change Specification...", Cmd::GlobalChangeFile, When::Open),
    item("Global Change Activity Names...", Cmd::GlobalNames, When::Open),
    item("Reflections...", Cmd::Reflections, When::Open),
    item("Apply Actuals...", Cmd::ApplyActuals, When::Open),
    item("Update Progress...", Cmd::UpdateProgress, When::Open),
    Entry::Menu("Summarize", TOOLS_SUMMARIZE),
    // The 25.12 release lists Store Period Performance between Summarize and Disable Auto-Reorganization;
    // SAM stores a period in the Financial Periods tab of the project finance window, so the entry opens that tab.
    item("Store Period Performance...", Cmd::Finance(0), When::Open),
    item("Top Down Estimation...", Cmd::TopDown, When::Open),
    item("Recalculate Assignment Costs...", Cmd::RecalculateAssignmentCosts, When::Open),
    item("Tracking Layouts...", Cmd::Tracking, When::Open),
    item("Issue Navigator...", Cmd::IssueNavigator, When::Open),
    item("Monitor Thresholds...", Cmd::MonitorThresholds, When::Always),
    item("Circular Relationships...", Cmd::CircularRelationships, When::Open),
    item("Trace Driving Path...", Cmd::TraceDrivingPath, When::Open),
    item("Schedule Comparison...", Cmd::ScheduleComparison, When::Always),
    item("Window Analysis...", Cmd::WindowAnalysis, When::Always),
    item("Time Impact Analysis...", Cmd::TimeImpact, When::Always),
    item("Job Services...", Cmd::JobServices, When::Always),
    // Where a planner sees it without scrolling Tools.
    item("Connect an AI Agent...", Cmd::ConnectAiAgent, When::Always),
    Entry::Menu("Approvals", APPROVALS),
    Entry::Separator,
    Entry::Menu("Reports", TOOLS_REPORTS),
    item("Report Wizard...", Cmd::Reports, When::Open),
    item("Schedule Reports...", Cmd::ScheduleReports, When::Open),
    item("Submission Pack...", Cmd::SubmissionPack, When::Open),
    item("Publish Project Website...", Cmd::Website, When::Open),
];
// The standard Tools > Approvals (EPPM only, help chapter "Approvals"); exact entry point unverified.
// The 25.12 release's Tools > Summarize submenu: Open Projects needs a project, All Projects does not (screens2).
pub const TOOLS_SUMMARIZE: &[Entry] = &[
    item("Open Projects", Cmd::SummarizeNow, When::Open),
    item("All Projects...", Cmd::SummarizeAll, When::Always),
];
// The standard Tools > Reports submenu. Report Groups has no SAM window yet (BLOCKED, screens2 disposition); Batch Reports is SAM's own window.
pub const TOOLS_REPORTS: &[Entry] = &[
    item("Reports...", Cmd::ReportsView, When::Always),
    item("Batch Reports...", Cmd::BatchReports, When::Open),
];

pub const APPROVALS: &[Entry] = &[
    item("Timesheets...", Cmd::Timesheets, When::Always),
    item("Status Updates...", Cmd::StatusUpdates, When::Always),
];

// Calendars edits the workspace's calendars (the Enterprise Funding Sources dialog's section), as the standard edits its
// global dictionary, so it needs no open project; a project's own periods are on Project Funding Sources' tabs.
pub const ADMIN: &[Entry] = &[
    item("Admin Preferences...", Cmd::AdminPreferences, When::Always),
    item("Admin Categories...", Cmd::AdminCategories, When::Always),
    item("Currencies...", Cmd::Currencies, When::Always),
    item("Financial Period Calendars...", Cmd::FinancialPeriodCalendars, When::Always),
    item("Units of Measure...", Cmd::UnitsOfMeasure, When::Always),
    item("Enterprise Funding Sources...", Cmd::FundingDictionary, When::Always),
    item("SAM Accounts...", Cmd::ManageAccounts, When::Always),
    item("Users and Global Profiles...", Cmd::GlobalSecurity, When::Always),
    item("Exchange Templates...", Cmd::ExchangeTemplates, When::Always),
    item("Project Access...", Cmd::ProjectAccess, When::Open),
    item("Database Connection Settings...", Cmd::DatabaseConnectionSettings, When::Always),
    item("Open Enterprise database...", Cmd::OpenCompatDatabase, When::Always),
    item("EPPM Connections...", Cmd::EppmConnections, When::Always),
    item("Copy or Delete Project...", Cmd::ProjectCopyDelete, When::Always),
    item("Work Offline...", Cmd::WorkOffline, When::Always),
    item("Project Funding Sources...", Cmd::Finance(1), When::Open),
    item("Project Budget and Spending...", Cmd::Finance(2), When::Open),
    Entry::Separator,
    item("Expense Category Report...", Cmd::ExpenseReport, When::Open),
    item("Project Revision History...", Cmd::RevisionHistory, When::History),
];
// The 22.12 release and 25.12 keys: Local Help Ctrl+F1, Online Help Ctrl+Alt+F1; F1 stays context help.
pub const HELP: &[Entry] = &[
    keyed("Local Help", "Ctrl+F1", Cmd::HelpContents, When::Always),
    item("What's New...", Cmd::WhatsNew, When::Always),
    keyed("Online Help", "Ctrl+Alt+F1", Cmd::OnlineHelp, When::Always),
    Entry::Separator,
    item("Report a Problem...", Cmd::ReportProblem, When::Always),
    item("About...", Cmd::About, When::Always),
];
/// Each language by its own name, so a person finds it whatever SAM speaks now.
pub const VIEW_LANGUAGE: &[Entry] = &{
    let mut menu = [Entry::Separator; crate::lang::LANGUAGES.len()];
    let mut n = 0;
    while n < menu.len() {
        menu[n] = item(crate::lang::LANGUAGES[n].name, Cmd::Language(crate::lang::LANGUAGES[n].code), When::Always);
        n += 1;
    }
    menu
};
pub const VIEW_TEXT_SIZE: &[Entry] = &[
    keyed("Increase", "Ctrl++", Cmd::TextSizeUp, When::Always),
    keyed("Decrease", "Ctrl+-", Cmd::TextSizeDown, When::Always),
    keyed("Standard Size", "Ctrl+0", Cmd::TextSizeStandard, When::Always),
];

/// by Role, Roles, Activity Codes, Predecessors, Successors). Roles opens SAM's Roles dialog, where an activity's
/// role demands are kept, as the Assign toolbar's Roles does (U2 part 2); Resources by Role is not built
/// (h6_aliases missing_reasons). Step Templates is SAM's place for the standard Assign toolbar Steps.
pub const ACTIVITY_ASSIGN: &[Entry] = &[
    item("Resources...", Cmd::AssignResources, When::Selection),
    item("Resources by Role...", Cmd::ResourcesByRole, When::Selection),
    item("Roles...", Cmd::AssignRoles, When::Selection),
    item("Activity Codes...", Cmd::AssignActivityCodes, When::Selection),
    item("Predecessors...", Cmd::AssignPredecessors, When::Selection),
    item("Successors...", Cmd::AssignSuccessors, When::Selection),
    item("Step Templates...", Cmd::AssignStepTemplates, When::Selection),
];
/// The Activities table's right-click menu, on a row and on every column header, in the 25.12 release's order and groups
/// Ctrl+Minus for its text size, so those keys are not shown.
pub const ACTIVITY_TABLE_CONTEXT: &[Entry] = &[
    item("Activity Details", Cmd::ActivityDetails, When::Selection),
    Entry::Separator,
    keyed("Cut", "Ctrl+X", Cmd::CutActivities, When::ActivitySelection),
    keyed("Copy", "Ctrl+C", Cmd::CopyActivities, When::ActivitySelection),
    keyed("Paste", "Ctrl+V", Cmd::PasteActivities, When::ActivityPaste),
    keyed("Fill Down", "Ctrl+E", Cmd::FillDown, When::Open),
    Entry::Separator,
    keyed("Add", "Ins", Cmd::Add, When::Open),
    keyed("Delete", "Del", Cmd::Delete, When::ActivitySelection),
    item("Dissolve", Cmd::DissolveActivity, When::ActivitySelection),
    item("Renumber Activity IDs", Cmd::RenumberActivities, When::ActivitySelection),
    item("Export to Excel", Cmd::ExportToExcel, When::Open),
    Entry::Separator,
    Entry::Menu("Assign", ACTIVITY_ASSIGN),
    keyed("Link Activities", "Ctrl+F2", Cmd::LinkActivities, When::ActivitySelection),
    keyed("Unlink Activities", "Ctrl+Shift+F2", Cmd::UnlinkActivities, When::ActivitySelection),
    keyed("Indent Activities", "Alt+Shift+Right", Cmd::IndentActivities, When::ActivitySelection),
    keyed("Outdent Activities", "Alt+Shift+Left", Cmd::OutdentActivities, When::ActivitySelection),
    Entry::Separator,
    item("Columns...", Cmd::Columns, When::Open),
    item("Line Numbers", Cmd::LineNumbers, When::Open),
    item("Table Font and Row...", Cmd::TableFontRow, When::Open),
    Entry::Separator,
    item("Filters...", Cmd::Filters, When::Open),
    item("Group and Sort...", Cmd::GroupSort, When::Open),
    Entry::Separator,
    item("Expand All", Cmd::ExpandAll, When::ActivityGroups),
    item("Collapse All", Cmd::CollapseAll, When::ActivityGroups),
    item("Collapse To...", Cmd::CollapseTo, When::ActivityGroups),
];
pub const ACTIVITY_GROUP_CONTEXT: &[Entry] = &[item("Paste", Cmd::PasteActivities, When::ActivityPaste)];
pub const ACTIVITY_BLANK_CONTEXT: &[Entry] = &[item("Activity Details", Cmd::ActivityDetails, When::Open)];
// r18: the reference's Gantt chart menu (r16-atlas captures\main-activities\rclick-gantt.png), not the table's.
pub const ACTIVITY_GANTT_CONTEXT: &[Entry] = &[
    item("Activity Details", Cmd::ActivityDetails, When::Selection),
    Entry::Separator,
    item("Bars...", Cmd::BarsDialog, When::ChartLayout),
    item("Bar Chart Options...", Cmd::BarChartOptions, When::ChartLayout),
    item("Timescale...", Cmd::TimeScaleDialog, When::ChartLayout),
    Entry::Separator,
    Entry::Menu("Attachments", VIEW_ATTACHMENTS),
];
pub const VIEW_LAYOUT_CONTEXT: &[Entry] = &[
    item("Open...", Cmd::Layouts, When::Open),
    item("Save", Cmd::SaveLayout, When::Open),
    item("Save As...", Cmd::SaveLayoutAs, When::Open),
];
pub const VIEW_BOTTOM_CONTEXT: &[Entry] = &[
    item("No Bottom Layout", Cmd::HideDetails, When::Open),
    item("Activity Details", Cmd::ShowDetails, When::Open),
    item("Trace Logic", Cmd::ShowTraceLogic, When::Open),
    item("Trace Driving Path...", Cmd::TraceDrivingPath, When::Open),
];
pub const VIEW_TOP_CONTEXT: &[Entry] = &[
    item("Activity Table", Cmd::ShowTable, When::Open),
    item("Gantt Chart", Cmd::ShowGantt, When::Open),
    item("Activity Network", Cmd::NetworkView, When::Open),
    item("Visualizer", Cmd::VisualizerView, When::Open),
];
pub const VIEW_OPTIONS_CONTEXT: &[Entry] = &[
    Entry::Menu("Layout", VIEW_LAYOUT_CONTEXT),
    item("Columns...", Cmd::Columns, When::Open),
    item("Filters...", Cmd::Filters, When::Open),
    item("Group and Sort...", Cmd::GroupSort, When::Open),
    Entry::Menu("Show on Top", VIEW_TOP_CONTEXT),
    Entry::Menu("Show on Bottom", VIEW_BOTTOM_CONTEXT),
    item("Hint Help", Cmd::ToggleHints, When::Always),
    item("Expand All", Cmd::ExpandAll, When::ActivityGroups),
    item("Collapse All", Cmd::CollapseAll, When::ActivityGroups),
    item("Collapse To...", Cmd::CollapseTo, When::ActivityGroups),
];
/// and Expand All, Collapse All and Collapse To of the EPS tree). SAM's Open Project stays first.
pub const PROJECT_CONTEXT: &[Entry] = &[
    keyed("Open Project", "Ctrl+O", Cmd::OpenSelectedProject, When::Selection),
    // r18: no Send Project here, as the reference's menu (r16-atlas captures\main-projects\rclick.png); it stays in File.
    item("Project Details", Cmd::ToggleDetails, When::Always),
    item("Summarize Project...", Cmd::Summarize, When::Open),
    item("Delete Project Summaries...", Cmd::DeleteSummaries, When::Open),
    Entry::Separator,
    keyed("Cut", "Ctrl+X", Cmd::CutProject, When::Always),
    keyed("Copy", "Ctrl+C", Cmd::CopyProject, When::Always),
    keyed("Paste", "Ctrl+V", Cmd::PasteProject, When::Always),
    keyed("Fill Down", "Ctrl+E", Cmd::FillDown, When::Always),
    Entry::Separator,
    keyed("Add", "Ins", Cmd::Add, When::Always),
    keyed("Delete", "Del", Cmd::DeleteProject, When::Always),
    Entry::Separator,
    item("Columns", Cmd::Layouts, When::Always),
    item("Table Font and Row...", Cmd::Layouts, When::Always),
    Entry::Menu("Chart Box Template", CHART_TEMPLATE),
    item("Chart Font and Colors...", Cmd::ChartFontColors, When::ChartShown),
    Entry::Separator,
    Entry::Menu("Filter By", VIEW_FILTER_BY),
    Entry::Menu("Group and Sort By", VIEW_GROUP_SORT),
    Entry::Separator,
    Entry::Menu("Zoom", VIEW_ZOOM),
    Entry::Separator,
    item("Expand All", Cmd::ExpandTree, When::Always),
    item("Collapse All", Cmd::CollapseTree, When::Always),
    item("Collapse To...", Cmd::CollapseTreeTo, When::Always),
];
/// Group and Sort By in the WBS and Resources windows: their layout's grouping (the Projects window adds EPS and List).
pub const LAYOUT_GROUP_SORT: &[Entry] = &[item("Customize...", Cmd::Layouts, When::Always)];
pub const PROJECT_BLANK_NO_SELECTION_CONTEXT: &[Entry] = &[
    item("Project Details", Cmd::ToggleDetails, When::Always),
    Entry::Separator,
    keyed("Add", "Ins", Cmd::Add, When::Always),
];
/// The WBS Move commands stay on the WBS Move toolbar and their Ctrl+arrow keys, as in the standard behaviour. WBS Category Value and WBS
/// Earned Value are where the standard behaviour keeps them, on the WBS details' General and Earned Value tabs, not here.
pub const WBS_CONTEXT: &[Entry] = &[
    item("WBS Details", Cmd::ToggleDetails, When::Always),
    Entry::Separator,
    keyed("Cut", "Ctrl+X", Cmd::CutWbs, When::Open),
    keyed("Copy", "Ctrl+C", Cmd::CopyWbs, When::Open),
    keyed("Paste", "Ctrl+V", Cmd::PasteWbs, When::Open),
    keyed("Fill Down", "Ctrl+E", Cmd::FillDown, When::Open),
    Entry::Separator,
    keyed("Add", "Ins", Cmd::Add, When::Open),
    keyed("Delete", "Del", Cmd::MergeDeleteWbs, When::Open),
    Entry::Separator,
    item("Columns", Cmd::Layouts, When::Open),
    item("Table Font and Row...", Cmd::Layouts, When::Open),
    Entry::Menu("Chart Box Template", CHART_TEMPLATE),
    item("Chart Font and Colors...", Cmd::ChartFontColors, When::ChartShown),
    Entry::Separator,
    Entry::Menu("Group and Sort By", LAYOUT_GROUP_SORT),
    Entry::Separator,
    Entry::Menu("Zoom", VIEW_ZOOM),
    Entry::Separator,
    item("Expand All", Cmd::ExpandTree, When::Open),
    item("Collapse All", Cmd::CollapseTree, When::Open),
    item("Collapse To...", Cmd::CollapseTreeTo, When::Open),
];
pub const PROJECT_CHART_CONTEXT: &[Entry] = &[item("Project Details", Cmd::ToggleDetails, When::Always)];
pub const WBS_CHART_CONTEXT: &[Entry] = &[item("WBS Details", Cmd::ToggleDetails, When::Always)];
pub const PROJECT_TOP_CONTEXT: &[Entry] = &[
    item("Project Table", Cmd::ShowTable, When::Always),
    item("Gantt Chart", Cmd::ShowGantt, When::Always),
    item("Chart View", Cmd::HierarchyChart, When::Always),
];
pub const PROJECT_BOTTOM_CONTEXT: &[Entry] = &[
    item("No Bottom Layout", Cmd::HideDetails, When::Always),
    item("Project Details", Cmd::ShowDetails, When::Always),
];
/// All and Collapse To fold the EPS tree.
pub const PROJECT_OPTIONS_CONTEXT: &[Entry] = &[
    Entry::Menu("Arrange Children", CHART_ARRANGE),
    Entry::Menu("Align Children", CHART_ALIGN),
    item("Columns", Cmd::Layouts, When::Always),
    item("Table Font and Row...", Cmd::Layouts, When::Always),
    Entry::Menu("Chart Box Template", CHART_TEMPLATE),
    item("Chart Font and Colors...", Cmd::ChartFontColors, When::ChartShown),
    Entry::Separator,
    Entry::Menu("Filter By", VIEW_FILTER_BY),
    Entry::Menu("Group and Sort By", VIEW_GROUP_SORT),
    Entry::Separator,
    Entry::Menu("Show on Top", PROJECT_TOP_CONTEXT),
    Entry::Menu("Show on Bottom", PROJECT_BOTTOM_CONTEXT),
    Entry::Separator,
    item("Hint Help", Cmd::ToggleHints, When::Always),
    Entry::Separator,
    Entry::Menu("Zoom", VIEW_ZOOM),
    item("Expand All", Cmd::ExpandTree, When::Always),
    item("Collapse All", Cmd::CollapseTree, When::Always),
    item("Collapse To...", Cmd::CollapseTreeTo, When::Always),
];
/// The WBS window's layout options bar menu.
pub const WBS_OPTIONS_CONTEXT: &[Entry] = &[
    Entry::Menu("Arrange Children", CHART_ARRANGE),
    Entry::Menu("Align Children", CHART_ALIGN),
    item("Columns", Cmd::Layouts, When::Always),
    item("Table Font and Row...", Cmd::Layouts, When::Always),
    Entry::Menu("Chart Box Template", CHART_TEMPLATE),
    item("Chart Font and Colors...", Cmd::ChartFontColors, When::ChartShown),
    Entry::Separator,
    Entry::Menu("Group and Sort By", LAYOUT_GROUP_SORT),
    Entry::Separator,
    Entry::Menu("Show on Top", PROJECT_TOP_CONTEXT),
    Entry::Menu("Show on Bottom", PROJECT_BOTTOM_CONTEXT),
    Entry::Separator,
    item("Hint Help", Cmd::ToggleHints, When::Always),
    Entry::Separator,
    Entry::Menu("Zoom", VIEW_ZOOM),
    item("Expand All", Cmd::ExpandTree, When::Always),
    item("Collapse All", Cmd::CollapseTree, When::Always),
    item("Collapse To...", Cmd::CollapseTreeTo, When::Always),
];
/// Details...). Customize opens SAM's choice of shown tabs.
pub const PROJECT_DETAIL_TAB_CONTEXT: &[Entry] = &[
    item("Hide Detail Window", Cmd::HideDetails, When::Always),
    item("Customize Project Details...", Cmd::CustomizeDetails, When::Always),
];
pub const ACTIVITY_DETAIL_TAB_CONTEXT: &[Entry] = &[
    item("Hide Detail Window", Cmd::HideDetails, When::Always),
    item("Customize Activity Details...", Cmd::CustomizeDetails, When::Always),
];
/// All and Collapse All have no SAM command in this window yet.
/// The Resource Assignments window's table menu (r18; the reference's, r16-atlas captures\main-resource-assignments\rclick.png: Copy,
/// Fill Down, Add, Delete, Columns, Table Font and Row, Filters, Group and Sort By, Expand / Collapse All, Collapse To):
/// the items SAM's assignments table carries out, Add through Assign Resources and the layout's own windows.
pub const ASSIGNMENT_CONTEXT: &[Entry] = &[
    keyed("Add", "Ins", Cmd::AssignResources, When::Open),
    Entry::Separator,
    item("Columns...", Cmd::Columns, When::Open),
    Entry::Separator,
    item("Filters...", Cmd::Filters, When::Open),
    item("Group and Sort...", Cmd::GroupSort, When::Open),
];
pub const RESOURCE_CONTEXT: &[Entry] = &[
    item("Details", Cmd::ToggleDetails, When::Always),
    Entry::Separator,
    item("Chart View", Cmd::HierarchyChart, When::Always),
    Entry::Separator,
    // r18: Cut, Copy and Paste as the reference's menu has them (r16-atlas captures\main-resources\rclick.png); SAM's
    // resource clipboard (copy_selected_resources) was reachable only from the Edit menu and the toolbar.
    keyed("Cut", "Ctrl+X", Cmd::CutActivities, When::RowCopy),
    keyed("Copy", "Ctrl+C", Cmd::CopyActivities, When::RowCopy),
    keyed("Paste", "Ctrl+V", Cmd::PasteActivities, When::Open),
    keyed("Fill Down", "Ctrl+E", Cmd::FillDown, When::Open),
    Entry::Separator,
    keyed("Add", "Ins", Cmd::Add, When::Open),
    keyed("Delete", "Del", Cmd::Delete, When::Open),
    Entry::Separator,
    Entry::Menu("Chart Box Template", CHART_TEMPLATE),
    item("Chart Font and Colors...", Cmd::ChartFontColors, When::ChartShown),
    Entry::Separator,
    Entry::Menu("Zoom", VIEW_ZOOM),
];
/// The Resources window's options bar menu.
pub const RESOURCE_OPTIONS_CONTEXT: &[Entry] = &[
    item("Details", Cmd::ToggleDetails, When::Always),
    Entry::Separator,
    item("Chart View", Cmd::HierarchyChart, When::Always),
    Entry::Separator,
    Entry::Menu("Arrange Children", CHART_ARRANGE),
    Entry::Menu("Align Children", CHART_ALIGN),
    Entry::Menu("Chart Box Template", CHART_TEMPLATE),
    item("Chart Font and Colors...", Cmd::ChartFontColors, When::ChartShown),
    Entry::Separator,
    Entry::Menu("Zoom", VIEW_ZOOM),
    item("Hint Help", Cmd::ToggleHints, When::Always),
];
pub const CONTEXT_MENUS: &[(&str, &[Entry])] = &[
    ("Activities window > Activity Table pane > right-click mnuTask (on vgrdTask)", ACTIVITY_TABLE_CONTEXT),
    ("Activities window > Gantt Chart pane > right-click mnuTask (on vgrdTask, vqgGantt)", ACTIVITY_GANTT_CONTEXT),
    ("Activities window > right-click mnuViewOptions (on cmdOptionBarLeft)", VIEW_OPTIONS_CONTEXT),
    ("Projects / WBS window > right-click mnuWBSGrid (on vgrdWBS, vqdWBSDiagram)", PROJECT_CONTEXT),
    ("Projects / WBS window > right-click mnuWBS (on cmdOptBar)", PROJECT_OPTIONS_CONTEXT),
    ("Projects / WBS window > right-click mnuEditTab (on tabDetail)", PROJECT_DETAIL_TAB_CONTEXT),
    ("Activities window > Activity Details pane > right-click mnuEditTab (on tabTaskGrid)", ACTIVITY_DETAIL_TAB_CONTEXT),
    ("Resources window > right-click mnuRightClick (on vgrdRsrc, vqdRsrcDiagram)", RESOURCE_CONTEXT),
    ("Resources window > right-click mnuRsrc (on cmdOptBar)", RESOURCE_OPTIONS_CONTEXT),
];

/// The menu bar, left to right.
pub const MAIN_MENU: &[(&str, &[Entry])] = &[
    ("File", FILE),
    ("Edit", EDIT),
    ("View", VIEW),
    ("Project", PROJECT),
    ("Enterprise", ENTERPRISE),
    ("Tools", TOOLS),
    ("Admin", ADMIN),
    ("Help", HELP),
];

/// Where docks a toolbar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dock {
    Left,
    Right,
    /// The standard top dock row. Sam currently wraps all top bars into one strip.
    Top(u8),
}

/// A toolbar button.
#[derive(Clone, Copy, Debug)]
pub struct Tool {
    /// The standard caption (a leading symbol, if any, is not part of it: see [`Tool::caption`]). The button draws its icon
    /// from icons.rs and keeps this as its accessible name and the dump's label.
    pub label: &'static str,
    /// The standard shortcut for the button.
    pub shortcut: Option<&'static str>,
    pub cmd: Cmd,
    pub when: When,
    /// Drawn in the accent colour.
    pub accent: bool,
    /// False for a button the standard behaviour keeps off its bar until "Add or Remove Buttons"
    /// adds it. Sam doesn't draw those; the dump lists them as hidden.
    pub shown: bool,
    /// A drop-down button (the standard Layout bar: Columns, Filter By, Group and Sort by): clicking lists these menu
    /// entries instead of running `cmd` (U2). `cmd` stays the button's main command for the dump.
    pub menu: Option<&'static [Entry]>,
}

const fn tool(label: &'static str, cmd: Cmd, when: When) -> Tool {
    Tool { label, shortcut: None, cmd, when, accent: false, shown: true, menu: None }
}

impl Tool {
    /// The standard caption, independent of the icon decorating Sam's button.
    pub fn caption(&self) -> &str {
        self.label.trim_start_matches(|c: char| !c.is_ascii_alphanumeric())
    }
    const fn key(self, shortcut: &'static str) -> Tool {
        Tool { shortcut: Some(shortcut), ..self }
    }
    const fn accent(self) -> Tool {
        Tool { accent: true, ..self }
    }
    const fn hidden(self) -> Tool {
        Tool { shown: false, ..self }
    }
    const fn drop_down(self, entries: &'static [Entry]) -> Tool {
        Tool { menu: Some(entries), ..self }
    }
}

/// The chevron at the end of every drawn bar (the standard "More Buttons"): it lists the bar's buttons the standard behaviour keeps hidden,
/// then hides the bar or resets all bars.
pub const MORE_BUTTONS: &str = "More Buttons";

/// A toolbar: The standard name, where docks it, and its buttons in the standard order.
#[derive(Clone, Copy, Debug)]
pub struct Bar {
    pub name: &'static str,
    pub dock: Dock,
    pub tools: &'static [Tool],
}

/// The standard toolbars that hold Sam commands, in the standard dock order: left (Enterprise
/// above Project), right (Edit), then the top rows. A bar with no shown button
/// isn't drawn. A button may share its label with a menu item (the menu's row is only
/// drawn while that menu is open). Every drawn bar ends with the standard More Buttons chevron.
pub const BARS: &[Bar] = &[
    Bar {
        name: "Enterprise",
        dock: Dock::Left,
        tools: &[
            tool("▦  Projects", Cmd::Go(Pane::Projects, true), When::Always),
            tool("Resources", Cmd::Go(Pane::Resources, true), When::Always),
            // The 25.12 release enables both with no project open and opens its windows as tabs.
            tool("Reports", Cmd::ReportsView, When::Always),
            tool("Tracking", Cmd::TrackingView, When::Always),
        ],
    },
    Bar {
        name: "Project",
        dock: Dock::Left,
        tools: &[
            // The standard behaviour greys Activities and WBS with no project open, like the rest of this bar.
            tool("≡  Activities", Cmd::Go(Pane::Activities, true), When::Open),
            tool("Additional Activities View", Cmd::AdditionalActivities, When::Open),
            tool("⊞  WBS", Cmd::Go(Pane::Wbs, true), When::Open),
            tool("Resource Assignments", Cmd::AssignmentsWindow, When::Open),
            tool("WPs & Docs", Cmd::WorkProducts, When::Open),
            tool("Expenses", Cmd::ProjectExpenses, When::Open),
            tool("Risks", Cmd::Risks, When::Open),
            tool("Issues", Cmd::Issues, When::Open).hidden(),
            tool("Thresholds...", Cmd::Thresholds, When::Open).hidden(),
            tool("Assign Baselines...", Cmd::AssignBaselines, When::Open).hidden(),
            tool("Maintain Baselines...", Cmd::MaintainBaselines, When::Open).hidden(),
        ],
    },
    Bar {
        name: "Edit",
        dock: Dock::Right,
        tools: &[
            tool("+ Add", Cmd::Add, When::OpenOrProjects).accent(),
            // The standard Edit toolbar Delete follows Edit > Delete (the Projects window's focused row with no project open).
            tool("− Delete", Cmd::Delete, When::RowDelete),
            tool("Cut", Cmd::CutActivities, When::RowCopy).key("Ctrl+X"),
            tool("Copy", Cmd::CopyActivities, When::RowCopy).key("Ctrl+C"),
            tool("Paste", Cmd::PasteActivities, When::ActivityPaste).key("Ctrl+V"),
            tool("Spell Check", Cmd::SpellCheck, When::OpenOrProjects).key("F7").hidden(),
            tool("↶ Undo", Cmd::Undo, When::CanUndo).key("Ctrl+Z").hidden(),
        ],
    },
    Bar {
        name: "Assign", dock: Dock::Right,
        tools: &[
            tool("▣ Resources...", Cmd::AssignResources, When::ActivitySelection),
            tool("▣ Resources by Role...", Cmd::ResourcesByRole, When::ActivitySelection),
            // The standard Assign Roles window over the selected activity.
            tool("▣ Roles...", Cmd::AssignRoles, When::ActivitySelection),
            tool("▣ Activity Codes...", Cmd::AssignActivityCodes, When::ActivitySelection),
            tool("← Predecessors...", Cmd::AssignPredecessors, When::ActivitySelection),
            tool("→ Successors...", Cmd::AssignSuccessors, When::ActivitySelection),
            // The standard "Steps" button; named for what it opens so it does not share the Steps details tab's name.
            tool("▣ Step Templates...", Cmd::AssignStepTemplates, When::ActivitySelection),
        ],
    },
    // The standard Move bar moves the selected element among its siblings; SAM moves WBS elements (WBS window).
    Bar {
        name: "Move", dock: Dock::Right,
        tools: &[
            tool("Move Up", Cmd::WbsMove(sam_domain::wbs::Move::Up), When::WbsWindow),
            tool("Move Down", Cmd::WbsMove(sam_domain::wbs::Move::Down), When::WbsWindow),
            tool("Move Left", Cmd::WbsMove(sam_domain::wbs::Move::Left), When::WbsWindow),
            tool("Move Right", Cmd::WbsMove(sam_domain::wbs::Move::Right), When::WbsWindow),
        ],
    },
    // The 25.12 release's Top Layout toolbar: Table, Gantt Chart, Activity Network, Relationship Lines, Chart View
    // (screenblk2); Visualizer is on the Tools toolbar, as in the standard behaviour.
    Bar { name: "Top Layout", dock: Dock::Top(1), tools: &[
        tool("Table", Cmd::ShowTable, When::OpenOrProjects),
        tool("Gantt Chart", Cmd::ShowGantt, When::OpenOrProjects),
        tool("Activity Network", Cmd::NetworkView, When::ActivitiesWindow),
        tool("Relationship Lines", Cmd::RelationshipLines, When::Open),
        tool("Chart View", Cmd::HierarchyChart, When::ChartWindow),
        // The standard Top Layout toolbar also has the two usage spreadsheets (not shown by default).
        tool("Activity Usage Spreadsheet", Cmd::ShowTop(TopPane::ActivityUsage), When::ActivitiesWindow).hidden(),
        tool("Resource Usage Spreadsheet", Cmd::ShowTop(TopPane::ResourceUsage), When::ResourcesWindow).hidden(),
        tool("Arrange Children", Cmd::ChartArrange(2), When::ChartShown),
        tool("Align Children", Cmd::ChartAlign(3), When::ChartShown),
        tool("Chart Box Template", Cmd::ChartTemplate(255), When::ChartShown),
    ] },
    Bar { name: "Bottom Layout", dock: Dock::Top(1), tools: &[
        tool("▣ Details", Cmd::ToggleDetails, When::OpenOrProjects),
        // The standard behaviour greys these outside the Activities window.
        tool("Activity Usage Spreadsheet", Cmd::ShowBottom(BottomPane::ActivityUsage), When::ActivitiesWindow),
        tool("Activity Usage Profile", Cmd::UsageProfile(true), When::ActivitiesWindow),
        tool("Resource Usage Spreadsheet", Cmd::UsageSpreadsheet, When::ActivitiesWindow),
        tool("Resource Usage Profile", Cmd::UsageProfile(false), When::ActivitiesWindow),
        tool("Trace Logic", Cmd::ShowTraceLogic, When::ActivitiesWindow),
    ] },
    Bar { name: "Layout", dock: Dock::Top(1), tools: &[
        tool("Open...", Cmd::Layouts, When::Open).hidden(),
        tool("Bars", Cmd::BarsDialog, When::ChartLayout),
        // The standard Columns, Filter By and Group and Sort by buttons drop the View menu's lists.
        tool("Columns", Cmd::Layouts, When::Always).drop_down(VIEW_COLUMNS),
        tool("Time Scale", Cmd::TimeScaleDialog, When::ChartLayout),
        tool("Filter By", Cmd::Filters, When::Always).drop_down(VIEW_FILTER_BY),
        tool("Group and Sort by", Cmd::Layouts, When::Always).drop_down(VIEW_GROUP_SORT),
        tool("Line Numbers", Cmd::LineNumbers, When::Open),
    ] },
    Bar { name: "Print", dock: Dock::Top(1), tools: &[
        tool("Print", Cmd::Print, When::Open).key("Ctrl+P"),
        tool("Print Preview", Cmd::PrintPreview, When::Open),
    ] },
    Bar {
        name: "Tools",
        dock: Dock::Top(1),
        tools: &[
            tool("Visualizer", Cmd::VisualizerView, When::Always),
            tool("▦ Schedule ...", Cmd::Schedule, When::Open).accent().key("F9"),
            tool("Level Resources...", Cmd::LevelResources, When::Open).key("Shift+F9"),
            tool("Progress Spotlight", Cmd::ProgressSpotlight, When::Open),
            tool("Progress Line", Cmd::ProgressLine, When::Open),
            tool("Update Progress", Cmd::UpdateProgress, When::Open),
            tool("Disable Auto-Reorganization", Cmd::AutoReorganize, When::Always).key("Shift+F12"),
            tool("Global Change...", Cmd::GlobalChange, When::Open).hidden(),
        ],
    },
    Bar { name: "Display", dock: Dock::Top(1), tools: &[
        tool("Zoom In", Cmd::ZoomIn, When::ChartLayout),
        tool("Zoom Out", Cmd::ZoomOut, When::ChartLayout),
        tool("Zoom To Best Fit", Cmd::ZoomFit, When::Open),
        tool("New Horizontal Tab Group", Cmd::TabGroupHorizontal, When::TabSplit),
        tool("Merge All Tab Groups", Cmd::TabGroupMerge, When::TabGroups),
        tool("New Vertical Tab Group", Cmd::TabGroupVertical, When::TabSplit),
        tool("Hint Help", Cmd::ToggleHints, When::Always).key("Alt+F1"),
        tool("Local Help", Cmd::HelpContents, When::Always).key("Ctrl+F1"),
        tool("Online Help", Cmd::OnlineHelp, When::Always).key("Ctrl+Alt+F1"),
    ] },
    Bar { name: "Action", dock: Dock::Top(2), tools: &[
        tool("Import...", Cmd::Import, When::Always),
        tool("Export...", Cmd::Export, When::OpenOrProjects),
    ] },
    Bar {
        name: "Administrator",
        dock: Dock::Top(3),
        tools: &[tool("▧ Admin Categories...", Cmd::AdminCategories, When::Always)],
    },
    Bar {
        name: "Dictionaries",
        dock: Dock::Top(4),
        tools: &[
            tool("# Activity Codes...", Cmd::ActivityCodes, When::Always),
            tool("▭ User Defined Fields...", Cmd::UserDefinedFields, When::Always),
            tool("▤ Calendars...", Cmd::Calendars, When::Always),
            tool("$ Cost Accounts...", Cmd::CostAccounts, When::Always),
        ],
    },
    // The quick-find field: Activities quick find, a row filter elsewhere.
    Bar {
        name: "Find",
        dock: Dock::Top(5),
        tools: &[
            tool("Find", Cmd::Find, When::Always).key("Ctrl+F"),
            tool("Find Next", Cmd::FindNext, When::FindMatches),
        ],
    },
    Bar { name: "Activity Critical Path", dock: Dock::Top(6), tools: &[
        tool("Show Backward Activity Critical Paths", Cmd::CriticalPaths(0), When::ActivitySelection),
        tool("Show Resource Critical Paths", Cmd::CriticalPaths(1), When::ActivitySelection),
        tool("Show Forward Activity Critical Paths", Cmd::CriticalPaths(2), When::ActivitySelection),
        tool("Show Activity Critical Paths", Cmd::CriticalPaths(3), When::ActivitySelection),
        tool("Show Fewer Paths", Cmd::FewerPaths, When::Open),
        tool("Show More Paths", Cmd::MorePaths, When::Open),
        tool("Select Paths to Show", Cmd::SelectPaths, When::Open),
        tool("Enable Group and Sort", Cmd::CriticalGroupSort, When::Open),
    ] },
    Bar { name: "Check Schedule", dock: Dock::Top(7), tools: &[
        tool("Check Schedule Thresholds", Cmd::ScheduleViewThresholds, When::Open),
        tool("Relationship Type", Cmd::ScheduleView(0), When::Open),
        tool("Logic", Cmd::ScheduleView(1), When::Open),
        tool("Negative Lags", Cmd::ScheduleView(2), When::Open),
        tool("Positive Lags", Cmd::ScheduleView(3), When::Open),
        tool("Long Lags", Cmd::ScheduleView(4), When::Open),
        tool("Hard Constraints", Cmd::ScheduleView(5), When::Open),
        tool("Soft Constraints", Cmd::ScheduleView(6), When::Open),
        tool("Large Float", Cmd::ScheduleView(7), When::Open),
        tool("Negative Float", Cmd::ScheduleView(8), When::Open),
        tool("Large Durations", Cmd::ScheduleView(9), When::Open),
        tool("Invalid Progress Date Before Data Date", Cmd::ScheduleView(10), When::Open),
        tool("Invalid Progress Date After Data Date", Cmd::ScheduleView(11), When::Open),
        tool("No Resources And No Cost", Cmd::ScheduleView(12), When::Open),
        tool("Late Activities", Cmd::ScheduleView(13), When::Open),
        tool("Activities Missing in Assigned Baseline", Cmd::ScheduleView(14), When::Open),
        tool("Dangling Start", Cmd::ScheduleView(16), When::Open),
        tool("Dangling Finish", Cmd::ScheduleView(17), When::Open),
    ] },
    Bar {
        name: "Standard",
        dock: Dock::Top(8),
        tools: &[
            tool("+ New...", Cmd::New, When::Always).key("Ctrl+N"),
            tool("▱ Open...", Cmd::Open, When::Always).key("Ctrl+O"),
            tool("× Close All", Cmd::CloseAll, When::Open).key("Ctrl+W"),
            tool("▣ Commit Changes", Cmd::Commit, When::Open).key("F10").hidden(),
            tool("◐ Refresh Data", Cmd::Refresh, When::Always).key("F5").hidden(),
        ],
    },
];

/// The two window tabs above the table (not drawn in Resources).
pub const WINDOW_TABS: &[(&str, Pane)] = &[("Projects", Pane::Projects), ("Activities", Pane::Activities)];

/// The content shown by a detail tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    General, Defaults, Dates, Status, Codes, Resources, Expenses, Notebook, Steps, Feedback, Summary, Relationships, Documents,
    /// The Projects window's own detail tabs the standard behaviour has: Budget Log, Spending Plan, Budget Summary, Funding,
    /// Settings and Calculations. Project Notebook, Codes and Resources reuse the shared names above.
    BudgetLog, SpendingPlan, BudgetSummary, Funding, Settings, Calculations,
    /// Activity Details > Risks: the risks assigned to the activity.
    Risks,
    UserDefinedFields, ResourceDetails, UnitsAndPrices,
    /// Shared server only: the Activity Discussion and the activity owner (hidden in a standalone workspace).
    Discussion,
    /// Shared server only: who changed the activity, and what (history_ui.rs).
    Changes,
    /// N32: a resource's notes (RSRC.rsrc_notes), read from the retained source when the tab asks.
    ResourceNotes,
    /// The WBS details' Earned Value tab.
    EarnedValue,
    /// The Resources window's Roles tab (the 25.12 release; screenblk3): the resource's roles, proficiency and primary role.
    ResourceRoles,
    /// The WBS window's WBS Milestones tab: the element's weighted milestones.
    WbsMilestones,
}

#[derive(Clone, Copy, Debug)]
pub struct Tab {
    pub caption: &'static str,
    pub body: Body,
}

const fn tab(caption: &'static str, body: Body) -> Tab {
    Tab { caption, body }
}

/// The 25.12 release's Projects Details tabs in the standard order, then SAM's Documents.
pub const PROJECT_TABS: &[Tab] = &[
    tab("General", Body::General), tab("Notebook", Body::Notebook), tab("Budget Log", Body::BudgetLog),
    tab("Spending Plan", Body::SpendingPlan), tab("Budget Summary", Body::BudgetSummary), tab("Dates", Body::Dates),
    tab("Funding", Body::Funding), tab("Codes", Body::Codes), tab("Defaults", Body::Defaults),
    tab("Resources", Body::Resources), tab("Settings", Body::Settings), tab("Calculations", Body::Calculations),
    // The 25.12 release's Projects window has no WPs & Docs tab; the project's list is Project > Work Products
    // and Documents.
];
pub const ACTIVITY_TABS: &[Tab] = &[
    // The standard order and captions (the project-open capture); the two SAM-only tabs follow them.
    tab("General", Body::General),
    tab("Status", Body::Status),
    tab("Resources", Body::Resources),
    tab("Codes", Body::Codes),
    tab("Relationships", Body::Relationships),
    tab("Notebook", Body::Notebook),
    tab("Steps", Body::Steps),
    tab("Feedback", Body::Feedback),
    tab("WPs & Docs", Body::Documents),
    tab("Risks", Body::Risks),
    tab("Expenses", Body::Expenses),
    tab("Summary", Body::Summary),
    tab("User Defined Fields", Body::UserDefinedFields),
    tab("Discussion", Body::Discussion),
    tab("Changes", Body::Changes),
];
pub const WBS_TABS: &[Tab] = &[
    tab("General", Body::General),
    tab("Notebook", Body::Notebook),
    tab("Budget Log", Body::BudgetLog),
    tab("Spending Plan", Body::SpendingPlan),
    tab("Budget Summary", Body::BudgetSummary),
    tab("WBS Milestones", Body::WbsMilestones),
    tab("WPs & Docs", Body::Documents),
    tab("Earned Value", Body::EarnedValue),
];
/// Roles, Notes, User Defined Fields; screenblk2 and screenblk3).
pub const RESOURCE_TABS: &[Tab] = &[
    tab("General", Body::General),
    tab("Codes", Body::Codes),
    tab("Details", Body::ResourceDetails),
    tab("Units & Prices", Body::UnitsAndPrices),
    tab("Roles", Body::ResourceRoles),
    tab("Notes", Body::ResourceNotes),
    tab("User Defined Fields", Body::UserDefinedFields),
];

/// The tabs the details panel draws for a view.
pub fn detail_tabs(pane: Pane) -> &'static [Tab] {
    match pane {
        Pane::Projects => PROJECT_TABS,
        Pane::Activities => ACTIVITY_TABS,
        Pane::Wbs => WBS_TABS,
        Pane::Resources => RESOURCE_TABS,
    }
}

pub fn detail_index(pane: Pane, body: Body) -> usize {
    detail_tabs(pane).iter().position(|tab| tab.body == body).unwrap_or(0)
}

/// The printed list. Only examples/dump_menus.rs and the File menu test read it.
#[cfg_attr(not(test), allow(dead_code))]
pub mod dump {
    use super::*;

    /// The text a menu item shows: caption, then its key (egui's accessible label).
    pub fn label(caption: &str, shortcut: Option<&str>) -> String {
        match shortcut {
            Some(key) => format!("{caption} {key}"),
            None => caption.to_string(),
        }
    }

    /// One printed item.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Row {
        pub kind: &'static str,
        pub place: String,
        pub caption: String,
        /// The text drawn, as egui reports it.
        pub label: String,
        /// 1-based position in its place, separators not counted.
        pub order: usize,
        pub shortcut: Option<String>,
        pub submenu: bool,
        /// Runs a real action (false: a disabled stub or a placeholder).
        pub wired: bool,
        pub begins_group: bool,
        pub hover: Option<String>,
        /// What it does, for checking that no command is lost.
        pub action: Option<String>,
        /// Toolbars: where docks the bar (Left, Right, Top(row)).
        pub dock: Option<String>,
        /// The command and the rule that enables it (items and buttons that run a command), so the screen dump can
        /// read the real enabled state in each context instead of guessing it from whether a run was refused.
        pub cmd: Option<Cmd>,
        pub when: Option<When>,
    }

    /// A row whose caption is the whole label.
    fn row(kind: &'static str, place: &str, label: &str, order: usize) -> Row {
        Row {
            kind,
            place: place.to_string(),
            caption: label.to_string(),
            label: label.to_string(),
            order,
            shortcut: None,
            submenu: false,
            wired: true,
            begins_group: false,
            hover: None,
            action: None,
            dock: None,
            cmd: None,
            when: None,
        }
    }

    fn menu_rows(out: &mut Vec<Row>, place: &str, entries: &[Entry]) {
        entries_rows(out, place, entries, "menu");
    }
    fn entries_rows(out: &mut Vec<Row>, place: &str, entries: &[Entry], kind: &'static str) {
        let mut order = 0;
        let mut group = false;
        for entry in entries {
            if let Entry::Item { cmd, .. } = *entry {
                if !shown(cmd) { continue; }
            }
            order += 1;
            let mut r = match *entry {
                Entry::Separator => {
                    order -= 1;
                    group = true;
                    continue;
                }
                Entry::Item { caption, shortcut, cmd, when } => Row {
                    caption: caption.to_string(),
                    shortcut: shortcut.map(str::to_string),
                    action: Some(format!("{cmd:?}")),
                    cmd: Some(cmd),
                    when: Some(when),
..row(kind, place, &label(caption, shortcut), order)
                },
                Entry::Menu(caption, _) => Row { submenu: true, ..row(kind, place, caption, order) },
            };
            r.begins_group = std::mem::take(&mut group);
            out.push(r);
            if let Entry::Menu(caption, sub) = *entry {
                entries_rows(out, &format!("{place} > {caption}"), sub, kind);
            }
        }
    }

    /// The toolbar buttons, bar by bar in [`BARS`] order: the shown ones, or the
    /// ones the standard behaviour hides by default (not drawn). Each shown bar ends with its More
    /// Buttons chevron (U2), which lists the bar's hidden buttons.
    pub fn toolbar_rows(shown: bool) -> Vec<Row> {
        let mut out = Vec::new();
        for bar in BARS {
            let place = format!("Toolbar > {}", bar.name);
            let mut order = 0;
            for t in bar.tools.iter().filter(|t| t.shown == shown && super::shown(t.cmd)) {
                order += 1;
                out.push(Row {
                    caption: t.caption().to_string(),
                    shortcut: t.shortcut.map(str::to_string),
                    submenu: t.menu.is_some(),
                    hover: Some(t.caption().to_string()),
                    dock: Some(format!("{:?}", bar.dock)),
                    action: Some(format!("{:?}", t.cmd)),
                    cmd: Some(t.cmd),
                    when: Some(t.when),
..row("toolbar", &place, t.label, order)
                });
            }
            // r19: a bar draws its chevron only when it hides buttons (be0dca959 r14 mainwin; more_buttons), so the printed list does too.
            if shown && !bar.tools.iter().all(|t| t.shown) {
                out.push(Row {
                    hover: Some(MORE_BUTTONS.to_string()),
                    dock: Some(format!("{:?}", bar.dock)),
..row("toolbar", &place, MORE_BUTTONS, order + 1)
                });
            }
        }
        out
    }

    /// Every item the window draws, in drawing order.
    pub fn rows() -> Vec<Row> {
        let mut out = Vec::new();
        for (i, (caption, _)) in MAIN_MENU.iter().enumerate() {
            out.push(Row { submenu: true, ..row("menu", "Main menu", caption, i + 1) });
        }
        out.push(Row { submenu: true, hover: Some(MORE_BUTTONS.to_string()), ..row("menu", "Main menu", MORE_BUTTONS, MAIN_MENU.len() + 1) });
        for (caption, entries) in MAIN_MENU {
            menu_rows(&mut out, &format!("Main menu > {caption}"), entries);
        }
        // The standard Main Menu toolbar (the menu bar) ends with its More Buttons chevron; the window draws it in
        // the menu bar, not with the docked bars, so toolbar_rows leaves it out.
        out.push(Row { hover: Some(MORE_BUTTONS.to_string()), dock: Some("Top".to_string()), ..row("toolbar", "Toolbar > Main Menu", MORE_BUTTONS, 1) });
        out.extend(toolbar_rows(true));
        for (place, entries) in CONTEXT_MENUS { entries_rows(&mut out, place, entries, "right_click"); }
        for (i, (label, pane)) in WINDOW_TABS.iter().enumerate() {
            out.push(Row {
                action: Some(format!("{:?}", Cmd::Go(*pane, false))),
..row("window_tab", "Window tabs", label, i + 1)
            });
        }
        for (name, pane) in [
            ("Projects", Pane::Projects),
            ("Activities", Pane::Activities),
            ("WBS", Pane::Wbs),
            ("Resources", Pane::Resources),
        ] {
            for (i, t) in detail_tabs(pane).iter().enumerate() {
                out.push(Row {
                    wired: true,
                    action: Some(format!("{name} tab: {}", t.caption)),
..row("detail_tab", &format!("{name} > details"), t.caption, i + 1)
                });
            }
        }
        out
    }
}
