//! Submission Pack (r24-pack, plan 0.4 section 5): contents.txt matches every file's SHA-256; a second pack compares
//! against the first and its changes file lists a change made between them; a failing Schedule Health check does not block;
//! an existing file refuses the build and is named; the narrative keeps every "[Write here" outside the facts and every
//! number it fills in has a source in the project or the pack; the preview lists the files the build writes. Invented
//! project; written now, run at the end of the build.
use sam_commands::submission_pack::{self, BuildRequest, Choices};
use sam_commands::{Session, new_document};
use serde_json::json;
use std::io::Read;
use std::path::{Path, PathBuf};

#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use test_temp::TempDir;

fn exec(s: &mut Session, v: serde_json::Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}

fn activity(s: &mut Session, id: &str, hours: u32) {
    let old = s.document().input.activities.iter().any(|a| a.id == id).then_some(id);
    exec(s, json!({"command":"upsert_activity","previous_id":old,"id":id,"name":format!("Work {id}"),"wbs":"ROOT","duration_hours":hours}));
}

fn link(s: &mut Session, a: &str, b: &str, lag: i32) {
    exec(s, json!({"command":"add_relationship","predecessor":a,"successor":b,"relationship_type":"FS","lag_hours":lag}));
}

/// A to B to C with a 100-day lead-in lag after A (so Schedule Health fails its lag check), and A to D.
fn project() -> Session {
    let mut s = Session::new(new_document("INV", "Invented pump station", "2027-05-03 08:00").unwrap()).unwrap();
    activity(&mut s, "A", 8);
    activity(&mut s, "B", 16);
    activity(&mut s, "C", 8);
    activity(&mut s, "D", 24);
    link(&mut s, "A", "B", 800);
    link(&mut s, "B", "C", 0);
    link(&mut s, "A", "D", 0);
    s.schedule().unwrap();
    s
}

fn workspace(dir: &TempDir) -> PathBuf {
    let db = dir.path().join("work.db");
    sam_storage::Workspace::create(&db).unwrap();
    db
}

fn request(s: &Session, db: &Path, choices: &Choices) -> BuildRequest {
    submission_pack::resolve(s, db, choices).unwrap()
}

fn tab_lines(contents: &str) -> Vec<(String, String)> {
    contents.lines().filter(|l| l.matches('\t').count() == 2 && !l.starts_with("File\t")).map(|l| {
        let parts: Vec<&str> = l.split('\t').collect();
        (parts[0].to_owned(), parts[2].to_owned())
    }).collect()
}

#[test]
fn contents_matches_every_files_sha256_and_the_zip_holds_the_same_bytes() {
    let dir = TempDir::new();
    let db = workspace(&dir);
    let s = project();
    let mut req = request(&s, &db, &Choices::default());
    req.folder = dir.path().join("UP01").display().to_string();
    let built = submission_pack::build(&s, &db, &req).unwrap();
    let folder = Path::new(&built.folder);
    let contents = std::fs::read_to_string(folder.join("UP01 contents.txt")).unwrap();
    let listed = tab_lines(&contents);
    assert!(!listed.is_empty());
    for (name, sha) in &listed {
        let bytes = std::fs::read(folder.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(&sam_domain::sha256(&bytes), sha, "{name}");
    }
    // Every file the build reports is on disk with the SHA-256 it reports; the zip is the only one not in contents.txt.
    for f in &built.files {
        let bytes = std::fs::read(folder.join(&f.name)).unwrap();
        assert_eq!(sam_domain::sha256(&bytes), f.sha256, "{}", f.name);
        assert_eq!(bytes.len() as u64, f.bytes);
        if !f.name.ends_with(".zip") && !f.name.ends_with("contents.txt") {
            assert!(listed.iter().any(|(n, _)| n == &f.name), "{} is in contents.txt", f.name);
        }
    }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(std::fs::read(folder.join("INV UP01.zip")).unwrap())).unwrap();
    let names: Vec<String> = (0..zip.len()).map(|i| zip.by_index(i).unwrap().name().unwrap().into_owned()).collect();
    assert!(names.contains(&"UP01 contents.txt".to_owned()));
    for (name, sha) in &listed {
        let mut bytes = vec![];
        zip.by_name(name).unwrap().read_to_end(&mut bytes).unwrap();
        assert_eq!(&sam_domain::sha256(&bytes), sha, "zip: {name}");
    }
    // Recorded, with the XER copy the next pack compares against.
    let records = submission_pack::record::list(&db, "INV");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].data_date, "2027-05-03");
    assert!(records[0].xer_copy.is_empty(), "the copy is the record's attached file, not a file beside the workspace");
    let store = sam_commands::shared_records::RecordStore::local(&db);
    assert!(!submission_pack::record::xer_copy_in(&store, &records[0]).unwrap().is_empty());
    assert!(!dir.path().join("submissions").exists(), "nothing is written to a submissions folder beside the workspace");
    // The command line's layouts note, since no desktop printed them.
    assert!(contents.contains("Layouts not printed") && contents.contains("Only the desktop draws a layout"), "{contents}");
}

fn sheet_text(bytes: &[u8]) -> String {
    use calamine::{Reader, Xlsx};
    let mut book: Xlsx<_> = Xlsx::new(std::io::Cursor::new(bytes.to_vec())).unwrap();
    let mut text = String::new();
    for name in book.sheet_names().to_vec() {
        for row in book.worksheet_range(&name).unwrap().rows() {
            for cell in row {
                text.push_str(&cell.to_string());
                text.push('\t');
            }
            text.push('\n');
        }
    }
    text
}

#[test]
fn a_second_pack_compares_against_the_first_and_lists_the_change_made_between_them() {
    let dir = TempDir::new();
    let db = workspace(&dir);
    let mut s = project();
    let mut first = request(&s, &db, &Choices { folder: Some(dir.path().join("UP01").display().to_string()), ..Choices::default() });
    assert_eq!(first.compared_with, None, "nothing recorded yet: the first submission");
    first.settings.zip = false;
    let built = submission_pack::build(&s, &db, &first).unwrap();
    assert!(built.notes.iter().any(|n| n.contains("first submission")));
    assert!(!built.files.iter().any(|f| f.name.contains("Changes since")), "the first pack has no changes file");
    // The planner makes a change: B becomes longer.
    activity(&mut s, "B", 56);
    s.schedule().unwrap();
    let second = request(&s, &db, &Choices { name: Some("UP02, June 2027".into()), folder: Some(dir.path().join("UP02").display().to_string()), ..Choices::default() });
    assert_eq!(second.compared_with.as_deref(), Some("UP01"));
    let built = submission_pack::build(&s, &db, &second).unwrap();
    let xlsx = built.files.iter().find(|f| f.name == "INV Changes since UP01.xlsx").expect("the changes workbook");
    assert!(built.files.iter().any(|f| f.name == "INV Changes since UP01.pdf"));
    let text = sheet_text(&std::fs::read(Path::new(&built.folder).join(&xlsx.name)).unwrap());
    assert!(text.contains("Duration"), "{text}");
    assert!(text.contains('B') && text.contains("Work B"), "{text}");
    assert!(text.contains("16h") && text.contains("56h"), "{text}");
    assert_eq!(submission_pack::record::list(&db, "INV").len(), 2);
}

#[test]
fn a_failing_health_check_warns_and_never_blocks() {
    let dir = TempDir::new();
    let db = workspace(&dir);
    let s = project();
    let setup = submission_pack::setup(&s, &db).unwrap();
    let warning = setup.health_warning.expect("the lag check fails on this project");
    assert!(warning.headline.starts_with("Schedule Health:") && warning.headline.ends_with("fail."));
    assert_eq!(setup.default_request.name, "UP01, May 2027");
    assert!(setup.default_request.folder.ends_with("UP01"));
    let mut req = setup.default_request.clone();
    req.folder = dir.path().join("pack").display().to_string();
    let built = submission_pack::build(&s, &db, &req).unwrap();
    assert!(built.files.iter().any(|f| f.name == "INV Schedule Health.pdf"));
    assert!(built.notes.iter().any(|n| n.contains("Schedule Health") && n.contains("fail")));
    assert!(built.summary.contains("UP01 contents.txt"));
    assert!(built.recorded.starts_with("Recorded as submission UP01."));
}

#[test]
fn an_existing_file_refuses_the_build_and_is_named() {
    let dir = TempDir::new();
    let db = workspace(&dir);
    let s = project();
    let folder = dir.path().join("pack");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("INV Schedule Health.pdf"), b"mine").unwrap();
    let mut req = request(&s, &db, &Choices::default());
    req.folder = folder.display().to_string();
    let error = submission_pack::build(&s, &db, &req).unwrap_err();
    assert!(error.contains("INV Schedule Health.pdf"), "{error}");
    // Nothing else was written, nothing was recorded, and the file is as it was.
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    assert_eq!(std::fs::read(folder.join("INV Schedule Health.pdf")).unwrap(), b"mine");
    assert!(submission_pack::record::list(&db, "INV").is_empty());
}

fn document_xml(docx: &[u8]) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(docx.to_vec())).unwrap();
    let mut xml = String::new();
    zip.by_name("word/document.xml").unwrap().read_to_string(&mut xml).unwrap();
    xml
}

/// The text of each `<w:p>` of the document.
fn paragraphs(xml: &str) -> Vec<String> {
    let mut out = vec![];
    for chunk in xml.split("<w:p>").skip(1) {
        let chunk = chunk.split("</w:p>").next().unwrap_or("");
        let mut text = String::new();
        let mut rest = chunk;
        while let Some(start) = rest.find("<w:t") {
            let after = &rest[start..];
            let open_end = after.find('>').unwrap() + 1;
            let close = after.find("</w:t>").unwrap();
            text.push_str(&after[open_end..close]);
            rest = &after[close + 6..];
        }
        out.push(text.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\""));
    }
    out
}

#[test]
fn the_narrative_keeps_write_here_outside_the_facts_and_every_number_has_a_source() {
    let dir = TempDir::new();
    let db = workspace(&dir);
    let mut s = project();
    let mut first = request(&s, &db, &Choices { folder: Some(dir.path().join("UP01").display().to_string()), ..Choices::default() });
    first.settings.zip = false;
    submission_pack::build(&s, &db, &first).unwrap();
    activity(&mut s, "B", 56);
    s.schedule().unwrap();
    let mut second = request(&s, &db, &Choices { name: Some("UP02, June 2027".into()), folder: Some(dir.path().join("UP02").display().to_string()), ..Choices::default() });
    second.settings.zip = false;
    let built = submission_pack::build(&s, &db, &second).unwrap();
    let docx = std::fs::read(Path::new(&built.folder).join("INV Narrative draft.docx")).unwrap();
    let paras = paragraphs(&document_xml(&docx));
    assert!(paras.iter().any(|p| p.starts_with("[Write here: ")), "the planner has lines to write");
    // The sources of every number: the project, its reports and health, the earlier pack's record, the pack's own name.
    let health = serde_json::to_string(&sam_commands::schedule_health::run_plain(s.state(), None, &sam_commands::schedule_health::Request::default()).unwrap()).unwrap();
    let mut source = format!("{health} {} {}", second.name, serde_json::to_string(&submission_pack::record::list(&db, "INV")).unwrap());
    for kind in sam_commands::schedule_reports::ReportKind::ALL {
        if let Ok(r) = sam_commands::schedule_reports::build(s.state(), Some(&db), &sam_commands::schedule_reports::Options::new(kind)) {
            source.push_str(&serde_json::to_string(&r).unwrap());
        }
    }
    source.push_str(&serde_json::to_string(s.state().calculation.as_ref().unwrap().project_finish_v1.as_ref().unwrap()).unwrap());
    let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mut checked = 0;
    for p in &paras {
        if p.contains("[Write here") {
            // The planner's lines are the paragraph itself, with no fact in them.
            assert!(p.starts_with("[Write here: ") && p.ends_with(']') && !p.chars().any(|c| c.is_ascii_digit()), "{p}");
            continue;
        }
        // A date reads 03-May-27 in the text and 2027-05-03 in the sources: compare as numbers.
        let mut text = p.clone();
        for (n, m) in months.iter().enumerate() {
            text = text.replace(m, &format!("{:02}", n + 1));
        }
        for run in text.split(|c: char| !c.is_ascii_digit()).filter(|r| !r.is_empty()) {
            checked += 1;
            assert!(source.contains(run), "\"{run}\" in \"{p}\" has no source");
        }
    }
    assert!(checked > 5, "the facts carry numbers");
    // The finish movement is stated, and the changes since the earlier pack are counted.
    assert!(paras.iter().any(|p| p.contains("the finish moved") && p.contains("later")), "{paras:?}");
}

#[test]
fn the_first_submissions_narrative_says_it_is_the_first() {
    let dir = TempDir::new();
    let db = workspace(&dir);
    let s = project();
    let mut req = request(&s, &db, &Choices::default());
    req.folder = dir.path().join("UP01").display().to_string();
    req.settings.zip = false;
    let built = submission_pack::build(&s, &db, &req).unwrap();
    let docx = std::fs::read(Path::new(&built.folder).join("INV Narrative draft.docx")).unwrap();
    assert!(paragraphs(&document_xml(&docx)).iter().any(|p| p.contains("This is the first submission")));
}

#[test]
fn the_preview_lists_exactly_the_files_the_build_writes() {
    let dir = TempDir::new();
    let db = workspace(&dir);
    let s = project();
    let mut req = request(&s, &db, &Choices::default());
    req.folder = dir.path().join("UP01").display().to_string();
    let planned = submission_pack::plan(&s, &db, &req).unwrap();
    let built = submission_pack::build(&s, &db, &req).unwrap();
    let mut written: Vec<String> = built.files.iter().map(|f| f.name.clone()).collect();
    let mut expected: Vec<String> = planned.into_iter().filter(|n| !n.contains("printed by the desktop")).collect();
    written.sort();
    expected.sort();
    assert_eq!(written, expected);
    // The desktop's printed layouts go in as the files given.
    req.name = "UP02, June 2027".into();
    req.folder = dir.path().join("UP02").display().to_string();
    req.layout_files = vec![("INV Activities.pdf".into(), b"%PDF-1.4 layout".to_vec())];
    let built = submission_pack::build(&s, &db, &req).unwrap();
    assert!(built.files.iter().any(|f| f.name == "INV Activities.pdf"));
    let contents = std::fs::read_to_string(Path::new(&built.folder).join("UP02 contents.txt")).unwrap();
    assert!(!contents.contains("printed by the desktop"));
}

/// Round-2 finding R5 (CONFUSING) and R4 N6: a Preview that passes means the build will pass. A folder that already
/// holds an earlier pack's file, and a Window Analysis that is not saved, are refused by the Preview as the build refuses
/// them, and the Preview writes nothing.
#[test]
fn the_preview_refuses_what_the_build_refuses() {
    let dir = TempDir::new();
    let db = workspace(&dir);
    let s = project();
    let mut first = request(&s, &db, &Choices::default());
    first.folder = dir.path().join("UP01").display().to_string();
    submission_pack::build(&s, &db, &first).unwrap();
    // A second pack into the folder of the first: its schedule file has the same name there.
    let mut again = request(&s, &db, &Choices { name: Some("UP02, June 2027".into()), ..Choices::default() });
    again.folder = first.folder.clone();
    let preview = submission_pack::plan(&s, &db, &again).unwrap_err();
    assert!(preview.contains("already exists") && preview.contains("was not built"), "{preview}");
    let build = submission_pack::build(&s, &db, &again).unwrap_err();
    assert!(build.contains("already exists"), "{build}");
    // A Window Analysis that is not saved for the project: refused already when the choices are read, so no
    // Preview or build can start from it, and nothing is written.
    let missing = submission_pack::resolve(&s, &db, &Choices { name: Some("UP03, July 2027".into()), window_analysis: Some("nothere".into()), ..Choices::default() });
    let refused = missing.unwrap_err();
    assert!(refused.contains("nothere") && refused.contains("Nothing was saved"), "{refused}");
    assert!(!dir.path().join("UP03").exists(), "nothing is written");
}

#[test]
fn pack_settings_survive_a_reopen_and_a_newer_record_is_refused() {
    let dir = TempDir::new();
    let db = workspace(&dir);
    let mut settings = submission_pack::PackSettings::default();
    settings.zip = false;
    settings.xer_version = "15.2".into();
    submission_pack::settings::save(&db, "INV", &settings).unwrap();
    assert_eq!(submission_pack::settings::load(&db, "INV").unwrap(), settings);
    // Schedule Reports' Add to Submission Pack replaces a report of the same kind.
    let mut o = sam_commands::schedule_reports::Options::new(sam_commands::schedule_reports::ReportKind::Milestones);
    o.paper = sam_commands::report_page::Paper::parse("A4 portrait").unwrap();
    submission_pack::settings::add_report(&db, "INV", &o).unwrap();
    let loaded = submission_pack::settings::load(&db, "INV").unwrap();
    assert_eq!(loaded.report_options.iter().filter(|r| r.kind == o.kind).count(), 1);
    assert!(loaded.report_options.iter().any(|r| r.kind == o.kind && r.paper == o.paper));
    // A record from a newer SAM is refused and left as it is.
    let newer = r#"{"version":9,"xer":false}"#;
    let store = sam_storage::Workspace::open(&db).unwrap();
    let current = store.record_read("INV", "pack-settings", "settings").unwrap().unwrap().revision;
    store.record_change("INV", "pack-settings", "settings", |_| {
        Ok(sam_storage::records::RecordDecision::Put(sam_storage::records::RecordNew { revision: current + 1, updated_by: "t".into(), updated_at: "2027-01-01 00:00".into(), body: newer.into(), attachment: None }))
    }).unwrap();
    let error = submission_pack::settings::load(&db, "INV").unwrap_err();
    assert!(error.contains("newer SAM Scheduler"), "{error}");
    assert!(submission_pack::settings::save(&db, "INV", &settings).is_err());
    assert_eq!(store.record_read("INV", "pack-settings", "settings").unwrap().unwrap().body, newer);
}
