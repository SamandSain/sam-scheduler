//! The display source for durations, dates and money now lives in sam-ui-kit (the browser build shares it); this adds the
//! one function that reads the local workspace.
pub use sam_ui_kit::rate_display::*;

/// Refresh the display source from the open workspace: its saved User Preferences and Admin Time Periods. A
/// workspace that cannot be read leaves the display as it was.
pub fn refresh_from(workspace: &sam_storage::Workspace) {
    if let (Ok(user), Ok(admin)) = (workspace.user_preferences(), workspace.admin_preferences()) {
        set_display(&user.settings, &admin.settings.time_periods);
        set_first_day_of_week(admin.settings.general.first_day_of_week);
        set_rate_types(admin.settings.rate_types.clone());
    }
    if let Ok(saved) = workspace.currency_dictionary() {
        set_currencies(&saved.dictionary);
    }
}
