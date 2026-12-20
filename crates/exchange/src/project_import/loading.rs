//! What the 22.12 release does to a file as it loads it, before it schedules it. Each rule
//! after loading it (the cases are named). Sam applies the same rules to its
//! in-memory reading only; the original bytes stay attached unchanged.
use super::archive_list;
use crate::{Table, XerDocument};
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, String>;

/// The columns the importer requires, per table it reads.
const REQUIRED: &[(&str, &str)] = &[
    (
        "PROJECT",
        "proj_id proj_short_name project_flag clndr_id critical_path_type critical_drtn_hr_cnt plan_start_date last_recalc_date plan_end_date",
),
    (
        "CALENDAR",
        "clndr_id clndr_name base_clndr_id clndr_data day_hr_cnt week_hr_cnt month_hr_cnt year_hr_cnt",
),
    (
        "SCHEDOPTIONS",
        "proj_id sched_outer_depend_type sched_open_critical_flag sched_use_expect_end_flag sched_retained_logic sched_progress_override sched_lag_early_start_flag sched_use_project_end_date_for_float sched_float_type sched_calendar_on_relationship_lag enable_multiple_longest_path_calc sched_setplantoforecast",
),
    (
        "PROJWBS",
        "proj_id wbs_id wbs_short_name wbs_name proj_node_flag parent_wbs_id",
),
    (
        "TASK",
        "proj_id task_id task_code clndr_id duration_type task_type status_code complete_pct_type cstr_type cstr_date cstr_type2 cstr_date2 target_drtn_hr_cnt remain_drtn_hr_cnt act_start_date act_end_date task_name wbs_id expect_end_date",
),
    (
        "TASKPRED",
        "proj_id pred_proj_id task_pred_id pred_task_id task_id pred_type lag_hr_cnt",
),
];
/// Read when present.
const OPTIONAL: &[(&str, &str)] = &[(
    "TASK",
    "external_early_start_date external_late_end_date resume_date suspend_date",
)];

fn listed(list: &[(&str, &str)], table: &str, field: &str) -> bool {
    list.iter()
.any(|(t, fields)| *t == table && fields.split_whitespace().any(|f| f == field))
}
/// A column of 22.12 release's own: one Sam reads, one it keeps in the source only,
/// or PROJECT.fcst_start_date, which the standard behaviour writes and Sam does not model. Together
/// these are exactly the columns the 22.12 release exported for these tables in every
pub(super) fn compat_column(table: &str, field: &str) -> bool {
    listed(REQUIRED, table, field)
        || listed(OPTIONAL, table, field)
        || archive_list(table).split_whitespace().any(|f| f == field)
        || (table, field) == ("PROJECT", "fcst_start_date")
}
/// A column of one of the core tables (`REQUIRED`) that release does not know: The standard behaviour leaves it out of what it exports, as the import
/// above leaves it out of a file written by another tool. A calculated export drops it too, so SAM's own export reads back
/// (before, the kept foreign column made the re-import refuse to Schedule: "Unmodeled populated column...").
pub(crate) fn foreign_column(table: &str, field: &str) -> bool {
    REQUIRED.iter().any(|(name, _)| *name == table) && !compat_column(table, field)
}
/// Tables the standard behaviour writes in XER files.
const COMPAT_TABLES: &[&str] = &[
    "ACCOUNT",
    "ACTVCODE",
    "ACTVTYPE",
    "APPLYACTOPTIONS",
    "ASGNMNTACAT",
    "ASGNMNTCAT",
    "ASGNMNTCATTYPE",
    "ASGNMNTCATVAL",
    "BUDGCHNG",
    "CALENDAR",
    "COSTTYPE",
    "CURRTYPE",
    "DOCCATG",
    "DOCUMENT",
    "EXPPROJ",
    "FINDATES",
    "FINTMPL",
    "FUNDSRC",
    "ISSUHIST",
    "MEMOTYPE",
    "NONWORK",
    "OBS",
    "PCATTYPE",
    "PCATVAL",
    "PHASE",
    "PROJCOST",
    "PROJECT",
    "PROJEST",
    "PROJFUND",
    "PROJISSU",
    "PROJPCAT",
    "PROJTHRS",
    "PROJWBS",
    "PRORISK",
    "PROJRISK",
    "RCATTYPE",
    "RCATVAL",
    "RISKTYPE",
    "ROLECATTYPE",
    "ROLECATVAL",
    "ROLELIMIT",
    "ROLERATE",
    "ROLES",
    "ROLERCAT",
    "ROLRCAT",
    "RSRC",
    "RSRCCURVDATA",
    "RSRCLEVELLIST",
    "RSRCRATE",
    "RSRCRCAT",
    "RSRCROLE",
    "SCHEDOPTIONS",
    "SHIFT",
    "SHIFTPER",
    "TASK",
    "TASKACTV",
    "TASKDOC",
    "TASKFDBK",
    "TASKFIN",
    "TASKMEMO",
    "TASKNOTE",
    "TASKPRED",
    "TASKPROC",
    "TASKRSRC",
    "TASKUSER",
    "THRSPARM",
    "TRSRCFIN",
    "UDFTYPE",
    "UDFVALUE",
    "UMEASURE",
    "WBSBUDG",
    "WBSMEMO",
    "WBSRSRC",
    "WBSRSRC_QTY",
    "WBSSTEP",
];

/// The admitted release stamps: 1.0, 5.0 through 23.12 with a release number of 0 to 12, and the months 24.1 onwards.
#[cfg(test)]
#[test]
fn only_real_releases_are_admitted_and_the_message_lists_them() {
    for admitted in ["1.0", "5.0", "7.0", "8.4", "15.2", "17.12", "22.12", "22.12.0", "23.12", "24.1", "25.12.0.54843", "40.12"] {
        assert!(version(admitted).is_ok(), "{admitted}");
    }
    for refused in ["22.13", "7.13", "23.13", "24.0", "24.13", "41.1", "99.9", "4.0", "22", "abc"] {
        let message = version(refused).unwrap_err();
        assert!(message.contains("not a release SAM recognises") && message.contains(&crate::xer_version::import_releases_text()), "{refused}: {message}");
    }
}

#[cfg(test)]
#[test]
fn every_compat_load_table_is_in_vendors_map_or_a_retained_format_extension() {
    let documented_exceptions = [
        "ASGNMNTCAT", "EXPPROJ", "FINTMPL", "NONWORK", "ROLRCAT", "WBSRSRC",
    ];
    for table in COMPAT_TABLES {
        assert!(crate::xer_structure::is_vendor_table(table) || documented_exceptions.contains(table), "{table}");
    }
}

/// The calendar the standard behaviour gives a project whose file names none: the default calendar
/// (Monday to Friday, 08:00-12:00 and 13:00-17:00, 8/40/172/2000 hours, no
/// exceptions; exported it as calendar 597 in P03-P07, P09, N07-N09, N11,
/// N15-N17, Q17-Q20 and R15).
pub(super) const DEFAULT_CALENDAR_ID: &str = "source-default";
pub(super) const DEFAULT_CALENDAR_NAME: &str = "Standard 5 Day Workweek";
pub(super) fn default_calendar_data() -> String {
    let day = |n: u32| {
        if (2..=6).contains(&n) {
            format!("(0||{n}()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))")
        } else {
            format!("(0||{n}()())")
        }
    };
    let week: String = (1..=7).map(day).collect();
    format!("(0||CalendarData()((0||DaysOfWeek()({week}))(0||Exceptions()())))")
}

/// SAM admission policy. The 22.12 load observations are used independently
/// when projecting recognized fields.
pub(super) fn version(v: &str) -> Result<()> {
    let number = |p: Option<&str>| {
        let part = p?;
        let value = part.parse::<u32>().ok()?;
        (part == value.to_string()).then_some(value)
    };
    let mut parts = v.split('.');
    let (major, minor) = (number(parts.next()), number(parts.next()));
    // A release's patch and build numbers after major.minor ("8.2.0", "6.2.1", "19.12.0.0", "25.12.0.54843", the form the standard behaviour
    // Professional names its own build): each a canonical number. The release is major.minor
    // it only one ".0" was admitted and a file stamped 19.12.0.0 was refused).
    let supported_suffix = parts.all(|part| number(Some(part)).is_some());
    // Importing and Exporting Guide (22): the XER format exchanges data
    // between release 5.0 and later. The 22.12 release refused only the stamps 0, 1 and 1.0
    // SAM refused 6.2, 7.0 and 8.0,
    // so these are now read with the same loading rules and the unverified-release note.
    // Releases after the newest SAM knows (the 26.12 release and later, yearly and monthly) are admitted too:
    // The standard behaviour imports its own release's files, the original bytes are kept whole, and any table or column such a release
    // adds blocks Schedule until SAM classifies it (`newer_than_known`, the importer's unmodeled-data blockers).
    match (major, minor) {
        _ if v == "1.0" => Ok(()),
        (Some(a), Some(b)) if supported_suffix && crate::xer_version::is_import_release(a, b) => Ok(()),
        (Some(24..=NEWEST_ADMITTED_MAJOR), Some(1..=12)) if supported_suffix => Ok(()),
        _ => Err(format!(
            "XER version {v:?} is not a release SAM recognises (it reads 1.0, {}, and every month from 24.1 through {NEWEST_ADMITTED_MAJOR}.12, each optionally followed by patch and build numbers). Export the file from one of those releases, or ask for SAM to be updated; original file is unchanged",
            crate::xer_version::import_releases_text()
)),
    }
}

/// The newest release year SAM admits (the guide: a file from a release SAM does not recognise is refused with an
/// explanation). Releases are named for their year (22.12, 25.12, 26.4), so a stamp such as 99.9 is no release.
const NEWEST_ADMITTED_MAJOR: u32 = 40;

/// The newest release whose XER tables and columns SAM knows (`xer_compat_format.tsv`: The standard 26 data map guide).
const NEWEST_KNOWN_LAYOUT: sam_domain::compat_version::Release = sam_domain::compat_version::Release::new(26, 4);

/// A note for an admitted stamp that names a release after the newest one whose layout SAM knows, or that carries
/// patch and build numbers after major.minor.
pub(super) fn stamp_notes(v: &str) -> Vec<String> {
    let mut notes = vec![];
    let Some(release) = sam_domain::compat_version::Release::parse(v) else { return notes };
    if (v.split('.').count() > 2 && !v.ends_with(".0")) || v.split('.').count() > 3 {
        notes.push(format!("XER version {v}: read as release {}.", release.label()));
    }
    if release > NEWEST_KNOWN_LAYOUT {
        notes.push(format!(
            "XER version {v} is newer than any release whose file layout SAM knows ({}). Tables and columns SAM knows are read as before; any table or column this release adds is kept in the original file and blocks Schedule until SAM classifies it.",
            NEWEST_KNOWN_LAYOUT.label()
));
    }
    notes
}

/// record IDs are whole numbers; refused P12, whose IDs are words. WBS IDs are the exception: The 25.12 release imported
/// a reference case (dcma_parity p3_baseline.xer, wbs_id "W1") and gave its WBS elements its own numbers (xerformat3), so
/// PROJWBS.wbs_id, parent_wbs_id and TASK.wbs_id are read as the names they are; the other IDs stay refused until
/// is shown to take words there too (capture request: task_id words, proj_id words). (P02
/// gives its activities calendar -1, which the standard behaviour loads; see as_compat_loads.)
fn whole_number_ids(xer: &XerDocument) -> Result<()> {
    for (name, fields) in [
        ("PROJECT", "proj_id clndr_id"),
        ("CALENDAR", "clndr_id"),
        ("SCHEDOPTIONS", "proj_id"),
        ("PROJWBS", "proj_id"),
        ("TASK", "proj_id task_id clndr_id"),
        (
            "TASKPRED",
            "proj_id pred_proj_id task_pred_id pred_task_id task_id",
),
    ] {
        let Ok(t) = xer.table(name) else { continue };
        for field in fields.split_whitespace() {
            let Ok(i) = t.field(field) else { continue };
            if let Some(row) = t.rows.iter().find(|row| {
                let v = row[i].strip_prefix('-').unwrap_or(&row[i]);
                !v.bytes().all(|b| b.is_ascii_digit()) || (v.is_empty() && !row[i].is_empty())
            }) {
                return Err(format!(
                    "{name}.{field} {:?} is not a whole number; files whose record IDs are not whole numbers are refused",
                    row[i]
));
            }
        }
    }
    Ok(())
}

fn table<'a>(xer: &'a mut XerDocument, name: &str) -> Option<&'a mut Table> {
    xer.tables.iter_mut().find(|t| t.name == name)
}
/// The standard behaviour reads a date without a time as midnight (P08's planned start, N11's
/// actual dates) and writes none with seconds.
fn dates(t: &mut Table, fields: &str, note: &mut impl FnMut(&str, String)) {
    let mut changed = BTreeMap::new();
    for field in fields.split_whitespace() {
        let Ok(i) = t.field(field) else { continue };
        for row in &mut t.rows {
            let v = &row[i];
            let fixed = if v.len() == 10 && chrono::NaiveDate::parse_from_str(v, "%Y-%m-%d").is_ok()
            {
                format!("{v} 00:00")
            } else if v.len() == 19
                && v.ends_with(":00")
                && chrono::NaiveDateTime::parse_from_str(v, "%Y-%m-%d %H:%M:%S").is_ok()
            {
                v[..16].to_owned()
            } else {
                continue;
            };
            row[i] = fixed;
            *changed.entry(field).or_insert(0) += 1;
        }
    }
    for (field, n) in changed {
        note(
            &t.name.clone(),
            format!("{field} without a time or with seconds in {n} rows, read to the minute"),
);
    }
}
/// Adds a column with one value per row.
fn add(t: &mut Table, field: &str, values: Vec<String>) {
    t.fields.push(field.to_owned());
    for (row, value) in t.rows.iter_mut().zip(values) {
        row.push(value);
    }
}

/// The tables and project columns a file of one project may leave blank or out, read as that project's (P01). The
/// retained export reads its packet the same way (source_schedule.rs `own_blank_project_ids`).
pub(crate) const PROJECT_ID_COLUMNS: &[(&str, &str)] = &[
    ("SCHEDOPTIONS", "proj_id"),
    ("PROJWBS", "proj_id"),
    ("TASK", "proj_id"),
    ("TASKPRED", "proj_id pred_proj_id"),
];

/// Fills what the file leaves out the way the standard behaviour fills it, and, for a file that left
/// something out (so it was written by another tool, not the standard behaviour), drops the columns
/// and tables the standard behaviour does not know as expected. Returns notes on each change.
pub(super) fn as_compat_loads(xer: &mut XerDocument, notes: &mut Vec<String>) -> Result<()> {
    let stamp = xer.header[1].clone();
    version(&stamp)?;
    notes.extend(stamp_notes(&stamp));
    let legacy_profile = stamp.split('.').next().and_then(|major| major.parse::<u32>().ok()).is_some_and(|major| major <= 23);
    if !["22.12", "22.12.0", "25.12", "25.12.0"].contains(&stamp.as_str()) && !crate::xer_version::writes_role_limits(&stamp) {
        notes.push(format!("XER version {stamp}: SAM projects recognized fields using loading rules derived from the 22.12 release. Compatibility with this release is unverified."));
    }
    whole_number_ids(xer)?;
    let mut filled: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut note =
        |table: &str, what: String| filled.entry(table.to_owned()).or_default().push(what);

    // filled 1 before the standard behaviour would load it, and blank project IDs elsewhere with it.
    let pid = {
        let Some(pt) = table(xer, "PROJECT") else {
            return Err(crate::missing_table("PROJECT"));
        };
        if pt.rows.len() != 1 {
            return Err("PROJECT: exactly one record is supported".into());
        }
        let i = pt.field("proj_id")?;
        let row = &mut pt.rows[0];
        if row[i].is_empty() {
            row[i] = "1".into();
            note("PROJECT", "proj_id blank, read as 1".into());
        }
        row[i].clone()
    };
    for &(name, fields) in PROJECT_ID_COLUMNS {
        let Some(t) = table(xer, name) else { continue };
        for field in fields.split_whitespace() {
            match t.field(field) {
                Ok(i) => {
                    let mut blank = 0;
                    for row in &mut t.rows {
                        if row[i].is_empty() {
                            row[i] = pid.clone();
                            blank += 1;
                        }
                    }
                    if blank > 0 {
                        note(
                            name,
                            format!("{field} blank in {blank} rows, read as this project's"),
);
                    }
                }
                Err(_) => {
                    // A TASKPRED table with no pred_proj_id column loads no relationship in the 25.12 release: the 9 and 10
                    // relationships of the corpus files a reference case and a reference case (usdaeco-plan datacentre A and B) are not in the standard
                    // export and every activity sits at the project start; the 554 corpus files that carry the column
                    // keep all theirs.
                    if name == "TASKPRED" && field == "pred_proj_id" {
                        let dropped = t.rows.len();
                        t.rows.clear();
                        add(t, field, vec![]);
                        if dropped > 0 {
                            note(name, format!("no pred_proj_id column: None of the {dropped} relationships are loaded"));
                        }
                        continue;
                    }
                    add(t, field, vec![pid.clone(); t.rows.len()]);
                    note(name, format!("{field} = this project's"));
                }
            }
        }
    }

    // Columns with one value whatever the row (P03-P11, N05, N07-N09, N11,
    // N15-N17, Q17-Q20, R15 against the standard exports).
    let constant = |name: &str| -> &'static [(&'static str, &'static str)] {
        match name {
            "PROJECT" => &[
                ("project_flag", "Y"),
                ("critical_path_type", "CT_TotFloat"),
                ("critical_drtn_hr_cnt", "0"),
                ("plan_start_date", ""),
                ("last_recalc_date", ""),
                ("plan_end_date", ""),
            ],
            "CALENDAR" => &[
                ("clndr_name", ""),
                ("base_clndr_id", ""),
                ("clndr_data", ""),
                ("day_hr_cnt", "8"),
                ("week_hr_cnt", "40"),
                ("month_hr_cnt", "172"),
                ("year_hr_cnt", "2000"),
            ],
            "SCHEDOPTIONS" => &[
                ("sched_outer_depend_type", "SD_Both"),
                ("sched_open_critical_flag", "N"),
                ("sched_use_expect_end_flag", "Y"),
                ("sched_retained_logic", "Y"),
                ("sched_progress_override", "N"),
                ("sched_lag_early_start_flag", "Y"),
                ("sched_use_project_end_date_for_float", "Y"),
                ("sched_float_type", "FT_FF"),
                ("sched_calendar_on_relationship_lag", "rcal_Predecessor"),
                ("enable_multiple_longest_path_calc", "N"),
                ("sched_setplantoforecast", "N"),
            ],
            "PROJWBS" => &[
                ("wbs_short_name", ""),
                ("wbs_name", ""),
                ("parent_wbs_id", ""),
            ],
            "TASK" => &[
                ("duration_type", "DT_FixedDUR2"),
                ("task_type", "TT_Task"),
                // Inferred: every original file had a status column.
                ("status_code", "TK_NotStart"),
                ("complete_pct_type", "CP_Drtn"),
                ("cstr_type", ""),
                ("cstr_date", ""),
                ("cstr_type2", ""),
                ("cstr_date2", ""),
                ("target_drtn_hr_cnt", ""),
                ("act_start_date", ""),
                ("act_end_date", ""),
                ("expect_end_date", ""),
            ],
            // without a lag has none (a blank lag is read as zero, noted by `XerHours`). Before, a file without
            // TASKPRED.lag_hr_cnt was refused ("TASKPRED lacks required field lag_hr_cnt"; three corpus files).
            "TASKPRED" => &[("pred_type", "PR_FS"), ("lag_hr_cnt", "")],
            _ => &[],
        }
    };
    // A packet can have a SCHEDOPTIONS table with no rows for this project.
    // Keep any unfamiliar columns in that table for the archive report.
    if let Some(options) = table(xer, "SCHEDOPTIONS") {
        if options.rows.is_empty() {
            let mut row = vec![String::new(); options.fields.len()];
            row[options.field("proj_id")?] = pid.clone();
            for (field, value) in constant("SCHEDOPTIONS") {
                if let Ok(index) = options.field(field) {
                    row[index] = (*value).into();
                }
            }
            options.rows.push(row);
            notes.push("SCHEDOPTIONS: no rows for this project. SAM used its import defaults. The defaults for this packet are unverified.".into());
        }
    } else {
        xer.tables.push(Table {
            name: "SCHEDOPTIONS".into(),
            fields: vec!["proj_id".into()],
            rows: vec![vec![pid.clone()]],
        });
        note(
            "SCHEDOPTIONS",
            "no table; the default scheduling options used".into(),
);
    }
    if table(xer, "CALENDAR").is_none() {
        xer.tables.push(Table {
            name: "CALENDAR".into(),
            fields: vec!["clndr_id".into()],
            rows: vec![],
        });
        note("CALENDAR", "no table".into());
    }
    // Remaining duration missing: The standard behaviour takes the original duration (N17, Q20).
    if let Some(t) = table(xer, "TASK")
        && t.field("remain_drtn_hr_cnt").is_err()
    {
        let values = match t.field("target_drtn_hr_cnt") {
            Ok(i) => t.rows.iter().map(|row| row[i].clone()).collect(),
            Err(_) => vec![String::new(); t.rows.len()],
        };
        add(t, "remain_drtn_hr_cnt", values);
        note("TASK", "remain_drtn_hr_cnt = target_drtn_hr_cnt".into());
    }
    for name in ["PROJECT", "CALENDAR", "SCHEDOPTIONS", "PROJWBS", "TASK", "TASKPRED"] {
        let Some(t) = table(xer, name) else { continue };
        for (field, value) in constant(name) {
            if t.field(field).is_err() {
                add(t, field, vec![(*value).to_owned(); t.rows.len()]);
                note(name, format!("{field} = {value:?}"));
            }
        }
    }
    // The project's calendar. Not named: the calendar the file marks as default
    // (P11), otherwise the database's default calendar (see DEFAULT_CALENDAR_ID).
    let project_calendar = {
        let pt = table(xer, "PROJECT").expect("checked above");
        pt.field("clndr_id").ok().map(|i| pt.rows[0][i].clone())
    };
    let project_calendar = match project_calendar {
        Some(id) => {
            let ct = table(xer, "CALENDAR").expect("added above");
            match missing_project_calendar(ct, &id) {
                None => id,
                Some(marked) => {
                    // A named calendar the file lacks reads as no calendar named: the file's only
                    // default-marked calendar, otherwise the standard database default. Before testing
                    // rehab-2 shape). imported every comparable receipt: P02's activities on a
                    // calendar the file lacks took the project's, and the files naming no project
                    // calendar got the database default (DEFAULT_CALENDAR_ID). Unverified: what
                    // The standard behaviour gives a project whose named calendar is missing.
                    let replacement = match marked {
                        Some(marked) => {
                            notes.push(format!("PROJECT.clndr_id: calendar {id:?} is missing. SAM used the file's only default calendar {marked:?}. The fallback is unverified."));
                            marked
                        }
                        None => {
                            notes.push(format!("PROJECT.clndr_id: calendar {id:?} is missing and the file marks no single default calendar. SAM used the default calendar {DEFAULT_CALENDAR_NAME:?} (Monday to Friday 08:00-12:00 and 13:00-17:00), as the original schedule does for a project whose file names none. That fallback is unverified."));
                            push_compat_default_calendar(ct)
                        }
                    };
                    let pt = table(xer, "PROJECT").expect("checked above");
                    let column = pt.field("clndr_id")?;
                    pt.rows[0][column] = replacement.clone();
                    replacement
                }
            }
        }
        None => {
            let ct = table(xer, "CALENDAR").expect("added above");
            let id = if let Some(id) = only_marked_default(ct) {
                note(
                    "PROJECT",
                    format!("clndr_id = {id}, the calendar the file marks as default"),
);
                id
            } else {
                note(
                    "PROJECT",
                    format!(
                        "clndr_id = {DEFAULT_CALENDAR_ID}, the default calendar {DEFAULT_CALENDAR_NAME:?} (Monday to Friday 08:00-12:00 and 13:00-17:00)"
),
);
                push_compat_default_calendar(ct)
            };
            let pt = table(xer, "PROJECT").expect("checked above");
            add(pt, "clndr_id", vec![id.clone()]);
            id
        }
    };
    // Activities without a calendar column use the project's (P07, P09, N07-N09,
    // N11, N17, Q17-Q20, R15).
    if let Some(t) = table(xer, "TASK")
        && t.field("clndr_id").is_err()
    {
        add(t, "clndr_id", vec![project_calendar.clone(); t.rows.len()]);
        note("TASK", "clndr_id = the project's calendar".into());
    }
    // No root flag: the one WBS node without a parent in the file is the
    // project's root (P03-P09, N05, N07-N09, N11, N15-N17, Q17-Q20, R15).
    if let Some(t) = table(xer, "PROJWBS")
        && t.field("proj_node_flag").is_err()
        && let (Ok(id), Ok(parent)) = (t.field("wbs_id"), t.field("parent_wbs_id"))
    {
        let ids: Vec<String> = t.rows.iter().map(|row| row[id].clone()).collect();
        let top: Vec<bool> = t
.rows
.iter()
.map(|row| row[parent].is_empty() || !ids.contains(&row[parent]))
.collect();
        let one = top.iter().filter(|t| **t).count() == 1;
        let flags = top
.iter()
.map(|t| if *t && one { "Y" } else { "N" }.to_owned())
.collect();
        add(t, "proj_node_flag", flags);
        note(
            "PROJWBS",
            "proj_node_flag = Y on the one node without a parent".into(),
);
    }
    drop(note);
    let left_out = !filled.is_empty();

    // Values the standard behaviour reads its own way, in any file.
    let mut read: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut note = |table: &str, what: String| read.entry(table.to_owned()).or_default().push(what);
    // A blank scheduling option, project type or activity type, duration type, status or percent complete type:
    // before, "Expected explicit Y/N, got \"\"" and "unsupported \"\"" refused such a file). The standard reading of a
    // blank value is unverified, so the note says which were filled.
    // R10 rdunits8: a blank Duration Type takes the project's default one (PROJECT.def_duration_type) when the file has one: The 25.12 release
    // duration-types probes dt1 / dt3 / dt4 B1 came back DT_FixedRate / DT_FixedQty / DT_FixedDrtn = each project's default, 3 of 3.
    // (rdunits6 put this rule in project_import.rs, but this fill ran first and had already turned every blank into DT_FixedDUR2.)
    let default_duration_type = table(xer, "PROJECT").and_then(|t| {
        let i = t.field("def_duration_type").ok()?;
        let v = t.rows.first()?.get(i)?.trim().to_owned();
        matches!(v.as_str(), "DT_FixedDrtn" | "DT_FixedQty" | "DT_FixedRate" | "DT_FixedDUR2").then_some(v)
    });
    for (name, fields) in [
        ("SCHEDOPTIONS", "sched_outer_depend_type sched_open_critical_flag sched_use_expect_end_flag sched_retained_logic sched_progress_override sched_lag_early_start_flag sched_use_project_end_date_for_float sched_float_type sched_calendar_on_relationship_lag enable_multiple_longest_path_calc sched_setplantoforecast"),
        ("PROJECT", "project_flag critical_path_type"),
        ("TASK", "duration_type task_type status_code complete_pct_type"),
        ("TASKPRED", "pred_type"),
    ] {
        let Some(t) = table(xer, name) else { continue };
        for field in fields.split_whitespace() {
            let (Ok(i), Some((_, value))) = (t.field(field), constant(name).iter().find(|(f, _)| *f == field)) else { continue };
            let value = match (name, field, default_duration_type.as_deref()) {
                ("TASK", "duration_type", Some(default)) => default,
                _ => *value,
            };
            let mut n = 0;
            for row in &mut t.rows {
                if row[i].trim().is_empty() {
                    row[i] = value.to_owned();
                    n += 1;
                }
            }
            if n > 0 {
                note(name, format!("{field} blank in {n} rows, read as {value:?}, the value given to a file without the column (the reading of a blank value is unverified)"));
            }
        }
    }
    // the column wrote it so before, and its re-import was refused "Import requires exactly one project-root WBS"): the
    // one node without a parent in the file is the root, as for a file without the column.
    if let Some(t) = table(xer, "PROJWBS")
        && let (Ok(flag), Ok(id), Ok(parent)) = (t.field("proj_node_flag"), t.field("wbs_id"), t.field("parent_wbs_id"))
        && !t.rows.is_empty()
        && t.rows.iter().all(|row| row[flag].trim().is_empty())
    {
        let ids: std::collections::BTreeSet<String> = t.rows.iter().map(|row| row[id].clone()).collect();
        let top: Vec<bool> = t.rows.iter().map(|row| row[parent].is_empty() || !ids.contains(&row[parent])).collect();
        if top.iter().filter(|t| **t).count() == 1 {
            for (row, top) in t.rows.iter_mut().zip(top) {
                row[flag] = if top { "Y" } else { "N" }.to_owned();
            }
            note("PROJWBS", "proj_node_flag blank on every node, read as Y on the one node without a parent".into());
        }
    }
    if let Some(t) = table(xer, "PROJECT") {
        dates(
            t,
            // fcst_start_date too: SAM keeps the project's Forecast Start as written, and its document
            // check refused a date without a time.
            "plan_start_date last_recalc_date plan_end_date fcst_start_date",
            &mut note,
);
    }
    // A conversion factor of 0 is read as the standard (P02: month_hr_cnt 0 exported
    // as 172).
    if let Some(t) = table(xer, "CALENDAR") {
        for (field, value) in [
            ("day_hr_cnt", "8"),
            ("week_hr_cnt", "40"),
            ("month_hr_cnt", "172"),
            ("year_hr_cnt", "2000"),
        ] {
            let Ok(i) = t.field(field) else { continue };
            let mut n = 0;
            for row in &mut t.rows {
                if row[i].is_empty() || row[i].parse::<f64>().is_ok_and(|v| v == 0.0) {
                    row[i] = value.into();
                    n += 1;
                }
            }
            if n > 0 {
                note(
                    "CALENDAR",
                    format!("{field} 0 or blank in {n} rows, read as {value}"),
);
            }
        }
    }
    // A relationship type the standard behaviour does not have is read as finish to start (P07:
    // its FS and SS links all exported as PR_FS).
    if let Some(t) = table(xer, "TASKPRED")
        && let Ok(i) = t.field("pred_type")
    {
        let mut n = 0;
        for row in &mut t.rows {
            if !["PR_FS", "PR_SS", "PR_FF", "PR_SF"].contains(&row[i].as_str()) {
                row[i] = "PR_FS".into();
                n += 1;
            }
        }
        if n > 0 {
            note(
                "TASKPRED",
                format!("pred_type not a valid value in {n} rows, read as PR_FS"),
);
        }
    }
    let calendars: Vec<String> = {
        let ct = table(xer, "CALENDAR").expect("added above");
        match ct.field("clndr_id") {
            Ok(i) => ct.rows.iter().map(|row| row[i].clone()).collect(),
            Err(_) => vec![],
        }
    };
    if let Some(t) = table(xer, "TASK") {
        dates(
            t,
            "cstr_date cstr_date2 act_start_date act_end_date expect_end_date external_early_start_date external_late_end_date resume_date suspend_date",
            &mut note,
);
        let col = |t: &Table, f: &str| t.field(f).expect("filled above");
        let (kind, cal, status, start, end) = (
            col(t, "task_type"),
            col(t, "clndr_id"),
            col(t, "status_code"),
            col(t, "act_start_date"),
            col(t, "act_end_date"),
);
        let (mut kinds, mut cals, mut statuses, mut finished) = (0, 0, 0, 0);
        for row in &mut t.rows {
            // A type the standard behaviour does not have is read as a task (TT_StartMile in P03-P05,
            // N15, N16).
            if legacy_profile && ![
                "TT_Task",
                "TT_Rsrc",
                "TT_Mile",
                "TT_FinMile",
                "TT_LOE",
                "TT_WBS",
            ]
.contains(&row[kind].as_str())
            {
                row[kind] = "TT_Task".into();
                kinds += 1;
            }
            // A calendar the file does not have is read as the project's (P02:
            // every activity on calendar -1).
            if !calendars.contains(&row[cal]) {
                row[cal] = project_calendar.clone();
                cals += 1;
            }
            // An actual finish makes it complete (P07: nine activities marked
            // not started with an actual finish); the importer fills a missing
            // actual start back from it by the original duration.
            if !row[end].is_empty() && row[status] != "TK_Complete" {
                row[status] = "TK_Complete".into();
                finished += 1;
            }
            // Started or finished with no actual dates is read as not started
            // (P11, N17, Q20, whose files have none).
            if ["TK_Active", "TK_Complete"].contains(&row[status].as_str())
                && row[start].is_empty()
                && row[end].is_empty()
            {
                row[status] = "TK_NotStart".into();
                statuses += 1;
            }
        }
        if kinds > 0 {
            note(
                "TASK",
                format!("task_type not a valid value in {kinds} rows, read as TT_Task"),
);
        }
        if cals > 0 {
            note(
                "TASK",
                format!("clndr_id not in the file in {cals} rows, read as the project's calendar"),
);
        }
        if statuses > 0 {
            note(
                "TASK",
                format!(
                    "status_code started or finished without actual dates in {statuses} rows, read as TK_NotStart"
),
);
        }
        if finished > 0 {
            note(
                "TASK",
                format!(
                    "act_end_date given in {finished} rows not marked complete, read as TK_Complete"
),
);
        }
    }
    // Assignments with remaining units but no units per hour have no remaining
    // duration, and the standard behaviour takes an unfinished activity's remaining duration from
    // them (P07: S001, 160 units and no remain_qty_per_hr column, 160 h to 0).
    // Only activities all of whose assignments with units are like that.
    let no_rate: Option<BTreeMap<String, bool>> = table(xer, "TASKRSRC").and_then(|a| {
        let (task, qty) = (a.field("task_id").ok()?, a.field("remain_qty").ok()?);
        let rate = a.field("remain_qty_per_hr").ok();
        let mut by_task: BTreeMap<String, bool> = BTreeMap::new();
        for row in a.rows.iter().filter(|row| !row[qty].is_empty()) {
            let none = rate.is_none_or(|i| row[i].parse::<f64>().map_or(true, |v| v == 0.0));
            let units = row[qty].parse::<f64>().is_ok_and(|v| v > 0.0);
            let all = by_task.entry(row[task].clone()).or_insert(true);
            *all &= none && units;
        }
        Some(by_task)
    });
    if let (Some(no_rate), Some(t)) = (no_rate, table(xer, "TASK")) {
        let col = |f: &str| t.field(f).expect("filled above");
        let (id, status, remain) = (
            col("task_id"),
            col("status_code"),
            col("remain_drtn_hr_cnt"),
);
        let mut n = 0;
        for row in &mut t.rows {
            if row[status] != "TK_Complete"
                && no_rate.get(&row[id]) == Some(&true)
                && row[remain] != "0"
            {
                row[remain] = "0".into();
                n += 1;
            }
        }
        if n > 0 {
            note(
                "TASK",
                format!(
                    "remain_drtn_hr_cnt 0 in {n} rows, from assignments with units but no units per hour"
),
);
        }
    }
    drop(note);

    // A file that left out what the standard behaviour always writes came from another tool.
    // drops the columns and tables it does not know from it (TASK
    // constraint_type in P03-P05, N15, N16; dc_task_type and a second ERMHDR
    // header as a table in P08, N05; target_durn_hr_cnt and remain_durn_hr_cnt
    // in N07-N09, Q17-Q19, R15; P07's own columns). A complete file with an
    // extra column may come from a newer release, so that still blocks calculation.
    if left_out && legacy_profile {
        let mut dropped = vec![];
        for t in &mut xer.tables {
            if !REQUIRED.iter().any(|(name, _)| *name == t.name) {
                continue;
            }
            let keep: Vec<bool> = t.fields.iter().map(|f| compat_column(&t.name, f)).collect();
            if keep.iter().all(|k| *k) {
                continue;
            }
            for (f, k) in t.fields.iter().zip(&keep) {
                if !k {
                    dropped.push(format!("{}.{f}", t.name));
                }
            }
            t.fields = t
.fields
.iter()
.zip(&keep)
.filter(|(_, k)| **k)
.map(|(f, _)| f.clone())
.collect();
            for row in &mut t.rows {
                *row = row
.iter()
.zip(&keep)
.filter(|(_, k)| **k)
.map(|(v, _)| v.clone())
.collect();
            }
        }
        let tables: Vec<String> = xer
.tables
.iter()
.filter(|t| !COMPAT_TABLES.contains(&t.name.as_str()))
.map(|t| t.name.clone())
.collect();
        xer.tables.retain(|t| COMPAT_TABLES.contains(&t.name.as_str()));
        if !dropped.is_empty() {
            notes.push(format!(
                "Columns SAM does not have, ignored in a file written by another tool: {}",
                dropped.join(", ")
));
        }
        if !tables.is_empty() {
            notes.push(format!(
                "Tables SAM does not have, ignored: {}",
                tables.join(", ")
));
        }
    }
    for (table, what) in filled {
        let rule = if legacy_profile { "filled using the source loading rules" } else { "filled using SAM's import defaults" };
        notes.push(format!(
            "{table} left out by the file, {rule}: {}",
            what.join("; ")
));
    }
    for (table, what) in read {
        let rule = if legacy_profile { "read using the source loading rules" } else { "normalized by SAM" };
        notes.push(format!("{table} {rule}: {}", what.join("; ")));
    }
    Ok(())
}

/// A PROJECT.clndr_id the CALENDAR table lacks: `Some` with the file's only default-marked
/// calendar, if there is one. `None` when the calendar is there, or when the table has no
/// clndr_id column to tell (the calendar reading then refuses the file in words).
fn missing_project_calendar(calendars: &Table, id: &str) -> Option<Option<String>> {
    let key = calendars.field("clndr_id").ok()?;
    if calendars.rows.iter().any(|row| row[key] == id) {
        return None;
    }
    Some(only_marked_default(calendars))
}

/// The one calendar the file marks as default (default_flag Y), if exactly one is (P11).
fn only_marked_default(calendars: &Table) -> Option<String> {
    let (Ok(key), Ok(flag)) = (calendars.field("clndr_id"), calendars.field("default_flag")) else {
        return None;
    };
    let mut marked = calendars.rows.iter().filter(|row| row[flag] == "Y").map(|row| &row[key]);
    match (marked.next(), marked.next()) {
        (Some(id), None) if !id.is_empty() => Some(id.clone()),
        _ => None,
    }
}

/// Adds the standard database default calendar (see DEFAULT_CALENDAR_ID) to CALENDAR and returns its ID.
fn push_compat_default_calendar(ct: &mut Table) -> String {
    let mut row = vec![String::new(); ct.fields.len()];
    for (field, value) in [
        ("clndr_id", DEFAULT_CALENDAR_ID.to_owned()),
        ("clndr_name", DEFAULT_CALENDAR_NAME.to_owned()),
        ("clndr_data", default_calendar_data()),
        ("day_hr_cnt", "8".into()),
        ("week_hr_cnt", "40".into()),
        ("month_hr_cnt", "172".into()),
        ("year_hr_cnt", "2000".into()),
    ] {
        if let Ok(i) = ct.field(field) {
            row[i] = value;
        }
    }
    ct.rows.push(row);
    DEFAULT_CALENDAR_ID.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sam_xer_version_admission() {
        // 5.0 to 8.1: releases the standard import guide names.
        for v in [
            "5.0", "6.0", "6.0.0", "6.2", "7.0", "8.0", "8.1",
            "8.2.0", "8.3", "8.4", "12.0", "17.0", "19.12", "20.12", "21.12", "22.12", "22.12.0",
            "23.12", "24.1", "24.12", "25.12", "26.1", "26.11", "26.11.0", "1.0",
            "6.2.1", "19.12.0.0", "22.12.1", "25.12.0.0", "25.12.0.54843", "26.12", "27.1", "30.4", "40.12",
        ] {
            assert!(version(v).is_ok(), "{v}");
        }
        for v in ["0", "1", "4.0", "4.9", "5", "23.13", "24.0", "25.13", "100.1", "99.9", "41.1",
            "x", "22.", "25.12.00", "25.012", "+25.12", "19.12.0.x", "19.12..0"] {
            assert!(version(v).is_err(), "{v}");
        }
        assert!(stamp_notes("19.12").is_empty() && stamp_notes("8.2.0").is_empty() && stamp_notes("26.4").is_empty());
        assert!(stamp_notes("19.12.0.0").iter().any(|n| n.contains("read as release 19.12")));
        assert!(stamp_notes("26.12").iter().any(|n| n.contains("newer than any release")));
    }
    #[test]
    fn default_calendar_reads_as_two_shifts_on_weekdays() {
        let c = super::super::calendar::weekly(&default_calendar_data()).unwrap();
        assert_eq!(c.weekdays, vec![1, 2, 3, 4, 5]);
        assert_eq!(
            c.intervals,
            vec![
                ["08:00".to_owned(), "12:00".to_owned()],
                ["13:00".to_owned(), "17:00".to_owned()]
            ]
);
        assert!(c.weekday_intervals.is_empty() && c.exceptions.is_empty());
    }
}
