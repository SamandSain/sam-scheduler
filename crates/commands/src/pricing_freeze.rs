//! What a pricing event leaves in a retained project: prices an assignment when it is calculated and keeps
//! that price until the next pricing event (Schedule changes none). The export derives each price from the dates the event
//! used (`source_schedule::dated_rate_costs`); this stores the result per assignment so that a later plain Schedule, which moves
//! the dates, keeps it.
use super::{Result, Session};
use std::collections::BTreeMap;

impl Session {
    /// Store the costs the export now gives each dated-rate assignment of the retained project. With
    /// `started_by_data_date` only the assignments of activities that start on or before the Data Date (Update Progress);
    /// otherwise every assignment (Apply Actuals, Recalculate Assignment Costs). A project without a retained file or
    /// without a calculation stores nothing.
    pub(crate) fn freeze_assignment_prices(&mut self, started_by_data_date: bool) -> Result<()> {
        let document = self.document();
        if document.source_xer.is_none() {
            return Ok(());
        }
        let Some(calc) = self.state.calculation.as_ref() else { return Ok(()) };
        let Ok(export) = sam_exchange::source_schedule::export(document, Some(calc)) else { return Ok(()) };
        let text = String::from_utf8_lossy(&export.bytes).into_owned();
        let data_date: String = document.input.project.data_date.chars().take(16).collect();
        let (mut fields, mut table) = (Vec::<String>::new(), String::new());
        let mut found = BTreeMap::<String, [String; 7]>::new();
        for line in text.lines() {
            let cells: Vec<&str> = line.split('\t').collect();
            match cells[0] {
                "%T" => table = cells[1].to_owned(),
                "%F" => fields = cells[1..].iter().map(|c| (*c).to_owned()).collect(),
                "%R" if table == "TASKRSRC" => {
                    let row: BTreeMap<&str, &str> = fields.iter().map(String::as_str).zip(cells[1..].iter().copied()).collect();
                    let get = |k: &str| row.get(k).copied().unwrap_or("");
                    if get("taskrsrc_id").is_empty() {
                        continue;
                    }
                    if started_by_data_date {
                        let start = if get("act_start_date").is_empty() { get("restart_date") } else { get("act_start_date") };
                        let start: String = start.chars().take(16).collect();
                        if start.is_empty() || start > data_date {
                            continue;
                        }
                    }
                    found.insert(
                        get("taskrsrc_id").to_owned(),
                        [get("target_cost"), get("remain_cost"), get("act_reg_cost"), get("cost_per_qty"), get("target_qty"), get("remain_qty"), get("act_reg_qty")].map(str::to_owned),
);
                }
                _ => {}
            }
        }
        let pricing = self.state.document.assignment_pricing.get_or_insert_with(Default::default);
        pricing.frozen.extend(found);
        Ok(())
    }
}
