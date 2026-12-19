// The Window Analysis reference case: four synthetic updates of an invented project, built here as XER text (no private
// file, invented names) whose movement, progress effect and revision effect per window are known by construction.
// Included by crates/commands/tests/window_analysis_contract.rs and apps/cli/tests/window_analysis_contract.rs.
//
// Project WAREF (Harbour Test Works), Monday 2027-01-04. Calendars: CAL5 (default, Monday to Friday 08:00 to 16:00,
// 8 h days) and CAL7 (every day 08:00 to 16:00). Activities: P1 10 d and P2 10 d on CAL5, Q1 25 d on CAL7, and the
// finish milestone F on CAL7. Logic: P1 -> P2 -> F and Q1 -> F, all finish to start.
//
//   UP1  data date 2027-01-04 08:00  nothing started. P2 finishes 2027-01-29 16:00, Q1 2027-01-28 16:00, F 2027-01-29 16:00.
//   UP2  data date 2027-01-18 08:00  P1 started on time with 2 d remaining; Q1 on plan with 11 d remaining. No revision.
//                                    P1 finishes 01-19, P2 02-02, F 2027-02-02 16:00.
//        W1 = UP1 to UP2: movement +2 working days (960 min), all progress; revisions 0.
//   UP3  data date 2027-02-01 08:00  P1 complete 01-19; P2 started 01-20 with 2 d remaining; Q1 6 d behind plan (6 d
//                                    remaining). Revision: CAL5 has a holiday on 2027-02-02. Q1 now drives F: Q1 finishes
//                                    2027-02-06 16:00 (a Saturday on CAL7), P2 02-03, F 2027-02-06 16:00.
//        W2 = UP2 to UP3: movement +3 working days (1440 min) on CAL5 (the Saturday finish counts as the Friday's end),
//        all progress (the holiday does not touch the driving activity); the driving path moved from P1, P2 to Q1;
//        the driving activity is Q1.
//   UP4  data date 2027-02-02 08:00  Q1 2 d remaining (it caught up 3 d), P2 4 h remaining. Revisions: the holiday is
//                                    removed from CAL5 and the relationship Q1 -> F gets a lag of 8 h (the driving link).
//                                    Q1 finishes 02-03 16:00, F 2027-02-04 16:00 after the lag (CAL5 lag calendar).
//        W3 = UP3 to UP4: half-step finish 2027-02-03 16:00 (UP3's logic, UP4's progress); progress effect -2 working
//        days (-960 min), revision effect +1 working day (+480 min), movement -1 working day (-480 min), the window gains time.
//   Cumulative after W3: 960 + 1440 - 480 = 1920 min (4 working days).
use std::collections::BTreeMap;

pub const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/commands/tests/fixtures/longest-path/actual_dates.xer");

pub struct Task {
    pub code: &'static str,
    pub name: &'static str,
    pub calendar: &'static str,
    pub kind: &'static str,
    pub status: &'static str,
    pub hours: &'static str,
    pub remaining: &'static str,
    pub act_start: &'static str,
    pub act_end: &'static str,
}

fn civil_days(year: i64, month: i64, day: i64) -> i64 {
    // Days from 1970-01-01 (Howard Hinnant's days_from_civil).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// The standard date serial: days since 1899-12-30.
fn serial(date: &str) -> i64 {
    let parts: Vec<i64> = date.split('-').map(|p| p.parse().unwrap()).collect();
    civil_days(parts[0], parts[1], parts[2]) - civil_days(1899, 12, 30)
}

fn calendar_data(weekdays: &[u32], holidays: &[&str]) -> String {
    // numbers the weekdays 1 (Sunday) to 7 (Saturday).
    let days: String = (1..=7)
.map(|d| if weekdays.contains(&d) { format!("(0||{d}()((0||0(s|08:00|f|16:00)())))") } else { format!("(0||{d}()())") })
.collect();
    let exceptions: String = holidays.iter().enumerate().map(|(i, h)| format!("(0||{i}(d|{})())", serial(h))).collect();
    format!("(0||CalendarData()((0||DaysOfWeek()({days}))(0||Exceptions()({exceptions}))))")
}

/// One update as XER text. `lag_q_f` is the lag of Q1 -> F in hours; `holidays` those of the default calendar CAL5.
pub fn xer(data_date: &str, tasks: &[Task], lag_q_f: &str, holidays: &[&str]) -> Vec<u8> {
    let template = std::fs::read_to_string(FIXTURE).unwrap();
    let mut tables: Vec<(String, Vec<String>, Vec<Vec<String>>)> = vec![];
    for line in template.lines() {
        let cells: Vec<String> = line.split('\t').map(str::to_owned).collect();
        match cells[0].as_str() {
            "%T" => tables.push((cells[1].clone(), vec![], vec![])),
            "%F" => tables.last_mut().unwrap().1 = cells[1..].to_vec(),
            "%R" => tables.last_mut().unwrap().2.push(cells[1..].to_vec()),
            _ => {}
        }
    }
    let mut out = String::new();
    out.push_str(template.lines().next().unwrap());
    out.push_str("\r\n");
    for (name, fields, rows) in &tables {
        out.push_str(&format!("%T\t{name}\r\n%F\t{}\r\n", fields.join("\t")));
        let at = |field: &str| fields.iter().position(|f| f == field).unwrap();
        let line = |row: &[String]| format!("%R\t{}\r\n", row.join("\t"));
        match name.as_str() {
            "PROJECT" => {
                let mut row = rows[0].clone();
                row[at("proj_short_name")] = "WAREF".into();
                row[at("last_recalc_date")] = data_date.into();
                row[at("plan_start_date")] = "2027-01-04 08:00".into();
                row[at("plan_end_date")] = String::new();
                row[at("scd_end_date")] = String::new();
                row[at("clndr_id")] = "19351".into();
                out.push_str(&line(&row));
            }
            "CALENDAR" => {
                for (id, calendar_name, weekdays, week, data) in [
                    ("19351", "CAL5", vec![2, 3, 4, 5, 6], "40", calendar_data(&[2, 3, 4, 5, 6], holidays)),
                    ("19352", "CAL7", vec![1, 2, 3, 4, 5, 6, 7], "56", calendar_data(&[1, 2, 3, 4, 5, 6, 7], &[])),
                ] {
                    let _ = weekdays;
                    let mut row = rows[0].clone();
                    row[at("clndr_id")] = id.into();
                    row[at("clndr_name")] = calendar_name.into();
                    row[at("default_flag")] = "N".into();
                    row[at("day_hr_cnt")] = "8".into();
                    row[at("week_hr_cnt")] = week.into();
                    row[at("month_hr_cnt")] = "160".into();
                    row[at("year_hr_cnt")] = "1920".into();
                    row[at("clndr_data")] = data;
                    out.push_str(&line(&row));
                }
            }
            "PROJWBS" => {
                for (i, row) in rows.iter().take(2).enumerate() {
                    let mut row = row.clone();
                    row[at("wbs_short_name")] = if i == 0 { "WAREF".into() } else { "W1".into() };
                    row[at("wbs_name")] = if i == 0 { "Harbour Test Works".into() } else { "Works".into() };
                    out.push_str(&line(&row));
                }
            }
            "TASK" => {
                let template_row = rows.iter().find(|r| r[at("status_code")] == "TK_NotStart").unwrap().clone();
                for (i, t) in tasks.iter().enumerate() {
                    let mut row = template_row.clone();
                    row[at("task_id")] = (68000 + i).to_string();
                    row[at("wbs_id")] = "67001".into();
                    row[at("clndr_id")] = if t.calendar == "CAL5" { "19351".into() } else { "19352".into() };
                    row[at("task_type")] = t.kind.into();
                    row[at("status_code")] = t.status.into();
                    row[at("task_code")] = t.code.into();
                    row[at("task_name")] = t.name.into();
                    row[at("target_drtn_hr_cnt")] = t.hours.into();
                    row[at("remain_drtn_hr_cnt")] = t.remaining.into();
                    row[at("act_start_date")] = t.act_start.into();
                    row[at("act_end_date")] = t.act_end.into();
                    for blank in ["early_start_date", "early_end_date", "late_start_date", "late_end_date", "restart_date", "reend_date", "target_start_date", "target_end_date", "rem_late_start_date", "rem_late_end_date", "cstr_date", "cstr_type", "cstr_date2", "cstr_type2", "expect_end_date"] {
                        row[at(blank)] = String::new();
                    }
                    row[at("driving_path_flag")] = "N".into();
                    row[at("guid")] = format!("wa-ref-{i}");
                    out.push_str(&line(&row));
                }
            }
            "TASKPRED" => {
                let ids: BTreeMap<&str, usize> = tasks.iter().enumerate().map(|(i, t)| (t.code, 68000 + i)).collect();
                for (n, (pred, succ, lag)) in [("P1", "P2", "0"), ("P2", "F", "0"), ("Q1", "F", lag_q_f)].into_iter().enumerate() {
                    let mut row = rows[0].clone();
                    row[at("task_pred_id")] = (72000 + n).to_string();
                    row[at("task_id")] = ids[succ].to_string();
                    row[at("pred_task_id")] = ids[pred].to_string();
                    row[at("pred_type")] = "PR_FS".into();
                    row[at("lag_hr_cnt")] = lag.into();
                    out.push_str(&line(&row));
                }
            }
            _ => {
                for row in rows {
                    out.push_str(&line(row));
                }
            }
        }
    }
    // The end line every whole XER has (a file without it is refused as cut off).
    out.push_str("%E\r\n");
    out.into_bytes()
}

const NOT: Task = Task { code: "", name: "", calendar: "CAL5", kind: "TT_Task", status: "TK_NotStart", hours: "", remaining: "", act_start: "", act_end: "" };

fn task(code: &'static str, name: &'static str, calendar: &'static str, hours: &'static str, status: &'static str, remaining: &'static str, act_start: &'static str, act_end: &'static str) -> Task {
    Task { code, name, calendar, hours, status, remaining, act_start, act_end, ..NOT }
}

fn finish_milestone(status: &'static str) -> Task {
    Task { code: "F", name: "Works complete", calendar: "CAL7", kind: "TT_FinMile", status, hours: "0", remaining: "0", ..NOT }
}

/// The four updates, oldest first: (file name, bytes).
pub fn updates() -> Vec<(&'static str, Vec<u8>)> {
    let start = "2027-01-04 08:00";
    let up1 = xer("2027-01-04 08:00", &[task("P1", "Quay wall", "CAL5", "80", "TK_NotStart", "80", "", ""), task("P2", "Paving", "CAL5", "80", "TK_NotStart", "80", "", ""), task("Q1", "Dredging", "CAL7", "200", "TK_NotStart", "200", "", ""), finish_milestone("TK_NotStart")], "0", &[]);
    let up2 = xer("2027-01-18 08:00", &[task("P1", "Quay wall", "CAL5", "80", "TK_Active", "16", start, ""), task("P2", "Paving", "CAL5", "80", "TK_NotStart", "80", "", ""), task("Q1", "Dredging", "CAL7", "200", "TK_Active", "88", start, ""), finish_milestone("TK_NotStart")], "0", &[]);
    let up3 = xer(
        "2027-02-01 08:00",
        &[task("P1", "Quay wall", "CAL5", "80", "TK_Complete", "0", start, "2027-01-19 16:00"), task("P2", "Paving", "CAL5", "80", "TK_Active", "16", "2027-01-20 08:00", ""), task("Q1", "Dredging", "CAL7", "200", "TK_Active", "48", start, ""), finish_milestone("TK_NotStart")],
        "0",
        &["2027-02-02"],
);
    let up4 = xer(
        "2027-02-02 08:00",
        &[task("P1", "Quay wall", "CAL5", "80", "TK_Complete", "0", start, "2027-01-19 16:00"), task("P2", "Paving", "CAL5", "80", "TK_Active", "4", "2027-01-20 08:00", ""), task("Q1", "Dredging", "CAL7", "200", "TK_Active", "16", start, ""), finish_milestone("TK_NotStart")],
        "8",
        &[],
);
    vec![("WAREF-UP1.xer", up1), ("WAREF-UP2.xer", up2), ("WAREF-UP3.xer", up3), ("WAREF-UP4.xer", up4)]
}

/// Write the four updates into `dir`; returns their paths, oldest first.
pub fn write_updates(dir: &std::path::Path) -> Vec<String> {
    updates()
.into_iter()
.map(|(name, bytes)| {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            path.display().to_string()
        })
.collect()
}
