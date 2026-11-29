//! Exact values and unchanged records through XER import and the source-preserving exports.
use sam_commands::{Command, Session};
use sam_domain::schedule::Hours;
use sam_exchange::{
    TextEncoding, XerDocument,
    project_import::{self, ImportContext},
};

#[path = "support/header_date.rs"]
mod header_date;

fn context() -> ImportContext {
    ImportContext {
        automatic_scheduling: false,
        level_during_scheduling: false,
        recalculate_assignment_costs: false,
        admin_use_assigned_calendar_conversions: true,
    }
}

/// A standard-shaped XER from the native writer, with SAM's own calculated columns blanked as an
/// unscheduled export has them.
fn source() -> Vec<u8> {
    let d = sam_commands::new_document("PREC-1", "Precision case", "2026-11-09 08:00").unwrap();
    let mut s = Session::new(d).unwrap();
    for (id, hours) in [("A1000", 16), ("A1010", 24)] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: format!("Task {id}"), wbs: "ROOT".into(), duration_hours: hours }).unwrap();
    }
    s.execute(Command::Link { predecessor: "A1000".into(), successor: "A1010".into() }).unwrap();
    let mut bytes = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").unwrap().bytes;
    for f in ["early_start_date", "early_end_date", "late_start_date", "late_end_date", "total_float_hr_cnt", "free_float_hr_cnt"] {
        bytes = alter(bytes, "TASK", f, "");
    }
    bytes
}

fn alter(bytes: Vec<u8>, table: &str, field: &str, value: &str) -> Vec<u8> {
    let mut x = XerDocument::parse(bytes, TextEncoding::Windows1252).unwrap();
    let t = x.tables.iter_mut().find(|t| t.name == table).unwrap();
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
    t.rows[0][col] = value.into();
    serialize(x)
}

fn serialize(x: XerDocument) -> Vec<u8> {
    let mut text = x.header.join("\t");
    text.push_str("\r\n");
    for t in x.tables {
        text += &format!("%T\t{}\r\n%F\t{}\r\n", t.name, t.fields.join("\t"));
        for row in t.rows {
            text += &format!("%R\t{}\r\n", row.join("\t"));
        }
    }
    text.push_str("%E\r\n");
    text.into_bytes()
}

/// Adds records SAM does not model: a resource assignment on the first task and a user-field value.
fn with_unmodelled_records(bytes: Vec<u8>) -> Vec<u8> {
    let x = XerDocument::parse(bytes.clone(), TextEncoding::Windows1252).unwrap();
    let task = x.table("TASK").unwrap();
    let id = task.rows[0][task.field("task_id").unwrap()].clone();
    let text = String::from_utf8(bytes).unwrap();
    let extra = format!(
        "%T\tTASKRSRC\r\n%F\ttaskrsrc_id\ttask_id\trsrc_id\ttarget_qty\ttarget_cost\r\n%R\t1\t{id}\t1\t16\t800.0000\r\n"
);
    text.replace("%E\r\n", &(extra + "%E\r\n")).into_bytes()
}

fn preview(bytes: &[u8]) -> Result<project_import::Preview, String> {
    project_import::preview(bytes.to_vec(), TextEncoding::Windows1252, context())
}

fn records(bytes: &[u8]) -> Vec<String> {
    String::from_utf8(header_date::undated(bytes)).unwrap().split("\r\n").map(str::to_owned).collect()
}

#[test]
fn hour_counts_import_only_as_exact_whole_minutes() {
    let cells = [("TASK", "target_drtn_hr_cnt"), ("TASK", "remain_drtn_hr_cnt"), ("TASKPRED", "lag_hr_cnt"), ("CALENDAR", "day_hr_cnt")];
    for (table, field) in cells {
        // Since X12, XER hour fields within 0.0001 minute of a whole minute are admitted and reported as
        // rounded; anything farther is refused.
        let admitted: &[(&str, i64)] = if table == "CALENDAR" { &[("8.000000", 480), ("8.", 480)] } else { &[("8.000000", 480), ("41.5", 2490), ("0.016667", 1), ("0.016666", 1), ("0.0166667", 1), ("8.", 480)] };
        for &(text, minutes) in admitted {
            let mut bytes = source();
            if field == "remain_drtn_hr_cnt" {
                bytes = alter(bytes, "TASK", "target_drtn_hr_cnt", text);
            }
            let bytes = alter(bytes, table, field, text);
            let doc = preview(&bytes).unwrap_or_else(|e| panic!("{field} {text}: {e}")).document;
            if field == "target_drtn_hr_cnt" {
                assert_eq!(i64::from(doc.input.activities[0].duration_hours.minutes()), minutes);
            }
            if field == "lag_hr_cnt" {
                assert_eq!(i64::from(doc.input.relationships[0].lag_hours.minutes()), minutes);
            }
            // The exact retained bytes come back, whatever the spelling.
            assert_eq!(sam_exchange::source_names::export(&doc).unwrap().bytes, bytes, "{field} {text}");
        }
        // or lag is read to the nearest minute and a note names the field (the original file keeps the exact value). A
        // calendar's hours per day and text that is not a plain decimal are still refused.
        for text in ["0.01666", "8.33333", "0.01"] {
            let mut bytes = source();
            if field == "remain_drtn_hr_cnt" {
                bytes = alter(bytes, "TASK", "target_drtn_hr_cnt", text);
            }
            match preview(&alter(bytes, table, field, text)) {
                Ok(read) if table != "CALENDAR" => assert!(read.report.notes.iter().any(|n| n.contains("finer than a whole minute")), "{field} {text}: {:?}", read.report.notes),
                Ok(_) => {} // a calendar's hours per day open the file too (nearest-minute reading, no refusal)
                Err(err) => assert!(table == "CALENDAR" && err.contains("minute"), "{field} {text}: {err}"),
            }
        }
        for text in ["1e1"] {
            let mut bytes = source();
            if field == "remain_drtn_hr_cnt" {
                bytes = alter(bytes, "TASK", "target_drtn_hr_cnt", text);
            }
            match preview(&alter(bytes, table, field, text)) {
                // End round: a calendar the standard reading would not take no longer refuses the file; it opens on
                // The standard default calendar and a note names the calendar and the cause.
                Ok(read) if table == "CALENDAR" => assert!(read.report.notes.iter().any(|n| n.contains("could not be read") && n.contains("minute")), "{field} {text}: {:?}", read.report.notes),
                Ok(_) => panic!("{field} {text} was admitted"),
                Err(err) => assert!(err.contains("minute"), "{field} {text}: {err}"),
            }
        }
    }
}

#[test]
fn rounding_refusal_names_the_cell_and_the_value_compat_would_write() {
    // Within SAM's 0.0001-minute tolerance the value is rounded and Preview names the cell and the rounding (X12).
    let admitted = preview(&alter(source(), "TASK", "target_drtn_hr_cnt", "0.016666")).unwrap();
    assert_eq!(admitted.document.input.activities[0].duration_hours.minutes(), 1);
    assert!(admitted.report.notes.iter().any(|n| n.starts_with("TASK.target_drtn_hr_cnt") && n.contains("0.016666 h to 1 min")), "{:?}", admitted.report.notes);
    // Beyond it the value is read to the nearest minute and the note names the cell.
    let coarse = preview(&alter(source(), "TASK", "target_drtn_hr_cnt", "0.01666")).unwrap();
    assert!(coarse.report.notes.iter().any(|n| n.starts_with("TASK.target_drtn_hr_cnt: read ") && n.contains("finer than a whole minute")), "{:?}", coarse.report.notes);
}

#[test]
fn unmodelled_records_stay_byte_equal_through_unchanged_and_modelled_edit_exports() {
    let bytes = with_unmodelled_records(source());
    let doc = preview(&bytes).unwrap().document;
    assert_eq!(sam_exchange::source_names::export(&doc).unwrap().bytes, bytes);
    assert!(header_date::same_but_date(&sam_exchange::source_schedule::export(&doc, None).unwrap().bytes, &bytes));

    // Editing the link lag changes that one TASKPRED cell and no other record.
    let mut edited = doc.clone();
    edited.input.relationships[0].lag_hours = sam_domain::schedule::SignedHours::from_minutes(90);
    let out = sam_exchange::source_schedule::export(&edited, None).unwrap().bytes;
    let (before, after) = (records(&bytes), records(&out));
    assert_eq!(before.len(), after.len());
    let changed: Vec<_> = before.iter().zip(&after).filter(|(a, b)| a != b).collect();
    assert_eq!(changed.len(), 1, "{changed:?}");
    assert!(changed[0].0.starts_with("%R") && changed[0].1.ends_with("\tPR_FS\t1.5"), "{changed:?}");
}

#[test]
fn edited_xer_relationship_writes_only_the_type_and_signed_lag_cells() {
    let milestone = alter(source(), "TASK", "task_type", "TT_Mile");
    let milestone = alter(milestone, "TASK", "target_drtn_hr_cnt", "0");
    let milestone = alter(milestone, "TASK", "remain_drtn_hr_cnt", "0");
    let bytes = milestone;
    let original = preview(&bytes).unwrap().document;
    assert_eq!(original.input.activities[0].activity_type, "start_milestone");
    for kind in ["FS", "SS", "FF", "SF"] {
        let mut doc = original.clone();
        doc.input.relationships[0].relationship_type = kind.into();
        doc.input.relationships[0].lag_hours = sam_domain::schedule::SignedHours::from_minutes(-90);
        let written = sam_exchange::source_schedule::export(&doc, None).unwrap().bytes;
        let (before, after) = (records(&bytes), records(&written));
        assert_eq!(before.len(), after.len());
        let changed: Vec<_> = before.iter().zip(&after).filter(|(a, b)| a != b).collect();
        assert_eq!(changed.len(), 1, "{changed:?}");
        assert!(changed[0].1.ends_with(&format!("\tPR_{kind}\t-1.5")));
        let reopened = preview(&written).unwrap().document;
        let link = &reopened.input.relationships[0];
        assert_eq!((link.relationship_type.as_str(), link.lag_hours.minutes()), (kind, -90));
    }
}

#[test]
fn duration_edit_on_an_activity_with_source_assignments_is_refused_and_writes_nothing() {
    let bytes = with_unmodelled_records(source());
    let doc = preview(&bytes).unwrap().document;
    let mut edited = doc.clone();
    edited.input.activities[0].duration_hours = Hours::from_minutes(edited.input.activities[0].duration_hours.minutes() + 90);
    let err = sam_exchange::source_schedule::export(&edited, None).err().expect("assigned duration edit must be refused");
    assert!(err.contains("resource assignments") && err.contains("nothing was written"), "{err}");
    // The other activity has no assignment, so its duration edit still exports and changes only its two cells.
    let mut other = doc.clone();
    other.input.activities[1].duration_hours = Hours::from_minutes(other.input.activities[1].duration_hours.minutes() + 90);
    let out = sam_exchange::source_schedule::export(&other, None).unwrap().bytes;
    let changed = records(&bytes).iter().zip(records(&out)).filter(|(a, b)| *a != b).count();
    assert_eq!(changed, 1);
    // The retained source is intact after the refusal.
    assert_eq!(edited.source_xer.as_ref().unwrap().bytes, bytes);
}
