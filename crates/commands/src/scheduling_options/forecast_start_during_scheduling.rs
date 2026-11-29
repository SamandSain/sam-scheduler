//! Use forecast start during scheduling (DATADATE, B01: SCH-23, SCHEDULE-001).
//!
//! With the option selected and a Forecast Start on the project record, a Schedule moves the Data
//! Date to the Forecast Start and clears it; the Project Planned Start stays (the standard result, read
//! move is made before the calculation (`Session::prepare_schedule_state`), so Sam's own rules and
//! the rules both admit both values. Without a Forecast Start nothing changes (the standard behaviour keeps the
//! checkbox disabled then).
//!
//! Notice: the Schedule's log says the Data Date moved to the Forecast Start and that it was cleared.
use super::{Admits, Entry, Staged, rows};

pub(super) const ENTRY: Entry = Entry::new("forecast_start_during_scheduling", Admits::Bools(&[false, true]), &[rows::SINGLE_PROJECT])
.post_schedule(post_schedule);

fn post_schedule(staged: &Staged<'_>) -> Vec<String> {
    let after = &staged.after.document;
    if !after.settings.forecast_start_during_scheduling {
        return vec![];
    }
    let before = sam_domain::project_record::effective(&staged.before.document);
    let cleared = sam_domain::project_record::effective(after).forecast_start.is_none();
    match before.forecast_start {
        Some(forecast) if cleared && after.input.project.data_date == forecast => vec![format!(
            "Use forecast start during scheduling: the Data Date moved to the project's Forecast Start {forecast}, and the Forecast Start was cleared. The Planned Start stays {}.",
            after.input.project.planned_start
)],
        _ => vec![],
    }
}
