//! Audit findings 8 and the partial-file risk (0.4.1): each XER version label the export offers writes the header it
//! names (the default entry, "22.12 and later", carries a 22.12 header), the pre-0.4.2 name of the default still works,
//! and a file that ends without its end line is refused at preview, while a whole file imports. Run at the end.
use sam_commands::{Session, new_document, xer_export::Mode};
use sam_exchange::{TextEncoding, xer_version};
use std::path::{Path, PathBuf};

fn context() -> sam_exchange::project_import::ImportContext {
    serde_json::from_value(serde_json::json!({
        "automatic_scheduling": false, "level_during_scheduling": false,
        "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true
    }))
.unwrap()
}

fn session() -> Session {
    let mut s = Session::new(new_document("INV", "Invented", "2027-05-03 08:00").unwrap()).unwrap();
    for (id, hours) in [("A", 8u32), ("B", 16)] {
        s.execute(serde_json::from_value(serde_json::json!({"command":"upsert_activity","previous_id":null,"id":id,"name":format!("Work {id}"),"wbs":"ROOT","duration_hours":hours})).unwrap()).unwrap();
    }
    s.execute(serde_json::from_value(serde_json::json!({"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":"FS","lag_hours":0})).unwrap()).unwrap();
    s
}

fn temp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sam-xer-label-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn export(s: &Session, dir: &Path, name: &str, version: &str) -> Vec<u8> {
    let path = dir.join(name);
    let preview = s.preview_xer_export_version(&path, "2027-05-03", "USD", None, Mode::Inputs, version).unwrap();
    s.commit_xer_export_version(&path, "2027-05-03", "USD", None, Mode::Inputs, version, &preview.approval_sha256).unwrap();
    std::fs::read(&path).unwrap()
}

fn header_version(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).lines().next().unwrap().split('\t').nth(1).unwrap().to_owned()
}

#[test]
fn every_offered_version_label_writes_the_header_it_names() {
    let (s, dir) = (session(), temp("labels"));
    for (n, label) in xer_version::VERSIONS.iter().enumerate() {
        let bytes = export(&s, &dir, &format!("v{n}.xer"), label);
        let named = label.split(' ').next().unwrap();
        assert_eq!(header_version(&bytes), named, "{label}");
    }
    // The name the default had before 0.4.2 is the same entry and writes the same file.
    let old = export(&s, &dir, "old-name.xer", "25.12 or later");
    let new = export(&s, &dir, "new-name.xer", xer_version::DEFAULT);
    assert_eq!(old, new);
    assert!(s.preview_xer_export_version(&dir.join("x.xer"), "2027-05-03", "USD", None, Mode::Inputs, "9.9").is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_saved_submission_pack_choice_with_the_old_default_name_reads_as_the_new_one() {
    let saved: sam_commands::submission_pack::settings::PackSettings = serde_json::from_value(serde_json::json!({"xer_version": "25.12 or later"})).unwrap();
    assert_eq!(saved.xer_version, xer_version::DEFAULT);
}

#[test]
fn a_file_cut_off_before_its_end_line_is_refused_and_a_whole_file_imports() {
    let (s, dir) = (session(), temp("cutoff"));
    let whole = export(&s, &dir, "whole.xer", xer_version::DEFAULT);
    let text = String::from_utf8_lossy(&whole).into_owned();
    assert!(text.trim_end().ends_with("%E"));
    let write = |name: &str, body: &str| -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, body).unwrap();
        p
    };
    // Whole: imports.
    let ok = sam_commands::preview_workspace_xer(&write("ok.xer", &text), TextEncoding::Windows1252, context()).unwrap();
    assert_eq!(ok[0].document.input.relationships.len(), 1);
    // The end line removed.
    let without_end = text.trim_end().trim_end_matches("%E").to_owned();
    // Cut after a table, before the relationships (the case that dropped every link and moved the finish).
    let at_relationships = text.find("%T\tTASKPRED").expect("the relationship table");
    // Cut in the middle of a row.
    let mid_row = &text[..text.find("%T\tTASKPRED").unwrap() - 6];
    for (name, body) in [("no-end.xer", without_end.as_str()), ("cut-table.xer", &text[..at_relationships]), ("cut-row.xer", mid_row)] {
        let path = write(name, body);
        let refused = sam_commands::preview_workspace_xer(&path, TextEncoding::Windows1252, context()).unwrap_err();
        assert_eq!(refused, sam_exchange::CUT_OFF_MESSAGE, "{name}");
        let single = sam_commands::preview_xer(&path, TextEncoding::Windows1252, context()).unwrap_err();
        assert_eq!(single, sam_exchange::CUT_OFF_MESSAGE, "{name}");
    }
    let _ = std::fs::remove_dir_all(dir);
}
