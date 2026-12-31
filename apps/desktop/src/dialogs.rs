use crate::lang::{told, tr, trs, word};
use crate::grid_role::CellWidth;
use crate::theme::HintResponse;
use crate::{
    app::{Action, App},
    theme::*,
};
use eframe::egui;
use sam_commands::Command;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FileAction {
    Import,
    /// B31 follow-up: project, resource and role codes from an XER into the open project (reviewed).
    ImportCodesXer,
    ImportCodesXml,
    /// B13 follow-up: thresholds (PROJTHRS) from an XER into the open project (reviewed).
    ImportThresholdsXer,
    /// STRUCTURE-004: the XER's OBS elements into the workspace OBS.
    ImportObsXer,
    /// STRUCTURE-004: an XML's OBS elements into the workspace OBS.
    ImportObsXml,
    /// File > Import > Resource Only / Role Only (XER): a reviewed plan of new, changed and unchanged rows.
    ImportResourcesXer,
    ImportRolesXer,
    ExportSam,
    ExportCsv,
    ExportXer,
    ExportGroupXer,
    ExportXerNames,
    ExportXerSourceEdits,
    ExportSource,
    ExportXml,
    /// File > Export > Resource Only / Role Only (XER): the dictionary tables, no project rows.
    ExportResourcesXer,
    ExportRolesXer,
    Backup,
    OpenWorkspace,
    NewWorkspace,
}
impl FileAction {
    /// Which picker the path box opens: a file to read, or a new file to write.
    pub(crate) fn picker(self) -> crate::file_picker::Kind {
        match self {
            Self::Import | Self::ImportCodesXer | Self::ImportCodesXml | Self::ImportThresholdsXer | Self::ImportObsXer | Self::ImportObsXml | Self::ImportResourcesXer | Self::ImportRolesXer | Self::OpenWorkspace => crate::file_picker::Kind::Open,
            _ => crate::file_picker::Kind::Save,
        }
    }
    pub(crate) fn check_issue_draft(self, unfinished: bool) -> Result<(), String> {
        if unfinished && matches!(self, Self::ExportSam | Self::ExportCsv | Self::ExportXer | Self::ExportGroupXer | Self::ExportXerNames | Self::ExportXerSourceEdits | Self::ExportSource | Self::ExportXml | Self::ExportResourcesXer | Self::ExportRolesXer) {
            Err("Save or discard the issue you are editing before exporting.".into())
        } else {
            Ok(())
        }
    }
}
#[derive(Debug)]
pub enum Dialog {
    Eps(crate::eps_ui::Draft),
    SharedEps(crate::eps_ui::Shared),
    CompanyCodes(crate::company_codes_ui::Shared),
    /// Enterprise > Calendars with no project open (global_calendars_window.rs).
    GlobalCalendars(Box<crate::global_calendars_window::Draft>),
    Accounts(crate::admin_ui::Accounts),
    AdminPreferences(crate::admin_preferences_ui::AdminPreferences),
    UserPreferences(crate::preferences_ui::UserPreferences),
    MailSettings(crate::mail_ui::MailSettings),
    Currencies(crate::currency_ui::Currencies),
    AdminCategories(crate::categories_ui::AdminCategories),
    FundingDictionary(crate::funding_dictionary_ui::FundingDictionary),
    CompanyCalendars(Box<crate::company_calendars_ui::CompanyCalendars>),
    /// ADMIN-DB (B32).
    #[cfg(not(target_arch = "wasm32"))]
    WorkspaceAdmin(Box<crate::workspace_admin_ui::WorkspaceAdmin>),
    #[cfg(target_arch = "wasm32")]
    WorkspaceAdmin(crate::browser_absent::Absent),
    ScheduleComparison(Box<crate::schedule_comparison_ui::ScheduleComparison>),
    CircularRelationships(Box<crate::circular_ui::CircularRelationships>),
    DrivingPath(Box<crate::driving_path_ui::DrivingPath>),
    /// Window Analysis (0.3, window_analysis_ui.rs): the analyst's note for one window.
    WindowAnalysisNote(Box<crate::window_analysis_ui::WaNote>),
    WindowAnalyses(Box<crate::window_analysis_windows::WaList>),
    WindowAnalysisWizard(Box<crate::window_analysis_windows::WaWizard>),
    WindowAnalysisExport(Box<crate::window_analysis_windows::WaExport>),
    AiAgent(Box<crate::ai_agent_ui::AiAgent>),
    /// 0.4 (design\0.4): Schedule Health and its two small windows.
    ScheduleHealth(Box<crate::schedule_health_ui::ScheduleHealth>),
    HealthMark(Box<crate::schedule_health_ui::HealthMark>),
    HealthExport(Box<crate::schedule_health_ui::HealthExport>),
    /// Schedule Reports and the printed pages' preview.
    ScheduleReports(Box<crate::schedule_reports_ui::ScheduleReports>),
    ReportPreview(Box<crate::schedule_reports_ui::ReportPreview>),
    /// The Submission Pack and the built pack.
    SubmissionPack(Box<crate::submission_pack_ui::SubmissionPack>),
    PackBuilt(Box<crate::submission_pack_ui::PackBuilt>),
    /// Time Impact Analysis: the wizard and the result.
    TimeImpact(Box<crate::time_impact_ui::TiaWizard>),
    TimeImpactResult(Box<crate::time_impact_ui::TiaResult>),
    /// The progress sheet: export and import.
    ProgressExport(Box<crate::progress_sheet_ui::ProgressExport>),
    ProgressImport(Box<crate::progress_sheet_ui::ProgressImport>),
    PasteRows(Box<crate::paste_rows_ui::PasteRows>),
    Portfolios(Box<crate::portfolios_ui::Portfolios>),
    Obs(Box<crate::obs_ui::Obs>),
    GlobalSecurity(Box<crate::global_security_ui::GlobalSecurity>),
    ExchangeTemplates(Box<crate::exchange_templates_ui::State>),
    Jobs(Box<crate::jobs_ui::Jobs>),
    #[cfg(not(target_arch = "wasm32"))]
    ProjectAccess(crate::checkout_ui::Access),
    #[cfg(target_arch = "wasm32")]
    ProjectAccess(crate::browser_absent::Absent),
    #[cfg(not(target_arch = "wasm32"))]
    DatabaseConnectionSettings(crate::connection_settings_ui::ConnectionSettings),
    #[cfg(target_arch = "wasm32")]
    DatabaseConnectionSettings(crate::browser_absent::Absent),
    #[cfg(not(target_arch = "wasm32"))]
    OpenCompatDatabase(Box<crate::compat_database_ui::OpenCompatDatabase>),
    #[cfg(target_arch = "wasm32")]
    OpenCompatDatabase(crate::browser_absent::Absent),
    #[cfg(not(target_arch = "wasm32"))]
    BringDatabase(Box<crate::compat_database_ui::BringDatabase>),
    #[cfg(target_arch = "wasm32")]
    BringDatabase(crate::browser_absent::Absent),
    #[cfg(not(target_arch = "wasm32"))]
    EppmConnections(Box<crate::eppm_ui::EppmConnections>),
    #[cfg(target_arch = "wasm32")]
    EppmConnections(crate::browser_absent::Absent),
    #[cfg(not(target_arch = "wasm32"))]
    StatusUpdates(Box<crate::status_review_ui::StatusUpdates>),
    #[cfg(target_arch = "wasm32")]
    StatusUpdates(crate::browser_absent::Absent),
    Timesheets(Box<crate::timesheets_ui::Timesheets>),
    #[cfg(not(target_arch = "wasm32"))]
    ProjectCopyDelete(crate::project_copy_ui::CopyDelete),
    #[cfg(target_arch = "wasm32")]
    ProjectCopyDelete(crate::browser_absent::Absent),
    #[cfg(not(target_arch = "wasm32"))]
    UndoImport(crate::undo_import_ui::UndoImport),
    #[cfg(target_arch = "wasm32")]
    UndoImport(crate::browser_absent::Absent),
    #[cfg(not(target_arch = "wasm32"))]
    SendProject(crate::send_project_ui::SendProject),
    #[cfg(target_arch = "wasm32")]
    SendProject(crate::browser_absent::Absent),
    /// File > Import / Export pages for IPMDAR, SDEF, UN/CEFACT and XLSX (X-a reference case).
    Formats(Box<crate::exchange_formats_ui::Page>),
    /// File > Import and File > Export as the standard wizard.
    FileWizard(Box<crate::file_wizard::Wizard>),
    /// What a.schd holds, before its project is added (schd_ui.rs).
    OpenSchd(Box<crate::schd_ui::OpenFile>),
    /// File > Select Project Portfolio, and File > Open's "...".
    SelectPortfolio(Box<crate::portfolio_select_ui::SelectPortfolio>),
    #[cfg(not(target_arch = "wasm32"))]
    WorkOffline(crate::offline_ui::WorkOffline),
    #[cfg(target_arch = "wasm32")]
    WorkOffline(crate::browser_absent::Absent),
    /// Merge with Latest Revision.
    RecordMerge(Box<crate::record_merge_ui::RecordMerge>),
    /// LDAP sign-in settings (administrators) and the directory sign-in.
    LdapSettings(Box<crate::ldap_ui::LdapSettings>),
    LdapSignIn(Box<crate::ldap_ui::LdapSignIn>),
    /// edits Auto-numbering Defaults in the Projects window's Defaults tab itself; the dialog stays for the
    /// Enter / Escape walk (uifit3_headless).
    #[allow(dead_code)]
    ActivityNumbering { prefix: String, base: String, step: String },
    ProjectMustFinishBy { date: String },
    /// A Start or Finish typed on an unstarted activity: The standard Confirmation offering a constraint (date_constraint.rs).
    DateConstraint(crate::date_constraint::Prompt),
    ExternalRelationships { report: Box<sam_commands::external_report::ExternalReport> },
    /// Project Details: status, priority, fiscal start and the defaults a new activity or expense takes.
    ProjectFields { draft: Box<crate::project_fields_ui::Draft> },
    /// Tools > Apply Actuals: the shared New Data Date, the open project's plan (date it was computed for, and the plan
    /// or why not) and the standard choices (apply_actuals_ui.rs).
    ApplyActuals { date: String, shown: Option<(String, Result<sam_commands::apply_actuals::Plan, String>)>, draft: Box<crate::apply_actuals_ui::Draft> },
    /// Tools > Update Progress: New Data Date, scope (selected activities or all) and the plan shown for them.
    UpdateProgress { date: String, selected_only: bool, ids: Vec<String>, shown: Option<(String, bool, Result<sam_commands::apply_actuals::Plan, String>)> },
    CollapseTo { level: usize },
    /// View > Bars, View > Time Scale and View > Table Font and Row: The standard three layout windows.
    ViewBars { draft: Box<crate::view_dialogs::ViewDraft> },
    ViewTimeScale { draft: Box<crate::view_dialogs::ViewDraft> },
    ViewTableFont { draft: Box<crate::view_dialogs::ViewDraft> },
    /// View > Columns > Customize...: The standard Columns window.
    Columns { draft: Box<crate::columns_window::Draft> },
    /// View > Filters...: The standard Filters window.
    Filters { draft: Box<crate::filters_window::Draft> },
    /// The standard Filter window (New... / Modify... in the Filters window), a dialog of its own; it carries the
    /// Filters window's draft with the filter being edited and gives it back on OK or Cancel.
    FilterEdit { draft: Box<crate::filters_window::Draft> },
    /// Customize Project/Activity Details (U2): which of the window's details tabs show, in menus.rs order.
    CustomizeDetails { pane: crate::menus::Pane, shown: Vec<bool> },
    /// Tools > Reports...: the Report Wizard (INTERFACE-020).
    ReportWizard { draft: Box<crate::report_wizard::Draft> },
    ReportBatches { draft: Box<crate::report_batch_ui::Draft> },
    Website { draft: Box<crate::website_ui::Draft> },
    /// Edit > Add with "Use New Activity Wizard" on (ACTIVITIES-017).
    NewActivityWizard { draft: Box<sam_commands::new_activity_wizard::Draft> },
    CopyActivityOptions { draft: Box<crate::activity_clipboard::CopyDraft> },
    RenumberActivities { draft: Box<crate::activity_clipboard::RenumberDraft> },
    DuplicateActivityIds { draft: Box<crate::activity_clipboard::DuplicateDraft> },
    CheckSchedule { draft: Box<crate::check_schedule::Draft> },
    CheckScheduleReport { path: String, text: String },
    ProjectChecker(Box<crate::project_checker::Draft>),
    ActivityFields { manager: Box<crate::activity_udf_ui::Manager> },
    ActivityField { draft: Box<crate::activity_udf_ui::Draft> },
    ActivityCodeAssignment { draft: Box<crate::activity_code_assignments_ui::Draft> },
    ActivityCodes { manager: Box<crate::activity_codes_ui::Manager> },
    AssignmentCodes { manager: Box<crate::assignment_codes_ui::Manager> },
    EnterpriseCodes { manager: Box<crate::enterprise_codes_ui::Manager> },
    GlobalNames { draft: Box<crate::global_names::Draft> },
    GlobalChangeFile { draft: Box<crate::pcf_ui::Draft> },
    #[cfg(not(target_arch = "wasm32"))]
    Reflections(Box<crate::reflection_ui::Reflections>),
    #[cfg(target_arch = "wasm32")]
    Reflections(crate::browser_absent::Absent),
    GlobalChangeRules(Box<crate::global_change_ui::GlobalChangeRules>),
    PlannerLayouts(Box<crate::planner_profiles::Panel>),
    PlannerPrint {
        view: sam_domain::planner_profiles::View,
        layout: Box<sam_domain::planner_profiles::Layout>,
    },
    FindReplace { draft: Box<crate::find_replace::Draft> },
    SpellCheck { draft: Box<crate::spell_check::Draft> },
    /// Edit > Find: The standard Find dialog.
    Find { draft: Box<crate::find_dialog::Draft> },
    /// Enterprise > Activity Step Templates: The standard templates-over-steps dialog.
    StepTemplates { state: Box<crate::step_templates_dialog::State> },
    Review { preview: Option<Box<sam_commands::ReviewPreview>>, done: String, parent: Option<Box<Dialog>>, follow: Option<crate::review::Follow>, shared: bool },
    PlannedValue {
        report: Box<Result<sam_domain::planned_value::WbsPlannedValueReport, String>>,
        view: crate::planned_value::View,
        path: String,
    },
    CostAccounts {
        manager: Box<crate::cost_accounts::Manager>,
    },
    Roles {
        manager: Box<crate::roles::Manager>,
    },
    ExpenseCategories {
        manager: Box<crate::expense_categories::Manager>,
    },
    Finance {
        manager: Box<crate::finance_ui::Manager>,
    },
    Summarize {
        draft: Box<crate::summaries_ui::Draft>,
    },
    /// Tools > Summarize > All Projects (screens2).
    SummarizeAll {
        draft: Box<crate::summaries_ui::AllDraft>,
    },
    TopDown {
        draft: Box<crate::top_down_ui::Draft>,
    },
    Tracking {
        draft: Box<crate::tracking_ui::Draft>,
    },
    Expense {
        draft: Box<crate::expenses::Draft>,
    },
    RemoveExpense {
        id: String,
        name: String,
    },
    ExpenseReport {
        report: Box<Result<sam_domain::expenses::ExpenseReport, String>>,
        path: String,
    },
    Performance {
        draft: Box<crate::performance::Draft>,
    },
    EarnedCost {
        report: Box<Result<sam_domain::earned_value::EarnedValueReport, String>>,
        schedule: Box<Result<sam_domain::schedule_indicators::ScheduleIndicatorReport, String>>,
        wbs_schedule: Box<Result<sam_commands::WbsIndicatorReport, String>>,
        wbs_view: bool,
        wbs_subtree: bool,
        wbs_path: String,
        schedule_view: bool,
        schedule_path: String,
        path: String,
    },
    Layouts {
        draft: Box<crate::layouts::Draft>,
    },
    ActivityReport {
        path: String,
    },
    Print {
        setup: Box<crate::print::PageSetup>,
        path: String,
    },
    /// File > Page Setup (printlane batch 3): The standard tabs Page, Margins, Header, Footer and Options.
    PageSetup {
        draft: Box<crate::print_dialogs::PageSetupDraft>,
    },
    /// File > Print Preview (printlane batch 3): the pages the PDF prints.
    PrintPreview {
        state: Box<crate::print_dialogs::PreviewState>,
    },
    Baselines {
        draft: Box<crate::baselines::Draft>,
    },
    AssignBaselines {
        summaries: Vec<sam_commands::BaselineSummary>,
        /// The four slots as the window shows them: the chosen snapshot's ID, or empty for <Current Project> /
        /// <None>.
        slots: std::collections::BTreeMap<sam_domain::baselines::BaselineSlot, String>,
        /// The slot whose Select Baseline window is open, with the baseline chosen in it so far.
        picking: Option<(sam_domain::baselines::BaselineSlot, String)>,
    },
    BaselineComparison {
        report: Box<Result<sam_commands::BaselineComparison, String>>,
        slot: sam_domain::baselines::BaselineSlot,
        path: String,
        /// The report's own selection, measures and print path (BASELINE-3).
        view: Box<crate::baselines::ComparisonView>,
    },
    Leveling {
        draft: Box<crate::leveling::Draft>,
    },
    PrimaryResource {
        draft: Box<crate::primary_resource_ui::Draft>,
    },
    ResourceCapacity {
        resource_id: String,
        enabled: bool,
        value: String,
    },
    Material {
        draft: Box<crate::material_ui::Draft>,
    },
    ResourceShifts {
        draft: Box<crate::resource_shifts_ui::Draft>,
    },
    ResourceUsage {
        report: Box<sam_domain::resource_usage::ResourceUsageReport>,
        selected: String,
    },
    UsageGrid {
        state: Box<crate::usage_grid::State>,
    },
    UsageProfile {
        state: Box<crate::usage_profile::State>,
    },
    CurveDictionary {
        manager: Box<crate::curve_dictionary::Manager>,
    },
    Costs {
        draft: Box<crate::costs::Draft>,
    },
    DatedPrices {
        draft: Box<crate::dated_costs::Draft>,
    },
    AssignmentDistribution {
        draft: Box<crate::assignment_distribution::Draft>,
    },
    AssignmentPricing {
        draft: Box<crate::assignment_pricing::Draft>,
    },
    AssignmentFixedRate {
        activity_id: String,
        resource_id: String,
        enabled: bool,
        rate: String,
        drives: bool,
    },
    SavedResourcePreview {
        report: Box<sam_domain::resource_preview::ResourcePreviewReport>,
    },
    Resource {
        draft: Box<crate::resources::Draft>,
    },
    Assignment {
        draft: Box<crate::assignments::Draft>,
    },
    RemoveAssignment {
        activity_id: String,
        resource_id: String,
    },
    /// Tools > Recalculate Assignment Costs (SCHEDULE-007): `synchronize` is the dialog's one option.
    RecalculateAssignmentCosts {
        synchronize: bool,
    },
    DeleteResource {
        id: String,
    },
    Progress {
        draft: Box<crate::progress_dialog::Draft>,
    },
    NewProject {
        wizard: Box<crate::new_project_ui::Wizard>,
    },
    ReviewNewProject(Box<sam_commands::project_creation::Preview>),
    Project {
        name: String,
        start: String,
        date: String,
    },
    OpenProject,
    /// Open Project on a computer connected to Sam&Sain Cloud (cloud_places_ui.rs).
    #[cfg(not(target_arch = "wasm32"))]
    OpenPlaces(Box<crate::cloud_places_ui::CloudPlaces>),
    /// UI-01 Welcome window at startup (crate::welcome_ui).
    Welcome,
    OpenTogether {
        ids: std::collections::BTreeSet<String>,
    },
    OpenShared { origin: String, id: String, together: bool, picker: crate::shared_catalog::Picker },
    /// Sign In to a SAM server (sign_in_ui.rs, 4 Dec 2026).
    SignIn(Box<crate::sign_in_ui::SignIn>),
    /// Change my own SAM server password (password_ui.rs, 4 Dec 2026).
    ChangePassword(Box<crate::password_ui::ChangePassword>),
    /// Who can open the project, and its link (share_ui.rs).
    Share(Box<crate::share_ui::Share>),
    Exercises(Box<crate::exercises_ui::Window>),
    ProgressLinks(Box<crate::progress_links_ui::Window>),
    /// Who changed what in the open shared project, and bringing a version back (history_ui.rs).
    ProjectHistory(Box<crate::history_ui::History>),
    SharedDuration { id: String, hours: crate::compat_fields::DurationEdit },
    SharedSchedule { date: String, settings: Box<sam_domain::schedule::ScheduleSettings> },
    SharedOptions {
        advanced: bool,
        date: String,
        settings: Box<sam_domain::schedule::ScheduleSettings>,
        original: Box<sam_domain::schedule::ScheduleSettings>,
        read_only: bool,
        /// The save question after Close, while the draft differs from the saved options.
        asking: bool,
    },
    AssignCalendar {
        activity_id: String,
        calendar_id: String,
    },
    /// The standard Select WBS, opened by the "..." beside Activity Details > General > WBS.
    AssignWbs {
        activity_id: String,
        wbs: String,
    },
    AssignResourceCalendar {
        resource_id: String,
        calendar_id: String,
    },
    Calendar {
        copy: crate::calendar_dialog::CopyInfo,
        adding: bool,
        calendar: Box<sam_domain::schedule::Calendar>,
        /// The standard Calendars windows: which one shows, the list radio and the Modify... month grid.
        compat: Box<crate::calendar_compat::State>,
    },
    Wbs {
        existing: bool,
        /// The code the dialog opened with (empty for a new element): a different `id` renames it.
        original: String,
        id: String,
        name: String,
        parent: String,
    },
    /// The selected WBS's earned-value technique and milestone weights (STRUCTURE-003 item 4).
    WbsEarnedValue(Box<crate::wbs_controls::WbsEv>),
    /// UI-02 editing dialogs (`editing_dialogs`): Assign Predecessors/Successors with Select Activity,
    /// Merge or Delete WBS, Select Activities by WBS and Assign Step Template.
    LinkPicker(Box<crate::editing_dialogs::LinkPicker>),
    WbsMergeDelete(Box<crate::editing_dialogs::WbsMergeDelete>),
    /// UI-02 part 3: Select WBS Category Value.
    WbsCategoryPicker(Box<crate::editing_dialogs::WbsCategoryPicker>),
    SelectByWbs(Box<crate::editing_dialogs::SelectByWbs>),
    StepTemplatePicker(Box<crate::editing_dialogs::StepTemplatePicker>),
    /// UI-02 part 2: Work Products and Documents with Assign WBS or Activities.
    WorkProducts(Box<crate::editing_dialogs::WorkProducts>),
    /// Paste a copied WBS branch under `parent` as `id` (STRUCTURE-003).
    WbsPaste {
        source: String,
        parent: String,
        id: String,
        name: String,
        activities: bool,
    },
    /// Add Activity and Activity Details: The standard General tab fields and Original Duration, each editable
    /// as in the standard behaviour; SAM's rules decide on Apply.
    Activity {
        old: Option<String>,
        id: String,
        name: String,
        wbs: String,
        duration: crate::compat_fields::DurationEdit,
        activity_type: String,
        duration_type: String,
        percent_complete_type: String,
        calendar: String,
    },
    Link {
        pred: String,
        succ: String,
        lag: crate::compat_fields::DurationEdit,
        relationship_type: String,
        existing: bool,
    },
    Delete {
        id: String,
        wbs: bool,
    },
    Schedule {
        date: String,
        log: String,
    },
    GroupSchedule(crate::project_group::ScheduleDraft),
    DefaultProject(crate::project_group::DefaultDraft),
    GroupLevel(Box<crate::leveling_group_ui::Draft>),
    Options {
        advanced: bool,
        date: String,
        settings: Box<sam_domain::schedule::ScheduleSettings>,
        /// The save question after Close, while the draft differs from the saved options.
        asking: bool,
    },
    File {
        action: FileAction,
        path: String,
        export_date: String,
        currency: String,
        xer_inputs_only: bool,
        xer_preview: Option<(String, Vec<String>)>,
    },
    History {
        id: String,
    },
    ExportRevision {
        id: String,
        revision: i64,
        path: String,
    },
    ImportXer {
        path: String,
        encoding: String,
        context: sam_exchange::project_import::ImportContext,
        manager_policy: Option<sam_domain::obs::ImportPolicy>,
        /// The standard Modify Import Configuration choice for each global data type (default Keep Existing).
        globals: sam_exchange::project_import::GlobalActions,
    },
    /// File > Import > XML: the file and the four calculation choices.
    ImportXml {
        path: String,
        context: sam_exchange::project_import::ImportContext,
    },
    /// X9: every project of the file, with its saved revision when it would replace a local project. r36-A: a project
    /// whose ID is already stored is replaced or, when its ID is in `copies`, added as a copy (ID-1, ID-2...); `stored`
    /// holds the IDs the workspace has.
    XmlPreview {
        projects: Vec<(Box<sam_domain::workspace::ProjectDocument>, Box<sam_exchange::xml_import::XmlImportReport>, Option<i64>)>,
        copies: std::collections::BTreeSet<String>,
        stored: std::collections::BTreeSet<String>,
    },
    /// r36-A: a file imported to a shared server holds projects the server already has. Each one is replaced or added
    /// as a copy; `held` is the stored revision of each such project, `stored` every ID the server holds, `copies` the
    /// IDs chosen as a copy (all of them to start with: nothing stored is replaced unless it is chosen).
    SharedImportChoices {
        request: sam_commands::obs_import::FileRequest,
        file_ids: Vec<String>,
        held: std::collections::BTreeMap<String, i64>,
        stored: std::collections::BTreeSet<String>,
        copies: std::collections::BTreeSet<String>,
    },
    XerImportActions {
        projects: Vec<sam_exchange::project_import::Preview>,
        choices: std::collections::BTreeMap<String, sam_commands::xer_import_actions::ImportAction>,
        manager_policy: sam_domain::obs::ImportPolicy,
        review: Option<sam_commands::xer_import_actions::ImportReview>,
    },
    ReviewedObsDirectory {
        change: sam_domain::obs::Change,
        notes: Vec<String>,
        preview: sam_commands::obs_xer::ImportPreview,
    },
    ReviewedObsImport {
        members: Vec<(i64, sam_domain::workspace::ProjectDocument)>,
        preview: sam_commands::obs_import::Preview,
    },
    ReviewedSharedCompatImport {
        origin: String,
        request: sam_commands::obs_import::FileRequest,
        preview: sam_commands::obs_import::SharedPreview,
    },
    SourceReport {
        report: Box<sam_exchange::project_import::ImportReport>,
    },
    Unsaved,
    About,
    /// Help > Report a Problem... (problem_report.rs).
    ProblemReport(Box<crate::problem_report::ProblemReport>),
    Help(crate::help::HelpState),
    WhatsNew,
}
impl Dialog {
    pub fn file(action: FileAction, workspace: &Path) -> Self {
        let folder = workspace.parent().unwrap_or(Path::new("."));
        let name = match action {
            FileAction::ExportSam => "project.schd",
            FileAction::ExportCsv => "schedule.csv",
            FileAction::ExportXer => "project.xer",
            FileAction::ExportGroupXer => "linked-schedule.xer",
            FileAction::ExportXerNames => "renamed-source.xer",
            FileAction::ExportXerSourceEdits => "edited-source.xer",
            FileAction::ExportSource => "original-source.xer",
            FileAction::ExportXml => "project.xml",
            FileAction::ExportResourcesXer | FileAction::ImportResourcesXer => "resources.xer",
            FileAction::ExportRolesXer | FileAction::ImportRolesXer => "roles.xer",
            FileAction::Backup => "workspace-backup.db",
            FileAction::NewWorkspace => "workspace.db",
            _ => "",
        };
        Self::File {
            action,
            path: folder.join(name).display().to_string(),
            export_date: String::new(),
            xer_inputs_only: false,
            xer_preview: None,
            currency: String::new(),
        }
    }
}
pub(crate) fn text_field(ui: &mut egui::Ui, label: &str, value: &mut String) {
    // The label above its box, `SP_XS` apart, the box filling the row (r15 layoutsys: the one stacked form rule).
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = crate::layout::SP_XS;
        let label = ui.label(told(label));
        ui.add(egui::TextEdit::singleline(value).desired_width(ui.available_width())).labelled_by(label.id);
    });
}
/// A grid row holding a date field (date_picker.rs): the date form of `text`.
fn date_text(ui: &mut egui::Ui, label: &str, value: &mut String, kind: crate::date_picker::Kind) {
    let caption = ui.label(told(label));
    ui.add(crate::date_picker::DateEdit::new(value, kind).name(label).width(crate::layout::W_LONG)).labelled_by(caption.id);
    ui.end_row();
}
/// A captioned date field outside a grid (date_picker.rs): the date form of `text_field`.
pub(crate) fn date_field(ui: &mut egui::Ui, label: &str, value: &mut String, kind: crate::date_picker::Kind) -> egui::Response {
    crate::date_picker::field(ui, label, value, kind)
}
fn text(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) {
    let label = ui.label(told(label));
    ui.add_sized(
        [crate::layout::W_LONG, ui.spacing().interact_size.y],
        egui::TextEdit::singleline(value).hint_text(told(hint)),
)
.labelled_by(label.id);
    ui.end_row();
}
pub(crate) fn path_text(ui: &mut egui::Ui, value: &mut String, kind: crate::file_picker::Kind) {
    let label = ui.label(match (crate::menus::browser(), kind) {
        (true, crate::file_picker::Kind::Open) => tr("File to bring in"),
        (true, _) => tr("File name"),
        _ => tr("Full file path"),
    });
    // A folder (the workspace's own) is not a file to read: an Open box starts empty rather than showing it.
    if kind == crate::file_picker::Kind::Open && !value.trim().is_empty() && std::path::Path::new(value.trim()).is_dir() { value.clear(); }
    // The browser has no folder to start from: an Open box starts empty (Browse... fills it).
    if crate::app::in_tryout() && kind == crate::file_picker::Kind::Open && !value.trim().is_empty() && !value.trim().starts_with("upload/") && value.trim().ends_with(['/', '\\']) { value.clear(); }
    // The box shows the whole path; the standard file pages carry no separate file-name line.
    crate::file_picker::path_box(ui, value, kind, "Choose a file", f32::INFINITY).labelled_by(label.id);
}
fn recovery_name(id: &str, revision: i64) -> String {
    let safe: String = id
.chars()
.take(40)
.map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '_'
            }
        })
.collect();
    format!("{safe}-revision-{revision}.sam-recovery.json")
}
fn choose(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut String,
    items: impl Iterator<Item = (String, String)>,
) {
    let label_response = ui.label(told(label));
    let items: Vec<(String, String)> = items.collect();
    // r28 walk A4: the chosen entry reads as it does in the list and in the details pane ("3  Sitework and foundations"),
    // not as its bare ID ("3").
    let shown = if value.is_empty() {
        "Choose…".to_owned()
    } else {
        items.iter().find(|(id, _)| id == value).filter(|(id, name)| !name.is_empty() && name != id).map_or_else(|| value.clone(), |(id, name)| format!("{id}  {name}"))
    };
    egui::ComboBox::from_id_salt(label)
.selected_text(word(shown))
.width(crate::kit::within(ui, 310.))
.show_ui(ui, |ui| {
            for (id, name) in items {
                ui.selectable_value(value, id.clone(), format!("{id}  {name}"));
            }
        })
.response
.labelled_by(label_response.id);
    ui.end_row();
}
/// A pick list whose entries are shown by their label alone (a calendar's name), stored by the ID beside it.
fn choose_named(ui: &mut egui::Ui, label: &str, value: &mut String, items: impl Iterator<Item = (String, String)>) {
    let label_response = ui.label(told(label));
    let items: Vec<(String, String)> = items.collect();
    let shown = if value.is_empty() {
        "Choose…".to_owned()
    } else {
        items.iter().find(|(id, _)| id == value).map_or_else(|| value.clone(), |(_, name)| name.clone())
    };
    egui::ComboBox::from_id_salt(label).selected_text(word(shown)).width(crate::kit::within(ui, 310.)).show_ui(ui, |ui| {
        for (id, name) in items {
            ui.selectable_value(value, id, word(name));
        }
    }).response.labelled_by(label_response.id);
    ui.end_row();
}
pub(crate) fn footer(ui: &mut egui::Ui, primary: &str) -> (bool, bool) {
    footer_enabled(ui, primary, true)
}

/// The standard Modify Import Configuration, global data types: one Action per type, in the standard order of captions
/// (Do not Import, Insert New, Keep Existing, Update Existing); the default is Keep Existing. The Delete column does
/// not apply to global data (the database), so it is not offered.
pub(crate) fn global_data_actions(ui: &mut egui::Ui, a: &mut sam_exchange::project_import::GlobalActions) {
    use sam_exchange::project_import::GlobalAction;
    crate::layout::form_grid("xer-global-actions").show(ui, |ui| {
        crate::theme::strong(ui, tr("Data Type"));
        crate::theme::strong(ui, tr("Action"));
        ui.end_row();
        for (name, id, slot) in [("Calendars", "xer-global-calendars", &mut a.calendars), ("Resources", "xer-global-resources", &mut a.resources), ("Roles", "xer-global-roles", &mut a.roles), ("Currencies", "xer-global-currencies", &mut a.currencies)] {
            let label = ui.label(told(name));
            egui::ComboBox::from_id_salt(id).width(crate::kit::within(ui, 150.)).selected_text(told(slot.label())).show_ui(ui, |ui| {
                for choice in GlobalAction::ALL {
                    ui.selectable_value(slot, choice, told(choice.label()));
                }
            }).response.labelled_by(label.id);
            ui.end_row();
        }
    });
}
pub(crate) fn responsible_manager_import_policy(ui: &mut egui::Ui, policy: &mut sam_domain::obs::ImportPolicy) {
    let label = ui.label(tr("Responsible Manager"));
    egui::ComboBox::from_id_salt("xer-responsible-manager").selected_text(told(policy.label())).show_ui(ui, |ui| {
        for choice in sam_domain::obs::ImportPolicy::ALL {
            ui.selectable_value(policy, choice, told(choice.label()));
        }
    }).response.labelled_by(label.id);
}
pub(crate) const APPLY_SCHEDULE_COMMIT: &str = "Apply, then Schedule (F9) and Commit (F10).";
pub(crate) fn footer_enabled(ui: &mut egui::Ui, primary: &str, enabled: bool) -> (bool, bool) {
    footer_with(ui, primary, enabled, None)
}

/// The footer of a window whose main button waits for something: `why` says for what, in a line above the buttons' row and on the
/// grey button itself. A grey button without a word left new users stuck in New Project (0.4.9).
pub(crate) fn footer_why(ui: &mut egui::Ui, primary: &str, why: Option<&str>) -> (bool, bool) {
    if let Some(why) = why {
        ui.colored_label(crate::theme::SECONDARY, told(why));
    }
    footer_with(ui, primary, why.is_none(), why)
}

fn footer_with(ui: &mut egui::Ui, primary: &str, enabled: bool, why: Option<&str>) -> (bool, bool) {
    // The primary action is Sam blue; running the schedule is copper, the main action's colour (DESIGN-MEMORY.md "Look").
    // A main button that cannot be used yet is drawn plain, in ink: a white caption on a faded blue button cannot be read.
    let button = if enabled && primary == "Schedule" { crate::theme::schedule_button(primary) } else { crate::theme::main_button(primary, enabled) };
    let need = column_text_width(ui, primary);
    let mut main = column_button_for(ui, need, |ui: &mut egui::Ui| ui.add_enabled(enabled, button));
    if let Some(why) = why {
        main = main.on_disabled_hover_text(told(why));
    }
    let mut ok = main.clicked();
    // View Log, Help, Options...; its Close is the title bar's; gapsE1b).
    let cancel = column_button(ui, crate::kit::cmd("Cancel")).clicked();
    ok |= enabled && enter_pressed(ui);
    (ok, cancel)
}

/// The main button and Cancel of a window that is not drawn in the dialog frame (Print Setup): one row, both buttons the
/// size of the dialog column's buttons and the main one SAM blue, as in every other window (r13-uiwalk2).
pub(crate) fn button_row(ui: &mut egui::Ui, primary: &str, enabled: bool) -> (bool, bool) {
    // r18: inside the dialog frame the pair joins the frame's command column at the right, above Help (window rule 2, two
    // zones; Renumber Activity IDs and six more had OK and Cancel in a row at the bottom left and Help alone at the top right).
    if column_top(ui).is_some() {
        let need = column_text_width(ui, primary).max(column_text_width(ui, "Cancel"));
        let ok = column_button_for(ui, need, |ui: &mut egui::Ui| {
            ui.add_enabled(enabled, crate::theme::main_button(primary, enabled))
.on_disabled_hover_text(trs(format!("{primary} is available once the window's required choices or fields are filled in.")))
        })
.clicked();
        let cancel = column_button_for(ui, need, crate::kit::cmd("Cancel")).clicked();
        return (ok, cancel);
    }
    let width = column_text_width(ui, primary).max(column_text_width(ui, "Cancel")).max(COLUMN_BUTTON.x).min(COLUMN_MAX);
    let size = egui::vec2(width, COLUMN_BUTTON.y);
    crate::kit::row(ui, |ui| {
        let ok = ui.add_enabled(enabled, crate::theme::main_button(primary, enabled).min_size(size)).on_disabled_hover_text(trs(format!("{primary} is available once the window's required choices or fields are filled in."))).clicked();
        let cancel = ui.add(crate::kit::cmd("Cancel").min_size(size)).clicked();
        (ok, cancel)
    })
.inner
}

/// What a wizard's button row reported this frame.
#[derive(Default)]
pub(crate) struct WizardClicks {
    pub(crate) back: bool,
    pub(crate) next: bool,
    pub(crate) finish: bool,
    pub(crate) cancel: bool,
}

/// The one button row every wizard ends with (New Project, New Activity, Import and Export, the Report Wizard; r13-uiwalk2): the
/// cancel button at the left, then back, next and the finishing button at the right, in that order, every button the same
/// width (the dialog column's width, wider only for a longer label) and height, the finishing button SAM blue
/// (`theme::main_button`, legible while it is not yet open). `back` is the back button's label and whether it is open;
/// `finish` the finishing button's label and whether it is open; `cancel` the cancel button's label, if the wizard has one.
pub(crate) fn wizard_footer(ui: &mut egui::Ui, back: (&str, bool), next_open: bool, finish: Option<(&str, bool)>, cancel: Option<&str>) -> WizardClicks {
    let mut clicks = WizardClicks::default();
    let labels = [back.0, "Next", finish.map_or("", |f| f.0), cancel.unwrap_or("")];
    let width = labels.iter().map(|t| column_text_width(ui, t)).fold(COLUMN_BUTTON.x, f32::max).min(COLUMN_MAX);
    let size = egui::vec2(width, COLUMN_BUTTON.y);
    // Window rule 8: Cancel at the left, Prev, Next and Finish ending at the content's right edge, claiming no more width
    // than they need.
    if crate::kit::small(ui.ctx()) {
        // On a phone the row stands in the bar at the foot of the screen, in the same order.
        let mut one = |enabled: bool, button: egui::Button<'static>| column_button_for(ui, width, |ui: &mut egui::Ui| ui.add_enabled(enabled, button)).clicked();
        if let Some(label) = cancel { clicks.cancel = one(true, crate::kit::cmd(label)); }
        clicks.back = one(back.1, crate::kit::cmd(back.0));
        clicks.next = one(next_open, crate::kit::cmd("Next"));
        if let Some((label, open)) = finish { clicks.finish = one(open, crate::theme::main_button(label, open)); }
    } else {
    let n = 2 + usize::from(finish.is_some());
    let right_width = n as f32 * size.x + (n - 1) as f32 * ui.spacing().item_spacing.x;
    crate::kit::split_row(
        ui,
        |ui| {
            if let Some(label) = cancel {
                clicks.cancel = ui.add_sized(size, crate::kit::cmd(label)).clicked();
            }
        },
        right_width,
        |ui| {
            clicks.back = ui.add_enabled(back.1, crate::kit::cmd(back.0).min_size(size)).clicked();
            clicks.next = ui.add_enabled(next_open, crate::kit::cmd("Next").min_size(size)).clicked();
            if let Some((label, open)) = finish {
                clicks.finish = ui.add_enabled(open, crate::theme::main_button(label, open).min_size(size)).clicked();
            }
        },
);
    }
    // Enter presses the finishing button once it is open, and Next until then; a wizard whose last button is Close only
    // turns its pages with it.
    let finishes = finish.is_some_and(|(label, open)| open && label != "Close");
    if (finishes || next_open) && enter_pressed(ui) {
        if finishes { clicks.finish = true; } else { clicks.next = true; }
    }
    clicks
}

/// What a wizard needs under its pages: the line, the row of buttons and the check box or message some of them have.
const WIZARD_FOOT: f32 = 96.;

/// Draws page `page` of a wizard's `pages` in the room of its biggest page, from the first page on, so that the buttons
/// under it stay where they are from page to page and while a page is filled in (0.5.4's trial on a clean Windows: the row
/// sat right under each page's own last line, and a click on Finish in New Project missed because the row went up as the
/// last field was typed). A page that grows, a table given more rows, makes the room bigger; nothing makes it smaller while
/// the wizard is open. A page taller than the screen leaves room for scrolls by itself, and the buttons stay in sight under it
/// (the report's Fields page on a laptop). While it opens, `draw` is called for the other pages too, out of sight and with every control off, to
/// know their size: a page must not start work or change its draft just by being drawn.
pub(crate) fn wizard_pages(ui: &mut egui::Ui, wizard: &str, pages: usize, page: usize, mut draw: impl FnMut(&mut egui::Ui, usize)) {
    let key = egui::Id::new(("wizard-pages", wizard));
    let now = ui.ctx().cumulative_frame_nr();
    // (the frame it was last drawn in, how often its pages were measured, the room, a bit for each page that is too tall)
    let (seen, mut measured, mut size, mut tall) = ui.ctx().data(|d| d.get_temp::<(u64, u8, egui::Vec2, u32)>(key)).unwrap_or_default();
    if now.saturating_sub(seen) > 3 { (measured, size, tall) = (0, egui::Vec2::ZERO, 0); }
    // The window's own first pass knows no widths yet, and a table knows its columns in its second.
    let settled = !ui.is_sizing_pass();
    let room = dialog_room(ui);
    let room = egui::vec2(room.x, (room.y - ui.min_rect().height() - WIZARD_FOOT).max(0.));
    let mut drawn = 0;
    if settled && measured < 2 {
        measured += 1;
        size = egui::Vec2::ZERO;
        for other in (0..pages).filter(|other| *other != page) {
            drawn += 1;
            let mut hidden = ui.new_child(egui::UiBuilder::new().id_salt(("wizard-page", other)).max_rect(ui.available_rect_before_wrap()).invisible());
            draw(&mut hidden, other);
            size = size.max(hidden.min_rect().size());
            if hidden.min_rect().height() > room.y + 1. { tall |= 1 << other; }
        }
        ui.ctx().request_discard("a wizard's pages measured");
        ui.ctx().request_repaint();
    }
    // Every page drawn out of sight takes one of the window's running numbers, from which the boxes that follow get their names:
    // the same count each time, or the box that was given the keyboard is another one a moment later and typing goes nowhere.
    ui.skip_ahead_auto_ids(32_usize.saturating_sub(drawn));
    // The room is claimed after the page is drawn. Claimed before, it is room the page may use: a path box takes the whole row and
    // its Browse a little more, so the page grew at every picture until the last button was cut off.
    let scrolls = tall & (1 << page) != 0;
    let shown = ui.scope(|ui| {
        let mut whole = |ui: &mut egui::Ui| { draw(ui, page); ui.min_rect().size() };
        let whole = if scrolls { crate::theme::fit_scroll(ui, ("wizard-page", wizard, page), room.y, whole) } else { whole(ui) };
        ui.expand_to_include_rect(egui::Rect::from_min_size(ui.min_rect().min, size.min(room)));
        whole
    }).inner;
    if settled {
        size = size.max(shown);
        if (shown.y > room.y + 1.) != scrolls {
            tall ^= 1 << page;
            ui.ctx().request_discard("a wizard's page became taller or lower than the screen has room for");
            ui.ctx().request_repaint();
        }
    }
    ui.ctx().data_mut(|d| d.insert_temp(key, (now, measured, size, tall)));
}

/// The size of a button in the standard dialog button column (the 25.12 release: about 100 x 24 pixels; SAM's text is 4/3 of the standard).
pub(crate) const COLUMN_BUTTON: egui::Vec2 = egui::vec2(112., 28.);
/// Space between the dialog's controls and its button column, and between two buttons of the column.
const COLUMN_GAP: f32 = 16.;
const COLUMN_STEP: f32 = 6.;
/// The widest a dialog's button column grows for a long label.
const COLUMN_MAX: f32 = 300.;

fn column_key(ui: &egui::Ui) -> egui::Id {
    egui::Id::new("sam-dialog-button-column").with(ui.layer_id())
}

pub(crate) use sam_ui_kit::layout::{DIALOG_WIDTH, TEXT_MEASURE};
/// The narrowest a dialog's body is drawn: enough for its title; below that the body is as wide as its controls (r18).
pub(crate) const DIALOG_MIN_WIDTH: f32 = 260.;

/// The cross in the corner of a window that does not fit the screen: its side, and its name.
const CROSS: f32 = 22.;
pub(crate) const CLOSE_THIS: &str = "Close this window";

/// Starts the standard button column for the dialog drawn in this frame (show_dialog, before the dialog's controls): its top is
/// the dialog's first line, its left edge `x`, a fixed place right of the controls' widest extent.
pub(crate) fn column_start(ui: &egui::Ui, x: f32) {
    let top = ui.cursor().top();
    let key = column_key(ui);
    let clip = ui.clip_rect();
    ui.ctx().data_mut(|d| {
        d.insert_temp(key, (top, 0_usize, x));
        d.insert_temp(key.with("clip"), clip);
        // The column is as wide as its widest caption was a frame ago, so a column whose long caption has gone narrows again.
        if let Some(widest) = d.get_temp::<f32>(key.with("widest")) {
            d.insert_temp(key.with("width"), widest.max(COLUMN_BUTTON.x));
        }
        d.insert_temp(key.with("widest"), 0_f32);
    });
}

/// The width of this dialog's button column: the usual 112 points, or its widest caption's button in the language SAM speaks.
fn column_width(ui: &egui::Ui) -> f32 {
    ui.ctx().data(|d| d.get_temp::<f32>(column_key(ui).with("width"))).unwrap_or(COLUMN_BUTTON.x).max(COLUMN_BUTTON.x)
}

/// What the button column takes with its gap: nothing in a window that draws its own one beside its controls (kit::command_column).
fn standard_column(ui: &egui::Ui) -> f32 { if crate::kit::small(ui.ctx()) || crate::kit::commands_width(ui).is_some() { 0. } else { COLUMN_GAP + column_width(ui) } }

/// The room a dialog's controls have in this window, in points (width, height): the window less the dialog frame's margins,
/// and, across, the button column beside the controls. A dialog never extends beyond the window; its body scrolls in the
/// room it has (r13-uiwalk4).
pub(crate) fn dialog_room(ui: &egui::Ui) -> egui::Vec2 {
    let screen = ui.ctx().content_rect();
    let margin = ui.spacing().window_margin.sum();
    egui::vec2(
        (screen.width() - margin.x - 24. - standard_column(ui)).max(200.),
        screen.height() - margin.y - 56. - crate::kit::bar_height(ui.ctx(), ui.layer_id()),
)
}

/// Makes the dialog frame as wide as its button column reaches, once every button of the column is placed (the buttons are
/// drawn beside the scrolling body and do not take room in it).
pub(crate) fn column_reserve(ui: &mut egui::Ui) {
    let key = column_key(ui);
    let Some((top, n, x)) = ui.ctx().data(|d| d.get_temp::<(f32, usize, f32)>(key)) else { return };
    if crate::kit::small(ui.ctx()) {
        // The buttons are in the bar at the foot of the screen and take nothing of the window.
        return;
    }
    if n == 0 || x.is_nan() {
        return;
    }
    let width = column_width(ui);
    let widest: f32 = ui.ctx().data(|d| d.get_temp(key.with("widest"))).unwrap_or(0.);
    if (widest.max(COLUMN_BUTTON.x) - width).abs() > 0.5 {
        ui.ctx().request_discard("dialog button column width");
    }
    let rect = egui::Rect::from_min_size(egui::pos2(x, top), egui::vec2(width, n as f32 * (COLUMN_BUTTON.y + COLUMN_STEP) - COLUMN_STEP));
    ui.allocate_rect(rect, egui::Sense::hover());
}

/// One button of a side column that a window draws itself. On a phone it stands in the bar at the foot of the screen, among the
/// window's others; a button in a row stays in its row.
pub(crate) fn side_button(ui: &mut egui::Ui, enabled: bool, widget: impl egui::Widget) -> egui::Response {
    if !crate::kit::in_bar(ui) || !ui.layout().is_vertical() { return ui.add_enabled(enabled, widget); }
    crate::kit::bar_button(ui, |ui: &mut egui::Ui| ui.add_enabled(enabled, widget))
}

/// One button of the dialog's command column, where a planner expects it: The standard behaviour keeps a dialog's command buttons in a
/// column on the right, top-aligned, one under the other (PHILOSOPHY: keep controls where a planner expects them;
/// right of the dialog's controls as they stand when its first button is placed, so every shared footer (the primary
/// button, Cancel, Help) lines up there with no change to the dialogs. Outside the dialog frame the button is laid out
/// in place, as before.
pub(crate) fn column_button(ui: &mut egui::Ui, widget: impl egui::Widget) -> egui::Response {
    column_button_for(ui, 0., widget)
}

/// The top of the dialog's first line in this frame (where `column_start` began), or None outside the dialog frame.
pub(crate) fn column_top(ui: &egui::Ui) -> Option<f32> {
    ui.ctx().data(|d| d.get_temp::<(f32, usize, f32)>(column_key(ui))).map(|(top, _, _)| top)
}

/// The bottom of the button column drawn so far in this dialog frame (its buttons do not move the cursor), or None
/// when the frame has no column. Text drawn under the dialog's controls starts below it, so it never lands on a button.
pub(crate) fn column_bottom(ui: &egui::Ui) -> Option<f32> {
    let (top, n, _) = ui.ctx().data(|d| d.get_temp::<(f32, usize, f32)>(column_key(ui)))?;
    // On a phone the buttons take nothing of the window (`bar_button`).
    (n > 0).then(|| if crate::kit::small(ui.ctx()) { top } else { top + n as f32 * (COLUMN_BUTTON.y + COLUMN_STEP) })
}

/// The width a column button needs for `text` (13 pt, semibold in the main button) with its padding.
pub(crate) fn column_text_width(ui: &egui::Ui, text: &str) -> f32 {
    let galley = ui.painter().layout_no_wrap(crate::lang::button(text).into_owned(), crate::theme::semibold(crate::theme::BODY), egui::Color32::BLACK);
    galley.size().x + 2. * ui.spacing().button_padding.x + 6.
}

/// `column_button` for a button whose label needs `need` points: the column is the standard width (112) unless a label is wider,
/// then every button of the column takes the wider width, so no label is ever wrapped or clipped (r13-uiwalk:
/// "Open Selected Projects" wrapped to two lines and overlapped Cancel; 24 Dec 2026: the Russian "Check Schedule" did, and
/// "Default" under it stood out of the column). A button tells its own width; `need` is for the shared footers, whose label is known.
pub(crate) fn column_button_for(ui: &mut egui::Ui, need: f32, widget: impl egui::Widget) -> egui::Response {
    let key = column_key(ui);
    let Some((top, n, x)) = ui.ctx().data(|d| d.get_temp::<(f32, usize, f32)>(key)) else {
        return ui.add(widget);
    };
    if crate::kit::small(ui.ctx()) {
        ui.ctx().data_mut(|d| d.insert_temp(key, (top, n + 1, x)));
        return crate::kit::bar_button(ui, widget);
    }
    let x = if x.is_nan() { ui.max_rect().right() + COLUMN_GAP } else { x };
    let width = column_width(ui).max(need).min(COLUMN_MAX);
    let at = egui::pos2(x, top + n as f32 * (COLUMN_BUTTON.y + COLUMN_STEP));
    ui.ctx().data_mut(|d| d.insert_temp(key, (top, n + 1, x)));
    // Each column place keeps one id from frame to frame (an explicit salt, not the frame's running widget count), so
    // Admin Preferences' Options tab grew a new text node after a drop-down, and the screen dump closed the dialog).
    // The button is drawn by a child of this ui that takes no room in it and is clipped by the dialog frame, not by a scrolling
    // body that may hold the caller (r13-uiwalk4): the column stays put while the body scrolls. It does not move the parent's cursor
    // either; `column_reserve` gives the frame the column's room.
    let mut child = ui.new_child(
        egui::UiBuilder::new()
.id_salt(("sam-dialog-column", n))
.max_rect(egui::Rect::from_min_size(at, egui::vec2(width, COLUMN_BUTTON.y)))
.layout(egui::Layout::centered_and_justified(egui::Direction::TopDown)),
);
    if let Some(clip) = ui.ctx().data(|d| d.get_temp::<egui::Rect>(key.with("clip"))) {
        child.set_clip_rect(clip);
    }
    let response = child.add(widget);
    // What the caption wants on one line, not the width it was drawn at.
    let wants = response.intrinsic_size().map_or(0., |size| size.x.ceil()).max(need).clamp(COLUMN_BUTTON.x, COLUMN_MAX);
    ui.ctx().data_mut(|d| {
        d.insert_temp(key.with("width"), width.max(wants));
        let widest = d.get_temp::<f32>(key.with("widest")).unwrap_or(0.);
        d.insert_temp(key.with("widest"), widest.max(wants));
    });
    if wants > width + 0.5 {
        ui.ctx().request_discard("dialog button column width");
    }
    response
}
/// Enter presses the dialog's main button, as in the standard behaviour. True once,
/// and the key is consumed, only when this dialog was the top modal last frame (the date popup or a nested modal keeps
/// its own Enter, and a dialog opened by the same press does not fire), no drop-down is open, and no widget holds
/// keyboard focus: a one-line box gives up focus on Enter so typing then Enter presses the button, a multi-line box
/// keeps focus for its new line, and a Tab-focused button keeps egui's own click. Custom button rows call it too.
pub(crate) fn enter_pressed(ui: &egui::Ui) -> bool {
    let ctx = ui.ctx();
    let top = ctx.memory(|m| m.top_modal_layer());
    if top.is_some_and(|layer| layer != ui.layer_id()) || egui::Popup::is_any_open(ctx) || ctx.memory(|m| m.focused().is_some()) {
        return false;
    }
    ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
}
pub(crate) fn source_summary(ui: &mut egui::Ui, report: &sam_exchange::project_import::ImportReport) {
    let plural = |n: usize, singular: &str, multiple: &str| {
        format!("{n} {}", if n == 1 { singular } else { multiple })
    };
    let wbs = report.identity_maps.get("PROJWBS").map_or(0, |m| m.len());
    ui.label(trs(format!(
        "{}: {}, {}, {} WBS",
        report.project_id,
        plural(report.activities, "activity", "activities"),
        plural(report.relationships, "relationship", "relationships"),
        wbs
)));
    ui.label(trs(format!("Imported from an XER file (version {}).", report.source_version)));
    if report.calculation_blockers.is_empty() {
        ui.label(tr("The project can be scheduled in SAM. Run Schedule to calculate its dates."));
    } else if report.interproject_relationships.is_empty() {
        ui.colored_label(CRITICAL,tr("The project can be saved, but not scheduled yet. Check the points below and the Schedule Options."));
    } else {
        ui.colored_label(CRITICAL, tr("The project and its links to other projects can be saved, but not scheduled yet. Check the points below and the Schedule Options; linked projects are scheduled together once they are in the workspace: open them with Open Multiple Projects… and Schedule."));
    }
    egui::ScrollArea::vertical()
.max_height(330.)
.show(ui, |ui| {
            for link in &report.interproject_relationships {
                let from = &link.predecessor;
                let to = &link.successor;
                ui.label(format!("{} / {} → {} / {}     {}     {}",
                    from.project, from.activity, to.project, to.activity, link.relationship_type, crate::rate_display::lag(link.lag_hours)));
            }
            for issue in &report.calculation_blockers {
                ui.label(format!("\u{2022} {}", told(issue)));
            }
            let kept: usize = report.archived_tables.values().sum();
            if kept > 0 {
                ui.label(trs(format!(
                    "{kept} record(s) from the file that SAM does not use are kept unchanged with the project."
)));
            }
            if report.notes.len() > 2 {
                ui.collapsing(tr("More about this import"), |ui| {
                    for note in report.notes.iter().skip(2) {
                        ui.label(told(note));
                    }
                });
            }
            ui.collapsing(tr("Source file and local choices"), |ui| {
                let c = &report.local_context;
                for (label, value) in [
                    ("Automatic scheduling", c.automatic_scheduling),
                    ("Resource leveling", c.level_during_scheduling),
                    (
                        "Recalculate assignment costs",
                        c.recalculate_assignment_costs,
),
                    (
                        "Assigned calendar conversions",
                        c.admin_use_assigned_calendar_conversions,
),
                ] {
                    ui.label(format!("{}: {}", told(label), if value { tr("On") } else { tr("Off") }));
                }
            });
        });
}
/// The command that moves a project made in Sam to the scheduling rules (a reviewed change).
const CONVERT_BUTTON: &str = "Convert to SAM Scheduling Rules\u{2026}";
const CONVERT_HINT: &str = "Review how the project's options and calculated dates change under SAM's rules before anything is saved.";
/// The Schedule Options controls. `editable` is true for a project on the 22.12 release rules: its
/// controls change what the project can save (see `sam_commands::schedule_options`). A project on
/// Sam's built-in rules keeps the stored values read-only, and a save of anything but the standard
/// options is refused in plain words.
fn schedule_options(
    ui: &mut egui::Ui,
    s: &mut sam_domain::schedule::ScheduleSettings,
    advanced: bool,
    editable: bool,
    converted: bool,
    longest_not_calculated: bool,
) {
    use crate::schedule_options_ui as sections;
    let c = sections::Ctx { editable, converted, longest_not_calculated };
    if !advanced {
        sections::relationships(ui, s, c);
        sections::open_ended(ui, s, c);
        sections::expected_finish(ui, s, c);
        sections::automatic(ui, s, c);
        sections::leveling(ui, s, c);
        sections::assignment_costs(ui, s, c);
        // The 25.12 release's order and controls: the progressed-activities,
        // lag-origin, critical and finish-date choices are radio buttons under their captions, each section under a
        // line; Compute Total Float as and the Relationship Lag calendar are drop-downs under their captions.
        sections::progress(ui, s, c);
        sections::lag_origin(ui, s, c);
        sections::critical_method(ui, s, c);
        sections::float_end(ui, s, c);
        sections::total_float(ui, s, c);
        sections::lag_calendar_row(ui, s, c);
        if !editable {
            ui.small(tr("Only the standard Schedule Options can be saved for this project."));
        }
    } else {
        sections::multiple_paths(ui, s, c);
        sections::calendar_conversions(ui, s, c);
        sections::forecast_start(ui, s);
        ui.label(trs(format!("Default project: {}", s.default_project)));
    }
}
fn project_import_review(ui: &mut egui::Ui, preview: &sam_commands::obs_import::Preview, access: &[sam_commands::obs_import::AccessChange]) {
    ui.label(trs(format!("OBS: {} added, {} updated.",
        preview.additions.len(), preview.updates.len())));
    for (id, node) in &preview.additions {
        let parent = node.parent.as_deref().unwrap_or("OBS root");
        ui.label(trs(format!("Add {} ({id}) under {parent}. Order {}. {}", node.name, node.seq, node.description)));
    }
    for (id, change) in &preview.updates {
        ui.label(trs(format!("{id}: {} (order {}, {}) → {} (order {}, {})",
            change.before.name, change.before.seq, change.before.description,
            change.after.name, change.after.seq, change.after.description)));
    }
    for project in &preview.projects {
        crate::theme::strong(ui, if project.expected_revision == 0 {
            trs(format!("Create {}", project.project))
        } else {
            trs(format!("Replace {} at revision {}", project.project, project.expected_revision))
        });
        let subjects: std::collections::BTreeSet<_> = project.managers.keys()
.chain(project.current_managers.keys()).chain(project.source_managers.keys()).collect();
        let describe = |id: Option<&String>| id.map(|id| {
            let path = preview.manager_paths.get(id).filter(|path| !path.is_empty()).unwrap_or(id);
            format!("{path} ({id})")
        }).unwrap_or_else(|| "Unassigned".into());
        for subject in subjects {
            let before = describe(project.current_managers.get(subject));
            let after = describe(project.managers.get(subject));
            let incoming = project.source_managers.get(subject)
.map(|ids| ids.join(", ")).unwrap_or_else(|| "Omitted".into());
            ui.label(trs(format!("{subject}: {before} → {after}. Source OBS: {incoming}")));
        }
        if !project.source_obs.is_empty() {
            ui.collapsing(tr("Source OBS rows"), |ui| {
                for row in &project.source_obs {
                    let seq = row.seq.map(|value| value.to_string()).unwrap_or_else(|| "omitted".into());
                    ui.label(trs(format!("{} ({}) under {}. Order {}. {}", row.name, row.id,
                        row.parent.as_deref().unwrap_or("OBS root"), seq, row.description.as_deref().unwrap_or("Description omitted"))));
                    if let Some(saved) = project.matched_obs.get(&row.id) {
                        ui.label(trs(format!("Saved {} ({}) under {}. Order {}. {}", saved.current.name,
                            saved.local_id, saved.current.parent.as_deref().unwrap_or("OBS root"),
                            saved.current.seq, saved.current.description)));
                    }
                }
            });
        }
        if let Some(baseline) = &project.baseline {
            crate::theme::strong(ui, tr("Project Baseline"));
            ui.label(&baseline.project_reference);
            ui.label(format!("{} → {}",
                baseline.project_before.as_deref().unwrap_or("Current project"),
                baseline.project_after.as_deref().unwrap_or("Current project")));
            for capsule in &baseline.capsules {
                ui.label(format!("{} ({}) · {}", capsule.name, capsule.source.baseline_code, capsule.id));
            }
            ui.small(tr("This import reads the project's baseline assignment. Personal baseline assignments are not read."));
        }
    }
    if !access.is_empty() {
        crate::theme::strong(ui, tr("Project Access Changes"));
        for change in access {
            let grant = |value: Option<&sam_commands::obs_import::AccessGrant>| value.map(|g| {
                g.obs.as_ref().map_or_else(|| g.profile.clone(), |obs| format!("{} via OBS {obs}", g.profile))
            }).unwrap_or_else(|| "No grant".into());
            ui.label(trs(format!("{} / {}: {} to {}", change.project, change.account,
                grant(change.before.as_ref()), grant(change.after.as_ref()))));
        }
    }
    for note in &preview.notes { ui.label(told(note)); }
}

impl App {
    pub fn show_dialog(&mut self, ctx: &egui::Context) {
        browser_call::set_ctx(ctx);
        self.open_staged_review();
        let Some(mut dialog) = self.dialog.take() else {
            self.wizard_finishes = false;
            return;
        };
        let finishes = self.wizard_finishes;
        // Compare only after a failed submission; no per-frame snapshot for normal drafts.
        // Shared across dialogs, including dropdowns, checkboxes and calendar rows.
        let failed_draft = self.dialog_error.as_ref().map(|_| format!("{dialog:?}"));
        let mut close = false;
        let mut replacement = None;
        let mut action = None;
        let mut action_approved = false;
        let mut outcome: Option<Result<String, String>> = None;
        // A.schd chosen in File > Import: its own window follows this one.
        let mut schd: Option<PathBuf> = None;
        // Calendar keeps its own measured geometry when opened after smaller
        // dialogs (e.g. Schedule), so controls do not jump under the pointer.
        let modal_id = if matches!(&dialog, Dialog::ActivityFields { .. } | Dialog::ActivityField { .. }) { "sam-user-fields" } else if matches!(&dialog, Dialog::ActivityCodeAssignment { .. }) {
            "sam-code-assignment"
        } else if matches!(&dialog, Dialog::AssignmentCodes { .. }) {
            "sam-assignment-codes"
        } else if matches!(&dialog, Dialog::EnterpriseCodes { .. }) {
            "sam-enterprise-codes"
        } else if matches!(&dialog, Dialog::ActivityCodes { .. }) {
            "sam-activity-codes"
        } else if matches!(&dialog, Dialog::Roles { .. }) {
            "sam-roles"
        } else if matches!(&dialog, Dialog::CostAccounts { .. }) {
            "sam-cost-accounts"
        } else if matches!(&dialog, Dialog::Finance { .. }) {
            "sam-finance"
        } else if matches!(&dialog, Dialog::Summarize { .. } | Dialog::SummarizeAll { .. }) {
            "sam-summarize"
        } else if matches!(&dialog, Dialog::TopDown { .. }) {
            "sam-top-down"
        } else if matches!(&dialog, Dialog::Tracking { .. }) {
            "sam-tracking"
        } else if matches!(&dialog, Dialog::ExpenseCategories { .. }) {
            "sam-expense-categories"
        } else if matches!(&dialog, Dialog::Expense { .. }) {
            "sam-expense-editor"
        } else if matches!(&dialog, Dialog::ExpenseReport { .. }) {
            "sam-expense-report"
        } else if matches!(&dialog, Dialog::Performance { .. }) {
            "sam-performance"
        } else if matches!(&dialog, Dialog::EarnedCost { .. }) {
            "sam-earned-cost"
        } else if matches!(&dialog, Dialog::PlannedValue { .. }) {
            "sam-planned-value"
        } else if matches!(&dialog, Dialog::BaselineComparison { .. }) {
            "sam-baseline-comparison"
        } else if matches!(&dialog, Dialog::Baselines { .. }) {
            "sam-baselines"
        } else if matches!(&dialog, Dialog::Leveling { .. } | Dialog::GroupLevel(_)) {
            "sam-leveling-dialog"
        } else if matches!(&dialog, Dialog::Progress { .. }) {
            "sam-progress-dialog"
        } else if matches!(&dialog, Dialog::Calendar { .. } | Dialog::GlobalCalendars(_)) {
            "sam-calendar-dialog"
        } else {
            "sam-dialog"
        };
        let which = std::mem::discriminant(&dialog);
        let response=egui::Modal::new(egui::Id::unique(modal_id)).area(crate::kit::window_place(ctx, egui::Id::unique(modal_id))).show(ctx,|ui| {
            // The standard command buttons stand in a column on the right of the dialog: the
            // frame is the dialog's controls (at most 690 points wide) and that column beside them, inside the frame's
            // frame resize every frame and Admin Preferences lost tabs from its accessibility tree).
            let room = dialog_room(ui);
            // The controls are as wide as they were last frame (a dialog may draw wider than the usual width), within the window.
            let salt = ("sam-dialog-body", modal_id, which);
            // A dialog of one sentence is not as wide as a full one (r14 dictui): the column stands just right of the controls as they
            // measured last frame (the first frame: at the widest place).
            let known_w = crate::theme::fit_known(ui.ctx(), salt).x;
            // r18: the body is as wide as its controls, down to
            // DIALOG_MIN_WIDTH, not 480 for every dialog (window rule 1, size to content).
            let body_w = if known_w > 0. { known_w.max(DIALOG_MIN_WIDTH) } else { DIALOG_WIDTH }.min(room.x);
            // A window that does not fit the screen scrolls, and its Close may be on the part out of sight: it gets a cross in its
            // corner, which stays.
            let known = crate::theme::fit_known(ui.ctx(), salt);
            // Where the buttons beside the body are all in sight, Close or Cancel is among them and nothing is added.
            let beside = egui::Id::new(salt).with("ways-beside");
            // The cross goes when the body fits with it: a list in the body may be shorter in the smaller room, so a body that was
            // too tall seemed to fit, lost the cross, was too tall again, and flickered (Schedule Health, 26 Dec 2026).
            let crossed = egui::Id::new(salt).with("cross");
            let had = ui.ctx().data(|d| d.get_temp::<bool>(crossed)).unwrap_or(false);
            let fits = known.x <= room.x + 1. && known.y <= if had { room.y - CROSS } else { room.y } + 1.;
            let cross = !fits && !ui.ctx().data(|d| d.get_temp::<bool>(beside)).unwrap_or(false);
            ui.ctx().data_mut(|d| d.insert_temp(crossed, cross));
            let room = egui::vec2(body_w, if cross { room.y - CROSS } else { room.y });
            ui.set_max_width(room.x + standard_column(ui));
            if cross { ui.allocate_space(egui::vec2(0., CROSS - ui.spacing().item_spacing.y)); }
            column_start(ui, ui.max_rect().left() + room.x + COLUMN_GAP);
            crate::dialog_help::set_current(ui.ctx(), crate::dialog_help::current_topic(&dialog));
            // The controls scroll inside the room the window leaves (both ways, solid bars) and the button column stays beside
            // them where it is; the dialog never extends beyond the window (r13-uiwalk4; DESIGN-MEMORY "Dialogs lay out cleanly").
            // Window rule 8: the parts that fill (lines, right-aligned footers) reach the body's content width as measured
            // the frame before, the body's 3-point inner margin taken off, and claim none themselves.
            crate::kit::set_fill(ui, ui.max_rect().left() + 3., (known_w - 5.).max(0.));
            crate::theme::fit_scroll_both(ui, salt, room, |ui| {
            ui.scope(|ui| {
            // Window rule 8 for text: a note wraps at TEXT_MEASURE, never at the widest a dialog may be. Wrapping at
            // DIALOG_WIDTH made every dialog with a sentence in it 690 points wide whatever its controls (r18 walk: Spell
            // Check, Import Codes, Assign Step Template, Global Change). A wider control (a table, a path row) still widens the
            // body: it is drawn past this width and the body measures it. The width is fixed, not taken from the body as it
            // measured: fed back, a path row (its field the room, Browse after it) grew the body a little every frame.
            ui.set_min_width(DIALOG_MIN_WIDTH);
            // On a phone the room is the screen: what asks how wide it may be then fits, and nothing has to be pushed sideways.
            // The screen's room, not the width the window had a moment ago, which would hold a narrow one narrow.
            let across = if crate::kit::small(ui.ctx()) { TEXT_MEASURE.min(dialog_room(ui).x - 14.) } else { TEXT_MEASURE };
            crate::kit::window_edge(ui, across);
            ui.set_max_width(across);
            // Reading windows keep the full width (Help: its topic text at the text measure made it taller than the window and it
            // took 40 frames to settle in the r18 walk).
            if matches!(&dialog, Dialog::BaselineComparison { .. } | Dialog::Review { .. } | Dialog::Help(_)) { crate::kit::set_min_width(ui, DIALOG_WIDTH.min(room.x - 8.)); }
            if let Some(error)=&self.dialog_error {ui.colored_label(CRITICAL,told(error));crate::kit::rule(ui);}
            match &mut dialog {
                Dialog::ActivityNumbering { prefix, base, step } => {
                    crate::theme::heading(ui, "Auto-numbering Defaults");
                    text_field(ui, "Activity ID Prefix", prefix);
                    text_field(ui, "Activity ID Suffix", base);
                    text_field(ui, "Increment", step);
                    let (ok, cancel) = footer(ui, "Apply");
                    close = cancel;
                    if ok {
                        let numbering = sam_domain::workspace::ActivityNumbering { prefix: prefix.clone(), base: base.clone(), step: step.clone() };
                        outcome = Some(self.apply(Command::SetActivityNumbering { numbering }).map(|()| "Auto-numbering defaults updated".into()));
                    }
                }
                Dialog::ProjectFields { draft } => {let result=self.project_fields_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::ExternalRelationships { report } => {
                    crate::theme::heading(ui, "External Relationships");
                    ui.small(sam_commands::external_report::SCOPE);
                    if report.rows.is_empty() {
                        ui.label(tr("This project has no relationships to other projects."));
                    } else {
                        egui::ScrollArea::vertical().max_height(320.).show(ui, |ui| {
                            crate::layout::table_grid("external-relationships").striped(true).num_columns(7).show(ui, |ui| {
                                for head in ["Activity", "Peer", "Type", "Lag", "Status", "Peer early / late", "Dates from or reason"] {
                                    crate::theme::strong(ui, head);
                                }
                                ui.end_row();
                                for row in &report.rows {
                                    ui.label(&row.local_activity);
                                    ui.label(format!("{} ({}) {}/{}", row.peer_role, row.source_id, row.peer_project, row.peer_activity));
                                    ui.label(&row.relationship_type);
                                    // The lag in the Duration Format and the dates in the Dates format (fmtsweep).
                                    ui.label(crate::rate_display::hours_text(&row.lag_hours, None));
                                    ui.label(row.status);
                                    ui.label(match (&row.early, &row.late) { (Some(e), Some(l)) => format!("{} / {}", crate::rate_display::date(e), crate::rate_display::date(l)), _ => String::new() });
                                    ui.label(row.reason.clone().or_else(|| row.dates_from.map(|d| d.replace('_', " "))).unwrap_or_default());
                                    ui.end_row();
                                }
                            });
                        });
                    }
                    ui.add_space(crate::layout::SP_MD);
                    close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
                }
                Dialog::ProjectMustFinishBy { date } => {
                    crate::theme::heading(ui, "Must Finish By");
                    let finish = self.session.as_ref().and_then(|s| s.scheduled_finish()).unwrap_or_default().to_owned();
                    crate::kit::row(ui, |ui| {
                        let caption = ui.label(tr("Must Finish By"));
                        ui.add(crate::date_picker::DateEdit::new(date, crate::date_picker::Kind::DateTime).name("Must Finish By").width(240.).open_on(finish))
.labelled_by(caption.id);
                    });
                    ui.small(tr("YYYY-MM-DD HH:MM; leave blank to clear."));
                    if self.session.as_ref().is_some_and(|s| s.document().settings.calculation_rules.as_deref() != Some(sam_engine::compat::RULES)) {
                        ui.label(tr("This scheduling profile cannot calculate Must Finish By. Clear it to schedule with this profile."));
                    }
                    let (ok, cancel) = footer(ui, "Apply");
                    close = cancel;
                    if ok {
                        let value = if date.trim().is_empty() { None } else { Some(date.clone()) };
                        outcome = Some(self.apply(Command::SetProjectMustFinishBy { date: value }).map(|()| "Must Finish By updated".into()));
                    }
                }
                Dialog::DateConstraint(prompt) => match crate::date_constraint::show(ui, prompt) {
                    Some(true) => {
                        let applied = format!("{} constraint applied to {} (Review Changes shows it). F9 recalculates; F10 commits.", prompt.constraint(), prompt.activity);
                        outcome = Some(self.apply(prompt.command()).map(|()| applied));
                    }
                    Some(false) => {
                        close = true;
                        self.report(Ok(prompt.declined()));
                    }
                    None => {}
                },
                Dialog::ApplyActuals { date, shown, draft } => {let result=self.apply_actuals_body(ui,date,shown,draft);close=result.0;outcome=result.1;}
                Dialog::UpdateProgress { date, selected_only, ids, shown } => {
                    // The 25.12 release's window: update_progress_ui.rs.
                    (close, outcome) = self.update_progress_body(ui, date, selected_only, ids, shown);
                }
                Dialog::CustomizeDetails { pane, shown } => { close = self.customize_details_body(ui, *pane, shown); }
                Dialog::CollapseTo { level } => {
                    // Cancel, Apply and Help in the button column. Level 0 is "none chosen": OK then only closes.
                    crate::theme::heading(ui, "Collapse to");
                    // The Projects (EPS) and WBS trees fold their own bands.
                    let tree = matches!(self.view, crate::app::View::Projects | crate::app::View::Wbs);
                    let max_level = if tree { self.tree_levels() } else { self.rows.items.iter().filter(|r| r.group).map(|r| r.depth + 1).max().unwrap_or(1) };
                    *level = (*level).min(max_level.max(1));
                    let band = if self.view == crate::app::View::Projects { "EPS Level" } else { "WBS Level" };
                    let size = egui::vec2(89., 25.);
                    let (mut ok, mut apply) = (false, false);
                    crate::kit::beside(ui, |ui| {
                        crate::theme::group_box(ui, |ui| {
                            crate::kit::set_width(ui, 270.);
                            ui.set_min_height(110.);
                            let label = ui.label(tr("Collapse groups to"));
                            let shown = if *level == 0 { "Choose a level".to_owned() } else { format!("{band} {level}") };
                            egui::ComboBox::from_id_salt("collapse-grouping-level")
.selected_text(word(shown))
.width(crate::kit::within(ui, 219.))
.show_ui(ui, |ui| {
                                    for n in 1..=max_level { ui.selectable_value(level, n, format!("{band} {n}")); }
                                }).response.labelled_by(label.id);
                        });
                        ui.vertical(|ui| {
                            ok = side_button(ui, true, crate::theme::primary_button("OK").min_size(size)).clicked();
                            if side_button(ui, true, crate::kit::cmd("Cancel").min_size(size)).clicked() { close = true; }
                            apply = side_button(ui, *level > 0, crate::kit::cmd("Apply").min_size(size)).on_disabled_hover_text(tr("Choose a level to collapse to first.")).clicked();
                            crate::dialog_help::column_button(ui, "dlg-layouts", size);
                        });
                    });
                    crate::dialog_help::topic_text(ui, "dlg-layouts");
                    ok |= crate::dialogs::enter_pressed(ui);
                    if (ok || apply) && *level > 0 && tree {
                        self.fold_tree_to(*level);
                        crate::planner_table::request_fold(ui.ctx(), self.view, *level);
                    } else if (ok || apply) && *level > 0 {
                        self.collapsed_activity_groups = self.rows.items.iter()
.filter(|r| r.group && r.depth + 1 >= *level).map(|r| r.id.clone()).collect();
                        self.refresh_layout();
                    }
                    close |= ok;
                }
                Dialog::CopyActivityOptions {draft} => {let (cancel,next,result)=self.copy_options_body(ui,draft);close=cancel;replacement=next;outcome=result;}
                Dialog::RenumberActivities {draft} => {let (cancel,next,result)=self.renumber_activities_body(ui,draft);close=cancel;replacement=next;outcome=result;}
                Dialog::DuplicateActivityIds {draft} => {let (cancel,result)=self.duplicate_activity_ids_body(ui,draft);close=cancel;outcome=result;}
                Dialog::ProjectChecker(draft) => {
                    let (cancel, result) = self.project_checker_body(ui, draft);
                    close = cancel;
                    outcome = result;
                }
                Dialog::CheckSchedule {draft} => {
                    let (cancel, next, result) = self.check_schedule_body(ui, draft);
                    close=cancel; replacement=next; outcome=result;
                }
                Dialog::CheckScheduleReport {path,text} => {
                    crate::theme::heading(ui, "Check Schedule Report"); ui.label(path.as_str());
                    egui::ScrollArea::both().max_height(440.).show(ui,|ui| { ui.monospace(told(text.as_str())); });
                    if crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked() { close=true; }
                }
                Dialog::ActivityFields {manager} => {let result=self.udf_manager_body(ui,manager);close=result.0;outcome=result.1;}
                Dialog::ActivityField {draft} => {let result=self.udf_editor_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::ActivityCodeAssignment {draft} => {let result=self.code_assignment_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::ActivityCodes {manager} => {
                    let result=self.activity_codes_body(ui,manager);close=result.0;outcome=result.1;
                    // Global and EPS: the shared server's company codes, or standalone the workspace's own.
                    if manager.open_company {
                        close=true;
                        if self.lan.active() { replacement=Some(Dialog::CompanyCodes(crate::company_codes_ui::Shared::new(self.lan.target().0))); }
                        else { self.open_global_dictionary(crate::global_dictionary_window::Kind::ActivityCodes); }
                    }
                }
                Dialog::AssignmentCodes {manager} => {let result=self.assignment_codes_body(ui,manager);close=result.0;outcome=result.1;}
                Dialog::EnterpriseCodes {manager} => {let result=self.enterprise_codes_body(ui,manager);close=result.0;outcome=result.1;}
                Dialog::Review {preview,done,follow,shared,..} => {let result=self.review_body(ui,preview,done,follow,*shared);close=result.0;outcome=result.1;}
                Dialog::FindReplace {draft} => {let result=self.find_replace_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::StepTemplates {state} => {let result=self.step_templates_body(ui,state);close=result.0;outcome=result.1;}
                Dialog::Find {draft} => {let result=self.find_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::SpellCheck {draft} => {let result=self.spell_check_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::GlobalNames {draft} => {let result=self.global_names_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::GlobalChangeFile {draft} => {let result=self.pcf_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::Roles {manager} => {let result=self.roles_body(ui,manager);close=result.0;outcome=result.1;}
                Dialog::CostAccounts {manager} => {let result=self.cost_accounts_body(ui,manager);close=result.0;outcome=result.1;}
                Dialog::ExpenseCategories {manager} => {let result=self.expense_categories_body(ui,manager);close=result.0;outcome=result.1;}
                Dialog::Finance {manager} => {let result=self.finance_body(ui,manager);close=result.0;outcome=result.1;}
                Dialog::Summarize {draft} => {let result=self.summarize_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::SummarizeAll {draft} => {let result=self.summarize_all_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::TopDown {draft} => {let result=self.top_down_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::Tracking {draft} => {let result=self.tracking_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::Expense {draft} => {let result=self.expense_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::ExpenseReport {report,path} => {let result=self.expense_report_body(ui,report,path);close=result.0;outcome=result.1;}
                Dialog::RemoveExpense {id,name} => {
                    crate::theme::heading(ui, "Remove Activity Expense");
                    ui.label(trs(format!("Remove {id}: {name}?")));
                    ui.label(tr("This removes the whole expense. Undo restores it; Commit saves the removal."));
                    crate::kit::row(ui, |ui| {
                        if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Remove expense"), crate::kit::cmd("Remove expense")).clicked() {outcome=Some(self.apply(Command::RemoveExpense{id:id.clone()}).map(|()|"Expense removed; Commit saves".into()));}
                        close=crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
                    });
                }
                Dialog::Performance {draft} => {let result=self.performance_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::EarnedCost {report,path,schedule,schedule_view,schedule_path,wbs_schedule,wbs_view,wbs_subtree,wbs_path} => {let result=self.earned_cost_body(ui,report,path,schedule,schedule_view,schedule_path,wbs_schedule,wbs_view,wbs_subtree,wbs_path);close=result.0;outcome=result.1;}
                Dialog::PlannedValue {report,path,view} => {let result=self.planned_value_body(ui,report,path,view);close=result.0;outcome=result.1;}
                Dialog::Layouts {draft} => {
                    let result=self.layouts_body(ui,draft);close=result.0;outcome=result.1;
                    // Its Filters... button opens the standard Filters window in its place.
                    if ctx.data_mut(|d| d.remove_temp::<bool>(crate::layouts::open_filters_id())).unwrap_or(false) {
                        replacement = self.filters_dialog();
                    }
                }
                Dialog::ViewBars { draft } => { let r = self.view_dialog_body(ui, crate::view_dialogs::Which::Bars, draft); close = r.0; outcome = r.1; }
                Dialog::ViewTimeScale { draft } => { let r = self.view_dialog_body(ui, crate::view_dialogs::Which::TimeScale, draft); close = r.0; outcome = r.1; }
                Dialog::ViewTableFont { draft } => { let r = self.view_dialog_body(ui, crate::view_dialogs::Which::TableFont, draft); close = r.0; outcome = r.1; }
                Dialog::Columns { draft } => { let r = self.columns_body(ui, draft); close = r.0; outcome = r.1; }
                Dialog::Filters { draft } => {
                    let r = self.filters_body(ui, draft);
                    close = r.0;
                    outcome = r.1;
                    // New... and Modify... open the standard Filter window in its place.
                    if draft.edit.is_some() && !close { replacement = Some(Dialog::FilterEdit { draft: draft.clone() }); }
                }
                Dialog::FilterEdit { draft } => {
                    let r = self.filter_edit_body(ui, draft);
                    if r.0.is_some() { replacement = r.0; }
                    outcome = r.1;
                }
                Dialog::Print {setup,path} => {let result=self.print_body(ui,setup,path);close=result.0;outcome=result.1;}
                Dialog::PageSetup { draft } => { let (c, next, result) = self.page_setup_body(ui, draft); close = c; replacement = next; outcome = result; }
                Dialog::PrintPreview { state } => { let (c, next, result) = self.print_preview_body(ui, state); close = c; replacement = next; outcome = result; }
                Dialog::PlannerLayouts(panel) => { close = panel.show(self, ui, ctx); }
                Dialog::PlannerPrint { view, layout } => {
                    crate::theme::heading(ui, format!("Print Preview · {}", view.label()));
                    if self.planner_profiles.review_controls(ui, ctx) { return; }
                    crate::planner_print::page_setup(ui, &mut layout.page);
                    let selection = self.planner_profiles.shown(*view).map(|(selection, _)| selection.clone());
                    if let Some(selection) = selection && ui.add(crate::kit::cmd("Preview Save Page Settings to Layout")).clicked() {
                        self.planner_profiles.preview(ctx, selection.scope, sam_domain::planner_profiles::Change::SaveLayout {
                            view: *view, name: selection.name, layout: (**layout).clone(), replace: true,
                        });
                    }
                    close = crate::planner_print::print_controls(self, ui, *view, &layout.page, layout)
                        || crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
                }
                Dialog::ActivityReport {path} => {let result=self.activity_report_body(ui,path);close=result.0;outcome=result.1;}
                Dialog::ReportWizard {draft} => {let result=self.report_wizard_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::ReportBatches {draft} => {let result=self.report_batches_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::Website {draft} => {let result=self.website_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::NewActivityWizard {draft} => {let result=self.new_activity_wizard_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::Baselines {draft} => { let result=self.maintain_baselines_body(ui,draft); close=result.0; outcome=result.1; if let Some(id)=draft.planned_value_requested.take() { replacement=self.planned_value_dialog(&id); } }
                Dialog::AssignBaselines {slots,picking,summaries} => { let result=self.assign_baselines_body(ui,slots,picking,summaries); close=result.0; outcome=result.1; }
                Dialog::BaselineComparison {slot,report,path,view} => { let result=self.comparison_body(ui,slot,report,path,view); close=result.0; outcome=result.1; }
                Dialog::Leveling {draft}=>{let result=self.leveling_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::GroupLevel(draft) => {
                    (close, outcome) = draft.show(self, ui);
                }
                Dialog::PrimaryResource {draft} => {
                    let(command,cancel)=crate::primary_resource_ui::form(ui,draft);close=cancel;
                    if let Some(command)=command {outcome=Some(self.apply(command).map(|()|"Primary resource applied. Commit saves the project.".into()));}
                }
                Dialog::Resource {draft} => {
                    let(command,cancel)=crate::resources::form(ui,draft); close=cancel;
                    let renamed=draft.existing && draft.id!=draft.original;
                    if renamed && let Some(command)=command {
                        // A new Resource ID: the rename and the name and type edit, as one Review and one Undo.
                        let rename=Command::RenameResource {id:draft.original.clone(),new_id:draft.id.clone()};
                        outcome=Some(self.review_resource_changes(vec![rename,command]).map(|()|"Resource ID change ready: confirm it in Review Changes; every record naming the resource follows.".into()));
                    } else if let Some(command)=command {
                        let unchanged=self.session.as_ref().is_some_and(|s|s.document().resource_directory.iter().any(|r|r.id==draft.id && r.name==draft.name && r.resource_type==draft.resource_type)) && draft.existing;
                        outcome=Some(self.apply(command).map(|()|{self.selected_resource=draft.id.clone(); if unchanged {"No changes".into()}else{"Resource applied. Commit saves the project.".into()}}));
                    }
                }
                Dialog::ResourceCapacity {resource_id,enabled,value} => {
                    let(command,cancel)=crate::resource_usage::capacity_form(ui,resource_id,enabled,value);close=cancel;
                    if let Some(command)=command {outcome=Some(self.apply(command).map(|()|"Capacity applied. Remaining Usage recalculates from current inputs; Commit saves.".into()));}
                }
                Dialog::Material { draft } => {
                    let (command, cancel) = crate::material_ui::form(ui, draft);
                    close = cancel;
                    if let Some(command) = command {
                        outcome = Some(command.and_then(|command| self.apply(command))
.map(|()| "Material change ready to review.".into()));
                    }
                }
                Dialog::ResourceShifts {draft} => {
                    let(command,cancel)=crate::resource_shifts_ui::form(ui,draft);close=cancel;
                    if let Some(command)=command {
                        // A pick from the workspace's Global Resource Shifts is copied into the project's catalog first.
                        // The copy and the shift are one change (edit_rules.rs rule 2).
                        let adopted=if matches!(command,Command::SetResourceShift{..}) {draft.adoption()} else {None};
                        outcome=Some(self.apply_all(adopted.into_iter().chain([command]).collect()).map(|()|"Shift applied. Level Resources uses each shift period's Max Units/Time; Commit saves.".into()));
                        // The grid shows the catalog as it stands after the change.
                        if let Some(s)=&self.session {draft.shifts=sam_domain::shifts::catalog(s.document());}
                    }
                }
                Dialog::ResourceUsage {report,selected} => {close=self.show_resource_usage(ui,report,selected);}
                Dialog::UsageGrid {state} => {close=self.show_usage_grid(ui,state);}
                Dialog::UsageProfile {state} => {
                    close=self.show_usage_profile(ui,state);
                    if state.want_options {
                        let origin = if self.lan.active() { Some(self.lan.target().0) } else { None };
                        replacement = Some(Dialog::UserPreferences(crate::preferences_ui::UserPreferences::role_profile_options(origin)));
                    }
                }
                Dialog::CurveDictionary {manager} => {let result=self.curve_dictionary_body(ui,manager);close=result.0;outcome=result.1;}
                Dialog::Costs {draft} => {
                    let(command,cancel)=self.cost_dialog(ui,draft);close=cancel;
                    if let Some(command)=command {outcome=Some(self.apply(command).map(|()|if draft.dated_report.is_some() {"Actual cost applied. Reopen Costs for current dated estimates; Commit saves.".into()} else {"Cost input applied. Run Schedule for flat estimates; Commit saves.".into()}));}
                }
                Dialog::DatedPrices {draft} => {
                    let(command,cancel)=crate::dated_costs::form(ui,draft);close=cancel;
                    if let Some(command)=command {outcome=Some(self.apply(command).map(|()|"Dated prices applied. Reopen assignment Costs for current estimates; Commit saves.".into()));}
                }
                Dialog::AssignmentDistribution { draft } => {
                    let (command, cancel) = crate::assignment_distribution::form(ui, draft);
                    close = cancel;
                    if let Some(command) = command {
                        outcome = Some(command.and_then(|command| self.apply(command))
.map(|()| "Assignment distribution ready to review.".into()));
                    }
                }
                Dialog::AssignmentPricing {draft} => {
                    let (commands,cancel)=crate::assignment_pricing::form(ui,draft);close=cancel;
                    if !commands.is_empty() {
                        outcome=Some(self.review_resource_changes(commands)
.map(|()| "Assignment pricing ready to review.".into()));
                    }
                }
                Dialog::AssignmentFixedRate {activity_id,resource_id,enabled,rate,drives} => {
                    let work_type=self.session.as_ref().and_then(|s|s.document().input.activities.iter().find(|a|a.id==*activity_id))
.map(crate::activity_work_type::WorkType::for_activity);
                    let resource=work_type==Some(crate::activity_work_type::WorkType::Resource);
                    let synchronizes=work_type==Some(crate::activity_work_type::WorkType::TaskRate);
                    crate::theme::heading(ui, if synchronizes {"Fixed Rate"} else {"Fixed Rate Scenario"});
                    ui.label(trs(format!("Activity {activity_id} / Resource {resource_id}")));
                    ui.label(if synchronizes {tr("Setting this rate updates planned and remaining units at the current duration.")} else if resource {tr("Saved fixed rate drives the bounded Resource Dependent Schedule and isolated date preview.")} else {tr("Saved input for the separate-resource date preview. Task Dependent Schedule still derives rates from duration.")});
                    ui.checkbox(enabled,tr("Store an explicit fixed rate"));
                    if resource {
                        ui.checkbox(drives,tr("This assignment drives the activity dates")).on_hover_text(tr("A driving assignment sets the activity start and finish from its own calendar window. A nondriving assignment is scheduled inside those dates at a derived rate. At least one assignment must drive."));
                    }
                    let label=ui.label(tr("Fixed units/time (h/h)"));
                    ui.add_enabled(*enabled,egui::TextEdit::singleline(rate)).labelled_by(label.id);
                    ui.small(if synchronizes {
                        tr("Enter a positive decimal such as 1.50. Schedule requires a rate for every assignment. Commit saves the change.")
                    } else {
                        tr("Positive decimal, for example 1.50. Clear the checkbox to remove the rate. Units, duration and activity type stay unchanged. Commit saves the change.")
                    });
                    crate::kit::rule(ui);
                    crate::kit::row(ui, |ui| {
                        if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Apply"), crate::kit::cmd("Apply")).clicked() {
                            let choice=enabled.then(||rate.clone());
                            let unchanged=self.session.as_ref().is_some_and(|s|s.document().input.activities.iter().filter(|a|a.id==*activity_id).flat_map(|a|&a.resources).any(|v|sam_domain::assignments::ResourceAssignment::read(v).is_ok_and(|r|r.resource_id==*resource_id && r.fixed_units_per_hour==choice && v.get("fixed_units_per_hour").is_some()==choice.is_some())));
                            let was_driving=self.session.as_ref().map_or(true,|s|s.document().input.activities.iter().filter(|a|a.id==*activity_id).flat_map(|a|&a.resources).any(|v|sam_domain::assignments::ResourceAssignment::read(v).is_ok_and(|r|r.resource_id==*resource_id && r.drives_activity)));
                            let driving=if resource && *drives!=was_driving {self.apply(Command::SetAssignmentDriving {activity_id:activity_id.clone(),resource_id:resource_id.clone(),drives_activity:*drives})} else {Ok(())};
                            if driving.is_err() {outcome=Some(driving.map(|()|String::new()));} else {
                            outcome=Some(self.apply(Command::SetAssignmentFixedRate {activity_id:activity_id.clone(),resource_id:resource_id.clone(),units_per_hour:choice}).map(|()|if synchronizes {"Fixed rate settings applied. Commit saves the project.".into()} else if unchanged {"No changes".into()} else if resource {"Fixed rate applied. Run Schedule to restore results; Preview Dates uses current rates. Commit saves the project.".into()} else {"Fixed scenario rate applied. Run Schedule to restore results; Preview Dates uses current rates. Commit saves the project.".into()}));}
                        }
                        close=crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
                    });
                }
                Dialog::SavedResourcePreview {report} => {
                    crate::theme::heading(ui, "Resource Date Scenario");
                    let current=self.session.as_ref().and_then(|s|serde_json::to_vec(s.document()).ok()).is_some_and(|bytes|sam_domain::sha256(&bytes)==report.document_sha256);
                    if !current {
                        ui.colored_label(CRITICAL,tr("Inputs changed. Close and run Preview Dates again; previous dates are hidden."));
                    } else {
                        let p=&report.preview;
                        ui.label(trs(format!("Activity {} / Data Date {}",p.activity_id,crate::gantt::display_date_time(&p.data_date,false))));
                        let resource=self.session.as_ref().is_some_and(|s|s.document().input.activities.iter().any(|a|a.id==p.activity_id && a.activity_type=="resource_dependent"));
                        ui.label(if resource {tr("Resource Dependent with Fixed Units/Time. This is a separate date estimate from the current inputs, not the project Schedule. Commit saves the inputs; a preview changes nothing.")} else {tr("Resource Dependent with Fixed Units/Time, as a what-if. Uses the current inputs; Commit saves them. Activity type and duration stay unchanged. Rate edits clear Schedule results; rerun Schedule to restore them. Task Dependent Schedule derives allocations from duration.")});
                        egui::ScrollArea::vertical().id_salt("resource-preview-windows").max_height(240.).show(ui,|ui| { for row in &p.assignment_windows {
                            crate::kit::rule(ui);
                            crate::theme::strong(ui, trs(format!("{} / calendar {} / {}",row.resource_id,row.calendar_id,crate::rate_display::units_per_time(&row.units_per_hour))));
                            ui.label(trs(format!("Start: {}",crate::gantt::display_date_time(&row.start,false))));
                            ui.label(trs(format!("Planned: {} of work; finish {}",crate::rate_display::units_number(&row.planned_work_hours),crate::gantt::display_date_time(&row.planned_finish,false))));
                            ui.label(trs(format!("Remaining: {} of work; finish {}",crate::rate_display::units_number(&row.remaining_work_hours),crate::gantt::display_date_time(&row.remaining_finish,false))));
                        }});
                        crate::kit::rule(ui);
                        ui.small(tr("Each resource uses its own calendar and every assignment drives. Lag, late dates, float, constraints, progress, costs and leveling are not included, nor are other activities."));
                    }
                    close=crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
                }
                Dialog::Assignment {draft} => {
                    let(command,cancel)=crate::assignments::form(ui,draft);close=cancel;
                    if let Some(command)=command {
                        let hours=draft.hours().unwrap_or_default();
                        let unchanged=draft.existing && self.session.as_ref().is_some_and(|s|s.document().input.activities.iter().filter(|a|a.id==draft.activity_id).flat_map(|a|&a.resources).any(|v|sam_domain::assignments::ResourceAssignment::read(v).is_ok_and(|r|r.resource_id==draft.resource_id && r.planned_units_hours==hours.0 && r.remaining_units_hours==hours.1)));
                        outcome=Some(self.apply(command).map(|()|{self.selected_assignment=format!("{}\n{}",draft.activity_id,draft.resource_id); if unchanged {"No changes".into()} else {"Assignment applied. Run Schedule to refresh rates and dates; Commit saves the project.".into()}}));
                    }
                }
                Dialog::RemoveAssignment {activity_id,resource_id} => {
                    if let Some(cost)=self.session.as_ref().and_then(|s|s.document().input.activities.iter().find(|a|a.id==*activity_id)).and_then(|a|a.resources.iter().find_map(|v|sam_domain::assignments::ResourceAssignment::read(v).ok().filter(|r|r.resource_id==*resource_id))).and_then(|r|r.actual_cost){ui.label(trs(format!("Its historical actual cost ({}) is removed too; Undo restores it.",crate::rate_display::money(&cost.currency,&cost.amount))));}
                    crate::theme::heading(ui, "Remove Assignment");ui.label(trs(format!("Remove {resource_id} from {activity_id}? The resource directory entry remains.")));
                    if let Some(actual) = self.session.as_ref().and_then(|s|s.document().input.activities.iter().find(|a|a.id==*activity_id)).and_then(|a|a.resources.iter().filter_map(|v|sam_domain::assignments::ResourceAssignment::read(v).ok()).find(|r|r.resource_id==*resource_id)).and_then(|r|r.actual_units_hours) {
                        ui.label(trs(format!("Its Actual Units ({}) are removed too; Undo restores them.", crate::rate_display::units(&actual))));
                    }
                    ui.small(tr("Commit saves the removal. Run Schedule again after removing all assignments."));
                    if ui.add(crate::kit::cmd("Remove")).clicked(){let recalc=crate::rate_display::assignment_calculations().resource_assignments==sam_domain::user_preferences::AssignmentRecalc::Recalculate;let command=if recalc{Command::EditAssignmentWithPreferences{edit:sam_commands::assignment_preferences::Edit::Remove{activity_id:activity_id.clone(),resource_id:resource_id.clone(),resource_assignments:sam_domain::user_preferences::AssignmentRecalc::Recalculate}}}else{Command::RemoveResourceAssignment{activity_id:activity_id.clone(),resource_id:resource_id.clone()}};outcome=Some(self.apply(command).map(|()|"Assignment removed. Commit saves the project.".into()));}
                    close=crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked();
                }
                Dialog::RecalculateAssignmentCosts {synchronize} => {
                    // The 25.12 release's window: the
                    // Recalculation options box with its one check box, and Close and Recalculate (Help is every dialog's own).
                    crate::theme::heading(ui, "Recalculate Assignment Costs");
                    crate::kit::beside(ui, |ui| {
                        crate::layout::group_frame(ui).show(ui, |ui| {
                            crate::kit::set_min_width(ui, 460.);
                            crate::theme::strong(ui, tr("Recalculation options"));
                            ui.checkbox(synchronize,tr("Synchronize Overtime Factor while recalculating cost"));
                        });
                    });
                    // Close and Recalculate head the dialog frame's column, where the frame's Help follows them (the standard behaviour:
                    close = column_button(ui, crate::kit::cmd("Close")).clicked();
                    if column_button(ui, crate::kit::cmd("Recalculate")).clicked() {
                        outcome=Some(self.apply(Command::RecalculateAssignmentCosts{synchronize_overtime_factor:*synchronize}).map(|()|sam_domain::cost_recalc::DONE_MESSAGE.into()));
                    }
                }
                Dialog::DeleteResource {id} => {
                    crate::theme::heading(ui, "Delete Resource"); ui.label(trs(format!("Delete resource {id}?")));
                    ui.label(tr("Undo can restore this edit before closing the project. Earlier saved versions remain recoverable in History."));
                    if ui.add(crate::kit::cmd("Delete")).clicked(){outcome=Some(self.apply(Command::DeleteResource{id:id.clone()}).map(|()|"Resource deleted. Commit saves the project.".into()));}
                    // Merge selected resource with its parent (UI-03): move its assignments and role links to
                    // another resource, the parent listed first, then delete it.
                    let merge = self.session.as_ref().and_then(|s| {
                        let doc = s.document();
                        let parent = doc.resource_directory.iter().find(|r| r.id == *id).and_then(|r| r.parent_id.clone());
                        let mut others = crate::replacement_ui::choices(doc.resource_directory.iter().map(|r| (r.id.as_str(), r.name.as_str())), id);
                        if let Some(i) = parent.and_then(|p| others.iter().position(|(o, _)| *o == p)) {
                            let row = others.remove(i);
                            others.insert(0, row);
                        }
                        crate::replacement_ui::picker(ui, "resource", "Merge into another resource, then delete it", "Merge and delete resource", &others,
                            |to| sam_commands::replacement::resource(doc, id, to),
                            |to, _| Command::MergeResource { from_resource_id: id.clone(), to_resource_id: to.to_string() })
                    });
                    if let Some(c) = merge {outcome=Some(self.apply(c).map(|()|"Resource merge ready. Review it, then Commit saves the project.".into()));}
                    if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked(){close=true;}
                }

                Dialog::Progress {draft} => {
                    let(command,cancel)=crate::progress_dialog::show(ui,draft); close=cancel;
                    if let Some(command)=command {
                        let assigned=matches!(command, Command::AssignedActivityProgress {..});
                        let data_date=self.session.as_ref().map(|s|s.document().input.project.data_date.clone()).unwrap_or_default();
                        outcome=Some(self.apply(command).map(|()|if assigned {"Assignment progress applied. F9 checks sequence and recalculates; F10 commits.".into()}else{"Progress applied. F9 recalculates; F10 commits.".into()}).map_err(|e|crate::progress_dialog::explain_data_date(e,&data_date)));
                    }
                },
                Dialog::AssignResourceCalendar {resource_id,calendar_id} => {
                    crate::theme::heading(ui, "Select Resource Calendar");
                    ui.label(trs(format!("Resource: {resource_id}")));
                    if let Some(s)=&self.session {
                        crate::layout::form_grid("assign-resource-calendar").show(ui, |ui| {
                            let label=ui.label(tr("Resource Calendar"));
                            egui::ComboBox::from_id_salt("resource-calendar-choice").selected_text(told(if calendar_id.is_empty(){"Not assigned".to_owned()}else{sam_domain::calendars::display_label(&s.document().input,calendar_id)})).width(310.).show_ui(ui,|ui| {
                                ui.selectable_value(calendar_id,String::new(),tr("Not assigned"));
                                let keep=calendar_id.clone();for c in s.document().input.calendars().filter(|c|crate::calendar_dialog::serves_resources(c)||keep==c.id) {ui.selectable_value(calendar_id,c.id.clone(),sam_domain::calendars::display_label(&s.document().input,&c.id));}
                            }).response.labelled_by(label.id);
                            ui.end_row();
                        });
                    }
                    ui.small(told(crate::resources::CALENDAR_NOTICE));
                    let(ok,cancel)=footer(ui,"Select");close=cancel;
                    if ok {outcome=Some(self.apply(Command::AssignResourceCalendar{resource_id:resource_id.clone(),calendar_id:(!calendar_id.is_empty()).then(||calendar_id.clone())}).map(|()|"Resource calendar applied. F9 recalculates; F10 commits.".into()));}
                }
                Dialog::AssignCalendar {activity_id,calendar_id} => {
                    crate::theme::heading(ui, "Select Activity Calendar");
                    ui.label(trs(format!("Activity: {activity_id}")));
                    if let Some(s)=&self.session {
                        crate::layout::form_grid("assign-calendar").show(ui, |ui| {
                            let keep=calendar_id.clone();choose_named(ui,"Activity Calendar",calendar_id,s.document().input.calendars().filter(|c|crate::calendar_dialog::serves_activities(c)||keep==c.id).map(|c|(c.id.clone(),sam_domain::calendars::display_label(&s.document().input,&c.id))));
                        });
                    }
                    let(ok,cancel)=footer(ui,"Select");close=cancel;
                    if ok {outcome=Some(self.apply(Command::AssignActivityCalendar{activity_id:activity_id.clone(),calendar_id:calendar_id.clone()}).map(|()|"Calendar assigned. F9 recalculates; F10 commits.".into()));}
                }
                Dialog::AssignWbs {activity_id,wbs} => {
                    crate::theme::heading(ui, "Select WBS");
                    ui.label(trs(format!("Activity: {activity_id}")));
                    let current = self.session.as_ref().and_then(|s| s.document().input.activities.iter().find(|a| a.id == *activity_id).cloned());
                    if let Some(s)=&self.session {
                        crate::layout::form_grid("assign-wbs").show(ui, |ui| {
                            choose(ui,"WBS",wbs,s.document().wbs_names.iter().map(|(k,v)|(k.clone(),v.clone())));
                        });
                    }
                    let(ok,cancel)=footer(ui,"Select");close=cancel;
                    if ok {
                        outcome=Some(match (current, self.session.as_ref().map(|s| s.document().clone())) {
                            (Some(a), Some(d)) => {
                                let mut form = crate::activity_details_tabs::form_of(&d, &a);
                                form.wbs = wbs.clone();
                                let original = Some((a.activity_type.clone(), a.duration_type.clone(), a.percent_complete_type.clone(), a.calendar.clone()));
                                self.apply_activity_form(form, original)
                            }
                            _ => Err("Select an existing activity".into()),
                        });
                    }
                }
                Dialog::Calendar {calendar,adding,copy,compat}=>{
                    let doc=self.session.as_ref().map(|s|s.document());
                    let Some(doc)=doc else {close=true;return;};
                    let(command,cancel)=crate::calendar_dialog::show(ui,calendar,doc.source_xer.is_some(),adding,doc,copy,compat);
                    close=cancel;
                    if let Some(cmd)=compat.launch.take() {close=true;self.run(cmd,ctx);}
                    if let Some(command)=command {outcome=Some(self.apply(command).map(|()|"Calendar applied. F9 recalculates; F10 commits.".into()));}
                },
                Dialog::GlobalCalendars(draft) => {let result=self.global_calendars_body(ui,draft);close=result.0;outcome=result.1;}
                Dialog::NewProject {wizard}=>{
                    let result = wizard.show(self, ui, ctx);
                    close = result.0;
                    outcome = result.1;
                    action = result.2;
                },
                Dialog::ReviewNewProject(preview) => {
                    crate::theme::heading(ui, "Review New Project");
                    ui.label(format!("{} · {}", preview.project, preview.name));
                    ui.label(preview.destination.display().to_string());
                    ui.label(trs(format!("Workspace root")));
                    ui.label(trs(format!("Planned Start {} · Data Date {}", crate::gantt::display_date_time(&preview.planned_start, false), crate::gantt::display_date_time(&preview.data_date, false))));
                    ui.label(trs(format!("Calendar {} · source rules", sam_domain::calendars::display_name(&preview.calendar))));
                    let options = serde_json::to_value(&preview.settings).unwrap_or_default();
                    egui::ScrollArea::vertical().max_height(220.).show(ui, |ui| {
                        for (key, caption) in sam_commands::schedule_options::LABELS {
                            ui.label(format!("{caption} · {}", sam_commands::schedule_options::value_words(key, &options[key])));
                        }
                    });
                    if let Some(calculation) = &preview.calculation {
                        crate::theme::strong(ui, tr("Calculated Dates"));
                        egui::ScrollArea::vertical().id_salt("new-project-dates").max_height(140.)
.show_rows(ui, 20., calculation.activities.len(), |ui, rows| {
                                for row in &calculation.activities[rows] {
                                    let start = row.values.get("early_start_date").map_or_else(String::new, |d| crate::rate_display::date(d));
                                    let finish = row.values.get("early_end_date").map_or_else(String::new, |d| crate::rate_display::date(d));
                                    ui.label(format!("{} · {start} · {finish}", row.key.activity));
                                }
                            });
                    }
                    let (commit, cancel) = footer(ui, "Commit New Project");
                    close = cancel;
                    if cancel { self.pending = None; }
                    if commit {
                        let result = self.commit_new_project(&preview.preview_sha256);
                        if result.is_ok() { action = self.pending.take(); action_approved = true; close = true; }
                        outcome = Some(result);
                    }
                },
                Dialog::Project {name,start,date}=>{
                    crate::theme::heading(ui, "Project Details");crate::layout::form_grid("edit-project").show(ui,|ui|{text(ui,"Project Name",name,"");date_text(ui,"Planned Start",start,crate::date_picker::Kind::DateTime);date_text(ui,"Data Date",date,crate::date_picker::Kind::DateTime);});
                    ui.small(tr("The Data Date sets where remaining work starts and must not be before the Planned Start or any actual date."));
                    let(ok,cancel)=footer(ui,"Apply");close=cancel;if ok{outcome=Some(self.apply(Command::ProjectDetails {name:name.clone(),planned_start:start.clone(),data_date:date.clone()}).map(|()|"Project details updated".into()));}
                },
                Dialog::OpenProject=>{
                    crate::theme::heading(ui, "Open Project");crate::kit::rule(ui);
                    // The standard Open Project: the portfolio shown in an edit with a "..." button that opens Select A Portfolio
                    // (STRUCTURE-002 filter), a Display menu, the projects in a grid under their EPS bands, and
                    // Open, Users..., Help and Cancel.
                    let portfolio_name = self.store.as_ref().and_then(|s| s.portfolio_listing().ok())
.and_then(|l| self.portfolio_filter.as_ref().and_then(|(id, _)| l.portfolios.iter().find(|p| &p.id == id).map(|p| p.name.clone())))
.unwrap_or_else(|| "All Projects".into());
                    crate::kit::row(ui, |ui| {
                        ui.label(tr("Portfolio"));
                        let mut shown = portfolio_name.clone();
                        ui.add(egui::TextEdit::singleline(&mut shown).desired_width(crate::kit::within(ui, crate::layout::W_LONG)).interactive(false)).widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Portfolio")));
                        if ui.add(crate::kit::cmd("Choose\u{2026}")).on_hover_text(tr("Choose which portfolio of projects to list")).clicked() {
                            replacement = Some(Dialog::SelectPortfolio(Box::new(crate::portfolio_select_ui::SelectPortfolio::from_open())));
                        }
                        ui.menu_button(tr("Display"), |ui| {
                            if ui.add(crate::kit::cmd("Refresh")).clicked() {
                                if let Err(e) = self.refresh_projects() { self.dialog_error = Some(e); }
                                ui.close();
                            }
                            if ui.add_enabled(self.portfolio_filter.is_some(), crate::kit::cmd("Show All Projects")).clicked() {
                                self.portfolio_filter = None;
                                if let Err(e) = self.refresh_projects() { self.dialog_error = Some(e); }
                                ui.close();
                            }
                        });
                    });
                    // Labelled as User Preferences > Application > Grouping and Sorting says (Show ID / Code, Show Name /
                    let bands = crate::rate_display::application();
                    let selected_key = egui::Id::new("open-project-selected");
                    let mut selected: Option<String> = ui.data(|d| d.get_temp(selected_key));
                    let order: Vec<String> = self.projects.items.iter().filter(|r| !r.group).map(|r| r.id.clone()).collect();
                    if selected.as_ref().is_none_or(|id| !order.contains(id)) {
                        selected = order.iter().find(|id| **id == self.selected_project).or(order.first()).cloned();
                    }
                    // Arrow keys move the selection, as in the standard grid; Enter opens it.
                    let (down, up) = ui.input(|i| (i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::ArrowUp)));
                    if (down || up) && !order.is_empty() {
                        let at = selected.as_ref().and_then(|id| order.iter().position(|o| o == id));
                        let next = match (at, down) { (None, _) => 0, (Some(i), true) => (i + 1).min(order.len() - 1), (Some(i), false) => i.saturating_sub(1) };
                        selected = Some(order[next].clone());
                    }
                    let mut open_id: Option<String> = None;
                    // The project's Status (the standard Project Status column), read once per opening from each project's record.
                    let status_key = egui::Id::new("open-project-status");
                    let statuses: std::collections::BTreeMap<String, String> = match ui.data(|d| d.get_temp::<std::collections::BTreeMap<String, String>>(status_key)) {
                        Some(found) => found,
                        None => {
                            let read: std::collections::BTreeMap<String, String> = self.store.as_ref().map(|store| {
                                order.iter().filter_map(|id| store.load(id).ok().map(|r| (id.clone(), sam_domain::project_record::effective(&r.state.document).status.label().to_owned()))).collect()
                            }).unwrap_or_default();
                            ui.data_mut(|d| d.insert_temp(status_key, read.clone()));
                            read
                        }
                    };
                    // One grid component draws the list (file_grid): the whole row is the selection, EPS bands span the width,
                    // and an empty list says why (r13-uiwalk).
                    let mut lines: Vec<crate::file_grid::Line> = Vec::new();
                    let mut line_ids: Vec<Option<String>> = Vec::new();
                    for row in self.projects.items.iter() {
                        if row.group {
                            let label = match (bands.band_ids, bands.band_names) {
                                (true, true) => format!("{}  {}", row.id, row.name),
                                (true, false) => row.id.clone(),
                                _ => row.name.clone(),
                            };
                            lines.push(crate::file_grid::Line::Band(label.trim().to_owned()));
                            line_ids.push(None);
                        } else {
                            let status = statuses.get(&row.id).cloned().unwrap_or_default();
                            lines.push(crate::file_grid::Line::Row { cells: vec![row.id.clone(), row.name.clone(), status], name: format!("{}     {}", row.id, row.name) });
                            line_ids.push(Some(row.id.clone()));
                        }
                    }
                    let selected_line = selected.as_ref().and_then(|id| line_ids.iter().position(|l| l.as_ref() == Some(id)));
                    let empty = if self.portfolio_filter.is_some() {
                        "This portfolio has no projects. Choose Display > Show All Projects to list every project."
                    } else {
                        "This workspace has no projects yet. Close this window and choose File > New to create one."
                    };
                    let picked = crate::file_grid::show_lines(ui, "open-project-grid", "Projects", &["Project ID", "Project Name", "Project Status"], &lines, selected_line, empty);
                    if let Some(i) = picked.activated {
                        open_id = line_ids[i].clone();
                    } else if let Some(i) = picked.selected {
                        selected = line_ids[i].clone();
                    }
                    if let Some(error)=&self.list_error{ui.colored_label(CRITICAL,told(error));}
                    let several = self.projects.items.iter().filter(|row| !row.group).count() > 1;
                    if ui.add_enabled(several, crate::kit::cmd("Open Multiple Projects…")).on_disabled_hover_text(tr("The workspace needs at least two projects")).clicked() {
                        replacement = Some(Dialog::OpenTogether { ids: Default::default() });
                    }
                    ui.data_mut(|d| match &selected { Some(id) => { d.insert_temp(selected_key, id.clone()); } None => d.remove::<String>(selected_key) });
                    if open_id.is_none() && ui.input(|i| i.key_pressed(egui::Key::Enter)) { open_id = selected.clone(); }
                    // sweep: SAM stacked Open, Users... and Cancel under the grid).
                    if column_button(ui, |ui: &mut egui::Ui| ui.add_enabled(selected.is_some(), crate::kit::cmd("Open"))).clicked() { open_id = selected.clone(); }
                    if column_button(ui, crate::kit::cmd("Cancel")).clicked() { close = true; }
                    if let Some(id) = open_id { action=Some(Action::Open(id));close=true; }
                    if close || action.is_some() { ui.data_mut(|d| d.remove::<std::collections::BTreeMap<String, String>>(status_key)); }
                    // The standard Users...: who has the workspace's projects open or checked out.
                    if let Some(rx) = &self.project_users_wait {
                        match rx.try_recv() {
                            Ok(users) => { self.project_users = Some(users); self.project_users_wait = None; }
                            Err(std::sync::mpsc::TryRecvError::Disconnected) => { self.project_users_wait = None; }
                            Err(std::sync::mpsc::TryRecvError::Empty) => {}
                        }
                    }
                    let refresh = crate::compat_windows::users_modal(ctx, &mut self.project_users);
                    let users_clicked = column_button(ui, crate::kit::cmd("Users...")).clicked() || refresh;
                    if users_clicked && self.lan.active() {
                        // With a SAM server open the holders come from the server, not the local workspace.
                        let origin = self.lan.target().0;
                        match crate::jobs::spawn("sam-project-users", ctx, crate::jobs::job!(move {
                            crate::jobs::wait!(crate::compat_windows::project_users_from_server(&origin))
                        })) {
                            Ok(rx) => {
                                self.project_users_wait = Some(rx);
                                self.project_users = Some(Ok(Vec::new()));
                            }
                            Err(error) => self.project_users = Some(Err(format!("Could not start the request: {error}"))),
                        }
                    } else if users_clicked && let Some(store) = self.store.as_ref() {
                        let open: Vec<String> = self.session.iter().chain(self.open_projects.other.values())
.map(|s| s.document().input.project.id.clone()).collect();
                        self.project_users = Some(crate::compat_windows::project_users(store, &open));
                    }
                    crate::dialog_help::frame_column_button(ui, "dlg-open");
                    crate::dialog_help::topic_text(ui, "dlg-open");
                },
                Dialog::Welcome => {
                    let last = match self.last_shared.clone() {
                        Some(shared) => Some((Action::OpenTarget { origin: shared.origin, target: sam_domain::sharing::Target::Project(shared.id) }, shared.name)),
                        None => self.recent_projects.iter().find_map(|id| self.projects.items.iter().find(|row| !row.group && &row.id == id))
.map(|row| (Action::Open(row.id.clone()), if row.name.trim().is_empty() { row.id.clone() } else { row.name.clone() })),
                    };
                    let choice = crate::welcome_ui::show(ui, self.projects.items.iter().any(|row| !row.group), last.as_ref().map(|(_, name)| name.as_str()));
                    match choice {
                        Some(crate::welcome_ui::Choice::Last) => { action = last.map(|(open, _)| open); close = true; }
                        Some(crate::welcome_ui::Choice::New) => { action = Some(Action::New); close = true; }
                        Some(crate::welcome_ui::Choice::Open) => replacement = Some(Dialog::OpenProject),
                        Some(crate::welcome_ui::Choice::OpenShared) => {
                            let (origin, id) = self.lan.target();
                            let origin = crate::sign_in_ui::initial_server(origin);
                            replacement = Some(Dialog::OpenShared { origin, id, together: false, picker: Default::default() });
                        }
                        Some(crate::welcome_ui::Choice::Close) => close = true,
                        None => {}
                    }
                },
                Dialog::OpenTogether { ids } => {
                    crate::theme::heading(ui, "Open Projects");crate::kit::rule(ui);
                    egui::ScrollArea::vertical().max_height(380.).show(ui, |ui| {
                        for row in self.projects.items.iter().filter(|row| !row.group) {
                            let mut selected = ids.contains(&row.id);
                            if ui.checkbox(&mut selected, format!("{}     {}", row.id, row.name)).changed() {
                                if selected { ids.insert(row.id.clone()); } else { ids.remove(&row.id); }
                            }
                        }
                    });
                    let (open, cancel) = footer_why(ui, "Open Selected Projects", (ids.len() < 2).then_some("Tick two or more projects to open them together."));
                    close = cancel;
                    if open {
                        action = Some(Action::OpenTogether(ids.iter().cloned().collect()));
                        close = true;
                    }
                },
                Dialog::Eps(draft) => {
                    (close, outcome) = draft.show(self, ui);
                },
                Dialog::SharedEps(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                },
                Dialog::CompanyCodes(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                },
                Dialog::Accounts(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    if let Some(origin) = draft.take_ldap_page() {
                        replacement = Some(Dialog::LdapSettings(Box::new(crate::ldap_ui::LdapSettings::new(origin))));
                        close = true;
                    }
                },
                Dialog::AdminPreferences(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                },
                Dialog::Currencies(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                },
                Dialog::AdminCategories(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    if !close { replacement = draft.take_next(); }
                },
                Dialog::UserPreferences(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    // The Password tab's button: the account window in a shared workspace; a local one has no password.
                    if ctx.data_mut(|d| d.remove_temp::<bool>(crate::preferences_ui::open_password_id())).unwrap_or(false) {
                        // The planner's own password on the SAM server signed in to (design\0.4\SHARED-SERVER.md); an
                        // administrator sets other people's in Admin > SAM Accounts...
                        let origin = self.lan.target().0;
                        if !origin.trim().is_empty() {
                            replacement = Some(Dialog::ChangePassword(Box::new(crate::password_ui::ChangePassword::new(origin))));
                        } else {
                            outcome = Some(Err("A local workspace has no password. Open a shared project first, then change your SAM server password here.".into()));
                        }
                    }
                },
                Dialog::FundingDictionary(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                },
                Dialog::CompanyCalendars(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    action = draft.take_action();
                },
                #[cfg(not(target_arch = "wasm32"))]
                Dialog::WorkspaceAdmin(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                },
                Dialog::CircularRelationships(page) => {
                    (close, outcome) = page.show(self, ui);
                },
                Dialog::DrivingPath(page) => {
                    (close, outcome) = page.show(self, ui);
                },
                Dialog::ScheduleComparison(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                },
                Dialog::WindowAnalysisNote(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                },
                Dialog::WindowAnalyses(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    replacement = draft.next.take();
                },
                Dialog::WindowAnalysisWizard(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                },
                Dialog::WindowAnalysisExport(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                },
                Dialog::AiAgent(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    replacement = draft.next.take();
                },
                Dialog::ScheduleHealth(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    replacement = draft.next.take();
                },
                Dialog::HealthMark(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    replacement = draft.next.take();
                },
                Dialog::HealthExport(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    replacement = draft.next.take();
                },
                Dialog::ScheduleReports(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    replacement = draft.next.take();
                },
                Dialog::ReportPreview(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    replacement = draft.next.take();
                },
                Dialog::SubmissionPack(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    replacement = draft.next.take();
                },
                Dialog::PackBuilt(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    replacement = draft.next.take();
                },
                Dialog::TimeImpact(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    replacement = draft.next.take();
                },
                Dialog::TimeImpactResult(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    replacement = draft.next.take();
                },
                Dialog::ProgressExport(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    replacement = draft.next.take();
                },
                Dialog::PasteRows(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                },
                Dialog::ProgressImport(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    replacement = draft.next.take();
                },
                Dialog::Portfolios(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                },
                Dialog::Obs(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                },
                Dialog::GlobalSecurity(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                },
                Dialog::ExchangeTemplates(state) => {
                    (close, outcome) = state.show(self, ui);
                },
                Dialog::Jobs(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                },
                Dialog::MailSettings(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                },
                #[cfg(not(target_arch = "wasm32"))]
                Dialog::DatabaseConnectionSettings(draft) => {
                    (close, outcome) = draft.show(ui);
                },
                #[cfg(not(target_arch = "wasm32"))]
                Dialog::OpenCompatDatabase(draft) => {
                    close = draft.show(ui);
                },
                #[cfg(not(target_arch = "wasm32"))]
                Dialog::BringDatabase(draft) => {
                    close = draft.show(ui);
                },
                #[cfg(not(target_arch = "wasm32"))]
                Dialog::EppmConnections(draft) => {
                    close = draft.show(ui);
                },
                #[cfg(not(target_arch = "wasm32"))]
                Dialog::StatusUpdates(draft) => {
                    close = draft.show(ui);
                },
                Dialog::Timesheets(draft) => {
                    close = draft.show(self, ui, ctx);
                },
                #[cfg(not(target_arch = "wasm32"))]
                Dialog::ProjectAccess(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    if let Some(next) = draft.take_action() { action = Some(next); }
                },
                #[cfg(not(target_arch = "wasm32"))]
                Dialog::ProjectCopyDelete(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    if let Some(next) = draft.take_action() { action = Some(next); }
                },
                #[cfg(not(target_arch = "wasm32"))]
                Dialog::UndoImport(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    if let Some(next) = draft.take_action() { action = Some(next); }
                },
                #[cfg(not(target_arch = "wasm32"))]
                Dialog::Reflections(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    if let Some(next) = draft.take_action() { action = Some(next); }
                },
                Dialog::GlobalChangeRules(draft) => {
                    (close, outcome) = draft.show(self, ui, ctx);
                    if let Some(next) = draft.take_action() { action = Some(next); }
                },
                #[cfg(not(target_arch = "wasm32"))]
                Dialog::SendProject(draft) => {
                    (close, outcome) = draft.show(self, ui);
                },
                // These windows work on a local workspace or database, which the browser does not have; they cannot be opened there.
                #[cfg(target_arch = "wasm32")]
                Dialog::WorkspaceAdmin(_) | Dialog::DatabaseConnectionSettings(_) | Dialog::OpenCompatDatabase(_) | Dialog::BringDatabase(_) | Dialog::EppmConnections(_)
                | Dialog::StatusUpdates(_) | Dialog::ProjectAccess(_) | Dialog::ProjectCopyDelete(_) | Dialog::UndoImport(_)
                | Dialog::Reflections(_) | Dialog::SendProject(_) | Dialog::WorkOffline(_) => close = true,
                Dialog::OpenSchd(file) => match file.show(ui) {
                    crate::schd_ui::Answer::Stay => {}
                    crate::schd_ui::Answer::Close => close = true,
                    crate::schd_ui::Answer::Do(chosen) => { action = Some(chosen); close = true; }
                },
                Dialog::FileWizard(wizard) => {
                    let (done, next) = wizard.show(self, ui);
                    close = done;
                    if let Some(next) = next { replacement = Some(next); }
                },
                Dialog::SelectPortfolio(window) => {
                    let (done, next) = window.show(self, ui);
                    close = done;
                    if let Some(next) = next { replacement = Some(next); }
                },
                Dialog::Formats(page) => {
                    let out = page.show(self, ui);
                    close = out.close;
                    outcome = out.result;
                    if let Some(next) = out.action { action = Some(next); }
                    if let Some(next) = out.replacement { replacement = Some(next); }
                },
                #[cfg(not(target_arch = "wasm32"))]
                Dialog::WorkOffline(draft) => {
                    (close, outcome) = draft.show(ui, ctx);
                    if let Some(next) = draft.take_action() { action = Some(next); }
                },
                Dialog::RecordMerge(merge) => {
                    (close, outcome) = merge.show(ui, ctx);
                    if let Some(next) = merge.take_action() { action = Some(next); }
                },
                Dialog::LdapSettings(page) => {
                    (close, outcome) = page.show(ui, ctx);
                },
                Dialog::LdapSignIn(window) => {
                    let (back, result) = window.show(ui, ctx);
                    outcome = result;
                    if back {
                        replacement = Some(Dialog::OpenShared {
                            origin: window.origin.trim().into(), id: String::new(), together: false, picker: Default::default(),
                        });
                    }
                },
                Dialog::OpenShared { origin, id, together, picker } => {
                    // design\0.4\SHARED-SERVER.md: the list window of the 0.4 kit (open_shared_ui.rs).
                    let shown = crate::open_shared_ui::show(self, ui, ctx, origin, id, together, picker);
                    close = shown.close;
                    if shown.action.is_some() { action = shown.action; }
                    if shown.replacement.is_some() { replacement = shown.replacement; }
                    if shown.outcome.is_some() { outcome = shown.outcome; }
                },
                Dialog::ChangePassword(draft) => {
                    (close, outcome) = draft.show(ui, ctx);
                },
                Dialog::Share(window) => {
                    (close, outcome) = window.show(ui, ctx);
                },
                Dialog::ProgressLinks(window) => {
                    let shown = window.show(ui, ctx);
                    (close, outcome) = (shown.close, shown.outcome);
                    if let Some(known) = shown.known { self.progress_links.links = known; }
                    if let Some((link, sent)) = shown.answers { replacement = Some(Dialog::ProgressImport(Box::new(crate::progress_sheet_ui::ProgressImport::from_phone(self, link, sent)))); }
                },
                Dialog::Exercises(window) => {
                    let shown = window.show(ui, ctx);
                    (close, outcome) = (shown.close, shown.outcome);
                    if let Some(known) = shown.known { self.exercises.exercises = Some(known); }
                    if let Some(next) = shown.action { action = Some(next); }
                },
                #[cfg(not(target_arch = "wasm32"))]
                Dialog::OpenPlaces(window) => {
                    let shown = window.show(ui, ctx, |id| self.project_file(id));
                    (close, action) = (shown.close, shown.action);
                    if let Some(next) = shown.replacement { replacement = Some(next); }
                    if let Some(file) = shown.arrived { outcome = Some(self.keep_arrived(&file, ctx)); }
                },
                Dialog::ProjectHistory(window) => {
                    let shown = window.show(ui, ctx, self.lan.dirty());
                    (close, outcome) = (shown.close, shown.outcome);
                    if let Some(next) = shown.action { action = Some(next); }
                    if let Some(activity) = shown.go { self.go_to_activity(activity); close = true; }
                    if let Some((revision, said)) = shown.look { self.look_at_version(revision, said, ctx); close = true; }
                },
                Dialog::SignIn(draft) => {
                    let (back, result) = draft.show(ui, ctx);
                    let signed_in = matches!(&result, Some(Ok(_)));
                    outcome = result;
                    if back && signed_in && let Some(target) = draft.target.take() {
                        action = Some(Action::OpenTarget { origin: draft.origin.trim().into(), target });
                        close = true;
                    } else if back && self.lan.active() {
                        close = true;
                    } else if back {
                        replacement = Some(Dialog::OpenShared {
                            origin: draft.origin.trim().into(), id: String::new(), together: false, picker: Default::default(),
                        });
                    }
                },
                Dialog::SharedDuration { id, hours } => {
                    crate::theme::heading(ui, "Activity Details");
                    crate::layout::form_grid("shared-duration").show(ui, |ui| {
                        field(ui, "Activity ID", id);
                        crate::compat_fields::duration_row(ui, "Original Duration", hours, true);
                    });
                    let (apply, cancel) = footer(ui, "Apply");
                    close = cancel;
                    if apply {
                        outcome = Some(hours.to_hours(None).and_then(|duration| self.stage_shared_duration(id, duration)));
                    }
                },
                Dialog::SharedSchedule { date, settings } => {
                    // The 25.12 release's Schedule window, its data-date choice as in the local Schedule (gapsE1b).
                    crate::theme::heading(ui, "Schedule");
                    let window_ctx = ui.ctx().clone();
                    let mut own = crate::schedule_window::own_data_date(&window_ctx);
                    let own_date = self.session.as_ref().map(|s| s.document().input.project.data_date.clone()).unwrap_or_default();
                    if own { *date = own_date.clone(); }
                    crate::schedule_window::data_date_section(ui, 1, &mut own, date);
                    crate::schedule_window::set_own_data_date(&window_ctx, own);
                    if ui.add(crate::kit::cmd("Options…")).clicked() {
                        replacement = Some(Dialog::SharedOptions {
                            advanced: false, date: date.clone(), settings: settings.clone(),
                            original: settings.clone(), read_only: !self.lan.can_edit(), asking: false,
                        });
                    }
                    if self.session.as_ref().is_some_and(|s| sam_commands::compat_conversion::is_legacy(s.document())) {
                        ui.add_space(crate::layout::SP_XS);
                        let can_convert = self.lan.can_edit();
                        if ui.add_enabled(can_convert, egui::Button::new(told(CONVERT_BUTTON))).on_hover_text(told(CONVERT_HINT)).on_disabled_hover_text(tr("Only an editor can change how the project is calculated.")).clicked() {
                            let eligible = self.session.as_ref().map(|s| sam_commands::compat_conversion::eligible(s.state())).unwrap_or(Ok(()));
                            match eligible.and_then(|()| self.apply(Command::ConvertToCompatRules)) {
                                Ok(()) => close = true,
                                Err(e) => outcome = Some(Err(e)),
                            }
                        }
                        ui.small(told(CONVERT_HINT));
                    }
                    let legacy = self.session.as_ref().is_some_and(|s| sam_commands::compat_conversion::is_legacy(s.document()));
                    let why = if !self.lan.can_edit() {
                        Some("You can look at this project but not schedule it. Only an editor can.")
                    } else if legacy {
                        Some("Convert the project first, with the button above. Then it can be scheduled.")
                    } else {
                        None
                    };
                    let (schedule, cancel) = footer_why(ui, "Schedule", why);
                    close |= cancel;
                    if schedule { outcome = Some(self.preview_shared_schedule_options(ctx, Some(date.trim()), Some(settings))); }
                },
                Dialog::SharedOptions { advanced, date, settings, original, read_only, asking } => {
                    crate::theme::heading(ui, "Schedule Options");
                    let editable = !*read_only && self.lan.can_edit();
                    let legacy = self.session.as_ref().is_some_and(|s| sam_commands::compat_conversion::is_legacy(s.document()));
                    let converted = self.session.as_ref().is_some_and(|s| sam_commands::compat_conversion::is_converted(s.document()));
                    let changed = serde_json::to_value(&**settings).ok() != serde_json::to_value(&**original).ok();
                    if legacy && editable && !*asking
                        && ui.add_enabled(!changed, egui::Button::new(told(CONVERT_BUTTON))).on_hover_text(told(CONVERT_HINT)).clicked()
                    {
                        match self.apply(Command::ConvertToCompatRules) {
                            Ok(()) => close = true,
                            Err(error) => outcome = Some(Err(error)),
                        }
                    }
                    if *asking && editable {
                        ui.label(tr("Save the changes to Schedule Options?"));
                        ui.add_space(crate::layout::SP_SM);
                        ui.label(tr("Yes saves only the options to the shared project, after you review them. Nothing is calculated, and the results of the last Schedule stay until you run Schedule again."));
                        ui.label(tr("No discards your changes."));
                        ui.add_space(crate::layout::SP_SM);
                        crate::kit::row(ui, |ui| {
                            if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Yes"), crate::kit::cmd("Yes")).clicked() || enter_pressed(ui) {
                                match self.apply(Command::SaveScheduleOptions { settings: (**settings).clone() }) {
                                    Ok(()) => replacement = Some(Dialog::SharedSchedule { date: date.clone(), settings: settings.clone() }),
                                    Err(e) => outcome = Some(Err(e)),
                                }
                            }
                            if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "No"), crate::kit::cmd("No")).clicked() {
                                replacement = Some(Dialog::SharedSchedule { date: date.clone(), settings: original.clone() });
                            }
                            if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() { *asking = false; }
                        });
                    } else {
                    crate::kit::row(ui, |ui| {
                        if crate::theme::tab(ui, !*advanced, "General").clicked() { *advanced = false; }
                        if crate::theme::tab(ui, *advanced, "Advanced").clicked() { *advanced = true; }
                    });
                    let critical = self.rows.critical_notice.is_some();
                    crate::kit::tab_body(ui, |ui| egui::ScrollArea::vertical()
.id_salt("shared-schedule-options-body")
.max_height((ctx.content_rect().height() - 240.).max(160.))
.show(ui, |ui| { ui.add_enabled_ui(editable, |ui| schedule_options(ui, settings, *advanced, editable, converted, critical)); }));
                    if editable {
                        ui.small(tr("OK uses these options for Schedule, which previews them. Close can save them on their own, without scheduling."));
                        crate::kit::row(ui, |ui| {
                            if crate::dialogs::column_button(ui, crate::theme::primary_button("OK")).clicked() || crate::dialogs::enter_pressed(ui) {
                                replacement = Some(Dialog::SharedSchedule { date: date.clone(), settings: settings.clone() });
                            }
                            if crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked() {
                                if changed { *asking = true; } else { replacement = Some(Dialog::SharedSchedule { date: date.clone(), settings: original.clone() }); }
                            }
                            if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked() {
                                replacement = Some(Dialog::SharedSchedule { date: date.clone(), settings: original.clone() });
                            }
                            if ui.add(crate::kit::cmd("Default")).clicked() {
                                **settings = sam_commands::schedule_options::default_options(original, &original.default_project);
                            }
                        });
                    } else {
                        ui.label(tr("Read-only Schedule Options"));
                        close = crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
                    }
                    }
                },
                Dialog::Wbs {existing,original,id,name,parent}=>{
                    crate::theme::heading(ui, if *existing{"Edit WBS"}else{"Add WBS"});
                    // The 25.12 release help, "General tab - WBS Details": "You can type a new code". The
                    // project's own element is named by the project.
                    let code_editable=!(*existing&&parent.is_empty());
                    crate::layout::form_grid("wbs-form").show(ui,|ui|{
                        let label=ui.add_enabled(code_editable,egui::Label::new(tr("WBS Code")));
                        ui.add_enabled_ui(code_editable,|ui|ui.add_sized([crate::kit::within(ui, 310.),ui.spacing().interact_size.y],egui::TextEdit::singleline(id))).inner.labelled_by(label.id);ui.end_row();
                        text(ui,"WBS Name",name,"");
                        if !(parent.is_empty()&&*existing) && let Some(s)=&self.session{choose(ui,"Parent WBS",parent,s.document().wbs_names.iter().filter(|(key,_)|*key!=id).map(|(k,v)|(k.clone(),v.clone())));}
                    });
                    let(ok,cancel)=footer(ui,"Apply");close=cancel;if ok {let command=if *existing{Command::EditWbs {id:id.clone(),name:name.clone(),parent:if parent.is_empty(){None}else{Some(parent.clone())}}}else{Command::AddWbs {id:id.clone(),name:name.clone(),parent:parent.clone()}};
                        outcome=Some(if *existing&&id!=original {
                            // A new code: the rename and any name or parent change, as one Review and one Undo.
                            self.rename_wbs_with(original, command).map(|()|"WBS Code changed; every record naming it follows. Confirm in Review Changes.".into())
                        } else {
                            self.apply(command).map(|()|self.once_done(|app|{app.selected_wbs=id.clone();"WBS updated".into()}))
                        });}
                },
                Dialog::WbsEarnedValue(draft) => {
                    (close, outcome) = draft.show(self, ui);
                },
                Dialog::LinkPicker(draft) => { (close, outcome) = draft.show(self, ui); },
                Dialog::WbsMergeDelete(draft) => { (close, outcome) = draft.show(self, ui); },
                Dialog::WbsCategoryPicker(draft) => { (close, outcome) = draft.show(self, ui); },
                Dialog::SelectByWbs(draft) => { (close, outcome) = draft.show(self, ui); },
                Dialog::StepTemplatePicker(draft) => { (close, outcome) = draft.show(self, ui); },
                Dialog::WorkProducts(draft) => { (close, outcome) = draft.show(self, ui); },
                Dialog::WbsPaste {source,parent,id,name,activities}=>{
                    crate::theme::heading(ui, "Paste WBS Branch");
                    ui.label(trs(format!("Copy of {} {}",source,self.session.as_ref().and_then(|s|s.document().wbs_names.get(source.as_str())).cloned().unwrap_or_default())));
                    crate::layout::form_grid("wbs-paste-form").show(ui,|ui|{
                        text(ui,"New WBS Code",id,"");
                        text(ui,"New WBS Name",name,"Blank keeps the copied name");
                        if let Some(s)=&self.session{choose(ui,"Paste under",parent,s.document().wbs_names.iter().map(|(k,v)|(k.clone(),v.clone())));}
                    });
                    ui.checkbox(activities,tr("Copy the activities in the branch"));
                    let(ok,cancel)=footer(ui,"Paste");close=cancel;if ok {let command=Command::PasteWbsBranch {source:source.clone(),parent:parent.clone(),id:id.trim().to_string(),name:if name.trim().is_empty(){None}else{Some(name.trim().to_string())},activities:*activities};
                        outcome=Some(self.apply(command).map(|()|self.once_done(|app|{app.selected_wbs=id.trim().to_string();"WBS branch pasted. Undo is available.".into()})));}
                },
                Dialog::Activity {old,id,name,wbs,duration,activity_type,duration_type,percent_complete_type,calendar}=>{
                    crate::theme::heading(ui, if old.is_some(){"Activity Details"}else{"Add Activity"});crate::kit::rule(ui);
                    use crate::compat_fields::{ACTIVITY_TYPES, DURATION_TYPES, PERCENT_COMPLETE_TYPES, choice_row, duration_row};
                    // The lists the form offers, read before drawing so Apply may change the session afterwards.
                    let (wbs_items, calendars, project_name, original) = match &self.session {
                        Some(s) => {
                            let d = s.document();
                            let original = old.as_ref().and_then(|o| d.input.activities.iter().find(|a| &a.id == o))
.map(|a| (a.activity_type.clone(), a.duration_type.clone(), a.percent_complete_type.clone(), a.calendar.clone()));
                            (d.wbs_names.iter().map(|(k,v)|(k.clone(),v.clone())).collect::<Vec<_>>(),
                             d.input.calendars().filter(|c| crate::calendar_dialog::serves_activities(c) || c.id == *calendar).map(|c| (c.id.clone(), sam_domain::calendars::display_label(&d.input, &c.id))).collect::<Vec<_>>(),
                             d.name.clone(), original)
                        }
                        None => (Vec::new(), Vec::new(), String::new(), None),
                    };
                    // The standard behaviour: a milestone's Original Duration is zero and cannot be typed; Level of Effort and WBS
                    // Summary durations are calculated.
                    let milestone = matches!(activity_type.as_str(), "start_milestone" | "finish_milestone");
                    if milestone && duration.minutes(None).is_ok_and(|m| m != 0) { *duration = crate::compat_fields::DurationEdit::new(0, None); }
                    let duration_open = !matches!(activity_type.as_str(), "start_milestone" | "finish_milestone" | "level_of_effort" | "wbs_summary");
                    // The standard Responsible Manager (the WBS's OBS element). No Primary Resource at creation: a new activity has
                    // no assignment, and the standard New Activity page has none.
                    let manager = match &self.session {
                        Some(s) => s.document().project_record.as_ref().and_then(|r| r.responsible_managers.get(&format!("wbs:{wbs}")).cloned()).unwrap_or_default(),
                        None => String::new(),
                    };
                    crate::layout::form_grid("activity-form").show(ui,|ui|{
                        text(ui,"Activity ID",id,"");
                        text(ui,"Activity Name",name,"");
                        let label=ui.label(tr("Project")); ui.add_enabled(false, egui::TextEdit::singleline(&mut project_name.clone()).cell_width(crate::kit::within(ui, 310.))).labelled_by(label.id); ui.end_row();
                        choice_row(ui,"Activity Type",activity_type,&ACTIVITY_TYPES,true);
                        choice_row(ui,"Duration Type",duration_type,&DURATION_TYPES,true);
                        choice_row(ui,"% Complete Type",percent_complete_type,&PERCENT_COMPLETE_TYPES,true);
                        choose_named(ui,"Activity Calendar",calendar,calendars.into_iter());
                        choose(ui,"WBS",wbs,wbs_items.into_iter());
                        duration_row(ui,"Original Duration",duration,duration_open);
                        let label=ui.label(tr("Responsible Manager")); ui.add_enabled(false, egui::TextEdit::singleline(&mut manager.clone()).cell_width(crate::kit::within(ui, 310.))).labelled_by(label.id); ui.end_row();
                    });
                    let(ok,cancel)=footer(ui,"Apply");close=cancel;if ok {
                        let form = crate::activity_form::Form {
                            old: old.clone(), id: id.clone(), name: name.clone(), wbs: wbs.clone(), duration: duration.clone(),
                            activity_type: activity_type.clone(), duration_type: duration_type.clone(),
                            percent_complete_type: percent_complete_type.clone(), calendar: calendar.clone(),
                        };
                        outcome = Some(self.apply_activity_form(form, original));
                    }
                },
                Dialog::Link {pred,succ,lag,relationship_type,existing}=>{
                    crate::theme::heading(ui, if *existing {"Edit Relationship"} else {"Assign Relationship"});
                    let parsed=lag.to_lag(None)
.and_then(|hours| {
                            let doc = self.session.as_ref().ok_or("Open a project first")?.document();
                            sam_commands::validate_editor_lag(doc, hours)?;
                            Ok(hours)
                        });
                    crate::layout::form_grid("link-form").show(ui,|ui|{
                        if *existing {
                            for (label,id) in [("Predecessor",pred.as_str()),("Successor",succ.as_str())] {
                                let caption=ui.label(told(label));
                                let name=self.session.as_ref().and_then(|s|s.document().activity_names.get(id)).map(String::as_str).unwrap_or("");
                                ui.add_enabled(false, egui::TextEdit::singleline(&mut format!("{id}  {name}")).cell_width(crate::kit::within(ui, 310.))).labelled_by(caption.id);ui.end_row();
                            }
                        }
                        else if let Some(s)=&self.session{
                            choose(ui,"Predecessor",pred,s.document().activity_names.iter().map(|(k,v)|(k.clone(),v.clone())));
                            choose(ui,"Successor",succ,s.document().activity_names.iter().map(|(k,v)|(k.clone(),v.clone())));
                        }
                        crate::compat_fields::choice_row(ui,"Relationship Type",relationship_type,&crate::compat_fields::RELATIONSHIP_TYPES,true);
                        crate::compat_fields::duration_row(ui,"Lag",lag,true);
                        ui.label("");ui.colored_label(CRITICAL,parsed.as_ref().err().map(String::as_str).unwrap_or(" "));ui.end_row();
                    });
                    let why = if pred.is_empty() || succ.is_empty() {
                        Some("Choose the predecessor and the successor.")
                    } else if pred == succ {
                        Some("An activity cannot follow itself. Choose two different ones.")
                    } else if parsed.is_err() {
                        Some("Correct the lag first.")
                    } else {
                        None
                    };
                    let(ok,cancel)=footer_why(ui,if *existing {"Apply"} else {"Assign"},why);close=cancel;
                    if ok {outcome=Some(parsed.and_then(|lag_hours|self.apply(if *existing {
                        Command::SetRelationshipPrecise {predecessor:pred.clone(),successor:succ.clone(),relationship_type:relationship_type.clone(),lag_hours}
                    }else{Command::AddRelationshipPrecise {predecessor:pred.clone(),successor:succ.clone(),relationship_type:relationship_type.clone(),lag_hours}}))
.map(|()|"Relationship updated; recalculate and Commit".into()));}
                },
                Dialog::Delete {id,wbs}=>{
                    crate::theme::heading(ui, format!("Delete {}?",if *wbs{"WBS"}else{"Activity"}));
                    let shown_name=if *wbs{self.session.as_ref().and_then(|s|s.document().wbs_names.get(id.as_str()).cloned()).unwrap_or_default()}else{self.session.as_ref().and_then(|s|s.document().activity_names.get(id.as_str()).cloned()).unwrap_or_default()};
                    ui.label(if shown_name.is_empty(){id.clone()}else{format!("{id}  {shown_name}")});
                    ui.label(if *wbs{tr("A WBS can be deleted only when it has no children or activities.")}else{tr("This also removes the activity's relationships. Undo restores both.")});
                    let(ok,cancel)=footer(ui,"Delete");close=cancel;if ok {outcome=Some(self.apply(if *wbs{Command::DeleteWbs {id:id.clone()}}else{Command::DeleteActivity {id:id.clone()}}).map(|()|self.once_done(|app|{app.select_activity(String::new());app.selected_wbs=app.project_root();"Deleted. Undo is available.".into()})));}
                },
                Dialog::Schedule {date,log}=>{
                    // The 25.12 release's Schedule window:
                    // the data-date choice, Project Forecast Start, the schedule log, View Log, Options... and Cancel.
                    crate::theme::heading(ui, "Schedule");crate::kit::rule(ui);
                    let window_ctx=ui.ctx().clone();
                    let mut own=crate::schedule_window::own_data_date(&window_ctx);
                    let own_date=self.session.as_ref().map(|s|s.document().input.project.data_date.clone()).unwrap_or_default();
                    if own {*date=own_date.clone();}
                    crate::schedule_window::data_date_section(ui,1,&mut own,date);
                    crate::schedule_window::set_own_data_date(&window_ctx,own);
                    if self.session.as_ref().is_some_and(|s|s.state().accepted_leveling.is_some()) {ui.colored_label(COPPER_TEXT,tr("Same inputs preserve the accepted leveling scenario. Changing Data Date or options removes it; Undo restores it."));}
                    if self.session.as_ref().is_some_and(|s|s.document().settings.calculation_rules.is_none()) {
                        ui.add_space(crate::layout::SP_XS);
                        if ui.button(told(CONVERT_BUTTON)).on_hover_text(told(CONVERT_HINT)).clicked() {
                            match self.apply(Command::ConvertToCompatRules) {Ok(())=>close=true,Err(e)=>outcome=Some(Err(e)),}
                        }
                    }
                    // The standard Schedule window carries no notes about how the schedule is calculated; SAM's note on Resource
                    // Dependent scheduling stays in Help.
                    let admission=self.session.as_ref().map(|s|sam_commands::require_schedule_calculation(s.document()));
                    if let Some(Err(reason))=&admission {ui.colored_label(CRITICAL,told(reason));}
                    let mut log_options=crate::schedule_window::log_options(&window_ctx);
                    if log_options.path.is_empty() && !log.trim().is_empty() {log_options.path=log.clone();}
                    crate::schedule_window::log_section(ui,&mut log_options);
                    *log=log_options.path.clone();
                    crate::schedule_window::set_log_options(&window_ctx,log_options.clone());
                    ui.add_space(crate::layout::SP_SM);
                    // The 25.12 release's Schedule window column, in its order: Cancel, Schedule,
                    // View Log, Help, Options....
                    let enabled=admission.is_some_and(|a|a.is_ok());
                    let cancel=column_button(ui,crate::kit::cmd("Cancel")).clicked();
                    let mut ok=column_button(ui,|ui:&mut egui::Ui|ui.add_enabled(enabled,crate::theme::schedule_button("Schedule"))).clicked();
                    ok|=enabled&&enter_pressed(ui);
                    close|=cancel;
                    let view=column_button(ui,crate::kit::cmd("View Log")).clicked();
                    crate::dialog_help::frame_column_button(ui,"dlg-schedule");
                    let options=column_button(ui,crate::kit::cmd("Options…")).clicked();
                    crate::dialog_help::topic_text(ui,"dlg-schedule");
                    if view {outcome=Some(crate::schedule_window::view_log(&window_ctx,&log_options));}
                    if options {replacement=Some(Dialog::Options {advanced:false,date:date.clone(),settings:Box::new(self.session.as_ref().expect("Schedule requires a project").document().settings.clone()),asking:false});}
                    if ok {
                        // "All Projects use their own data date" schedules on the project's own; the other choice on the date typed.
                        let run_date=if own {own_date} else {date.clone()};
                        outcome=Some(self.schedule_with_review_logged(&run_date,log_options.on.then_some(log_options)));
                    }
                },
                Dialog::GroupSchedule(draft) => {
                    (close, outcome) = draft.show(self, ui);
                },
                Dialog::DefaultProject(draft) => {
                    (close, outcome) = draft.show(self, ui);
                },
                Dialog::Options {advanced,date,settings,asking}=>{
                    crate::theme::heading(ui, "Schedule Options");crate::kit::rule(ui);
                    let saved=self.session.as_ref().expect("Options requires a project").document().settings.clone();
                    let legacy=self.session.as_ref().is_some_and(|s|sam_commands::compat_conversion::is_legacy(s.document()));
                    let converted=self.session.as_ref().is_some_and(|s|sam_commands::compat_conversion::is_converted(s.document()));
                    let changed=serde_json::to_value(&**settings).ok()!=serde_json::to_value(&saved).ok();
                    if legacy && !*asking
                        && ui.add_enabled(!changed, egui::Button::new(told(CONVERT_BUTTON))).on_hover_text(told(CONVERT_HINT)).clicked()
                    {
                        match self.apply(Command::ConvertToCompatRules) {
                            Ok(()) => close = true,
                            Err(error) => outcome = Some(Err(error)),
                        }
                    }
                    if *asking {
                        ui.label(tr("Save the changes to Schedule Options?"));
                        ui.add_space(crate::layout::SP_SM);
                        ui.label(tr("Yes saves only the options, after you review them. Nothing is calculated, and the results of your last Schedule stay until you run Schedule again."));
                        ui.label(tr("No discards your changes."));
                        ui.add_space(crate::layout::SP_SM);
                        crate::kit::row(ui, |ui|{
                            if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "Yes"), crate::kit::cmd("Yes")).clicked() || enter_pressed(ui) {match self.apply(Command::SaveScheduleOptions{settings:(**settings).clone()}) {Ok(())=>replacement=Some(Dialog::Schedule{date:date.clone(),log:String::new()}),Err(e)=>outcome=Some(Err(e)),}}
                            if crate::dialogs::column_button_for(ui, crate::dialogs::column_text_width(ui, "No"), crate::kit::cmd("No")).clicked(){replacement=Some(Dialog::Schedule {date:date.clone(),log:String::new()});}
                            if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked(){*asking=false;}
                        });
                    } else {
                        // The 25.12 release's window: "Use scheduling options from"
                        // over the tabs, and Close, Cancel, Default and Help in the button column. The drop-down names
                        // the open project, whose own options this window edits.
                        let from=self.session.as_ref().map(|s|format!("{} - {}",s.document().input.project.id,s.document().name)).unwrap_or_default();
                        let notice=self.rows.critical_notice.is_some();
                        let (mut close_pressed,mut cancel_pressed,mut default_pressed)=(false,false,false);
                        crate::kit::beside(ui, |ui|{
                            ui.vertical(|ui|{
                                let caption=ui.label(tr("Use scheduling options from"));
                                egui::ComboBox::from_id_salt("schedule-options-from").width(crate::kit::within(ui, 400.)).selected_text(word(from.as_str()))
.show_ui(ui,|ui|{ let _=ui.selectable_label(true,from.as_str()); }).response.labelled_by(caption.id);
                                ui.add_space(crate::layout::SP_SM);
                                crate::kit::row(ui, |ui|{if crate::theme::tab(ui, !*advanced, "General").clicked() { *advanced = false; } if crate::theme::tab(ui, *advanced, "Advanced").clicked() { *advanced = true; }});
                                // Every project's dialog scrolls inside the window like the shared dialog, so the
                                // Longest Path notice and the converted project's note never push the window off screen.
                                // r18: at least as tall as the reference's window shows every General option (it opened four rows high).
                                let room=(ctx.content_rect().height()-240.).max(160.);
                                // Window rule 12: the options framed under their tabs (they hung from a line).
                                crate::kit::tab_body(ui,|ui|egui::ScrollArea::vertical().id_salt("schedule-options-body").max_height(room).min_scrolled_height(room.min(520.))
.show(ui,|ui|schedule_options(ui,settings,*advanced,true,converted,notice)));
                            });
                            ui.vertical(|ui|{
                                let size=egui::vec2(108.,25.);
                                close_pressed=ui.add(crate::kit::cmd("Close").min_size(size)).clicked();
                                cancel_pressed=ui.add(crate::kit::cmd("Cancel").min_size(size)).clicked();
                                ui.add_space(crate::layout::SP_SM);
                                default_pressed=ui.add(crate::kit::cmd("Default").min_size(size)).clicked();
                                crate::dialog_help::column_button(ui,"dlg-schedule",size);
                            });
                        });
                        crate::dialog_help::topic_text(ui,"dlg-schedule");
                        if close_pressed {if changed {*asking=true;} else {replacement=Some(Dialog::Schedule{date:date.clone(),log:String::new()});}}
                        if cancel_pressed {replacement=Some(Dialog::Schedule {date:date.clone(),log:String::new()});}
                        if default_pressed {**settings=sam_commands::schedule_options::default_options(&saved,&saved.default_project);}
                    }
                },
                Dialog::File {action:file_action,path,export_date,currency,xer_inputs_only,xer_preview}=>{
                    crate::theme::heading(ui, match file_action {
                        FileAction::Import => "Import",
                        FileAction::ImportCodesXer => "Import Codes from XER",
                        FileAction::ImportCodesXml => "Import Codes from XML",
                        FileAction::ImportThresholdsXer => "Import Thresholds from XER",
                        FileAction::ImportObsXer => "Import OBS from XER",
                        FileAction::ImportObsXml => "Import OBS from XML",
                        FileAction::ImportResourcesXer | FileAction::ImportRolesXer => "Import",
                        FileAction::ExportSam|FileAction::ExportCsv|FileAction::ExportXer|FileAction::ExportGroupXer|FileAction::ExportXerNames|FileAction::ExportXerSourceEdits|FileAction::ExportSource|FileAction::ExportXml|FileAction::ExportResourcesXer|FileAction::ExportRolesXer => "Export",
                        FileAction::Backup => "Back Up Workspace",
                        FileAction::OpenWorkspace => "Open Workspace",
                        FileAction::NewWorkspace => "New Workspace",
                    });
                    crate::kit::rule(ui);
                    if let Some(direction)=match file_action {FileAction::Import=>Some(crate::import_export_wizards::Direction::Import),FileAction::ExportSam|FileAction::ExportCsv|FileAction::ExportXer|FileAction::ExportGroupXer|FileAction::ExportXerNames|FileAction::ExportXerSourceEdits|FileAction::ExportXml=>Some(crate::import_export_wizards::Direction::Export),_=>None} {crate::import_export_wizards::show(ui,direction);}
                    if *file_action==FileAction::Import && !crate::app::in_tryout() {if let Some(next)=crate::exchange_formats_ui::import_tabs(ui,crate::exchange_formats_ui::ImportTab::Sam,path,false){replacement=Some(next);}}
                    if *file_action==FileAction::ExportSource {ui.label(tr("Saves the file the project was imported from, exactly as it was. Your later edits and SAM's calculated dates are not included."));}
                    if matches!(file_action,FileAction::ExportSam|FileAction::ExportCsv|FileAction::ExportXer|FileAction::ExportGroupXer|FileAction::ExportXerNames|FileAction::ExportXerSourceEdits|FileAction::ExportXml) {
                        let previous=*file_action;
                        ui.horizontal_wrapped(|ui| {
                            if !crate::app::in_tryout() { ui.selectable_value(file_action,FileAction::ExportSam,tr("SAM project (.schd)")); }
                            ui.selectable_value(file_action,FileAction::ExportCsv,tr("Schedule table (.csv)"));
                            if self.session.as_ref().is_some_and(|s|s.document().source_xer.is_some()) {
                                ui.selectable_value(file_action,FileAction::ExportXer,tr("XER (.xer)"));
                                ui.selectable_value(file_action,FileAction::ExportXerNames,tr("Source name edits (.xer)"));
                                ui.selectable_value(file_action,FileAction::ExportXerSourceEdits,tr("Source names + Activity IDs (.xer)"));
                            } else {
                                ui.selectable_value(file_action,FileAction::ExportXer,tr("XER (.xer)"));
                            }
                            // The standard behaviour writes XML from any project.
                            ui.selectable_value(file_action,FileAction::ExportXml,tr("XML (.xml, .zip)"));
                            if !self.open_projects.other.is_empty()
                                && self.session.iter().chain(self.open_projects.other.values())
.any(|session| !session.document().interproject_relationships.is_empty())
                            {
                                ui.selectable_value(file_action,FileAction::ExportGroupXer,tr("Linked schedule (.xer)"));
                            }
                            if let Some(next)=crate::exchange_formats_ui::export_tabs(ui,None,path){replacement=Some(next);}
                        });
                        if previous!=*file_action {
                            *xer_preview=None;
                            let old=PathBuf::from(path.as_str());
                            let name=old.file_name().and_then(|s|s.to_str()).unwrap_or("project");
                            let base=[".schd",".sam.json",".csv",".xer",".xml",".zip"].iter().find_map(|suffix|name.strip_suffix(suffix)).unwrap_or(name);
                            let suffix=match file_action {FileAction::ExportSam=>".schd",FileAction::ExportCsv=>".csv",FileAction::ExportXml=>".xml",_=>".xer"};
                            *path=old.with_file_name(format!("{base}{suffix}")).display().to_string();
                        }
                        if *file_action==FileAction::ExportSam { crate::schd_ui::along(ui,&mut self.schd_with_records); }
                    }
                    if *file_action==FileAction::ExportXerSourceEdits { ui.label(sam_exchange::source_codes::GUIDANCE); }
                    if *file_action==FileAction::ExportXerNames {
                        ui.label(tr("Write project dates, numbering defaults, WBS parent changes and project, WBS and activity name edits into a new copy of the attached source schedule."));
                        ui.small(sam_exchange::source_names::REQUIRED_UNCHANGED);
                        ui.small(tr("Everything else in the file is kept as it was, including data SAM does not use."));
                        ui.small(tr("Dates from the original file are kept as reference values; SAM's own calculated dates are not included. Automatic scheduling, leveling, assignment-cost and calendar-conversion choices are not exported. Use SAM project (.schd) to keep all your edits."));
                    }
                    let reviewed_xer=matches!(file_action,FileAction::ExportXer|FileAction::ExportGroupXer);
                    let old_path=reviewed_xer.then(||path.clone());
                    if *file_action==FileAction::ExportXer {
                        let old_options=(export_date.clone(),currency.clone(),*xer_inputs_only);
                        if self.session.as_ref().is_some_and(|s|s.document().source_xer.is_none()) {
                            // r28 walk G1: a project made in SAM starts with today's date (this computer's clock) and the
                            // workspace's base currency, as the resource and role exports do; Preview refused the empty
                            // boxes ("Export date must be YYYY-MM-DD").
                            if export_date.is_empty() { *export_date=crate::date_picker::local_today().format("%Y-%m-%d").to_string(); }
                            if currency.is_empty() { *currency=crate::rate_display::base_currency(); }
                            crate::layout::form_grid("xer-export-fields").show(ui,|ui| {
                                date_text(ui,"Export date",export_date,crate::date_picker::Kind::Date);
                                text(ui,"Currency code",currency,"CAD");
                            });
                        }
                        ui.checkbox(xer_inputs_only,tr("Inputs only"));
                        let old_version=self.xer_export_version.clone();
                        let default_version=self.session.as_ref().map_or(sam_exchange::xer_version::DEFAULT,|s|s.default_xer_version());
                        crate::kit::row(ui, |ui| {
                            let label_response=ui.label(tr("Version"));
                            let shown=if self.xer_export_version.is_empty() {default_version} else {self.xer_export_version.as_str()}.to_owned();
                            egui::ComboBox::from_id_salt("xer-export-version").selected_text(word(shown)).show_ui(ui,|ui| {
                                for version in sam_exchange::xer_version::VERSIONS {
                                    let mut chosen=if self.xer_export_version.is_empty() {default_version.to_owned()} else {self.xer_export_version.clone()};
                                    if ui.selectable_value(&mut chosen,version.to_owned(),version).clicked() {
                                        self.xer_export_version=if version==default_version {String::new()} else {version.to_owned()};
                                    }
                                }
                            }).response.labelled_by(label_response.id);
                        });
                        if old_version!=self.xer_export_version {
                            *xer_preview=None;
                            self.xer_version_notice=!self.xer_export_version.is_empty();
                        }
                        if self.xer_version_notice {
                            // The standard message box, its wording and its one OK button (captured on the 25.12 release).
                            crate::layout::section(ui, "SAM Scheduler", |ui| {
                                ui.label(sam_exchange::xer_version::ROLE_RATE_NOTICE);
                                if crate::dialogs::column_button(ui, crate::theme::primary_button("OK")).clicked() {self.xer_version_notice=false;}
                            });
                        }
                        if old_options!=(export_date.clone(),currency.clone(),*xer_inputs_only) {
                            *xer_preview=None;
                        }
                    }
                    if matches!(file_action,FileAction::ExportResourcesXer|FileAction::ExportRolesXer) {
                        // Today on this computer's clock (it took the UTC date, a day off in the evening west of UTC).
                        if export_date.is_empty() { *export_date=crate::date_picker::local_today().format("%Y-%m-%d").to_string(); }
                        if finishes && currency.is_empty() { *currency=crate::rate_display::base_currency(); }
                        crate::layout::form_grid("xer-dictionary-fields").show(ui,|ui| {
                            date_text(ui,"Export date",export_date,crate::date_picker::Kind::Date);
                            text(ui,"Currency code",currency,"CAD");
                        });
                    }
                    path_text(ui,path,file_action.picker());
                    if old_path.as_ref().is_some_and(|old|old!=path) {
                        *xer_preview=None;
                    }
                    let dict_import=matches!(file_action,FileAction::ImportResourcesXer|FileAction::ImportRolesXer);
                    if dict_import && let Some((_,lines))=xer_preview {
                        ui.label(tr("Import Preview"));
                        egui::ScrollArea::vertical().id_salt("dictionary-import-preview").max_height(220.0).show(ui,|ui| {
                            for line in lines {ui.label(told(line.as_str()));}
                        });
                    }
                    if reviewed_xer && let Some((_,warnings))=xer_preview {
                        ui.label(tr("Export Preview"));
                        egui::ScrollArea::vertical().max_height(220.0).show(ui,|ui| {
                            for warning in warnings {ui.label(told(warning.as_str()));}
                        });
                    }
                    if matches!(file_action,FileAction::ImportObsXer|FileAction::ImportObsXml) {ui.label(tr("Reads an XER or XML file and adds the OBS elements the OBS does not hold yet, matched by name path. Nothing is removed or renamed."));}
                    if matches!(file_action,FileAction::ImportCodesXer|FileAction::ImportThresholdsXer) {ui.label(tr("Reads an XER file and shows the records it holds in Review Changes for the open project. Nothing is saved until you Commit."));}
                    if matches!(file_action, FileAction::ImportCodesXml) { ui.label(tr("Review the XML project and resource code definitions and assignments for the open project.")); }
                    let(ok,cancel)=footer(ui,if matches!(file_action,FileAction::Import|FileAction::OpenWorkspace|FileAction::ImportCodesXer|FileAction::ImportCodesXml|FileAction::ImportThresholdsXer|FileAction::ImportObsXer|FileAction::ImportObsXml){if matches!(file_action,FileAction::OpenWorkspace){"Open"}else{"Import"}}else if dict_import{if xer_preview.is_none(){"Preview"}else{"Apply"}}else if reviewed_xer && xer_preview.is_none(){"Preview"}else{"Save"});
                    close=cancel;
                    let ok=(ok||finishes)&&!(*file_action==FileAction::ExportXer&&self.xer_version_notice);
                    if ok {
                        let p=PathBuf::from(path.as_str());
                        let direction=match file_action {FileAction::Import=>Some(crate::import_export_wizards::Direction::Import),FileAction::ExportSam|FileAction::ExportCsv|FileAction::ExportXer|FileAction::ExportGroupXer|FileAction::ExportXerNames|FileAction::ExportXerSourceEdits|FileAction::ExportXml=>Some(crate::import_export_wizards::Direction::Export),_=>None};
                        if let Err(error) = file_action.check_issue_draft(self.issue_draft_changed()) {
                            outcome=Some(Err(error));
                        } else if *file_action==FileAction::Import && sam_commands::schd::is_schd(&p) {
                            schd=Some(p);
                        } else if let Some(next) = (*file_action==FileAction::Import).then(||crate::exchange_formats_ui::import_page_for(path)).flatten() {
                            replacement=Some(next);
                        } else if let Some(Err(error)) = direction.map(|d|crate::import_export_wizards::check_path(d,path)) {
                            outcome=Some(Err(error));
                        } else if let Some(refusal)=browser_file_refusal(*file_action) {
                            outcome=Some(Err(refusal));
                        } else { match file_action {
                            FileAction::Import=>{action=Some(Action::Import(p));close=true;},
                            FileAction::ImportCodesXer=>{let r=self.import_codes_xer(&p);close=r.is_ok();outcome=Some(r);},
                            FileAction::ImportCodesXml=>{let r=self.import_codes_xml(&p);close=r.is_ok();outcome=Some(r);},
                            FileAction::ImportThresholdsXer=>{let r=self.import_thresholds_xer(&p);close=r.is_ok();outcome=Some(r);},
                            FileAction::ImportObsXer=>match self.import_obs_xer(&p) {
                                Ok(next) => replacement = Some(next),
                                Err(error) => outcome = Some(Err(error)),
                            },
                            FileAction::ImportObsXml=>match self.import_obs_xml(&p) {
                                Ok(next) => replacement = Some(next),
                                Err(error) => outcome = Some(Err(error)),
                            },
                            FileAction::OpenWorkspace|FileAction::NewWorkspace=>{action=Some(Action::Workspace(p,*file_action==FileAction::NewWorkspace));close=true;},
                            FileAction::Backup=>outcome=Some(self.store.as_ref().ok_or_else(||"No workspace".into()).and_then(|s|s.backup(&p)).map(|()|format!("Backup verified: {}",p.display()))),
                            FileAction::ExportXer=>{
                                use sam_commands::xer_export::Mode;
                                let mode=if *xer_inputs_only {Mode::Inputs} else {Mode::Calculated};
                                let version=if self.xer_export_version.is_empty() {self.session.as_ref().map_or(sam_exchange::xer_version::DEFAULT,|s|s.default_xer_version()).to_owned()} else {self.xer_export_version.clone()};
                                let version=version.as_str();
                                // The wizard's Finish makes the preview and saves the file it approves in one go; the button here does one of them.
                                let mut result=Ok(None);
                                for _ in 0..if finishes {2} else {1} {
                                result=self.session.as_ref().ok_or_else(||"No open project".to_owned()).and_then(|session|{
                                    // A shared project is not in the local workspace: its OBS and saved revision are not read there.
                                    let shared=self.lan.active();
                                    let obs=if shared {None} else {self.store.as_ref().map(|st|st.obs()).transpose()?};
                                    if let Some((approved,_))=xer_preview {
                                        if let (Some(store),false)=(&self.store,shared) {
                                            if store.load(&session.document().input.project.id)?.revision!=session.revision() {
                                                return Err("The saved project revision changed. Reopen it before exporting.".into());
                                            }
                                        }
                                        if let Some((preview,bytes))=self.stored_export_base(session,&p,export_date,currency,mode,version,obs.as_ref())? {
                                            if preview.approval_sha256!=*approved {
                                                return Err("The export preview changed. Review it again before saving the XER. Nothing was saved.".into());
                                            }
                                            sam_commands::xer_export::publish_export(&p,&bytes)?;
                                            return Ok(Some(format!("Exported {} XER to {}.",if preview.report.calculated_dates_included {"calculated"} else {"inputs-only"},p.display())));
                                        }
                                        let report=commit_xer_file(session,&p,export_date,currency,obs.as_ref(),mode,version,approved)?;
                                        Ok(Some(format!("Exported {} XER to {}.",if report.calculated_dates_included {"calculated"} else {"inputs-only"},p.display())))
                                    } else {
                                        if let Some((preview,_))=self.stored_export_base(session,&p,export_date,currency,mode,version,obs.as_ref())? {
                                            *xer_preview=Some((preview.approval_sha256,preview.report.warnings));
                                            return Ok(None);
                                        }
                                        let preview=session.preview_xer_export_version(&p,export_date,currency,obs.as_ref(),mode,version)?;
                                        *xer_preview=Some((preview.approval_sha256,preview.report.warnings));
                                        Ok(None)
                                    }
                                });
                                if !matches!(result,Ok(None)) {break;}
                                }
                                let unseen=if finishes {xer_preview.as_ref().map_or(0,|(_,notes)|notes.len())} else {0};
                                match result {
                                    Ok(Some(message)) if unseen>0=>{let what=if message.starts_with("Exported calculated") {"calculated"} else {"inputs-only"};outcome=Some(Ok(format!("Exported {what} XER to {}. Notes on what the file leaves out: {unseen}. To read them, choose Options... in File > Export, then Preview.",p.display())));},
                                    Ok(Some(message))=>outcome=Some(Ok(message)),
                                    Ok(None)=>{},
                                    Err(error)=>{*xer_preview=None;outcome=Some(Err(error));}
                                }
                            },
                            FileAction::ExportGroupXer=>{
                                let result=self.review_open_group_xer(&p,xer_preview.as_ref().map(|(hash,_)|hash.as_str()));
                                match result {
                                    Ok((Some(review),_))=>*xer_preview=Some(review),
                                    Ok((None,Some(message)))=>outcome=Some(Ok(message)),
                                    Ok((None,None))=>{},
                                    Err(error)=>{*xer_preview=None;outcome=Some(Err(error));}
                                }
                            },
                            FileAction::ExportSource=>outcome=Some(self.session.as_ref().ok_or_else(||"No open project".into()).and_then(|s|export_original_xer_file(s,&p)).map(|()|format!("Exported unchanged original source schedule: {}",p.display()))),
                            FileAction::ExportXml=>outcome=Some(self.session.as_ref().ok_or_else(||"No open project".into()).and_then(|s|export_xml_file(s,&p)).map(|r|{let said=if r.unchanged { format!("Exported the imported XML unchanged: {}.",p.display()) } else { format!("Exported XML with {} edited elements: {}. Dates in the file are the imported ones; they are recalculated when the file is scheduled again.",r.edits.len(),p.display()) }; export_notes(said,&r.not_written)})),
                            FileAction::ExportXerSourceEdits=>outcome=Some(self.session.as_ref().ok_or_else(||"No open project".into()).and_then(|s|export_xer_source_edits_file(s,&p)).map(|r|export_notes(format!("Exported {} source edits: {}. Dates remain reference values; no scheduling performed.",r.edits.len(),p.display()),&r.warnings))),
                            FileAction::ExportXerNames=>outcome=Some(self.session.as_ref().ok_or_else(||"No open project".into()).and_then(|s|export_xer_names_file(s,&p)).map(|r|export_notes(format!("Exported {} source edits: {}. Other source schedule data is unchanged.",r.edits.len(),p.display()),&r.warnings))),
                            FileAction::ImportResourcesXer|FileAction::ImportRolesXer=>{
                                let which=if *file_action==FileAction::ImportResourcesXer {sam_commands::dictionary_plan::Which::Resources} else {sam_commands::dictionary_plan::Which::Roles};
                                let read=crate::files::read(&p).map_err(|e|format!("Could not read {}: {e}",p.display()));
                                let planned=read.and_then(|bytes|{
                                    let hash=sam_domain::sha256(&bytes);
                                    let session=self.session.as_ref().ok_or_else(||"No open project".to_owned())?;
                                    sam_commands::dictionary_plan::plan(session.document(),&bytes,which).map(|plan|(hash,plan))
                                });
                                match planned {
                                    Err(error)=>{*xer_preview=None;outcome=Some(Err(error));}
                                    Ok((hash,plan))=>match xer_preview.as_ref().map(|(approved,_)|approved==&hash) {
                                        Some(true)=>{
                                            let total=plan.commands.len();
                                            let mut done=0;
                                            let mut failure=None;
                                            for command in plan.commands {
                                                match self.apply(command) {Ok(())=>done+=1,Err(error)=>{failure=Some(error);break;}}
                                            }
                                            match failure {
                                                None=>{outcome=Some(Ok(format!("Made {done} of {total} changes in the open project. Commit saves them; Undo takes them back.")));close=true;}
                                                Some(error)=>{*xer_preview=None;outcome=Some(Err(format!("Made {done} of {total} changes, then: {error}")));}
                                            }
                                        },
                                        Some(false)|None=>{*xer_preview=Some((hash,plan.lines()));},
                                    },
                                }
                            },
                            FileAction::ExportResourcesXer|FileAction::ExportRolesXer=>{
                                let which=if *file_action==FileAction::ExportResourcesXer {sam_exchange::project_export::Dictionary::Resources} else {sam_exchange::project_export::Dictionary::Roles};
                                // With no project open the standard behaviour still exports its enterprise resource and role lists; SAM builds that pool from every
                                // project of the workspace and its enterprise Roles list (resource_pool.rs, r8 look).
                                let pool=if self.session.is_some() {None} else {
                                    let ids:Vec<String>=self.projects.items.iter().filter(|r|!r.group).map(|r|r.id.clone()).collect();
                                    match self.store.as_ref() {
                                        Some(store)=>Some(crate::resource_pool::document(store,&ids)),
                                        None=>Some(Err("No workspace is open".to_owned())),
                                    }
                                };
                                let result=match (self.session.as_ref().map(|s|Ok::<_,String>(s.document().clone())),pool) {
                                    (Some(doc),_)=>doc,
                                    (None,Some(pool))=>pool,
                                    (None,None)=>Err("No workspace is open".to_owned()),
                                }.and_then(|doc|{
let made=sam_exchange::project_export::export_dictionary(&doc,export_date,currency,which)?;
                                    crate::files::write_new_io(&p,&made.bytes).map_err(|e|format!("Could not create {}: {e}. An existing file is never replaced.",p.display()))?;
                                    Ok(format!("Exported {} to {}.",if which==sam_exchange::project_export::Dictionary::Resources {"resources"} else {"roles"},p.display()))
                                });
                                outcome=Some(result);
                            },
                            FileAction::ExportSam=>outcome=Some(self.export_sam_project(&p)),
                            FileAction::ExportCsv=>outcome=Some(self.session.as_ref().ok_or_else(||"No open project".into()).and_then(|s|export_csv_file(s,&p)).map(|()|format!("Exported {}",p.display()))),
                        }}
                    }
                },
                Dialog::History {id}=>{
                    crate::theme::heading(ui, format!("Revision History \u{2014} {id}"));
                    {
                    ui.label(tr("Restore brings back the old inputs. Commit saves them as a new version, even if the current project is damaged."));
                    if let Some(store)=&self.store {match store.history(id){
                        Ok(revisions)=>{if revisions.is_empty(){ui.label(tr("No committed revisions are available."));}
                            // One row per committed revision, newest first: what that revision held and how it differs from the one before.
                            // Read once per opening (cached against the newest revision), not on every frame.
                            let facts_key=egui::Id::new(("revision-history-facts",id.as_str(),revisions.first().copied()));
                            let facts:Vec<(i64,Option<(usize,usize,String)>)>=match ui.data(|d|d.get_temp::<Vec<(i64,Option<(usize,usize,String)>)>>(facts_key)) {
                                Some(found)=>found,
                                None=>{
                                    let read:Vec<(i64,Option<(usize,usize,String)>)>=revisions.iter().take(60).map(|r|(*r,store.load_revision(id,*r).ok().map(|st|(st.document.input.activities.len(),st.document.input.relationships.len(),st.document.input.project.data_date.clone())))).collect();
                                    ui.data_mut(|d|d.insert_temp(facts_key,read.clone()));
                                    read
                                }
                            };
                            let newest=revisions.first().copied();
                            egui::ScrollArea::vertical().max_height(350.).show(ui,|ui|{
                                crate::layout::table_grid("revision-history-list").striped(true).show(ui,|ui|{
                                    for h in ["Revision","Data date","Contents","Change from the one before",""] {crate::theme::strong(ui, h);}
                                    ui.end_row();
                                    for (n,(r,fact)) in facts.iter().enumerate(){
                                        ui.label(if Some(*r)==newest {trs(format!("{r} (current)"))} else {r.to_string()});
                                        match fact {
                                            Some((acts,rels,date))=>{
                                                ui.label(if date.is_empty() {"\u{2014}".to_string()} else {date.clone()});
                                                ui.label(trs(format!("{acts} activities, {rels} relationships")));
                                                let note=match facts.get(n+1).and_then(|f|f.1.as_ref()) {
                                                    Some((pa,pr,_))=>{
                                                        let (da,dr)=(*acts as i64-*pa as i64,*rels as i64-*pr as i64);
                                                        if da==0 && dr==0 {"Same counts".to_string()} else {let mut t=Vec::new();if da!=0 {t.push(format!("{:+} activities",da));}if dr!=0 {t.push(format!("{:+} relationships",dr));}t.join(", ")}
                                                    },
                                                    None=>if n+1==facts.len() && revisions.len()==facts.len() {"First saved version".to_string()} else {String::new()},
                                                };
                                                ui.label(told(note));
                                            },
                                            None=>{ui.label("");ui.label(tr("Could not be read"));ui.label("");}
                                        }
                                        let across=ui.ctx().content_rect().width()>1100.;
                                        // One under the other where both beside each other would reach past the window.
                                        ui.with_layout(if across {egui::Layout::left_to_right(egui::Align::Center)} else {egui::Layout::top_down(egui::Align::Min)},|ui|{
                                            if ui.button(trs(format!("Restore revision {r}"))).clicked(){action=Some(Action::Recover(id.clone(),*r));close=true;}
                                            if ui.button(trs(format!("Export revision {r}\u{2026}"))).clicked(){replacement=Some(Dialog::ExportRevision{id:id.clone(),revision:*r,path:store.path().parent().unwrap_or(Path::new(".")).join(recovery_name(id,*r)).display().to_string()});}
                                        });
                                        ui.end_row();
                                    }
                                });
                            });
                            if revisions.len()>facts.len() {ui.small(trs(format!("Showing the newest {} of {} revisions.",facts.len(),revisions.len())));}
                        },
                        Err(e)=>outcome=Some(Err(e))
                    }}
                    }
                    if crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(){close=true;}
                },
                Dialog::ImportXer {path,encoding,context,manager_policy,globals}=>{
                    crate::theme::heading(ui, "Import");crate::kit::rule(ui);
                    let shared = self.import_server().is_some();
                    if let Some(next)=crate::exchange_formats_ui::import_tabs(ui,crate::exchange_formats_ui::ImportTab::Xer,path,shared){replacement=Some(next);}
                    path_text(ui,path,crate::file_picker::Kind::Open);
                    crate::layout::form_grid("xer-import").show(ui,|ui| {
                        let label=ui.label(tr("File encoding"));
                        let shown = |name: &str| crate::xer_letters::caption(name);
                        egui::ComboBox::from_id_salt("encoding").width(crate::kit::within(ui, 310.)).selected_text(shown(encoding)).show_ui(ui,|ui| {
                            for name in crate::xer_letters::CHOICES { ui.selectable_value(encoding, name.into(), shown(name)); }
                        }).response.labelled_by(label.id);ui.end_row();
                    });
                    crate::xer_letters::names(ui, path, encoding);
                    // The browser try-out has no workspace lists to keep or update: no Global Data choices there.
                    if !crate::app::in_tryout() { ui.add_space(crate::layout::SP_SM);crate::theme::strong(ui, tr("Global Data")); }
                    #[cfg(target_arch = "wasm32")]
                    let mut waiting_policy = sam_domain::obs::ImportPolicy::default();
                    #[cfg(target_arch = "wasm32")]
                    let policy = {
                        // The browser asks the server as a job; until it answers the choice shows its default.
                        if manager_policy.is_none() {
                            let loaded = if shared {
                                match sam_lan_client::Client::from_env(&self.import_server().unwrap_or_default()).ok() {
                                    Some(client) => match browser_call::call("xer-preferences", || async move {
                                        client.admin_get::<sam_domain::admin_preferences::Preferences>("/api/v1/admin/preferences").await.map_err(|e| e.to_string())
                                    }) {
                                        Err(e) if browser_call::is_busy(&e) => None,
                                        answer => Some(answer.ok().map(|p| p.settings.xer_responsible_manager).unwrap_or_default()),
                                    },
                                    None => Some(Default::default()),
                                }
                            } else {
                                Some(self.store.as_ref().and_then(|store| store.admin_preferences().ok()).map(|p| p.settings.xer_responsible_manager).unwrap_or_default())
                            };
                            if let Some(loaded) = loaded { *manager_policy = Some(loaded); }
                        }
                        match manager_policy { Some(policy) => policy, None => &mut waiting_policy }
                    };
                    #[cfg(not(target_arch = "wasm32"))]
                    let policy = manager_policy.get_or_insert_with(|| {
                        let preferences = if shared {
                            // web: blocking server call on the UI thread
                            sam_lan_client::Client::from_env(&self.lan.target().0).ok()
.and_then(|client| ui_blocking!([sam_domain::admin_preferences::Preferences] client.admin_get::<sam_domain::admin_preferences::Preferences>("/api/v1/admin/preferences")).ok())
                        } else {
                            self.store.as_ref().and_then(|store| store.admin_preferences().ok())
                        };
                        preferences.map(|p| p.settings.xer_responsible_manager).unwrap_or_default()
                    });
                    if !crate::app::in_tryout() {
                        responsible_manager_import_policy(ui, policy);
                        global_data_actions(ui, globals);
                    }
                    ui.add_space(crate::layout::SP_SM);crate::theme::strong(ui, tr("Local calculation choices"));
                    ui.small(tr("These choices are not established by the imported XER fields."));
                    ui.checkbox(&mut context.automatic_scheduling,tr("Schedule automatically when a change affects dates"));
                    ui.checkbox(&mut context.level_during_scheduling,tr("Level resources during scheduling"));
                    ui.checkbox(&mut context.recalculate_assignment_costs,tr("Recalculate assignment costs after scheduling"));
                    ui.checkbox(&mut context.admin_use_assigned_calendar_conversions,tr("Use assigned calendar conversion factors"));
                    let(ok,cancel)=footer(ui,"Preview Import");close=cancel;let ok=ok||finishes;
                    let stored_ids:std::collections::BTreeSet<String>=self.store.as_ref().and_then(|s|s.list().ok()).map(|l|l.into_iter().map(|p|p.id).collect()).unwrap_or_default();
                    browser_call::show_working(ui);
                    if (ok || browser_call::working(ui.ctx(), "shared-import-preview")) && shared {
                        use sam_commands::obs_import::{FileRequest, FileSource};
                        let (file, encoding, policy, context) = (path.clone(), encoding.clone(), *policy, context.clone());
                        match self.begin_shared_compat_import(move || crate::files::read_xer(Path::new(&file)).and_then(|bytes| sam_exchange::code_page::told(bytes, &encoding)).map(|(bytes, encoding)| FileRequest {
                            source: FileSource::Xer { bytes, encoding: encoding.name().to_owned(), policy },
                            context, expected_revisions: Default::default(), new_copies: Default::default(),
                        })) {
                            Ok(dialog) => replacement = Some(dialog),
                            Err(error) if browser_call::is_busy(&error) => {}
                            Err(error) => outcome = Some(Err(error)),
                        }
                    } else if ok && crate::app::in_tryout() {
                        // The browser try-out reads the brought file into memory (no workspace review).
                        #[cfg(target_arch = "wasm32")]
                        match crate::tryout::import_xer_file(Path::new(path), encoding.as_str()) {
                            Ok(document) => { action = Some(Action::ImportDocument(Box::new(document))); close = true; }
                            Err(error) => outcome = Some(Err(error)),
                        }
                    } else if ok {match {let existing=self.store.as_ref().and_then(|s|sam_commands::workspace_global_data(s).ok()).unwrap_or_default();sam_commands::preview_workspace_xer_told(Path::new(path),encoding,context.clone(),&existing.with_actions(*globals))} {
                        Ok(projects) => {
                            use sam_commands::xer_import_actions::{self, ImportAction};
                            let choices = projects.iter().map(|p| {
                                let id = p.document.input.project.id.clone();
                                let action = if stored_ids.contains(&id) { ImportAction::Exclude } else { ImportAction::CreateNew };
                                (id, action)
                            }).collect();
                            let review = if projects.iter().all(|p| !stored_ids.contains(&p.report.project_id)) {
                                self.store.as_ref().and_then(|store| xer_import_actions::review_with_policy(store, &projects, &choices, *policy).ok())
                            } else {
                                None
                            };
                            replacement = Some(Dialog::XerImportActions { projects, choices, manager_policy: *policy, review });
                        }
                        Err(e)=>outcome=Some(Err(e)),
                    }}
                },
                Dialog::ImportXml {path,context}=>{
                    crate::theme::heading(ui, "Import");crate::kit::rule(ui);
                    let shared = self.import_server().is_some();
                    if let Some(next)=crate::exchange_formats_ui::import_tabs(ui,crate::exchange_formats_ui::ImportTab::Xml,path,shared){replacement=Some(next);}
                    ui.label(told(crate::xml_exchange_ui::IMPORT_HELP));
                    path_text(ui,path,crate::file_picker::Kind::Open);
                    ui.add_space(crate::layout::SP_SM);crate::theme::strong(ui, tr("Local calculation choices"));
                    ui.small(tr("These choices are not established by the imported XML."));
                    ui.checkbox(&mut context.automatic_scheduling,tr("Schedule automatically when a change affects dates"));
                    ui.checkbox(&mut context.level_during_scheduling,tr("Level resources during scheduling"));
                    ui.checkbox(&mut context.recalculate_assignment_costs,tr("Recalculate assignment costs after scheduling"));
                    ui.checkbox(&mut context.admin_use_assigned_calendar_conversions,tr("Use assigned calendar conversion factors"));
                    let(ok,cancel)=footer(ui,"Preview Import");close=cancel;let ok=ok||finishes;
                    browser_call::show_working(ui);
                    if (ok || browser_call::working(ui.ctx(), "shared-import-preview")) && shared {
                        use sam_commands::obs_import::{FileRequest, FileSource};
                        let (file, context) = (path.clone(), context.clone());
                        match self.begin_shared_compat_import(move || crate::files::read_xml(Path::new(&file)).map(|bytes| FileRequest {
                            source: FileSource::Xml { bytes }, context, expected_revisions: Default::default(), new_copies: Default::default(),
                        })) {
                            Ok(dialog) => replacement = Some(dialog),
                            Err(error) if browser_call::is_busy(&error) => {}
                            Err(error) => outcome = Some(Err(error)),
                        }
                    } else if ok && crate::app::in_tryout() {
                        // The browser try-out reads the brought file into memory (no workspace review).
                        let read = crate::files::read_xml(Path::new(path))
.and_then(|bytes| sam_exchange::xml_import::preview_packet(bytes, context.clone()).map_err(|e| e.to_string()));
                        match read {
                            Ok(previews) if previews.len() == 1 => {
                                if let Some(preview) = previews.into_iter().next() {
                                    action = Some(Action::ImportDocument(Box::new(preview.document)));
                                    close = true;
                                }
                            }
                            Ok(previews) if previews.is_empty() => outcome = Some(Err("The file holds no project. Nothing was imported.".into())),
                            Ok(_) => outcome = crate::app::tryout_locked("Importing a file of several projects at once").map(Ok),
                            Err(error) => outcome = Some(Err(error)),
                        }
                    } else if ok {match sam_commands::xml_exchange::import_packet_check(Path::new(path),context.clone()) {
                        Ok(previews)=>{
                            let saved = self.store.as_ref().and_then(|s| s.list().ok()).unwrap_or_default();
                            let stored = saved.iter().map(|s| s.id.clone()).collect();
                            let projects = previews.into_iter().map(|p| {
                                let expected_revision = saved.iter().find(|s| s.id == p.document.input.project.id).map(|s| s.revision);
                                (Box::new(p.document), Box::new(p.report), expected_revision)
                            }).collect();
                            replacement=Some(Dialog::XmlPreview{projects, copies: Default::default(), stored});
                        }
                        Err(e)=>outcome=Some(Err(e)),
                    }}
                },
                Dialog::XmlPreview {projects, copies, stored}=>{
                    crate::theme::heading(ui, "XML Import Preview");
                    if projects.len() > 1 { ui.label(trs(format!("{} projects in this file", projects.len()))); }
                    // r36-A: a stored ID is replaced or added as a copy, as the XER import offers; the new ID is named.
                    let ids: Vec<String> = projects.iter().map(|(_, report, _)| report.project_id.clone()).collect();
                    let planned = sam_commands::obs_import::planned_copy_ids(&ids, copies, stored);
                    // A file with many notes made this window taller than the screen, with Continue above its top edge:
                    // the summaries scroll between the heading and the buttons.
                    egui::ScrollArea::vertical().id_salt("xml-import-preview").max_height((ui.ctx().content_rect().height() - 200.).max(160.)).show(ui, |ui| {
                        for (i, (_, report, expected_revision)) in projects.iter().enumerate() {
                            crate::kit::rule(ui);
                            crate::xml_exchange_ui::summary(ui,report);
                            if let Some(revision) = expected_revision {
                                let id = &report.project_id;
                                let mut copy = copies.contains(id);
                                crate::kit::row(ui, |ui| {
                                    let label = ui.label(trs(format!("{id} is already in this workspace")));
                                    egui::ComboBox::from_id_salt(("xml-import-action", i)).selected_text(if copy { tr("Add as copy") } else { tr("Replace Project") }).show_ui(ui, |ui| {
                                        ui.selectable_value(&mut copy, false, tr("Replace Project"));
                                        ui.selectable_value(&mut copy, true, tr("Add as copy"));
                                    }).response.labelled_by(label.id);
                                });
                                if copy {
                                    copies.insert(id.clone());
                                } else {
                                    copies.remove(id);
                                }
                                match (copy, planned.as_ref().ok().and_then(|p| p.get(id))) {
                                    (true, Some(new)) => { ui.label(trs(format!("{id} is already in this workspace, so this copy is added as a new project {new}. The stored project is not changed."))); }
                                    (true, None) => { ui.label(trs(format!("{id} cannot be added as a copy. Choose Replace Project."))); }
                                    (false, _) => { ui.label(trs(format!("Replace {id} (version {revision}). Revision History keeps the current project."))); }
                                }
                            }
                        }
                    });
                    if let Err(error) = &planned { ui.label(told(error.as_str())); }
                    let replacing = projects.iter().any(|(_, report, r)| r.is_some() && !copies.contains(&report.project_id));
                    let copying = projects.iter().any(|(_, report, r)| r.is_some() && copies.contains(&report.project_id));
                    let(ok,cancel)=footer(ui,if replacing { "Review Replacement" } else if copying { "Review Import" } else { "Continue" });close=cancel;
                    if ok {
                        // Replacements keep their stored revision; a copy is a new project (revision 0) under its new ID.
                        let mut members: Vec<(i64, sam_domain::workspace::ProjectDocument)> = projects.iter().map(|(d, report, r)| {
                            (if copies.contains(&report.project_id) { 0 } else { r.unwrap_or(0) }, (**d).clone())
                        }).collect();
                        match sam_commands::obs_import::add_copies(&mut members, copies, stored) {
                            Ok(_) => {
                                action = Some(if replacing || copying {
                                    Action::ReviewXmlReplacement(members)
                                } else {
                                    Action::ImportCompatProjects(members.into_iter().map(|(_, d)| d).collect(), Default::default())
                                });
                                close = true;
                            }
                            Err(error) => outcome = Some(Err(error)),
                        }
                    }
                },
                Dialog::SharedImportChoices {request, file_ids, held, stored, copies}=>{
                    crate::theme::heading(ui, "Projects Already on the Server");
                    ui.small(tr("Choose for each project. Replace keeps the previous version in Revision History. Add as copy stores the file's project as a new project (ID-1, ID-2 ...) and leaves the stored one as it is."));
                    let planned = sam_commands::obs_import::planned_copy_ids(file_ids, copies, stored);
                    egui::ScrollArea::vertical().id_salt("shared-import-choices").max_height(360.).show(ui, |ui| {
                        for (i, (id, revision)) in held.iter().enumerate() {
                            crate::kit::rule(ui);
                            let mut copy = copies.contains(id);
                            crate::kit::row(ui, |ui| {
                                let label = ui.label(trs(format!("{id} is already on the server")));
                                egui::ComboBox::from_id_salt(("shared-import-action", i)).selected_text(if copy { tr("Add as copy") } else { tr("Replace Project") }).show_ui(ui, |ui| {
                                    ui.selectable_value(&mut copy, false, tr("Replace Project"));
                                    ui.selectable_value(&mut copy, true, tr("Add as copy"));
                                }).response.labelled_by(label.id);
                            });
                            if copy {
                                copies.insert(id.clone());
                            } else {
                                copies.remove(id);
                            }
                            match (copy, planned.as_ref().ok().and_then(|p| p.get(id))) {
                                (true, Some(new)) => { ui.label(trs(format!("{id} is already on the server, so this copy is added as a new project {new}."))); }
                                (true, None) => { ui.label(trs(format!("{id} cannot be added as a copy. Choose Replace Project."))); }
                                (false, _) => { ui.label(trs(format!("Replace {id} (version {revision}). Revision History keeps the current project."))); }
                            }
                        }
                    });
                    if let Err(error) = &planned { ui.label(told(error.as_str())); }
                    let (ok, cancel) = footer(ui, "Preview Import");
                    close = cancel;
                    browser_call::show_working(ui);
                    if ok || browser_call::working(ui.ctx(), "shared-import-choices") {
                        match self.finish_shared_compat_import(request.clone(), held, copies) {
                            Ok(dialog) => { replacement = Some(dialog); }
                            Err(error) if browser_call::is_busy(&error) => {}
                            Err(error) => outcome = Some(Err(error)),
                        }
                    }
                },
                Dialog::XerImportActions {projects, choices, manager_policy, review}=>{
                    use sam_commands::xer_import_actions::{self, ImportAction};
                    crate::theme::heading(ui, "Source Import Preview");
                    ui.small(tr("Replace Project keeps the previous version in Revision History. Create New Project on an ID already in the workspace adds a copy as ID-1, ID-2 and so on, so two updates can be compared. Only projects with no links from kept projects can be excluded."));
                    let previous_policy = *manager_policy;
                    responsible_manager_import_policy(ui, manager_policy);
                    if *manager_policy != previous_policy {
                        *review = None;
                    }
                    egui::ScrollArea::vertical().id_salt("xer-import-preview").max_height(360.).show(ui, |ui| {
                        for (i, project) in projects.iter().enumerate() {
                            let report = &project.report;
                            let id = &report.project_id;
                            let selected = choices.get_mut(id).expect("each XER project has an action");
                            crate::kit::row(ui, |ui| {
                                let label = ui.label(format!("{id} · {}", project.document.name));
                                let before = *selected;
                                egui::ComboBox::from_id_salt(("xer-import-action", i)).selected_text(told(selected.label())).show_ui(ui, |ui| {
                                    for choice in [ImportAction::CreateNew, ImportAction::Replace, ImportAction::Exclude] {
                                        ui.selectable_value(selected, choice, told(choice.label()));
                                    }
                                }).response.labelled_by(label.id);
                                if before != *selected {
                                    *review = None;
                                }
                            });
                            if let Some(row) = review.as_ref().and_then(|approval| approval.rows.get(i)) {
                                ui.label(told(&row.note));
                            }
                            egui::CollapsingHeader::new(trs(format!("{id} import details")))
.default_open(projects.len() == 1)
.show(ui, |ui| source_summary(ui, report));
                        }
                        if let Some(obs) = review.as_ref().and_then(|approval| approval.obs.as_ref()) {
                            crate::kit::rule(ui);
                            project_import_review(ui, obs, &[]);
                        }
                    });
                    let (ok, cancel) = footer(ui, if review.is_some() { "Commit Import" } else { "Preview Import Actions" });
                    close = cancel;
                    if ok {
                        if let Some(approval) = review.as_ref() {
                            action = Some(Action::ImportWithActions(std::mem::take(projects), std::mem::take(choices), *manager_policy, approval.preview_sha256.clone()));
                            close = true;
                        } else {
                            match self.store.as_ref().ok_or("No workspace".to_owned()).and_then(|store| xer_import_actions::review_with_policy(store, projects, choices, *manager_policy)) {
                                Ok(approval) => *review = Some(approval),
                                Err(error) => outcome = Some(Err(error)),
                            }
                        }
                    }
                },
                Dialog::ReviewedObsDirectory {change, notes, preview} => {
                    crate::theme::heading(ui, "Review OBS Import");
                    ui.label(trs(format!("Adds {} OBS element(s).", change.upsert.len())));
                    egui::ScrollArea::vertical().max_height(360.).show(ui, |ui| {
                        for note in notes { ui.label(told(note.as_str())); }
                    });
                    let (ok, cancel) = footer(ui, "Commit Import");
                    close = cancel;
                    if ok {
                        let result = self.commit_obs_directory(change, &preview.preview_sha256);
                        close = result.is_ok();
                        outcome = Some(result);
                    }
                },
                Dialog::ReviewedObsImport {members, preview} => {
                    crate::theme::heading(ui, "Review Project Import");
                    egui::ScrollArea::vertical().max_height(360.).show(ui, |ui| {
                        project_import_review(ui, preview, &[]);
                    });
                    let (ok, cancel) = footer(ui, "Commit Import");
                    close = cancel || ok;
                    if ok {
                        action = Some(Action::CommitObsImport(members.clone(), preview.policy, preview.preview_sha256.clone()));
                        action_approved = true;
                    }
                },
                Dialog::ReviewedSharedCompatImport {origin, request, preview} => {
                    crate::theme::heading(ui, "Review Shared Project Import");
                    ui.label(origin.as_str());
                    if let sam_commands::obs_import::FileSource::Xer { policy, .. } = &request.source {
                        ui.label(trs(format!("Responsible Manager · {}", policy.label())));
                    }
                    if let Some(workbook) = &preview.workbook {
                        ui.label(trs(format!("Excel workbook · {} bytes", workbook.bytes)));
                        for project in &workbook.projects {
                            ui.label(trs(format!("{} · {} activities · {} relationships · {} WBS rows",
                                project.id, project.activities, project.relationships, project.wbs_rows)));
                        }
                    }
                    egui::ScrollArea::vertical().max_height(360.).show(ui, |ui| {
                        project_import_review(ui, &preview.import, &preview.access_changes);
                    });
                    let (ok, cancel) = footer(ui, "Commit Import");
                    close = cancel;
                    if ok || browser_call::working(ui.ctx(), "shared-import") {
                        #[cfg(not(target_arch = "wasm32"))]
                        let sent = sam_lan_client::Client::from_env(origin).and_then(|client| {
                            ui_blocking!([sam_commands::obs_import::SharedPreview] client.commit_compat_import(request.clone(), &preview.preview_sha256).map_err(|e| e.to_string()))
                        });
                        // The browser sends it as a job and asks again each frame until the server answers.
                        #[cfg(target_arch = "wasm32")]
                        let sent = sam_lan_client::Client::from_env(origin).and_then(|client| {
                            let (request, sha) = (request.clone(), preview.preview_sha256.clone());
                            browser_call::call("shared-import", || async move {
                                client.commit_compat_import(request, &sha).await.map_err(|e| e.to_string())
                            })
                        });
                        if !matches!(&sent, Err(e) if browser_call::is_busy(e)) {
                            let result = sent.map(|receipt| format!("Imported {} shared project(s).", receipt.import.projects.len()));
                            close = result.is_ok();
                            outcome = Some(result);
                        }
                    }
                },
                Dialog::SourceReport {report}=>{
                    crate::theme::heading(ui, "Source Report");source_summary(ui,report);
                    if crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked(){close=true;}
                },
                Dialog::ExportRevision {id,revision,path}=>{
                    crate::theme::heading(ui, format!("Export Revision {revision}"));ui.label(trs(format!("Project: {id}")));
                    ui.label(tr("Save the last saved state of the project as a file, even if this version cannot open it. The file may need repair before it can be opened."));
                    path_text(ui,path,crate::file_picker::Kind::Save);
                    let(ok,cancel)=footer(ui,"Export Recovery File");close=cancel;
                    if ok {outcome=Some(FileAction::ExportSam.check_issue_draft(self.issue_draft_changed()).and_then(|()| self.store.as_ref().ok_or_else(||"No workspace".into())).and_then(|s|sam_commands::export_revision(s,id,*revision,Path::new(path))).map(|r|format!("Exported revision {} ({} bytes): {}",r.revision,r.bytes,path)));}
                },
                Dialog::Unsaved=>{
                    crate::theme::heading(ui, "Commit Changes?");ui.label(tr("The open project has uncommitted changes."));ui.add_space(crate::layout::SP_MD);
                    crate::kit::row(ui, |ui| {
                        if ui.add(crate::kit::cmd("Commit and Continue")).clicked() {
                            if self.lan.active() {
                                outcome = Some(self.start_shared_commit(ctx));
                            } else {
                                let result = self.save();
                                if result.is_ok() {
                                    if self.dialog.is_none() { action=self.pending.take(); action_approved=true; }
                                    close=true;
                                }
                                outcome = Some(result);
                            }
                        }
                        if ui.add(crate::kit::cmd("Discard Changes")).clicked() {
                            match self.discard_shared_duration() {
                                Ok(()) => { action=self.pending.take(); action_approved=true; close=true; }
                                Err(error) => outcome = Some(Err(error)),
                            }
                        }
                        if crate::dialogs::column_button(ui, crate::kit::cmd("Cancel")).clicked(){self.pending=None;close=true;}
                    });
                },
                Dialog::Help(state)=>{ crate::help::show(ui, state, &mut close); },
                Dialog::WhatsNew=>{ crate::help::show_whats_new(ui, &mut close); },
                Dialog::ProblemReport(report)=>{ if report.show(ui, false).is_some() { close = true; } },
                Dialog::About=>{
                    // The standard About: tabs About and System, each a memo; Copy on System.
                    let workspace = self.workspace_path.display().to_string();
                    let (done, copied) = crate::about_ui::show(ui, &workspace);
                    if done { close = true; }
                    if copied { outcome = Some(Ok("Copied the About text.".into())); }
                },
            }
            });
            });
            // On a phone the buttons are in the bar, always in sight.
            let in_sight = column_bottom(ui).is_some_and(|bottom| crate::kit::small(ui.ctx()) || bottom <= ui.ctx().content_rect().bottom());
            ui.ctx().data_mut(|d| d.insert_temp(beside, in_sight));
            // Every dialog's Help button: one shared button in this frame.
            crate::dialog_help::footer(ui, &dialog);
            column_reserve(ui);
            crate::dialog_help::set_current(ui.ctx(), None);
            if cross {
                let frame = ui.min_rect();
                let corner = egui::Rect::from_min_size(egui::pos2(frame.right() - CROSS, frame.top()), egui::Vec2::splat(CROSS));
                let pressed = ui.scope_builder(egui::UiBuilder::new().max_rect(corner), |ui| crate::theme::close_cross(ui, CROSS, CLOSE_THIS)).inner;
                if pressed.on_hover_text(tr(CLOSE_THIS)).clicked() { ui.close(); }
            }
        });
        if failed_draft.is_some_and(|before| before != format!("{dialog:?}")) {
            if self.dialog_error.as_deref() == Some(self.message.as_str()) {
                self.report(Ok("Entry changed; the earlier error is cleared.".into()));
            }
            self.dialog_error = None;
            ctx.request_repaint();
        }
        if let Some(result) = outcome {
            self.dialog_error = result.as_ref().err().cloned();
            // r28 walk F1: Maintain Baselines stays open after Add New Baseline, showing the new baseline in its list.
            // Keep the server and its controls visible through a refresh or sign-out, including browser jobs.
            let mut kept_list = matches!(&dialog, Dialog::OpenShared { .. });
            if let Dialog::Baselines { draft } = &mut dialog {
                kept_list = std::mem::take(&mut draft.stay_open);
            }
            // Sign In stays open while the server answers ("Signing in..." is not the end; its own back-to-Open-Shared-Project replacement closes it, r25-mac: the password sign-in was lost when the window closed at once).
            // A window that offers several actions stays open after each one (the Report Wizard's last step saves the
            // Expense Categories and Cost Accounts managers and Edit > Replace (Find Next, Replace and Replace All leave it open) are such windows too: The standard behaviour keeps them open after each Add, and the staged
            // change's Review comes back to them when it is confirmed (tfD2).
            if result.is_ok() && !kept_list && !matches!(&dialog, Dialog::ActivityFields { .. } | Dialog::ExpenseCategories { .. } | Dialog::CostAccounts { .. } | Dialog::FindReplace { .. } | Dialog::Find { .. } | Dialog::ReportWizard { .. } | Dialog::ReportBatches { .. } | Dialog::Columns { .. } | Dialog::Filters { .. } | Dialog::FilterEdit { .. } | Dialog::ViewBars { .. } | Dialog::ViewTimeScale { .. } | Dialog::ViewTableFont { .. } | Dialog::Eps(_) | Dialog::GroupLevel(_) | Dialog::Accounts(_) | Dialog::AdminPreferences(_) | Dialog::UserPreferences(_) | Dialog::Currencies(_) | Dialog::AdminCategories(_) | Dialog::ProjectAccess(_) | Dialog::WbsEarnedValue(_) | Dialog::ProjectCopyDelete(_) | Dialog::WorkOffline(_) | Dialog::RecordMerge(_) | Dialog::LdapSettings(_) | Dialog::LdapSignIn(_) | Dialog::SignIn(_) | Dialog::Share(_) | Dialog::Exercises(_) | Dialog::ProgressLinks(_) | Dialog::FundingDictionary(_) | Dialog::Reflections(_) | Dialog::GlobalChangeRules(_) | Dialog::Calendar { .. } | Dialog::GlobalCalendars(_) | Dialog::TopDown { .. }) {
                close = true;
            }
            self.report(result);
        }
        if crate::kit::dismissed(&response) {
            close = match &mut dialog {
                Dialog::ActivityFields { manager } if !close => manager.request_close(),
                Dialog::ActivityField { draft } if !close => draft.request_close(),
                Dialog::ActivityCodeAssignment { draft } if !close => draft.request_close(),
                Dialog::ActivityCodes { manager } if !close => manager.request_close(),
                Dialog::AssignmentCodes { manager } if !close => manager.request_close(),
                Dialog::EnterpriseCodes { manager } if !close => manager.request_close(),
                Dialog::Expense { draft } if !close => draft.request_close(),
                Dialog::Roles { manager } if !close => manager.request_close(),
                Dialog::CurveDictionary { manager } if !close => manager.request_close(),
                Dialog::CostAccounts { manager } if !close => manager.request_close(),
                Dialog::ExpenseCategories { manager } if !close => manager.request_close(),
                Dialog::Finance { manager } if !close => manager.request_close(),
                // Closing the Filter window with the title bar or Escape is its Cancel: back to the Filters window.
                Dialog::FilterEdit { draft } if !close => {
                    draft.edit = None;
                    replacement = Some(Dialog::Filters { draft: draft.clone() });
                    false
                }
                Dialog::GroupLevel(_) if self.lan.busy() => false,
                Dialog::Baselines { .. } | Dialog::AssignBaselines { .. } if self.lan.busy() => false,
                Dialog::NewProject { wizard } if wizard.busy() => false,
                Dialog::PlannerLayouts(_) | Dialog::PlannerPrint { .. } | Dialog::GlobalChangeRules(_) if self.planner_profiles.busy() => false,
                _ => true,
            };
            self.pending = None;
        }
        if finishes {
            // The page's work is done, or it says what is wrong; drawn again so the page itself does not flash up between.
            self.wizard_finishes = false;
            ctx.request_discard("the wizard's last button");
        }
        if close {
            if matches!(&dialog, Dialog::PlannerLayouts(_) | Dialog::PlannerPrint { .. } | Dialog::GlobalChangeRules(_)) {
                self.planner_profiles.discard_review();
            }
            // A manager dialog that staged the change comes back once its Preview is closed.
            if let Dialog::Review { parent, preview, shared, .. } = &mut dialog {
                // Confirm consumes the preview. Cancel, Escape and closing the window leave it here.
                if preview.is_some() {
                    if *shared { self.lan.discard_network_approval(); }
                    self.report(Ok("Review cancelled. Nothing changed.".into()));
                }
                self.dialog = parent.take().map(|p| *p);
            }
        } else {
            self.dialog = Some(dialog);
        }
        if let Some(file) = schd {
            replacement = Some(self.schd_window(&file));
        }
        if let Some(next) = replacement {
            self.open_dialog(next);
        }
        // An Apply that needs review closed its dialog; show the Preview now.
        self.open_staged_review();
        if let Some(action) = action {
            if action_approved {
                let r = self.perform(action, ctx);
                if let Err(e) = r {
                    self.report(Err(e));
                }
            } else {
                self.request(action, ctx);
            }
        }
    }
}

/// An export's result line with what the file does not carry (report `warnings` / `not_written`, for example the local
/// baselines the export leaves out), so the planner sees it in the result (reviewfix, refusefix F7).
fn export_notes(said: String, notes: &[String]) -> String {
    if notes.is_empty() { said } else { format!("{said} Not written: {}", notes.join(" ")) }
}

/// Server calls a window used to make on the UI thread, for the browser.
///
/// The desktop keeps its blocking call (`ui_blocking!`). The browser cannot block, so each such call becomes a job
/// kept here under a key (one per call site). The window runs the same code every frame while the job is in flight
/// (`working(key)` turns on the replay, so the click handler runs again as if it were clicked): `call` answers
/// `Err(BUSY)` until the job's answer has arrived, then returns it once and forgets it, and the handler goes on exactly
/// as it does on the desktop after the blocking call returns. A window must not report `BUSY` as an error: it checks
/// `is_busy` and keeps waiting.
#[cfg(target_arch = "wasm32")]
pub(crate) mod browser_call {
    use eframe::egui;
    use std::any::Any;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::future::Future;
    use std::sync::mpsc::{Receiver, TryRecvError};

    /// What `call` answers while the server has not answered yet.
    pub(crate) const BUSY: &str = "Working\u{2026}";

    thread_local! {
        static SLOTS: RefCell<HashMap<String, Receiver<Box<dyn Any>>>> = RefCell::new(HashMap::new());
        static CTX: RefCell<Option<egui::Context>> = const { RefCell::new(None) };
    }

    /// Remember the egui context (windows call this each frame) so a finished job repaints the screen.
    pub(crate) fn set_ctx(ctx: &egui::Context) {
        CTX.with(|c| {
            let mut c = c.borrow_mut();
            if c.is_none() {
                *c = Some(ctx.clone());
            }
        });
    }

    pub(crate) fn is_busy(text: &str) -> bool {
        text == BUSY
    }

    /// True while a job for `key` is in flight or its answer has not been taken yet: the window runs its handler again.
    pub(crate) fn working(ctx: &egui::Context, key: &str) -> bool {
        set_ctx(ctx);
        SLOTS.with(|s| s.borrow().contains_key(key))
    }

    /// True while any job is in flight (a window shows "Working\u{2026}").
    pub(crate) fn any_working() -> bool {
        SLOTS.with(|s| !s.borrow().is_empty())
    }

    /// Show "Working\u{2026}" while any job is in flight.
    pub(crate) fn show_working(ui: &mut egui::Ui) {
        set_ctx(ui.ctx());
        if any_working() {
            ui.label(crate::lang::told(BUSY));
        }
    }

    /// Start the job for `key` (once), or take its answer. `start` builds the job only when it is started.
    pub(crate) fn call<T: 'static, F: Future<Output = Result<T, String>> + 'static>(
        key: &str, start: impl FnOnce() -> F,
) -> Result<T, String> {
        let polled = SLOTS.with(|s| {
            let mut s = s.borrow_mut();
            let state = s.get(key).map(Receiver::try_recv);
            match state {
                Some(Ok(answer)) => {
                    s.remove(key);
                    Some(Ok(answer))
                }
                Some(Err(TryRecvError::Empty)) => Some(Err(BUSY.to_owned())),
                Some(Err(TryRecvError::Disconnected)) => {
                    s.remove(key);
                    Some(Err("The request stopped before it finished.".to_owned()))
                }
                None => None,
            }
        });
        match polled {
            Some(Ok(answer)) => {
                return *answer
.downcast::<Result<T, String>>()
.unwrap_or_else(|_| Box::new(Err("The request answered something unexpected.".to_owned())));
            }
            Some(Err(text)) => return Err(text),
            None => {}
        }
        let Some(ctx) = CTX.with(|c| c.borrow().clone()) else {
            return Err("This is not available in the browser yet.".to_owned());
        };
        let job = start();
        match crate::jobs::spawn(key, &ctx, async move { Box::new(job.await) as Box<dyn Any> }) {
            Ok(receiver) => {
                SLOTS.with(|s| s.borrow_mut().insert(key.to_owned(), receiver));
                Err(BUSY.to_owned())
            }
            Err(e) => Err(e.to_string()),
        }
    }
}

/// The desktop's side of `browser_call`: nothing is ever in flight, so every window runs exactly as it did.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod browser_call {
    use eframe::egui;

    pub(crate) fn set_ctx(_ctx: &egui::Context) {}
    pub(crate) fn is_busy(_text: &str) -> bool {
        false
    }
    pub(crate) fn working(_ctx: &egui::Context, _key: &str) -> bool {
        false
    }
    pub(crate) fn show_working(_ui: &mut egui::Ui) {}
}

/// File > Export > source schedule: the project's retained source written unchanged to a new file. The desktop calls
/// the session's own writer; the browser builds the same bytes and downloads them.
fn export_original_xer_file(session: &sam_commands::Session, path: &Path) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        session.export_unchanged_source(path)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let doc = session.document();
        let source = doc.original_source_xer.as_ref().or(doc.source_xer.as_ref()).ok_or("This project has no attached source schedule")?;
        sam_exchange::xml_import::xer_export_guard(source)?;
        let bytes = match sam_exchange::xml_import::xer_form_of_source(source, &doc.input.project.data_date)? {
            Some(form) => form.bytes,
            None => source.bytes.clone(),
        };
        crate::files::write_new(path, &bytes)
    }
}

/// File > Export > XML: the desktop calls the session's own writer; the browser builds the same bytes (a name ending
/// in.zip holds the XML as one entry) and downloads them.
fn export_xml_file(session: &sam_commands::Session, path: &Path) -> Result<sam_exchange::xml_export::XmlExportReport, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        session.export_xml(path)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let export = session.export_xml_bytes()?;
        let zipped = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        let bytes = if zipped {
            let stem = path.file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty()).ok_or("Choose a file name for the archive.")?;
            let entry = if stem.to_ascii_lowercase().ends_with(".xml") { stem.to_string() } else { format!("{stem}.xml") };
            sam_exchange::xml_zip::pack(&entry, &export.bytes)?
        } else {
            export.bytes
        };
        crate::files::write_new(path, &bytes)?;
        Ok(export.report)
    }
}

/// The XER file of an approved export preview: the desktop publishes it (the new file appears whole or not at all);
/// the browser downloads the same approved bytes.
#[allow(clippy::too_many_arguments)]
fn commit_xer_file(
    session: &sam_commands::Session, path: &Path, date: &str, currency: &str, obs: Option<&sam_domain::obs::Directory>,
    mode: sam_commands::xer_export::Mode, version: &str, approved: &str,
) -> Result<sam_exchange::project_export::ExportReport, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        session.commit_xer_export_version(path, date, currency, obs, mode, version, approved)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let (report, bytes) = session.commit_xer_export_version_bytes(path, date, currency, obs, mode, version, approved)?;
        crate::files::write_new(path, &bytes)?;
        Ok(report)
    }
}

/// File > Export > XER with edited names: the desktop calls the session's own writer; the browser downloads the same bytes.
fn export_xer_names_file(session: &sam_commands::Session, path: &Path) -> Result<sam_exchange::source_names::ExportReport, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        session.export_xer_names(path)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let (bytes, report) = session.export_xer_names_bytes()?;
        crate::files::write_new(path, &bytes)?;
        Ok(report)
    }
}

/// File > Export > XER with edited Activity IDs and codes: the desktop calls the session's own writer; the browser
/// downloads the same bytes.
fn export_xer_source_edits_file(session: &sam_commands::Session, path: &Path) -> Result<sam_exchange::source_names::ExportReport, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        session.export_xer_source_edits(path)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let (bytes, report) = session.export_xer_source_edits_bytes()?;
        crate::files::write_new(path, &bytes)?;
        Ok(report)
    }
}

/// File > Export > dated results as CSV: the desktop calls the session's own writer; the browser downloads the same bytes.
fn export_csv_file(session: &sam_commands::Session, path: &Path) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        session.export_csv(path)
    }
    #[cfg(target_arch = "wasm32")]
    {
        crate::files::write_new(path, &session.export_csv_bytes()?)
    }
}

/// File > Export > SAM project (document only): the desktop calls the session's own writer; the browser downloads the
/// same bytes.
pub(crate) fn export_project_file(session: &sam_commands::Session, path: &Path) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        session.export_project(path)
    }
    #[cfg(target_arch = "wasm32")]
    {
        crate::files::write_new(path, &session.export_project_bytes()?)
    }
}

/// The exports that need the local workspace, which the browser does not have (a group of linked projects and the
/// workspace backup): a plain sentence in the browser, nothing on the desktop.
fn browser_file_refusal(action: FileAction) -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = action;
        None
    }
    #[cfg(target_arch = "wasm32")]
    {
        match action {
            FileAction::ExportGroupXer => Some("A group of linked projects cannot be exported in the browser: it needs the local workspace. Export each project on its own.".to_owned()),
            FileAction::Backup => Some("A workspace backup cannot be made in the browser: there is no local workspace. The company's SAM server keeps its own backups.".to_owned()),
            _ => None,
        }
    }
}
