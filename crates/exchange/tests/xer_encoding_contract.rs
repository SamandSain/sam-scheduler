//! The 25.12 release's XER export writes every character outside Windows-1252 as "?" (capture row 23, reffast: four CJK characters
//! in an activity name came back as "????"; fixture compat-export-unicode.xer is that export). Every SAM XER write path goes
//! through `TextEncoding::windows_1252_as_compat`. Written without a build; compile it, run it at the end.
use sam_exchange::{TextEncoding, XerDocument};

#[test]
fn the_encoder_writes_a_question_mark_for_every_character_windows_1252_lacks() {
    let (bytes, replaced) = TextEncoding::windows_1252_as_compat("\u{6f22}\u{5b57}\u{8a9e}\u{6587}Work 7");
    assert_eq!(bytes, b"????Work 7");
    assert_eq!(replaced, 4);
    // Characters Windows-1252 has keep their byte (e-acute 0xE9, euro 0x80); only the CJK one becomes "?".
    let (mixed, replaced) = TextEncoding::windows_1252_as_compat("\u{e9}\u{20ac}\u{6f22}");
    assert_eq!(mixed, [0xE9, 0x80, b'?']);
    assert_eq!(replaced, 1);
    assert_eq!(TextEncoding::windows_1252_as_compat("plain"), (b"plain".to_vec(), 0));
}

#[test]
fn reference_own_unicode_export_holds_the_question_marks_the_encoder_writes() {
    let bytes = include_bytes!("fixtures/xer-encoding/compat-export-unicode.xer");
    let document = XerDocument::parse(bytes.to_vec(), TextEncoding::Windows1252).unwrap();
    let tasks = document.table("TASK").unwrap();
    let name = tasks.field("task_name").unwrap();
    let row = tasks.rows.iter().find(|r| r[name].starts_with("????")).expect("The standard behaviour wrote the four characters as ????");
    let (written, replaced) = TextEncoding::windows_1252_as_compat(&format!("\u{6f22}\u{5b57}\u{8a9e}\u{6587}{}", &row[name][4..]));
    assert_eq!(written, row[name].as_bytes());
    assert_eq!(replaced, 4);
}
