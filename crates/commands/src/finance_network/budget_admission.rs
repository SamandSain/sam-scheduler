//! Reviewed admission of budgets from a retained XER into SAM's finance records (FIN-BUDGET-3). Used by the
//! reviewed resource copy, beside the financial-period admission.
//!
//! PROJWBS.orig_cost (original budget of the project node and each WBS element), BUDGCHNG (budg_chng_id,
//! wbs_id, chng_date, chng_short_name, chng_cost, chng_by_name, status_code, chng_descr), FUNDSRC (fund_id,
//! fund_name, parent_fund_id), PROJFUND (fund_id, fund_cost, fund_wt) and WBSBUDG (wbs_budg_id, wbs_id,
//! start_date, spend_cost, benefit_cost). Amounts are in the file's base currency. A budget's current figure is
//! its original budget plus the approved changes in the same scope (the standard definition). Rows SAM cannot place are
//! left out with a note; the finance validator still checks everything that is admitted.
use sam_domain::{
    costs::Money,
    finance::{Record, Scope},
    finance_budget::LogStatus,
    workspace::ProjectDocument,
};
use sam_exchange::XerDocument;
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct Admitted {
    pub records: Vec<serde_json::Value>,
    pub notes: Vec<String>,
}

fn cell(row: &[String], i: usize) -> &str {
    row.get(i).map_or("", |v| v.trim())
}

/// An amount ("1500.000000") as SAM's exact decimal ("1500"); None for a blank or zero amount.
fn amount(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    let t = if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.') } else { t };
    let digits = t.trim_start_matches('-');
    if digits.is_empty() || digits.bytes().all(|b| b == b'0' || b == b'.') {
        return None;
    }
    Some(t.to_owned())
}

/// True when the XER holds any budget, budget change, funding or spending/benefit plan rows.
pub(crate) fn present(xer: &XerDocument) -> bool {
    ["BUDGCHNG", "PROJFUND", "WBSBUDG"].iter().any(|name| xer.table(name).is_ok_and(|t| !t.rows.is_empty()))
        || xer.table("PROJWBS").is_ok_and(|t| t.field("orig_cost").is_ok_and(|i| t.rows.iter().any(|r| amount(cell(r, i)).is_some())))
}

/// The base currency: the only CURRTYPE row, else the one with curr_id 1 (the standard base currency).
fn base_currency(currencies: &BTreeMap<&str, &str>) -> Option<String> {
    if currencies.len() == 1 {
        return currencies.values().next().map(|c| (*c).to_owned());
    }
    currencies.get("1").map(|c| (*c).to_owned())
}

pub(crate) fn admit(xer: &XerDocument, source_project_id: &str, destination: &ProjectDocument, currencies: &BTreeMap<&str, &str>) -> Result<Admitted, String> {
    let mut out = Admitted::default();
    // The reading's own base first: after the 25.12 release's currency conversion on import it is the database's (real-world).
    let Some(currency) = xer.base_currency().or_else(|| base_currency(currencies)) else {
        out.notes.push("Budgets: the file's base currency is not clear (several CURRTYPE rows and none with curr_id 1); budgets were not admitted".into());
        return Ok(out);
    };
    let money = |a: String| Money { currency: currency.clone(), amount: a };
    // WBS records of the source project -> SAM scopes.
    let root = destination.input.wbs.iter().find(|w| w.parent.is_none()).map(|w| w.id.clone());
    let mut scopes: BTreeMap<String, Scope> = BTreeMap::new();
    let mut original: Vec<(Scope, String)> = vec![];
    if let Ok(t) = xer.table("PROJWBS") {
        let (id_i, proj_i, short_i, name_i, node_i) = (t.field("wbs_id")?, t.field("proj_id")?, t.field("wbs_short_name")?, t.field("wbs_name")?, t.field("proj_node_flag")?);
        let cost_i = t.field("orig_cost").ok();
        for row in t.rows.iter().filter(|r| cell(r, proj_i) == source_project_id) {
            let (id, short, name) = (cell(row, id_i), cell(row, short_i), cell(row, name_i));
            let scope = if cell(row, node_i) == "Y" {
                root.as_ref().map(|_| Scope::Project)
            } else {
                let code = if short.is_empty() { format!("WBS {id}") } else { short.to_owned() };
                let dotted = format!(".{code}");
                let candidates: Vec<&str> = destination.input.wbs.iter().map(|w| w.id.as_str()).filter(|w| *w == code || w.ends_with(&dotted)).collect();
                let chosen = match candidates.as_slice() {
                    [one] => Some((*one).to_owned()),
                    many => many.iter().find(|w| destination.wbs_names.get(**w).is_some_and(|n| n == name)).map(|w| (*w).to_owned()),
                };
                chosen.map(|id| Scope::Wbs { id })
            };
            match scope {
                Some(scope) => {
                    if let Some(cost) = cost_i.and_then(|i| amount(cell(row, i))) {
                        original.push((scope.clone(), cost));
                    }
                    scopes.insert(id.to_owned(), scope);
                }
                None => out.notes.push(format!("Budgets: WBS {short} ({name}) is not in the new project; its budget rows were left out")),
            }
        }
    }
    let scope_of = |wbs: &str, out: &mut Admitted, what: &str| -> Option<Scope> {
        let found = scopes.get(wbs).cloned();
        if found.is_none() {
            out.notes.push(format!("{what}: WBS record {wbs} is not placed in the new project; left out"));
        }
        found
    };
    // Budget change log.
    let mut approved: BTreeMap<String, String> = BTreeMap::new();
    if let Ok(t) = xer.table("BUDGCHNG") {
        let f = |n: &str| t.field(n);
        let (id_i, proj_i, wbs_i, date_i, cost_i) = (f("budg_chng_id")?, f("proj_id")?, f("wbs_id")?, f("chng_date")?, f("chng_cost")?);
        let (by_i, status_i, descr_i) = (f("chng_by_name").ok(), f("status_code").ok(), f("chng_descr").ok());
        for row in t.rows.iter().filter(|r| cell(r, proj_i) == source_project_id) {
            let compat = cell(row, id_i);
            let Some(scope) = scope_of(cell(row, wbs_i), &mut out, &format!("Budget change {compat}")) else { continue };
            let Some(value) = amount(cell(row, cost_i)) else {
                out.notes.push(format!("Budget change {compat} has no amount; left out"));
                continue;
            };
            let raw = status_i.map(|i| cell(row, i).to_ascii_lowercase()).unwrap_or_default();
            let status = if raw.contains("not") || raw.contains("reject") {
                LogStatus::Rejected
            } else if raw.contains("approv") {
                LogStatus::Approved
            } else {
                if !raw.is_empty() && !raw.contains("pend") {
                    out.notes.push(format!("Budget change {compat}: status {raw:?} imports as pending"));
                }
                LogStatus::Pending
            };
            if status == LogStatus::Approved {
                let key = scope.key();
                let sum = approved.get(&key).cloned().unwrap_or_else(|| "0".into());
                approved.insert(key, sam_domain::costs::sum(&sum, &value).unwrap_or(sum));
            }
            let text = |i: Option<usize>| i.map(|i| cell(row, i)).filter(|v| !v.is_empty()).map(|v| v.chars().take(250).collect::<String>());
            out.records.push(serde_json::to_value(Record::BudgetLog {
                id: format!("BC{compat}"),
                scope,
                date: cell(row, date_i).chars().take(10).collect(),
                currency: currency.clone(),
                amount: value,
                status,
                responsible: text(by_i),
                reason: text(descr_i),
            }).map_err(|e| e.to_string())?);
        }
    }
    // Original budgets; current = original plus the approved changes of the scope.
    for (scope, cost) in original {
        let current = match approved.get(&scope.key()) {
            Some(add) => sam_domain::costs::sum(&cost, add).ok(),
            None => Some(cost.clone()),
        };
        out.records.push(serde_json::to_value(Record::Budget { scope, original: Some(money(cost)), current: current.map(&money) }).map_err(|e| e.to_string())?);
    }
    // Funding sources and the project's funding.
    if let (Ok(funds), Ok(project_funds)) = (xer.table("FUNDSRC"), xer.table("PROJFUND")) {
        let (fid, fname, fparent) = (funds.field("fund_id")?, funds.field("fund_name")?, funds.field("parent_fund_id")?);
        let by_id: BTreeMap<&str, (&str, &str)> = funds.rows.iter().map(|r| (cell(r, fid), (cell(r, fname), cell(r, fparent)))).collect();
        let (pf_fund, pf_proj, pf_cost) = (project_funds.field("fund_id")?, project_funds.field("proj_id")?, project_funds.field("fund_cost")?);
        let pf_wt = project_funds.field("fund_wt").ok();
        let mut sources: BTreeMap<String, Record> = BTreeMap::new();
        for row in project_funds.rows.iter().filter(|r| cell(r, pf_proj) == source_project_id) {
            let fund = cell(row, pf_fund);
            // The source and every ancestor it hangs under.
            let mut at = Some(fund.to_owned());
            let mut depth = 0;
            while let Some(id) = at.take().filter(|id| !id.is_empty()) {
                let Some((name, parent)) = by_id.get(id.as_str()) else {
                    out.notes.push(format!("Funding: fund {id} is not in FUNDSRC; its funding was left out"));
                    break;
                };
                let parent = (!parent.is_empty() && by_id.contains_key(parent)).then(|| format!("FS{parent}"));
                sources.entry(format!("FS{id}")).or_insert_with(|| Record::Source { id: format!("FS{id}"), name: (*name).to_owned(), parent_id: parent.clone(), enterprise_id: None });
                depth += 1;
                at = parent.map(|p| p[2..].to_owned()).filter(|_| depth < 32);
            }
            if !by_id.contains_key(fund) {
                continue;
            }
            let Some(value) = amount(cell(row, pf_cost)) else { continue };
            let share = pf_wt.and_then(|i| amount(cell(row, i))).filter(|s| sam_domain::finance_funding::validate_share(s).is_ok());
            out.records.push(serde_json::to_value(Record::Funding { source_id: format!("FS{fund}"), amount: money(value), share_percent: share }).map_err(|e| e.to_string())?);
        }
        let mut first: Vec<serde_json::Value> = sources.into_values().map(|r| serde_json::to_value(r).map_err(|e| e.to_string())).collect::<Result<_, _>>()?;
        first.append(&mut out.records);
        out.records = first;
    }
    // Spending and benefit plans.
    if let Ok(t) = xer.table("WBSBUDG") {
        let (id_i, proj_i, wbs_i, date_i) = (t.field("wbs_budg_id")?, t.field("proj_id")?, t.field("wbs_id")?, t.field("start_date")?);
        let (spend_i, benefit_i) = (t.field("spend_cost").ok(), t.field("benefit_cost").ok());
        for row in t.rows.iter().filter(|r| cell(r, proj_i) == source_project_id) {
            let compat = cell(row, id_i);
            let Some(scope) = scope_of(cell(row, wbs_i), &mut out, &format!("Spending plan {compat}")) else { continue };
            let date: String = cell(row, date_i).chars().take(10).collect();
            if let Some(value) = spend_i.and_then(|i| amount(cell(row, i))) {
                out.records.push(serde_json::to_value(Record::Spending { id: format!("SP{compat}"), scope: scope.clone(), date: date.clone(), amount: money(value), period_id: None }).map_err(|e| e.to_string())?);
            }
            if let Some(value) = benefit_i.and_then(|i| amount(cell(row, i))) {
                out.records.push(serde_json::to_value(Record::Benefit { id: format!("BN{compat}"), scope, date, amount: money(value), period_id: None }).map_err(|e| e.to_string())?);
            }
        }
    }
    Ok(out)
}
