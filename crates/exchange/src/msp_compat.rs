//!
//! The form: UTF-8 with byte-order mark, CRLF, two-space indents, no newline at the end. Project settings, then the
//! outline codes (resource codes and project-level activity codes), the extended attributes, the calendars (the project's,
//! the base calendars in use, then one derived calendar per resource), the tasks (the project summary task, then each
//! WBS element followed by its activities, activities of the root WBS first), the resources and the assignments.
//! COMMITS and listed in the report notes: task and resource UIDs are SAM's (the standard behaviour writes database ids), and the rate rows'
//! RatesFrom is the export time as in the standard file.
use crate::msp_xml::{MspExport, MspExportReport, MspVersion};
use crate::xlsx_compat::{Row, Rows, hierarchy, number_of, number_text, path_of};
use crate::{TextEncoding, XerDocument};
use std::collections::HashMap;

type Result<T> = std::result::Result<T, String>;

struct W {
    out: String,
    depth: usize,
}
fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
fn cdata(s: &str) -> String {
    format!("<![CDATA[{}]]>", s.replace("]]>", "]]]]><![CDATA[>"))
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
        self.line(&format!("<{tag}>{}</{tag}>", xml(value)));
    }
    fn text(&mut self, tag: &str, value: &str) {
        self.line(&format!("<{tag}>{}</{tag}>", cdata(value)));
    }
    fn empty(&mut self, tag: &str) {
        self.line(&format!("<{tag} />"));
    }
}

fn iso(stamp: &str) -> String {
    let s = stamp.trim();
    match s.len() {
        0 => String::new(),
        10 => format!("{s}T00:00:00"),
        _ => format!("{}T{}:00", &s[..10], &s[11..16]),
    }
}

/// `PT40H0M0S` from a number of hours.
fn pt(hours: f64) -> String {
    let minutes = (hours * 60.0).round() as i64;
    format!("PT{}H{}M0S", minutes / 60, minutes % 60)
}

fn first<'a>(r: &Row<'a>, fields: &[&str]) -> &'a str {
    fields.iter().map(|f| r.get(f)).find(|v| !v.is_empty()).unwrap_or("")
}

/// Weekday working times (index 0 = Sunday... 6 = Saturday, the standard 1 to 7) and exception dates from a calendar record.
fn calendar_parts(data: &str) -> (Vec<Vec<(String, String)>>, Vec<String>) {
    let mut days: Vec<Vec<(String, String)>> = vec![Vec::new(); 7];
    let exceptions_at = data.find("Exceptions()").unwrap_or(data.len());
    for (i, times) in days.iter_mut().enumerate() {
        let key = format!("(0||{}()(", i + 1);
        let Some(at) = data.find(&key) else { continue };
        // The day's block ends where the next weekday or the exceptions begin.
        let next = (i + 2..=7).filter_map(|d| data[at + key.len()..].find(&format!("(0||{d}()")).map(|p| at + key.len() + p)).min().unwrap_or(exceptions_at).min(exceptions_at);
        let block = &data[at + key.len()..next.max(at + key.len())];
        let mut rest = block;
        while let Some(p) = rest.find("(s|") {
            let body = &rest[p + 3..];
            let Some((from, tail)) = body.split_once("|f|") else { break };
            let to: String = tail.chars().take_while(|c| *c != ')').collect();
            times.push((from.to_owned(), to));
            rest = &tail[tail.find(')').unwrap_or(0)..];
        }
    }
    let mut holidays = Vec::new();
    if exceptions_at < data.len() {
        let rest = &data[exceptions_at..];
        let mut i = 0;
        while let Some(p) = rest[i..].find("(d|") {
            let start = i + p + 3;
            let Some(end) = rest[start..].find(')') else { break };
            if rest[start + end..].starts_with(")()") {
                if let Ok(serial) = rest[start..start + end].parse::<i64>() {
                    if let Some(d) = chrono::NaiveDate::from_ymd_opt(1899, 12, 30).and_then(|b| b.checked_add_signed(chrono::Duration::days(serial))) {
                        holidays.push(d.format("%Y-%m-%dT00:00:00").to_string());
                    }
                }
            }
            i = start + end;
        }
    }
    (days, holidays)
}

/// Working hours of a calendar record between two `YYYY-MM-DD HH:MM` stamps (shifts clipped to the span; holidays and
/// non-working weekdays count nothing).
fn span_hours(calendar: &str, start: &str, finish: &str) -> f64 {
    use chrono::{Datelike, NaiveDateTime, Timelike};
    let parse = |s: &str| NaiveDateTime::parse_from_str(s.trim(), "%Y-%m-%d %H:%M").ok();
    let (Some(from), Some(to)) = (parse(start), parse(finish)) else { return 0.0 };
    if to <= from {
        return 0.0;
    }
    let (days, holidays) = calendar_parts(calendar);
    let minutes = |t: &str| -> Option<i64> {
        let (h, m) = t.split_once(':')?;
        Some(h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?)
    };
    let mut total = 0i64;
    let mut day = from.date();
    while day <= to.date() {
        let key = format!("{}T00:00:00", day.format("%Y-%m-%d"));
        if !holidays.contains(&key) {
            let compat_day = day.weekday().num_days_from_sunday() as usize;
            for (a, b) in &days[compat_day] {
                let (Some(a), Some(b)) = (minutes(a), minutes(b)) else { continue };
                let lo = if day == from.date() { a.max(i64::from(from.time().hour() * 60 + from.time().minute())) } else { a };
                let hi = if day == to.date() { b.min(i64::from(to.time().hour() * 60 + to.time().minute())) } else { b };
                if hi > lo {
                    total += hi - lo;
                }
            }
        }
        match day.succ_opt() {
            Some(d) => day = d,
            None => break,
        }
    }
    total as f64 / 60.0
}

fn link_type(compat: &str) -> &'static str {
    match compat {
        "PR_FF" => "0",
        "PR_SF" => "2",
        "PR_SS" => "3",
        _ => "1",
    }
}

fn constraint(code: &str) -> &'static str {
    match code {
        "CS_ALAP" => "1",
        "CS_MANDSTART" => "2",
        "CS_MANDFIN" => "3",
        "CS_MSOA" => "4",
        "CS_MSOB" => "5",
        "CS_MEOA" => "6",
        "CS_MEOB" => "7",
        _ => "0",
    }
}

/// The project as the standard Microsoft Project XML 2002/3 export; `exported_at` is `YYYY-MM-DD HH:MM`.
pub fn export(xer: &[u8], exported_at: &str, version: MspVersion) -> Result<MspExport> {
    let doc = match XerDocument::parse(xer.to_vec(), TextEncoding::Utf8) {
        Ok(d) => d,
        Err(_) => XerDocument::parse(xer.to_vec(), TextEncoding::Windows1252)?,
    };
    let projects = Rows::of(&doc, "PROJECT").each();
    let project = projects.first().ok_or("The XER has no project")?;
    let wbs_rows = Rows::of(&doc, "PROJWBS").each();
    let wbs = hierarchy(&doc, "PROJWBS", "wbs_id", "wbs_short_name", "parent_wbs_id");
    let root = wbs_rows.iter().find(|r| r.get("proj_node_flag") == "Y").ok_or("The project has no root WBS")?;
    let project_name = root.get("wbs_name").to_owned();
    let data_date = project.get("last_recalc_date").to_owned();
    let tasks = Rows::of(&doc, "TASK").each();
    let assignments = Rows::of(&doc, "TASKRSRC").each();
    let costs = Rows::of(&doc, "PROJCOST").each();
    let rsrcs = Rows::of(&doc, "RSRC").each();
    let rsrc_by_id: HashMap<&str, Row> = rsrcs.iter().map(|r| (r.get("rsrc_id"), *r)).collect();
    let calendars = Rows::of(&doc, "CALENDAR").each();
    let calendar_by_id: HashMap<&str, Row> = calendars.iter().map(|r| (r.get("clndr_id"), *r)).collect();
    let currency = Rows::of(&doc, "CURRTYPE").each();
    let (symbol, digits) = currency.iter().find(|c| crate::xer_currency_import::is_one(c.get("base_exch_rate"))).or_else(|| currency.first()).map(|c| (c.get("curr_symbol").to_owned(), c.get("decimal_digit_cnt").to_owned())).unwrap_or(("$".into(), "2".into()));
    let default_cal = project.get("clndr_id");
    let day_hours = number_of(calendar_by_id.get(default_cal).map(|c| c.get("day_hr_cnt")).unwrap_or("8"));
    let week_hours = number_of(calendar_by_id.get(default_cal).map(|c| c.get("week_hr_cnt")).unwrap_or("40"));
    let rel_below_root = |wbs_id: &str| path_of(wbs_id, &wbs).split_once('.').map(|(_, r)| r.to_owned());

    // Outline order: the root's activities, then each WBS element (children in sequence) with its activities.
    let mut order: Vec<(Option<Row>, Option<Row>, usize)> = Vec::new(); // (wbs, task, level)
    let mut wbs_sorted: Vec<Row> = wbs_rows.iter().filter(|r| r.get("proj_node_flag") != "Y").copied().collect();
    wbs_sorted.sort_by_key(|r| number_of(r.get("seq_num")) as i64);
    for t in tasks.iter().filter(|t| t.get("wbs_id") == root.get("wbs_id")) {
        order.push((None, Some(*t), 1));
    }
    fn walk<'a>(parent: &str, level: usize, wbs_sorted: &[Row<'a>], tasks: &[Row<'a>], order: &mut Vec<(Option<Row<'a>>, Option<Row<'a>>, usize)>) {
        for w in wbs_sorted.iter().filter(|w| w.get("parent_wbs_id") == parent) {
            order.push((Some(*w), None, level));
            for t in tasks.iter().filter(|t| t.get("wbs_id") == w.get("wbs_id")) {
                order.push((None, Some(*t), level + 1));
            }
            walk(w.get("wbs_id"), level + 1, wbs_sorted, tasks, order);
        }
    }
    walk(root.get("wbs_id"), 1, &wbs_sorted, &tasks, &mut order);
    // UID and ID: the project summary task is 0, the rest follow in outline order.
    let mut uid_of_task: HashMap<&str, usize> = HashMap::new();
    for (i, (_, t, _)) in order.iter().enumerate() {
        if let Some(t) = t.as_ref() {
            uid_of_task.insert(t.get("task_id"), i + 1);
        }
    }

    // Codes: resource code types, and activity code types of this project.
    let rcat_types = Rows::of(&doc, "RCATTYPE").each();
    let rcat_vals = Rows::of(&doc, "RCATVAL").each();
    let actv_types: Vec<Row> = Rows::of(&doc, "ACTVTYPE").each().into_iter().filter(|r| r.get("actv_code_type_scope") == "AS_Project").collect();
    let actv_vals = Rows::of(&doc, "ACTVCODE").each();
    let field_id = |resource: bool, i: usize| if resource { 205_521_174 + 2 * i as i64 } else { 188_744_096 + 2 * i as i64 };

    let mut w = W { out: String::new(), depth: 0 };
    w.line("<?xml version=\"1.0\" encoding=\"utf-8\"?>");
    w.line("<Project xmlns=\"http://schemas.microsoft.com/project\">");
    w.depth = 1;
    if version != MspVersion::Xml2002_3 {
        w.leaf("SaveVersion", &version.save_version().to_string());
    }
    w.text("Name", &project_name);
    w.text("Title", &project_name);
    w.leaf("ScheduleFromStart", "1");
    w.leaf("StartDate", &iso(project.get("plan_start_date")));
    w.leaf("FYStartDate", "1");
    w.leaf("CriticalSlackLimit", "0");
    w.leaf("CurrencyDigits", &digits);
    w.leaf("CurrencySymbol", &symbol);
    w.leaf("CurrencySymbolPosition", "0");
    w.leaf("CalendarUID", default_cal);
    w.leaf("MinutesPerDay", &number_text(day_hours * 60.0));
    w.leaf("MinutesPerWeek", &number_text(week_hours * 60.0));
    w.leaf("DefaultTaskType", "1");
    w.leaf("DurationFormat", "7");
    w.leaf("WorkFormat", "2");
    w.leaf("HonorConstraints", "1");
    w.leaf("NewTasksEffortDriven", "0");
    w.leaf("NewTasksEstimated", "0");
    w.leaf("TaskUpdatesResource", "1");
    w.leaf("WeekStartDay", "0");
    w.leaf("StatusDate", &iso(&data_date));
    w.leaf("CurrentDate", &iso(&data_date));

    let code_blocks: Vec<(i64, String, Vec<(String, String, String)>)> = rcat_types
.iter()
.enumerate()
.map(|(i, t)| {
            let vals = rcat_vals.iter().filter(|v| v.get("rsrc_catg_type_id") == t.get("rsrc_catg_type_id")).map(|v| (v.get("rsrc_catg_id").to_owned(), v.get("rsrc_catg_short_name").to_owned(), v.get("rsrc_catg_name").to_owned())).collect();
            (field_id(true, i), t.get("rsrc_catg_type").to_owned(), vals)
        })
.chain(actv_types.iter().enumerate().map(|(i, t)| {
            let vals = actv_vals.iter().filter(|v| v.get("actv_code_type_id") == t.get("actv_code_type_id")).map(|v| (v.get("actv_code_id").to_owned(), v.get("short_name").to_owned(), v.get("actv_code_name").to_owned())).collect();
            (field_id(false, i), t.get("actv_code_type").to_owned(), vals)
        }))
.collect();
    if !code_blocks.is_empty() {
        w.open("OutlineCodes");
        for (fid, alias, vals) in &code_blocks {
            w.open("OutlineCode");
            w.leaf("FieldID", &fid.to_string());
            w.text("Alias", alias);
            w.open("Values");
            for (id, short, name) in vals {
                w.open("Value");
                w.leaf("ValueID", id);
                w.leaf("ParentValueID", "0");
                w.leaf("Value", short);
                w.leaf("Description", name);
                w.close("Value");
            }
            w.close("Values");
            for (tag, v) in [("Enterprise", "0"), ("ResourceSubstitutionEnabled", "0"), ("LeafOnly", "0"), ("AllLevelsRequired", "0"), ("OnlyTableValuesAllowed", "0")] {
                w.leaf(tag, v);
            }
            w.open("Masks");
            w.open("Mask");
            w.leaf("Level", "1");
            w.leaf("Type", "3");
            w.leaf("Length", "0");
            w.leaf("Separator", ".");
            w.close("Mask");
            w.close("Masks");
            w.close("OutlineCode");
        }
        w.close("OutlineCodes");
        w.open("ExtendedAttributes");
        for (fid, alias, _) in &code_blocks {
            w.open("ExtendedAttribute");
            w.leaf("FieldID", &fid.to_string());
            w.leaf("Alias", alias);
            w.close("ExtendedAttribute");
        }
        w.close("ExtendedAttributes");
    }

    // Calendars: the project's own, the base calendars in use, then one derived calendar per resource.
    let mut base: Vec<&str> = Vec::new();
    for c in calendars.iter().filter(|c| c.get("clndr_type") == "CA_Project" && c.get("proj_id") == project.get("proj_id")) {
        base.push(c.get("clndr_id"));
    }
    for id in std::iter::once(default_cal).chain(tasks.iter().map(|t| t.get("clndr_id"))).chain(assignments.iter().filter_map(|a| rsrc_by_id.get(a.get("rsrc_id")).map(|r| r.get("clndr_id")))) {
        if !id.is_empty() && !base.contains(&id) && calendar_by_id.contains_key(id) {
            base.push(id);
        }
    }
    let max_cal = calendars.iter().filter_map(|c| c.get("clndr_id").parse::<i64>().ok()).max().unwrap_or(0);
    let mut used_rsrcs: Vec<&str> = Vec::new();
    for a in &assignments {
        let id = a.get("rsrc_id");
        if !used_rsrcs.contains(&id) && rsrc_by_id.contains_key(id) {
            used_rsrcs.push(id);
        }
    }
    let rsrc_cal_uid: HashMap<&str, i64> = used_rsrcs.iter().enumerate().map(|(i, id)| (*id, max_cal + 1 + i as i64)).collect();
    w.open("Calendars");
    for id in &base {
        let Some(c) = calendar_by_id.get(id) else { continue };
        let (days, holidays) = calendar_parts(c.get("clndr_data"));
        w.open("Calendar");
        w.leaf("UID", id);
        w.text("Name", c.get("clndr_name"));
        w.leaf("IsBaseCalendar", "1");
        w.leaf("BaseCalendarUID", "-1");
        w.open("WeekDays");
        for (i, times) in days.iter().enumerate() {
            w.open("WeekDay");
            w.leaf("DayType", &(i + 1).to_string());
            w.leaf("DayWorking", if times.is_empty() { "0" } else { "1" });
            if times.is_empty() {
                w.empty("WorkingTimes");
            } else {
                w.open("WorkingTimes");
                for (from, to) in times {
                    w.open("WorkingTime");
                    w.leaf("FromTime", &format!("{from}:00"));
                    w.leaf("ToTime", &format!("{to}:00"));
                    w.close("WorkingTime");
                }
                w.close("WorkingTimes");
            }
            w.close("WeekDay");
        }
        for h in &holidays {
            w.open("WeekDay");
            w.leaf("DayType", "0");
            w.leaf("DayWorking", "0");
            w.open("TimePeriod");
            w.leaf("FromDate", h);
            w.leaf("ToDate", h);
            w.close("TimePeriod");
            w.close("WeekDay");
        }
        w.close("WeekDays");
        w.close("Calendar");
    }
    for id in &used_rsrcs {
        let r = rsrc_by_id[id];
        let base_uid = if r.get("clndr_id").is_empty() { default_cal } else { r.get("clndr_id") };
        w.open("Calendar");
        w.leaf("UID", &rsrc_cal_uid[id].to_string());
        w.text("Name", r.get("rsrc_name"));
        w.leaf("IsBaseCalendar", "0");
        w.leaf("BaseCalendarUID", base_uid);
        w.close("Calendar");
    }
    w.close("Calendars");

    // Tasks.
    let activity_dates = |t: &Row| -> (String, String) {
        (first(t, &["act_start_date", "early_start_date", "target_start_date"]).to_owned(), first(t, &["act_end_date", "early_end_date", "target_end_date"]).to_owned())
    };
    w.open("Tasks");
    w.open("Task");
    w.leaf("UID", "0");
    w.leaf("ID", "0");
    w.leaf("OutlineNumber", "0");
    w.leaf("OutlineLevel", "0");
    w.leaf("Priority", "900");
    w.leaf("Summary", "1");
    w.leaf("IsSubproject", "0");
    w.leaf("ExternalTask", "0");
    w.close("Task");
    let mut links = 0usize;
    let mut summaries = 0usize;
    let mut uid = 0usize;
    for (wbs_row, task_row, level) in &order {
        uid += 1;
        if let Some(r) = wbs_row {
            summaries += 1;
            w.open("Task");
            w.leaf("UID", &uid.to_string());
            w.leaf("ID", &uid.to_string());
            w.text("Name", r.get("wbs_name"));
            w.leaf("Type", "0");
            w.leaf("IsNull", "0");
            w.leaf("WBS", &rel_below_root(r.get("wbs_id")).unwrap_or_default());
            w.leaf("OutlineLevel", &level.to_string());
            w.leaf("Summary", "1");
            w.leaf("IsSubproject", "0");
            w.leaf("ExternalTask", "0");
            w.leaf("FixedCostAccrual", "3");
            w.leaf("ConstraintType", "0");
            w.close("Task");
            continue;
        }
        let Some(t) = task_row else { continue };
        let tid = t.get("task_id");
        let milestone = matches!(t.get("task_type"), "TT_Mile" | "TT_FinMile");
        let status = t.get("status_code");
        let hammock = matches!(t.get("task_type"), "TT_LOE" | "TT_WBS");
        let mut total = number_of(t.get("target_drtn_hr_cnt"));
        let remain = number_of(t.get("remain_drtn_hr_cnt"));
        let (start, finish) = activity_dates(t);
        let (start, finish) = match t.get("task_type") {
            "TT_Mile" => (start.clone(), start),
            "TT_FinMile" => (finish.clone(), finish),
            _ => (start, finish),
        };
        if hammock {
            // A Level of Effort or WBS Summary task is a Fixed Duration task of the span Schedule calculated (the standard file:
            let calendar = calendar_by_id.get(t.get("clndr_id")).map(|c| c.get("clndr_data")).unwrap_or("");
            total = span_hours(calendar, &start, &finish);
        }
        let mine: Vec<&Row> = assignments.iter().filter(|a| a.get("task_id") == tid).collect();
        let work: f64 = mine.iter().filter(|a| rsrc_by_id.get(a.get("rsrc_id")).is_some_and(|r| r.get("rsrc_type") == "RT_Labor")).map(|a| number_of(a.get("target_qty"))).sum();
        let actual_work: f64 = mine.iter().filter(|a| rsrc_by_id.get(a.get("rsrc_id")).is_some_and(|r| r.get("rsrc_type") == "RT_Labor")).map(|a| number_of(a.get("act_reg_qty")) + number_of(a.get("act_ot_qty"))).sum();
        let expenses: Vec<&Row> = costs.iter().filter(|c| c.get("task_id") == tid).collect();
        let fixed: f64 = expenses.iter().map(|c| number_of(c.get("target_cost"))).sum();
        let accrual = match expenses.first().map(|c| c.get("cost_load_type")) {
            Some("CL_Start") => "1",
            Some("CL_End") => "2",
            _ => "3",
        };
        let percent = match status {
            "TK_Complete" => 100.0,
            "TK_NotStart" => 0.0,
            _ if total > 0.0 => ((total - remain.min(total)) / total * 100.0).round(),
            _ => 0.0,
        };
        let early = (first(t, &["early_start_date"]), first(t, &["early_end_date"]));
        let late = (first(t, &["late_start_date"]), first(t, &["late_end_date"]));
        let dd = data_date.as_str();
        let or_dd = |s: &str| if s.is_empty() { dd.to_owned() } else { s.to_owned() };
        w.open("Task");
        w.leaf("UID", &uid.to_string());
        w.leaf("ID", &uid.to_string());
        w.text("Name", t.get("task_name"));
        w.leaf("Type", if hammock { "1" } else { match t.get("duration_type") { "DT_FixedQty" => "0", "DT_FixedRate" => "2", _ => "1" } });
        w.leaf("IsNull", "0");
        let wbs_text = rel_below_root(t.get("wbs_id")).unwrap_or_else(|| project_name.clone());
        w.text("WBS", &wbs_text);
        w.leaf("OutlineLevel", &level.to_string());
        w.leaf("Priority", "500");
        w.leaf("Start", &iso(&start));
        w.leaf("Finish", &iso(&finish));
        w.leaf("Duration", &pt(if milestone { 0.0 } else { total }));
        w.leaf("DurationFormat", "7");
        w.leaf("Work", &pt(work));
        w.leaf("EffortDriven", "0");
        w.leaf("Milestone", if milestone { "1" } else { "0" });
        w.leaf("Summary", "0");
        w.leaf("IsSubproject", "0");
        w.leaf("ExternalTask", "0");
        w.leaf("EarlyStart", &iso(&or_dd(early.0)));
        w.leaf("EarlyFinish", &iso(&or_dd(early.1)));
        w.leaf("LateStart", &iso(&or_dd(late.0)));
        w.leaf("LateFinish", &iso(&or_dd(late.1)));
        if !t.get("total_float_hr_cnt").is_empty() || !t.get("free_float_hr_cnt").is_empty() {
            w.leaf("FreeSlack", &number_text(number_of(t.get("free_float_hr_cnt"))));
            w.leaf("TotalSlack", &number_text(number_of(t.get("total_float_hr_cnt"))));
        }
        w.leaf("FixedCost", &number_text(fixed * 100.0));
        w.leaf("FixedCostAccrual", accrual);
        w.leaf("PercentComplete", &number_text(percent));
        if !t.get("act_start_date").is_empty() {
            w.leaf("ActualStart", &iso(t.get("act_start_date")));
        }
        if !t.get("act_end_date").is_empty() {
            w.leaf("ActualFinish", &iso(t.get("act_end_date")));
        }
        w.leaf("ActualDuration", &pt(if status == "TK_NotStart" { 0.0 } else { (total - remain).max(0.0) }));
        w.leaf("ActualWork", &pt(actual_work));
        w.leaf("RemainingDuration", &pt(remain));
        w.leaf("ConstraintType", constraint(t.get("cstr_type")));
        if !t.get("cstr_date").is_empty() && constraint(t.get("cstr_type")) != "0" && constraint(t.get("cstr_type")) != "1" {
            w.leaf("ConstraintDate", &iso(t.get("cstr_date")));
        }
        w.leaf("CalendarUID", t.get("clndr_id"));
        w.leaf("IgnoreResourceCalendar", if t.get("task_type") == "TT_Rsrc" { "0" } else if milestone { "0" } else { "1" });
        w.leaf("PhysicalPercentComplete", &number_text(number_of(t.get("phys_complete_pct")).round()));
        for p in Rows::of(&doc, "TASKPRED").each().into_iter().filter(|p| p.get("task_id") == tid) {
            let Some(pu) = uid_of_task.get(p.get("pred_task_id")) else { continue };
            links += 1;
            w.open("PredecessorLink");
            w.leaf("PredecessorUID", &pu.to_string());
            w.leaf("Type", link_type(p.get("pred_type")));
            w.leaf("CrossProject", "0");
            w.leaf("LinkLag", &number_text(number_of(p.get("lag_hr_cnt")) * 600.0));
            w.leaf("LagFormat", "5");
            w.close("PredecessorLink");
        }
        {
            let target_start = first(t, &["target_start_date"]);
            let target_end = first(t, &["target_end_date"]);
            w.open("Baseline");
            w.leaf("Number", "0");
            w.leaf("Start", &iso(if target_start.is_empty() { &start } else { target_start }));
            w.leaf("Finish", &iso(if target_end.is_empty() { &finish } else { target_end }));
            w.leaf("Duration", &pt(if milestone { 0.0 } else { total }));
            w.leaf("DurationFormat", "7");
            w.leaf("Work", &pt(work));
            w.close("Baseline");
        }
        for a in actv_types.iter().enumerate() {
            let (i, ty) = a;
            let code = Rows::of(&doc, "TASKACTV").each().into_iter().find(|x| x.get("task_id") == tid && x.get("actv_code_type_id") == ty.get("actv_code_type_id"));
            if let Some(c) = code {
                w.open("OutlineCode");
                w.leaf("FieldID", &field_id(false, i).to_string());
                w.leaf("ValueID", c.get("actv_code_id"));
                w.close("OutlineCode");
            }
        }
        w.close("Task");
    }
    w.close("Tasks");

    // Resources.
    w.open("Resources");
    for (i, id) in used_rsrcs.iter().enumerate() {
        let r = rsrc_by_id[id];
        w.open("Resource");
        w.leaf("UID", &(order.len() + 1 + i).to_string());
        w.leaf("ID", &(i + 1).to_string());
        w.text("Name", r.get("rsrc_name"));
        w.leaf("Type", "1");
        w.text("Initials", r.get("rsrc_short_name"));
        if r.get("email_addr").is_empty() {
            w.empty("EmailAddress");
        } else {
            w.leaf("EmailAddress", r.get("email_addr"));
        }
        w.leaf("MaxUnits", "1");
        w.leaf("CalendarUID", &rsrc_cal_uid[id].to_string());
        if i > 0 {
            w.empty("Notes");
        }
        w.leaf("IsEnterprise", "0");
        for (ti, ty) in rcat_types.iter().enumerate() {
            let found = Rows::of(&doc, "RSRCRCAT").each().into_iter().find(|x| x.get("rsrc_id") == *id && x.get("rsrc_catg_type_id") == ty.get("rsrc_catg_type_id"));
            if let Some(c) = found {
                w.open("OutlineCode");
                w.leaf("FieldID", &field_id(true, ti).to_string());
                w.leaf("ValueID", c.get("rsrc_catg_id"));
                w.close("OutlineCode");
            }
        }
        let rate_rows = Rows::of(&doc, "RSRCRATE").each();
        if let Some(rate) = rate_rows.iter().find(|x| x.get("rsrc_id") == *id && !x.get("cost_per_qty2").is_empty()) {
            w.open("Rates");
            for table in 0..5 {
                let price = number_of(rate.get(["cost_per_qty", "cost_per_qty2", "cost_per_qty3", "cost_per_qty4", "cost_per_qty5"][table]));
                w.open("Rate");
                w.leaf("RatesFrom", &iso(exported_at));
                w.leaf("RatesTo", "2049-12-31T23:59:00");
                w.leaf("RateTable", &table.to_string());
                w.leaf("StandardRate", &number_text(price));
                w.leaf("OvertimeRate", &number_text(price));
                w.leaf("CostPerUse", "0");
                w.close("Rate");
            }
            w.close("Rates");
        }
        w.close("Resource");
    }
    w.close("Resources");

    // Assignments.
    w.open("Assignments");
    let mut next = order.len() + used_rsrcs.len() + 1;
    let (mut assignments_written, mut assignments_skipped) = (0usize, 0usize);
    for a in &assignments {
        let (Some(tu), Some(ri)) = (uid_of_task.get(a.get("task_id")), used_rsrcs.iter().position(|r| *r == a.get("rsrc_id"))) else {
            assignments_skipped += 1;
            continue;
        };
        assignments_written += 1;
        let act_work = number_of(a.get("act_reg_qty")) + number_of(a.get("act_ot_qty"));
        let remain_work = number_of(a.get("remain_qty"));
        let target = number_of(a.get("target_qty"));
        let percent = if act_work + remain_work > 0.0 { (act_work / (act_work + remain_work) * 100.0).round() } else { 0.0 };
        let start = first(a, &["act_start_date", "restart_date", "target_start_date"]);
        let end = first(a, &["act_end_date", "reend_date", "target_end_date"]);
        w.open("Assignment");
        w.leaf("UID", &next.to_string());
        next += 1;
        w.leaf("TaskUID", &tu.to_string());
        w.leaf("ResourceUID", &(order.len() + 1 + ri).to_string());
        w.leaf("PercentWorkComplete", &number_text(percent));
        if !a.get("act_end_date").is_empty() {
            w.leaf("ActualFinish", &iso(a.get("act_end_date")));
        }
        w.leaf("ActualCost", &number_text(number_of(a.get("act_reg_cost")) + number_of(a.get("act_ot_cost"))));
        w.leaf("ActualOvertimeCost", &number_text(number_of(a.get("act_ot_cost"))));
        w.leaf("ActualOvertimeWork", &pt(number_of(a.get("act_ot_qty"))));
        if !a.get("act_start_date").is_empty() {
            w.leaf("ActualStart", &iso(a.get("act_start_date")));
        }
        w.leaf("ActualWork", &pt(act_work));
        w.leaf("CostRateTable", "0");
        w.leaf("Delay", "0");
        w.leaf("Finish", &iso(end));
        w.leaf("OvertimeWork", &pt(0.0));
        w.leaf("RegularWork", &pt(target));
        w.leaf("RemainingCost", &number_text(number_of(a.get("remain_cost"))));
        w.leaf("RemainingWork", &pt(remain_work));
        w.leaf("Start", &iso(start));
        w.leaf("Units", &number_text(number_of(a.get("target_qty_per_hr")).max(0.0)));
        w.leaf("Work", &pt(target));
        w.leaf("WorkContour", "8");
        w.open("Baseline");
        w.leaf("Number", "0");
        w.leaf("Start", &iso(first(a, &["target_start_date"])));
        w.leaf("Finish", &iso(first(a, &["target_end_date"])));
        w.leaf("Work", &pt(target));
        w.leaf("Cost", &number_text(number_of(a.get("target_cost"))));
        w.close("Baseline");
        w.close("Assignment");
    }
    w.close("Assignments");
    w.depth = 0;
    let mut text = w.out;
    text.push_str("</Project>");
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(text.as_bytes());
    let report = MspExportReport {
        profile: "msp-xml-2002-3-v1",
        sha256: sam_domain::sha256(&bytes),
        bytes: bytes.len(),
        activities: tasks.len(),
        summary_tasks: summaries,
        relationships: links,
        calendars: base.len() + used_rsrcs.len(),
        notes_written: 0,
        notes_left_out: 0,
        assignments: assignments_written,
        assignments_left_out: assignments_skipped,
        assignments_left_out_reason: if assignments_skipped == 0 { String::new() } else { format!("{assignments_skipped} assignments name a task or resource the file does not hold, so they were left out.") },
        note: "Source Microsoft Project XML 2002/3 layout; task and resource UIDs are SAM's (database ids are not written); the layout is write-only (SAM's own MSP import reads SAM's layout).",
    };
    Ok(MspExport { bytes, report })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_span_counts_working_hours_less_holidays() {
        let data = "(0||CalendarData()((0||DaysOfWeek()((0||1()())(0||2()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||3()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||4()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||5()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||6()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||7()())))(0||Exceptions()((0||0(d|46493)())))))";
        // 29 March to 30 April 2027: five weeks of 40 hours less the 16 April holiday (the standard Level of Effort: PT192H).
        assert_eq!(span_hours(data, "2027-03-29 08:00", "2027-04-30 17:00"), 192.0);
    }

    #[test]
    fn durations_are_iso_hours() {
        assert_eq!(pt(40.0), "PT40H0M0S");
        assert_eq!(pt(0.5), "PT0H30M0S");
    }

    #[test]
    fn calendar_gives_working_times_and_holidays() {
        let data = "(0||CalendarData()((0||DaysOfWeek()((0||1()())(0||2()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))(0||7()())))(0||Exceptions()((0||0(d|46493)())))))";
        let (days, holidays) = calendar_parts(data);
        assert!(days[0].is_empty());
        assert_eq!(days[1], vec![("08:00".to_owned(), "12:00".to_owned()), ("13:00".to_owned(), "17:00".to_owned())]);
        assert_eq!(holidays, vec!["2027-04-16T00:00:00".to_owned()]);
    }
}
