//! Submission Pack, several layouts (r30-pack): a pack-settings.json written before the layout names existed reads back as
//! "the layout on screen"; a build given two layout files writes both and lists both with their SHA-256 in contents.txt and
//! in the recorded submission; a name clash and an existing file each refuse the build with nothing written; a remembered
//! layout the project no longer has is dropped with a plain note; the command line's choices name only layouts the project
//! has. Invented project; written now, run at the end of the build.
use sam_commands::submission_pack::{self, BuildRequest, Choices};
use sam_commands::{Session, new_document};
use sam_domain::layouts::ActivityLayout;
use serde_json::json;
use std::path::{Path, PathBuf};

#[allow(dead_code)]
mod test_temp { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/temp_dir.rs")); }
use test_temp::TempDir;

fn exec(s: &mut Session, v: serde_json::Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}

/// Two activities, scheduled, and two saved layouts.
fn project() -> Session {
    let mut s = Session::new(new_document("INV", "Invented pump station", "2027-05-03 08:00").unwrap()).unwrap();
    exec(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Work A","wbs":"ROOT","duration_hours":8}));
    exec(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"B","name":"Work B","wbs":"ROOT","duration_hours":16}));
    exec(&mut s, json!({"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":"FS","lag_hours":0}));
    s.schedule().unwrap();
    s.save_activity_layout("Full schedule", ActivityLayout::default(), false).unwrap();
    s.save_activity_layout("Longest path", ActivityLayout::default(), false).unwrap();
    s
}

fn workspace(dir: &TempDir) -> PathBuf {
    let db = dir.path().join("work.db");
    sam_storage::Workspace::create(&db).unwrap();
    db
}

fn request(s: &Session, db: &Path, dir: &TempDir, folder: &str, layouts: &[(&str, &[u8])]) -> BuildRequest {
    let mut req = submission_pack::resolve(s, db, &Choices::default()).unwrap();
    req.folder = dir.path().join(folder).display().to_string();
    req.settings.layouts = true;
    req.layout_files = layouts.iter().map(|(n, b)| ((*n).to_owned(), b.to_vec())).collect();
    req
}

#[test]
fn a_settings_file_from_before_the_layout_names_reads_back_as_the_layout_on_screen() {
    let dir = TempDir::new();
    let db = workspace(&dir);
    let old = json!({"version": 1, "xer": true, "layouts": true, "zip": false});
    sam_storage::Workspace::open(&db).unwrap().record_change("INV", "pack-settings", "settings", |_| {
        Ok(sam_storage::records::RecordDecision::Put(sam_storage::records::RecordNew { revision: 1, updated_by: "t".into(), updated_at: "2027-01-01 00:00".into(), body: serde_json::to_string(&old).unwrap(), attachment: None }))
    }).unwrap();
    let loaded = submission_pack::settings::load(&db, "INV").unwrap();
    assert!(loaded.layouts);
    assert!(loaded.layout_names.is_empty(), "no names means the layout the Activities view shows");
    assert!(!loaded.zip);
    // Names saved now come back, in order.
    let mut next = loaded.clone();
    next.layout_names = vec!["Full schedule".into(), "Longest path".into()];
    submission_pack::settings::save(&db, "INV", &next).unwrap();
    assert_eq!(submission_pack::settings::load(&db, "INV").unwrap().layout_names, next.layout_names);
}

#[test]
fn two_layout_files_are_written_and_listed_with_their_hashes() {
    let dir = TempDir::new();
    let db = workspace(&dir);
    let s = project();
    let one: &[u8] = b"%PDF-1.4 full schedule";
    let two: &[u8] = b"%PDF-1.4 longest path";
    let file_one = submission_pack::layout_file_name("INV", "Full schedule");
    let file_two = submission_pack::layout_file_name("INV", "Longest path");
    assert_eq!(file_one, "INV - Full schedule.pdf");
    let req = request(&s, &db, &dir, "UP01", &[(&file_one, one), (&file_two, two)]);
    let planned = submission_pack::plan(&s, &db, &req).unwrap();
    assert!(planned.contains(&file_one) && planned.contains(&file_two));
    let built = submission_pack::build(&s, &db, &req).unwrap();
    let folder = Path::new(&built.folder);
    assert_eq!(std::fs::read(folder.join(&file_one)).unwrap(), one);
    assert_eq!(std::fs::read(folder.join(&file_two)).unwrap(), two);
    let contents = std::fs::read_to_string(folder.join("UP01 contents.txt")).unwrap();
    for (name, bytes) in [(&file_one, one), (&file_two, two)] {
        let line = contents.lines().find(|l| l.starts_with(name.as_str())).unwrap_or_else(|| panic!("{name} is in contents.txt"));
        assert!(line.ends_with(&sam_domain::sha256(bytes)), "{name}: its SHA-256 is listed");
        let shown = built.files.iter().find(|f| &f.name == name).unwrap();
        assert_eq!(shown.sha256, sam_domain::sha256(bytes));
        let recorded = &submission_pack::record::list(&db, "INV")[0];
        assert!(recorded.files.iter().any(|f| &f.name == name && f.sha256 == sam_domain::sha256(bytes)), "{name} is in the recorded submission");
    }
    assert!(!contents.contains("printed by the desktop"));
}

#[test]
fn a_name_clash_and_an_existing_file_refuse_the_build_and_write_nothing() {
    let dir = TempDir::new();
    let db = workspace(&dir);
    let s = project();
    // Two layouts that would be saved as one file (compared without regard to case).
    let clash = request(&s, &db, &dir, "UP01", &[("INV - Plan.pdf", b"one"), ("inv - plan.pdf", b"two")]);
    assert!(submission_pack::build(&s, &db, &clash).is_err());
    assert!(!dir.path().join("UP01").exists(), "nothing was written");
    assert!(submission_pack::record::list(&db, "INV").is_empty());
    // A layout file already in the folder.
    let folder = dir.path().join("UP02");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("INV - Full schedule.pdf"), b"mine").unwrap();
    let req = request(&s, &db, &dir, "UP02", &[("INV - Full schedule.pdf", b"new"), ("INV - Longest path.pdf", b"new")]);
    let e = submission_pack::build(&s, &db, &req).unwrap_err();
    assert!(e.contains("INV - Full schedule.pdf"), "{e}");
    assert_eq!(std::fs::read(folder.join("INV - Full schedule.pdf")).unwrap(), b"mine");
    assert!(!folder.join("INV - Longest path.pdf").exists());
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    assert!(submission_pack::record::list(&db, "INV").is_empty());
}

#[test]
fn a_remembered_layout_the_project_no_longer_has_is_dropped_with_a_note() {
    let dir = TempDir::new();
    let db = workspace(&dir);
    let s = project();
    let file = submission_pack::layout_file_name("INV", "Full schedule");
    let mut req = request(&s, &db, &dir, "UP01", &[(&file, b"%PDF-1.4 x")]);
    req.settings.layout_names = vec!["Full schedule".into(), "Gone".into()];
    let (kept, dropped) = submission_pack::layouts_chosen(&s, &req.settings);
    assert_eq!(kept, vec!["Full schedule".to_owned()]);
    assert_eq!(dropped, vec!["Gone".to_owned()]);
    let built = submission_pack::build(&s, &db, &req).unwrap();
    assert!(built.notes.iter().any(|n| n.contains("\"Gone\"")), "{:?}", built.notes);
}

#[test]
fn the_command_line_choices_name_only_layouts_the_project_has() {
    let dir = TempDir::new();
    let db = workspace(&dir);
    let s = project();
    let good = Choices { layout_names: Some(vec!["Longest path".into(), "Full schedule".into()]), ..Choices::default() };
    let req = submission_pack::resolve(&s, &db, &good).unwrap();
    assert!(req.settings.layouts);
    assert_eq!(req.settings.layout_names.len(), 2);
    let bad = Choices { layout_names: Some(vec!["Nope".into()]), ..Choices::default() };
    let e = submission_pack::resolve(&s, &db, &bad).unwrap_err();
    assert!(e.contains("Nope") && e.contains("Full schedule"), "{e}");
    // Built without files (the command line): each chosen layout is listed as printed by the desktop.
    let mut req = req;
    req.folder = dir.path().join("UP03").display().to_string();
    let planned = submission_pack::plan(&s, &db, &req).unwrap();
    assert!(planned.iter().any(|n| n.contains("Full schedule") && n.contains("printed by the desktop")), "{planned:?}");
    let built = submission_pack::build(&s, &db, &req).unwrap();
    // contents.txt is named after the pack (its default name, not the folder).
    let listing = std::fs::read_dir(&built.folder).unwrap().flatten().map(|e| e.path())
.find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with("contents.txt")))
.expect("the pack has a contents.txt");
    let contents = std::fs::read_to_string(listing).unwrap();
    assert!(contents.contains("Full schedule, Longest path") && contents.contains("Only the desktop draws a layout"), "{contents}");
}
