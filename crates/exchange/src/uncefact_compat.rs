//!
//! The form: UTF-8 with byte-order mark, CRLF line ends, two-space indents, no newline at the end, `rsm:CostSchedule` as the
//! root with the `rsm`, `ram` and `xs` namespaces, then in order the report document, the contract with its project and
//! calendars, one relationship element per link (TR01...), the resources, the WBS summary tasks, the activities (each with
//! its early/late/actual/baseline periods, resource assignments, and four cost notes) and the software configuration.
//! The values come from the project's XER export (the calculated schedule), so SAM ids stand where the standard behaviour has database ids.
use crate::uncefact::{Export, Report};
use crate::xlsx_compat::{Row, Rows, esc, hierarchy, number_of, number_text, path_of};
use crate::{TextEncoding, XerDocument};
use std::collections::{BTreeMap, HashMap};

type Result<T> = std::result::Result<T, String>;

struct W {
    out: String,
    depth: usize,
}
impl W {
    fn line(&mut self, text: &str) {
        for _ in 0..self.depth {
            self.out.push_str("  ");
        }
        self.out.push_str(text);
        self.out.push_str("\r\n");
    }
    fn open(&mut self, tag: &str) {
        self.line(&format!("<{tag}>"));
        self.depth += 1;
    }
    fn close(&mut self, tag: &str) {
        self.depth -= 1;
        self.line(&format!("</{tag}>"));
    }
    fn leaf(&mut self, tag: &str, value: &str) {
        if value.is_empty() {
            self.line(&format!("<{tag} />"));
        } else {
            self.line(&format!("<{tag}>{}</{tag}>", esc(value)));
        }
    }
    fn unit(&mut self, tag: &str, value: &str) {
        self.line(&format!("<{tag} unitCode=\"HUR\">{}</{tag}>", esc(value)));
    }
}

/// `YYYY-MM-DD HH:MM` to ISO seconds form; blank stays blank.
fn iso(stamp: &str) -> String {
    let s = stamp.trim();
    match s.len() {
        0 => String::new(),
        10 => format!("{s}T00:00:00"),
        _ => format!("{}T{}:00", &s[..10], &s[11..16]),
    }
}

fn float_text(s: &str) -> String {
    format!("{:.1}", number_of(s))
}

fn day_code(iso_day: usize) -> &'static str {
    ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"][iso_day]
}

/// Working weekdays (Monday first) and the exception dates with no working time, from a calendar record.
fn calendar_parts(data: &str) -> (Vec<usize>, Vec<String>) {
    let mut working = Vec::new();
    // numbers weekdays 1 (Sunday) to 7 (Saturday).
    for iso_day in 0..7usize {
        let compat_day = (iso_day + 1) % 7 + 1;
        let key = format!("(0||{compat_day}()(");
        if let Some(at) = data.find(&key) {
            // A shift says its start or its end first.
            if ["(0||0(s|", "(0||0(f|"].iter().any(|shift| data[at + key.len()..].trim_start_matches(['\u{7f}', ' ', '\r', '\n']).starts_with(shift)) {
                working.push(iso_day);
            }
        }
    }
    let mut holidays = Vec::new();
    if let Some(at) = data.find("Exceptions()") {
        let rest = &data[at..];
        let mut i = 0;
        while let Some(p) = rest[i..].find("(d|") {
            let start = i + p + 3;
            let Some(end) = rest[start..].find(')') else { break };
            let after = &rest[start + end..];
            if after.starts_with(")()") {
                if let Ok(serial) = rest[start..start + end].parse::<i64>() {
                    if let Some(d) = chrono::NaiveDate::from_ymd_opt(1899, 12, 30).and_then(|b| b.checked_add_signed(chrono::Duration::days(serial))) {
                        holidays.push(d.format("%Y-%m-%d").to_string());
                    }
                }
            }
            i = start + end;
        }
    }
    (working, holidays)
}

fn relationship_code(compat: &str) -> &'static str {
    match compat {
        "PR_SS" => "S2S",
        "PR_FF" => "F2F",
        "PR_SF" => "S2F",
        _ => "F2S",
    }
}

/// The UN/CEFACT workbook of the standard form for an XER; `created_at` is `YYYY-MM-DD HH:MM`.
pub fn export(xer: &[u8], created_at: &str) -> Result<Export> {
    let doc = match XerDocument::parse(xer.to_vec(), TextEncoding::Utf8) {
        Ok(d) => d,
        Err(_) => XerDocument::parse(xer.to_vec(), TextEncoding::Windows1252)?,
    };
    let projects = Rows::of(&doc, "PROJECT").each();
    let project = projects.first().ok_or("The XER has no project")?;
    let proj_id = project.get("proj_id");
    let wbs_rows = Rows::of(&doc, "PROJWBS").each();
    let wbs = hierarchy(&doc, "PROJWBS", "wbs_id", "wbs_short_name", "parent_wbs_id");
    let root_name = wbs_rows.iter().find(|r| r.get("proj_node_flag") == "Y").map(|r| r.get("wbs_name").to_owned()).unwrap_or_default();
    let project_name = if root_name.is_empty() { project.get("proj_short_name").to_owned() } else { root_name.clone() };
    let data_date = project.get("last_recalc_date").to_owned();
    // The WBS path below the project root: BLD.BLD.1 (the root node itself stands for the project).
    let below_root = |wbs_id: &str| -> Option<String> {
        let full = path_of(wbs_id, &wbs);
        full.split_once('.').map(|(_, rest)| rest.to_owned())
    };
    let node_id = |wbs_id: &str| below_root(wbs_id).unwrap_or_else(|| project_name.clone());
    let tasks = Rows::of(&doc, "TASK").each();
    let task_by_id: HashMap<&str, &Row> = tasks.iter().map(|r| (r.get("task_id"), r)).collect();
    let assignments = Rows::of(&doc, "TASKRSRC").each();
    let costs = Rows::of(&doc, "PROJCOST").each();
    let rsrcs = Rows::of(&doc, "RSRC").each();
    let rsrc_by_id: HashMap<&str, Row> = rsrcs.iter().map(|r| (r.get("rsrc_id"), *r)).collect();
    let calendars = Rows::of(&doc, "CALENDAR").each();
    let calendar_by_id: HashMap<&str, Row> = calendars.iter().map(|r| (r.get("clndr_id"), *r)).collect();
    let day = created_at.get(..10).unwrap_or(created_at);

    let mut w = W { out: String::new(), depth: 0 };
    w.line("<?xml version=\"1.0\" encoding=\"utf-8\"?>");
    w.line("<!--Created by SAM Scheduler-->");
    w.open("rsm:CostSchedule xmlns:rsm=\"urn:un:unece:uncefact:data:standard:CostSchedule:3\" xmlns:ram=\"urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:8\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\"");

    w.open("rsm:CostScheduleReportDocument");
    w.leaf("ram:CreationDateTime", &iso(created_at));
    w.leaf("ram:SubmissionDateTime", &iso(created_at));
    w.leaf("ram:Description", &project_name);
    w.leaf("ram:SecurityTypeCode", "UNC");
    w.leaf("ram:ScheduleTypeCode", "RNS");
    w.open("ram:OwnerProjectParty");
    w.leaf("ram:Name", "null");
    w.close("ram:OwnerProjectParty");
    w.close("rsm:CostScheduleReportDocument");

    // Calendars the project uses: its default, then each resource's.
    let mut used: Vec<&str> = vec![project.get("clndr_id")];
    for a in &assignments {
        if let Some(r) = rsrc_by_id.get(a.get("rsrc_id")) {
            let c = r.get("clndr_id");
            if !c.is_empty() && !used.contains(&c) {
                used.push(c);
            }
        }
    }
    w.open("rsm:ProgressMonitoredContract");
    w.leaf("ram:ID", "1");
    w.open("ram:ContainedProgressMonitoredProject");
    w.leaf("ram:ID", proj_id);
    w.leaf("ram:Name", &project_name);
    w.open("ram:ReportingPlanProjectPeriod");
    w.leaf("ram:StartDateTime", &iso(project.get("plan_start_date")));
    w.leaf("ram:EndDateTime", &iso(day));
    w.close("ram:ReportingPlanProjectPeriod");
    for id in &used {
        let Some(c) = calendar_by_id.get(id) else { continue };
        let (working, holidays) = calendar_parts(c.get("clndr_data"));
        w.open("ram:BaselineProjectScheduleCalendar");
        w.leaf("ram:ID", id);
        w.leaf("ram:Name", c.get("clndr_name"));
        for h in &holidays {
            w.leaf("ram:HolidayDate", h);
        }
        w.open("ram:AssociatedProjectWorkShift");
        w.leaf("ram:ID", "1");
        w.leaf("ram:StartDayCode", "MON");
        for d in &working {
            w.leaf("ram:WorkDayCode", day_code(*d));
        }
        w.open("ram:EffectiveProjectPeriod");
        w.unit("ram:DurationMeasure", &number_text(number_of(c.get("day_hr_cnt"))));
        w.close("ram:EffectiveProjectPeriod");
        w.close("ram:AssociatedProjectWorkShift");
        w.close("ram:BaselineProjectScheduleCalendar");
    }
    w.close("ram:ContainedProgressMonitoredProject");
    w.close("rsm:ProgressMonitoredContract");

    // Relationships.
    let mut n = 0;
    for r in Rows::of(&doc, "TASKPRED").each() {
        let (pred, succ) = (r.get("pred_task_id"), r.get("task_id"));
        if !task_by_id.contains_key(pred) || !task_by_id.contains_key(succ) {
            continue;
        }
        n += 1;
        w.open("rsm:ProjectScheduleTaskRelationship");
        w.leaf("ram:ID", &format!("TR{n:02}"));
        w.leaf("ram:TypeCode", relationship_code(r.get("pred_type")));
        w.unit("ram:LagTimeMeasure", &number_text(number_of(r.get("lag_hr_cnt"))));
        w.open("ram:SuccessorSpecifiedProjectScheduleTask");
        w.leaf("ram:ID", succ);
        w.leaf("ram:ProjectID", proj_id);
        w.close("ram:SuccessorSpecifiedProjectScheduleTask");
        w.open("ram:PredecessorSpecifiedProjectScheduleTask");
        w.leaf("ram:ID", pred);
        w.leaf("ram:ProjectID", proj_id);
        w.close("ram:PredecessorSpecifiedProjectScheduleTask");
        w.close("rsm:ProjectScheduleTaskRelationship");
    }

    // Resources: the blank other-direct-cost resource lists first, then each assigned resource once.
    w.open("rsm:ProjectResource");
    w.leaf("ram:ID", "");
    w.leaf("ram:CostCategoryCode", "ODC");
    w.close("rsm:ProjectResource");
    let mut seen: Vec<&str> = Vec::new();
    for a in &assignments {
        let id = a.get("rsrc_id");
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);
        let Some(r) = rsrc_by_id.get(id) else { continue };
        w.open("rsm:ProjectResource");
        w.leaf("ram:ID", id);
        w.leaf("ram:Name", r.get("rsrc_name"));
        w.leaf("ram:CostCategoryCode", if r.get("rsrc_type") == "RT_Labor" { "LAB" } else { "MAT" });
        w.open("ram:ScheduleProjectScheduleCalendar");
        w.leaf("ram:ID", if r.get("clndr_id").is_empty() { project.get("clndr_id") } else { r.get("clndr_id") });
        w.close("ram:ScheduleProjectScheduleCalendar");
        w.close("rsm:ProjectResource");
    }

    // The period an activity occupies, early dates standing in as the standard behaviour does (the data date for finished work).
    let span = |t: &Row| -> (String, String) {
        let s = [t.get("act_start_date"), t.get("early_start_date"), t.get("target_start_date")].into_iter().find(|v| !v.is_empty()).unwrap_or(&data_date).to_owned();
        let e = [t.get("act_end_date"), t.get("early_end_date"), t.get("target_end_date")].into_iter().find(|v| !v.is_empty()).unwrap_or(&data_date).to_owned();
        (s, e)
    };

    // WBS summary tasks.
    for r in wbs_rows.iter().filter(|r| r.get("proj_node_flag") != "Y") {
        let id = r.get("wbs_id");
        let under = |t: &Row| {
            let mut at = t.get("wbs_id").to_owned();
            for _ in 0..64 {
                if at == id {
                    return true;
                }
                match wbs_rows.iter().find(|x| x.get("wbs_id") == at) {
                    Some(x) if !x.get("parent_wbs_id").is_empty() => at = x.get("parent_wbs_id").to_owned(),
                    _ => return false,
                }
            }
            false
        };
        let inside: Vec<&Row> = tasks.iter().filter(|t| under(t)).collect();
        let start = inside.iter().map(|t| span(t).0).min().unwrap_or_default();
        let end = inside.iter().map(|t| span(t).1).max().unwrap_or_default();
        w.open("rsm:ProjectScheduleTask");
        w.leaf("ram:ID", id);
        w.leaf("ram:DataNodeID", &format!("CWBS_{}", node_id(id)));
        w.leaf("ram:Name", r.get("wbs_name"));
        w.unit("ram:FreeFloatDurationMeasure", "0");
        w.unit("ram:TotalFloatDurationMeasure", "0");
        w.leaf("ram:TypeCode", "SUM");
        w.unit("ram:TotalDurationMeasure", "0");
        w.unit("ram:RemainingDurationMeasure", "0");
        w.leaf("ram:ProjectID", proj_id);
        w.open("ram:ScheduleProjectScheduleCalendar");
        w.leaf("ram:ID", "0");
        w.close("ram:ScheduleProjectScheduleCalendar");
        w.open("ram:CurrentScheduledBasePeriod");
        w.leaf("ram:StartDateTime", &iso(&start));
        w.leaf("ram:EndDateTime", &iso(&end));
        w.leaf("ram:Description", "early");
        w.close("ram:CurrentScheduledBasePeriod");
        w.close("rsm:ProjectScheduleTask");
    }

    // Activities.
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for t in &tasks {
        let tid = t.get("task_id");
        let status = t.get("status_code");
        let total = number_of(t.get("target_drtn_hr_cnt"));
        let remain = number_of(t.get("remain_drtn_hr_cnt"));
        let percent = match status {
            "TK_Complete" => 100.0,
            "TK_NotStart" => 0.0,
            _ if total > 0.0 => ((total - remain.min(total)) / total * 10_000.0).round() / 100.0,
            _ => 0.0,
        };
        let type_code = match t.get("task_type") {
            "TT_Mile" | "TT_FinMile" => "MS",
            "TT_LOE" => "HAM",
            _ => "AC",
        };
        let pick = |a: &str, b: &str| if !t.get(a).is_empty() { t.get(a).to_owned() } else if !t.get(b).is_empty() { t.get(b).to_owned() } else { String::new() };
        let early_start = pick("early_start_date", "");
        let early_end = pick("early_end_date", "");
        let early = (if early_start.is_empty() { data_date.clone() } else { early_start }, if early_end.is_empty() { data_date.clone() } else { early_end });
        let late_start = pick("late_start_date", "");
        let late_end = pick("late_end_date", "");
        let late = (if late_start.is_empty() { data_date.clone() } else { late_start }, if late_end.is_empty() { data_date.clone() } else { late_end });
        w.open("rsm:ProjectScheduleTask");
        w.leaf("ram:ID", tid);
        w.leaf("ram:DataNodeID", &node_id(t.get("wbs_id")));
        w.leaf("ram:Name", t.get("task_name"));
        w.leaf("ram:CalculatedCompletionPercent", &number_text((percent * 100.0f64).round() / 100.0));
        w.leaf("ram:AssessedCompletionPercent", &number_text((percent * 100.0f64).round() / 100.0));
        w.unit("ram:FreeFloatDurationMeasure", &float_text(t.get("free_float_hr_cnt")));
        w.unit("ram:TotalFloatDurationMeasure", &float_text(t.get("total_float_hr_cnt")));
        w.leaf("ram:TypeCode", type_code);
        w.unit("ram:TotalDurationMeasure", &number_text(total));
        w.unit("ram:RemainingDurationMeasure", &number_text(remain));
        w.leaf("ram:ProjectID", proj_id);
        w.open("ram:ScheduleProjectScheduleCalendar");
        w.leaf("ram:ID", t.get("clndr_id"));
        w.close("ram:ScheduleProjectScheduleCalendar");
        for (which, (s, e)) in [("early", &early), ("late", &late)] {
            w.open("ram:CurrentScheduledBasePeriod");
            w.leaf("ram:StartDateTime", &iso(s));
            w.leaf("ram:EndDateTime", &iso(e));
            w.leaf("ram:Description", which);
            w.close("ram:CurrentScheduledBasePeriod");
        }
        if !t.get("act_start_date").is_empty() {
            w.open("ram:ActualScheduledBasePeriod");
            w.leaf("ram:StartDateTime", &iso(t.get("act_start_date")));
            if !t.get("act_end_date").is_empty() {
                w.leaf("ram:EndDateTime", &iso(t.get("act_end_date")));
            }
            w.close("ram:ActualScheduledBasePeriod");
        }
        let (bs, be) = (
            [t.get("target_start_date"), &early.0].into_iter().find(|v| !v.is_empty()).unwrap_or("").to_owned(),
            [t.get("target_end_date"), &early.1].into_iter().find(|v| !v.is_empty()).unwrap_or("").to_owned(),
);
        w.open("ram:BaselineScheduledBasePeriod");
        w.leaf("ram:StartDateTime", &iso(&bs));
        w.leaf("ram:EndDateTime", &iso(&be));
        w.leaf("ram:Description", "early");
        w.close("ram:BaselineScheduledBasePeriod");

        // Expenses, then each resource: an actual (ACP) and an estimate (EST) element apiece.
        let mine: Vec<&Row> = costs.iter().filter(|c| c.get("task_id") == tid).collect();
        let allocated = |w: &mut W, ra: &str, code: &str, amount: f64, qty: Option<f64>, resource: Option<(&str, &str, &str, &str, f64, &str, &str)>| {
            w.open("ram:RequiredProjectResourceAssignment");
            w.leaf("ram:ID", ra);
            w.leaf("ram:CostManagementCode", code);
            w.leaf("ram:ResourceAmount", &number_text(amount));
            w.leaf("ram:DurationBasedIndicator", "false");
            if let Some(q) = qty {
                w.leaf("ram:HourResourceQuantity", &number_text(q));
            }
            w.open("ram:AllocatedProjectResource");
            match resource {
                None => {
                    w.leaf("ram:ID", "");
                    w.leaf("ram:Name", "");
                    w.leaf("ram:PlanMeasureTypeCode", "DC");
                    w.leaf("ram:CostCategoryCode", "ODC");
                }
                Some((id, name, plan, category, hours, from, to)) => {
                    w.leaf("ram:ID", id);
                    w.leaf("ram:Name", name);
                    w.leaf("ram:PlanMeasureTypeCode", plan);
                    w.leaf("ram:CostCategoryCode", category);
                    w.open("ram:AvailabilityProjectPeriod");
                    w.unit("ram:DurationMeasure", &number_text(hours));
                    if !from.is_empty() {
                        w.leaf("ram:StartDateTime", &iso(from));
                    }
                    if !to.is_empty() {
                        w.leaf("ram:EndDateTime", &iso(to));
                    }
                    w.close("ram:AvailabilityProjectPeriod");
                }
            }
            w.close("ram:AllocatedProjectResource");
            w.close("ram:RequiredProjectResourceAssignment");
        };
        if !mine.is_empty() {
            let act: f64 = mine.iter().map(|c| number_of(c.get("act_cost"))).sum();
            let target: f64 = mine.iter().map(|c| number_of(c.get("target_cost"))).sum();
            let actual_qty: f64 = mine.iter().map(|c| { let p = number_of(c.get("cost_per_qty")); if p == 0.0 { 0.0 } else { (number_of(c.get("act_cost")) / p).trunc() } }).sum();
            let target_qty: f64 = mine.iter().map(|c| number_of(c.get("target_qty"))).sum();
            let ra = format!("RA_{tid}_");
            allocated(&mut w, &ra, "ACP", act, Some(actual_qty), None);
            allocated(&mut w, &ra, "EST", target, Some(target_qty), None);
        }
        let (mut actual_labor, mut actual_other, mut planned_labor, mut planned_other) = (0.0, 0.0, 0.0, 0.0);
        for a in assignments.iter().filter(|a| a.get("task_id") == tid) {
            let Some(r) = rsrc_by_id.get(a.get("rsrc_id")) else { continue };
            let labor = r.get("rsrc_type") == "RT_Labor";
            let (plan, category) = if labor { ("HR", "LAB") } else { ("UN", "MAT") };
            let ra = format!("RA_{tid}_{}", a.get("rsrc_id"));
            let act_cost = number_of(a.get("act_reg_cost")) + number_of(a.get("act_ot_cost"));
            let act_qty = number_of(a.get("act_reg_qty")) + number_of(a.get("act_ot_qty"));
            let target_cost = number_of(a.get("target_cost"));
            let target_qty = number_of(a.get("target_qty"));
            if labor {
                actual_labor += act_cost;
                planned_labor += target_cost;
            } else {
                actual_other += act_cost;
                planned_other += target_cost;
            }
            let hours = |q: f64| if labor { Some(q) } else { None };
            allocated(&mut w, &ra, "ACP", act_cost, hours(act_qty), Some((a.get("rsrc_id"), r.get("rsrc_name"), plan, category, act_qty, a.get("act_start_date"), a.get("act_end_date"))));
            allocated(&mut w, &ra, "EST", target_cost, hours(target_qty), Some((a.get("rsrc_id"), r.get("rsrc_name"), plan, category, target_qty, a.get("target_start_date"), a.get("target_end_date"))));
        }
        for (i, (name, value)) in [("ActualLaborCost", actual_labor), ("ActualNonLaborCost", actual_other), ("PlannedLaborCost", planned_labor), ("PlannedNonLaborCost", planned_other)].into_iter().enumerate() {
            w.open("ram:UserDefinedProjectNote");
            w.leaf("ram:ID", &format!("NOTE_{tid}_{:02}", i + 1));
            w.leaf("ram:Name", name);
            w.leaf("ram:Content", &number_text(value));
            w.close("ram:UserDefinedProjectNote");
        }
        w.close("rsm:ProjectScheduleTask");
        *counts.entry("tasks".into()).or_default() += 1;
    }
    *counts.entry("relationships".into()).or_default() += n;
    *counts.entry("wbs".into()).or_default() += wbs_rows.iter().filter(|r| r.get("proj_node_flag") != "Y").count();

    w.open("rsm:ProjectSoftwareConfiguration");
    w.open("ram:SpecifiedProjectSoftware");
    w.leaf("ram:Name", "SAM Scheduler");
    // r19: the software block names its version and author as every export of this format does (outputs_compat_contract).
    w.leaf("ram:VersionID", env!("CARGO_PKG_VERSION"));
    w.leaf("ram:AuthorName", "Sam and Sain co.");
    w.close("ram:SpecifiedProjectSoftware");
    w.close("rsm:ProjectSoftwareConfiguration");
    let mut text = w.out;
    text.push_str("</rsm:CostSchedule>");
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(text.as_bytes());
    let report = Report {
        rows: counts,
        notices: vec![
            "Source UN/CEFACT Format 6 layout (rsm:CostSchedule); ids are SAM's (database ids are not written), and the file names SAM Scheduler as its producer.".into(),
            "Lag and floats are in hours as the XER holds them; completed activities carry the data date as their early and late dates when the schedule holds none.".into(),
        ],
        bytes: bytes.len(),
        sha256: sam_domain::sha256(&bytes),
    };
    Ok(Export { bytes, report })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_record_gives_weekdays_and_holidays() {
        let data = "(0||CalendarData()((0||DaysOfWeek()((0||1()())(0||2()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||3()((0||0(s|08:00|f|12:00)())))(0||4()())(0||5()())(0||6()())(0||7()())))(0||Exceptions()((0||0(d|46493)())(0||1(d|46525)())))))";
        let (days, holidays) = calendar_parts(data);
        assert_eq!(days, vec![0, 1]);
        assert_eq!(holidays, vec!["2027-04-16".to_owned(), "2027-05-18".to_owned()]);
    }

    #[test]
    fn stamps_become_iso() {
        assert_eq!(iso("2027-04-12 08:00"), "2027-04-12T08:00:00");
        assert_eq!(iso("2026-11-24"), "2026-11-24T00:00:00");
    }
}
