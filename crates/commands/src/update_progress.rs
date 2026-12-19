//! Tools > Update Progress (the 22.12 release): estimate progress for all due activities or only the
//! selected ones, move the Data Date to the New Data Date. It does not Schedule (the 25.12 release leaves the early and late dates as they were until Schedule, F9), unless the project's automatic scheduling is on.
//!
//! The standard Update Progress dialog (update_progress_dialog_box.htm) sets Actual Start from the
//! planned dates, Remaining Duration as Early Finish minus the new Data Date and Actual Finish
//! at the planned finish when it is before the new Data Date. The 25.12 release itself measures an In
//! Progress activity against its Planned Finish, not its early finish, and spreads a curved
//! `sam_exchange::source_schedule` curve_to_row). SAM carries that through the same
//! reviewed progress route as Apply Actuals (`apply_actuals::plan_for`), limited to a scope:
//! every due activity (what highlights when no Progress Spotlight limits it) or the selected
//! activity IDs. Not covered: Progress Spotlight itself, actual units and costs, timesheet
//! actuals and the "always recalculate remaining durations" option.
use crate::apply_actuals::{self, Plan};
use crate::{Command, Result, Session};
use sam_domain::workspace::ProjectState;
use std::collections::BTreeSet;

/// What Update Progress covers, in the words every surface shows.
pub const SCOPE: &str = "Update Progress estimates progress for the activities scheduled before the New Data Date, either all of them or only the selected ones: an activity due before the date is Started (or Advanced, if already started) with the working time left after the date as Remaining Duration, or Finished at its planned finish; assignment hours move from remaining to actual by the same share. Then the Data Date becomes the New Data Date. The early and late dates are not recalculated (source leaves them as they were): Schedule (F9) afterwards, or let automatic scheduling do it. Unselected activities are not read or changed. The expenses of an activity it finishes are completed (actual cost = its cost at completion, nothing remaining). A milestone planned before the current Data Date is left Not Started (the update covers the period from the Data Date). A Resource Dependent activity is progressed like any other on the source rules (its assignments' units move with it). It does not use Progress Spotlight or timesheets, skips Level of Effort and WBS Summary activities, and refuses (naming the activity, writing nothing) anything the progress route refuses.";

fn scope_set(state: &ProjectState, ids: Option<&[String]>) -> Result<Option<BTreeSet<String>>> {
    let Some(ids) = ids else { return Ok(None) };
    if ids.is_empty() {
        return Err("Select at least one activity, or update all activities. Nothing was changed.".into());
    }
    let mut set = BTreeSet::new();
    for id in ids {
        if !state.document.input.activities.iter().any(|a| &a.id == id) {
            return Err(format!("Activity {id} does not exist. Nothing was changed."));
        }
        if !set.insert(id.clone()) {
            return Err(format!("Activity {id} is listed twice. Nothing was changed."));
        }
    }
    Ok(Some(set))
}

/// What Update Progress would set up to `data_date` for `ids` (`None` = all activities). Reads only.
pub fn plan(state: &ProjectState, data_date: &str, ids: Option<&[String]>) -> Result<Plan> {
    let set = scope_set(state, ids)?;
    apply_actuals::plan_for(state, data_date, set.as_ref(), true)
}

impl Session {
    /// Progress (`kind` "update-progress") or Apply Actuals ("apply-actuals") change a user would commit, run on a
    pub fn replay_period_step(&mut self, kind: &str, data_date: &str, ids: Option<&[String]>) -> Result<()> {
        self.require_whole()?;
        match kind {
            "update-progress" => self.update_progress(data_date, ids),
            "apply-actuals" => self.apply_actuals(data_date),
            other => Err(format!("Unknown period step {other}.")),
        }
    }

    /// The reviewed Update Progress change: set the Data Date, set each planned activity's
    /// progress through the existing progress commands, then Schedule. Reached only from a
    /// reviewed route's staging; the caller discards this Session when it fails.
    pub(crate) fn update_progress(&mut self, data_date: &str, ids: Option<&[String]>) -> Result<()> {
        self.require_whole()?;
        let plan = plan(&self.state, data_date, ids)?;
        if plan.rows.is_empty() && plan.data_date_before == plan.data_date_after {
            return Err(format!("Nothing to update: no selected activity is due up to {data_date} and the Data Date is already {data_date}. Nothing was changed."));
        }
        let doc = self.document();
        let details = Command::ProjectDetails { name: doc.name.clone(), planned_start: doc.input.project.planned_start.clone(), data_date: data_date.into() };
        self.execute_resource_review(details, false)?;
        for (row, commands) in plan.row_commands() {
            for command in commands {
                self.execute_resource_review(command, false)
.map_err(|e| format!("Updating progress of activity {} was refused: {e} Nothing was changed.", row.activity_id))?;
            }
        }
        // A Resource Dependent activity whose assignments the retained file holds is written to the activity itself (the progress route refuses
        // its own progress); the export moves its assignments' units (the 25.12 release row 61, A1120).
        plan.write_direct(&mut self.state.document)?;
        self.forget_state_hash();
        // The standard behaviour stamps the project with the time Update Progress ran, as Apply Actuals does (PROJECT.apply_actuals_date, row 61). Stamped
        // before the prices below are worked out: the export spreads a curved assignment's units only after a stamp.
        if self.document().source_xer.is_some() {
            let stamp = apply_actuals::apply_stamp();
            let finished: Vec<String> = plan.rows.iter().filter(|r| r.outcome == "Finished").map(|r| r.activity_id.clone()).collect();
            let pricing = self.state.document.assignment_pricing.get_or_insert_with(Default::default);
            pricing.apply_actuals_date = stamp;
            pricing.progress_data_date = Some(data_date.to_owned());
            // completes every expense of an activity it finishes, whatever the expense's own flag says.
            pricing.finished_expenses.extend(finished);
        }
        // The 25.12 release: Update Progress moves the Data Date and the progress and leaves the early
        // and late dates as they were; the planner presses Schedule (F9). Only the project's own "schedule automatically"
        // option keeps a calculation here, as it does after any edit that can move dates.
        let automatic = self.document().settings.automatic_scheduling;
        if automatic {
            self.schedule().map_err(|e| format!("The project cannot be scheduled at {data_date} after Update Progress: {e} Nothing was changed."))?;
            // The assignments of activities that start by the new Data Date are priced again and keep that price.
            self.freeze_assignment_prices(true)?;
        } else if self.document().source_xer.is_some() {
            // prices the assignments it progresses when Update Progress runs. SAM prices from a calculation, so the prices are
            // taken from a throwaway copy of the progressed project: its Schedule is never committed, so nothing of Schedule's
            // (activity transitions, planned finishes, the accepted leveling scenario, notices) reaches this project. Only the held
            // prices come back. When they cannot be worked out the change is refused and nothing is written (F49-1).
            let mut scratch = Session::from_persisted_state(self.state.clone(), self.revision)
.map_err(|e| format!("The assignment prices at {data_date} cannot be worked out for Update Progress: {e} Nothing was changed."))?;
            scratch.schedule().map_err(|e| format!("The assignment prices at {data_date} cannot be worked out for Update Progress: the project cannot be scheduled there ({e}). Nothing was changed."))?;
            scratch.freeze_assignment_prices(true)?;
            self.state.document.assignment_pricing = scratch.state.document.assignment_pricing.clone();
            self.forget_state_hash();
        }
        Ok(())
    }
}
