//! Earned-value part of the Finance dialogs: a read-only tab of the exact per-activity forecasts
//! (ETC, EAC, VAC and the to-complete performance index) the reviewed finance report derives from
//! the saved performance inputs and the frozen baseline. It adds no `Kind` form: the inputs
//! themselves stay in Project > Performance Inputs and Earned Cost.
use crate::lang::{told, tr, trs};
use eframe::egui;
use sam_commands::{Session, finance_network};
use sam_domain::dated_costs::ExactMoney;
use sam_engine::ForecastRow;

fn amount(m: &Option<ExactMoney>) -> String {
    m.as_ref()
.map_or_else(|| "Unknown".to_string(), |m| crate::rate_display::money(&m.currency, &m.amount))
}

/// One activity's forecast lines, one per performance factor, then the to-complete index.
pub(super) fn lines(row: &ForecastRow) -> Vec<String> {
    let mut out = vec![];
    for f in &row.forecasts {
        let name = match f.technique.as_str() {
            "budget_rate" => "Budget rate (PF = 1)",
            "cpi" => "PF = CPI",
            _ => "PF = SPI x CPI",
        };
        out.push(format!(
            "{name}: ETC {} | EAC {} | VAC {}",
            amount(&f.estimate_to_complete),
            amount(&f.estimate_at_completion),
            amount(&f.variance_at_completion)
));
    }
    out.push(format!(
        "TCPI: {}",
        row.to_complete_performance_index.as_deref().unwrap_or("Undefined")
));
    out
}

pub(super) fn list(ui: &mut egui::Ui, session: &Session) {
    ui.small(tr("Forecasts use the saved manual performance inputs and the fixed budget baseline. Amounts are exact, with no rounding and no currency conversion. Only manual percent complete is supported."));
    match finance_network::report(session) {
        Err(e) => {
            ui.colored_label(crate::theme::CRITICAL, told(e));
        }
        Ok(report) => {
            if let Some(why) = &report.performance_unavailable {
                ui.label(trs(format!("No forecast: {why}")));
            }
            for row in &report.forecast {
                ui.separator();
                ui.strong(trs(format!("Activity {}", row.activity_id)));
                for l in lines(row) {
                    ui.label(l);
                }
                for n in &row.notices {
                    ui.small(n);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lines_show_unknown_and_undefined_without_inventing_numbers() {
        let row = sam_engine::earned_value_forecast("A", &None, &None, &None, &None).unwrap();
        let l = lines(&row);
        assert_eq!(l.len(), 4);
        assert!(l[0].contains("ETC Unknown | EAC Unknown | VAC Unknown"));
        assert_eq!(l[3], "TCPI: Undefined");
    }
}
