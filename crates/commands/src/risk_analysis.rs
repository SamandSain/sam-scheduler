//! Risk exposure and schedule impact analysis (CONTROLS-008 part 3 of 3): a read-only view of the register that adds
//! SAM's own stated cost exposure (summed by band) and, for each risk, what the displayed calculation says about the
//! activities it links (early dates, total float, and whether the float is zero or negative). SAM's own analysis, not
//! The standard: The standard quantitative risk analysis is outside and stays excluded.
use crate::Session;
use sam_domain::risk::{self, RiskStatus, exposure_cents};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// A risk counts toward the exposure totals and the critical list until it is Closed or Rejected.
pub fn is_live(status: RiskStatus) -> bool {
    !matches!(status, RiskStatus::Closed | RiskStatus::Rejected)
}

pub fn money(cents: u64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

pub fn analysis(s: &Session) -> Result<Value, String> {
    let doc = s.document();
    let matrix = risk::matrix_of(doc)?;
    let risks = risk::risks_of(doc)?;
    let calc = s.state().displayed_calculation();
    let project = &doc.input.project.id;
    let mut rows = Vec::new();
    let mut by_band: BTreeMap<String, u64> = BTreeMap::new();
    let mut total = 0u64;
    let mut critical_ids = Vec::new();
    for r in &risks {
        let score = matrix.score(r);
        let band = score.map(|v| matrix.band(v).to_string());
        let cents = r.cost_exposure.as_deref().map(exposure_cents).transpose()?;
        if is_live(r.status) {
            if let Some(c) = cents {
                total += c;
                *by_band.entry(band.clone().unwrap_or_else(|| "Unscored".into())).or_default() += c;
            }
        }
        let mut linked = Vec::new();
        let mut critical = false;
        for id in &r.activity_ids {
            let result = calc.and_then(|c| c.activities.iter().find(|a| a.key.project == *project && a.key.activity == *id));
            let get = |k: &str| result.and_then(|a| a.values.get(k)).filter(|v| !v.is_empty()).cloned();
            let float = get("total_float_hr_cnt");
            let zero_or_less = float.as_deref().and_then(|f| f.trim().parse::<f64>().ok()).map(|f| f <= 0.0);
            critical |= zero_or_less == Some(true);
            let name = doc.activity_names.get(id).cloned();
            linked.push(json!({
                "activity": id, "name": name, "early_start": get("early_start_date"), "early_finish": get("early_end_date"),
                "total_float_hours": float, "zero_or_negative_float": zero_or_less,
            }));
        }
        if critical && is_live(r.status) {
            critical_ids.push(r.id.clone());
        }
        rows.push(json!({
            "id": r.id, "status": r.status.label(), "score": score, "band": band,
            "cost_exposure": cents.map(money), "linked_activities": linked, "touches_zero_float_activity": critical,
        }));
    }
    rows.sort_by_key(|r| r["id"].as_str().unwrap_or("").to_ascii_lowercase());
    Ok(json!({
        "calculated": calc.is_some(),
        "note": "Live means not Closed or Rejected. Exposure is the stated amount if the risk happens, not probability-weighted. Float comes from the displayed calculation; none is shown when the project is not scheduled.",
        "live_cost_exposure": money(total),
        "live_cost_exposure_by_band": by_band.into_iter().map(|(b, c)| (b, Value::String(money(c)))).collect::<serde_json::Map<_, _>>(),
        "live_risks_on_zero_float_activities": critical_ids,
        "risks": rows,
    }))
}
