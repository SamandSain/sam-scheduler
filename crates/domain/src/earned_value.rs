//! Explicit manual performance scenario; resource costs only, never persisted CPM.
use crate::dated_costs::ExactMoney;
use serde::{Deserialize, Serialize};
pub const SCOPE: &str = "Manual performance scenario at the current Data Date. Resource-only budget from frozen local planned Labor/Nonlabor hours and flat prices; explicit current actual costs. Exact rational money and signed variance; no rounding or FX. No total BAC, planned value, schedule index, ETC/EAC, WBS techniques, materials, expenses, curves or compatibility. Missing inputs are unknown. No schedule or baseline changes.";
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PerformanceInput {
    pub activity_id: String,
    /// Explicit 0..100 decimal percent, or unknown. Never inferred from duration/status.
    pub percent: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EarnedValueRequest {
    pub baseline_id: String,
    pub expected_revision: i64,
    pub data_date: String,
    pub performance: Vec<PerformanceInput>,
}

/// Input provenance only. Results are always recalculated after checking these pins.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedPerformanceInputs {
    pub request: EarnedValueRequest,
    pub document_sha256: String,
    pub engine_source_sha256: String,
}

pub fn validate_percentage(text: &str) -> Result<(), String> {
    let (n, scale) = crate::costs::decimal(text)?;
    if n > 100u128 * 10u128.pow(scale) {
        return Err("Performance percent must be between 0 and 100".into());
    }
    Ok(())
}

/// Structural validation deliberately permits old document/source pins and old IDs.
/// Such inputs remain recoverable; the command layer refuses stale reports.
pub fn validate_saved(state: &crate::workspace::ProjectState) -> Result<(), String> {
    let Some(saved) = &state.performance_inputs else {
        return Ok(());
    };
    let hash = |s: &str| {
        s.len() == 64
            && s.bytes()
.all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    if !hash(&saved.document_sha256)
        || !hash(&saved.engine_source_sha256)
        || saved.request.expected_revision < 1
        || !state.baselines.contains_key(&saved.request.baseline_id)
    {
        return Err("Invalid saved performance provenance or baseline identity".into());
    }
    let date = chrono::NaiveDateTime::parse_from_str(&saved.request.data_date, "%Y-%m-%d %H:%M")
.map_err(|_| "Invalid saved performance Data Date")?;
    if date.format("%Y-%m-%d %H:%M").to_string() != saved.request.data_date {
        return Err("Invalid saved performance Data Date".into());
    }
    let mut ids = std::collections::BTreeSet::new();
    for p in &saved.request.performance {
        if p.activity_id.is_empty()
            || p.activity_id.len() > 40
            || !p
.activity_id
.bytes()
.all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            || !ids.insert(&p.activity_id)
        {
            return Err("Invalid or duplicate saved performance activity ID".into());
        }
        if let Some(percent) = &p.percent {
            validate_percentage(percent)?;
        }
    }
    Ok(())
}
/// EC_PctCmp_Spread, XML "Activity Percent Complete using Resource Curves"). help, Earned Value tab - WBS
/// Details: it overrides the Activity Percent Complete type "for activities that have a resource curve assigned to, or
/// manually-entered future period bucket values defined for, at least one of the resource assignments. If a curve is
/// assigned, Units Percent Complete is always multiplied by the Budget at Completion to calculate Earned Value."
///
/// `None`: the activity has no curve or manual buckets on any assignment, so it keeps Activity percent complete (the
/// planner's entered percent). `Some(percent)`: its Units % Complete, the actual units of its assignments over their
/// actual plus remaining units, times 100, to four decimals (half up, trailing zeros dropped). With no units at all it
/// is 100 when the activity is completed and 0 otherwise.
pub fn curve_percent(activity: &crate::schedule::Activity) -> Result<Option<String>, String> {
    let spread = activity.resources.iter().any(|v| v.get("distribution").is_some_and(|d| !d.is_null()));
    if !spread {
        return Ok(None);
    }
    let (mut actual, mut total, mut scale) = (0u128, 0u128, 0u32);
    let lift = |n: u128, from: u32, to: u32| n.checked_mul(10u128.pow(to - from)).ok_or("Units exceed the exact range");
    for value in activity.resources.iter().filter(|v| crate::assignments::ResourceAssignment::recognized(v)) {
        let row = crate::assignments::ResourceAssignment::read(value)?;
        let (a, sa) = crate::costs::decimal(row.actual_units_hours.as_deref().unwrap_or("0"))?;
        let (r, sr) = crate::costs::decimal(&row.remaining_units_hours)?;
        let next = scale.max(sa).max(sr);
        if next > 12 {
            return Err("Units % Complete needs units with at most 12 decimals".into());
        }
        actual = lift(actual, scale, next)?;
        total = lift(total, scale, next)?;
        scale = next;
        let (a, r) = (lift(a, sa, scale)?, lift(r, sr, scale)?);
        actual = actual.checked_add(a).ok_or("Units exceed the exact range")?;
        total = total.checked_add(a).and_then(|t| t.checked_add(r)).ok_or("Units exceed the exact range")?;
    }
    if total == 0 {
        return Ok(Some(if activity.status == "completed" { "100".into() } else { "0".into() }));
    }
    // Percent to four places, half up: actual * 100 * 10^4 / total.
    let scaled = actual
.checked_mul(100 * 10_000 * 2)
.and_then(|n| n.checked_add(total))
.ok_or("Units exceed the exact range")?
        / (2 * total);
    let (whole, fraction) = (scaled / 10_000, scaled % 10_000);
    Ok(Some(if fraction == 0 { whole.to_string() } else { format!("{whole}.{}", format!("{fraction:04}").trim_end_matches('0')) }))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EarnedValueRow {
    pub activity_id: String,
    pub baseline_name: Option<String>,
    pub current_name: Option<String>,
    pub presence: String,
    pub performance_percent: Option<String>,
    pub budget: Option<ExactMoney>,
    pub earned: Option<ExactMoney>,
    pub actual: Option<ExactMoney>,
    /// Signed exact rational, unlike unsigned input Money.
    pub cost_variance: Option<ExactMoney>,
    pub cost_performance_index: Option<String>,
    pub notices: Vec<String>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EarnedValueReport {
    /// Present only for reporting saved inputs; keeps their original revision/source pins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_inputs: Option<SavedPerformanceInputs>,
    pub kind: String,
    pub scope: String,
    pub project_id: String,
    pub baseline_id: String,
    pub baseline_name: String,
    pub baseline_revision: i64,
    pub current_revision: i64,
    pub document_sha256: String,
    pub state_sha256: String,
    pub engine_source_sha256: String,
    pub request_sha256: String,
    pub request: EarnedValueRequest,
    pub rows: Vec<EarnedValueRow>,
}

#[cfg(test)]
mod curve_tests {
    use super::curve_percent;
    use serde_json::{Value, json};

    const BASIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

    fn assignment(resource: &str, actual: &str, remaining: &str, curve: bool) -> Value {
        let mut row = json!({"kind":"sam_resource_assignment_v1","resource_id":resource,"planned_units_hours":"8",
            "remaining_units_hours":remaining,"actual_units_hours":actual});
        if curve {
            let mut weights = vec![0u32; 21];
            weights[10] = 100;
            row["distribution"] = json!({"mode":"curve","basis_sha256":BASIS,"curve_id":"BELL","curve_name":"Bell Shaped","weights":weights});
        }
        row
    }

    fn activity(status: &str, resources: Vec<Value>) -> crate::schedule::Activity {
        serde_json::from_value(json!({"id":"A","wbs":"ROOT","type":"task_dependent","calendar":"STANDARD-5D","duration_hours":8,
            "status":status,"duration_type":"fixed_duration_and_units","percent_complete_type":"duration","actual_start":null,
            "actual_finish":null,"constraints":[],"resources":resources,"expected_finish":null}))
.unwrap()
    }

    #[test]
    fn an_activity_without_a_curve_keeps_its_entered_percent() {
        assert_eq!(curve_percent(&activity("in_progress", vec![assignment("L", "3", "5", false)])).unwrap(), None);
        assert_eq!(curve_percent(&activity("in_progress", vec![])).unwrap(), None);
    }

    #[test]
    fn a_curve_on_any_assignment_gives_the_activitys_units_percent_complete() {
        // One curved assignment: 3 of 3 + 5 units.
        assert_eq!(curve_percent(&activity("in_progress", vec![assignment("L", "3", "5", true)])).unwrap().as_deref(), Some("37.5"));
        // The activity's units: every assignment counts, curved or not (4 of 10).
        let two = vec![assignment("L", "3", "5", true), assignment("N", "1", "1", false)];
        assert_eq!(curve_percent(&activity("in_progress", two)).unwrap().as_deref(), Some("40"));
        // Four places, half up: 1 of 3 is 33.3333; 2 of 3 is 66.6667.
        assert_eq!(curve_percent(&activity("in_progress", vec![assignment("L", "1", "2", true)])).unwrap().as_deref(), Some("33.3333"));
        assert_eq!(curve_percent(&activity("in_progress", vec![assignment("L", "2", "1", true)])).unwrap().as_deref(), Some("66.6667"));
        // Decimal units of different scales.
        assert_eq!(curve_percent(&activity("in_progress", vec![assignment("L", "0.25", "0.75", true)])).unwrap().as_deref(), Some("25"));
    }

    #[test]
    fn no_units_at_all_is_done_only_when_completed() {
        assert_eq!(curve_percent(&activity("completed", vec![assignment("L", "0", "0", true)])).unwrap().as_deref(), Some("100"));
        assert_eq!(curve_percent(&activity("not_started", vec![assignment("L", "0", "0", true)])).unwrap().as_deref(), Some("0"));
    }
}
