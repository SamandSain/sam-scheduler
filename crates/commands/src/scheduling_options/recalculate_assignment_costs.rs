//! Recalculate assignment costs after scheduling (owner: COSTRECALC, SCHEDULE-007).
//!
//! Both values are admitted: in the retained 22.12 release behaviour
//! costs after import, after Schedule and after Tools > Recalculate Assignment Costs (CAPTURE.md fact 10), and
//! Schedule (F9) does not re-price either way (fact 4). Sam prices every assignment on demand at its current
//! dates, so the flag changes nothing it calculates. It is stored as chosen. Recalculating is the explicit
//! command `RecalculateAssignmentCosts` (`cost_recalc.rs`), not a hook after Schedule.
use super::{Admits, Entry, rows};

pub(super) const SCHEDULE_007: &str = "SCHEDULE-007";

pub(super) const ENTRY: Entry = Entry::new("recalculate_assignment_costs", Admits::Bools(&[false, true]), &[rows::SINGLE_PROJECT, SCHEDULE_007]);
