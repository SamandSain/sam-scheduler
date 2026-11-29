//! Hand-written XER for the 22.12 release rules: a
//! project ID with spaces, a calendar whose Friday is shorter, a completed and
//! an in-progress activity, a Level of Effort, and durations and lags in part
//! hours.
use sam_commands::{Command, Session};
use sam_exchange::{
    TextEncoding, XerDocument,
    project_import::{self, ImportContext},
};

fn context() -> ImportContext {
    ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

/// Sets `field` on every row of `table` whose `key` column equals `value_of_key`
/// (all rows when `value_of_key` is empty).
fn set(x: &mut XerDocument, table: &str, key: &str, value_of_key: &str, field: &str, value: &str) {
    let t = x.tables.iter_mut().find(|t| t.name == table).unwrap();
    let k = t.field(key).unwrap();
    let col = match t.field(field) {
        Ok(i) => i,
        Err(_) => {
            t.fields.push(field.into());
            for row in &mut t.rows {
                row.push(String::new());
            }
            t.fields.len() - 1
        }
    };
    let mut hit = false;
    for row in &mut t.rows {
        if value_of_key.is_empty() || row[k] == value_of_key {
            row[col] = value.into();
            hit = true;
        }
    }
    assert!(hit, "{table}.{key} = {value_of_key:?} not found");
}

fn text(x: XerDocument) -> Vec<u8> {
    let mut out = format!("{}\r\n", x.header.join("\t"));
    for t in x.tables {
        out += &format!("%T\t{}\r\n%F\t{}\r\n", t.name, t.fields.join("\t"));
        for row in t.rows {
            out += &format!("%R\t{}\r\n", row.join("\t"));
        }
    }
    out += "%E\r\n";
    out.into_bytes()
}

/// Monday to Thursday 08:00-16:00, Friday 08:00-12:00 (days: 1 = Sunday).
const SHORT_FRIDAY: &str = "(0||CalendarData()((0||DaysOfWeek()((0||1()())(0||2()((0||0(s|08:00|f|16:00)())))(0||3()((0||0(s|08:00|f|16:00)())))(0||4()((0||0(s|08:00|f|16:00)())))(0||5()((0||0(s|08:00|f|16:00)())))(0||6()((0||0(s|08:00|f|12:00)())))(0||7()())))))";

fn source() -> XerDocument {
    let d = sam_commands::new_document("COMPAT-RULES", "source rules", "2026-11-02 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    s.execute(Command::AddWbs { id: "W1".into(), name: "Side work".into(), parent: "ROOT".into() }).unwrap();
    for (id, hours) in [("A", 16), ("B", 24), ("C", 8), ("D", 8), ("L", 8)] {
        s.execute(Command::UpsertActivity {
            previous_id: None,
            id: id.into(),
            name: format!("Task {id}"),
            wbs: if id == "D" { "W1" } else { "ROOT" }.into(),
            duration_hours: hours,
        })
.unwrap();
    }
    for (p, q) in [("A", "B"), ("B", "C"), ("A", "D"), ("D", "C"), ("A", "L"), ("L", "C")] {
        s.execute(Command::Link { predecessor: p.into(), successor: q.into() }).unwrap();
    }
    let bytes = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").unwrap().bytes;
    let mut x = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    set(&mut x, "PROJECT", "proj_short_name", "COMPAT-RULES", "last_recalc_date", "2026-11-04 08:00");
    set(&mut x, "PROJWBS", "wbs_short_name", "COMPAT-RULES", "wbs_short_name", "RULES");
    set(&mut x, "PROJECT", "proj_short_name", "COMPAT-RULES", "proj_short_name", "RULES");
    set(&mut x, "CALENDAR", "clndr_id", "", "clndr_data", SHORT_FRIDAY);
    set(&mut x, "TASK", "task_code", "A", "status_code", "TK_Complete");
    set(&mut x, "TASK", "task_code", "A", "act_start_date", "2026-11-02 08:00");
    set(&mut x, "TASK", "task_code", "A", "act_end_date", "2026-11-03 16:00");
    set(&mut x, "TASK", "task_code", "A", "remain_drtn_hr_cnt", "0");
    set(&mut x, "TASK", "task_code", "B", "status_code", "TK_Active");
    set(&mut x, "TASK", "task_code", "B", "act_start_date", "2026-11-04 08:00");
    set(&mut x, "TASK", "task_code", "B", "remain_drtn_hr_cnt", "16");
    set(&mut x, "TASK", "task_code", "L", "task_type", "TT_LOE");
    // L spans A's start to C's finish: SS from A and FF to C.
    let t = x.tables.iter().find(|t| t.name == "TASK").unwrap();
    let (code, id) = (t.field("task_code").unwrap(), t.field("task_id").unwrap());
    let key = |c: &str| t.rows.iter().find(|r| r[code] == c).unwrap()[id].clone();
    let (a, l) = (key("A"), key("L"));
    let pred = x.tables.iter_mut().find(|t| t.name == "TASKPRED").unwrap();
    let (task, pt, ty) = (pred.field("task_id").unwrap(), pred.field("pred_task_id").unwrap(), pred.field("pred_type").unwrap());
    for row in &mut pred.rows {
        if row[pt] == a && row[task] == l {
            row[ty] = "PR_SS".into();
        }
        if row[pt] == l {
            row[ty] = "PR_FF".into();
        }
    }
    x
}

fn task_id(x: &XerDocument, code: &str) -> String {
    let t = x.tables.iter().find(|t| t.name == "TASK").unwrap();
    let (c, id) = (t.field("task_code").unwrap(), t.field("task_id").unwrap());
    t.rows.iter().find(|r| r[c] == code).unwrap()[id].clone()
}

/// Imports and schedules `bytes`; one "ID ES|EF|LS|LF|TF|FF" line per activity.
/// SAM_COMPAT_RULES_DUMP=<folder> writes each XER there for the Python prototype.
fn schedule(name: &str, bytes: Vec<u8>) -> (project_import::Preview, Vec<String>) {
    if let Ok(dir) = std::env::var("SAM_COMPAT_RULES_DUMP") {
        let dir = std::path::Path::new(&dir).join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("compat-export.xer"), &bytes).unwrap();
    }
    let preview = project_import::preview(bytes, TextEncoding::Windows1252, context()).unwrap();
    assert!(preview.report.calculation_blockers.is_empty(), "{:?}", preview.report.calculation_blockers);
    let calc = sam_engine::calculate(&preview.document.input, &preview.document.settings).unwrap();
    let mut got = vec![];
    for r in &calc {
        let f = |k: &str| r.values.get(k).cloned().unwrap_or_default();
        got.push(format!(
            "{} {}|{}|{}|{}|{}|{}",
            r.key.activity,
            f("early_start_date"),
            f("early_end_date"),
            f("late_start_date"),
            f("late_end_date"),
            f("total_float_hr_cnt"),
            f("free_float_hr_cnt")
));
    }
    (preview, got)
}

fn isolated_loe() -> XerDocument {
    let mut x = source();
    let id = task_id(&x, "L");
    let pred = x.tables.iter_mut().find(|t| t.name == "TASKPRED").unwrap();
    let task = pred.field("task_id").unwrap();
    let predecessor = pred.field("pred_task_id").unwrap();
    pred.rows.retain(|row| row[task] != id && row[predecessor] != id);
    x
}

#[test]
fn compat_edits_allow_imported_constraint_profiles_with_progress() {
    let mut x = source();
    for (id, kind) in [("B", "CS_MANDFIN"), ("C", "CS_MANDSTART"), ("D", "CS_ALAP")] {
        set(&mut x, "TASK", "task_code", id, "cstr_type", kind);
        if kind != "CS_ALAP" {
            set(&mut x, "TASK", "task_code", id, "cstr_date", "2026-11-09 08:00");
        }
    }
    let preview = project_import::preview(text(x), TextEncoding::Windows1252, context()).unwrap();
    let mut session = Session::new(preview.document).unwrap();
    session.execute(Command::SetRelationshipLag {
        predecessor: "A".into(), successor: "B".into(), lag_hours: 8.into(),
    }).unwrap();
    let wbs = session.document().input.activities.iter().find(|a| a.id == "C").unwrap().wbs.clone();
    session.execute(Command::UpsertActivity {
        previous_id: Some("C".into()), id: "C".into(), name: "Task C".into(),
        wbs, duration_hours: 16,
    }).unwrap();
    assert!(sam_engine::calculate(&session.document().input, &session.document().settings).is_ok());
}

#[test]
fn compat_loe_completed_during_schedule_has_early_dates() {
    let mut x = isolated_loe();
    set(&mut x, "TASK", "task_code", "L", "status_code", "TK_NotStart");
    set(&mut x, "TASK", "task_code", "L", "act_start_date", "");
    set(&mut x, "TASK", "task_code", "L", "act_end_date", "");
    let (_, got) = schedule("loe-newly-completed", text(x));
    assert!(got.iter().any(|r| r.starts_with("L 2026-11-04 08:00|2026-11-04 08:00|")), "{got:?}");
}

#[test]
fn compat_loe_completed_on_input_has_no_early_dates() {
    let mut x = isolated_loe();
    set(&mut x, "TASK", "task_code", "L", "status_code", "TK_Complete");
    set(&mut x, "TASK", "task_code", "L", "act_start_date", "2026-11-04 08:00");
    set(&mut x, "TASK", "task_code", "L", "act_end_date", "2026-11-04 08:00");
    set(&mut x, "TASK", "task_code", "L", "remain_drtn_hr_cnt", "0");
    let (_, got) = schedule("loe-already-completed", text(x));
    assert!(got.iter().any(|r| r.starts_with("L ||")), "{got:?}");
}

#[test]
fn compat_rules_schedule_progress_loe_and_weekday_shifts() {
    let (preview, got) = schedule("T1-compat-rules", text(source()));
    let doc = &preview.document;
    assert_eq!(doc.input.project.id, "RULES");
    assert_eq!(doc.input.calendar.weekday_intervals[&5], [["08:00".to_string(), "12:00".to_string()]]);
    // Data date Wednesday 08:00. A is complete: its dates collapse to the data
    // date and its floats are blank. B has 16 h left (Wed, Thu). C starts on the
    // 4 h Friday and ends Monday 12:00. D has Thursday as float. L (Level of
    // Effort) spans from the data date to C's finish. The Python prototype that
    // matches all 422 activities gives the same values for this file.
    assert_eq!(
        got,
        [
            "A 2026-11-04 08:00|2026-11-04 08:00|2026-11-04 08:00|2026-11-04 08:00||",
            "B 2026-11-04 08:00|2026-11-05 16:00|2026-11-04 08:00|2026-11-05 16:00|0|0",
            "C 2026-11-06 08:00|2026-11-09 12:00|2026-11-06 08:00|2026-11-09 12:00|0|0",
            "D 2026-11-04 08:00|2026-11-04 16:00|2026-11-05 08:00|2026-11-05 16:00|8|8",
            "L 2026-11-04 08:00|2026-11-09 12:00|2026-11-04 08:00|2026-11-09 12:00|0|0",
        ]
);
}

#[test]
fn compat_blank_durations_planned_start_and_wbs_code() {
    let mut x = source();
    // scheduled N07, N09 and N11 with these fields blank.
    set(&mut x, "PROJECT", "proj_short_name", "RULES", "plan_start_date", "");
    set(&mut x, "TASK", "task_code", "B", "target_drtn_hr_cnt", "");
    set(&mut x, "TASK", "task_code", "B", "remain_drtn_hr_cnt", "");
    let w = x.tables.iter().find(|t| t.name == "PROJWBS").unwrap();
    let (code, id) = (w.field("wbs_short_name").unwrap(), w.field("wbs_id").unwrap());
    let wbs_id = w.rows.iter().find(|r| r[code] == "W1").unwrap()[id].clone();
    set(&mut x, "PROJWBS", "wbs_short_name", "W1", "wbs_short_name", "");
    let original = text(x);
    let (preview, got) = schedule("T2-compat-blanks", original.clone());
    let doc = &preview.document;
    assert_eq!(doc.input.project.planned_start, "2026-11-04 08:00");
    let sam_wbs = format!("WBS {wbs_id}");
    assert_eq!(doc.input.activities.iter().find(|a| a.id == "D").unwrap().wbs, sam_wbs);
    assert!(preview.report.notes.iter().any(|n| n.contains(&sam_wbs)));
    // The name export maps each record by its key, so the blank code survives.
    let mut renamed = doc.clone();
    renamed.wbs_names.insert(sam_wbs, "Renamed side work".into());
    let out = sam_exchange::source_names::export(&renamed).unwrap();
    assert_eq!(out.report.edits.len(), 1);
    assert_eq!(out.report.edits[0].code, "");
    // B (in progress, blank durations) takes no time: its early dates are the
    // data date as a start, its late dates the previous finish (as in N11).
    assert_eq!(
        got,
        [
            "A 2026-11-04 08:00|2026-11-04 08:00|2026-11-04 08:00|2026-11-04 08:00||",
            "B 2026-11-04 08:00|2026-11-04 08:00|2026-11-04 16:00|2026-11-04 16:00|8|8",
            "C 2026-11-05 08:00|2026-11-05 16:00|2026-11-05 08:00|2026-11-05 16:00|0|0",
            "D 2026-11-04 08:00|2026-11-04 16:00|2026-11-04 08:00|2026-11-04 16:00|0|0",
            "L 2026-11-04 08:00|2026-11-05 16:00|2026-11-04 08:00|2026-11-05 16:00|0|0",
        ]
);
}

#[test]
fn compat_negative_start_lag_from_started_predecessor_has_passed() {
    let mut x = source();
    // N18: SS -8 from in-progress A1100 counts as 0. Here C is long, so the
    // SS link alone sets B's late start: C's late start, not 8 h after it.
    set(&mut x, "TASK", "task_code", "C", "target_drtn_hr_cnt", "40");
    set(&mut x, "TASK", "task_code", "C", "remain_drtn_hr_cnt", "40");
    let (b, c) = (task_id(&x, "B"), task_id(&x, "C"));
    let pred = x.tables.iter_mut().find(|t| t.name == "TASKPRED").unwrap();
    let (task, pt, ty, lag) = (
        pred.field("task_id").unwrap(),
        pred.field("pred_task_id").unwrap(),
        pred.field("pred_type").unwrap(),
        pred.field("lag_hr_cnt").unwrap(),
);
    let row = pred.rows.iter_mut().find(|r| r[pt] == b && r[task] == c).unwrap();
    row[ty] = "PR_SS".into();
    row[lag] = "-8".into();
    let (_, got) = schedule("T3-compat-negative-lag", text(x));
    // B's late start is C's (Thu 08:00); with the -8 h still counted it would be Fri 08:00.
    // Free float takes the lag as the backward pass does (0, as in Q14), so 8 h.
    assert_eq!(
        got,
        [
            "A 2026-11-04 08:00|2026-11-04 08:00|2026-11-04 08:00|2026-11-04 08:00||",
            "B 2026-11-04 08:00|2026-11-05 16:00|2026-11-05 08:00|2026-11-09 12:00|8|8",
            "C 2026-11-05 08:00|2026-11-12 12:00|2026-11-05 08:00|2026-11-12 12:00|0|0",
            "D 2026-11-04 08:00|2026-11-04 16:00|2026-11-04 08:00|2026-11-04 16:00|0|0",
            "L 2026-11-04 08:00|2026-11-12 12:00|2026-11-04 08:00|2026-11-12 12:00|0|0",
        ]
);
}

#[test]
fn compat_part_hours_import_schedule_store_and_export() {
    // N20 holds a 41.5 h Level of Effort. Sam stores minutes and writes hours
    // as expected. Sam's own export of an unprogressed standard-rules file, so the
    // XER writer's profile accepts it, with D 12.5 h and D->C lagged 1.25 h.
    let d = sam_commands::new_document("PART", "Part hours", "2026-11-02 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    for (id, hours) in [("B", 24), ("C", 8), ("D", 8)] {
        s.execute(Command::UpsertActivity {
            previous_id: None,
            id: id.into(),
            name: format!("Task {id}"),
            wbs: "ROOT".into(),
            duration_hours: hours,
        })
.unwrap();
    }
    for (p, q) in [("B", "C"), ("D", "C")] {
        s.execute(Command::Link { predecessor: p.into(), successor: q.into() }).unwrap();
    }
    let bytes = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").unwrap().bytes;
    let mut x = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    set(&mut x, "TASK", "task_code", "D", "target_drtn_hr_cnt", "12.5");
    set(&mut x, "TASK", "task_code", "D", "remain_drtn_hr_cnt", "12.5");
    let (dk, ck) = (task_id(&x, "D"), task_id(&x, "C"));
    let pred = x.tables.iter_mut().find(|t| t.name == "TASKPRED").unwrap();
    let (task, pt, lag) = (pred.field("task_id").unwrap(), pred.field("pred_task_id").unwrap(), pred.field("lag_hr_cnt").unwrap());
    pred.rows.iter_mut().find(|r| r[pt] == dk && r[task] == ck).unwrap()[lag] = "1.25".into();
    let (preview, got) = schedule("T4-compat-part-hours", text(x));
    let doc = &preview.document;
    let act = |doc: &sam_domain::workspace::ProjectDocument, id: &str| doc.input.activities.iter().find(|a| a.id == id).unwrap().clone();
    assert_eq!(act(doc, "D").duration_hours, sam_domain::schedule::Hours::from_minutes(750));
    assert_eq!(doc.input.relationships.iter().find(|r| r.predecessor == "D").unwrap().lag_hours.minutes(), 75);
    // D: Monday 8 h, then 4.5 h on Tuesday (lunch 12:00-13:00). Its late
    // finish is C's late start less 1.25 h. The Python prototype gives the same.
    assert_eq!(
        got,
        [
            "B 2026-11-02 08:00|2026-11-04 17:00|2026-11-02 08:00|2026-11-04 17:00|0|0",
            "C 2026-11-05 08:00|2026-11-05 17:00|2026-11-05 08:00|2026-11-05 17:00|0|0",
            "D 2026-11-02 08:00|2026-11-03 13:30|2026-11-03 10:15|2026-11-04 15:45|10.25|10.25",
        ]
);
    // The workspace and the Sam project file keep the minutes. The export
    // (names + Activity IDs) edits the original text, so 12.5 and 1.25 stay.
    let tmp = std::env::temp_dir().join(format!("compat-part-hours-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let mut db = sam_storage::Workspace::create(&tmp.join("ws.db")).unwrap();
    let mut session = Session::new(doc.clone()).unwrap();
    session.save(&mut db).unwrap();
    let mut opened = Session::open(&db, &doc.input.project.id).unwrap();
    // Setup: this persisted session renames activities directly; the generic route now requires the reviewed activity route.
    opened.allow_direct_family_editing();
    let json = |d: &sam_domain::workspace::ProjectDocument| serde_json::to_value(d).unwrap();
    assert_eq!(json(opened.document()), json(doc));
    opened.export_project(&tmp.join("part.sam.json")).unwrap();
    let file = std::fs::read_to_string(tmp.join("part.sam.json")).unwrap();
    assert!(file.contains("\"duration_hours\":12.5") && file.contains("\"lag_hours\":1.25"));
    assert_eq!(json(&sam_commands::import_project(&tmp.join("part.sam.json")).unwrap()), json(doc));
    // Rename B (whole hours) and write the names + Activity IDs export.
    opened
.execute(Command::UpsertActivity {
            previous_id: Some("B".into()),
            id: "B2".into(),
            name: "Task B".into(),
            wbs: act(doc, "B").wbs,
            duration_hours: 24,
        })
.unwrap();
    let out = sam_exchange::source_codes::export(opened.document()).unwrap().bytes;
    let again = project_import::preview(out, TextEncoding::Windows1252, context()).unwrap();
    assert!(again.document.input.activities.iter().any(|a| a.id == "B2"));
    assert_eq!(act(&again.document, "D").duration_hours.to_string(), "12.5");
    assert_eq!(again.document.input.relationships.iter().find(|r| r.predecessor == "D").unwrap().lag_hours.to_string(), "1.25");
    // Since a3ef4ffd the duration editors carry exact minutes, so entering 12 h on D (12.5 h) no
    // longer refuses: it re-times D to exactly 12 h, and the 1.25 h lag is left as it was.
    opened.execute(Command::UpsertActivity {
        previous_id: Some("D".into()),
        id: "D".into(),
        name: "Task D".into(),
        wbs: act(doc, "D").wbs,
        duration_hours: 12,
    }).unwrap();
    assert_eq!(act(opened.document(), "D").duration_hours, sam_domain::schedule::Hours::from_whole(12));
    assert_eq!(opened.document().input.relationships.iter().find(|r| r.predecessor == "D").unwrap().lag_hours.minutes(), 75);
    drop(db);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn compat_wbs_summary_spans_its_wbs_and_uses_finish_float() {
    // N20 A1240: a WBS Summary takes the earliest starts and latest finishes of
    // its WBS node's activities. Its total float is finish float although the
    // project uses start float, and its free float runs to the project finish.
    let d = sam_commands::new_document("SUM", "Summary", "2026-11-02 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    s.execute(Command::AddWbs { id: "W1".into(), name: "Summarised".into(), parent: "ROOT".into() }).unwrap();
    for (id, wbs, hours) in [("B", "ROOT", 16), ("C", "ROOT", 8), ("D", "W1", 8), ("E", "W1", 8), ("S", "W1", 8)] {
        s.execute(Command::UpsertActivity {
            previous_id: None,
            id: id.into(),
            name: format!("Task {id}"),
            wbs: wbs.into(),
            duration_hours: hours,
        })
.unwrap();
    }
    for (p, q) in [("B", "D"), ("D", "C"), ("E", "C")] {
        s.execute(Command::Link { predecessor: p.into(), successor: q.into() }).unwrap();
    }
    let bytes = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").unwrap().bytes;
    let mut x = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    set(&mut x, "TASK", "task_code", "S", "task_type", "TT_WBS");
    set(&mut x, "SCHEDOPTIONS", "sched_float_type", "", "sched_float_type", "FT_Start");
    let summary_xer = text(x);
    let (preview, got) = schedule("T5-compat-wbs-summary", summary_xer.clone());
    // S spans E (Monday) and D (Wednesday); start float would be 16, not 0.
    assert_eq!(
        got,
        [
            "B 2026-11-02 08:00|2026-11-03 17:00|2026-11-02 08:00|2026-11-03 17:00|0|0",
            "C 2026-11-05 08:00|2026-11-05 17:00|2026-11-05 08:00|2026-11-05 17:00|0|0",
            "D 2026-11-04 08:00|2026-11-04 17:00|2026-11-04 08:00|2026-11-04 17:00|0|0",
            "E 2026-11-02 08:00|2026-11-02 17:00|2026-11-04 08:00|2026-11-04 17:00|16|16",
            "S 2026-11-02 08:00|2026-11-04 17:00|2026-11-04 08:00|2026-11-04 17:00|0|8",
        ]
);
    let doc = &preview.document;
    let rows = |input: &sam_domain::schedule::ProjectSnapshot| -> Vec<String> {
        let calc = sam_engine::calculate(input, &doc.settings).unwrap();
        calc.iter()
.map(|r| {
                let f = |k: &str| r.values.get(k).cloned().unwrap_or_default();
                format!(
                    "{} {}|{}|{}|{}|{}|{}",
                    r.key.activity,
                    f("early_start_date"),
                    f("early_end_date"),
                    f("late_start_date"),
                    f("late_end_date"),
                    f("total_float_hr_cnt"),
                    f("free_float_hr_cnt")
)
            })
.collect()
    };
    let link = |input: &mut sam_domain::schedule::ProjectSnapshot, p: &str, q: &str| {
        let mut l = input.relationships[0].clone();
        (l.predecessor, l.successor) = (p.into(), q.into());
        input.relationships.push(l);
    };
    // q2: S -> C changes nothing, and S's free float still runs to the
    // project finish, not to C.
    let mut linked = doc.input.clone();
    link(&mut linked, "S", "C");
    assert_eq!(rows(&linked), got);
    // q3: S also spans D in W1.1 under W1.
    let mut lower = doc.input.clone();
    let w1 = lower.activities.iter().find(|a| a.id == "S").unwrap().wbs.clone();
    lower.wbs.push(sam_domain::schedule::Wbs { id: "W1.1".into(), parent: Some(w1) });
    lower.activities.iter_mut().find(|a| a.id == "D").unwrap().wbs = "W1.1".into();
    assert_eq!(rows(&lower), got);
    // q5: over nothing, S sits at the data date.
    let mut empty = doc.input.clone();
    let root = empty.activities.iter().find(|a| a.id == "B").unwrap().wbs.clone();
    for a in empty.activities.iter_mut().filter(|a| a.id == "D" || a.id == "E") {
        a.wbs = root.clone();
    }
    let mut want = got.clone();
    want[4] = "S 2026-11-02 08:00|2026-11-02 08:00|2026-11-02 08:00|2026-11-02 08:00|0|32".into();
    assert_eq!(rows(&empty), want);
    // q10, q11: links that would bind are ignored too, out of S and into it.
    for (p, q) in [("S", "B"), ("B", "S")] {
        let mut binding = doc.input.clone();
        link(&mut binding, p, q);
        assert_eq!(rows(&binding), got, "{p} -> {q}");
    }
    // q12: over completed activities only, S has no dates or floats.
    let mut done = doc.input.clone();
    for a in done.activities.iter_mut().filter(|a| a.id == "D" || a.id == "E") {
        a.status = "completed".into();
        a.actual_start = Some("2026-10-26 08:00".into());
        a.actual_finish = Some("2026-10-26 17:00".into());
        a.remaining_duration_hours = Some(sam_domain::schedule::Hours::from_whole(0));
    }
    assert!(rows(&done).contains(&"S |||||".to_string()), "{:?}", rows(&done));
    // assigned to a WBS Summary) is kept, noted at import and ignored by Schedule; refused before.
    let mut constrained = XerDocument::parse(summary_xer, TextEncoding::Windows1252).unwrap();
    set(&mut constrained, "TASK", "task_code", "S", "cstr_type", "CS_MANDSTART");
    set(&mut constrained, "TASK", "task_code", "S", "cstr_date", "2026-11-10 08:00");
    set(&mut constrained, "TASK", "task_code", "S", "cstr_type2", "CS_MEOB");
    set(&mut constrained, "TASK", "task_code", "S", "cstr_date2", "2026-11-12 17:00");
    let (noted, constrained_rows) = schedule("T5-compat-wbs-summary-constraint", text(constrained));
    assert_eq!(constrained_rows, got);
    let s = noted.document.input.activities.iter().find(|a| a.id == "S").unwrap();
    assert_eq!(s.constraints.len(), 2, "the file's constraints are kept on the activity");
    assert!(
        noted.report.notes.iter().any(|n| n.contains("Activity S: a WBS Summary with a constraint")),
        "{:?}",
        noted.report.notes
);
}

#[test]
fn compat_progress_override_start_milestone_constraint_and_external_dates() {
    // Holdout 2: under Progress Override an in-progress activity keeps its FF
    // and SF links but not FS or SS (Q02, Q10); a start milestone ignores a
    // finish constraint (Q11); external dates bind as start and finish bounds
    // (Q16).
    let d = sam_commands::new_document("PO", "Progress Override", "2026-11-02 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    for (id, hours) in [("B", 16), ("C", 8), ("D", 8), ("E", 8), ("G", 8), ("M", 8)] {
        s.execute(Command::UpsertActivity {
            previous_id: None,
            id: id.into(),
            name: format!("Task {id}"),
            wbs: "ROOT".into(),
            duration_hours: hours,
        })
.unwrap();
    }
    for (p, q) in [("B", "D"), ("D", "C"), ("E", "C"), ("E", "D")] {
        s.execute(Command::Link { predecessor: p.into(), successor: q.into() }).unwrap();
    }
    let bytes = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").unwrap().bytes;
    let mut x = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    set(&mut x, "SCHEDOPTIONS", "sched_progress_override", "", "sched_progress_override", "Y");
    set(&mut x, "SCHEDOPTIONS", "sched_retained_logic", "", "sched_retained_logic", "N");
    set(&mut x, "PROJECT", "proj_short_name", "PO", "last_recalc_date", "2026-11-04 08:00");
    for (code, left) in [("B", "16"), ("D", "8")] {
        set(&mut x, "TASK", "task_code", code, "status_code", "TK_Active");
        set(&mut x, "TASK", "task_code", code, "act_start_date", "2026-11-02 08:00");
        set(&mut x, "TASK", "task_code", code, "remain_drtn_hr_cnt", left);
    }
    set(&mut x, "TASK", "task_code", "M", "task_type", "TT_Mile");
    set(&mut x, "TASK", "task_code", "M", "target_drtn_hr_cnt", "0");
    set(&mut x, "TASK", "task_code", "M", "remain_drtn_hr_cnt", "0");
    set(&mut x, "TASK", "task_code", "M", "cstr_type", "CS_MEOB");
    set(&mut x, "TASK", "task_code", "M", "cstr_date", "2026-11-02 12:00");
    set(&mut x, "TASK", "task_code", "G", "external_early_start_date", "2026-11-05 08:00");
    set(&mut x, "TASK", "task_code", "G", "external_late_end_date", "2026-11-05 17:00");
    let (e, dk) = (task_id(&x, "E"), task_id(&x, "D"));
    let pred = x.tables.iter_mut().find(|t| t.name == "TASKPRED").unwrap();
    let (task, pt, ty, lag) = (
        pred.field("task_id").unwrap(),
        pred.field("pred_task_id").unwrap(),
        pred.field("pred_type").unwrap(),
        pred.field("lag_hr_cnt").unwrap(),
);
    let row = pred.rows.iter_mut().find(|r| r[pt] == e && r[task] == dk).unwrap();
    row[ty] = "PR_FF".into();
    row[lag] = "8".into();
    let (_, got) = schedule("T6-compat-progress-override", text(x));
    // D (in progress) ignores FS from B, which ends Thursday, but FF 8 from E
    // moves its finish to Thursday 17:00. B's FS to D binds neither pass, so B
    // measures to the project finish. M keeps the late dates its (absent)
    // successors give it, not Monday 12:00. G sits on its external dates.
    assert_eq!(
        got,
        [
            "B 2026-11-04 08:00|2026-11-05 17:00|2026-11-05 08:00|2026-11-06 17:00|8|8",
            "C 2026-11-06 08:00|2026-11-06 17:00|2026-11-06 08:00|2026-11-06 17:00|0|0",
            "D 2026-11-05 08:00|2026-11-05 17:00|2026-11-05 08:00|2026-11-05 17:00|0|0",
            "E 2026-11-04 08:00|2026-11-04 17:00|2026-11-04 08:00|2026-11-04 17:00|0|0",
            "G 2026-11-05 08:00|2026-11-05 17:00|2026-11-05 08:00|2026-11-05 17:00|0|8",
            "M 2026-11-04 08:00|2026-11-04 08:00|2026-11-06 17:00|2026-11-06 17:00|24|24",
        ]
);
}

#[test]
fn compat_data_date_floors_mandatory_start_and_completed_successor() {
    // Holdout 3. R04: a Mandatory Start before the data date starts at the
    // data date, and its late dates keep the mandatory date. R12: with the
    // data date at midnight, a completed successor of SS from an in-progress
    // activity sits at the data date itself, not at 08:00.
    let d = sam_commands::new_document("DD", "Data date", "2026-11-02 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    for (id, hours) in [("A", 16), ("B", 8), ("M", 8)] {
        s.execute(Command::UpsertActivity {
            previous_id: None,
            id: id.into(),
            name: format!("Task {id}"),
            wbs: "ROOT".into(),
            duration_hours: hours,
        })
.unwrap();
    }
    s.execute(Command::Link { predecessor: "A".into(), successor: "B".into() }).unwrap();
    let bytes = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").unwrap().bytes;
    let mut x = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    set(&mut x, "PROJECT", "proj_short_name", "DD", "last_recalc_date", "2026-11-04 00:00");
    set(&mut x, "SCHEDOPTIONS", "sched_float_type", "", "sched_float_type", "FT_Min");
    set(&mut x, "SCHEDOPTIONS", "sched_lag_early_start_flag", "", "sched_lag_early_start_flag", "N");
    set(&mut x, "TASK", "task_code", "A", "status_code", "TK_Active");
    set(&mut x, "TASK", "task_code", "A", "act_start_date", "2026-11-02 08:00");
    set(&mut x, "TASK", "task_code", "A", "remain_drtn_hr_cnt", "8");
    set(&mut x, "TASK", "task_code", "B", "status_code", "TK_Complete");
    set(&mut x, "TASK", "task_code", "B", "act_start_date", "2026-11-02 08:00");
    set(&mut x, "TASK", "task_code", "B", "act_end_date", "2026-11-02 17:00");
    set(&mut x, "TASK", "task_code", "B", "remain_drtn_hr_cnt", "0");
    set(&mut x, "TASK", "task_code", "M", "cstr_type", "CS_MANDSTART");
    set(&mut x, "TASK", "task_code", "M", "cstr_date", "2026-11-02 08:00");
    let pred = x.tables.iter_mut().find(|t| t.name == "TASKPRED").unwrap();
    let ty = pred.field("pred_type").unwrap();
    pred.rows[0][ty] = "PR_SS".into();
    let (_, got) = schedule("T7-compat-data-date", text(x));
    // A restarts Wednesday 08:00. B (complete) sits at Wednesday 00:00. M
    // starts Wednesday, not Monday, with -16 h of float.
    assert_eq!(
        got,
        [
            "A 2026-11-04 08:00|2026-11-04 17:00|2026-11-04 08:00|2026-11-04 17:00|0|0",
            "B 2026-11-04 00:00|2026-11-04 00:00|2026-11-04 17:00|2026-11-04 17:00||",
            "M 2026-11-04 08:00|2026-11-04 17:00|2026-11-02 08:00|2026-11-02 17:00|-16|0",
        ]
);
}

#[test]
fn compat_expected_finish_and_level_of_effort_progress() {
    // Raw files. With expected finish dates in use, a
    // task's remaining duration runs from its early start to its expected
    // finish (R08, Q03, R12, N18, P01). A Level of Effort is started by its
    // predecessor's actual start over SS (P15 A1230, q1 L) and, with no
    // successor, finished at the data date (P10 LOE1, P06 A1120).
    let d = sam_commands::new_document("EF", "Expected finish", "2026-11-02 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    for (id, hours) in [("A", 16), ("B", 24), ("K", 8)] {
        s.execute(Command::UpsertActivity {
            previous_id: None,
            id: id.into(),
            name: format!("Task {id}"),
            wbs: "ROOT".into(),
            duration_hours: hours,
        })
.unwrap();
    }
    for (p, q) in [("A", "B"), ("A", "K")] {
        s.execute(Command::Link { predecessor: p.into(), successor: q.into() }).unwrap();
    }
    let bytes = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").unwrap().bytes;
    let mut x = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    set(&mut x, "PROJECT", "proj_short_name", "EF", "last_recalc_date", "2026-11-04 08:00");
    set(&mut x, "TASK", "task_code", "A", "status_code", "TK_Complete");
    set(&mut x, "TASK", "task_code", "A", "act_start_date", "2026-11-02 08:00");
    set(&mut x, "TASK", "task_code", "A", "act_end_date", "2026-11-03 16:00");
    set(&mut x, "TASK", "task_code", "A", "remain_drtn_hr_cnt", "0");
    set(&mut x, "TASK", "task_code", "B", "status_code", "TK_Active");
    set(&mut x, "TASK", "task_code", "B", "act_start_date", "2026-11-04 08:00");
    set(&mut x, "TASK", "task_code", "B", "remain_drtn_hr_cnt", "24");
    set(&mut x, "TASK", "task_code", "B", "expect_end_date", "2026-11-05 17:00");
    set(&mut x, "TASK", "task_code", "K", "task_type", "TT_LOE");
    let k = task_id(&x, "K");
    let pred = x.tables.iter_mut().find(|t| t.name == "TASKPRED").unwrap();
    let (task, ty) = (pred.field("task_id").unwrap(), pred.field("pred_type").unwrap());
    for row in &mut pred.rows {
        if row[task] == k {
            row[ty] = "PR_SS".into();
        }
    }
    let (preview, got) = schedule("T8-compat-expected-finish", text(x));
    // B finishes at its expected finish, 16 h of the 24 left; K is complete at
    // the data date with no late dates or float.
    assert_eq!(got[1], "B 2026-11-04 08:00|2026-11-05 17:00|2026-11-04 08:00|2026-11-05 17:00|0|0");
    assert_eq!(got[2], "K 2026-11-04 08:00|2026-11-04 08:00||||");
    let calc = sam_engine::calculate(&preview.document.input, &preview.document.settings).unwrap();
    assert_eq!(calc[1].values["remain_drtn_hr_cnt"], "16");
}

/// DATADATE (SCHEDULE-001, SCH-23 and SCH-24): the Data Date rules read off the 22.12 release's own runs.
#[test]
fn data_date_rules_follow_the_retained_compat_runs() {
    use sam_engine::compat::data_date::{ForecastApplied, apply_forecast_start, group_dates, group_log_line};
    // SCH-23 (FCS1): scheduled with the forecast, the Data Date is the Forecast Start and the forecast clears.
    assert_eq!(
        apply_forecast_start("2025-01-01 08:00", Some("2025-02-04 08:00")).unwrap(),
        ForecastApplied { data_date: "2025-02-04 08:00".into(), forecast_start: None },
);
    // SCH-24 (DDOA/DDOB own dates, DDCA/DDCB common date 13 January).
    let own = group_dates(["2025-01-01 08:00", "2025-01-08 08:00"]).unwrap();
    assert!(own.differing && own.earliest == "2025-01-01 08:00" && own.projects == 2);
    assert!(group_log_line(&own, false).contains("each project kept its own Data Date"));
    let common = group_dates(["2025-01-13 08:00", "2025-01-13 08:00"]).unwrap();
    assert!(!common.differing);
    assert!(group_log_line(&common, true).contains("one common Data Date applied to every project"));
}

/// Three independent tasks A, B, M exported as an XER for the importfix tests.
fn importfix_source() -> XerDocument {
    let d = sam_commands::new_document("IMPFIX", "Import fixes", "2026-11-02 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    for (id, hours) in [("A", 16), ("B", 8), ("M", 8)] {
        s.execute(Command::UpsertActivity {
            previous_id: None,
            id: id.into(),
            name: format!("Task {id}"),
            wbs: "ROOT".into(),
            duration_hours: hours,
        })
.unwrap();
    }
    s.execute(Command::Link { predecessor: "A".into(), successor: "B".into() }).unwrap();
    let bytes = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").unwrap().bytes;
    XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap()
}

#[test]
fn importfix_duration_type_fixed_drtn2_reads_as_fixed_duration_and_units() {
    // a reference case / a reference case: The 25.12 release imports DT_FixedDrtn2 and writes every such activity back as DT_FixedDUR2.
    let mut x = importfix_source();
    set(&mut x, "TASK", "task_code", "A", "duration_type", "DT_FixedDrtn2");
    let (preview, got) = schedule("importfix-fixed-drtn2", text(x));
    assert_eq!(got.len(), 3);
    let a = preview.document.input.activities.iter().find(|a| a.id == "A").unwrap();
    assert_eq!(a.duration_type, "fixed_duration_and_units");
}

#[test]
fn importfix_float_type_total_reads_as_finish_float() {
    // a reference case, a reference case, a reference case, a reference case: The 25.12 release writes FT_Total; its total floats are finish floats.
    let mut x = importfix_source();
    set(&mut x, "SCHEDOPTIONS", "sched_float_type", "", "sched_float_type", "FT_Total");
    let (preview, _) = schedule("importfix-ft-total", text(x));
    assert_eq!(preview.document.settings.total_float_method, "finish_float");
}

#[test]
fn importfix_mandatory_start_twice_takes_early_from_secondary_and_late_from_primary() {
    // a reference case (the 25.12 release): primary 2026-11-04 08:00, secondary 2026-11-06 08:00, both Mandatory Start; the
    // early start is the secondary's date, the late start the primary's, and the float is negative.
    let mut x = importfix_source();
    set(&mut x, "TASK", "task_code", "M", "cstr_type", "CS_MANDSTART");
    set(&mut x, "TASK", "task_code", "M", "cstr_date", "2026-11-04 08:00");
    set(&mut x, "TASK", "task_code", "M", "cstr_type2", "CS_MANDSTART");
    set(&mut x, "TASK", "task_code", "M", "cstr_date2", "2026-11-06 08:00");
    let (_, got) = schedule("importfix-mand-start-twice", text(x));
    let m = got.iter().find(|r| r.starts_with("M ")).unwrap();
    assert!(m.starts_with("M 2026-11-06 08:00|"), "{m}");
    assert!(m.contains("|2026-11-04 08:00|"), "{m}");
}

#[test]
fn importfix_calendar_exceptions_all_numbered_zero_are_read() {
    // a reference case XVAL-CA_ON: The 25.12 release writes every exception numbered 0.
    let mut x = importfix_source();
    let day = |n: &str| format!("(0||{n}()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))");
    let week: String = std::iter::once("(0||1()())".to_string()).chain(["2", "3", "4", "5", "6"].iter().map(|n| day(n))).chain(std::iter::once("(0||7()())".to_string())).collect();
    let data = format!("(0||CalendarData()((0||DaysOfWeek()({week}))(0||Exceptions()((0||0(d|46023)())(0||0(d|46069)())(0||0(d|46115)())))))");
    let t = x.tables.iter_mut().find(|t| t.name == "CALENDAR").unwrap();
    let col = t.field("clndr_data").unwrap();
    for row in &mut t.rows {
        row[col] = data.clone();
    }
    let (_, got) = schedule("importfix-calendar-zero", text(x));
    assert_eq!(got.len(), 3);
}

#[test]
fn importfix_xerformat_shapes_compat_schedules_import_without_a_schedule_blocker() {
    // xf-unknown-codes, xf-milestone-duration-and-complete-without-finish, xf-unreadable-calendar, xf-no-project-dates
    // (the 25.12 release behaviour,): each is imported and scheduled by the standard behaviour, so none blocks Schedule.
    let mut x = importfix_source();
    set(&mut x, "TASK", "task_code", "A", "duration_type", "DT_FixedDUR");
    set(&mut x, "TASK", "task_code", "B", "cstr_type", "CS_MSO");
    set(&mut x, "TASK", "task_code", "B", "cstr_date", "");
    set(&mut x, "TASK", "task_code", "M", "status_code", "TK_Complete");
    set(&mut x, "TASK", "task_code", "M", "act_start_date", "2026-11-02 08:00");
    set(&mut x, "TASK", "task_code", "M", "act_end_date", "");
    let (preview, got) = schedule("importfix-xf-codes", text(x));
    assert_eq!(got.len(), 3);
    assert!(preview.document.input.activities.iter().find(|a| a.id == "A").unwrap().duration_type == "fixed_duration_and_units");
    assert!(preview.document.input.activities.iter().find(|a| a.id == "B").unwrap().constraints.is_empty());

    let mut y = importfix_source();
    set(&mut y, "CALENDAR", "clndr_id", "", "clndr_data", "(0||CalendarData()(0||DaysOfWeek()(0||1()())");
    let (_, got) = schedule("importfix-xf-calendar", text(y));
    assert_eq!(got.len(), 3);

    let mut z = importfix_source();
    set(&mut z, "PROJECT", "proj_short_name", "", "plan_start_date", "");
    set(&mut z, "PROJECT", "proj_short_name", "", "last_recalc_date", "");
    // The 25.12 release leaves every date of such a project blank with zero float (xf-no-project-dates).
    let (_, got) = schedule("importfix-xf-no-dates", text(z));
    assert_eq!(got.len(), 3);
    assert!(got.iter().all(|r| r.ends_with(" ||||0|0")), "{got:?}");
}
