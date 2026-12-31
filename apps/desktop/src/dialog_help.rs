//! The Help button every SAM dialog carries. The standard dialogs carry a Help
//! message boxes). SAM draws one shared button at the foot of its dialog frame (`App::show_dialog`), so every dialog
//! gets it from one place. It opens SAM's own help topic for the dialog inside the same frame, so the dialog, its
//! draft and any review stay as they were; pressing it again hides the topic. The text is SAM's own (crate::help),
//! never the standard. What the standard Help opens (its own help page for the dialog) is SAM's choice here, to be confirmed by
use crate::lang::{told, tr};
use crate::dialogs::Dialog;
use eframe::egui;

/// Every topic a dialog may show; each is in `crate::help::TOPICS` (checked by a test, its only reader).
#[cfg(test)]
pub(crate) const TOPIC_IDS: &[&str] = &[
    "dlg-dictionaries", "dlg-calendars", "dlg-admin", "dlg-preferences", "dlg-layouts", "dlg-exchange", "dlg-open", "dlg-share", "dlg-history", "dlg-exercises", "dlg-progress-phone",
    "dlg-schedule", "review", "dlg-activity", "dlg-relationship", "dlg-new-project", "dlg-general",
    "dlg-print", "dlg-page-setup", "dlg-print-preview", "dlg-import", "dlg-export", "dlg-export-source", "dlg-import-part",
    "dlg-new-workspace", "dlg-open-workspace", "dlg-backup", "dlg-activity-report", "dlg-source-report", "dlg-mail",
    "dlg-resources", "dlg-costs", "dlg-wbs", "dlg-checks", "dlg-reports", "dlg-baselines", "dlg-progress", "dlg-global-change",
    "dlg-columns", "dlg-timescale", "dlg-filters", "dlg-collapse", "dlg-bars", "dlg-table-font", "dlg-details-layout", "dlg-eps", "dlg-obs", "dlg-roles", "dlg-codes", "dlg-fields", "dlg-portfolios", "dlg-curves", "dlg-shifts", "dlg-expense-categories", "dlg-cost-accounts", "dlg-funding", "dlg-finance", "dlg-currencies", "dlg-admin-categories", "dlg-accounts", "dlg-admin-prefs", "dlg-workspace-admin", "dlg-jobs", "dlg-timesheets", "dlg-users", "dlg-project-access", "dlg-connections", "dlg-copy-delete", "dlg-offline", "dlg-merge", "dlg-status-updates", "dlg-circular", "dlg-driving-path", "dlg-schedule-comparison",
];

/// The help topic a dialog's Help button shows, or `None` for the dialogs that need no shared button: the help
/// windows themselves, About (the standard About has only Close), and Check Schedule and the code window, which carry their own.
pub(crate) fn topic_for(dialog: &Dialog) -> Option<&'static str> {
    let general = base_topic_for(dialog)?;
    Some(specific(dialog).unwrap_or(general))
}

/// The topic that is about this very dialog, for the dialogs the family topics (lists, administration, layouts) would
/// otherwise cover in general words (r14 helpbox: every dialog its own topic).
fn specific(dialog: &Dialog) -> Option<&'static str> {
    Some(match dialog {
        Dialog::Columns { .. } => "dlg-columns",
        Dialog::ViewTimeScale { .. } => "dlg-timescale",
        Dialog::Filters { .. } | Dialog::FilterEdit { .. } => "dlg-filters",
        Dialog::CollapseTo { .. } => "dlg-collapse",
        Dialog::ViewBars { .. } => "dlg-bars",
        Dialog::ViewTableFont { .. } => "dlg-table-font",
        Dialog::CustomizeDetails { .. } => "dlg-details-layout",
        Dialog::Eps { .. } | Dialog::SharedEps { .. } => "dlg-eps",
        Dialog::Obs { .. } => "dlg-obs",
        Dialog::Roles { .. } => "dlg-roles",
        Dialog::CompanyCodes { .. } | Dialog::ActivityCodes { .. } | Dialog::AssignmentCodes { .. } | Dialog::ActivityCodeAssignment { .. } | Dialog::EnterpriseCodes { .. } => "dlg-codes",
        Dialog::ActivityField { .. } | Dialog::ActivityFields { .. } => "dlg-fields",
        Dialog::Portfolios { .. } => "dlg-portfolios",
        Dialog::CurveDictionary { .. } => "dlg-curves",
        Dialog::ResourceShifts { .. } => "dlg-shifts",
        Dialog::ExpenseCategories { .. } => "dlg-expense-categories",
        Dialog::CostAccounts { .. } => "dlg-cost-accounts",
        Dialog::FundingDictionary { .. } => "dlg-funding",
        Dialog::Finance { .. } => "dlg-finance",
        Dialog::Currencies { .. } => "dlg-currencies",
        Dialog::AdminCategories { .. } => "dlg-admin-categories",
        Dialog::Accounts { .. } => "dlg-accounts",
        Dialog::AdminPreferences { .. } => "dlg-admin-prefs",
        Dialog::WorkspaceAdmin { .. } => "dlg-workspace-admin",
        Dialog::Jobs { .. } => "dlg-jobs",
        Dialog::Timesheets { .. } => "dlg-timesheets",
        Dialog::GlobalSecurity { .. } => "dlg-users",
        Dialog::ProjectAccess { .. } => "dlg-project-access",
        Dialog::DatabaseConnectionSettings { .. } | Dialog::OpenCompatDatabase { .. } | Dialog::EppmConnections { .. } => "dlg-connections",
        Dialog::ProjectCopyDelete { .. } => "dlg-copy-delete",
        Dialog::UndoImport { .. } => "dlg-import",
        Dialog::BringDatabase { .. } => "dlg-import-database",
        Dialog::WorkOffline { .. } => "dlg-offline",
        Dialog::RecordMerge { .. } => "dlg-merge",
        Dialog::StatusUpdates { .. } => "dlg-status-updates",
        Dialog::ScheduleComparison { .. } => "dlg-schedule-comparison",
        Dialog::CircularRelationships(_) => "dlg-circular",
        Dialog::DrivingPath(_) => "dlg-driving-path",
        Dialog::WindowAnalysisNote(_) | Dialog::WindowAnalyses(_) | Dialog::WindowAnalysisWizard(_) | Dialog::WindowAnalysisExport(_) => "dlg-window-analysis",
        Dialog::AiAgent(_) => "dlg-ai-agent",
        Dialog::ScheduleHealth(_) | Dialog::HealthMark(_) | Dialog::HealthExport(_) => "dlg-schedule-health",
        Dialog::ScheduleReports(_) | Dialog::ReportPreview(_) => "dlg-schedule-reports",
        Dialog::SubmissionPack(_) | Dialog::PackBuilt(_) => "dlg-submission-pack",
        Dialog::TimeImpact(_) | Dialog::TimeImpactResult(_) => "dlg-time-impact",
        Dialog::ProgressExport(_) | Dialog::ProgressImport(_) => "dlg-progress-sheet",
        Dialog::PasteRows(_) => "dlg-paste-rows",
        Dialog::UpdateProgress { .. } | Dialog::ApplyActuals { .. } => "dlg-progress",
        Dialog::GlobalChangeRules(_) => "dlg-global-change",
        Dialog::TopDown { .. } => "dlg-costs",
        Dialog::AssignBaselines { .. } | Dialog::Baselines { .. } => "dlg-baselines",
        _ => return None,
    })
}

/// The topic for the dialog drawing in this frame, whether its Help is the frame's or its own button column's.
pub(crate) fn current_topic(dialog: &Dialog) -> Option<&'static str> {
    specific(dialog).or_else(|| base_topic_for(dialog))
}

fn base_topic_for(dialog: &Dialog) -> Option<&'static str> {
    Some(match dialog {
        // The code window and Cost Accounts carry Help in their button column, where the standard behaviour has it (screenblk, screenblk2).
        Dialog::Help { .. } | Dialog::WhatsNew | Dialog::About | Dialog::ProblemReport(_) | Dialog::CheckSchedule { .. } | Dialog::EnterpriseCodes { .. } | Dialog::CostAccounts { .. } | Dialog::ActivityFields { .. } => return None,
        Dialog::ApplyActuals { .. } | Dialog::Leveling { .. } | Dialog::GlobalChangeRules(_) => return None,
        // Top Down Estimation too.
        Dialog::TopDown { .. } => return None,
        // The standard Replace is a plain Windows find-and-replace box with no Help.
        Dialog::FindReplace { .. } => return None,
        // Find is a plain find box with no Help. The Import and Export wizards and the New Activity wizard carry Help like
        // their siblings (r14 helpbox: Import had none while Print and Import Codes did).
        Dialog::Find { .. } => return None,
        // Help where the 25.12 release has it, in their button column (or Project Checker's title bar).
        Dialog::CollapseTo { .. } | Dialog::UpdateProgress { .. } | Dialog::Options { .. } => return None,
        Dialog::AssignBaselines { .. } | Dialog::Baselines { .. } | Dialog::Columns { .. } | Dialog::Filters { .. } | Dialog::FilterEdit { .. } => return None,
        Dialog::ViewTimeScale { .. } => return None,
        Dialog::Eps { .. }
        | Dialog::SharedEps { .. }
        | Dialog::Obs { .. }
        | Dialog::Portfolios { .. }
        | Dialog::CompanyCodes { .. }
        | Dialog::ActivityCodes { .. }
        | Dialog::AssignmentCodes { .. }
        | Dialog::ActivityField { .. }
        | Dialog::Roles { .. }
        | Dialog::CurveDictionary { .. }
        | Dialog::ResourceShifts { .. }
        | Dialog::ExpenseCategories { .. } => "dlg-dictionaries",
        Dialog::Calendar { .. }
        | Dialog::GlobalCalendars(_)
        | Dialog::CompanyCalendars { .. }
        | Dialog::AssignCalendar { .. }
        | Dialog::AssignResourceCalendar { .. } => "dlg-calendars",
        Dialog::AdminPreferences { .. }
        | Dialog::AdminCategories { .. }
        | Dialog::Currencies { .. }
        | Dialog::FundingDictionary { .. }
        | Dialog::Finance { .. }
        | Dialog::Accounts { .. }
        | Dialog::GlobalSecurity { .. }
        | Dialog::ExchangeTemplates { .. }
        | Dialog::ProjectAccess { .. }
        | Dialog::DatabaseConnectionSettings { .. }
        | Dialog::OpenCompatDatabase { .. }
        | Dialog::BringDatabase { .. }
        | Dialog::EppmConnections { .. }
        | Dialog::StatusUpdates { .. }
        | Dialog::Timesheets { .. }
        | Dialog::ProjectCopyDelete { .. }
        | Dialog::WorkOffline { .. }
        | Dialog::RecordMerge { .. }
        | Dialog::LdapSettings { .. }
        | Dialog::WorkspaceAdmin { .. }
        | Dialog::Jobs { .. } => "dlg-admin",
        Dialog::UserPreferences { .. } | Dialog::ChangePassword(_) => "dlg-preferences",
        Dialog::MailSettings { .. } => "dlg-mail",
        Dialog::Layouts { .. }
        | Dialog::PlannerLayouts { .. }
        | Dialog::ViewBars { .. }
        | Dialog::ViewTableFont { .. } => "dlg-layouts",
        Dialog::Print { .. } | Dialog::PlannerPrint { .. } => "dlg-print",
        Dialog::PageSetup { .. } => "dlg-page-setup",
        Dialog::PrintPreview { .. } => "dlg-print-preview",
        Dialog::File { action, .. } => file_topic(*action),
        Dialog::OpenSchd(_) => "dlg-import",
        Dialog::FileWizard(wizard) => if wizard.is_export() { "dlg-export" } else { "dlg-import" },
        Dialog::ImportXer { .. } | Dialog::ImportXml { .. } | Dialog::XmlPreview { .. } | Dialog::SharedImportChoices { .. } | Dialog::XerImportActions { .. } => "dlg-import",
        Dialog::Formats { .. } | Dialog::SendProject { .. } => "dlg-exchange",
        Dialog::ActivityReport { .. } => "dlg-activity-report",
        Dialog::SourceReport { .. } => "dlg-source-report",
        Dialog::PrimaryResource { .. } | Dialog::ResourceCapacity { .. } | Dialog::Material { .. } | Dialog::ResourceUsage { .. } | Dialog::UsageGrid { .. }
        | Dialog::UsageProfile { .. } | Dialog::Costs { .. } | Dialog::DatedPrices { .. } | Dialog::AssignmentDistribution { .. } | Dialog::AssignmentPricing { .. }
        | Dialog::AssignmentFixedRate { .. } | Dialog::SavedResourcePreview { .. } | Dialog::Resource { .. } | Dialog::Assignment { .. }
        | Dialog::RemoveAssignment { .. } | Dialog::RecalculateAssignmentCosts { .. } | Dialog::DeleteResource { .. } => "dlg-resources",
        Dialog::Summarize { .. } | Dialog::SummarizeAll { .. } | Dialog::Tracking { .. } | Dialog::Expense { .. } | Dialog::RemoveExpense { .. }
        | Dialog::ExpenseReport { .. } | Dialog::Performance { .. } | Dialog::EarnedCost { .. } | Dialog::PlannedValue { .. } | Dialog::WbsEarnedValue { .. } => "dlg-costs",
        Dialog::Wbs { .. } | Dialog::WbsMergeDelete { .. } | Dialog::WbsCategoryPicker { .. } | Dialog::SelectByWbs { .. } | Dialog::WbsPaste { .. }
        | Dialog::WorkProducts { .. } => "dlg-wbs",
        Dialog::CheckScheduleReport { .. } | Dialog::ProjectChecker { .. } | Dialog::DuplicateActivityIds { .. } | Dialog::SpellCheck { .. } => "dlg-checks",
        Dialog::ReportWizard { .. } | Dialog::ReportBatches { .. } => "dlg-reports",
        Dialog::BaselineComparison { .. } => "dlg-baselines",
        Dialog::Progress { .. } => "dlg-progress",
        Dialog::GlobalChangeFile { .. } | Dialog::GlobalNames { .. } => "dlg-global-change",
        Dialog::OpenProject | Dialog::SelectPortfolio(_) | Dialog::OpenTogether { .. } | Dialog::OpenShared { .. } | Dialog::SignIn(_) | Dialog::LdapSignIn { .. } => "dlg-open",
        Dialog::Share(_) => "dlg-share",
        Dialog::Exercises(_) => "dlg-exercises",
        Dialog::ProgressLinks(_) => "dlg-progress-phone",
        Dialog::ProjectHistory(_) => "dlg-history",
        #[cfg(not(target_arch = "wasm32"))]
        Dialog::OpenPlaces(_) => "dlg-open",
        Dialog::Schedule { .. }
        | Dialog::SharedOptions { .. }
        | Dialog::SharedSchedule { .. }
        | Dialog::GroupSchedule { .. }
        | Dialog::GroupLevel { .. } => "dlg-schedule",
        Dialog::Review { .. } => "review",
        Dialog::Activity { .. } | Dialog::AssignWbs { .. } | Dialog::NewActivityWizard { .. } => "dlg-activity",
        Dialog::Link { .. } | Dialog::LinkPicker { .. } => "dlg-relationship",
        Dialog::NewProject { .. } | Dialog::ReviewNewProject { .. } => "dlg-new-project",
        _ => "dlg-general",
    })
}

/// The topic of a File dialog: its own, by what the file dialog does.
fn file_topic(action: crate::dialogs::FileAction) -> &'static str {
    use crate::dialogs::FileAction as A;
    match action {
        A::Import => "dlg-import",
        A::ImportCodesXer | A::ImportCodesXml | A::ImportThresholdsXer | A::ImportObsXer | A::ImportObsXml | A::ImportResourcesXer | A::ImportRolesXer => "dlg-import-part",
        A::ExportSource => "dlg-export-source",
        A::Backup => "dlg-backup",
        A::OpenWorkspace => "dlg-open-workspace",
        A::NewWorkspace => "dlg-new-workspace",
        A::ExportSam | A::ExportCsv | A::ExportXer | A::ExportGroupXer | A::ExportXerNames | A::ExportXerSourceEdits | A::ExportXml | A::ExportResourcesXer | A::ExportRolesXer => "dlg-export",
    }
}

/// The help topic with this id (the first topic if the id is unknown, which a test rules out).
pub(crate) fn topic(id: &str) -> &'static crate::help::Topic {
    &crate::help::TOPICS[crate::help::index_of(id)]
}

/// The family topics a dialog's own Help button may still name; inside the dialog frame they give way to the dialog's
/// own topic (`current_topic`, set by the frame for the dialog it draws).
const FAMILY: [&str; 6] = ["dlg-dictionaries", "dlg-admin", "dlg-layouts", "dlg-general", "dlg-schedule", "dlg-open"];

fn current_key() -> egui::Id {
    egui::Id::new("sam-dialog-current-topic")
}

/// The frame tells Help which dialog it is drawing (None after it).
pub(crate) fn set_current(ctx: &egui::Context, topic: Option<&'static str>) {
    ctx.data_mut(|d| match topic {
        Some(t) => { d.insert_temp(current_key(), t); }
        None => { d.remove::<&'static str>(current_key()); }
    });
}

/// `id`, or the frame's dialog's own topic when `id` is only a family topic.
fn resolve(ctx: &egui::Context, id: &'static str) -> &'static str {
    if FAMILY.contains(&id) {
        if let Some(own) = ctx.data(|d| d.get_temp::<&'static str>(current_key())) {
            return own;
        }
    }
    id
}

/// Whether this topic's text is showing (kept per topic for the session, so the next dialog of the same kind
/// opens the way the planner left it).
fn shown_id(topic: &str) -> egui::Id {
    egui::Id::unique("sam-dialog-help").with(topic)
}

/// Where a dialog's own Help button (`column_button`) was drawn: the frame pass it was drawn in, per window layer.
fn own_help_key(ui: &egui::Ui) -> egui::Id {
    egui::Id::new("sam-dialog-own-help").with(ui.layer_id())
}
/// True when the dialog drawn in this layer drew its own Help button in this pass.
fn own_help_drawn(ui: &egui::Ui) -> bool {
    let pass = ui.ctx().cumulative_pass_nr();
    ui.ctx().data(|d| d.get_temp::<u64>(own_help_key(ui))) == Some(pass)
}

/// The dialog's Help button at the foot of the dialog frame, and its topic when shown. None when the dialog drew its
/// two, theirs and the frame's, whatever topic_for said).
pub(crate) fn footer(ui: &mut egui::Ui, dialog: &Dialog) {
    let Some(id) = topic_for(dialog) else { return };
    if own_help_drawn(ui) {
        return;
    }
    // In the standard button column with the dialog's other commands.
    let key = shown_id(id);
    let shown = ui.ctx().data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    if crate::dialogs::column_button(ui, crate::kit::cmd("Help")).on_hover_text(tr("SAM's help for this dialog")).clicked() {
        ui.ctx().data_mut(|d| d.insert_temp(key, !shown));
    }
    topic_text(ui, id);
}

/// The same Help button for a window SAM draws outside the dialog frame (a modal over another dialog: Images Manager,
pub(crate) fn button(ui: &mut egui::Ui, id: &'static str) {
    let id = resolve(ui.ctx(), id);
    crate::kit::rule(ui);
    column_button(ui, id, egui::Vec2::ZERO);
    topic_text(ui, id);
}

/// Marks that the window drawn in this layer draws its own Help this pass (a Help with its own text, as the Assign
/// pickers'), so the dialog frame adds none: The standard behaviour shows one Help per dialog.
pub(crate) fn mark_own_help(ui: &egui::Ui) {
    let pass = ui.ctx().cumulative_pass_nr();
    ui.ctx().data_mut(|d| d.insert_temp(own_help_key(ui), pass));
}

/// The standard Help button where the standard behaviour puts it, in a window's button column (screenblk: the code windows): `size` is the column's
/// button size. It shows or hides `id`'s topic, which `topic_text` draws under the window's controls.
pub(crate) fn column_button(ui: &mut egui::Ui, id: &'static str, size: egui::Vec2) {
    let id = resolve(ui.ctx(), id);
    let pass = ui.ctx().cumulative_pass_nr();
    ui.ctx().data_mut(|d| d.insert_temp(own_help_key(ui), pass));
    let key = shown_id(id);
    let shown = ui.ctx().data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    if crate::dialogs::side_button(ui, true, crate::kit::cmd("Help").min_size(size)).on_hover_text(tr("SAM's help for this dialog")).clicked() {
        ui.ctx().data_mut(|d| d.insert_temp(key, !shown));
    }
}

/// The command column's Help button (kit.rs: question-mark icon and caption, access letter H), which shows or hides `id`'s topic.
pub(crate) fn column_help(col: &mut crate::kit::Column, id: &'static str) {
    let ui = col.ui();
    let id = resolve(ui.ctx(), id);
    let pass = ui.ctx().cumulative_pass_nr();
    ui.ctx().data_mut(|d| d.insert_temp(own_help_key(ui), pass));
    let key = shown_id(id);
    let shown = ui.ctx().data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    if col.button(crate::kit::Btn::new("&Help").icon(crate::icons::IconId::Help).hint("SAM's help for this dialog")) {
        col.ui().ctx().data_mut(|d| d.insert_temp(key, !shown));
    }
}

/// A dialog's own Help button at its place in the dialog frame's button column (dialogs::column_button), for a dialog
/// whose Help stands between its other commands (the standard Schedule window: Cancel, Schedule, View Log, Help, Options...).
/// The frame's own Help then stays out; the dialog draws `topic_text` itself.
pub(crate) fn frame_column_button(ui: &mut egui::Ui, id: &'static str) {
    let id = resolve(ui.ctx(), id);
    let pass = ui.ctx().cumulative_pass_nr();
    ui.ctx().data_mut(|d| d.insert_temp(own_help_key(ui), pass));
    let key = shown_id(id);
    let shown = ui.ctx().data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    if crate::dialogs::column_button(ui, crate::kit::cmd("Help")).on_hover_text(tr("SAM's help for this dialog")).clicked() {
        ui.ctx().data_mut(|d| d.insert_temp(key, !shown));
    }
}

/// The room the screen leaves below the dialog's controls for a Help box: the screen height less the margins the
/// centred dialog needs above and below, the dialog's height so far and the box's own frame. The dialog frame grows
/// from its centre, so a Help box taller than this would push the dialog's top past the window.
fn room_below(ui: &egui::Ui) -> f32 {
    let screen = ui.ctx().content_rect().height();
    let used = crate::dialogs::column_top(ui).map_or(ui.min_rect().height(), |top| ui.cursor().top() - top);
    screen - 2. * 36. - used - 40.
}

/// Scroll bars that stay drawn (egui's solid style keeps its handle invisible until the pointer is over it).
pub(crate) fn solid_bars(ui: &mut egui::Ui) {
    let scroll = &mut ui.spacing_mut().scroll;
    *scroll = egui::style::ScrollStyle::solid();
    scroll.dormant_background_opacity = 0.7;
    scroll.dormant_handle_opacity = 1.0;
    scroll.foreground_color = true;
}

/// The text of a topic: title, body, extra lines. `max_height` is the room the box may take; the box is as tall as its
/// text up to that and scrolls past it, with a scroll bar that stays drawn.
fn topic_body(ui: &mut egui::Ui, t: &crate::help::Topic, max_height: f32) {
    ui.scope(|ui| {
        // The room this box may take, not the room the centred dialog had a frame ago (a scroll area never grows past
        // what its ui has left, and the dialog re-centres only after it has grown).
        ui.set_max_height(max_height);
        solid_bars(ui);
        egui::ScrollArea::vertical().id_salt("sam-dialog-help-text").max_height(max_height).auto_shrink([false, true]).show(ui, |ui| {
            crate::theme::strong(ui, told(t.title));
            ui.label(crate::help::body_of(t));
            for line in crate::help::extra_lines(t.id) {
                ui.label(told(line));
            }
            ui.small(if crate::menus::browser() { tr("The Help menu lists every topic.") } else { tr("Help > Local Help lists every topic.") });
        });
    });
}

/// `id`'s topic while its Help button has it shown. Under the dialog's controls when the screen leaves room for it
/// (the box grows to its text and scrolls past the room there is); otherwise in its own small window beside the dialog,
/// so the dialog never moves past the window's edges.
pub(crate) fn topic_text(ui: &mut egui::Ui, id: &'static str) {
    let id = resolve(ui.ctx(), id);
    let key = shown_id(id);
    let shown = ui.ctx().data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    if !shown {
        return;
    }
    let t = topic(id);
    // Below the controls and below the button column, so the topic never covers either.
    if let Some(bottom) = crate::dialogs::column_bottom(ui) {
        let gap = bottom - ui.cursor().top();
        if gap > 0. { ui.add_space(gap); }
    }
    let room = room_below(ui);
    if room >= 110. {
        crate::layout::group_frame(ui).show(ui, |ui| topic_body(ui, t, room));
        return;
    }
    // No room under the dialog: its own window, beside the dialog when the screen has the width, else over it.
    let ctx = ui.ctx().clone();
    let screen = ctx.content_rect();
    let dialog = ctx.memory(|m| m.area_rect(ui.layer_id().id)).unwrap_or_else(|| egui::Rect::from_center_size(screen.center(), egui::vec2(400., 300.)));
    let width = 300_f32;
    let (pos, pivot) = if screen.right() - dialog.right() >= width + 16. {
        (egui::pos2(dialog.right() + 8., (dialog.top()).max(screen.top() + 8.)), egui::Align2::LEFT_TOP)
    } else if dialog.left() - screen.left() >= width + 16. {
        (egui::pos2(dialog.left() - 8., (dialog.top()).max(screen.top() + 8.)), egui::Align2::RIGHT_TOP)
    } else {
        (screen.center(), egui::Align2::CENTER_CENTER)
    };
    let mut open = true;
    egui::Window::new(tr("Help"))
.id(egui::Id::new("sam-dialog-help-window").with(id))
.order(egui::Order::Tooltip)
.open(&mut open)
.collapsible(false)
.resizable(false)
.fixed_pos(pos)
.pivot(pivot)
.default_width(width)
.show(&ctx, |ui| {
            crate::kit::set_width(ui, width);
            topic_body(ui, t, (screen.height() - 120.).max(120.));
        });
    if !open {
        ctx.data_mut(|d| d.insert_temp(key, false));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_dialog_topic_is_a_help_topic() {
        for &id in TOPIC_IDS {
            assert_eq!(topic(id).id, id, "{id} is not in crate::help::TOPICS");
        }
    }

    #[test]
    fn dialogs_with_their_own_help_or_none_get_no_shared_button() {
        assert_eq!(topic_for(&Dialog::About), None);
        assert_eq!(topic_for(&Dialog::WhatsNew), None);
        assert_eq!(topic_for(&Dialog::OpenProject), Some("dlg-open"));
        assert_eq!(topic_for(&Dialog::CollapseTo { level: 1 }), None);
    }

    #[test]
    fn every_topic_a_dialog_maps_to_is_listed() {
        for dialog in [Dialog::OpenProject, Dialog::Welcome] {
            let id = topic_for(&dialog).expect("a shared Help button");
            assert!(TOPIC_IDS.contains(&id), "{id}");
        }
    }
}
