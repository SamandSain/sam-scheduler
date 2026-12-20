//! Round 4, J-B: plain words for files that are not XER text, and one rule for a blank line after %E.
use sam_exchange::{TextEncoding, XerDocument};

const XER: &str = "ERMHDR\t22.12\t2026-01-01\tProject\tuser\tdb\tProject Management\tUSD\n%T\tCURRTYPE\n%F\tcurr_id\n%R\t1\n%E\n";

#[test]
fn a_blank_line_after_the_end_line_is_read_by_the_strict_reader_too() {
    for tail in ["\n", "\r\n", "\n\n\n"] {
        let text = format!("{XER}{tail}");
        XerDocument::parse(text.into_bytes(), TextEncoding::Utf8).expect("a trailing blank line is accepted");
    }
}

#[test]
fn files_that_are_not_xer_text_say_what_they_are() {
    let mut utf16 = vec![0xff, 0xfe];
    utf16.extend(XER.encode_utf16().flat_map(u16::to_le_bytes));
    let words = XerDocument::parse(utf16, TextEncoding::Utf8).unwrap_err();
    assert!(words.contains("UTF-16"), "{words}");
    let mpp = vec![0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1, 0, 0, 0, 0];
    let words = XerDocument::parse(mpp, TextEncoding::Windows1252).unwrap_err();
    assert!(words.contains(".mpp") && !words.contains("windows1252"), "{words}");
    let words = XerDocument::parse(b"PK\x03\x04rest".to_vec(), TextEncoding::Utf8).unwrap_err();
    assert!(words.contains("zip"), "{words}");
    let words = XerDocument::parse(b"ERMHDR\t22.12\0".to_vec(), TextEncoding::Utf8).unwrap_err();
    assert!(words.contains("NUL bytes") && words.contains("binary"), "{words}");
}
