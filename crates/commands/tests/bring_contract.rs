//! Bring your projects: any schedule is known by what stands in it, archives are opened, and each project has the finish of its old program
//! beside SAM's.
use sam_commands::{Session, bring, new_document};
use std::io::Write as _;
use std::path::Path;

fn fixture(name: &str) -> Vec<u8> { std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/tests/fixtures").join(name)).unwrap() }

/// A plan of Microsoft Project's XML, with its dates.
fn plan() -> Vec<u8> {
    let mut made = Session::new(new_document("PLAN", "Plan", "2119-09-04 08:00").unwrap()).unwrap();
    for id in ["1", "2"] {
        made.execute(serde_json::from_value(serde_json::json!({"command": "upsert_activity", "previous_id": null, "id": id, "name": format!("Task {id}"), "wbs": "ROOT", "duration_hours": 8})).unwrap()).unwrap();
    }
    made.schedule().unwrap();
    made.export_msp_version_bytes(sam_exchange::msp_xml::MspVersion::Xml2010).unwrap().0
}

fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in files {
        out.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(bytes).unwrap();
    }
    out.finish().unwrap().into_inner()
}

#[test]
fn a_schedule_is_known_by_what_stands_in_it() {
    let xer = fixture("maple-grove-1-march.xer");
    assert_eq!(bring::kind_inside(&xer), Some("xer"));
    assert_eq!(bring::kind_inside(&plan()), Some("xml"));
    assert_eq!(bring::kind_inside(b"\xef\xbb\xbf  MPX,Microsoft Project for Windows,4.0,ANSI"), Some("mpx"));
    let wide: Vec<u8> = [0xff, 0xfe].into_iter().chain("<?xml version=\"1.0\"?><Project xmlns=\"http://schemas.microsoft.com/project\">".encode_utf16().flat_map(u16::to_le_bytes)).collect();
    assert_eq!(bring::kind_inside(&wide), Some("xml"));
    for other in [&b"not a schedule"[..], b"", b"<html><body>Project</body></html>", b"%PDF-1.7"] { assert_eq!(bring::kind_inside(other), None); }
    // A wrong or missing ending changes nothing.
    for name in ["update.txt", "update", "update.mpp"] {
        let found = bring::read(name, xer.clone(), None, true).unwrap();
        assert_eq!(found.len(), 1, "{name}");
    }
    assert!(bring::read("plan.mpp", b"not a schedule".to_vec(), None, true).is_err());
}

#[test]
fn archives_are_opened_and_what_is_no_schedule_is_left_out() {
    let (xer, plan) = (fixture("maple-grove-29-march.xer"), plan());
    let inner = zip(&[("deep/second.xer", &xer), ("readme.txt", b"hello")]);
    let outer = zip(&[("updates/first.xer", &xer), ("plan without ending", &plan), ("letter.docx", &zip(&[("[Content_Types].xml", b"<Types/>")])), ("more.zip", &inner), ("notes.txt", b"nothing")]);
    let names: Vec<String> = bring::unpack("all.zip", outer).unwrap().into_iter().map(|(name, bytes)| { bring::read(&name, bytes, None, true).unwrap(); name }).collect();
    assert_eq!(names, ["all.zip/updates/first.xer", "all.zip/plan without ending", "all.zip/more.zip/deep/second.xer"]);
    assert!(bring::unpack("notes.txt", b"nothing".to_vec()).unwrap().is_empty());
    // SAM's own project file is an archive, and one file.
    let mut session = bring::read("a.xer", xer, None, true).unwrap().remove(0).session;
    session.schedule().unwrap();
    let own = sam_commands::schd::pack(&session, None, "0.0.0").unwrap().0;
    let unpacked = bring::unpack("job.schd", own.clone()).unwrap();
    assert_eq!((unpacked.len(), bring::read("no ending", own, None, true).unwrap().len()), (1, 1));
}

#[test]
fn the_finish_there_stands_beside_the_finish_here() {
    let line = bring::read("maple-grove-1-march.xer", fixture("maple-grove-1-march.xer"), None, true).unwrap()[0].line();
    assert_eq!((line.project.as_str(), line.activities, line.blocked.as_deref()), ("MGCC", 19, None));
    assert!(line.same(), "{line:?}");
    // One activity with another date in the file: it is named, with both dates.
    let text = String::from_utf8(fixture("maple-grove-1-march.xer")).unwrap();
    let finish = line.finish_there.clone().unwrap();
    let there = bring::read("moved.xer", text.replace(&finish, "2027-12-24").into_bytes(), None, true).unwrap()[0].line();
    assert_eq!(there.finish_there.as_deref(), Some("2027-12-24"));
    assert!(!there.same() && there.others >= 1 && there.finish_here == line.finish_here, "{there:?}");
    let first = there.first.unwrap();
    assert!(first.there.1.starts_with("2027-12-24") && !first.name.is_empty(), "{first:?}");
    // A plan of Microsoft Project moves its dates by itself, so it has them at once.
    let plan = &bring::read("plan.xml", plan(), None, true).unwrap()[0];
    assert!(plan.session.state().calculation.is_some() && plan.line().finish_here.is_some());
}

#[test]
fn a_project_goes_alone_and_tied_ones_together() {
    let xer = fixture("maple-grove-1-march.xer");
    let found = bring::read("a.xer", xer.clone(), None, true).unwrap();
    let parcels = bring::parcels(&xer, None, &found).unwrap();
    assert!(matches!(parcels.as_slice(), [bring::Parcel::Project(0, bytes)] if bytes.len() > 1_000));
}

/// Many programs name the release of a schedule XML only where its schema is to be found.
#[test]
fn a_schedule_xml_with_its_release_in_the_schema_location_is_read() {
    let mut session = bring::read("a.xer", fixture("maple-grove-1-march.xer"), None, true).unwrap().remove(0).session;
    session.schedule().unwrap();
    let own = String::from_utf8(session.export_xml_bytes().unwrap().bytes).unwrap();
    let start = own.find("<APIBusinessObjects").unwrap();
    let end = start + own[start..].find('>').unwrap();
    let there = format!("{}18.1/API", sam_exchange::xml_namespace::WEB_PREFIX);
    let other = format!("{}<APIBusinessObjects xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:schemaLocation=\"{there}/BusinessObjects {there}/refapibo.xsd\"{}", &own[..start], &own[end..]);
    let line = |text: String| bring::read("a.xml", text.into_bytes(), None, true).unwrap()[0].line();
    assert_eq!(line(other.clone()), line(own));
    assert!(bring::read("a.xml", other.replace("V18.1", "of today").into_bytes(), None, true).is_err(), "without a release it is refused as before");
}

#[test]
fn the_baselines_of_a_file_come_with_its_project() {
    use sam_domain::baselines::BaselineSlot;
    let xml = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/baselinexml/compat-25.12-bl1.xml")).unwrap();
    let mut found = bring::read("with baselines.xml", sam_exchange::xml_namespace::expand_bytes(&xml), None, true).unwrap();
    let project = found.remove(0);
    let line = project.line();
    assert_eq!((found.len(), line.baselines, line.notes.len()), (0, 2, 0), "{line:?}");
    let state = project.session.state();
    let own = &state.baseline_assignments[&BaselineSlot::Project];
    assert!(state.baselines.contains_key(own), "the one the file calls the project's own");
    // They are still there where the project goes.
    let there = sam_commands::import_session_bytes(&project.session.export_project_bytes().unwrap()).unwrap();
    assert_eq!((there.state().baselines.len(), &there.state().baseline_assignments), (2, &state.baseline_assignments));
}

#[test]
fn a_spreadsheet_with_the_headings_of_a_schedule_is_a_project() {
    // As people keep them: a title above, a number for each row, titles between the work, days before months and a semicolon between cells.
    let csv = "Library plan, Eastside;;;;;\n;;;;;\nNo;Task;Duration;Start;Finish;Predecessors\n;Foundations;;;;\n1;Excavate;5 days;04.01.2027;08.01.2027;\n2;Pour footings;3;11.01.2027;13.01.2027;1\n;Structure;;;;\n3;\"Frame; two floors\";10;14.01.2027;27.01.2027;2\n";
    let found = bring::read("Jobs/Eastside Library.csv", csv.as_bytes().to_vec(), None, true).unwrap();
    let line = found[0].line();
    assert_eq!((line.project.as_str(), line.name.as_str(), line.activities, line.relationships), ("EASTSIDE-LIBRARY", "Eastside Library", 3, 2), "{line:?}");
    assert_eq!((line.finish_there.as_deref(), line.finish_here.as_deref(), line.compared, line.others, line.notes.len()), (Some("2027-01-27"), Some("2027-01-27"), 3, 0, 0), "{line:?}");
    let doc = found[0].session.document();
    let place = |name: &str| { let id = doc.activity_names.iter().find(|(_, n)| *n == name).unwrap().0; let a = doc.input.activities.iter().find(|a| &a.id == id).unwrap(); doc.wbs_names[&a.wbs].clone() };
    assert_eq!([place("Excavate"), place("Pour footings"), place("Frame; two floors")], ["Foundations", "Foundations", "Structure"]);
    assert!(found[0].session.state().calculation.is_some(), "its dates are there at once");
}

#[test]
fn a_workbook_is_read_by_its_best_sheet_and_a_price_list_is_left_alone() {
    use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};
    let day = Format::new().set_num_format("yyyy-mm-dd");
    let mut book = Workbook::new();
    let prices = book.add_worksheet().set_name("Prices").unwrap();
    for (row, cells) in [["Item", "Quantity", "Price", "Days"], ["Crane", "2", "1200", "5"], ["Forms", "40", "18", "9"]].iter().enumerate() { for (column, cell) in cells.iter().enumerate() { prices.write(row as u32, column as u16, *cell).unwrap(); } }
    let only = book.save_to_buffer().unwrap();
    assert_eq!(bring::read("prices.xlsx", only, None, true).err().as_deref(), Some("It is not a schedule SAM reads."));
    // Dates as Excel keeps them, and no durations: the work lasts from the one to the other.
    let plan = book.add_worksheet().set_name("Plan").unwrap();
    for (column, cell) in ["Activity ID", "Activity Name", "Start", "Finish"].iter().enumerate() { plan.write(0, column as u16, *cell).unwrap(); }
    for (row, (id, name, start, finish)) in [("B10", "Survey", (2027, 3, 1), (2027, 3, 5)), ("B20", "Paving", (2027, 3, 8), (2027, 3, 19))].into_iter().enumerate() {
        let row = row as u32 + 1;
        plan.write(row, 0, id).unwrap();
        plan.write(row, 1, name).unwrap();
        for (column, (y, m, d)) in [(2, start), (3, finish)] { plan.write_with_format(row, column, ExcelDateTime::from_ymd(y, m, d).unwrap(), &day).unwrap(); }
    }
    let bytes = book.save_to_buffer().unwrap();
    assert_eq!(bring::unpack("road.xlsx", bytes.clone()).unwrap().len(), 1, "a workbook is one file, not an archive of them");
    let line = bring::read("road.xlsx", bytes, None, true).unwrap()[0].line();
    assert_eq!((line.project.as_str(), line.activities, line.finish_there.as_deref(), line.finish_here.as_deref(), line.others), ("ROAD", 2, Some("2027-03-19"), Some("2027-03-19"), 0), "{line:?}");
}

/// Headings SAM has no words for: it shows the first rows, a person says what they hold, and the next sheet like it is read by itself.
#[test]
fn a_spreadsheet_is_read_as_a_person_says() {
    use sam_commands::{bring::{Remembered, Told}, pasted_rows::{Kind, Unit}};
    let csv = |hours: u32| format!("Programme for the north yard\n\nBox,What,Crew,How much,From,To,Waits for\n7,Clear the site,Red,16,04/01/2027,05/01/2027,\n8,Lay the base,Blue,{hours},06/01/2027,08/01/2027,7\n").into_bytes();
    let bytes = csv(24);
    assert_eq!(bring::read("yard.csv", bytes.clone(), None, true).err().as_deref(), Some(bring::NOT_ONE));
    let offers = bring::offers("yard.csv", &bytes).unwrap();
    let offer = &offers[0];
    assert_eq!((offers.len(), offer.known, offer.columns.from, offer.columns.headings, offer.columns.kinds.len()), (1, false, 2, true, 7), "{offer:?}");
    assert_eq!((offer.first[0][0].as_str(), offer.first[2][1].as_str(), offer.first[3][1].as_str()), ("Programme for the north yard", "What", "Clear the site"), "the rows as they stand in the file");
    // 04/01 can be April or January, and nothing in the sheet says which.
    assert_eq!((offer.days[4].either.as_deref(), offer.days[4].day_first, offer.days[1].either.as_deref()), (Some("04/01/2027"), None, None), "{offer:?}");
    // What stands under the headings says what they mean; the unit of the numbers and the order of the dates nobody can know.
    assert_eq!(offer.columns.kinds, [Kind::Number, Kind::Name, Kind::Unused, Kind::Duration, Kind::Start, Kind::Finish, Kind::Predecessors], "{offer:?}");
    // 04/01, 06/01: read as January the work lies within five days, read as April and June within months.
    assert_eq!((offer.day_first, offer.columns.day_first), (Some(true), true), "{offer:?}");
    // Durations and what comes before say it too: five days of work lie between 3 and 10 May, not between 5 March and 5 October.
    let way = |rows: &str| bring::offers("a.csv", format!("Job,Pos,Lasts,Begins,Needs\n{rows}").as_bytes()).unwrap()[0].day_first;
    assert_eq!(way("Site setup,1,5,03/05/2027,\nTrench,2,12,10/05/2027,1\n"), Some(true));
    assert_eq!(way("Site setup,1,5,05/03/2027,\nTrench,2,12,05/10/2027,1\n"), Some(false));
    // One date alone, or two that lie alike both ways, say nothing.
    assert_eq!((way("Site setup,1,5,03/05/2027,\nTrench,2,12,,1\n"), way("Site setup,1,5,03/03/2027,\nTrench,2,12,,1\n")), (None, None));
    // A sheet with headings SAM knows is read the same way, with nobody asked.
    let known = b"Task,Duration,Start,Finish\nDig,5,03/05/2027,07/05/2027\nPave,2,10/05/2027,11/05/2027\n".to_vec();
    let line = bring::read("road.csv", known, None, true).unwrap()[0].line();
    assert_eq!((line.finish_there.as_deref(), line.finish_here.as_deref(), line.others), (Some("2027-05-11"), Some("2027-05-11"), 0), "{line:?}");
    // Numbers that count the rows are no durations, wherever they stand.
    let sewer = b"Job,Pos,Lasts,Begins,Needs\nSite setup,1,5,2027-03-01,\nTrench,2,12,,1\nPipe,3,10,,2\n".to_vec();
    assert_eq!(bring::offers("sewer.csv", &sewer).unwrap()[0].columns.kinds, [Kind::Name, Kind::Number, Kind::Duration, Kind::Start, Kind::Predecessors]);
    let mut said = offer.columns.clone();
    said.kinds = vec![Kind::Number, Kind::Name, Kind::Unused, Kind::Duration, Kind::Start, Kind::Finish, Kind::Predecessors];
    (said.unit, said.day_first) = (Unit::Hours, true);
    let line = bring::read_told("yard.csv", bytes.clone(), None, true, &Told { columns: Some(said.clone()), ..Told::default() }).unwrap()[0].line();
    assert_eq!((line.activities, line.relationships, line.finish_there.as_deref(), line.finish_here.as_deref(), line.others, line.sheet), (2, 1, Some("2027-01-08"), Some("2027-01-08"), 0, true), "{line:?}");
    // The same headings in another file, and further up: nobody is asked again.
    let remembered = Remembered::from([(said.key("yard.csv", &bytes).unwrap().unwrap(), said.clone())]);
    let next = String::from_utf8(csv(40)).unwrap().replace("Programme for the north yard\n\n", "").replace("What,Crew", "WHAT , Crew");
    let line = bring::read_told("yard april.csv", next.into_bytes(), None, true, &Told { columns: None, remembered }).unwrap()[0].line();
    assert_eq!((line.activities, line.finish_here.as_deref(), line.others), (2, Some("2027-01-12"), 1), "{line:?}");
    // What cannot be meant is said.
    said.kinds[2] = Kind::Name;
    assert_eq!(said.check().unwrap_err(), "Two columns are Activity Name. Choose one of them.");
    said.kinds = vec![Kind::Unused; 7];
    assert_eq!(said.check().unwrap_err(), "Say which column holds the activity names.");
}

/// SAM compares nothing with the dates of a file it wrote itself. The list of projects still says when each of them finishes.
#[test]
fn a_file_sam_wrote_has_its_finish_too() {
    let mut made = bring::read("a.xer", fixture("maple-grove-1-march.xer"), None, true).unwrap().remove(0).session;
    made.schedule().unwrap();
    for (name, bytes) in [("plan.xml", made.export_msp_version_bytes(sam_exchange::msp_xml::MspVersion::Xml2010).unwrap().0), ("plan.mpp", made.export_mpp_bytes().unwrap().0)] {
        let line = bring::read(name, bytes, None, true).unwrap()[0].line();
        assert!(line.finish_there.is_some() && line.same(), "{name}: {line:?}");
    }
}

/// A file with Persian, Cyrillic or Chinese names in their old code page: they come in right by themselves, the
/// project says how it was read, and a person may say otherwise.
#[test]
fn an_xer_in_another_code_page_comes_in_with_its_names() {
    use sam_exchange::code_page;
    let plain = String::from_utf8(fixture("maple-grove-1-march.xer")).unwrap();
    let row = plain.lines().find(|l| l.starts_with("%R\t") && l.contains("\tA2010\t")).unwrap().to_owned();
    let name = bring::read("a.xer", plain.clone().into_bytes(), None, true).unwrap()[0].session.document().activity_names["A2010"].clone();
    for (page, words, letters) in [
        (encoding_rs::WINDOWS_1256, "ارسال نقشه هاي کارگاهي فولاد", "Arabic or Persian letters"),
        (encoding_rs::WINDOWS_1251, "Отправка рабочих чертежей", "Cyrillic letters"),
        (encoding_rs::GB18030, "钢结构施工图提交审批", "Simplified Chinese characters"),
    ] {
        // Every activity's name in that language, as such a file has it.
        let text = plain.replace(&row, &row.replace(&name, words));
        let (bytes, _, lost) = page.encode(&text);
        assert!(!lost);
        let found = bring::read("a.xer", bytes.clone().into_owned(), None, true).unwrap();
        assert_eq!(found[0].session.document().activity_names["A2010"], words, "{letters}");
        assert_eq!(code_page::foreign(&bytes).map(|p| p.says), Some(letters));
        // What is kept is Unicode, so an export and the next update have the same letters.
        let kept = found[0].session.document().source_xer.as_ref().unwrap();
        assert_eq!((kept.encoding.as_str(), std::str::from_utf8(&kept.bytes).is_ok()), ("utf8", true));
        let previews = sam_exchange::project_import::preview_workspace(bytes.clone().into_owned(), sam_exchange::TextEncoding::Windows1252,
            sam_exchange::project_import::ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }).unwrap();
        assert!(previews[0].report.notes.iter().any(|n| n.contains(letters)), "{:?}", previews[0].report.notes);
        // Western letters because a person says so.
        let (as_said, encoding) = bring::told(bytes.into_owned(), Some(code_page::WESTERN_CHOSEN)).unwrap();
        // Chinese read as Western letters may hold control characters, which no name has: then the file is refused.
        assert!(bring::read("a.xer", as_said, encoding, true).map_or(true, |found| found[0].session.document().activity_names["A2010"] != words));
    }
    // A file as before: no note, nothing changed.
    let found = bring::read("a.xer", plain.clone().into_bytes(), None, true).unwrap();
    assert_eq!(found[0].session.document().activity_names["A2010"], name);
    assert!(code_page::foreign(plain.as_bytes()).is_none());
}
