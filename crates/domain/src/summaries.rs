//! Stored project summaries (CONTROLS-011, headless). A summary is a reviewed snapshot of
//! project, WBS and resource totals as of the data date, kept in `ProjectState.summaries`
//! beside the document and the saved calculation. Edits and Schedule never change it; the
//! summarization report compares it with a fresh computation to say whether it is current.
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const KIND: &str = "sam_project_summary_v1";
/// The only supported period: totals as of the project data date.
pub const PERIOD_TOTALS: &str = "totals";
/// Calendar-interval periods (CONTROLS-011 part 1): totals plus labor and nonlabor hours spread
/// over weeks (Monday start), months, quarters or years from the data date.
pub const CALENDAR_PERIODS: [&str; 4] = ["week", "month", "quarter", "year"];
/// Financial-period summaries (CONTROLS-011 part 2): hours spread over the periods of one
/// financial calendar. Stored as `financial_period:<calendar id>`; the bare name is accepted in a
/// request and resolved to the project's only calendar before storing.
pub const PERIOD_FINANCIAL: &str = "financial_period";
/// The calendar a stored `financial_period:<id>` names; None for any other period spelling.
pub fn financial_calendar_of(period: &str) -> Option<&str> {
    period.strip_prefix("financial_period:").filter(|id| !id.is_empty())
}
pub fn is_supported_period(period: &str) -> bool {
    period == PERIOD_TOTALS || CALENDAR_PERIODS.contains(&period) || financial_calendar_of(period).is_some()
}
pub const SCOPE: &str = "Headless summarization of one local SAM project to the project, every WBS node (inclusive subtree) and every directory resource, as totals at the data date. Values: activity counts by status, date envelopes from actual dates and the saved calculation, lowest total float, summed activity durations, labor and nonlabor hours, material quantities and costs by currency. A week, month, quarter or year period also spreads planned and remaining labor and nonlabor hours over calendar buckets from the data date, and a financial_period summary spreads them over the periods of one financial calendar. Activity custom fields are summed or counted per project and WBS row. No cost or material spreads, baseline or earned-value values, percent complete, EPS or role runs.";

/// One stored summary. `values` is the exact computed content; `values_sha256` binds it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredSummary {
    pub kind: String,
    pub period: String,
    /// The saved revision the summary was computed from.
    pub source_revision: i64,
    pub calculation_input_sha256: String,
    pub values: Value,
    pub values_sha256: String,
}

pub fn values_sha256(values: &Value) -> Result<String, String> {
    Ok(crate::sha256(&serde_json::to_vec(values).map_err(|e| e.to_string())?))
}

fn recognized(value: &Value) -> bool {
    value.get("kind").and_then(Value::as_str) == Some(KIND)
}

fn hex64(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl StoredSummary {
    pub fn read(value: &Value) -> Result<Self, String> {
        let row: Self = serde_json::from_value(value.clone()).map_err(|_| "Stored summary record is malformed".to_string())?;
        row.validate()?;
        Ok(row)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.kind != KIND || !is_supported_period(&self.period) {
            return Err("Stored summary record has an unsupported kind or period".into());
        }
        if self.source_revision < 0 || !hex64(&self.calculation_input_sha256) || !hex64(&self.values_sha256) {
            return Err("Stored summary record has an invalid source identity".into());
        }
        if !self.values.is_object() {
            return Err("Stored summary values must be an object".into());
        }
        if values_sha256(&self.values)? != self.values_sha256 {
            return Err("Stored summary values do not match their recorded hash".into());
        }
        Ok(())
    }

    pub fn write(&self) -> Result<Value, String> {
        self.validate()?;
        serde_json::to_value(self).map_err(|e| e.to_string())
    }
}

/// Loading accepts at most one record. A recognized record must be intact; a record this
/// build does not recognize is kept unchanged but blocks summarization edits.
pub fn validate_state(records: &[Value]) -> Result<(), String> {
    if records.len() > 1 {
        return Err("A project holds at most one stored summary".into());
    }
    for value in records {
        if recognized(value) {
            StoredSummary::read(value)?;
        } else if !value.is_object() {
            return Err("Stored summary record is malformed".into());
        }
    }
    Ok(())
}

/// The stored summary this build can edit, or None when there is none.
pub fn edit_state(records: &[Value]) -> Result<Option<StoredSummary>, String> {
    validate_state(records)?;
    match records.first() {
        None => Ok(None),
        Some(value) if recognized(value) => StoredSummary::read(value).map(Some),
        Some(_) => Err("This project holds a summary record this build does not recognize; it is kept unchanged and summarization is refused".into()),
    }
}

pub const ADMISSION_REFUSED: &str = "Stored summaries enter a project only through the reviewed summarization workflow; this seed or migration carries one, so nothing was written";
pub const RECOVERY_REFUSED: &str = "Recovery would change the stored summary; use the reviewed summarization workflow. Nothing was changed";

/// Server seed and migration create admit a whole project state from outside the reviewed
/// summarization workflow, so they refuse any incoming summary record.
pub fn require_reviewed_admission(records: &[Value]) -> Result<(), String> {
    if records.is_empty() { Ok(()) } else { Err(ADMISSION_REFUSED.into()) }
}

/// Revision recovery proceeds only when it leaves the stored summary exactly as the current
/// head holds it. `current` is None when the head cannot be verified, and then only a
/// revision without a stored summary can be recovered.
pub fn require_unchanged_by_recovery(current: Option<&[Value]>, incoming: &[Value]) -> Result<(), String> {
    let unchanged = match current {
        Some(head) => head == incoming,
        None => incoming.is_empty(),
    };
    if unchanged { Ok(()) } else { Err(RECOVERY_REFUSED.into()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn record(values: Value) -> Value {
        json!({"kind": KIND, "period": "totals", "source_revision": 3, "calculation_input_sha256": "a".repeat(64), "values_sha256": values_sha256(&values).unwrap(), "values": values})
    }

    #[test]
    fn strict_records_hash_binding_and_unknown_retention() {
        let ok = record(json!({"project_id": "P"}));
        assert!(validate_state(std::slice::from_ref(&ok)).is_ok());
        assert!(edit_state(std::slice::from_ref(&ok)).unwrap().is_some());
        let mut tampered = ok.clone();
        tampered["values"]["project_id"] = json!("Q");
        assert!(validate_state(&[tampered]).unwrap_err().contains("hash"));
        let mut extra = ok.clone();
        extra["note"] = json!(1);
        assert!(validate_state(&[extra]).is_err());
        let mut weekly = ok.clone();
        weekly["period"] = json!("week");
        assert!(validate_state(&[weekly]).is_ok());
        let mut financial = ok.clone();
        financial["period"] = json!("financial_period");
        assert!(validate_state(&[financial]).is_err());
        let mut financial = ok.clone();
        financial["period"] = json!("financial_period:FY");
        assert!(validate_state(&[financial]).is_ok());
        assert_eq!(financial_calendar_of("financial_period:FY"), Some("FY"));
        assert_eq!(financial_calendar_of("financial_period:"), None);
        assert!(validate_state(&[ok.clone(), ok.clone()]).is_err());
        let future = json!({"kind": "sam_project_summary_v9", "anything": true});
        assert!(validate_state(std::slice::from_ref(&future)).is_ok());
        assert!(edit_state(&[future]).unwrap_err().contains("does not recognize"));
        assert!(require_reviewed_admission(&[]).is_ok());
        assert!(require_reviewed_admission(std::slice::from_ref(&ok)).is_err());
        assert!(require_unchanged_by_recovery(Some(std::slice::from_ref(&ok)), std::slice::from_ref(&ok)).is_ok());
        assert!(require_unchanged_by_recovery(Some(&[]), std::slice::from_ref(&ok)).is_err());
        assert!(require_unchanged_by_recovery(None, &[]).is_ok());
        assert!(require_unchanged_by_recovery(None, &[ok]).is_err());
    }
}
