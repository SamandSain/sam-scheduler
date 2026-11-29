//! Store Period Performance, the standard figures. The Session reads the cumulative figures of the calculated project
//! from the XER it would export (so they are the values the standard behaviour would show), and the engine stores this period as
//! current minus the earlier stored periods (`sam_engine::store_period_performance`).
//!
//! Rules:
//! - A period's TRSRCFIN row is an assignment's actual units and cost this period; TASKFIN holds the same by kind per
//!   activity (labor units/cost, nonlabor units/cost, material cost, expense cost) plus earned and planned value.
//! - Earned value `bcwp` = the activity's percent complete x its budget (assignment target costs), plus its expenses'
//!   budget by load type (start: all once the activity has started, end: all once finished, otherwise x percent).
//!   `perfm_work_qty` = percent x labor target units. Planned value `bcws` and `sched_work_qty` are the same with the
//!   share of the planned working time (Planned Start to Planned Finish, activity calendar) that has passed at the Data
//!   Date, an expense planned by its load type at the planned dates. The percent follows the activity's percent type.
//! - Budgets are the current plan (target) values; a project baseline is not read (gap, recorded in COMPARE.md).
use crate::{Result, Session, xer_export::Mode};
use sam_domain::{
    costs::Money,
    finance_periods::{ActivityRow, Figures, PeriodRow},
};
use sam_exchange::{TextEncoding, XerDocument};
use std::collections::BTreeMap;

type Row = BTreeMap<String, String>;

fn rows(x: &XerDocument, name: &str) -> Vec<Row> {
    x.table(name)
.map(|t| t.rows.iter().map(|r| t.fields.iter().cloned().zip(r.iter().cloned()).collect()).collect())
.unwrap_or_default()
}
fn text<'a>(r: &'a Row, k: &str) -> &'a str {
    r.get(k).map_or("", String::as_str)
}
fn num(r: &Row, k: &str) -> f64 {
    text(r, k).trim().parse().unwrap_or(0.0)
}
fn trimmed(t: String) -> String {
    let t = t.trim_end_matches('0').trim_end_matches('.').to_owned();
    if t.is_empty() || t == "-0" { "0".into() } else { t }
}
fn money(v: f64) -> String {
    trimmed(format!("{:.4}", (v * 1e4).round() / 1e4))
}
fn qty(v: f64) -> String {
    trimmed(format!("{:.6}", (v * 1e6).round() / 1e6))
}

impl Session {
    /// The project's cumulative period figures; `None` when it has no calculation to read them from.
    pub(crate) fn period_figures(&self) -> Result<Option<Figures>> {
        if self.state().calculation.is_none() {
            return Ok(None);
        }
        let doc = self.document();
        let dd = doc.input.project.data_date.clone();
        let export = self.build_xer(&dd[..10], "USD", None, Mode::Calculated)?;
        let xer = XerDocument::parse(export.bytes.clone(), TextEncoding::Windows1252)
.or_else(|_| XerDocument::parse(export.bytes.clone(), TextEncoding::Utf8))?;
        let currency = xer.header.get(8).filter(|c| !c.is_empty()).cloned().unwrap_or_else(|| "USD".into());
        let project = rows(&xer, "PROJECT");
        let pid = project
.iter()
.find(|p| text(p, "proj_short_name") == doc.input.project.id)
.or(project.first())
.map(|p| text(p, "proj_id").to_owned())
.unwrap_or_default();
        let tasks: Vec<Row> = rows(&xer, "TASK").into_iter().filter(|t| text(t, "proj_id") == pid).collect();
        let by_task: BTreeMap<String, &Row> = tasks.iter().map(|t| (text(t, "task_id").to_owned(), t)).collect();
        let rsrc: BTreeMap<String, Row> = rows(&xer, "RSRC").into_iter().map(|r| (text(&r, "rsrc_id").to_owned(), r)).collect();
        let mut figures = Figures::default();
        // Per activity: [work qty, work cost, equip qty, equip cost, material cost, expense cost, bcwp, perfm, bcws, sched].
        let mut cum: BTreeMap<String, [f64; 10]> = BTreeMap::new();
        let mut budget: BTreeMap<String, f64> = BTreeMap::new();
        let mut labor_qty: BTreeMap<String, f64> = BTreeMap::new();
        for a in rows(&xer, "TASKRSRC").into_iter().filter(|a| text(a, "proj_id") == pid) {
            let Some(task) = by_task.get(text(&a, "task_id")) else { continue };
            let code = text(task, "task_code").to_owned();
            let r = rsrc.get(text(&a, "rsrc_id"));
            let kind = r.map_or("", |r| text(r, "rsrc_type")).to_owned();
            let kind = if kind.is_empty() { text(&a, "rsrc_type").to_owned() } else { kind };
            let a_qty = num(&a, "act_reg_qty") + num(&a, "act_ot_qty");
            let a_cost = num(&a, "act_reg_cost") + num(&a, "act_ot_cost");
            let slot = cum.entry(code.clone()).or_default();
            match kind.as_str() {
                "RT_Equip" => {
                    slot[2] += a_qty;
                    slot[3] += a_cost;
                }
                "RT_Mat" => slot[4] += a_cost,
                _ => {
                    slot[0] += a_qty;
                    slot[1] += a_cost;
                    *labor_qty.entry(code.clone()).or_default() += num(&a, "target_qty");
                }
            }
            *budget.entry(code.clone()).or_default() += num(&a, "target_cost");
            if a_qty != 0.0 || a_cost != 0.0 {
                let resource = r.map_or("", |r| text(r, "rsrc_short_name")).to_owned();
                figures.rows.push(PeriodRow {
                    activity_id: code,
                    resource_id: resource,
                    actual_units_hours: Some(qty(a_qty)),
                    actual_cost: Some(Money { currency: currency.clone(), amount: money(a_cost) }),
                });
            }
        }
        let mut expenses: BTreeMap<String, Vec<Row>> = BTreeMap::new();
        for e in rows(&xer, "PROJCOST").into_iter().filter(|e| text(e, "proj_id") == pid) {
            if let Some(task) = by_task.get(text(&e, "task_id")) {
                let code = text(task, "task_code").to_owned();
                cum.entry(code.clone()).or_default()[5] += num(&e, "act_cost");
                expenses.entry(code).or_default().push(e);
            }
        }
        for task in &tasks {
            let code = text(task, "task_code").to_owned();
            if text(task, "task_type") == "TT_WBS" {
                continue;
            }
            let status = text(task, "status_code");
            let started = status != "TK_NotStart" && !status.is_empty();
            let finished = status == "TK_Complete";
            let drtn = num(task, "target_drtn_hr_cnt");
            let pct = if finished {
                1.0
            } else if !started {
                0.0
            } else {
                match text(task, "complete_pct_type") {
                    "CP_Units" => {
                        let (a, r) = (num(task, "act_work_qty"), num(task, "remain_work_qty"));
                        if a + r > 0.0 { a / (a + r) } else { 0.0 }
                    }
                    "CP_Phys" => num(task, "phys_complete_pct") / 100.0,
                    _ => {
                        if drtn > 0.0 { ((drtn - num(task, "remain_drtn_hr_cnt")) / drtn).clamp(0.0, 1.0) } else { 0.0 }
                    }
                }
            };
            // Planned share: planned working time passed at the Data Date.
            let (ps, pe) = (text(task, "target_start_date"), text(task, "target_end_date"));
            let (ps, pe) = (&ps[..ps.len().min(16)], &pe[..pe.len().min(16)]);
            let calendar = doc
.input
.activities
.iter()
.find(|a| a.id == code)
.and_then(|a| doc.input.calendars().find(|c| c.id == a.calendar));
            let share = match calendar {
                Some(c) if ps.len() == 16 && pe.len() == 16 => {
                    let total = sam_engine::compat::working_minutes_between(c, ps, pe).unwrap_or(0);
                    if dd.as_str() <= ps {
                        0.0
                    } else if dd.as_str() >= pe || total <= 0 {
                        1.0
                    } else {
                        sam_engine::compat::working_minutes_between(c, ps, &dd).unwrap_or(0) as f64 / total as f64
                    }
                }
                _ => 0.0,
            };
            let planned_started = !ps.is_empty() && dd.as_str() > ps;
            let planned_finished = !pe.is_empty() && dd.as_str() >= pe;
            let own = budget.get(&code).copied().unwrap_or(0.0);
            let labor = labor_qty.get(&code).copied().unwrap_or(0.0);
            let (mut ev, mut pv) = (own * pct, own * share);
            for e in expenses.get(&code).into_iter().flatten() {
                let b = num(e, "target_cost");
                let (earned, planned) = match text(e, "cost_load_type") {
                    "CL_Start" => (f64::from(started), f64::from(planned_started)),
                    "CL_End" => (f64::from(finished), f64::from(planned_finished)),
                    _ => (pct, share),
                };
                ev += b * earned;
                pv += b * planned;
            }
            let slot = cum.entry(code.clone()).or_default();
            slot[6] = ev;
            slot[7] = labor * pct;
            slot[8] = pv;
            slot[9] = labor * share;
        }
        for (code, v) in cum {
            figures.activities.push(ActivityRow {
                activity_id: code,
                act_work_qty: qty(v[0]),
                act_work_cost: money(v[1]),
                act_equip_qty: qty(v[2]),
                act_equip_cost: money(v[3]),
                act_mat_cost: money(v[4]),
                act_expense_cost: money(v[5]),
                bcwp: money(v[6]),
                perfm_work_qty: qty(v[7]),
                bcws: money(v[8]),
                sched_work_qty: qty(v[9]),
            });
        }
        Ok(Some(figures))
    }
}
