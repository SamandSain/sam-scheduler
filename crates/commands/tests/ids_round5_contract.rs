//! Round 5, M-A: a new ID refuses every invisible or look-alike character, a project saved by an earlier build with one
//! in its ID still validates, and display texts refuse only the disguising characters.
use sam_commands::{new_document, validate};

#[test]
fn a_new_project_refuses_an_invisible_id_but_a_saved_one_still_validates() {
    for c in ['\u{200B}', '\u{00AD}', '\u{00A0}', '\u{3164}', '\u{E0041}', '\u{2028}'] {
        let id = format!("MG{c}CC");
        let error = new_document(&id, "Plan", "2027-01-04 08:00").unwrap_err();
        assert!(error.contains(&format!("U+{:04X}", u32::from(c))), "{error}");
    }
    let mut saved = new_document("MGCC", "Plan", "2027-01-04 08:00").unwrap();
    saved.input.project.id = "MG\u{200B}CC".into();
    saved.settings.default_project = "MG\u{200B}CC".into();
    validate(&saved).expect("a saved project with a hidden character in its ID still opens");
}

#[test]
fn a_health_mark_reason_refuses_a_direction_override() {
    let e = sam_domain::safe_files::refuse_disguising("The reason", "Evil\u{202E}fdp").unwrap_err();
    assert!(e.contains("U+202E"), "{e}");
    assert!(sam_domain::safe_files::refuse_disguising("The reason", "\u{645}\u{200F}").is_ok());
}
