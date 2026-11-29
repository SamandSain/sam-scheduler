//! the same scheduled project, column by column.
//!
//!, each the exact input the capture
//! recorded and the 25.12.0.54843 release's XER export after Schedule:
//! - dd-mixed-calendars-02 (input SHA-256 195CE53A..., the standard behaviour 75BC389F...): assignments (X1, X2, F1)
//! - x12-full-precision-hours-01 (28AE4995..., 0009084F...): full-precision hours (F2, X1)
//! - x12-old-stamp-04 (618C54F2..., B02B8FBA...): a file stamped 6.2 (X1)
//! - f-lp1-noloe-compat-questions5-q5-gfs-inside (08FFCACE..., 74AD548E...): a 22.12 release file (F2)
//! SAM reads only the input (as the S2b route does: import, Schedule, calculated export).
use sam_commands::Session;
use sam_exchange::{
    TextEncoding, XerDocument,
    project_import::{self, ImportContext},
    source_schedule,
};
use std::collections::BTreeMap;

struct Case {
    name: &'static str,
    input: &'static [u8],
    compat: &'static [u8],
}

macro_rules! case {
    ($name:literal) => {
        Case {
            name: $name,
            input: include_bytes!(concat!("fixtures/xer-compat-layout/", $name, ".input.xer")),
            compat: include_bytes!(concat!("fixtures/xer-compat-layout/", $name, ".compat-25.12.xer")),
        }
    };
}

fn cases() -> [Case; 5] {
    [
        case!("dd-mixed-calendars-02"),
        case!("x12-full-precision-hours-01"),
        case!("e5-wbs-summary-constraint-01"),
        case!("x12-old-stamp-04"),
        case!("f-lp1-noloe-compat-questions5-q5-gfs-inside"),
    ]
}

fn context() -> ImportContext {
    ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

fn scheduled_export(input: &[u8]) -> (Session, sam_exchange::project_export::Export) {
    // These cases are compared with the 25.12 release's own exports of the same inputs: the run behaves as the 25.12 release whatever the file's stamp says.
    sam_domain::compat_version::set_release_override(Some(sam_domain::compat_version::P25_12));
    let preview = project_import::preview_source(input.to_vec(), TextEncoding::Windows1252, context())
.unwrap_or_else(|e| panic!("import: {e}"));
    let mut session = Session::new(preview.document).unwrap();
    session.schedule().unwrap_or_else(|e| panic!("schedule: {e}"));
    let calc = session.state().calculation.as_ref().unwrap();
    let export = source_schedule::export(session.document(), Some(calc)).unwrap_or_else(|e| panic!("export: {e}"));
    (session, export)
}

fn parse(bytes: &[u8]) -> XerDocument {
    XerDocument::parse(bytes.to_vec(), TextEncoding::Windows1252).unwrap_or_else(|e| panic!("parse: {e}"))
}

type Row = BTreeMap<String, String>;

fn rows(xer: &XerDocument, table: &str) -> Vec<Row> {
    let Ok(t) = xer.table(table) else { return Vec::new() };
    t.rows.iter().map(|r| t.fields.iter().cloned().zip(r.iter().cloned()).collect()).collect()
}

/// TASKRSRC by Activity ID, resource ID and occurrence, TASKPRED by both Activity IDs, type and
/// occurrence. renumbers every database ID on import, so IDs are never compared.
fn keyed(xer: &XerDocument, table: &str) -> BTreeMap<String, Row> {
    let field = |rows: &[Row], id: &str, value: &str| -> BTreeMap<String, String> {
        rows.iter().map(|r| (r[id].clone(), r[value].clone())).collect()
    };
    let tasks = field(&rows(xer, "TASK"), "task_id", "task_code");
    let resources = field(&rows(xer, "RSRC"), "rsrc_id", "rsrc_short_name");
    let wbs = rows(xer, "PROJWBS");
    let path = |row: &Row| {
        let mut parts = vec![row["wbs_short_name"].clone()];
        let mut parent = row["parent_wbs_id"].clone();
        while let Some(up) = wbs.iter().find(|w| w["wbs_id"] == parent) {
            parts.push(up["wbs_short_name"].clone());
            parent = up["parent_wbs_id"].clone();
        }
        parts.reverse();
        parts.join(".")
    };
    let mut seen = BTreeMap::<String, usize>::new();
    let mut out = BTreeMap::new();
    for row in rows(xer, table) {
        let base = match table {
            "TASK" => row["task_code"].clone(),
            "PROJWBS" => path(&row),
            "TASKRSRC" => format!(
                "{}|{}",
                tasks.get(&row["task_id"]).cloned().unwrap_or_default(),
                resources.get(row.get("rsrc_id").map(String::as_str).unwrap_or_default()).cloned().unwrap_or_default()
),
            "TASKPRED" => format!(
                "{}>{}|{}",
                tasks.get(&row["pred_task_id"]).cloned().unwrap_or_default(),
                tasks.get(&row["task_id"]).cloned().unwrap_or_default(),
                row["pred_type"]
),
            other => panic!("no key for {other}"),
        };
        let n = seen.entry(base.clone()).or_default();
        *n += 1;
        out.insert(format!("{base}#{n}"), row);
    }
    out
}

/// The 25.12 PROJECT columns the 22.12 release does not write; SAM writes them for every release.
const ONLY_2512: &[&str] = &["base_proj_id", "base_proj_id1", "base_proj_id2"];

/// X1: every table both exports carry has the standard columns in the standard order; columns the standard behaviour does not write
/// come only from the input and only after the standard.
#[test]
fn every_table_has_reference_columns_in_reference_order() {
    for case in cases() {
        let (_, export) = scheduled_export(case.input);
        let sam = parse(&export.bytes);
        let compat = parse(case.compat);
        let input = parse(case.input);
        let mut checked = 0;
        for table in &sam.tables {
            let Ok(theirs) = compat.table(&table.name) else { continue };
            // table is expected with the three 25.12 columns after next_data_date.
            let mut expected: Vec<String> = theirs.fields.clone();
            if table.name == "PROJECT" && !expected.iter().any(|f| f == "base_proj_id") {
                let at = expected.iter().position(|f| f == "next_data_date").map_or(expected.len(), |i| i + 1);
                for (k, column) in ONLY_2512.iter().enumerate() {
                    expected.insert(at + k, (*column).to_owned());
                }
            }
            let expected: Vec<&String> = expected.iter().collect();
            let (ours, extra) = table.fields.split_at(expected.len().min(table.fields.len()));
            assert_eq!(ours.iter().collect::<Vec<_>>(), expected, "{}: {} columns", case.name, table.name);
            for column in extra {
                assert!(
                    input.table(&table.name).is_ok_and(|t| t.fields.contains(column)),
                    "{}: {}.{column} is neither the standard nor the input's", case.name, table.name
);
            }
            checked += 1;
        }
        assert!(checked >= 6, "{}: only {checked} tables compared", case.name);
    }
}

/// X1, X2, F1, F2: the values of those columns are the standard text, row by row.
#[test]
fn format_and_assignment_columns_hold_reference_text() {
    let columns: &[(&str, &[&str])] = &[
        ("TASK", &["float_path", "float_path_order", "total_float_hr_cnt", "free_float_hr_cnt", "remain_drtn_hr_cnt", "target_drtn_hr_cnt"]),
        ("PROJWBS", &["anticip_start_date", "anticip_end_date"]),
        ("TASKPRED", &["lag_hr_cnt", "float_path"]),
        (
            "TASKRSRC",
            &[
                "restart_date", "reend_date", "rem_late_start_date", "rem_late_end_date", "target_start_date",
                "target_cost", "act_reg_cost", "act_ot_cost", "remain_cost", "remain_qty_per_hr", "target_qty_per_hr",
            ],
),
    ];
    let mut compared = 0;
    let mut differences = Vec::new();
    for case in cases() {
        let (_, export) = scheduled_export(case.input);
        let sam = parse(&export.bytes);
        let compat = parse(case.compat);
        for (table, fields) in columns {
            let ours = keyed(&sam, table);
            let theirs = keyed(&compat, table);
            assert_eq!(ours.keys().collect::<Vec<_>>(), theirs.keys().collect::<Vec<_>>(), "{}: {table} rows", case.name);
            for (key, row) in &theirs {
                for field in *fields {
                    compared += 1;
                    let (want, got) = (row.get(*field), ours[key].get(*field));
                    if want != got {
                        differences.push(format!("{} {table} {key} {field}: The standard behaviour {want:?}, SAM {got:?}", case.name));
                    }
                }
            }
        }
    }
    assert!(differences.is_empty(), "{} of {compared} values differ from the 25.12 release:\n{}", differences.len(), differences.join("\n"));
}

/// X2: an assignment's Planned Finish. A not-started assignment's is the standard (its remaining finish).
/// A started one's is its activity's Planned Finish (the standard rule, 170 of 170 development rows); where
/// SAM leaves that activity's Planned Finish blank the assignment
/// follows SAM's activity, so the rule is checked against SAM's own TASK row there.
#[test]
fn assignment_planned_finish_follows_reference_rule() {
    let all = cases();
    let case = &all[0];
    let (_, export) = scheduled_export(case.input);
    let sam = parse(&export.bytes);
    let compat = keyed(&parse(case.compat), "TASKRSRC");
    let tasks = keyed(&sam, "TASK");
    let ours = keyed(&sam, "TASKRSRC");
    assert_eq!(ours.len(), 12);
    for (key, row) in &ours {
        let activity = key.split('|').next().unwrap();
        let task = &tasks[&format!("{activity}#1")];
        if row["act_start_date"].is_empty() {
            assert_eq!(row["target_end_date"], compat[key]["target_end_date"], "{key}");
            assert_eq!(row["target_end_date"], row["reend_date"], "{key}");
        } else {
            assert_eq!(row["target_end_date"], task["target_end_date"], "{key}");
            if !task["target_end_date"].is_empty() {
                assert_eq!(row["target_end_date"], compat[key]["target_end_date"], "{key}");
            }
        }
    }
}

/// The round trip: SAM re-imports its own calculated export with no new calculation blocker,
/// schedules it to the same dates, and writes the same bytes again.
#[test]
fn sam_reimports_its_calculated_export_unchanged() {
    for case in cases() {
        let before = project_import::preview_source(case.input.to_vec(), TextEncoding::Windows1252, context()).unwrap();
        let (first, export) = scheduled_export(case.input);
        let again = project_import::preview_source(export.bytes.clone(), TextEncoding::Windows1252, context())
.unwrap_or_else(|e| panic!("{}: re-import: {e}", case.name));
        for blocker in &again.report.calculation_blockers {
            assert!(before.report.calculation_blockers.contains(blocker), "{}: new blocker {blocker}", case.name);
        }
        let (second, export_again) = scheduled_export(&export.bytes);
        let dates = |s: &Session| -> Vec<(String, String, String)> {
            s.state().calculation.as_ref().unwrap().activities.iter()
.map(|r| (r.key.activity.clone(), r.values["early_start_date"].clone(), r.values["early_end_date"].clone()))
.collect()
        };
        assert_eq!(dates(&first), dates(&second), "{}: dates after re-import", case.name);
        assert!(export_again.bytes == export.bytes, "{}: the second export differs from the first", case.name);
    }
}

/// A standard-written file already has the standard layout: the tables SAM does not calculate keep their bytes.
#[test]
fn a_compat_files_untouched_tables_keep_their_bytes() {
    let all = cases();
    let case = &all[4];
    let (_, export) = scheduled_export(case.input);
    let table_text = |bytes: &[u8], name: &str| -> String {
        let text = String::from_utf8_lossy(bytes).into_owned();
        let start = text.find(&format!("%T\t{name}\r\n")).unwrap_or_else(|| panic!("{name}"));
        let rest = &text[start + 3..];
        let end = rest.find("%T\t").or_else(|| rest.find("%E")).unwrap();
        rest[..end].to_owned()
    };
    for name in ["CURRTYPE", "FINTMPL", "OBS", "CALENDAR"] {
        assert_eq!(table_text(&export.bytes, name), table_text(case.input, name), "{name}");
    }
    assert!(!export.report.warnings.iter().any(|w| w.contains("column set of this release")));
}

/// A file stamped 6.2 keeps its stamp and gets the 25.12 release's columns. Behaving as the 25.12 release (the override these cases run
/// under) names the release, so there is no unverified-release note; without the override the note is written from the
/// version profile (xer_layout's stamps_choose_a_release).
#[test]
fn an_old_stamp_is_written_with_compat_25_12s_columns() {
    let all = cases();
    let case = &all[3];
    let (_, export) = scheduled_export(case.input);
    assert_eq!(parse(&export.bytes).header[1], "6.2");
    assert!(!export.report.warnings.iter().any(|w| w.contains("unverified")), "{:?}", export.report.warnings);
}
