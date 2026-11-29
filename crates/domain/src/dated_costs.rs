//! Explicit dated hourly prices and exact rational remaining-cost reports.
use crate::costs::Money;
use serde::{Deserialize, Serialize};
pub const SCOPE: &str = "Remaining work on ordinary independent CPM dates only. Exact rational amounts; no rounding, FX, planned/baseline costs, historical allocation, accepted leveling or source verification. Missing prices are unknown. Flat estimates remain separate.";
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatedPrice {
    pub effective: String,
    /// Price type 1 (Price / Unit).
    pub price_per_hour: Money,
    /// Price types 2 to 5 (Price / Unit 2 to 5), in order; null leaves a type unpriced at this date. Same
    /// currency as price type 1.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_prices: Vec<Option<Money>>,
    /// Max Units/Time of this rate row (RSRCRATE.max_qty_per_hr): resource-hours per working hour, an unsigned
    /// decimal. Either every row of a table states it or none does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_units_per_hour: Option<String>,
}
/// Price types a resource's rates can carry (the standard behaviour has five).
pub const PRICE_TYPES: u8 = 5;
impl DatedPrice {
    /// A row holding only price type 1.
    pub fn single(effective: String, price_per_hour: Money) -> Self {
        Self { effective, price_per_hour, other_prices: Vec::new(), max_units_per_hour: None }
    }
    /// The price of type 1 to 5 at this date; None when the type is unpriced.
    pub fn price_of_type(&self, price_type: u8) -> Option<&Money> {
        match price_type {
            1 => Some(&self.price_per_hour),
            2..=5 => self.other_prices.get(usize::from(price_type) - 2).and_then(Option::as_ref),
            _ => None,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExactMoney {
    pub currency: String,
    /// Reduced integer or numerator/denominator; never a Money input.
    pub amount: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CostInterval {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub effective:Option<String>,
    pub start: String,
    pub finish: String,
    pub units_hours: String,
    pub price_per_hour: Option<Money>,
    pub cost: Option<ExactMoney>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatedAssignmentCost {
    pub activity_id: String,
    pub resource_id: String,
    pub calendar_id: String,
    pub remaining: Option<ExactMoney>,
    pub actual: Option<Money>,
    pub at_completion: Option<ExactMoney>,
    pub note: String,
    /// Overtime cost of the assignment's actual overtime hours (act_ot_cost): hours x the average daily price
    /// over the actual period x the assignment's overtime factor. Absent when the assignment has no overtime hours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_overtime_cost: Option<ExactMoney>,
    /// The assignment's overtime factor when it has one (a blank factor gives an overtime cost of zero).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overtime_factor: Option<String>,
    /// The assignment's price type and override price when it has any (absent for the default price type 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pricing: Option<crate::assignments::AssignmentPricing>,
    pub intervals: Vec<CostInterval>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatedCostReport {
    pub kind: String,
    pub document_sha256: String,
    pub engine_source_sha256: String,
    pub project_id: String,
    pub data_date: String,
    pub scope: String,
    pub assignments: Vec<DatedAssignmentCost>,
}
