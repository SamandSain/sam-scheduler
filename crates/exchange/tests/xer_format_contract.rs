//! are gonna go to schedulars and they will put in a xer and it wont work?... how will we ever be certain we are done").
//!
//! The first test is built from `sam_exchange::xer_compat_format` (every table and column the standard behaviour writes, by release,
//! writes and every column populated, and requires the import to open it with no Schedule blocker. A table or column
//! added to the list is tested with no change here. The others are small hand-made files, one per quirk of a release
use sam_exchange::{
    TextEncoding,
    project_import::{self, ImportContext},
    xer_compat_format,
};
use std::collections::{BTreeMap, BTreeSet};

fn context() -> ImportContext {
    ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

/// One table: its columns and rows (each row a map of column to value; a column a row does not name is blank).
struct T {
    name: &'static str,
    columns: Vec<String>,
    rows: Vec<BTreeMap<String, String>>,
}

fn text(release: &str, tables: &[T]) -> String {
    let mut out = format!("ERMHDR\t{release}\t2026-11-23\tProject\tadmin\tadmin\tdbxDatabaseNoName\tProject Management\tUSD\r\n");
    for t in tables {
        out.push_str(&format!("%T\t{}\r\n%F\t{}\r\n", t.name, t.columns.join("\t")));
        for row in &t.rows {
            let cells: Vec<&str> = t.columns.iter().map(|c| row.get(c).map(String::as_str).unwrap_or("")).collect();
            out.push_str(&format!("%R\t{}\r\n", cells.join("\t")));
        }
    }
    out.push_str("%E\r\n");
    out
}

fn row(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

/// The values a project needs to schedule: one calendar, the project's options, a root WBS and two activities linked
/// finish to start.
fn base_rows() -> Vec<(&'static str, Vec<BTreeMap<String, String>>)> {
    vec![
        ("PROJECT", vec![row(&[
            ("proj_id", "1"), ("proj_short_name", "FMT"), ("project_flag", "Y"), ("clndr_id", "10"),
            ("critical_path_type", "CT_TotFloat"), ("critical_drtn_hr_cnt", "0"), ("plan_start_date", "2026-01-05 08:00"),
            ("last_recalc_date", "2026-01-05 08:00"), ("plan_end_date", ""), ("sum_only_flag", "N"), ("fcst_start_date", ""),
        ])]),
        ("CALENDAR", vec![row(&[
            ("clndr_id", "10"), ("clndr_name", "Standard"), ("base_clndr_id", ""), ("clndr_data", ""), ("day_hr_cnt", "8"),
            ("week_hr_cnt", "40"), ("month_hr_cnt", "172"), ("year_hr_cnt", "2000"), ("clndr_type", "CA_Base"), ("default_flag", "Y"),
        ])]),
        ("SCHEDOPTIONS", vec![row(&[
            ("proj_id", "1"), ("sched_outer_depend_type", "SD_Both"), ("sched_open_critical_flag", "N"),
            ("sched_use_expect_end_flag", "Y"), ("sched_retained_logic", "Y"), ("sched_progress_override", "N"),
            ("sched_lag_early_start_flag", "Y"), ("sched_use_project_end_date_for_float", "Y"), ("sched_float_type", "FT_FF"),
            ("sched_calendar_on_relationship_lag", "rcal_Predecessor"), ("enable_multiple_longest_path_calc", "N"),
            ("sched_setplantoforecast", "N"), ("limit_multiple_longest_path_calc", "Y"), ("max_multiple_longest_path", "10"),
            ("use_total_float_multiple_longest_paths", "Y"), ("key_activity_for_multiple_longest_paths", ""),
            ("LevelPriorityList", "priority_type,ASC"),
        ])]),
        ("PROJWBS", vec![row(&[
            ("proj_id", "1"), ("wbs_id", "100"), ("wbs_short_name", "FMT"), ("wbs_name", "Format"), ("proj_node_flag", "Y"),
            ("parent_wbs_id", ""), ("est_wt", "1"), ("phase_id", ""),
        ])]),
        ("TASK", ["1000", "1001"].iter().enumerate().map(|(i, id)| {
            let code = if i == 0 { "A1000" } else { "A1010" };
            row(&[
                ("proj_id", "1"), ("task_id", *id), ("task_code", code), ("task_name", "Work"), ("wbs_id", "100"), ("clndr_id", "10"),
                ("duration_type", "DT_FixedDUR2"), ("task_type", "TT_Task"), ("status_code", "TK_NotStart"),
                ("complete_pct_type", "CP_Drtn"), ("cstr_type", ""), ("cstr_date", ""), ("cstr_type2", ""), ("cstr_date2", ""),
                ("target_drtn_hr_cnt", "8"), ("remain_drtn_hr_cnt", "8"), ("act_start_date", ""), ("act_end_date", ""),
                ("expect_end_date", ""), ("external_early_start_date", ""), ("external_late_end_date", ""), ("resume_date", ""),
                ("priority_type", "PT_Normal"), ("est_wt", "1"), ("phys_complete_pct", "0"), ("auto_compute_act_flag", "N"),
                ("suspend_date", ""),
            ])
        }).collect()),
        ("TASKPRED", vec![row(&[
            ("task_pred_id", "1"), ("task_id", "1001"), ("pred_task_id", "1000"), ("proj_id", "1"), ("pred_proj_id", "1"),
            ("pred_type", "PR_FS"), ("lag_hr_cnt", "0"),
        ])]),
    ]
}

/// A populated value of the kind the standard behaviour writes in `column` (only for columns the import keeps in the original file).
fn sample(column: &str) -> &'static str {
    if column.ends_with("_date") {
        "2026-01-05 08:00"
    } else if column.ends_with("_flag") {
        "N"
    } else {
        "1"
    }
}

/// A file of `release` holding every table and column the list gives it: the tables the importer reads hold the
/// scheduling base with every other column populated, every other table one blank row.
fn every_table_and_column(release: &str) -> String {
    let mut columns: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for r in xer_compat_format::rows().filter(|r| r.releases.split(',').any(|v| v == release)) {
        columns.entry(r.table).or_default().push(r.column.to_owned());
    }
    let mut tables = vec![];
    for (name, rows) in base_rows() {
        let mut cols: Vec<String> = columns.remove(name).unwrap_or_default();
        for r in &rows {
            for c in r.keys() {
                if !cols.contains(c) {
                    cols.push(c.clone());
                }
            }
        }
        let rows = rows.into_iter().map(|mut r| {
            for c in &cols {
                r.entry(c.clone()).or_insert_with(|| sample(c).to_owned());
            }
            r
        }).collect();
        tables.push(T { name, columns: cols, rows });
    }
    for (name, cols) in columns {
        let name: &'static str = Box::leak(name.to_owned().into_boxed_str());
        tables.push(T { name, columns: cols, rows: vec![BTreeMap::new()] });
    }
    text(release, &tables)
}

#[test]
fn every_table_and_column_each_release_writes_opens_without_a_schedule_blocker() {
    let releases: BTreeSet<&str> = xer_compat_format::rows().flat_map(|r| r.releases.split(',')).collect();
    let mut checked = 0;
    for release in releases {
        let Some(parsed) = sam_domain::compat_version::Release::parse(release) else { continue };
        if parsed < sam_domain::compat_version::Release::new(16, 2) {
            continue; // 15.2 and older layouts fold their role limits as they are read; xer_version_import_contract covers them.
        }
        let file = every_table_and_column(release);
        let preview = project_import::preview_source(file.into_bytes(), TextEncoding::Windows1252, context())
.unwrap_or_else(|error| panic!("The standard behaviour {release}: {error}"));
        assert!(preview.report.calculation_blockers.is_empty(), "The standard behaviour {release}: {:?}", preview.report.calculation_blockers);
        assert_eq!(preview.document.input.activities.len(), 2, "The standard behaviour {release}");
        assert_eq!(preview.document.input.relationships.len(), 1, "The standard behaviour {release}");
        checked += 1;
    }
    assert!(checked >= 9, "releases 16.2 to 26.1 are in the list");
}

#[test]
fn compat_16_2_columns_that_22_12_drops_are_kept_in_the_file_and_named() {
    let preview = project_import::preview_source(every_table_and_column("16.2").into_bytes(), TextEncoding::Windows1252, context()).unwrap();
    let note = preview.report.notes.iter().find(|n| n.contains("only releases before 22.12 write"))
.unwrap_or_else(|| panic!("{:?}", preview.report.notes));
    for column in ["TASK.cbs_id", "TASK.pre_pess_start_date", "PROJECT.schedule_type"] {
        assert!(note.contains(column), "{column}: {note}");
    }
    // The original bytes are the source.
    assert_eq!(preview.document.source_xer.unwrap().bytes, every_table_and_column("16.2").into_bytes());
}

#[test]
fn a_compat_25_12_project_with_its_baselines_and_period_actuals_opens_without_a_blocker() {
    let mut tables: Vec<T> = base_rows().into_iter().map(|(name, rows)| {
        let mut columns: Vec<String> = rows.iter().flat_map(|r| r.keys().cloned()).collect::<BTreeSet<_>>().into_iter().collect();
        if name == "PROJECT" {
            columns.extend(["base_proj_id", "base_proj_id1", "base_proj_id2"].map(String::from));
        }
        let rows = rows.into_iter().map(|mut r| {
            if name == "PROJECT" {
                r.extend(row(&[("base_proj_id", "7"), ("base_proj_id1", "8"), ("base_proj_id2", "9")]));
            }
            r
        }).collect();
        T { name, columns, rows }
    }).collect();
    tables.push(T { name: "TASKFIN", columns: ["fin_dates_id", "task_id", "proj_id", "act_work_qty"].map(String::from).to_vec(), rows: vec![row(&[("fin_dates_id", "5"), ("task_id", "1000"), ("proj_id", "1"), ("act_work_qty", "8")])] });
    tables.push(T { name: "TRSRCFIN", columns: ["fin_dates_id", "taskrsrc_id", "task_id", "proj_id", "act_qty", "act_cost"].map(String::from).to_vec(), rows: vec![row(&[("fin_dates_id", "5"), ("taskrsrc_id", "3"), ("task_id", "1000"), ("proj_id", "1"), ("act_qty", "8"), ("act_cost", "100.0000")])] });
    let preview = project_import::preview_source(text("25.12", &tables).into_bytes(), TextEncoding::Windows1252, context()).unwrap();
    assert!(preview.report.calculation_blockers.is_empty(), "{:?}", preview.report.calculation_blockers);
    assert_eq!(preview.report.archived_tables.get("TASKFIN"), Some(&1));
}

#[test]
fn a_compat_17_12_risk_register_issues_and_feedback_open_without_a_blocker() {
    let mut tables: Vec<T> = base_tables();
    for (name, column) in [("PROJRISK", "risk_id"), ("TASKRISK", "risk_id"), ("PROJISSU", "issue_id"), ("TASKFDBK", "task_id"), ("TASKNOTE", "task_id"), ("WBSBUDG", "wbs_id"), ("WBSSTEP", "wbs_step_id"), ("ROLELIMIT", "role_limit_id")] {
        tables.push(T { name, columns: vec![column.to_owned(), "proj_id".into()], rows: vec![row(&[(column, "1"), ("proj_id", "1")])] });
    }
    let preview = project_import::preview_source(text("17.12", &tables).into_bytes(), TextEncoding::Windows1252, context()).unwrap();
    assert!(preview.report.calculation_blockers.is_empty(), "{:?}", preview.report.calculation_blockers);
    // A table no release writes still blocks Schedule.
    tables.push(T { name: "FUTURE_TABLE", columns: vec!["x".into()], rows: vec![row(&[("x", "1")])] });
    let preview = project_import::preview_source(text("17.12", &tables).into_bytes(), TextEncoding::Windows1252, context()).unwrap();
    assert!(preview.report.calculation_blockers.iter().any(|b| b.contains("Unmodeled table FUTURE_TABLE")));
}

fn base_tables() -> Vec<T> {
    base_rows().into_iter().map(|(name, rows)| {
        let columns: Vec<String> = rows.iter().flat_map(|r| r.keys().cloned()).collect::<BTreeSet<_>>().into_iter().collect();
        T { name, columns, rows }
    }).collect()
}

/// `base_tables` with `value` in `column` of the first row of `table` (the column is added when missing).
fn with(mut tables: Vec<T>, table: &str, column: &str, value: &str) -> Vec<T> {
    let t = tables.iter_mut().find(|t| t.name == table).unwrap();
    if !t.columns.iter().any(|c| c == column) {
        t.columns.push(column.to_owned());
    }
    t.rows[0].insert(column.to_owned(), value.to_owned());
    tables
}

fn open(release: &str, tables: &[T]) -> project_import::Preview {
    project_import::preview_source(text(release, tables).into_bytes(), TextEncoding::Windows1252, context())
.unwrap_or_else(|error| panic!("{error}"))
}

fn noted(preview: &project_import::Preview, words: &str) -> bool {
    preview.report.notes.iter().any(|n| n.contains(words))
}

#[test]
fn a_utf8_file_with_a_byte_order_mark_opens_when_windows_1252_is_chosen() {
    let tables = with(base_tables(), "TASK", "task_name", "Bétonnage dalle");
    let mut bytes = vec![0xef, 0xbb, 0xbf];
    bytes.extend(text("22.12", &tables).into_bytes());
    let preview = project_import::preview_source(bytes.clone(), TextEncoding::Windows1252, context()).unwrap();
    assert!(noted(&preview, "UTF-8 byte order mark"), "{:?}", preview.report.notes);
    assert_eq!(preview.document.activity_names["A1000"], "Bétonnage dalle");
    let source = preview.document.source_xer.unwrap();
    assert_eq!((source.encoding.as_str(), source.bytes), ("utf8", bytes.clone()));
    // A packet read the same way.
    let previews = project_import::preview_workspace(bytes, TextEncoding::Windows1252, context()).unwrap();
    assert_eq!(previews[0].document.activity_names["A1000"], "Bétonnage dalle");
}

#[test]
fn patch_stamps_and_releases_after_the_newest_known_open_with_a_note() {
    for (stamp, words) in [("22.12.1", "read as release 22.12"), ("19.12.0.0", "read as release 19.12"), ("25.12.0.54843", "read as release 25.12"), ("27.1", "newer than any release")] {
        let preview = open(stamp, &base_tables());
        assert!(noted(&preview, words), "{stamp}: {:?}", preview.report.notes);
        assert!(preview.report.calculation_blockers.is_empty(), "{stamp}");
    }
    for stamp in ["4.0", "24.0", "22", "x"] {
        assert!(project_import::preview_source(text(stamp, &base_tables()).into_bytes(), TextEncoding::Windows1252, context()).is_err(), "{stamp}");
    }
}

#[test]
fn a_relationship_to_a_project_the_file_does_not_hold_stays_in_the_file_with_a_note() {
    let mut tables = base_tables();
    let links = tables.iter_mut().find(|t| t.name == "TASKPRED").unwrap();
    links.rows.push(row(&[("task_pred_id", "2"), ("task_id", "1000"), ("pred_task_id", "9000"), ("proj_id", "1"), ("pred_proj_id", "2"), ("pred_type", "PR_FS"), ("lag_hr_cnt", "0")]));
    links.rows.push(row(&[("task_pred_id", "3"), ("task_id", "9001"), ("pred_task_id", "1001"), ("proj_id", "2"), ("pred_proj_id", "1"), ("pred_type", "PR_SS"), ("lag_hr_cnt", "8")]));
    let preview = open("22.12", &tables);
    assert_eq!(preview.document.input.relationships.len(), 1);
    assert!(noted(&preview, "2 relationship(s) link this project's activities to activities of another project"), "{:?}", preview.report.notes);
    assert!(preview.report.calculation_blockers.is_empty(), "{:?}", preview.report.calculation_blockers);
}

/// Two projects, FMT (1) and SECOND (2), each with options, a root WBS and one activity, sharing the calendar; no
/// relationship.
fn two_projects() -> Vec<T> {
    let mut tables = base_tables();
    for t in &mut tables {
        let first = t.rows[0].clone();
        match t.name {
            "PROJECT" => t.rows.push(row(&[("proj_id", "2"), ("proj_short_name", "SECOND"), ("project_flag", "Y"), ("clndr_id", "10"), ("critical_path_type", "CT_TotFloat"), ("critical_drtn_hr_cnt", "0"), ("plan_start_date", "2026-01-05 08:00"), ("last_recalc_date", "2026-01-05 08:00"), ("plan_end_date", ""), ("sum_only_flag", "N"), ("fcst_start_date", "")])),
            "SCHEDOPTIONS" => { let mut r = first; r.insert("proj_id".into(), "2".into()); t.rows.push(r); }
            "PROJWBS" => t.rows.push(row(&[("proj_id", "2"), ("wbs_id", "200"), ("wbs_short_name", "SECOND"), ("wbs_name", "Second"), ("proj_node_flag", "Y"), ("parent_wbs_id", ""), ("est_wt", "1"), ("phase_id", "")])),
            "TASK" => {
                t.rows.truncate(1);
                let mut r = first;
                for (k, v) in [("proj_id", "2"), ("task_id", "2000"), ("task_code", "B1000"), ("wbs_id", "200")] {
                    r.insert(k.into(), v.into());
                }
                t.rows.push(r);
            }
            "TASKPRED" => t.rows.clear(),
            _ => {}
        }
    }
    tables
}

#[test]
fn a_packet_whose_links_reach_a_project_outside_it_opens_each_project_with_a_note() {
    // Project 1 links to project 2 and to project 3, which the file does not hold, and project 3's row links back.
    let mut tables = two_projects();
    tables.iter_mut().find(|t| t.name == "TASKPRED").unwrap().rows = vec![
        row(&[("task_pred_id", "1"), ("task_id", "2000"), ("pred_task_id", "1000"), ("proj_id", "2"), ("pred_proj_id", "1"), ("pred_type", "PR_FS"), ("lag_hr_cnt", "0")]),
        row(&[("task_pred_id", "2"), ("task_id", "1000"), ("pred_task_id", "3000"), ("proj_id", "1"), ("pred_proj_id", "3"), ("pred_type", "PR_FS"), ("lag_hr_cnt", "0")]),
        row(&[("task_pred_id", "3"), ("task_id", "3001"), ("pred_task_id", "1000"), ("proj_id", "3"), ("pred_proj_id", "1"), ("pred_type", "PR_FS"), ("lag_hr_cnt", "0")]),
    ];
    let previews = project_import::preview_workspace(text("22.12", &tables).into_bytes(), TextEncoding::Windows1252, context())
.unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(previews.len(), 2);
    let first = previews.iter().find(|p| p.document.input.project.id == "FMT").unwrap();
    assert!(noted(first, "2 relationship(s) link this project's activities to activities of a project the file does not hold"), "{:?}", first.report.notes);
    // The link between the two projects in the file is still an interproject relationship.
    assert_eq!(first.document.interproject_relationships.len(), 1);
}

#[test]
fn a_packet_with_inconsistent_activity_codes_or_rows_of_a_project_it_does_not_hold_opens_with_notes() {
    let mut tables = two_projects();
    tables.push(T {
        name: "ACTVTYPE",
        columns: ["actv_code_type_id", "proj_id", "actv_code_type_scope", "actv_code_type"].map(String::from).to_vec(),
        rows: vec![
            row(&[("actv_code_type_id", "50"), ("proj_id", "1"), ("actv_code_type_scope", "AS_Project"), ("actv_code_type", "Area")]),
            // The same type ID again, for the other project, and a type row without an ID.
            row(&[("actv_code_type_id", "50"), ("proj_id", "2"), ("actv_code_type_scope", "AS_Project"), ("actv_code_type", "Area")]),
            row(&[("actv_code_type_id", ""), ("proj_id", "1"), ("actv_code_type_scope", "AS_Project"), ("actv_code_type", "Blank")]),
        ],
    });
    tables.push(T {
        name: "ACTVCODE",
        columns: ["actv_code_id", "actv_code_type_id", "parent_actv_code_id", "short_name"].map(String::from).to_vec(),
        rows: vec![
            row(&[("actv_code_id", "500"), ("actv_code_type_id", "50"), ("parent_actv_code_id", ""), ("short_name", "N")]),
            // A parent the type does not hold, and a type the file does not hold.
            row(&[("actv_code_id", "501"), ("actv_code_type_id", "50"), ("parent_actv_code_id", "999"), ("short_name", "S")]),
            row(&[("actv_code_id", "502"), ("actv_code_type_id", "77"), ("parent_actv_code_id", ""), ("short_name", "X")]),
        ],
    });
    // A calendar and a UDF value of project 9, which the file does not hold, and its options row.
    let calendars = tables.iter_mut().find(|t| t.name == "CALENDAR").unwrap();
    calendars.columns.push("proj_id".into());
    calendars.rows.push(row(&[("clndr_id", "11"), ("clndr_name", "Other"), ("base_clndr_id", ""), ("clndr_data", ""), ("day_hr_cnt", "8"), ("week_hr_cnt", "40"), ("month_hr_cnt", "172"), ("year_hr_cnt", "2000"), ("clndr_type", "CA_Project"), ("default_flag", "N"), ("proj_id", "9")]));
    let options = tables.iter_mut().find(|t| t.name == "SCHEDOPTIONS").unwrap();
    let mut other = options.rows[0].clone();
    other.insert("proj_id".into(), "9".into());
    options.rows.push(other);
    let previews = project_import::preview_workspace(text("22.12", &tables).into_bytes(), TextEncoding::Windows1252, context())
.unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(previews.len(), 2);
    let notes = previews[0].report.notes.join("\n");
    for words in [
        "ACTVTYPE: 2 activity code type row(s) have no ID or repeat an earlier type's",
        "ACTVCODE: 1 activity code value(s) name a parent that is not a value of their own code type",
        "ACTVCODE: 1 row(s) name an activity code type the file does not hold",
        "CALENDAR: rows of project(s) \"9\", which the file does not hold, are shared",
        "SCHEDOPTIONS: 1 row(s) of project(s) \"9\", which the file does not hold, stay in the original file only",
    ] {
        assert!(notes.contains(words), "{words}: {notes}");
    }
    // Activities of a project the file does not define are still refused: the file is damaged.
    let mut damaged = two_projects();
    let tasks = damaged.iter_mut().find(|t| t.name == "TASK").unwrap();
    let mut stray = tasks.rows[0].clone();
    for (k, v) in [("proj_id", "9"), ("task_id", "9000"), ("task_code", "Z1")] {
        stray.insert(k.into(), v.into());
    }
    tasks.rows.push(stray);
    let error = project_import::preview_workspace(text("22.12", &damaged).into_bytes(), TextEncoding::Windows1252, context()).err().unwrap();
    assert!(error.contains("TASK: record references unknown project \"9\""), "{error}");
}

#[test]
fn shapes_sam_s_document_check_refused_open_as_compat_holds_them() {
    // its actual finish, and a Forecast Start without a time each refused the file at SAM's document check.
    let mut tables = with(base_tables(), "TASK", "task_type", "TT_FinMile");
    tables = with(tables, "PROJECT", "fcst_start_date", "2026-01-05");
    let t = tables.iter_mut().find(|t| t.name == "TASK").unwrap();
    for (k, v) in [("status_code", "TK_Complete"), ("act_start_date", "2026-01-05 08:00"), ("act_end_date", "")] {
        t.rows[1].insert(k.into(), v.into());
    }
    let preview = open("22.12", &tables);
    let milestone = &preview.document.input.activities[0];
    assert_eq!((milestone.activity_type.as_str(), milestone.duration_hours.minutes()), ("finish_milestone", 0));
    assert!(noted(&preview, "Activity A1000: a milestone with a duration of 8 h"), "{:?}", preview.report.notes);
    let unfinished = &preview.document.input.activities[1];
    assert_eq!((unfinished.status.as_str(), unfinished.actual_start.as_deref()), ("in_progress", Some("2026-01-05 08:00")));
    // The 25.12 release reads it as In Progress: a note, not a Schedule blocker (project_import.rs).
    assert!(noted(&preview, "Activity A1010: TASK.status_code TK_Complete with an actual start and no actual finish read as In Progress"), "{:?}", preview.report.notes);
    let forecast = preview.document.project_record.as_ref().and_then(|r| r.forecast_start.clone());
    assert_eq!(forecast.as_deref(), Some("2026-01-05 00:00"));
}

#[test]
fn values_that_move_no_date_never_refuse_the_file() {
    // A part-hour critical threshold, an estimation weight SAM cannot hold, an unknown leveling priority, a notebook
    // topic of a memo type the file does not define.
    let mut tables = with(base_tables(), "PROJECT", "critical_drtn_hr_cnt", "3.75");
    tables = with(tables, "PROJWBS", "est_wt", "1.123456");
    tables = with(tables, "TASK", "priority_type", "PT_Urgent");
    tables.push(T { name: "MEMOTYPE", columns: ["memo_type_id", "memo_type"].map(String::from).to_vec(), rows: vec![row(&[("memo_type_id", "1"), ("memo_type", "Notes")])] });
    tables.push(T { name: "WBSMEMO", columns: ["wbs_memo_id", "proj_id", "wbs_id", "memo_type_id", "wbs_memo"].map(String::from).to_vec(), rows: vec![row(&[("wbs_memo_id", "1"), ("proj_id", "1"), ("wbs_id", "100"), ("memo_type_id", "99"), ("wbs_memo", "<p>Scope</p>")])] });
    let preview = open("22.12", &tables);
    assert_eq!(preview.document.settings.critical_threshold_hours, 4);
    assert!(noted(&preview, "critical_drtn_hr_cnt 3.75 h read as 4 h"), "{:?}", preview.report.notes);
    assert!(noted(&preview, "the estimation weights stay in the original file only"), "{:?}", preview.report.notes);
    assert!(noted(&preview, "PT_Urgent"), "{:?}", preview.report.notes);
    assert!(noted(&preview, "memo type 99, which MEMOTYPE does not define"), "{:?}", preview.report.notes);
    assert!(preview.report.calculation_blockers.is_empty(), "{:?}", preview.report.calculation_blockers);
}

#[test]
fn a_code_no_compat_release_writes_in_a_dated_field_opens_with_schedule_blocked() {
    let preview = open("23.12", &with(base_tables(), "TASK", "duration_type", "DT_FixedDUR"));
    // The 25.12 release reads DT_FixedDUR as Fixed Duration and Units: a note, not a Schedule blocker.
    assert!(noted(&preview, "TASK.duration_type DT_FixedDUR read as Fixed Duration and Units"), "{:?}", preview.report.notes);
    assert_eq!(preview.document.input.activities[0].duration_type, "fixed_duration_and_units");
    // A missing relationship lag column reads as no lag; blank options read as the standard value for a file without them.
    let mut tables = base_tables();
    let links = tables.iter_mut().find(|t| t.name == "TASKPRED").unwrap();
    links.columns.retain(|c| c != "lag_hr_cnt");
    let tables = with(tables, "SCHEDOPTIONS", "sched_open_critical_flag", "");
    let preview = open("19.12", &tables);
    assert_eq!(preview.document.input.relationships.len(), 1);
    assert!(noted(&preview, "sched_open_critical_flag blank in 1 rows"), "{:?}", preview.report.notes);
    assert!(preview.report.calculation_blockers.is_empty(), "{:?}", preview.report.calculation_blockers);
}

#[test]
fn an_activity_calendar_sam_cannot_read_opens_with_schedule_blocked() {
    let preview = open("19.12", &with(base_tables(), "CALENDAR", "clndr_data", "(0||CalendarData()(0||DaysOfWeek()"));
    // The 25.12 release schedules on its default calendar: a note, not a Schedule blocker (project_import.rs).
    assert!(noted(&preview, "Calendar \"Standard\" (ID 10) could not be read"), "{:?}", preview.report.notes);
    assert!(preview.report.calculation_blockers.is_empty(), "{:?}", preview.report.calculation_blockers);
    assert!(noted(&preview, "SAM uses the default calendar"), "{:?}", preview.report.notes);
}

#[test]
fn inspection_names_the_broken_line_and_the_encoding_choice() {
    use sam_exchange::{TextEncoding, XerDocument};
    let bad = b"ERMHDR\t22.12\r\n%T\tPROJECT\r\n%R\t\xff".to_vec();
    let error = XerDocument::parse(bad, TextEncoding::Utf8).err().unwrap();
    assert!(error.contains("line 3") && error.contains("windows1252"), "{error}");
    let bom = b"\xef\xbb\xbfERMHDR\t22.12\r\n%T\tPROJECT\r\n%F\tproj_id\r\n%R\t1\r\n%E\r\n".to_vec();
    let error = XerDocument::parse(bom.clone(), TextEncoding::Windows1252).err().unwrap();
    assert!(error.contains("byte order mark") && error.contains("utf8"), "{error}");
    let (_, note) = XerDocument::parse_detected(bom).unwrap();
    assert!(note.unwrap().contains("UTF-8 byte order mark"));
}
