//! Use Expected Finish Dates (EF-1, SCHEDULE-004).
use super::{Ctx, check, flag};
use eframe::egui;
use sam_domain::schedule::ScheduleSettings;

/// What the option does on the 22.12 release rules.
pub(crate) const COMPAT_WORDS: &str = "A not completed activity with an Expected Finish takes its remaining duration from the work time between its early start and that date (none once the date has passed). A Not Started As Late As Possible activity keeps its original duration.";
/// What the option means on Sam's own rules (in Help).
pub(crate) const SAM_WORDS: &str = "SAM's built-in rules do not calculate Expected Finish dates; move the project to the source rules to use them.";

pub(crate) fn show(ui: &mut egui::Ui, s: &mut ScheduleSettings, c: Ctx) {
    if c.editable {
        flag(ui, c.converted, "use_expected_finish", &mut s.use_expected_finish, "Use Expected Finish Dates");
    } else {
        check(ui, s.use_expected_finish, "Use Expected Finish Dates");
    }
}
