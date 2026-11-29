//! Exact estimate-to-complete forecasts from one activity's budget (BAC), planned value (PV),
//! earned value (EV) and actual cost (AC). Pure and exact: no rounding, no currency conversion.
//! Kept outside the hashed calculation sources, so it never invalidates saved performance pins.
//!
//! The 22.12 release documents ETC as remaining budget divided by a performance factor (PF): PF = 1 (budget
//! rate), PF = CPI, or PF = SPI x CPI, with EAC = AC + ETC and VAC = BAC - EAC. TCPI is the
//! remaining work over the remaining funds, (BAC - EV) / (BAC - AC). the database documents these
//! formulas; they are not observed output.
use crate::resource_usage::Ratio;
use sam_domain::dated_costs::ExactMoney;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TechniqueForecast {
    /// budget_rate, cpi or spi_cpi.
    pub technique: String,
    pub estimate_to_complete: Option<ExactMoney>,
    pub estimate_at_completion: Option<ExactMoney>,
    /// BAC minus EAC; negative means a forecast overrun.
    pub variance_at_completion: Option<ExactMoney>,
    pub notices: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForecastRow {
    pub activity_id: String,
    pub forecasts: Vec<TechniqueForecast>,
    /// (BAC - EV) / (BAC - AC); undefined when BAC does not exceed AC.
    pub to_complete_performance_index: Option<String>,
    pub notices: Vec<String>,
}

const NAMES: [&str; 3] = ["budget_rate", "cpi", "spi_cpi"];

fn read(m: &Option<ExactMoney>) -> Result<Option<(String, Ratio)>, String> {
    m.as_ref()
.map(|m| {
            // Inputs are never negative; a leading minus is refused rather than guessed.
            if m.amount.starts_with('-') {
                return Err("Forecast inputs must not be negative".to_string());
            }
            Ok((m.currency.clone(), Ratio::parse(&m.amount)?))
        })
.transpose()
}
fn signed(positive: Ratio, negative: Ratio) -> String {
    if negative.0 == 0 {
        positive.text()
    } else {
        format!("-{}", negative.text())
    }
}
fn inverse(r: Ratio) -> Result<Ratio, String> {
    Ratio::new(r.1, r.0)
}
fn unavailable(mut row: ForecastRow, why: &str) -> ForecastRow {
    row.notices.push(why.into());
    for n in NAMES {
        row.forecasts.push(TechniqueForecast {
            technique: n.into(),
            estimate_to_complete: None,
            estimate_at_completion: None,
            variance_at_completion: None,
            notices: vec![],
        });
    }
    row
}

/// One activity's forecasts under all three performance factors.
pub fn forecast(
    activity_id: &str,
    budget: &Option<ExactMoney>,
    planned_value: &Option<ExactMoney>,
    earned: &Option<ExactMoney>,
    actual: &Option<ExactMoney>,
) -> Result<ForecastRow, String> {
    let (bac, pv, ev, ac) = (read(budget)?, read(planned_value)?, read(earned)?, read(actual)?);
    let mut row = ForecastRow {
        activity_id: activity_id.into(),
        forecasts: vec![],
        to_complete_performance_index: None,
        notices: vec![],
    };
    let (Some(bac), Some(ev), Some(ac)) = (&bac, &ev, &ac) else {
        return Ok(unavailable(
            row,
            "Forecast unknown: budget, earned value and actual cost must all be known",
));
    };
    let currency = bac.0.clone();
    if ev.0 != currency || ac.0 != currency || pv.as_ref().is_some_and(|p| p.0 != currency) {
        return Ok(unavailable(row, "Forecast unavailable: currencies differ; no conversion"));
    }
    let (bac, ev, ac) = (bac.1, ev.1, ac.1);
    let money = |r: Ratio| ExactMoney {
        currency: currency.clone(),
        amount: r.text(),
    };
    let remaining = bac.excess(ev)?;
    if ev.excess(bac)?.0 != 0 {
        row.notices
.push("Earned value exceeds budget; remaining work is taken as zero".into());
    }
    let room = bac.excess(ac)?;
    if room.0 == 0 {
        row.notices
.push("Index undefined: actual cost is not below the budget".into());
    } else {
        row.to_complete_performance_index = Some(remaining.multiply(inverse(room)?)?.text());
    }
    let cpi = if ac.0 == 0 || ev.0 == 0 {
        None
    } else {
        Some(ev.multiply(inverse(ac)?)?)
    };
    let spi = match &pv {
        Some((_, pv)) if pv.0 != 0 && ev.0 != 0 => Some(ev.multiply(inverse(*pv)?)?),
        _ => None,
    };
    for name in NAMES {
        let mut notices = vec![];
        let factor = match name {
            "budget_rate" => Some(Ratio(1, 1)),
            "cpi" => {
                if cpi.is_none() {
                    notices.push(
                        "Performance factor undefined: needs positive earned value and actual cost"
.to_string(),
);
                }
                cpi
            }
            _ => match (spi, cpi) {
                (Some(s), Some(c)) => Some(s.multiply(c)?),
                _ => {
                    notices.push("Performance factor undefined: needs positive planned value, earned value and actual cost".to_string());
                    None
                }
            },
        };
        let (etc, eac, vac) = match factor {
            Some(pf) if pf.0 != 0 => {
                let etc = remaining.multiply(inverse(pf)?)?;
                let eac = ac.add(etc)?;
                (
                    Some(money(etc)),
                    Some(money(eac)),
                    Some(ExactMoney {
                        currency: currency.clone(),
                        amount: signed(bac.excess(eac)?, eac.excess(bac)?),
                    }),
)
            }
            _ => (None, None, None),
        };
        row.forecasts.push(TechniqueForecast {
            technique: name.into(),
            estimate_to_complete: etc,
            estimate_at_completion: eac,
            variance_at_completion: vac,
            notices,
        });
    }
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn m(a: &str) -> Option<ExactMoney> {
        Some(ExactMoney {
            currency: "USD".into(),
            amount: a.into(),
        })
    }
    fn amounts(f: &TechniqueForecast) -> (String, String, String) {
        (
            f.estimate_to_complete.as_ref().unwrap().amount.clone(),
            f.estimate_at_completion.as_ref().unwrap().amount.clone(),
            f.variance_at_completion.as_ref().unwrap().amount.clone(),
)
    }
    #[test]
    fn budget_rate_cpi_and_spi_cpi() {
        // BAC 1000, PV 500, EV 400, AC 500: CPI 4/5, SPI 4/5, PF(spi x cpi) 16/25.
        let r = forecast("A", &m("1000"), &m("500"), &m("400"), &m("500")).unwrap();
        assert_eq!(amounts(&r.forecasts[0]), ("600".into(), "1100".into(), "-100".into()));
        assert_eq!(amounts(&r.forecasts[1]), ("750".into(), "1250".into(), "-250".into()));
        assert_eq!(
            amounts(&r.forecasts[2]),
            ("1875/2".into(), "2875/2".into(), "-875/2".into())
);
        assert_eq!(r.to_complete_performance_index.as_deref(), Some("6/5"));
    }
    #[test]
    fn unknown_zero_and_currency_cases() {
        let r = forecast("A", &m("1000"), &m("500"), &None, &m("500")).unwrap();
        assert!(r.forecasts.iter().all(|f| f.estimate_at_completion.is_none()));
        let r = forecast("A", &m("1000"), &m("500"), &m("400"), &m("0")).unwrap();
        assert!(r.forecasts[0].estimate_at_completion.is_some());
        assert!(r.forecasts[1].estimate_at_completion.is_none());
        let eur = Some(ExactMoney {
            currency: "EUR".into(),
            amount: "400".into(),
        });
        let r = forecast("A", &m("1000"), &m("500"), &eur, &m("500")).unwrap();
        assert!(r.forecasts.iter().all(|f| f.variance_at_completion.is_none()));
        let r = forecast("A", &m("100"), &m("50"), &m("40"), &m("100")).unwrap();
        assert!(r.to_complete_performance_index.is_none());
    }
}
