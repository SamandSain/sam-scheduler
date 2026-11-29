//! Tools > Recalculate Assignment Costs (SCHEDULE-007): the overtime factor and the recalculation report.
//!
//! Behaviour is that of 22.12 release behaviour: re-prices every assignment from the
//! price rows in effect on each day of the assignment, in the assignment's price type; Schedule (F9) does not
//! re-price; Recalculate does, and (with "Synchronize Overtime Factor" checked) copies the resource's overtime
//! factor to each assignment. Sam stores no per-assignment price, so every cost it shows is already priced at the
//! assignment's current dates; the report below shows that recalculated price and Recalculate changes only the
//! overtime factors. Explicit actual costs are never touched.
use crate::{
    costs::{self, Money},
    dated_costs::ExactMoney,
};
use serde::{Deserialize, Serialize};

pub const KIND: &str = "sam_recalculated_assignment_costs_v1";
pub const SCOPE: &str = "Remaining cost of each local assignment priced day by day at the price row in effect on each working hour, in the assignment's price type (retained capture CAP-COSTS). Explicit actual costs are shown and never changed. Overtime factors are stored and copied; SAM has no overtime hours, so no overtime cost is calculated.";
/// The message the standard behaviour shows when Recalculate finishes.
pub const DONE_MESSAGE: &str = "Project assignment prices have been successfully recalculated.";

/// An overtime factor (the standard behaviour `ot_factor`): an unsigned decimal above zero, as plain text (for example 1.5).
pub fn validate_factor(text: &str) -> Result<(), String> {
    let (coefficient, _) = costs::decimal(text).map_err(|_| "Overtime factor must be an unsigned decimal number such as 1.5".to_string())?;
    if coefficient == 0 {
        return Err("Overtime factor must be above zero".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecalculatedAssignment {
    pub activity_id: String,
    pub resource_id: String,
    pub price_type: u8,
    /// `resource` (the rate rows or flat price) or `override` (the assignment's own price).
    pub rate_source: String,
    /// The price in effect at the assignment's first working hour (what the standard behaviour stores as the assignment's price).
    pub price_at_start: Option<Money>,
    /// The price changes during the assignment (the standard behaviour shows its price with an asterisk).
    pub price_changes: bool,
    pub remaining: Option<ExactMoney>,
    /// The explicit actual cost, exactly as entered.
    pub actual: Option<Money>,
    pub at_completion: Option<ExactMoney>,
    /// The assignment's overtime factor now.
    pub overtime_factor: Option<String>,
    pub note: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecalculationReport {
    pub kind: String,
    pub data_date: String,
    pub scope: String,
    pub assignments: Vec<RecalculatedAssignment>,
}
