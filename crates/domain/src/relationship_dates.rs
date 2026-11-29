//! A relationship's own early and late dates after Schedule (the standard TASKPRED `aref` and `arls`), saved
//! by the rules on the successor's result (crates/engine/src/compat/relationship_dates.rs).
use serde::{Deserialize, Serialize};

/// Result field on the successor: a JSON list of `RelationshipDates`, one per relationship into it.
pub const RESULT_FIELD: &str = "sam_relationship_dates_v1";

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationshipDates {
    pub predecessor: String,
    /// FS, SS, FF or SF.
    pub relationship_type: String,
    pub lag_minutes: i64,
    /// TASKPRED aref ("YYYY-MM-DD HH:MM"), empty where the standard behaviour writes none.
    pub early: String,
    /// TASKPRED arls ("YYYY-MM-DD HH:MM"), empty where the standard behaviour writes none.
    pub late: String,
}

impl RelationshipDates {
    /// The saved list on a successor, or an empty list when the field is absent.
    pub fn read(value: Option<&String>) -> Result<Vec<Self>, String> {
        value.map_or(Ok(Vec::new()), |text| serde_json::from_str(text).map_err(|e| format!("{RESULT_FIELD}: {e}")))
    }
}
