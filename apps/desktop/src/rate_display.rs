//! The display source for durations, dates and money now lives in sam-ui-kit (the browser build shares it); this adds the
//! one function that reads the local workspace.
pub use sam_ui_kit::rate_display::*;

/// A stored UTC time on this computer's clock. SAM and its server keep times as "2027-01-05 08:00", with seconds, as
/// "2027-01-05T08:00:00Z", with " UTC" or with PostgreSQL's "+00" at the end. None for anything else, a date alone too.
pub fn here(utc: &str) -> Option<chrono::NaiveDateTime> {
    let text = utc.trim();
    let text = [" UTC", "Z", "+00"].iter().find_map(|end| text.strip_suffix(end)).unwrap_or(text).replacen('T', " ", 1);
    let at = ["%Y-%m-%d %H:%M", "%Y-%m-%d %H:%M:%S%.f"].iter().find_map(|form| chrono::NaiveDateTime::parse_from_str(&text, form).ok())?;
    Some(at.and_utc().with_timezone(&chrono::Local).naive_local())
}

/// A stored UTC time as people read it: on this computer's clock, the way the Dates preferences say.
pub fn moment(utc: &str) -> String {
    here(utc).map_or_else(|| date_time(utc), |at| date_time(&at.format("%Y-%m-%d %H:%M").to_string()))
}

/// The day of a stored UTC time here: the evening of the 24th is not yet the 25th.
pub fn moment_day(utc: &str) -> String {
    here(utc).map_or_else(|| utc.to_owned(), |at| at.format("%Y-%m-%d").to_string())
}

/// Refresh the display source from the open workspace: its saved User Preferences and Admin Time Periods. A
/// workspace that cannot be read leaves the display as it was.
pub fn refresh_from(workspace: &sam_storage::Workspace) {
    if let (Ok(user), Ok(admin)) = (workspace.user_preferences(), workspace.admin_preferences()) {
        set_display(&user.settings, &admin.settings.time_periods);
        set_first_day_of_week(admin.settings.general.first_day_of_week);
        set_rate_types(admin.settings.rate_types.clone());
        crate::help::remember_online_help(&admin.settings.options.online_help_url, admin.settings.options.always_launch_online_help);
    }
    if let Ok(saved) = workspace.currency_dictionary() {
        set_currencies(&saved.dictionary);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_time_shows_on_this_computers_clock_in_every_form_it_is_kept_in() {
        let now = chrono::Utc::now();
        let expected = now.with_timezone(&chrono::Local).naive_local().format("%Y-%m-%d %H:%M").to_string();
        for form in ["%Y-%m-%d %H:%M", "%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M:%SZ", "%Y-%m-%dT%H:%M:%S%.3fZ", "%Y-%m-%d %H:%M UTC", "%Y-%m-%d %H:%M:%S%.6f+00"] {
            let kept = now.format(form).to_string();
            assert_eq!(here(&kept).map(|at| at.format("%Y-%m-%d %H:%M").to_string()).as_deref(), Some(expected.as_str()), "{kept}");
            assert_eq!((moment(&kept), moment_day(&kept).as_str()), (date_time(&expected), &expected[..10]), "{kept}");
        }
        // A day alone is no moment: it stays the day it is.
        assert_eq!((here("2027-01-05"), moment("2027-01-05"), moment_day("2027-01-05")), (None, date_time("2027-01-05"), "2027-01-05".to_owned()));
        assert_eq!(moment(""), date_time(""));
    }
}
