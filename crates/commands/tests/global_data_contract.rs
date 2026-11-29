//! does (default action Keep Existing; Update Existing takes the file's; Do Not Import takes none of the file's).
//! Written, not run; tested at the end of the whole build.
use sam_commands::{Command, Session};
use sam_exchange::{
    project_import::{preview, with_global_data, GlobalAction, GlobalData, ImportContext},
    TextEncoding,
};
fn context() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}
fn week(from: &str) -> String {
    let day = |n: u32| {
        if (2..=6).contains(&n) {
            format!("(0||{n}()((0||0(s|{from}|f|12:00)())(0||1(s|13:00|f|17:00)())))")
        } else {
            format!("(0||{n}()())")
        }
    };
    let days: String = (1..=7).map(day).collect();
    format!("(0||CalendarData()((0||DaysOfWeek()({days}))(0||Exceptions()())))")
}
/// A one-project XER whose project calendar is a Global calendar named `name` with a 07:00 start.
fn source(name: &str) -> Vec<u8> {
    let mut s = Session::new(sam_commands::new_document("TMPL-1", "Global data case", "2026-11-09 08:00").unwrap()).unwrap();
    for (id, hours) in [("A1000", 16), ("A1010", 24)] {
        s.execute(Command::UpsertActivity { previous_id: None, id: id.into(), name: format!("Task {id}"), wbs: "ROOT".into(), duration_hours: hours }).unwrap();
    }
    s.execute(Command::Link { predecessor: "A1000".into(), successor: "A1010".into() }).unwrap();
    let bytes = sam_exchange::project_export::export(s.document(), "2026-11-07", "CAD").unwrap().bytes;
    let mut xer = sam_exchange::XerDocument::parse(bytes, TextEncoding::Utf8).unwrap();
    let t = xer.tables.iter_mut().find(|t| t.name == "CALENDAR").unwrap();
    let (n, k, d) = (t.field("clndr_name").unwrap(), t.field("clndr_type").unwrap(), t.field("clndr_data").unwrap());
    for row in &mut t.rows {
        row[n] = name.into();
        row[k] = "CA_Base".into();
        row[d] = week("07:00");
    }
    if xer.table("CURRTYPE").is_err() {
        let fields = "curr_id decimal_digit_cnt curr_symbol decimal_symbol digit_group_symbol pos_curr_fmt_type neg_curr_fmt_type curr_type curr_short_name group_digit_cnt base_exch_rate";
        let rows = ["1|0|$|.|,|#1.1|(#1.1)|US Dollar|USD|3|1", "2|0|Z|.|,|#1.1|(#1.1)|Zed|ZED|3|2"];
        xer.tables.push(sam_exchange::Table {
            name: "CURRTYPE".into(),
            fields: fields.split(' ').map(String::from).collect(),
            rows: rows.iter().map(|r| r.split('|').map(String::from).collect()).collect(),
        });
    }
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
fn first_shift(p: &sam_exchange::project_import::Preview) -> String {
    let c = &p.document.input.calendar;
    c.weekday_intervals.values().next().unwrap_or(&c.work_intervals)[0][0].clone()
}

#[test]
fn a_same_name_global_calendar_is_reused_by_default() {
    let raw = source("Standard 5 Day Workweek");
    let alone = preview(raw.clone(), TextEncoding::Utf8, context()).unwrap();
    assert_eq!(first_shift(&alone), "07:00");
    assert!(alone.report.global_data.is_empty(), "no database supplied: nothing is matched");
    let db = GlobalData::compat_new_database();
    let reused = with_global_data(&db, || preview(raw, TextEncoding::Utf8, context())).unwrap();
    assert_eq!(first_shift(&reused), "08:00", "the database's own calendar, not the file's");
    let use_ = &reused.report.global_data[0];
    assert_eq!((use_.kind.as_str(), use_.key.as_str(), use_.outcome.as_str(), use_.differs), ("calendar", "Standard 5 Day Workweek", "reused existing", true));
    assert!(reused.report.notes.iter().any(|n| n.contains("Standard 5 Day Workweek") && n.contains("Keep Existing")));
}

#[test]
fn insert_new_copies_the_files_calendar_beside_the_existing_one() {
    let mut db = GlobalData::compat_new_database();
    db.calendar_action = GlobalAction::InsertNew;
    let p = with_global_data(&db, || preview(source("Standard 5 Day Workweek"), TextEncoding::Utf8, context())).unwrap();
    assert_eq!(first_shift(&p), "07:00");
    assert_eq!(p.report.global_data[0].outcome, "inserted new");
}

#[test]
fn update_existing_takes_the_files_calendar_and_a_new_name_is_inserted() {
    let mut db = GlobalData::compat_new_database();
    db.calendar_action = GlobalAction::UpdateExisting;
    let updated = with_global_data(&db, || preview(source("Standard 5 Day Workweek"), TextEncoding::Utf8, context())).unwrap();
    assert_eq!(first_shift(&updated), "07:00");
    assert_eq!(updated.report.global_data[0].outcome, "updated existing");
    let other = with_global_data(&GlobalData::compat_new_database(), || preview(source("Site 6 days"), TextEncoding::Utf8, context())).unwrap();
    assert_eq!(first_shift(&other), "07:00");
    assert_eq!(other.report.global_data[0].outcome, "inserted new");
}

#[test]
fn do_not_import_refuses_a_calendar_the_database_lacks() {
    let mut db = GlobalData::compat_new_database();
    db.calendar_action = GlobalAction::DoNotImport;
    let err = with_global_data(&db, || preview(source("Site 6 days"), TextEncoding::Utf8, context())).unwrap_err();
    assert!(err.contains("Do Not Import"), "{err}");
    let kept = with_global_data(&db, || preview(source("Standard 5 Day Workweek"), TextEncoding::Utf8, context())).unwrap();
    assert_eq!(first_shift(&kept), "08:00");
}

/// The Hotel Project of the viewer samples: reused its database's "Standard 5 Day Workweek" (08:00) where the
/// file's copy starts at 07:00.
#[test]
#[ignore = "needs reference exports that are not shipped in this repository"]
fn the_hotel_project_gets_the_databases_standard_calendar() {
    let path = std::path::Path::new(r"compat-reference/Hotel Project.xer");
    let Ok(raw) = std::fs::read(path) else { return };
    let db = GlobalData::compat_new_database();
    let previews = with_global_data(&db, || sam_exchange::project_import::preview_workspace(raw.clone(), TextEncoding::Windows1252, context())).unwrap();
    assert!(previews.iter().all(|p| p.report.global_data.iter().any(|u| u.key == "Standard 5 Day Workweek" && u.outcome == "reused existing" && u.differs)));
    let plain = sam_exchange::project_import::preview_workspace(raw, TextEncoding::Windows1252, context()).unwrap();
    assert!(plain.iter().all(|p| p.report.global_data.is_empty()));
}

/// The standard behaviour writes its own database's record for a currency the file shares with it: in all 270 paired captures the USD
/// name is the database's ("Dollar" in a new 25.12 database), not the file's (compat-22-vs-25 REPORT.md, G2).
#[test]
fn a_calculated_export_writes_the_databases_currency_record() {
    let currency_rows = |db: Option<&GlobalData>| -> Vec<(String, String, String)> {
        let raw = source("Standard 5 Day Workweek");
        let run = || {
            let p = preview(raw.clone(), TextEncoding::Utf8, context()).unwrap();
            let mut session = Session::new(p.document).unwrap();
            session.schedule().unwrap();
            let calc = session.state().calculation.as_ref().unwrap();
            sam_exchange::source_schedule::export(session.document(), Some(calc)).unwrap().bytes
        };
        let bytes = match db {
            Some(db) => with_global_data(db, run),
            None => run(),
        };
        let xer = sam_exchange::XerDocument::parse(bytes, TextEncoding::Utf8).unwrap();
        let t = xer.table("CURRTYPE").unwrap();
        let (i, n, s) = (t.field("curr_id").unwrap(), t.field("curr_type").unwrap(), t.field("curr_short_name").unwrap());
        t.rows.iter().map(|r| (r[s].clone(), r[n].clone(), r[i].clone())).collect()
    };
    let name = |rows: &[(String, String, String)], short: &str| rows.iter().find(|r| r.0 == short).map(|r| r.1.clone()).unwrap_or_default();
    let file = currency_rows(None);
    assert_eq!(name(&file, "USD"), "US Dollar");
    assert_eq!(file.len(), 2);
    let db = currency_rows(Some(&GlobalData::compat_new_database()));
    assert_eq!(name(&db, "USD"), "Dollar");
    // Every currency of the database, in its order and numbering; the file's own other currency is not written.
    assert_eq!(db.len(), 17);
    assert_eq!(db[0], ("USD".into(), "Dollar".into(), "1".into()));
    assert_eq!(db[1], ("ARS".into(), "Argentine Peso".into(), "10".into()));
    assert_eq!(db[16], ("ILS".into(), "Israel Shekel".into(), "30".into()));
    assert!(db.iter().all(|r| r.0 != "ZED"));
    let mut update = GlobalData::compat_new_database();
    update.currency_action = GlobalAction::UpdateExisting;
    assert_eq!(currency_rows(Some(&update)), file, "Update Existing keeps the file's table");
}
