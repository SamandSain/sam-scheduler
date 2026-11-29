//! EXCHANGE-001 part 3: File > Import of an XER archive goes through the same preview as a plain XER, and the
//! retained original source is the unpacked XER. Written, not run; tested at the end of the whole build.
use sam_commands::{Command, Session};
use sam_exchange::{project_import::ImportContext, TextEncoding};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
static NEXT: AtomicUsize = AtomicUsize::new(0);
fn path(ext: &str) -> PathBuf {
    std::env::temp_dir().join(format!("sam-xer-zip-{}-{}.{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed), ext))
}
fn context() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}
fn source() -> Vec<u8> {
    let mut s = Session::new(sam_commands::new_document("ZIP-1", "Zipped import case", "2026-11-09 08:00").unwrap()).unwrap();
    for (id, hours) in [("A1000", 16), ("A1010", 24)] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: format!("Task {id}"), wbs: "ROOT".into(), duration_hours: hours }).unwrap();
    }
    s.execute(Command::Link { predecessor: "A1000".into(), successor: "A1010".into() }).unwrap();
    sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").unwrap().bytes
}

fn edit_source(stamp: &str, edit: impl FnOnce(&mut sam_exchange::XerDocument)) -> Vec<u8> {
    let mut xer = sam_exchange::XerDocument::parse(source(), TextEncoding::Utf8).unwrap();
    xer.header[1] = stamp.into();
    edit(&mut xer);
    let mut text = format!("{}\r\n", xer.header.join("\t"));
    for table in xer.tables {
        text.push_str(&format!("%T\t{}\r\n%F\t{}\r\n", table.name, table.fields.join("\t")));
        for row in table.rows {
            text.push_str(&format!("%R\t{}\r\n", row.join("\t")));
        }
    }
    text.push_str("%E\r\n");
    text.into_bytes()
}

#[test]
fn a_zipped_xer_previews_like_the_plain_file_and_retains_the_unpacked_source() {
    let xer = edit_source("25.12", |_| {});
    let (plain, zipped) = (path("xer"), path("zip"));
    std::fs::write(&plain, &xer).unwrap();
    std::fs::write(&zipped, sam_exchange::xer_zip::pack("plan.xer", &xer).unwrap()).unwrap();
    let a = sam_commands::preview_xer(&plain, TextEncoding::Windows1252, context()).unwrap();
    let b = sam_commands::preview_xer(&zipped, TextEncoding::Windows1252, context()).unwrap();
    assert_eq!(a.report.source_sha256, b.report.source_sha256);
    assert_eq!(b.report.source_version, "25.12");
    assert_eq!(a.report.source_bytes, xer.len());
    assert_eq!(a.report.activities, b.report.activities);
    assert_eq!(a.report.project_id, b.report.project_id);
    let original = sam_exchange::source_names::export(&b.document).unwrap().bytes;
    assert_eq!(original, xer, "the retained source is the unpacked XER, byte for byte");
    let multi = sam_commands::preview_workspace_xer(&zipped, TextEncoding::Windows1252, context()).unwrap();
    assert_eq!(multi.len(), 1);
    for p in [plain, zipped] {
        let _ = std::fs::remove_file(p);
    }
}

#[test]
fn modern_projection_discloses_tolerances_and_keeps_future_data() {
    use sam_exchange::project_import::preview;
    let raw = edit_source("26.11", |xer| {
        let task = xer.tables.iter_mut().find(|t| t.name == "TASK").unwrap();
        let kind = task.field("task_type").unwrap();
        let duration = task.field("target_drtn_hr_cnt").unwrap();
        task.rows[0][kind] = "TT_Rsrc".into();
        task.rows[0][duration] = "125.916666666667".into();
        let relationships = xer.tables.iter_mut().find(|t| t.name == "TASKPRED").unwrap();
        let lag = relationships.field("lag_hr_cnt").unwrap();
        relationships.rows[0][lag].clear();
        xer.tables.push(sam_exchange::Table {
            name: "FUTURE_SOURCE_TABLE".into(),
            fields: vec!["id".into()],
            rows: vec![vec!["opaque".into()]],
        });
    });
    let project = preview(raw.clone(), TextEncoding::Utf8, context()).unwrap();
    let document = project.document;
    assert_eq!(document.source_xer.unwrap().bytes, raw);
    assert_eq!(document.input.activities[0].activity_type, "resource_dependent");
    assert_eq!(document.input.activities[0].duration_hours.minutes(), 7555);
    assert_eq!(document.input.relationships[0].lag_hours.minutes(), 0);
    assert_eq!(project.report.source_version, "26.11");
    assert_eq!(project.report.archived_tables["FUTURE_SOURCE_TABLE"], 1);
    for note in ["rounded 1 value", "read 1 blank lag", "Resource Dependent"] {
        assert!(project.report.notes.iter().any(|line| line.contains(note)), "{note}");
    }
    assert!(project.report.calculation_blockers.iter().any(|line| line.contains("FUTURE_SOURCE_TABLE")));
}

#[test]
fn out_of_window_stamps_are_refused_and_newer_releases_patch_stamps_and_off_minute_durations_open_with_notes() {
    use sam_exchange::project_import::preview_source;
    for stamp in ["4.0", "24.0", "25.13"] {
        let raw = edit_source(stamp, |_| {});
        let error = preview_source(raw, TextEncoding::Utf8, context()).err().unwrap();
        assert!(error.contains("XER version"), "{error}");
    }
    // and build numbers open, each with its note; refused before.
    for (stamp, note) in [("26.12", "newer than any release"), ("25.12.1", "read as release 25.12"), ("19.12.0.0", "read as release 19.12")] {
        let raw = edit_source(stamp, |_| {});
        let project = preview_source(raw.clone(), TextEncoding::Utf8, context()).unwrap();
        assert!(project.report.notes.iter().any(|line| line.contains(note)), "{stamp}: {:?}", project.report.notes);
        assert_eq!(project.document.source_xer.unwrap().bytes, raw);
    }
    // later) read with the same rules and the unverified-release note; refused before.
    for stamp in ["6.0.0", "6.2", "7.0", "8.0"] {
        let raw = edit_source(stamp, |_| {});
        let project = preview_source(raw.clone(), TextEncoding::Utf8, context()).unwrap();
        assert_eq!(project.report.source_version, stamp);
        assert!(!project.report.notes.iter().any(|note| note.contains(&format!("XER version {stamp}")) && note.contains("unverified")), "{stamp}");
        assert_eq!(project.document.source_xer.unwrap().bytes, raw);
    }
    let raw = edit_source("24.12", |xer| {
        let task = xer.tables.iter_mut().find(|t| t.name == "TASK").unwrap();
        let duration = task.field("target_drtn_hr_cnt").unwrap();
        task.rows[0][duration] = "8.01".into();
    });
    // 8.01 h is 480.6 minutes: read as 481 with a note, the file keeping 8.01.
    let project = preview_source(raw, TextEncoding::Utf8, context()).unwrap();
    assert_eq!(project.document.input.activities[0].duration_hours.minutes(), 481);
    assert!(project.report.notes.iter().any(|line| line.starts_with("TASK.target_drtn_hr_cnt: read 1 value(s) finer than a whole minute")), "{:?}", project.report.notes);
}

/// A PROJECT.clndr_id the file lacks takes the file's only default-marked calendar, otherwise
/// The standard database default calendar.
#[test]
fn missing_project_calendar_uses_only_one_marked_default() {
    use sam_exchange::project_import::preview_source;
    for mark_default in [true, false] {
        let raw = edit_source("25.12", |xer| {
            let project = xer.tables.iter_mut().find(|t| t.name == "PROJECT").unwrap();
            let column = project.field("clndr_id").unwrap();
            project.rows[0][column] = "99999".into();
            let calendar = xer.tables.iter_mut().find(|t| t.name == "CALENDAR").unwrap();
            let flag = match calendar.field("default_flag") {
                Ok(index) => index,
                Err(_) => {
                    calendar.fields.push("default_flag".into());
                    for row in &mut calendar.rows {
                        row.push(String::new());
                    }
                    calendar.fields.len() - 1
                }
            };
            for (index, row) in calendar.rows.iter_mut().enumerate() {
                row[flag] = if index == 0 && mark_default { "Y" } else { "N" }.into();
            }
        });
        let project = preview_source(raw.clone(), TextEncoding::Utf8, context()).unwrap();
        assert!(project.report.notes.iter().any(|note| note.contains("calendar \"99999\" is missing")));
        let calendar = &project.document.input.calendar.id;
        if mark_default {
            assert!(!calendar.contains("compat-default"), "{calendar}");
        } else {
            // for a file that names no project calendar.
            assert_eq!(calendar, "Calendar source-default: Standard 5 Day Workweek"); // r19: neutral calendar ID (bc297007c)
            assert!(project.report.notes.iter().any(|note| note.contains("marks no single default calendar")));
        }
        // The retained source keeps the file's own PROJECT.clndr_id.
        assert_eq!(project.document.source_xer.unwrap().bytes, raw);
    }
}

#[test]
fn a_damaged_archive_is_refused_not_read_as_text() {
    let file = path("zip");
    let mut zipped = sam_exchange::xer_zip::pack("plan.xer", &source()).unwrap();
    zipped.truncate(zipped.len() / 2);
    std::fs::write(&file, zipped).unwrap();
    assert!(sam_commands::preview_xer(&file, TextEncoding::Windows1252, context()).is_err());
    let _ = std::fs::remove_file(file);
}

#[test]
fn a_plain_file_over_the_semantic_limit_is_refused() {
    let file = path("xer");
    std::fs::write(&file, vec![b'x'; sam_exchange::project_import::MAX_SOURCE_BYTES + 10]).unwrap();
    let error = match sam_commands::preview_xer(&file, TextEncoding::Windows1252, context()) {
        Ok(_) => panic!("an oversize plain file must be refused"),
        Err(error) => error,
    };
    assert!(error.contains(&format!("{} MiB", sam_exchange::project_import::MAX_SOURCE_MIB)), "{error}");
    let _ = std::fs::remove_file(file);
}
